use crate::embedder::normalize_l2;
use anyhow::{anyhow, Context, Result};
use hf_hub::api::sync::ApiBuilder;
use ort::session::Session;
use ort::value::Value;
use std::path::{Path, PathBuf};
use tokenizers::Tokenizer;

pub const DEFAULT_GEMMA2_REPO: &str = "onnx-community/embeddinggemma-2-ONNX";
pub const MAX_TEXT_TOKENS: usize = 512;

/// Native Rust ONNX Runtime engine for Google's multimodal **EmbeddingGemma 2**
/// (`google/embeddinggemma-2` via `onnx-community/embeddinggemma-2-ONNX`).
///
/// Supports:
/// - Task-steered text & code embeddings (`task: search result | query: ...`, `title: ... | text: ...`)
/// - Optional modular Vision Encoder (`onnx/vision_encoder_q4.onnx`) for cross-modal image search
/// - Matryoshka Representation Learning (MRL) truncation to 128 / 256 / 512 / 768 dims
pub struct EmbeddingGemma2Engine {
    pub repo_id: String,
    pub target_dim: usize,
    tokenizer: Tokenizer,
    text_session: Session,
    vision_session: Option<Session>,
}

#[derive(Debug, Clone)]
pub struct Gemma2Paths {
    pub tokenizer: PathBuf,
    pub text_model: PathBuf,
    pub vision_model: Option<PathBuf>,
}

/// Download & cache the quantized EmbeddingGemma 2 ONNX files from Hugging Face Hub.
/// Pass `show_progress = false` when running inside a TUI so indicatif never writes to stderr.
pub fn download_gemma2_models(
    repo_id: &str,
    include_vision: bool,
    show_progress: bool,
) -> Result<Gemma2Paths> {
    let repo_name = if repo_id.trim().is_empty() || !repo_id.contains('/') {
        DEFAULT_GEMMA2_REPO
    } else {
        repo_id.trim()
    };

    let api = ApiBuilder::new()
        .with_progress(show_progress)
        .build()
        .context("Failed to initialize Hugging Face Hub API")?;
    let repo = api.model(repo_name.to_string());

    let tokenizer = repo
        .get("tokenizer.json")
        .context("Failed to download tokenizer.json for EmbeddingGemma 2")?;

    // Download external weights alongside the ONNX graph
    let _ = repo.get("onnx/model_q4.onnx_data");
    let text_model = repo
        .get("onnx/model_q4.onnx")
        .context("Failed to download onnx/model_q4.onnx for EmbeddingGemma 2")?;

    let vision_model = if include_vision {
        let _ = repo.get("onnx/vision_encoder_q4.onnx_data");
        repo.get("onnx/vision_encoder_q4.onnx").ok()
    } else {
        None
    };

    Ok(Gemma2Paths {
        tokenizer,
        text_model,
        vision_model,
    })
}

impl EmbeddingGemma2Engine {
    pub fn load(repo_id: &str, target_dim: usize, load_vision: bool) -> Result<Self> {
        // Never print indicatif progress bars to stderr during background/TUI loading
        let paths = download_gemma2_models(repo_id, load_vision, false)?;
        let tokenizer = Tokenizer::from_file(&paths.tokenizer)
            .map_err(|e| anyhow!("Failed to load EmbeddingGemma 2 tokenizer: {e}"))?;

        let text_session = Session::builder()?
            .with_intra_threads(4)?
            .commit_from_file(&paths.text_model)
            .with_context(|| {
                format!(
                    "Failed to load EmbeddingGemma 2 ONNX text session at {}",
                    paths.text_model.display()
                )
            })?;

        let vision_session = paths.vision_model.and_then(|vp| {
            Session::builder()
                .ok()
                .and_then(|b| b.with_intra_threads(4).ok())
                .and_then(|b| b.commit_from_file(&vp).ok())
        });

        let valid_dim = match target_dim {
            128 | 256 | 512 | 768 => target_dim,
            _ => 512,
        };

        Ok(Self {
            repo_id: repo_id.to_string(),
            target_dim: valid_dim,
            tokenizer,
            text_session,
            vision_session,
        })
    }

    pub fn has_vision(&self) -> bool {
        self.vision_session.is_some()
    }

    /// Format a search query with EmbeddingGemma 2's official retrieval task prefix.
    pub fn embed_query(&self, query: &str) -> Result<Vec<f32>> {
        let prompted = format!("task: search result | query: {}", query.trim());
        self.embed_text_raw(&prompted)
    }

    /// Format a document chunk with EmbeddingGemma 2's official document prefix.
    pub fn embed_document(&self, title: Option<&str>, text: &str) -> Result<Vec<f32>> {
        let t = title.map(|s| s.trim()).filter(|s| !s.is_empty()).unwrap_or("none");
        let prompted = format!("title: {t} | text: {}", text.trim());
        self.embed_text_raw(&prompted)
    }

