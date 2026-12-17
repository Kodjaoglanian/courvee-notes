use crate::model::{Callout, Heading, Note, Wikilink};
use regex::Regex;
use serde_yaml::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::OnceLock;

fn wikilink_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\[\[([^\[\]]+)\]\]").unwrap())
}

fn inline_tag_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?:^|\s)#([a-zA-Z0-9][a-zA-Z0-9_/-]*)").unwrap())
}

fn callout_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\s*>\s*\[!([a-zA-Z0-9_-]+)\]\s*(.*)$").unwrap())
}

fn secret_block_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?s)```secret(?:\s+[^\n]*)?\n.*?```").unwrap())
}

fn hash_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let result = hasher.finalize();
    result.iter().map(|b| format!("{:02x}", b)).collect()
}

fn yaml_string_list(val: &Value) -> Vec<String> {
    match val {
        Value::Sequence(seq) => seq
            .iter()
            .filter_map(|item| match item {
                Value::String(s) => Some(s.trim().to_string()),
                Value::Number(n) => Some(n.to_string()),
                Value::Bool(b) => Some(b.to_string()),
                _ => None,
            })
            .filter(|s| !s.is_empty())
            .collect(),
        Value::String(s) => s
            .split(',')
            .map(|p| p.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

fn yaml_opt_string(map: &serde_yaml::Mapping, key: &str) -> Option<String> {
    map.get(Value::String(key.to_string())).and_then(|v| match v {
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        }
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    })
}

pub fn split_frontmatter(raw: &str) -> (Option<String>, String) {
    let trimmed = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    if let Some(rest) = trimmed
        .strip_prefix("---\n")
        .or_else(|| trimmed.strip_prefix("---\r\n"))
    {
        if let Some(end_idx) = rest.find("\n---\n").or_else(|| rest.find("\n---\r\n")) {
            let fm = rest[..end_idx].to_string();
            let after = &rest[end_idx + 4..];
            let body = after
                .strip_prefix('\n')
                .or_else(|| after.strip_prefix("\r\n"))
                .unwrap_or(after)
                .to_string();
            return (Some(fm), body);
        } else if let Some(stripped) = rest.strip_suffix("\n---") {
            return (Some(stripped.to_string()), String::new());
        }
    }
    (None, trimmed.to_string())
}

pub fn parse_markdown_note(
    rel_path: &str,
    abs_path: &Path,
    raw_content: &str,
    modified_ts: i64,
) -> Note {
    let (frontmatter_raw, body) = split_frontmatter(raw_content);

    let mut id: Option<String> = None;
    let mut title: Option<String> = None;
    let mut aliases: Vec<String> = Vec::new();
    let mut note_type: Option<String> = None;
    let mut status: Option<String> = None;
    let mut tag_set: BTreeSet<String> = BTreeSet::new();
    let mut sources: Vec<String> = Vec::new();
    let mut agents: Vec<String> = Vec::new();
    let mut updated: Option<String> = None;

    if let Some(fm) = &frontmatter_raw {
        if let Ok(Value::Mapping(map)) = serde_yaml::from_str::<Value>(fm) {
            id = yaml_opt_string(&map, "id");
            title = yaml_opt_string(&map, "title");
            note_type = yaml_opt_string(&map, "type");
            status = yaml_opt_string(&map, "status");
            updated = yaml_opt_string(&map, "updated");

            if let Some(v) = map.get(Value::String("aliases".into())) {
                aliases = yaml_string_list(v);
            }
            if let Some(v) = map.get(Value::String("tags".into())) {
                for t in yaml_string_list(v) {
                    tag_set.insert(t.trim_start_matches('#').to_string());
                }
            }
            if let Some(v) = map.get(Value::String("sources".into())) {
                sources = yaml_string_list(v);
            }
            if let Some(v) = map.get(Value::String("agents".into())) {
                agents = yaml_string_list(v);
            }
        }
    }

    let has_secret_blocks = secret_block_re().is_match(&body);
    let sanitized_body = if has_secret_blocks {
        secret_block_re()
            .replace_all(&body, "[ENCRYPTED SECRET BLOCK]")
            .to_string()
    } else {
        body.clone()
    };

    // Extract headings, callouts, and inline tags (skipping code fences)
    let mut headings = Vec::new();
    let mut callouts = Vec::new();
    let mut in_code_fence = false;

    for (idx, line) in sanitized_body.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            continue;
        }
        if in_code_fence {
            continue;
        }

        if let Some(hashes) = trimmed.split_whitespace().next() {
            if !hashes.is_empty() && hashes.chars().all(|c| c == '#') && hashes.len() <= 6 {
                let heading_text = trimmed[hashes.len()..].trim().to_string();
                if !heading_text.is_empty() {
                    if title.is_none() && hashes.len() == 1 {
                        title = Some(heading_text.clone());
                    }
                    headings.push(Heading {
                        level: hashes.len() as u8,
                        text: heading_text,
                        line: idx + 1,
                    });
                }
            }
        }

        if let Some(cap) = callout_re().captures(line) {
            callouts.push(Callout {
                kind: cap[1].to_lowercase(),
                title: cap[2].trim().to_string(),
                line: idx + 1,
            });
        }

        for cap in inline_tag_re().captures_iter(line) {
            let t = cap[1].to_string();
            // Avoid hex color codes or numeric fragments
            if !t.chars().all(|c| c.is_ascii_hexdigit()) {
                tag_set.insert(t);
            }
        }
    }

    // Extract wikilinks
    let mut wikilinks = Vec::new();
    for cap in wikilink_re().captures_iter(&sanitized_body) {
        let inner = cap[1].trim();
        let (target_and_heading, alias) = match inner.split_once('|') {
            Some((l, r)) => (l.trim(), Some(r.trim().to_string())),
            None => (inner, None),
        };
        let (target, heading) = match target_and_heading.split_once('#') {
            Some((l, r)) => (l.trim().to_string(), Some(r.trim().to_string())),
            None => (target_and_heading.to_string(), None),
        };
        if !target.is_empty() {
            wikilinks.push(Wikilink {
                target,
                heading,
                alias,
            });
        }
    }

    let fallback_title = rel_path
        .rsplit('/')
        .next()
        .unwrap_or(rel_path)
        .trim_end_matches(".md")
        .replace('-', " ");

    let folder = match rel_path.split_once('/') {
        Some((top, _)) => top.to_string(),
        None => "(root)".to_string(),
    };

    let is_context_contract = rel_path.ends_with("CONTEXT.md");
    let word_count = sanitized_body.split_whitespace().count();
    let content_hash = hash_bytes(raw_content.as_bytes());

    Note {
        id: id.unwrap_or_else(|| rel_path.trim_end_matches(".md").to_string()),
        rel_path: rel_path.to_string(),
        abs_path: abs_path.to_path_buf(),
        folder,
        title: title.unwrap_or(fallback_title),
        aliases,
        note_type,
        status,
        tags: tag_set.into_iter().collect(),
        sources,
        agents,
        updated,
        frontmatter_raw,
        body,
        body_plain: sanitized_body,
        wikilinks,
        headings,
        callouts,
        has_secret_blocks,
        is_encrypted_file: false,
        is_context_contract,
        content_hash,
        word_count,
        modified_ts,
    }
}

