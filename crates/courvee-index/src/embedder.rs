use anyhow::{anyhow, Context, Result};
use courvee_core::{EmbeddingConfig, EmbeddingProviderKind};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;

#[cfg(feature = "local-onnx")]
use crate::gemma2::EmbeddingGemma2Engine;
#[cfg(feature = "local-onnx")]
use fastembed::{EmbeddingModel, InitOptions, TextEmbedding};

pub const HASH_DIM: usize = 384;

pub enum EmbedderBackend {
    #[cfg(feature = "local-onnx")]
    EmbeddingGemma2(Box<EmbeddingGemma2Engine>),
    #[cfg(feature = "local-onnx")]
    LocalOnnx(TextEmbedding),
    LocalHash,
    Ollama {
        client: reqwest::Client,
        base_url: String,
        model: String,
    },
    OpenAi {
        client: reqwest::Client,
        base_url: String,
        model: String,
        api_key: String,
    },
}

pub struct Embedder {
    pub provider_id: String,
    backend: EmbedderBackend,
}

impl Embedder {
    pub fn from_config(cfg: &EmbeddingConfig, api_key: Option<String>) -> Result<Self> {
        match cfg.provider {
            EmbeddingProviderKind::EmbeddingGemma2 => {
                #[cfg(feature = "local-onnx")]
                {
                    match EmbeddingGemma2Engine::load(
                        &cfg.model,
                        cfg.embedding_dim,
                        cfg.multimodal_assets,
                    ) {
                        Ok(engine) => {
                            let vis = if engine.has_vision() { "+vision" } else { "" };
                            let pid = format!("gemma2:q4{vis}@{}d", engine.target_dim);
                            Ok(Self {
                                provider_id: pid,
                                backend: EmbedderBackend::EmbeddingGemma2(Box::new(engine)),
                            })
                        }
                        Err(err) => {
                            tracing::warn!(
                                "EmbeddingGemma 2 ONNX unavailable ({err}); falling back to LocalHash"
                            );
                            Ok(Self {
                                provider_id: "local-hash-384".to_string(),
                                backend: EmbedderBackend::LocalHash,
                            })
                        }
                    }
                }
                #[cfg(not(feature = "local-onnx"))]
                {
                    Ok(Self {
                        provider_id: "local-hash-384".to_string(),
                        backend: EmbedderBackend::LocalHash,
                    })
                }
            }
            EmbeddingProviderKind::LocalHash => Ok(Self {
                provider_id: "local-hash-384".to_string(),
                backend: EmbedderBackend::LocalHash,
            }),
            EmbeddingProviderKind::LocalOnnx => {
                #[cfg(feature = "local-onnx")]
                {
                    let model_enum = match cfg.model.to_lowercase().as_str() {
                        "bge-small-en-v1.5" | "bge-small" => EmbeddingModel::BGESmallENV15,
                        "all-minilm-l6-v2" | "minilm" => EmbeddingModel::AllMiniLML6V2,
                        "nomic-embed-text-v1.5" | "nomic" => EmbeddingModel::NomicEmbedTextV15,
                        _ => EmbeddingModel::MultilingualE5Small,
                    };
                    let opts = InitOptions::new(model_enum).with_show_download_progress(false);
                    match TextEmbedding::try_new(opts) {
                        Ok(te) => Ok(Self {
                            provider_id: format!("onnx:{}", cfg.model),
                            backend: EmbedderBackend::LocalOnnx(te),
                        }),
                        Err(err) => {
                            tracing::warn!(
                                "Local ONNX model unavailable ({err}); falling back to LocalHash"
                            );
                            Ok(Self {
                                provider_id: "local-hash-384".to_string(),
                                backend: EmbedderBackend::LocalHash,
                            })
                        }
                    }
                }
                #[cfg(not(feature = "local-onnx"))]
                {
                    Ok(Self {
                        provider_id: "local-hash-384".to_string(),
                        backend: EmbedderBackend::LocalHash,
                    })
                }
            }
            EmbeddingProviderKind::Ollama => Ok(Self {
                provider_id: format!("ollama:{}", cfg.model),
                backend: EmbedderBackend::Ollama {
                    client: reqwest::Client::new(),
                    base_url: cfg.base_url.trim_end_matches('/').to_string(),
                    model: cfg.model.clone(),
                },
            }),
            EmbeddingProviderKind::OpenAi => {
                let key = api_key
                    .or_else(|| std::env::var("OPENAI_API_KEY").ok())
                    .unwrap_or_default();
                Ok(Self {
                    provider_id: format!("openai:{}", cfg.model),
                    backend: EmbedderBackend::OpenAi {
                        client: reqwest::Client::new(),
                        base_url: cfg.base_url.trim_end_matches('/').to_string(),
                        model: cfg.model.clone(),
                        api_key: key,
                    },
                })
            }
        }
    }

