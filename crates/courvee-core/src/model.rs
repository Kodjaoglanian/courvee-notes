use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Heading {
    pub level: u8,
    pub text: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Callout {
    pub kind: String,
    pub title: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Wikilink {
    /// Raw target before `|` and `#` (e.g., `40-memory/INDEX` or `home`)
    pub target: String,
    /// Optional heading anchor after `#`
    pub heading: Option<String>,
    /// Optional display alias after `|`
    pub alias: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Note {
    /// Stable ID (from frontmatter `id` or derived from relative path)
    pub id: String,
    /// Path relative to vault root with forward slashes (e.g., `20-knowledge/rust.md`)
    pub rel_path: String,
    /// Absolute path on disk
    pub abs_path: PathBuf,
    /// Top-level folder name (e.g., `20-knowledge` or `(root)`)
    pub folder: String,
    pub title: String,
    pub aliases: Vec<String>,
    pub note_type: Option<String>,
    pub status: Option<String>,
    pub tags: Vec<String>,
    pub sources: Vec<String>,
    pub agents: Vec<String>,
    pub updated: Option<String>,
    pub frontmatter_raw: Option<String>,
    /// Full Markdown body (after frontmatter)
    pub body: String,
    /// Plain searchable text with inline ```secret``` blocks stripped!
    pub body_plain: String,
    pub wikilinks: Vec<Wikilink>,
    pub headings: Vec<Heading>,
    pub callouts: Vec<Callout>,
    pub has_secret_blocks: bool,
    pub is_encrypted_file: bool,
    pub is_context_contract: bool,
    pub content_hash: String,
    pub word_count: usize,
    pub modified_ts: i64,
}

impl Note {
    pub fn stem(&self) -> String {
        let p = self.rel_path.trim_end_matches(".cvec").trim_end_matches(".md");
        p.rsplit('/').next().unwrap_or(p).to_string()
    }

    pub fn path_without_ext(&self) -> String {
        self.rel_path
            .trim_end_matches(".cvec")
            .trim_end_matches(".md")
            .to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MediaKind {
    Image,
    Audio,
}

impl MediaKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Audio => "audio",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaAsset {
    pub rel_path: String,
    pub abs_path: PathBuf,
    pub folder: String,
    pub title: String,
    pub kind: MediaKind,
    pub content_hash: String,
    pub modified_ts: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VaultStats {
    pub total_notes: usize,
    pub total_assets: usize,
    pub total_words: usize,
    pub total_links: usize,
    pub total_tags: usize,
    pub encrypted_files: usize,
    pub notes_with_secrets: usize,
    pub orphan_notes: usize,
    pub broken_links: usize,
    pub by_type: BTreeMap<String, usize>,
    pub by_folder: BTreeMap<String, usize>,
}
