use crate::model::Note;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrokenLink {
    pub source_path: String,
    pub target: String,
}

#[derive(Debug, Clone, Default)]
pub struct KnowledgeGraph {
    /// rel_path -> resolved target rel_paths
    pub outgoing: HashMap<String, Vec<String>>,
    /// rel_path -> source rel_paths that link to this note
    pub incoming: HashMap<String, Vec<String>>,
    /// Broken wikilinks across the vault
    pub broken_links: Vec<BrokenLink>,
    /// Lookup maps for resolving wikilinks
    by_path_no_ext: HashMap<String, String>,
    by_stem: HashMap<String, Vec<String>>,
    by_alias: HashMap<String, String>,
}

impl KnowledgeGraph {
    pub fn build(notes: &[Note]) -> Self {
        let mut graph = Self::default();

        for note in notes {
            let p_no_ext = note.path_without_ext().to_lowercase();
            graph
                .by_path_no_ext
                .insert(p_no_ext, note.rel_path.clone());

            let stem = note.stem().to_lowercase();
            graph
                .by_stem
                .entry(stem)
                .or_default()
                .push(note.rel_path.clone());

            graph
                .by_alias
                .insert(note.title.to_lowercase(), note.rel_path.clone());
            for alias in &note.aliases {
                graph
                    .by_alias
                    .insert(alias.to_lowercase(), note.rel_path.clone());
            }
        }

        for note in notes {
            let mut out_set = BTreeSet::new();
            for link in &note.wikilinks {
                if let Some(target_path) = graph.resolve_target(&link.target) {
                    if target_path != note.rel_path {
                        out_set.insert(target_path.clone());
                        graph
                            .incoming
                            .entry(target_path)
                            .or_default()
                            .push(note.rel_path.clone());
                    }
                } else {
                    graph.broken_links.push(BrokenLink {
                        source_path: note.rel_path.clone(),
                        target: link.target.clone(),
                    });
                }
            }
            graph
                .outgoing
                .insert(note.rel_path.clone(), out_set.into_iter().collect());
        }

        for sources in graph.incoming.values_mut() {
            sources.sort();
            sources.dedup();
        }

        graph
    }

    pub fn resolve_target(&self, raw_target: &str) -> Option<String> {
        let normalized = raw_target
            .trim()
            .trim_end_matches(".md")
            .replace('\\', "/")
            .to_lowercase();

        if let Some(exact) = self.by_path_no_ext.get(&normalized) {
            return Some(exact.clone());
        }
        if let Some(matches) = self.by_stem.get(&normalized) {
            if let Some(first) = matches.first() {
                return Some(first.clone());
            }
        }
        if let Some(alias_match) = self.by_alias.get(&normalized) {
            return Some(alias_match.clone());
        }
        None
    }

    pub fn outgoing_of(&self, rel_path: &str) -> &[String] {
        self.outgoing
            .get(rel_path)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    pub fn backlinks_of(&self, rel_path: &str) -> &[String] {
        self.incoming
            .get(rel_path)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// Returns 1-hop and 2-hop neighbors around `center` with their distance (1 or 2).
    pub fn neighborhood(&self, center: &str, max_nodes: usize) -> Vec<(String, u8)> {
        let mut visited = HashSet::new();
        visited.insert(center.to_string());
        let mut result = Vec::new();

        let mut hop1 = Vec::new();
        for n in self.outgoing_of(center).iter().chain(self.backlinks_of(center)) {
            if visited.insert(n.clone()) {
                hop1.push(n.clone());
                result.push((n.clone(), 1));
                if result.len() >= max_nodes {
                    return result;
                }
            }
        }

        for n1 in &hop1 {
            for n2 in self.outgoing_of(n1).iter().chain(self.backlinks_of(n1)) {
                if visited.insert(n2.clone()) {
                    result.push((n2.clone(), 2));
                    if result.len() >= max_nodes {
                        return result;
                    }
                }
            }
        }

        result
    }

    pub fn degree(&self, rel_path: &str) -> usize {
        self.outgoing_of(rel_path).len() + self.backlinks_of(rel_path).len()
    }

    pub fn orphan_paths(&self, notes: &[Note]) -> Vec<String> {
        notes
            .iter()
            .filter(|n| !n.is_context_contract && self.degree(&n.rel_path) == 0)
            .map(|n| n.rel_path.clone())
            .collect()
    }

    /// Graph centrality boost (0.0..=1.0) normalized across notes.
    pub fn centrality_scores(&self, notes: &[Note]) -> BTreeMap<String, f32> {
        let max_deg = notes
            .iter()
            .map(|n| self.degree(&n.rel_path))
            .max()
            .unwrap_or(1)
            .max(1) as f32;
        notes
            .iter()
            .map(|n| {
                let d = self.degree(&n.rel_path) as f32;
                (n.rel_path.clone(), (d / max_deg).sqrt())
            })
            .collect()
    }
}
