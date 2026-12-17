# Courvee Notes

[![CI](https://github.com/Kodjaoglanian/courvee-notes/actions/workflows/ci.yml/badge.svg)](https://github.com/Kodjaoglanian/courvee-notes/actions/workflows/ci.yml)
[![Release](https://github.com/Kodjaoglanian/courvee-notes/actions/workflows/release.yml/badge.svg)](https://github.com/Kodjaoglanian/courvee-notes/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

**Local-first AI memory, hybrid semantic search, interactive 2D knowledge graph, zero-trust encrypted vault, native MCP server, and smooth 60fps Rust TUI for Markdown knowledge bases.**

Courvee Notes turns any Markdown folder (Obsidian vaults, Zettelkasten, agent-driven knowledge bundles, or plain docs) into a fast, intelligent memory system for both **humans** and **AI agents** — while keeping your `.md` files 100% portable and Git-friendly.

---

## Install (One-Liner)

### Linux / macOS

```bash
curl -fsSL https://github.com/Kodjaoglanian/courvee-notes/releases/latest/download/install.sh | bash
```

### Windows (PowerShell)

```powershell
irm https://github.com/Kodjaoglanian/courvee-notes/releases/latest/download/install.ps1 | iex
```

Both installers automatically verify the binary against the release `SHA256SUMS` manifest before installing.

### Self-Update

```bash
courvee-notes update
```

### Build from Source

```bash
git clone https://github.com/Kodjaoglanian/courvee-notes.git
cd courvee-notes
cargo build --release
./target/release/courvee-notes --vault /path/to/your/vault
```

---

## Features

- **Markdown-First Architecture**: Plain `.md` files remain the source of truth (YAML frontmatter, hierarchical tags, `[[wikilinks]]`, aliases, Obsidian callouts, `CONTEXT.md` contracts). The derived SQLite + FTS5 + vector index lives in `.courvee/index.db` (auto-gitignored).
- **Multimodal Hybrid Search (`google/embeddinggemma-2`)**:
  - Native Rust ONNX Runtime integration for **Google EmbeddingGemma 2** (`onnx-community/embeddinggemma-2-ONNX`) — unified vector space across **text, code, and vault images** (`.png`, `.jpg`, `.webp`), with **Matryoshka Representation Learning (MRL)** (`768d`, `512d`, `256d`, `128d`) and official task-steered retrieval prompts.
  - Fuses **SQLite FTS5 (BM25)** + **Vector Similarity** + **Knowledge Graph Centrality** via Reciprocal Rank Fusion (RRF).
  - Also supports `fastembed` ONNX models, instant zero-download local hashing, Ollama, and OpenAI-compatible endpoints.
- **Interactive 2D Knowledge Graph**: Braille high-resolution Canvas graph in the terminal with animated spring physics, 1-hop & 2-hop neighborhood navigation, backlinks, outgoing links, and semantically related note discovery.
- **AI Memory (RAG)**: Ask questions grounded in your vault using OpenAI-compatible APIs, Anthropic Claude, or local Ollama — with `[[wikilink]]` citations and zero secret leakage.
- **Zero-Trust Encrypted Vault**:
  - **Argon2id + XChaCha20-Poly1305 (AEAD)** with `ZeroizeOnDrop` memory hygiene.
  - Structured Credential Manager (`.courvee-vault.cvec`, safe to commit to Git) for API keys, logins, env vars, SSH tokens, and secret notes.
  - Whole-file note encryption (`.md` ↔ `.md.cvec`) and inline ` ```secret``` ` blocks (automatically stripped from search indexes and LLMs).
  - Live password strength meter, random password generator (`Ctrl+G`), auto-lock timer, and auto-clearing sensitive clipboard.
- **Native MCP Server (`courvee mcp`)**: JSON-RPC 2.0 over stdio exposing `search_notes`, `read_note`, `write_note`, `list_notes`, `graph_neighbors`, `vault_stats`, `ask_vault`, and policy-gated `list_secrets_metadata`.
- **Animated 60fps Rust TUI (`ratatui`)**: Smooth transitions, glowing focus borders, floating animated toasts, 6 live-preview color themes (*Tokyo Night*, *Catppuccin Mocha*, *Gruvbox*, *Nord*, *Rosé Pine*, *Monochrome*), Command Palette (`Ctrl+P`), seamless `$EDITOR` integration, and a full interactive Settings & Encryption Configuration page.

---

## Quick Start

```bash
# Launch the animated TUI on your vault (or a starter vault if omitted)
courvee-notes --vault /path/to/your/vault

# Pre-download Google EmbeddingGemma 2 multimodal ONNX models (text + vision)
courvee-notes download-model

# Index / rebuild multimodal embeddings from CLI
courvee-notes --vault /path/to/your/vault index --rebuild

# Hybrid search across notes & images from CLI
courvee-notes --vault /path/to/your/vault search "architecture decisions"

# Ask your vault (RAG)
courvee-notes --vault /path/to/your/vault ask "What are our security rules?"

# Vault health stats (notes, media assets, tags, orphans, broken wikilinks)
courvee-notes --vault /path/to/your/vault stats

# Self-update to the latest GitHub release
courvee-notes update
```

## MCP Client Configuration

Add Courvee Notes to Antigravity, Claude Desktop, Cursor, or any MCP-compatible agent (or copy it directly from **Settings `[6]` → Copy MCP Client JSON Config**):

```json
{
  "mcpServers": {
    "courvee-notes": {
      "command": "courvee-notes",
      "args": ["mcp", "--vault", "/path/to/your/vault"]
    }
  }
}
```

## Keybindings

| Key | Action |
|---|---|
| `1` – `6` | Switch tabs: Explorer, Search, Graph, AI Memory, Vault, Settings |
| `[` / `]` / `Shift+Tab` | Previous / next tab |
| `/` | Jump directly to Hybrid Search |
| `Ctrl+P` / `Ctrl+K` | Command Palette (notes & actions) |
| `n` | Create a new Markdown note from template |
| `e` | Open active note in `$EDITOR` (auto-reloads & re-indexes on return) |
| `r` | Reload vault from disk & sync index |
| `j` / `k` / `↑` / `↓` | Navigate or smooth-scroll |
| `h` / `l` / `Tab` | Switch panes in Explorer |
| `Space` / `y` / `a` / `x` / `L` | Vault: Reveal secret / Copy (auto-clear) / Add / Encrypt note / Lock |
| `?` | Help overlay |
| `q` / `Ctrl+C` | Quit |

## Workspace Structure

```text
crates/
├── courvee-core    # Markdown/frontmatter/wikilink parser, vault, knowledge graph, config
├── courvee-crypto  # Argon2id + XChaCha20-Poly1305 vault, .md.cvec & inline secret blocks
├── courvee-index   # SQLite FTS5 + native ONNX/hash/Ollama/OpenAI embeddings + RRF hybrid search
├── courvee-llm     # Pluggable OpenAI / Anthropic / Ollama RAG client
├── courvee-mcp     # Native Model Context Protocol (MCP) stdio server
└── courvee-tui     # Clap CLI + 60fps animated Ratatui TUI + verified self-updater
```

## License

MIT