pub fn make_encrypted_note_stub(
    rel_path: &str,
    abs_path: &Path,
    raw_bytes: &[u8],
    modified_ts: i64,
) -> Note {
    let title = rel_path
        .rsplit('/')
        .next()
        .unwrap_or(rel_path)
        .trim_end_matches(".cvec")
        .trim_end_matches(".md")
        .to_string();

    let folder = match rel_path.split_once('/') {
        Some((top, _)) => top.to_string(),
        None => "(root)".to_string(),
    };

    Note {
        id: rel_path.to_string(),
        rel_path: rel_path.to_string(),
        abs_path: abs_path.to_path_buf(),
        folder,
        title: format!("🔒 {}", title),
        aliases: Vec::new(),
        note_type: Some("encrypted".to_string()),
        status: Some("encrypted".to_string()),
        tags: vec!["encrypted".to_string()],
        sources: Vec::new(),
        agents: Vec::new(),
        updated: None,
        frontmatter_raw: None,
        body: "This note is encrypted with XChaCha20-Poly1305. Unlock the Vault to read or decrypt it.".to_string(),
        body_plain: String::new(),
        wikilinks: Vec::new(),
        headings: Vec::new(),
        callouts: Vec::new(),
        has_secret_blocks: true,
        is_encrypted_file: true,
        is_context_contract: false,
        content_hash: hash_bytes(raw_bytes),
        word_count: 0,
        modified_ts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn parses_frontmatter_wikilinks_and_strips_secrets() {
        let md = r#"---
id: kb-2026-test
title: Rust TUI Architecture
aliases: ["TUI", "Courvee"]
type: knowledge
tags: [projetos/courvee, tipo/knowledge]
status: canonical
updated: 2026-12-17
---

# Rust TUI Architecture

Links to [[home]] and [[40-memory/INDEX|Memory Index]] and [[rust#Async]].

> [!warning] Never leak secrets

```secret
ENC_V1:AAAAABBBBBCCCCC
```

Extra #inline/tag here.
"#;
        let note = parse_markdown_note(
            "20-knowledge/rust-tui.md",
            &PathBuf::from("/tmp/20-knowledge/rust-tui.md"),
            md,
            1000,
        );
        assert_eq!(note.id, "kb-2026-test");
        assert_eq!(note.title, "Rust TUI Architecture");
        assert_eq!(note.aliases, vec!["TUI", "Courvee"]);
        assert_eq!(note.note_type.as_deref(), Some("knowledge"));
        assert!(note.tags.contains(&"projetos/courvee".to_string()));
        assert!(note.tags.contains(&"inline/tag".to_string()));
        assert_eq!(note.wikilinks.len(), 3);
        assert_eq!(note.wikilinks[1].target, "40-memory/INDEX");
        assert_eq!(note.wikilinks[1].alias.as_deref(), Some("Memory Index"));
        assert_eq!(note.callouts.len(), 1);
        assert_eq!(note.callouts[0].kind, "warning");
        assert!(note.has_secret_blocks);
        assert!(!note.body_plain.contains("AAAAABBBBBCCCCC"));
    }
}
