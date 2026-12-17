# Changelog

All notable changes to **Courvee Notes** are documented in this file.

## [0.2.7] - 2026-12-17

### Fixed
- **Config Path Isolation**: Moved global configuration directory from `~/.config/courvee/config.toml` to `~/.config/courvee-notes/config.toml` (with automatic one-time migration if a legacy `courvee-notes` config is found), avoiding any collision with the `courvee` CLI.

## [0.2.6] - 2026-12-17

### Added
- **Real-Time AI Streaming & Collapsible Thinking Trace**: Stream live RAG status, retrieved vault notes, reasoning/thinking tokens (`reasoning_content` & `<think>...</think>`), and answer tokens in real time. Toggle the **💭 Thinking & Context** drawer anytime with `Ctrl+T` (or `t` in scroll mode).
- **Rich Markdown Rendering in AI Chat**: Renders headings, `**bold**`, `` `inline code` ``, fenced code blocks, styled `| tables |`, `> blockquotes`, bullet lists, and `[[wikilinks]]`.

## [0.2.5] - 2026-12-17

### Fixed
- **Local LLM / Reasoning Models**: Fall back to `reasoning_content` when `message.content` is empty, surface a clear error if a model returns an empty completion, and trim RAG excerpts to 1000 chars per note so small-context local models (4K–8K) don't overflow.
- **AI Chat Auto-Scroll**: Automatically keep the latest AI response visible at the bottom of the chat pane while typing.

## [0.2.4] - 2026-12-17

### Fixed
- **LLM API Key Resolution**: `LlmClient` now accepts literal API keys pasted into the `LLM API Key Env Var` setting (in addition to env var names and Vault `llm-api-key` entries) and allows unauthenticated requests to local OpenAI-compatible servers (`localhost`, `127.0.0.1`, `0.0.0.0`).

## [0.2.3] - 2026-12-17

### Fixed
- **TUI Rendering**: Disabled `hf-hub` (`indicatif`) terminal progress bars during background EmbeddingGemma 2 model downloads in TUI mode (`ApiBuilder::new().with_progress(false)`), preventing screen corruption while keeping progress bars enabled in CLI `courvee-notes download-model`.

## [0.2.2] - 2026-12-17

### Fixed
- **CI/CD**: Switch macOS release runner from `macos-14` to `macos-latest` for `darwin-arm64` builds.

## [0.2.1] - 2026-12-17

### Fixed
- **CI/CD**: Pin `ort = "=2.0.0-rc.9"` and track `Cargo.lock` for reproducible cross-platform release builds.

## [0.2.0] - 2026-12-17

### Added
- **Multimodal Embeddings**: Native Rust ONNX Runtime engine for **Google EmbeddingGemma 2** (`onnx-community/embeddinggemma-2-ONNX`) with unified text + vision vector space, Matryoshka Representation Learning (MRL: `768d`, `512d`, `256d`, `128d`), and `courvee-notes download-model`.
- **CLI Rename**: Renamed binary, release artifacts, and MCP config from `courvee` to `courvee-notes` to avoid collisions.

## [0.1.0] - 2026-12-17

### Added
- **Core Vault & Graph**: Markdown-first parser (YAML frontmatter, hierarchical tags, `[[wikilinks]]`, aliases, callouts, `CONTEXT.md`), backlinks, 2-hop neighborhood, orphan/broken-link detection.
- **Hybrid Search**: SQLite FTS5 (BM25) + vector similarity + knowledge graph centrality (RRF).
- **Zero-Trust Encrypted Vault**: Argon2id + XChaCha20-Poly1305 credential manager (`.courvee-vault.cvec`), whole-note encryption (`.md.cvec`), inline ` ```secret``` ` blocks, auto-lock, and auto-clearing clipboard.
- **AI Memory & MCP**: Pluggable OpenAI / Anthropic / Ollama RAG client and native JSON-RPC 2.0 MCP stdio server.
- **60fps Animated TUI**: 6 themes, 2D Braille Canvas knowledge graph, Command Palette (`Ctrl+P`), `$EDITOR` integration, Settings & Encryption configuration, and verified `update` self-updater.
