pub mod embedder;
#[cfg(feature = "local-onnx")]
pub mod gemma2;
pub mod store;

pub use embedder::{chunk_text, cosine_similarity, hash_embed, Embedder};
#[cfg(feature = "local-onnx")]
pub use gemma2::{apply_mrl, download_gemma2_models, EmbeddingGemma2Engine, DEFAULT_GEMMA2_REPO};
pub use store::{IndexStats, SearchHit, SearchIndex, SearchMode};
