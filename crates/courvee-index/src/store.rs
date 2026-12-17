use crate::embedder::{chunk_text, cosine_similarity, Embedder};
use anyhow::{Context, Result};
use courvee_core::{EmbeddingConfig, MediaKind, Note, Vault};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SearchMode {
    Hybrid,
    Semantic,
    Keyword,
    Tag,
}

impl SearchMode {
    pub const ALL: &'static [SearchMode] = &[
        SearchMode::Hybrid,
        SearchMode::Semantic,
        SearchMode::Keyword,
        SearchMode::Tag,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::Hybrid => "Hybrid (BM25 + Vector + Graph)",
            Self::Semantic => "Semantic (Vector)",
            Self::Keyword => "Keyword (FTS5 BM25)",
            Self::Tag => "Tag Filter",
        }
    }

    pub fn short(&self) -> &'static str {
        match self {
            Self::Hybrid => "HYBRID",
            Self::Semantic => "VECTOR",
            Self::Keyword => "BM25",
            Self::Tag => "TAG",
        }
    }

    pub fn next(&self) -> Self {
        let idx = Self::ALL.iter().position(|m| m == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    pub rel_path: String,
    pub title: String,
    pub note_type: Option<String>,
    pub tags: Vec<String>,
    pub snippet: String,
    pub score: f32,
    pub bm25_score: f32,
    pub vector_score: f32,
    pub graph_score: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct IndexStats {
    pub indexed_notes: usize,
    pub total_chunks: usize,
    pub provider: String,
    pub updated_count: usize,
    pub removed_count: usize,
}

pub struct SearchIndex {
    db_path: PathBuf,
}

impl SearchIndex {
    pub fn open(db_path: impl AsRef<Path>) -> Result<Self> {
        let db_path = db_path.as_ref().to_path_buf();
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let idx = Self { db_path };
        idx.init_schema()?;
        Ok(idx)
    }

    fn conn(&self) -> Result<Connection> {
        let conn = Connection::open(&self.db_path)
            .with_context(|| format!("Failed to open index DB at {}", self.db_path.display()))?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")?;
        Ok(conn)
    }

    fn init_schema(&self) -> Result<()> {
        let conn = self.conn()?;
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS notes (
                rel_path TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                note_type TEXT,
                status TEXT,
                tags TEXT NOT NULL,
                content_hash TEXT NOT NULL,
                modified_ts INTEGER NOT NULL,
                word_count INTEGER NOT NULL,
                provider TEXT NOT NULL
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(
                rel_path UNINDEXED,
                title,
                aliases,
                tags,
                body,
                tokenize='unicode61 remove_diacritics 2'
            );

            CREATE TABLE IF NOT EXISTS chunks (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                rel_path TEXT NOT NULL,
                chunk_idx INTEGER NOT NULL,
                text TEXT NOT NULL,
                embedding BLOB NOT NULL,
                dim INTEGER NOT NULL,
                provider TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_chunks_rel_path ON chunks(rel_path);
            "#,
        )?;
        Ok(())
    }

    pub fn stats(&self) -> Result<IndexStats> {
        let conn = self.conn()?;
        let indexed_notes: usize = conn
            .query_row("SELECT COUNT(*) FROM notes", [], |r| r.get(0))
            .unwrap_or(0);
        let total_chunks: usize = conn
            .query_row("SELECT COUNT(*) FROM chunks", [], |r| r.get(0))
            .unwrap_or(0);
        let provider: String = conn
            .query_row("SELECT provider FROM notes LIMIT 1", [], |r| r.get(0))
            .unwrap_or_else(|_| "none".to_string());
        Ok(IndexStats {
            indexed_notes,
            total_chunks,
            provider,
            updated_count: 0,
            removed_count: 0,
        })
    }

    /// Incrementally synchronize the SQLite FTS5 + vector index with the Vault.
    pub async fn sync_vault(
        &self,
        vault: &Vault,
        embedder: &Embedder,
        cfg: &EmbeddingConfig,
        force_rebuild: bool,
    ) -> Result<IndexStats> {
        let mut conn = self.conn()?;

        if force_rebuild {
            conn.execute_batch("DELETE FROM notes; DELETE FROM notes_fts; DELETE FROM chunks;")?;
        }

        // Load existing hashes & provider
        let mut existing: HashMap<String, (String, String)> = HashMap::new();
        {
            let mut stmt = conn.prepare("SELECT rel_path, content_hash, provider FROM notes")?;
            let rows = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
            for row in rows.flatten() {
                existing.insert(row.0, (row.1, row.2));
            }
        }

        let mut current_paths: HashSet<&str> = vault
            .notes
            .iter()
            .filter(|n| !n.is_encrypted_file)
            .map(|n| n.rel_path.as_str())
            .collect();
        if cfg.multimodal_assets {
            for asset in &vault.assets {
                current_paths.insert(asset.rel_path.as_str());
            }
        }

        // Remove deleted or now-encrypted notes
        let mut removed_count = 0;
        let to_remove: Vec<String> = existing
            .keys()
            .filter(|p| !current_paths.contains(p.as_str()))
            .cloned()
            .collect();
        if !to_remove.is_empty() {
            let tx = conn.transaction()?;
            for p in &to_remove {
                tx.execute("DELETE FROM notes WHERE rel_path = ?1", params![p])?;
                tx.execute("DELETE FROM notes_fts WHERE rel_path = ?1", params![p])?;
                tx.execute("DELETE FROM chunks WHERE rel_path = ?1", params![p])?;
                removed_count += 1;
            }
            tx.commit()?;
        }

        // Identify notes needing indexing
        let to_index: Vec<&Note> = vault
            .notes
            .iter()
            .filter(|n| !n.is_encrypted_file)
            .filter(|n| {
                match existing.get(&n.rel_path) {
                    Some((h, prov)) => h != &n.content_hash || prov != &embedder.provider_id,
                    None => true,
                }
            })
            .collect();

        let mut updated_count = 0;
        for note in to_index {
            let full_text = format!(
                "{}\nTags: {}\n\n{}",
                note.title,
                note.tags.join(", "),
                note.body_plain
            );
            let chunks = chunk_text(&full_text, cfg.chunk_size, cfg.chunk_overlap);
            let vectors = if chunks.is_empty() {
                Vec::new()
            } else {
                embedder.embed_documents(Some(&note.title), &chunks).await?
            };

            let tx = conn.transaction()?;
            tx.execute("DELETE FROM notes WHERE rel_path = ?1", params![note.rel_path])?;
            tx.execute(
                "DELETE FROM notes_fts WHERE rel_path = ?1",
                params![note.rel_path],
            )?;
            tx.execute(
                "DELETE FROM chunks WHERE rel_path = ?1",
                params![note.rel_path],
            )?;

            let tags_str = note.tags.join(" ");
            let aliases_str = note.aliases.join(" ");
            tx.execute(
                "INSERT INTO notes (rel_path, title, note_type, status, tags, content_hash, modified_ts, word_count, provider)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    note.rel_path,
                    note.title,
                    note.note_type,
                    note.status,
                    tags_str,
                    note.content_hash,
                    note.modified_ts,
                    note.word_count as i64,
                    embedder.provider_id,
                ],
            )?;

            tx.execute(
                "INSERT INTO notes_fts (rel_path, title, aliases, tags, body) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    note.rel_path,
                    note.title,
                    aliases_str,
                    tags_str,
                    note.body_plain,
                ],
            )?;

            for (idx, (chunk, vec)) in chunks.iter().zip(vectors.iter()).enumerate() {
                let blob = f32_slice_to_bytes(vec);
                tx.execute(
                    "INSERT INTO chunks (rel_path, chunk_idx, text, embedding, dim, provider)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        note.rel_path,
                        idx as i64,
                        chunk,
                        blob,
                        vec.len() as i64,
                        embedder.provider_id,
                    ],
                )?;
            }
            tx.commit()?;
            updated_count += 1;
        }

        // Multimodal media assets (images & audio) in the unified vector space
        if cfg.multimodal_assets {
            for asset in &vault.assets {
                let needs = match existing.get(&asset.rel_path) {
                    Some((h, prov)) => h != &asset.content_hash || prov != &embedder.provider_id,
                    None => true,
                };
                if !needs {
                    continue;
                }
                let caption = format!("{} ({})", asset.title, asset.rel_path);
                let vec = match asset.kind {
                    MediaKind::Image => embedder.embed_image(&asset.abs_path, &caption).await?,
                    MediaKind::Audio => {
                        embedder
                            .embed_documents(Some(&asset.title), &[format!("audio asset: {caption}")])
                            .await?
                            .into_iter()
                            .next()
                            .unwrap_or_default()
                    }
                };
                if vec.is_empty() {
                    continue;
                }
                let tx = conn.transaction()?;
                tx.execute(
                    "DELETE FROM notes WHERE rel_path = ?1",
                    params![asset.rel_path],
                )?;
                tx.execute(
                    "DELETE FROM notes_fts WHERE rel_path = ?1",
                    params![asset.rel_path],
                )?;
                tx.execute(
                    "DELETE FROM chunks WHERE rel_path = ?1",
                    params![asset.rel_path],
                )?;
                let kind_lbl = asset.kind.label();
                let tags_str = format!("media/{kind_lbl}");
                tx.execute(
                    "INSERT INTO notes (rel_path, title, note_type, status, tags, content_hash, modified_ts, word_count, provider)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        asset.rel_path,
                        format!("🖼 {}", asset.title),
                        kind_lbl,
                        "media",
                        tags_str,
                        asset.content_hash,
                        asset.modified_ts,
                        0i64,
                        embedder.provider_id,
                    ],
                )?;
                tx.execute(
                    "INSERT INTO notes_fts (rel_path, title, aliases, tags, body) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![asset.rel_path, asset.title, "", tags_str, caption],
                )?;
                let blob = f32_slice_to_bytes(&vec);
                tx.execute(
                    "INSERT INTO chunks (rel_path, chunk_idx, text, embedding, dim, provider)
                     VALUES (?1, 0, ?2, ?3, ?4, ?5)",
                    params![
                        asset.rel_path,
                        caption,
                        blob,
                        vec.len() as i64,
                        embedder.provider_id,
                    ],
                )?;
                tx.commit()?;
                updated_count += 1;
            }
        }

        let mut stats = self.stats()?;
        stats.updated_count = updated_count;
        stats.removed_count = removed_count;
        Ok(stats)
    }

    pub async fn search(
        &self,
        vault: &Vault,
        embedder: &Embedder,
        query: &str,
        mode: SearchMode,
        limit: usize,
    ) -> Result<Vec<SearchHit>> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }

        // Tag-only mode
        if mode == SearchMode::Tag {
            let needle = q.trim_start_matches('#').to_lowercase();
            let mut hits: Vec<SearchHit> = vault
                .notes
                .iter()
                .filter(|n| n.tags.iter().any(|t| t.to_lowercase().contains(&needle)))
                .map(|n| SearchHit {
                    rel_path: n.rel_path.clone(),
                    title: n.title.clone(),
                    note_type: n.note_type.clone(),
                    tags: n.tags.clone(),
                    snippet: first_snippet(&n.body_plain, 160),
                    score: 1.0,
                    bm25_score: 0.0,
                    vector_score: 0.0,
                    graph_score: 0.0,
                })
                .take(limit)
                .collect();
            hits.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
            return Ok(hits);
        }

        let conn = self.conn()?;
        let centrality = vault.graph.centrality_scores(&vault.notes);

        // 1. Keyword FTS5 BM25
        let mut bm25_ranks: HashMap<String, (usize, f32, String)> = HashMap::new();
        if matches!(mode, SearchMode::Hybrid | SearchMode::Keyword) {
            let fts_query = build_fts_query(q);
            if !fts_query.is_empty() {
                if let Ok(mut stmt) = conn.prepare(
                    "SELECT rel_path,
                            bm25(notes_fts, 10.0, 5.0, 4.0, 1.0) AS rank_score,
                            snippet(notes_fts, 4, '[', ']', '…', 24) AS snip
                     FROM notes_fts
                     WHERE notes_fts MATCH ?1
                     ORDER BY rank_score ASC
                     LIMIT ?2",
                ) {
                    if let Ok(rows) = stmt.query_map(params![fts_query, (limit * 4) as i64], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, f64>(1)?,
                            r.get::<_, String>(2)?,
                        ))
                    }) {
                        for (rank_idx, row) in rows.flatten().enumerate() {
                            // BM25 in SQLite is negative (more negative = better)
                            let norm = (1.0 / (1.0 + (-row.1).max(0.0) as f32)).min(1.0);
                            bm25_ranks.insert(row.0, (rank_idx + 1, 1.0 - norm, row.2));
                        }
                    }
                }
            }
        }

        // 2. Semantic Vector Similarity
        let mut vec_ranks: HashMap<String, (usize, f32, String)> = HashMap::new();
        if matches!(mode, SearchMode::Hybrid | SearchMode::Semantic) {
            if let Ok(q_vec) = embedder.embed_query(q).await {
                let mut best_per_note: HashMap<String, (f32, String)> = HashMap::new();
                let mut stmt = conn.prepare(
                    "SELECT rel_path, text, embedding, dim FROM chunks WHERE dim = ?1",
                )?;
                let rows = stmt.query_map(params![q_vec.len() as i64], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Vec<u8>>(2)?,
                    ))
                })?;
                for row in rows.flatten() {
                    let emb = bytes_to_f32_vec(&row.2);
                    let sim = cosine_similarity(&q_vec, &emb);
                    best_per_note
                        .entry(row.0)
                        .and_modify(|e| {
                            if sim > e.0 {
                                *e = (sim, row.1.clone());
                            }
                        })
                        .or_insert((sim, row.1));
                }
                let mut scored: Vec<(String, f32, String)> = best_per_note
                    .into_iter()
                    .map(|(p, (s, txt))| (p, s, txt))
                    .collect();
                scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
                for (rank_idx, (p, sim, txt)) in scored.into_iter().take(limit * 4).enumerate() {
                    if sim > 0.05 {
                        vec_ranks.insert(p, (rank_idx + 1, sim, first_snippet(&txt, 160)));
                    }
                }
            }
        }

        // 3. Fuse scores via RRF + Graph Centrality Boost
        let mut all_paths: HashSet<String> = HashSet::new();
        all_paths.extend(bm25_ranks.keys().cloned());
        all_paths.extend(vec_ranks.keys().cloned());

        const RRF_K: f32 = 40.0;
        let mut hits = Vec::new();

        for path in all_paths {
            let (title, note_type, tags, fallback_body) = if let Some(note) = vault.get_note(&path)
            {
                (
                    note.title.clone(),
                    note.note_type.clone(),
                    note.tags.clone(),
                    note.body_plain.as_str(),
                )
            } else if let Some(asset) = vault.assets.iter().find(|a| a.rel_path == path) {
                (
                    format!("🖼 {}", asset.title),
                    Some(asset.kind.label().to_string()),
                    vec![format!("media/{}", asset.kind.label())],
                    asset.rel_path.as_str(),
                )
            } else {
                continue;
            };
            let (bm25_rrf, bm25_s, bm25_snip) = match bm25_ranks.get(&path) {
                Some((r, s, snip)) => (1.0 / (RRF_K + *r as f32), *s, Some(snip.clone())),
                None => (0.0, 0.0, None),
            };
            let (vec_rrf, vec_s, vec_snip) = match vec_ranks.get(&path) {
                Some((r, s, snip)) => (1.0 / (RRF_K + *r as f32), *s, Some(snip.clone())),
                None => (0.0, 0.0, None),
            };
            let g_boost = centrality.get(&path).copied().unwrap_or(0.0);

            let total = match mode {
                SearchMode::Hybrid => (bm25_rrf * 1.15 + vec_rrf * 1.0) * (1.0 + g_boost * 0.12),
                SearchMode::Semantic => vec_s,
                SearchMode::Keyword => bm25_s + bm25_rrf,
                SearchMode::Tag => 1.0,
            };

            let snippet = bm25_snip
                .or(vec_snip)
                .unwrap_or_else(|| first_snippet(fallback_body, 160));

            hits.push(SearchHit {
                rel_path: path,
                title,
                note_type,
                tags,
                snippet,
                score: total,
                bm25_score: bm25_s,
                vector_score: vec_s,
                graph_score: g_boost,
            });
        }

        hits.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        hits.truncate(limit);
        Ok(hits)
    }

    /// Find semantically similar notes to `rel_path` using stored chunk embeddings.
    pub fn related_notes(&self, vault: &Vault, rel_path: &str, limit: usize) -> Vec<(String, f32)> {
        let Ok(conn) = self.conn() else {
            return Vec::new();
        };
        let target_vec: Option<Vec<f32>> = conn
            .query_row(
                "SELECT embedding FROM chunks WHERE rel_path = ?1 ORDER BY chunk_idx ASC LIMIT 1",
                params![rel_path],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .ok()
            .map(|b| bytes_to_f32_vec(&b));

        let Some(target) = target_vec else {
            return Vec::new();
        };

        let mut best: HashMap<String, f32> = HashMap::new();
        if let Ok(mut stmt) = conn.prepare(
            "SELECT rel_path, embedding FROM chunks WHERE rel_path != ?1 AND dim = ?2",
        ) {
            if let Ok(rows) = stmt.query_map(params![rel_path, target.len() as i64], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
            }) {
                for row in rows.flatten() {
                    if vault.get_note(&row.0).is_none() {
                        continue;
                    }
                    let emb = bytes_to_f32_vec(&row.1);
                    let sim = cosine_similarity(&target, &emb);
                    best.entry(row.0)
                        .and_modify(|e| {
                            if sim > *e {
                                *e = sim;
                            }
                        })
                        .or_insert(sim);
                }
            }
        }

        let mut out: Vec<(String, f32)> = best.into_iter().filter(|(_, s)| *s > 0.1).collect();
        out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        out.truncate(limit);
        out
    }
}

