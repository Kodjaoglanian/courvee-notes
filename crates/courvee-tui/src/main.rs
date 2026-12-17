mod anim;
mod app;
mod event;
mod theme;
mod ui;
mod update;

use anyhow::Result;
use clap::{Parser, Subcommand};
use courvee_core::{AppConfig, Vault};
use courvee_index::{Embedder, SearchIndex, SearchMode};
use courvee_llm::LlmClient;
use courvee_mcp::McpServer;
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "courvee-notes",
    version,
    about = "Courvee Notes — Local-first AI Memory, Multimodal Hybrid Search (EmbeddingGemma 2), Knowledge Graph, Encrypted Vault & MCP Server"
)]
struct Cli {
    /// Path to the Markdown vault directory
    #[arg(short, long, global = true)]
    vault: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Launch the interactive animated TUI (default)
    Tui,
    /// Run the native Model Context Protocol (MCP) server over stdio
    Mcp,
    /// Index or rebuild the SQLite FTS5 + vector embeddings index
    Index {
        /// Force full rebuild of all embeddings
        #[arg(short, long)]
        rebuild: bool,
    },
    /// Run a hybrid, semantic, keyword, or tag search from the CLI
    Search {
        query: String,
        #[arg(short, long, default_value = "hybrid")]
        mode: String,
        #[arg(short, long, default_value_t = 10)]
        limit: usize,
    },
    /// Ask the configured LLM a question grounded in your vault (RAG)
    Ask { question: String },
    /// Show vault health statistics (notes, tags, orphans, broken wikilinks)
    Stats,
    /// Download and cache local EmbeddingGemma 2 ONNX models from Hugging Face
    DownloadModel {
        /// Also download the modular Vision Encoder (170M) for cross-modal image search
        #[arg(long, default_value_t = true)]
        vision: bool,
    },
    /// Download and install the latest verified GitHub release binary
    Update,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let config = AppConfig::load_or_default(cli.vault)?;

    match cli.command.unwrap_or(Commands::Tui) {
        Commands::Tui => {
            config.ensure_vault_dirs()?;
            event::run_tui(config).await
        }
        Commands::Mcp => {
            let mut server = McpServer::new(config).await?;
            server.run_stdio().await
        }
        Commands::Index { rebuild } => {
            config.ensure_vault_dirs()?;
            let mut vault = Vault::open(&config.vault_path)?;
            vault.seed_welcome_if_empty()?;
            let index = SearchIndex::open(config.db_path())?;
            let embedder = Embedder::from_config(&config.embeddings, None)?;
            println!(
                "Indexing {} notes using provider `{}`...",
                vault.notes.len(),
                embedder.provider_id
            );
            let stats = index
                .sync_vault(&vault, &embedder, &config.embeddings, rebuild)
                .await?;
            println!(
                "Done! Indexed {} notes ({} chunks). Updated: {}, Removed: {}.",
                stats.indexed_notes, stats.total_chunks, stats.updated_count, stats.removed_count
            );
            Ok(())
        }
        Commands::Search { query, mode, limit } => {
            config.ensure_vault_dirs()?;
            let vault = Vault::open(&config.vault_path)?;
            let index = SearchIndex::open(config.db_path())?;
            let embedder = Embedder::from_config(&config.embeddings, None)?;
            let _ = index
                .sync_vault(&vault, &embedder, &config.embeddings, false)
                .await;
            let search_mode = match mode.to_lowercase().as_str() {
                "semantic" | "vector" => SearchMode::Semantic,
                "keyword" | "bm25" => SearchMode::Keyword,
                "tag" => SearchMode::Tag,
                _ => SearchMode::Hybrid,
            };
            let hits = index
                .search(&vault, &embedder, &query, search_mode, limit)
                .await?;
            if hits.is_empty() {
                println!("No matches for `{query}`.");
            } else {
                for (i, h) in hits.iter().enumerate() {
                    println!(
                        "{:>2}. {} [{}] (score {:.3} | bm25 {:.2} | vec {:.2})\n    {}\n",
                        i + 1,
                        h.title,
                        h.rel_path,
                        h.score,
                        h.bm25_score,
                        h.vector_score,
                        h.snippet
                    );
                }
            }
            Ok(())
        }
        Commands::Ask { question } => {
            config.ensure_vault_dirs()?;
            let vault = Vault::open(&config.vault_path)?;
            let index = SearchIndex::open(config.db_path())?;
            let embedder = Embedder::from_config(&config.embeddings, None)?;
            let _ = index
                .sync_vault(&vault, &embedder, &config.embeddings, false)
                .await;
            let llm = LlmClient::new(config.llm.clone(), None);
            let ans = llm
                .ask_vault(&vault, &index, &embedder, &question, &[])
                .await?;
            println!("{}\n", ans.answer);
            if !ans.citations.is_empty() {
                println!("Sources:");
                for c in ans.citations {
                    println!("  - [[{}]] ({})", c.rel_path, c.title);
                }
            }
            Ok(())
        }
        Commands::Stats => {
            config.ensure_vault_dirs()?;
            let vault = Vault::open(&config.vault_path)?;
            let stats = vault.stats();
            println!("Vault: {}", config.vault_path.display());
            println!("  Notes:           {}", stats.total_notes);
            println!("  Media assets:    {}", stats.total_assets);
            println!("  Words:           {}", stats.total_words);
            println!("  Wikilinks:       {}", stats.total_links);
            println!("  Unique tags:     {}", stats.total_tags);
            println!("  Encrypted files: {}", stats.encrypted_files);
            println!("  Orphan notes:    {}", stats.orphan_notes);
            println!("  Broken links:    {}", stats.broken_links);
            Ok(())
        }
        Commands::DownloadModel { vision } => {
            println!(
                "Downloading EmbeddingGemma 2 ONNX ({}) [vision={vision}]...",
                config.embeddings.model
            );
            let model_repo = config.embeddings.model.clone();
            let paths = tokio::task::spawn_blocking(move || {
                courvee_index::download_gemma2_models(&model_repo, vision, true)
            })
            .await??;
            println!("Cached tokenizer:  {}", paths.tokenizer.display());
            println!("Cached text model: {}", paths.text_model.display());
            if let Some(vp) = paths.vision_model {
                println!("Cached vision:     {}", vp.display());
            }
            println!("Ready! Run `courvee-notes index --rebuild` to embed your vault.");
            Ok(())
        }
        Commands::Update => update::self_update().await,
    }
}
