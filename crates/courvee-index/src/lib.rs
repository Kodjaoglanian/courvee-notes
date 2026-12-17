pub mod embedder;
pub mod store;

pub use embedder::{chunk_text, cosine_similarity, hash_embed, Embedder};
pub use store::{IndexStats, SearchHit, SearchIndex, SearchMode};
