use anyhow::Result;
use courvee_core::{AppConfig, McpSecretPolicy, Vault};
use courvee_crypto::{KdfParams, SecretsVault};
use courvee_index::{Embedder, SearchIndex, SearchMode};
use courvee_llm::LlmClient;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{self, AsyncBufReadExt, AsyncWriteExt, BufReader};

#[derive(Debug, Deserialize)]
struct JsonRpcRequest {
    #[allow(dead_code)]
    jsonrpc: Option<String>,
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

#[derive(Debug, Serialize)]
struct JsonRpcResponse {
    jsonrpc: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<Value>,
}

pub struct McpServer {
    config: AppConfig,
    vault: Vault,
    index: SearchIndex,
    embedder: Embedder,
    secrets: SecretsVault,
}

impl McpServer {
    pub async fn new(config: AppConfig) -> Result<Self> {
        config.ensure_vault_dirs()?;
        let vault = Vault::open(&config.vault_path)?;
        let index = SearchIndex::open(config.db_path())?;
        let embedder = Embedder::from_config(&config.embeddings, None)?;
        let _ = index
            .sync_vault(&vault, &embedder, &config.embeddings, false)
            .await;

        let (m, i, p) = config.security.kdf_profile.params();
        let secrets = SecretsVault::new_locked(
            config.secrets_vault_path(),
            KdfParams {
                mem_kib: m,
                iterations: i,
                parallelism: p,
            },
        );

        Ok(Self {
            config,
            vault,
            index,
            embedder,
            secrets,
        })
    }

    pub async fn run_stdio(&mut self) -> Result<()> {
        let stdin = BufReader::new(io::stdin());
        let mut lines = stdin.lines();
        let mut stdout = io::stdout();

        while let Some(line) = lines.next_line().await? {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let req: JsonRpcRequest = match serde_json::from_str(trimmed) {
                Ok(r) => r,
                Err(e) => {
                    let resp = JsonRpcResponse {
                        jsonrpc: "2.0",
                        id: None,
                        result: None,
                        error: Some(json!({ "code": -32700, "message": format!("Parse error: {e}") })),
                    };
                    let out = serde_json::to_string(&resp)? + "\n";
                    stdout.write_all(out.as_bytes()).await?;
                    stdout.flush().await?;
                    continue;
                }
            };

            // Notifications have no id and expect no response
            if req.id.is_none() {
                continue;
            }

            let resp = self.handle_request(req).await;
            let out = serde_json::to_string(&resp)? + "\n";
            stdout.write_all(out.as_bytes()).await?;
            stdout.flush().await?;
        }
        Ok(())
    }