fn build_fts_query(raw: &str) -> String {
    let tokens: Vec<String> = raw
        .split_whitespace()
        .map(|t| {
            t.chars()
                .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
                .collect::<String>()
        })
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{t}\"*"))
        .collect();
    tokens.join(" OR ")
}

fn first_snippet(text: &str, max_chars: usize) -> String {
    let flat: String = text
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect::<Vec<_>>()
        .join(" ");
    let mut out: String = flat.chars().take(max_chars).collect();
    if flat.chars().count() > max_chars {
        out.push('…');
    }
    out
}

fn f32_slice_to_bytes(v: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len() * 4);
    for f in v {
        out.extend_from_slice(&f.to_le_bytes());
    }
    out
}

fn bytes_to_f32_vec(bytes: &[u8]) -> Vec<f32> {
    bytes
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use courvee_core::EmbeddingProviderKind;

    #[tokio::test]
    async fn indexes_and_searches_vault_hybrid() {
        let dir = std::env::temp_dir().join(format!("courvee-idx-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut vault = Vault::open(&dir).unwrap();
        vault.seed_welcome_if_empty().unwrap();

        let idx = SearchIndex::open(dir.join(".courvee/index.db")).unwrap();
        let cfg = EmbeddingConfig {
            provider: EmbeddingProviderKind::LocalHash,
            ..Default::default()
        };
        let emb = Embedder::fast_hash();
        let stats = idx.sync_vault(&vault, &emb, &cfg, true).await.unwrap();
        assert_eq!(stats.indexed_notes, 3);

        let hits = idx
            .search(&vault, &emb, "Argon2id XChaCha20", SearchMode::Hybrid, 5)
            .await
            .unwrap();
        assert!(!hits.is_empty());
        assert_eq!(hits[0].rel_path, "shortcuts-and-tips.md");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
