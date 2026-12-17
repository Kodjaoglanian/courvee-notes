use crate::graph::KnowledgeGraph;
use crate::model::{MediaAsset, MediaKind, Note, VaultStats};
use crate::parser::{make_encrypted_note_stub, parse_markdown_note};
use anyhow::{Context, Result};
use chrono::Utc;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

const IGNORED_DIRS: &[&str] = &[
    ".git",
    ".obsidian",
    ".courvee",
    "node_modules",
    "target",
    ".trash",
];

#[derive(Debug, Clone)]
pub struct Vault {
    pub root: PathBuf,
    pub notes: Vec<Note>,
    pub assets: Vec<MediaAsset>,
    pub graph: KnowledgeGraph,
}

impl Vault {
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        if !root.exists() {
            fs::create_dir_all(&root)?;
        }
        let mut vault = Self {
            root,
            notes: Vec::new(),
            assets: Vec::new(),
            graph: KnowledgeGraph::default(),
        };
        vault.reload()?;
        Ok(vault)
    }

    pub fn reload(&mut self) -> Result<()> {
        let mut notes = Vec::new();
        let mut assets = Vec::new();

        for entry in WalkDir::new(&self.root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                let name = e.file_name().to_string_lossy();
                if e.file_type().is_dir() && IGNORED_DIRS.contains(&name.as_ref()) {
                    return false;
                }
                true
            })
        {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => continue,
            };
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let file_name = entry.file_name().to_string_lossy();
            let rel_path = match path.strip_prefix(&self.root) {
                Ok(rel) => rel.to_string_lossy().replace('\\', "/"),
                Err(_) => continue,
            };

            let modified_ts = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);

            if file_name.ends_with(".md.cvec") {
                if let Ok(bytes) = fs::read(path) {
                    notes.push(make_encrypted_note_stub(&rel_path, path, &bytes, modified_ts));
                }
            } else if file_name.ends_with(".md") {
                if let Ok(raw) = fs::read_to_string(path) {
                    notes.push(parse_markdown_note(&rel_path, path, &raw, modified_ts));
                }
            } else if let Some(kind) = detect_media_kind(&file_name) {
                if let Ok(meta) = entry.metadata() {
                    let mut h = Sha256::new();
                    h.update(rel_path.as_bytes());
                    h.update(meta.len().to_le_bytes());
                    h.update(modified_ts.to_le_bytes());
                    let hash: String = h.finalize().iter().map(|b| format!("{:02x}", b)).collect();
                    let folder = rel_path
                        .split_once('/')
                        .map(|(f, _)| f.to_string())
                        .unwrap_or_else(|| "(root)".to_string());
                    let title = file_name
                        .rsplit_once('.')
                        .map(|(stem, _)| stem.replace(['-', '_'], " "))
                        .unwrap_or_else(|| file_name.to_string());
                    assets.push(MediaAsset {
                        rel_path,
                        abs_path: path.to_path_buf(),
                        folder,
                        title,
                        kind,
                        content_hash: hash,
                        modified_ts,
                    });
                }
            }
        }

        notes.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
        assets.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
        self.graph = KnowledgeGraph::build(&notes);
        self.notes = notes;
        self.assets = assets;
        Ok(())
    }

    pub fn get_note(&self, rel_path: &str) -> Option<&Note> {
        self.notes.iter().find(|n| n.rel_path == rel_path)
    }

    pub fn resolve_note(&self, query: &str) -> Option<&Note> {
        if let Some(exact) = self.get_note(query) {
            return Some(exact);
        }
        if let Some(target_path) = self.graph.resolve_target(query) {
            return self.get_note(&target_path);
        }
        None
    }

    pub fn write_note(&mut self, rel_path: &str, content: &str) -> Result<PathBuf> {
        let clean = rel_path.trim_start_matches('/').replace("..", "");
        let abs = self.root.join(&clean);
        if let Some(parent) = abs.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&abs, content)
            .with_context(|| format!("Failed to write note {}", abs.display()))?;
        self.reload()?;
        Ok(abs)
    }

    pub fn create_note_from_template(
        &mut self,
        rel_path: &str,
        title: &str,
        note_type: &str,
        tags: &[String],
    ) -> Result<PathBuf> {
        let today = Utc::now().format("%Y-%m-%d").to_string();
        let slug = title
            .to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>()
            .trim_matches('-')
            .to_string();
        let id = format!("kb-{}-{}", today.replace('-', ""), slug);
        let tags_yaml = if tags.is_empty() {
            format!("[tipo/{}]", note_type)
        } else {
            format!("[{}]", tags.join(", "))
        };
        let content = format!(
            "---\nid: {id}\ntitle: {title}\naliases: []\ntype: {note_type}\ntags: {tags_yaml}\nupdated: {today}\nstatus: draft\n---\n\n# {title}\n\n\n## Relacionadas\n- [[home]]\n"
        );
        self.write_note(rel_path, &content)
    }

    pub fn delete_note(&mut self, rel_path: &str) -> Result<()> {
        let clean = rel_path.trim_start_matches('/').replace("..", "");
        let abs = self.root.join(&clean);
        if abs.exists() {
            fs::remove_file(&abs)?;
        }
        self.reload()?;
        Ok(())
    }

    pub fn all_tags(&self) -> BTreeMap<String, usize> {
        let mut counts = BTreeMap::new();
        for note in &self.notes {
            for tag in &note.tags {
                *counts.entry(tag.clone()).or_insert(0) += 1;
            }
        }
        counts
    }

    pub fn all_folders(&self) -> Vec<String> {
        let mut set = BTreeSet::new();
        for note in &self.notes {
            set.insert(note.folder.clone());
        }
        set.into_iter().collect()
    }

    pub fn stats(&self) -> VaultStats {
        let mut stats = VaultStats::default();
        let mut unique_tags = BTreeSet::new();
        stats.total_notes = self.notes.len();
        stats.total_assets = self.assets.len();
        stats.broken_links = self.graph.broken_links.len();
        stats.orphan_notes = self.graph.orphan_paths(&self.notes).len();

        for note in &self.notes {
            stats.total_words += note.word_count;
            stats.total_links += note.wikilinks.len();
            if note.is_encrypted_file {
                stats.encrypted_files += 1;
            }
            if note.has_secret_blocks {
                stats.notes_with_secrets += 1;
            }
            for t in &note.tags {
                unique_tags.insert(t.clone());
            }
            let ty = note
                .note_type
                .clone()
                .unwrap_or_else(|| "untyped".to_string());
            *stats.by_type.entry(ty).or_insert(0) += 1;
            *stats.by_folder.entry(note.folder.clone()).or_insert(0) += 1;
        }
        stats.total_tags = unique_tags.len();
        stats
    }

    /// Seed a helpful starter vault if the directory is completely empty.
    pub fn seed_welcome_if_empty(&mut self) -> Result<bool> {
        if !self.notes.is_empty() {
            return Ok(false);
        }
        let today = Utc::now().format("%Y-%m-%d").to_string();
        let welcome = format!(
            "---\nid: kb-welcome\ntitle: Welcome to Courvee Notes\naliases: [\"Home\", \"Inicio\"]\ntype: moc\ntags: [courvee/guide, tipo/moc]\nupdated: {today}\nstatus: canonical\n---\n\n# Welcome to Courvee Notes\n\n> [!info] Local-first AI Memory, Hybrid Search, Knowledge Graph & Encrypted Vault\n\nCourvee Notes turns any Markdown folder into a fast, intelligent knowledge base for both **humans** and **AI agents**.\n\n## Quick Navigation\n- Press `1` Explorer · `2` Hybrid Search · `3` Knowledge Graph · `4` AI Memory · `5` Encrypted Vault · `6` Settings\n- Press `/` for instant search, `Ctrl+P` for Command Palette, `n` for new note, `e` to edit in `$EDITOR`, `?` for help.\n\n## Relacionadas\n- [[shortcuts-and-tips]]\n- [[mcp-and-agents]]\n"
        );
        let shortcuts = format!(
            "---\nid: kb-shortcuts\ntitle: Shortcuts & Tips\naliases: [\"Keybindings\"]\ntype: procedure\ntags: [courvee/guide, tipo/procedure]\nupdated: {today}\nstatus: canonical\n---\n\n# Shortcuts & Tips\n\n> [!tip] Use `[[wikilinks]]` to connect ideas — Courvee builds your backlinks and interactive 2D graph automatically.\n\n- **Hybrid Search**: combines SQLite FTS5 (BM25) + native vector embeddings + graph centrality.\n- **Encrypted Vault**: protects passwords, API keys, and `.md.cvec` notes using Argon2id + XChaCha20-Poly1305.\n\n## Relacionadas\n- [[home]]\n"
        );
        let mcp = format!(
            "---\nid: kb-mcp\ntitle: MCP & AI Agents\naliases: [\"MCP\"]\ntype: knowledge\ntags: [courvee/agents, tipo/knowledge]\nupdated: {today}\nstatus: canonical\n---\n\n# MCP & AI Agents\n\nRun `courvee-notes mcp --vault <path>` to expose your knowledge base as a native Model Context Protocol server over stdio.\n\n> [!warning] Secret Policy\n> Encrypted notes and vault credentials are **never** indexed into embeddings or sent to external LLMs.\n\n## Relacionadas\n- [[home]]\n- [[shortcuts-and-tips]]\n"
        );

        fs::write(self.root.join("home.md"), welcome)?;
        fs::write(self.root.join("shortcuts-and-tips.md"), shortcuts)?;
        fs::write(self.root.join("mcp-and-agents.md"), mcp)?;
        self.reload()?;
        Ok(true)
    }
}

fn detect_media_kind(file_name: &str) -> Option<MediaKind> {
    let lower = file_name.to_lowercase();
    if lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".webp")
    {
        Some(MediaKind::Image)
    } else if lower.ends_with(".wav") || lower.ends_with(".mp3") || lower.ends_with(".ogg") {
        Some(MediaKind::Audio)
    } else {
        None
    }
}