    pub fn embed_text_raw(&self, input: &str) -> Result<Vec<f32>> {
        let encoding = self
            .tokenizer
            .encode(input, true)
            .map_err(|e| anyhow!("Tokenizer encode failed: {e}"))?;

        let mut ids: Vec<i64> = encoding
            .get_ids()
            .iter()
            .take(MAX_TEXT_TOKENS)
            .map(|&id| id as i64)
            .collect();
        let mut mask: Vec<i64> = encoding
            .get_attention_mask()
            .iter()
            .take(MAX_TEXT_TOKENS)
            .map(|&m| m as i64)
            .collect();

        if ids.is_empty() {
            ids.push(0);
            mask.push(1);
        }

        let seq_len = ids.len();
        let ids_val = Value::from_array((vec![1usize, seq_len], ids))?;
        let mask_val = Value::from_array((vec![1usize, seq_len], mask.clone()))?;

        let outputs = self.text_session.run(ort::inputs![
            "input_ids" => ids_val,
            "attention_mask" => mask_val
        ]?)?;

        // Prefer `sentence_embedding` output if present, otherwise first output
        let out_val = outputs
            .get("sentence_embedding")
            .unwrap_or(&outputs[0]);
        let (shape, data) = out_val.try_extract_raw_tensor::<f32>()?;

        let pooled = pool_output(shape, data, &mask)?;
        Ok(apply_mrl(pooled, self.target_dim))
    }

    /// Embed an image file into the unified EmbeddingGemma 2 multimodal vector space.
    /// Uses the native ONNX Vision Encoder when loaded, and falls back to caption/path
    /// embedding if the vision encoder is not loaded.
    pub fn embed_image(&self, image_path: &Path, caption_hint: &str) -> Result<Vec<f32>> {
        if let Some(vision) = &self.vision_session {
            if let Ok(vec) = run_vision_encoder(vision, image_path, self.target_dim) {
                return Ok(vec);
            }
        }
        self.embed_document(Some(caption_hint), &format!("image asset: {caption_hint}"))
    }
}

fn run_vision_encoder(session: &Session, image_path: &Path, target_dim: usize) -> Result<Vec<f32>> {
    let img = image::open(image_path)
        .with_context(|| format!("Failed to open image {}", image_path.display()))?
        .resize_exact(224, 224, image::imageops::FilterType::Triangle)
        .to_rgb8();

    // NCHW layout [1, 3, 224, 224], normalized to [-1.0, 1.0]
    let hw = 224 * 224;
    let mut tensor = vec![0.0f32; 3 * hw];
    for (idx, px) in img.pixels().enumerate() {
        tensor[idx] = (px[0] as f32 / 255.0 - 0.5) / 0.5;
        tensor[hw + idx] = (px[1] as f32 / 255.0 - 0.5) / 0.5;
        tensor[2 * hw + idx] = (px[2] as f32 / 255.0 - 0.5) / 0.5;
    }

    let input_name = session
        .inputs
        .first()
        .map(|i| i.name.as_str())
        .unwrap_or("pixel_values");
    let pv = Value::from_array((vec![1usize, 3, 224, 224], tensor))?;
    let outputs = session.run(ort::inputs![input_name => pv]?)?;
    let (shape, data) = outputs[0].try_extract_raw_tensor::<f32>()?;
    let pooled = pool_output(shape, data, &[])?;
    Ok(apply_mrl(pooled, target_dim))
}

fn pool_output(shape: &[i64], data: &[f32], mask: &[i64]) -> Result<Vec<f32>> {
    match shape.len() {
        // [batch=1, hidden]
        2 => {
            let dim = shape[1] as usize;
            if data.len() < dim {
                return Err(anyhow!("Unexpected 2D ONNX output size"));
            }
            Ok(data[..dim].to_vec())
        }
        // [batch=1, seq_len, hidden] -> mean pooling
        3 => {
            let seq_len = shape[1] as usize;
            let dim = shape[2] as usize;
            let mut sum = vec![0.0f32; dim];
            let mut count = 0.0f32;
            for t in 0..seq_len {
                let w = if mask.is_empty() {
                    1.0
                } else {
                    *mask.get(t).unwrap_or(&0) as f32
                };
                if w > 0.0 {
                    let row = &data[t * dim..(t + 1) * dim];
                    for (s, &v) in sum.iter_mut().zip(row.iter()) {
                        *s += v * w;
                    }
                    count += w;
                }
            }
            if count > 0.0 {
                for s in &mut sum {
                    *s /= count;
                }
            }
            Ok(sum)
        }
        other => Err(anyhow!("Unsupported ONNX output rank: {other}")),
    }
}

/// Apply Matryoshka Representation Learning (MRL) truncation + L2 normalization.
pub fn apply_mrl(mut vec: Vec<f32>, target_dim: usize) -> Vec<f32> {
    if target_dim > 0 && vec.len() > target_dim {
        vec.truncate(target_dim);
    }
    normalize_l2(vec)
}