    pub fn fast_hash() -> Self {
        Self {
            provider_id: "local-hash-384".to_string(),
            backend: EmbedderBackend::LocalHash,
        }
    }

    pub async fn embed_documents(
        &self,
        title: Option<&str>,
        texts: &[String],
    ) -> Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        match &self.backend {
            #[cfg(feature = "local-onnx")]
            EmbedderBackend::EmbeddingGemma2(engine) => {
                let mut out = Vec::with_capacity(texts.len());
                for t in texts {
                    out.push(engine.embed_document(title, t)?);
                }
                Ok(out)
            }
            _ => self.embed_batch(texts).await,
        }
    }

    pub async fn embed_query(&self, query: &str) -> Result<Vec<f32>> {
        match &self.backend {
            #[cfg(feature = "local-onnx")]
            EmbedderBackend::EmbeddingGemma2(engine) => engine.embed_query(query),
            _ => self.embed_one(query).await,
        }
    }

    pub async fn embed_image(&self, image_path: &Path, caption_hint: &str) -> Result<Vec<f32>> {
        match &self.backend {
            #[cfg(feature = "local-onnx")]
            EmbedderBackend::EmbeddingGemma2(engine) => engine.embed_image(image_path, caption_hint),
            _ => self.embed_one(&format!("image: {caption_hint}")).await,
        }
    }

    pub async fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        match &self.backend {
            #[cfg(feature = "local-onnx")]
            EmbedderBackend::EmbeddingGemma2(engine) => {
                let mut out = Vec::with_capacity(texts.len());
                for t in texts {
                    out.push(engine.embed_document(None, t)?);
                }
                Ok(out)
            }
            #[cfg(feature = "local-onnx")]
            EmbedderBackend::LocalOnnx(te) => {
                let refs: Vec<&str> = texts.iter().map(|s| s.as_str()).collect();
                te.embed(refs, None)
                    .map_err(|e| anyhow!("ONNX embedding error: {e}"))
            }
            EmbedderBackend::LocalHash => Ok(texts.iter().map(|t| hash_embed(t)).collect()),
            EmbedderBackend::Ollama {
                client,
                base_url,
                model,
            } => {
                #[derive(Serialize)]
                struct Req<'a> {
                    model: &'a str,
                    prompt: &'a str,
                }
                #[derive(Deserialize)]
                struct Resp {
                    embedding: Vec<f32>,
                }
                let mut out = Vec::with_capacity(texts.len());
                for t in texts {
                    let resp = client
                        .post(format!("{base_url}/api/embeddings"))
                        .json(&Req { model, prompt: t })
                        .send()
                        .await
                        .context("Ollama embedding request failed")?;
                    if !resp.status().is_success() {
                        return Err(anyhow!("Ollama returned HTTP {}", resp.status()));
                    }
                    let parsed: Resp = resp.json().await?;
                    out.push(normalize_l2(parsed.embedding));
                }
                Ok(out)
            }
            EmbedderBackend::OpenAi {
                client,
                base_url,
                model,
                api_key,
            } => {
                if api_key.is_empty() {
                    return Err(anyhow!(
                        "OpenAI API key missing (set OPENAI_API_KEY or store in Vault)"
                    ));
                }
                #[derive(Serialize)]
                struct Req<'a> {
                    model: &'a str,
                    input: &'a [String],
                }
                #[derive(Deserialize)]
                struct Item {
                    embedding: Vec<f32>,
                }
                #[derive(Deserialize)]
                struct Resp {
                    data: Vec<Item>,
                }
                let resp = client
                    .post(format!("{base_url}/embeddings"))
                    .bearer_auth(api_key)
                    .json(&Req {
                        model,
                        input: texts,
                    })
                    .send()
                    .await
                    .context("OpenAI embedding request failed")?;
                if !resp.status().is_success() {
                    return Err(anyhow!("OpenAI embeddings returned HTTP {}", resp.status()));
                }
                let parsed: Resp = resp.json().await?;
                Ok(parsed
                    .data
                    .into_iter()
                    .map(|d| normalize_l2(d.embedding))
                    .collect())
            }
        }
    }

    pub async fn embed_one(&self, text: &str) -> Result<Vec<f32>> {
        let mut res = self.embed_batch(&[text.to_string()]).await?;
        res.pop().ok_or_else(|| anyhow!("Empty embedding response"))
    }
}