    async fn handle_request(&mut self, req: JsonRpcRequest) -> JsonRpcResponse {
        let id = req.id.clone();
        match req.method.as_str() {
            "initialize" => JsonRpcResponse {
                jsonrpc: "2.0",
                id,
                result: Some(json!({
                    "protocolVersion": "2024-11-05",
                    "capabilities": {
                        "tools": { "listChanged": false },
                        "resources": { "subscribe": false, "listChanged": false }
                    },
                    "serverInfo": {
                        "name": "courvee-notes",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                })),
                error: None,
            },
            "ping" => JsonRpcResponse {
                jsonrpc: "2.0",
                id,
                result: Some(json!({})),
                error: None,
            },
            "tools/list" => JsonRpcResponse {
                jsonrpc: "2.0",
                id,
                result: Some(json!({ "tools": Self::tool_definitions() })),
                error: None,
            },
            "resources/list" => {
                let resources: Vec<Value> = self
                    .vault
                    .notes
                    .iter()
                    .filter(|n| !n.is_encrypted_file)
                    .take(200)
                    .map(|n| {
                        json!({
                            "uri": format!("courvee://note/{}", n.rel_path),
                            "name": n.title,
                            "mimeType": "text/markdown"
                        })
                    })
                    .collect();
                JsonRpcResponse {
                    jsonrpc: "2.0",
                    id,
                    result: Some(json!({ "resources": resources })),
                    error: None,
                }
            }
            "resources/read" => {
                let uri = req.params.get("uri").and_then(|v| v.as_str()).unwrap_or("");
                let rel = uri.strip_prefix("courvee://note/").unwrap_or(uri);
                match self.vault.resolve_note(rel) {
                    Some(note) if !note.is_encrypted_file => JsonRpcResponse {
                        jsonrpc: "2.0",
                        id,
                        result: Some(json!({
                            "contents": [{
                                "uri": uri,
                                "mimeType": "text/markdown",
                                "text": note.body_plain
                            }]
                        })),
                        error: None,
                    },
                    _ => JsonRpcResponse {
                        jsonrpc: "2.0",
                        id,
                        result: None,
                        error: Some(json!({ "code": -32002, "message": "Note not found or encrypted" })),
                    },
                }
            }
            "tools/call" => {
                let name = req.params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let args = req.params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                match self.call_tool(name, args).await {
                    Ok(text) => JsonRpcResponse {
                        jsonrpc: "2.0",
                        id,
                        result: Some(json!({
                            "content": [{ "type": "text", "text": text }]
                        })),
                        error: None,
                    },
                    Err(e) => JsonRpcResponse {
                        jsonrpc: "2.0",
                        id,
                        result: Some(json!({
                            "isError": true,
                            "content": [{ "type": "text", "text": format!("Error: {e}") }]
                        })),
                        error: None,
                    },
                }
            }
            other => JsonRpcResponse {
                jsonrpc: "2.0",
                id,
                result: None,
                error: Some(json!({ "code": -32601, "message": format!("Method not found: {other}") })),
            },
        }
    }

    fn tool_definitions() -> Value {
        json!([
            {
                "name": "search_notes",
                "description": "Hybrid semantic + keyword (BM25) + graph-boosted search across the Markdown knowledge base.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Natural language query, keywords, or tag" },
                        "mode": { "type": "string", "enum": ["hybrid", "semantic", "keyword", "tag"], "default": "hybrid" },
                        "limit": { "type": "integer", "default": 10 }
                    },
                    "required": ["query"]
                }
            },
            {
                "name": "read_note",
                "description": "Read a note by relative path, filename stem, or alias. Returns metadata, sanitized body (secrets stripped), backlinks, and outgoing wikilinks.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "target": { "type": "string", "description": "Relative path (e.g. 20-knowledge/rust.md), stem, or alias" }
                    },
                    "required": ["target"]
                }
            },
            {
                "name": "write_note",
                "description": "Create or update a Markdown note in the vault and incrementally re-index it.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "rel_path": { "type": "string", "description": "Relative path ending in .md (e.g. 00-inbox/2026-12-17-idea.md)" },
                        "content": { "type": "string", "description": "Full Markdown content including YAML frontmatter" }
                    },
                    "required": ["rel_path", "content"]
                }
            },
            {
                "name": "list_notes",
                "description": "List notes in the vault with optional filtering by folder, tag, type, or status.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "folder": { "type": "string" },
                        "tag": { "type": "string" },
                        "note_type": { "type": "string" },
                        "limit": { "type": "integer", "default": 50 }
                    }
                }
            },
            {
                "name": "graph_neighbors",
                "description": "Inspect the knowledge graph around a note: outgoing wikilinks, backlinks, 2-hop neighbors, and semantically related notes.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "target": { "type": "string", "description": "Note path, stem, or alias" },
                        "limit": { "type": "integer", "default": 12 }
                    },
                    "required": ["target"]
                }
            },
            {
                "name": "vault_stats",
                "description": "Return vault health metrics: note counts by folder/type, tags, orphan notes, broken wikilinks, and index status.",
                "inputSchema": { "type": "object", "properties": {} }
            },
            {
                "name": "ask_vault",
                "description": "Answer a question grounded in the vault using hybrid RAG and the configured LLM.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "question": { "type": "string" }
                    },
                    "required": ["question"]
                }
            },
            {
                "name": "list_secrets_metadata",
                "description": "Check encrypted vault status and (if allowed by security policy) list secret metadata without exposing plaintext values.",
                "inputSchema": { "type": "object", "properties": {} }
            }
        ])
    }

    async fn call_tool(&mut self, name: &str, args: Value) -> Result<String> {
        match name {
            "search_notes" => {
                let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
                let mode = match args.get("mode").and_then(|v| v.as_str()).unwrap_or("hybrid") {
                    "semantic" => SearchMode::Semantic,
                    "keyword" => SearchMode::Keyword,
                    "tag" => SearchMode::Tag,
                    _ => SearchMode::Hybrid,
                };
                let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(10) as usize;
                let hits = self
                    .index
                    .search(&self.vault, &self.embedder, query, mode, limit)
                    .await?;
                Ok(serde_json::to_string_pretty(&hits)?)
            }
            "read_note" => {
                let target = args.get("target").and_then(|v| v.as_str()).unwrap_or("");
                let note = self
                    .vault
                    .resolve_note(target)
                    .ok_or_else(|| anyhow::anyhow!("Note not found: {target}"))?;
                if note.is_encrypted_file {
                    return Err(anyhow::anyhow!(
                        "Note `{}` is encrypted (.md.cvec) and cannot be read over MCP.",
                        note.rel_path
                    ));
                }
                let out = json!({
                    "rel_path": note.rel_path,
                    "title": note.title,
                    "type": note.note_type,
                    "status": note.status,
                    "tags": note.tags,
                    "aliases": note.aliases,
                    "updated": note.updated,
                    "outgoing_links": self.vault.graph.outgoing_of(&note.rel_path),
                    "backlinks": self.vault.graph.backlinks_of(&note.rel_path),
                    "body": note.body_plain
                });
                Ok(serde_json::to_string_pretty(&out)?)
            }
            "write_note" => {
                let rel_path = args
                    .get("rel_path")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| anyhow::anyhow!("Missing rel_path"))?;
                let content = args
                    .get("content")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| anyhow::anyhow!("Missing content"))?;
                if !rel_path.ends_with(".md") {
                    return Err(anyhow::anyhow!("rel_path must end with .md"));
                }
                self.vault.write_note(rel_path, content)?;
                let stats = self
                    .index
                    .sync_vault(&self.vault, &self.embedder, &self.config.embeddings, false)
                    .await?;
                Ok(serde_json::to_string_pretty(&json!({
                    "saved": rel_path,
                    "indexed_notes": stats.indexed_notes
                }))?)
            }
            "list_notes" => {
                let folder = args.get("folder").and_then(|v| v.as_str());
                let tag = args.get("tag").and_then(|v| v.as_str());
                let note_type = args.get("note_type").and_then(|v| v.as_str());
                let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(50) as usize;

                let items: Vec<Value> = self
                    .vault
                    .notes
                    .iter()
                    .filter(|n| folder.map(|f| n.folder == f).unwrap_or(true))
                    .filter(|n| {
                        tag.map(|t| n.tags.iter().any(|nt| nt.contains(t)))
                            .unwrap_or(true)
                    })
                    .filter(|n| {
                        note_type
                            .map(|nt| n.note_type.as_deref() == Some(nt))
                            .unwrap_or(true)
                    })
                    .take(limit)
                    .map(|n| {
                        json!({
                            "rel_path": n.rel_path,
                            "title": n.title,
                            "type": n.note_type,
                            "status": n.status,
                            "tags": n.tags,
                            "encrypted": n.is_encrypted_file
                        })
                    })
                    .collect();
                Ok(serde_json::to_string_pretty(&items)?)
            }
            "graph_neighbors" => {
                let target = args.get("target").and_then(|v| v.as_str()).unwrap_or("");
                let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(12) as usize;
                let note = self
                    .vault
                    .resolve_note(target)
                    .ok_or_else(|| anyhow::anyhow!("Note not found: {target}"))?;
                let related = self.index.related_notes(&self.vault, &note.rel_path, limit);
                let out = json!({
                    "note": note.rel_path,
                    "outgoing": self.vault.graph.outgoing_of(&note.rel_path),
                    "backlinks": self.vault.graph.backlinks_of(&note.rel_path),
                    "neighborhood": self.vault.graph.neighborhood(&note.rel_path, limit),
                    "semantically_related": related
                });
                Ok(serde_json::to_string_pretty(&out)?)
            }
            "vault_stats" => {
                let stats = self.vault.stats();
                let idx_stats = self.index.stats()?;
                Ok(serde_json::to_string_pretty(&json!({
                    "vault": stats,
                    "index": idx_stats,
                    "broken_links": self.vault.graph.broken_links.iter().take(25).collect::<Vec<_>>()
                }))?)
            }
            "ask_vault" => {
                let q = args
                    .get("question")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| anyhow::anyhow!("Missing question"))?;
                let llm = LlmClient::new(self.config.llm.clone(), None);
                let ans = llm
                    .ask_vault(&self.vault, &self.index, &self.embedder, q, &[])
                    .await?;
                Ok(serde_json::to_string_pretty(&ans)?)
            }
            "list_secrets_metadata" => match self.config.security.mcp_secret_policy {
                McpSecretPolicy::Deny => Err(anyhow::anyhow!(
                    "Access denied by security.mcp_secret_policy = deny"
                )),
                McpSecretPolicy::MetadataOnly | McpSecretPolicy::ExplicitUnlock => {
                    Ok(serde_json::to_string_pretty(&json!({
                        "vault_exists": self.secrets.exists(),
                        "unlocked": self.secrets.is_unlocked(),
                        "policy": self.config.security.mcp_secret_policy,
                        "note": "Master password unlock is interactive-only in TUI/CLI; secret values are never leaked over MCP."
                    }))?)
                }
            },
            other => Err(anyhow::anyhow!("Unknown tool: {other}")),
        }
    }
}

pub fn generate_mcp_client_snippet(vault_path: &std::path::Path) -> String {
    serde_json::to_string_pretty(&json!({
        "mcpServers": {
            "courvee-notes": {
                "command": "courvee-notes",
                "args": ["mcp", "--vault", vault_path.to_string_lossy()]
            }
        }
    }))
    .unwrap_or_default()
}
