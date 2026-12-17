use crate::anim::{AnimState, ToastLevel};
use crate::theme::Palette;
use courvee_core::{AppConfig, Note, Vault};
use courvee_crypto::{KdfParams, SecretCategory, SecretEntry, SecretsVault};
use courvee_index::{Embedder, IndexStats, SearchHit, SearchIndex, SearchMode};
use courvee_llm::{AiStreamEvent, ChatMessage, LlmClient};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Explorer,
    Search,
    Graph,
    AiChat,
    Vault,
    Settings,
}

impl ActiveTab {
    pub const ALL: &'static [ActiveTab] = &[
        ActiveTab::Explorer,
        ActiveTab::Search,
        ActiveTab::Graph,
        ActiveTab::AiChat,
        ActiveTab::Vault,
        ActiveTab::Settings,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::Explorer => "1 Explorer",
            Self::Search => "2 Search",
            Self::Graph => "3 Graph",
            Self::AiChat => "4 AI Memory",
            Self::Vault => "5 Vault",
            Self::Settings => "6 Settings",
        }
    }

    pub fn next(&self) -> Self {
        let idx = Self::ALL.iter().position(|t| t == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn prev(&self) -> Self {
        let idx = Self::ALL.iter().position(|t| t == self).unwrap_or(0);
        Self::ALL[(idx + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExplorerFocus {
    Sidebar,
    Reader,
    Inspector,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Modal {
    None,
    Help,
    CommandPalette {
        query: String,
        selected: usize,
    },
    NewNote {
        rel_path: String,
        title: String,
        note_type: String,
        tags: String,
        field_idx: usize,
    },
    AddSecret {
        title: String,
        category: SecretCategory,
        username: String,
        secret_value: String,
        url: String,
        tags: String,
        notes: String,
        field_idx: usize,
    },
    ChangePassword {
        new_pass: String,
        confirm_pass: String,
        field_idx: usize,
    },
    EditSettingText {
        setting_idx: usize,
        label: String,
        value: String,
    },
}

#[derive(Debug)]
pub enum BgEvent {
    IndexDone(Result<IndexStats, String>),
    SearchDone(String, Result<Vec<SearchHit>, String>),
    AiStream(AiStreamEvent),
    AiDone(Result<(), String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingKind {
    Theme,
    VaultPath,
    EmbeddingProvider,
    EmbeddingModel,
    EmbeddingDim,
    MultimodalAssets,
    EmbeddingBaseUrl,
    EmbeddingChunkSize,
    RebuildIndex,
    LlmProvider,
    LlmModel,
    LlmBaseUrl,
    LlmApiKeyEnv,
    LlmRagTopK,
    KdfProfile,
    AutoLockSecs,
    ClipboardClearSecs,
    McpSecretPolicy,
    ChangeMasterPassword,
    AnimationsToggle,
    GraphLabelsToggle,
    EditorCmd,
    CopyMcpConfig,
}

impl SettingKind {
    pub const ALL: &'static [SettingKind] = &[
        SettingKind::Theme,
        SettingKind::VaultPath,
        SettingKind::EmbeddingProvider,
        SettingKind::EmbeddingModel,
        SettingKind::EmbeddingDim,
        SettingKind::MultimodalAssets,
        SettingKind::EmbeddingBaseUrl,
        SettingKind::EmbeddingChunkSize,
        SettingKind::RebuildIndex,
        SettingKind::LlmProvider,
        SettingKind::LlmModel,
        SettingKind::LlmBaseUrl,
        SettingKind::LlmApiKeyEnv,
        SettingKind::LlmRagTopK,
        SettingKind::KdfProfile,
        SettingKind::AutoLockSecs,
        SettingKind::ClipboardClearSecs,
        SettingKind::McpSecretPolicy,
        SettingKind::ChangeMasterPassword,
        SettingKind::AnimationsToggle,
        SettingKind::GraphLabelsToggle,
        SettingKind::EditorCmd,
        SettingKind::CopyMcpConfig,
    ];

    pub fn section(&self) -> &'static str {
        match self {
            Self::Theme | Self::VaultPath => "General & Appearance",
            Self::EmbeddingProvider
            | Self::EmbeddingModel
            | Self::EmbeddingDim
            | Self::MultimodalAssets
            | Self::EmbeddingBaseUrl
            | Self::EmbeddingChunkSize
            | Self::RebuildIndex => "Embeddings & Hybrid Search",
            Self::LlmProvider
            | Self::LlmModel
            | Self::LlmBaseUrl
            | Self::LlmApiKeyEnv
            | Self::LlmRagTopK => "LLM & AI Memory",
            Self::KdfProfile
            | Self::AutoLockSecs
            | Self::ClipboardClearSecs
            | Self::McpSecretPolicy
            | Self::ChangeMasterPassword => "Encryption & Security",
            Self::AnimationsToggle
            | Self::GraphLabelsToggle
            | Self::EditorCmd
            | Self::CopyMcpConfig => "TUI & MCP Integration",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Theme => "Color Theme",
            Self::VaultPath => "Vault Path",
            Self::EmbeddingProvider => "Embedding Provider",
            Self::EmbeddingModel => "Embedding Model",
            Self::EmbeddingDim => "Vector Dimension (MRL)",
            Self::MultimodalAssets => "Multimodal Assets (Vision/Audio)",
            Self::EmbeddingBaseUrl => "Embedding Base URL",
            Self::EmbeddingChunkSize => "Chunk Size (chars)",
            Self::RebuildIndex => "▶ Rebuild Full Search & Vector Index",
            Self::LlmProvider => "LLM Provider",
            Self::LlmModel => "LLM Model",
            Self::LlmBaseUrl => "LLM Base URL",
            Self::LlmApiKeyEnv => "LLM API Key Env Var",
            Self::LlmRagTopK => "RAG Context Notes (Top-K)",
            Self::KdfProfile => "Argon2id KDF Profile",
            Self::AutoLockSecs => "Vault Auto-Lock (seconds)",
            Self::ClipboardClearSecs => "Clipboard Auto-Clear (seconds)",
            Self::McpSecretPolicy => "MCP Secret Access Policy",
            Self::ChangeMasterPassword => "🔑 Change Vault Master Password",
            Self::AnimationsToggle => "Smooth 60fps Animations",
            Self::GraphLabelsToggle => "Show Knowledge Graph Labels",
            Self::EditorCmd => "External $EDITOR Command",
            Self::CopyMcpConfig => "📋 Copy MCP Client JSON Config",
        }
    }
}

pub struct App {
    pub config: AppConfig,
    pub vault: Vault,
    pub index: SearchIndex,
    pub embedder: Arc<Embedder>,
    pub secrets: SecretsVault,
    pub anim: AnimState,

    pub active_tab: ActiveTab,
    pub modal: Modal,
    pub should_quit: bool,
    pub pending_editor_path: Option<PathBuf>,

    // Explorer state
    pub explorer_focus: ExplorerFocus,
    pub folder_filter: Option<String>,
    pub tag_filter: Option<String>,
    pub filtered_indices: Vec<usize>,
    pub selected_note_pos: usize,
    pub inspector_selected: usize,
    pub decrypted_cache: HashMap<String, String>,
    pub related_cache: Vec<(String, f32)>,

    // Search state
    pub search_query: String,
    pub search_input_active: bool,
    pub search_mode: SearchMode,
    pub search_hits: Vec<SearchHit>,
    pub search_selected: usize,
    pub search_busy: bool,

    // Graph state
    pub graph_selected_node: usize,

    // AI Chat state
    pub ai_messages: Vec<ChatMessage>,
    pub ai_citations: Vec<SearchHit>,
    pub ai_input: String,
    pub ai_input_active: bool,
    pub ai_busy: bool,
    pub ai_status_text: String,
    pub ai_show_thinking: bool,
    pub ai_scroll: u16,

    // Vault / Crypto state
    pub vault_password_input: String,
    pub vault_password_confirm: String,
    pub vault_confirm_focus: bool,
    pub vault_selected: usize,
    pub vault_reveal_secret: bool,
    pub vault_last_activity: Instant,
    pub clipboard_clear_at: Option<Instant>,

    // Settings state
    pub settings_selected: usize,

    // Background indexing & channels
    pub index_busy: bool,
    pub index_stats: IndexStats,
    pub bg_tx: mpsc::UnboundedSender<BgEvent>,
    pub bg_rx: mpsc::UnboundedReceiver<BgEvent>,
}

impl App {
    pub fn new(config: AppConfig) -> anyhow::Result<Self> {
        let mut vault = Vault::open(&config.vault_path)?;
        let seeded = vault.seed_welcome_if_empty()?;
        let index = SearchIndex::open(config.db_path())?;
        let index_stats = index.stats().unwrap_or_default();

        // Start with instant hash embedder so TUI boots in <50ms; ONNX loads in background if configured
        let embedder = Arc::new(Embedder::fast_hash());
        let (m, i, p) = config.security.kdf_profile.params();
        let secrets = SecretsVault::new_locked(
            config.secrets_vault_path(),
            KdfParams {
                mem_kib: m,
                iterations: i,
                parallelism: p,
            },
        );

        let (bg_tx, bg_rx) = mpsc::unbounded_channel();
        let mut app = Self {
            config,
            vault,
            index,
            embedder,
            secrets,
            anim: AnimState::default(),
            active_tab: ActiveTab::Explorer,
            modal: Modal::None,
            should_quit: false,
            pending_editor_path: None,
            explorer_focus: ExplorerFocus::Sidebar,
            folder_filter: None,
            tag_filter: None,
            filtered_indices: Vec::new(),
            selected_note_pos: 0,
            inspector_selected: 0,
            decrypted_cache: HashMap::new(),
            related_cache: Vec::new(),
            search_query: String::new(),
            search_input_active: true,
            search_mode: SearchMode::Hybrid,
            search_hits: Vec::new(),
            search_selected: 0,
            search_busy: false,
            graph_selected_node: 0,
            ai_messages: vec![ChatMessage {
                role: "assistant".to_string(),
                content: "Welcome to Courvee AI Memory! Ask anything about your vault, or press `Ctrl+S` to summarize the active note.".to_string(),
                thinking: None,
                retrieved_notes: Vec::new(),
            }],
            ai_citations: Vec::new(),
            ai_input: String::new(),
            ai_input_active: true,
            ai_busy: false,
            ai_status_text: String::new(),
            ai_show_thinking: false,
            ai_scroll: 0,
            vault_password_input: String::new(),
            vault_password_confirm: String::new(),
            vault_confirm_focus: false,
            vault_selected: 0,
            vault_reveal_secret: false,
            vault_last_activity: Instant::now(),
            clipboard_clear_at: None,
            settings_selected: 0,
            index_busy: false,
            index_stats,
            bg_tx,
            bg_rx,
        };

        app.rebuild_filtered_notes();
        app.refresh_active_note_context();

        if seeded {
            app.anim.push_toast(
                "Seeded starter vault with welcome notes!",
                ToastLevel::Success,
            );
        } else {
            app.anim.push_toast(
                format!("Loaded {} notes from vault", app.vault.notes.len()),
                ToastLevel::Info,
            );
        }

        if app.config.embeddings.auto_index {
            app.trigger_index(false);
        }

        Ok(app)
    }

    pub fn palette(&self) -> Palette {
        Palette::from_theme(self.config.theme)
    }

    pub fn switch_tab(&mut self, tab: ActiveTab) {
        if self.active_tab != tab {
            self.active_tab = tab;
            self.anim.trigger_tab_transition();
            if tab == ActiveTab::Graph {
                self.rebuild_graph_for_current();
            }
        }
    }

    pub fn current_note(&self) -> Option<&Note> {
        let idx = *self.filtered_indices.get(self.selected_note_pos)?;
        self.vault.notes.get(idx)
    }

    pub fn rebuild_filtered_notes(&mut self) {
        self.filtered_indices = self
            .vault
            .notes
            .iter()
            .enumerate()
            .filter(|(_, n)| {
                self.folder_filter
                    .as_ref()
                    .map(|f| &n.folder == f)
                    .unwrap_or(true)
            })
            .filter(|(_, n)| {
                self.tag_filter
                    .as_ref()
                    .map(|t| n.tags.iter().any(|nt| nt == t))
                    .unwrap_or(true)
            })
            .map(|(i, _)| i)
            .collect();

        if self.selected_note_pos >= self.filtered_indices.len() {
            self.selected_note_pos = self.filtered_indices.len().saturating_sub(1);
        }
    }

    pub fn select_note_by_path(&mut self, rel_path: &str) {
        if let Some(pos) = self
            .filtered_indices
            .iter()
            .position(|&idx| self.vault.notes[idx].rel_path == rel_path)
        {
            self.selected_note_pos = pos;
        } else {
            // Clear filters so the note is visible
            self.folder_filter = None;
            self.tag_filter = None;
            self.rebuild_filtered_notes();
            if let Some(pos) = self
                .filtered_indices
                .iter()
                .position(|&idx| self.vault.notes[idx].rel_path == rel_path)
            {
                self.selected_note_pos = pos;
            }
        }
        self.anim.scroll_target = 0.0;
        self.anim.scroll_current = 0.0;
        self.refresh_active_note_context();
    }

    pub fn refresh_active_note_context(&mut self) {
        let Some(note) = self.current_note().cloned() else {
            self.related_cache.clear();
            return;
        };
        self.related_cache = self.index.related_notes(&self.vault, &note.rel_path, 6);
        if note.is_encrypted_file && self.secrets.is_unlocked() {
            if let Ok(plain) = self.secrets.decrypt_note_file_in_memory(&note.abs_path) {
                self.decrypted_cache.insert(note.rel_path.clone(), plain);
            }
        }
        if self.active_tab == ActiveTab::Graph {
            self.rebuild_graph_for_current();
        }
    }

    pub fn rebuild_graph_for_current(&mut self) {
        let Some(note) = self.current_note().cloned() else {
            self.anim.graph_nodes.clear();
            self.anim.graph_edges.clear();
            return;
        };
        let raw_neighbors = self.vault.graph.neighborhood(&note.rel_path, 16);
        let neighbors: Vec<(String, String, u8)> = raw_neighbors
            .iter()
            .filter_map(|(p, hop)| {
                let n = self.vault.get_note(p)?;
                Some((p.clone(), n.title.clone(), *hop))
            })
            .collect();

        let mut edges = Vec::new();
        let all_paths: Vec<String> = std::iter::once(note.rel_path.clone())
            .chain(neighbors.iter().map(|(p, _, _)| p.clone()))
            .collect();
        for src in &all_paths {
            for dst in self.vault.graph.outgoing_of(src) {
                if all_paths.contains(dst) {
                    edges.push((src.clone(), dst.clone()));
                }
            }
        }
        self.anim
            .rebuild_graph_layout(&note.rel_path, &note.title, &neighbors, &edges);
        self.graph_selected_node = 0;
    }

    pub fn trigger_index(&mut self, force_rebuild: bool) {
        if self.index_busy {
            return;
        }
        self.index_busy = true;
        let vault_clone = self.vault.clone();
        let db_path = self.config.db_path();
        let emb_cfg = self.config.embeddings.clone();
        let api_key = self.resolve_vault_api_key();
        let tx = self.bg_tx.clone();

        tokio::spawn(async move {
            let res = async {
                let index = SearchIndex::open(&db_path)?;
                let emb_cfg_init = emb_cfg.clone();
                let embedder = tokio::task::spawn_blocking(move || {
                    Embedder::from_config(&emb_cfg_init, api_key)
                })
                .await
                .map_err(|e| anyhow::anyhow!("Embedder init task failed: {e}"))??;
                let stats = index
                    .sync_vault(&vault_clone, &embedder, &emb_cfg, force_rebuild)
                    .await?;
                Ok::<IndexStats, anyhow::Error>(stats)
            }
            .await;

            let _ = tx.send(BgEvent::IndexDone(res.map_err(|e| e.to_string())));
        });
    }

    pub fn trigger_search(&mut self) {
        let q = self.search_query.trim().to_string();
        if q.is_empty() {
            self.search_hits.clear();
            self.search_selected = 0;
            return;
        }
        self.search_busy = true;
        let vault_clone = self.vault.clone();
        let db_path = self.config.db_path();
        let embedder = self.embedder.clone();
        let mode = self.search_mode;
        let tx = self.bg_tx.clone();

        tokio::spawn(async move {
            let res = async {
                let index = SearchIndex::open(&db_path)?;
                index.search(&vault_clone, &embedder, &q, mode, 25).await
            }
            .await;
            let _ = tx.send(BgEvent::SearchDone(q, res.map_err(|e| e.to_string())));
        });
    }

    pub fn trigger_ai_question(&mut self, question: String) {
        let q = question.trim().to_string();
        if q.is_empty() || self.ai_busy {
            return;
        }
        let history: Vec<ChatMessage> = self
            .ai_messages
            .iter()
            .rev()
            .take(6)
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();

        self.ai_messages.push(ChatMessage {
            role: "user".to_string(),
            content: q.clone(),
            thinking: None,
            retrieved_notes: Vec::new(),
        });
        // Live streaming assistant placeholder
        self.ai_messages.push(ChatMessage {
            role: "assistant".to_string(),
            content: String::new(),
            thinking: Some(String::new()),
            retrieved_notes: Vec::new(),
        });
        self.ai_busy = true;
        self.ai_status_text = "Searching vault...".to_string();

        let vault_clone = self.vault.clone();
        let db_path = self.config.db_path();
        let embedder = self.embedder.clone();
        let llm_cfg = self.config.llm.clone();
        let api_key = self.resolve_vault_api_key();
        let tx = self.bg_tx.clone();

        tokio::spawn(async move {
            let (stream_tx, mut stream_rx) = mpsc::unbounded_channel();
            let fwd_tx = tx.clone();
            let forwarder = tokio::spawn(async move {
                while let Some(ev) = stream_rx.recv().await {
                    let _ = fwd_tx.send(BgEvent::AiStream(ev));
                }
            });

            let res = async {
                let index = SearchIndex::open(&db_path)?;
                let llm = LlmClient::new(llm_cfg, api_key);
                let _ = llm
                    .ask_vault_streaming(&vault_clone, &index, &embedder, &q, &history, stream_tx)
                    .await?;
                Ok::<(), anyhow::Error>(())
            }
            .await;

            let _ = forwarder.await;
            let _ = tx.send(BgEvent::AiDone(res.map_err(|e| e.to_string())));
        });
    }

    pub fn resolve_vault_api_key(&self) -> Option<String> {
        if !self.secrets.is_unlocked() {
            return None;
        }
        for candidate in ["llm-api-key", "openai-api-key", "anthropic-api-key", "OPENAI_API_KEY"] {
            if let Some(entry) = self.secrets.find_by_title(candidate) {
                if !entry.secret_value.trim().is_empty() {
                    return Some(entry.secret_value.clone());
                }
            }
        }
        None
    }

    pub fn copy_to_clipboard(&mut self, text: &str, sensitive: bool, label: &str) {
        match arboard::Clipboard::new().and_then(|mut cb| cb.set_text(text.to_string())) {
            Ok(()) => {
                if sensitive {
                    let secs = self.config.security.clipboard_clear_secs;
                    self.clipboard_clear_at = Some(Instant::now() + Duration::from_secs(secs));
                    self.anim.push_toast(
                        format!("Copied {label} (auto-clears in {secs}s)"),
                        ToastLevel::Success,
                    );
                } else {
                    self.anim
                        .push_toast(format!("Copied {label} to clipboard"), ToastLevel::Success);
                }
            }
            Err(e) => {
                self.anim.push_toast(
                    format!("Clipboard unavailable: {e}"),
                    ToastLevel::Warning,
                );
            }
        }
    }

    pub fn vault_auto_lock_remaining(&self) -> Option<u64> {
        if !self.secrets.is_unlocked() || self.config.security.auto_lock_secs == 0 {
            return None;
        }
        let elapsed = self.vault_last_activity.elapsed().as_secs();
        Some(self.config.security.auto_lock_secs.saturating_sub(elapsed))
    }

    pub fn touch_vault_activity(&mut self) {
        self.vault_last_activity = Instant::now();
    }

    pub fn lock_vault(&mut self) {
        self.secrets.lock();
        self.decrypted_cache.clear();
        self.vault_reveal_secret = false;
        self.vault_password_input.clear();
        self.vault_password_confirm.clear();
        self.anim
            .push_toast("Vault locked and keys zeroized from RAM", ToastLevel::Info);
    }

    pub fn reload_vault_from_disk(&mut self) {
        if let Err(e) = self.vault.reload() {
            self.anim
                .push_toast(format!("Vault reload error: {e}"), ToastLevel::Error);
            return;
        }
        self.rebuild_filtered_notes();
        self.refresh_active_note_context();
        self.trigger_index(false);
    }

    pub fn poll_background_events(&mut self) {
        // Check auto-lock timer
        if let Some(0) = self.vault_auto_lock_remaining() {
            self.lock_vault();
        }

        // Check clipboard auto-clear timer
        if let Some(deadline) = self.clipboard_clear_at {
            if Instant::now() >= deadline {
                self.clipboard_clear_at = None;
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(String::new());
                }
                self.anim
                    .push_toast("Sensitive clipboard cleared", ToastLevel::Info);
            }
        }

        while let Ok(ev) = self.bg_rx.try_recv() {
            match ev {
                BgEvent::IndexDone(Ok(stats)) => {
                    self.index_busy = false;
                    self.index_stats = stats.clone();
                    self.refresh_active_note_context();
                    if stats.updated_count > 0 || stats.removed_count > 0 {
                        self.anim.push_toast(
                            format!(
                                "Indexed {} notes ({} chunks) via {}",
                                stats.indexed_notes, stats.total_chunks, stats.provider
                            ),
                            ToastLevel::Success,
                        );
                    }
                }
                BgEvent::IndexDone(Err(err)) => {
                    self.index_busy = false;
                    self.anim
                        .push_toast(format!("Index error: {err}"), ToastLevel::Error);
                }
                BgEvent::SearchDone(query, Ok(hits)) => {
                    self.search_busy = false;
                    if query == self.search_query.trim() {
                        self.search_hits = hits;
                        self.search_selected = 0;
                    }
                }
                BgEvent::SearchDone(_, Err(err)) => {
                    self.search_busy = false;
                    self.anim
                        .push_toast(format!("Search error: {err}"), ToastLevel::Error);
                }
                BgEvent::AiStream(ev) => match ev {
                    AiStreamEvent::Status(s) => {
                        self.ai_status_text = s;
                    }
                    AiStreamEvent::Retrieved(hits) => {
                        let names: Vec<String> = hits.iter().map(|h| h.rel_path.clone()).collect();
                        self.ai_citations = hits;
                        if let Some(last) = self.ai_messages.last_mut() {
                            if last.role == "assistant" {
                                last.retrieved_notes = names;
                            }
                        }
                    }
                    AiStreamEvent::ThinkingDelta(delta) => {
                        self.ai_status_text = "Thinking...".to_string();
                        if let Some(last) = self.ai_messages.last_mut() {
                            if last.role == "assistant" {
                                last.thinking.get_or_insert_with(String::new).push_str(&delta);
                            }
                        }
                    }
                    AiStreamEvent::ContentDelta(delta) => {
                        self.ai_status_text = "Streaming answer...".to_string();
                        if let Some(last) = self.ai_messages.last_mut() {
                            if last.role == "assistant" {
                                last.content.push_str(&delta);
                            }
                        }
                    }
                },
                BgEvent::AiDone(Ok(())) => {
                    self.ai_busy = false;
                    self.ai_status_text.clear();
                }
                BgEvent::AiDone(Err(err)) => {
                    self.ai_busy = false;
                    self.ai_status_text.clear();
                    if let Some(last) = self.ai_messages.last_mut() {
                        if last.role == "assistant" && last.content.trim().is_empty() {
                            last.content = format!("⚠ LLM Error: {err}");
                        }
                    }
                    self.anim
                        .push_toast("LLM request failed — check Settings (6)", ToastLevel::Error);
                }
            }
        }
    }

    pub fn save_config(&mut self) {
        if let Err(e) = self.config.save() {
            self.anim
                .push_toast(format!("Config save error: {e}"), ToastLevel::Error);
        }
    }

    pub fn selected_secret(&self) -> Option<&SecretEntry> {
        self.secrets.entries().get(self.vault_selected)
    }
}