/// Deterministic, zero-dependency 384-dim signed feature-hashing embedder
/// combining word unigrams, word bigrams, and character trigrams.
pub fn hash_embed(text: &str) -> Vec<f32> {
    let mut vec = vec![0.0f32; HASH_DIM];
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() >= 2)
        .collect();

    for w in &words {
        add_feature(&mut vec, w.as_bytes(), 2.0);
        let chars: Vec<char> = w.chars().collect();
        if chars.len() >= 3 {
            for win in chars.windows(3) {
                let tri: String = win.iter().collect();
                add_feature(&mut vec, tri.as_bytes(), 0.75);
            }
        }
    }

    for pair in words.windows(2) {
        let bi = format!("{}_{}", pair[0], pair[1]);
        add_feature(&mut vec, bi.as_bytes(), 1.5);
    }

    normalize_l2(vec)
}

fn add_feature(vec: &mut [f32], bytes: &[u8], weight: f32) {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let idx = u16::from_le_bytes([digest[0], digest[1]]) as usize % vec.len();
    let sign = if digest[2] & 1 == 0 { 1.0 } else { -1.0 };
    vec[idx] += sign * weight;
}

pub fn normalize_l2(mut v: Vec<f32>) -> Vec<f32> {
    let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 1e-8 {
        for x in &mut v {
            *x /= norm;
        }
    }
    v
}

pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let dot: f32 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
    let na: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let nb: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if na > 1e-8 && nb > 1e-8 {
        (dot / (na * nb)).clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

pub fn chunk_text(text: &str, chunk_size: usize, overlap: usize) -> Vec<String> {
    let cleaned = text.trim();
    if cleaned.is_empty() {
        return Vec::new();
    }
    let chunk_size = chunk_size.max(200);
    let overlap = overlap.min(chunk_size / 2);

    let mut chunks = Vec::new();
    let mut current = String::new();

    for para in cleaned.split("\n\n") {
        let p = para.trim();
        if p.is_empty() {
            continue;
        }
        if current.len() + p.len() + 2 > chunk_size && !current.is_empty() {
            chunks.push(current.clone());
            let tail: String = current
                .chars()
                .rev()
                .take(overlap)
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            current = tail;
            if !current.is_empty() {
                current.push('\n');
            }
        }
        if !current.is_empty() {
            current.push_str("\n\n");
        }
        current.push_str(p);
    }
    if !current.trim().is_empty() {
        chunks.push(current);
    }
    if chunks.is_empty() {
        chunks.push(cleaned.chars().take(chunk_size).collect());
    }
    chunks
}
