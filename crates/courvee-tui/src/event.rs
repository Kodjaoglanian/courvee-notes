use crate::anim::ToastLevel;
use crate::app::{ActiveTab, App, ExplorerFocus, Modal, SettingKind};
use crate::ui;
use crate::ui::modals::palette_matches;
use anyhow::Result;
use courvee_core::AppConfig;
use courvee_crypto::{generate_password, KdfParams, SecretCategory, SecretEntry};
use courvee_mcp::generate_mcp_client_snippet;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use std::io;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

pub async fn run_tui(config: AppConfig) -> Result<()> {
    let mut app = App::new(config)?;

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let res = run_loop(&mut terminal, &mut app).await;

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    res
}

async fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
) -> Result<()> {
    let fps = app.config.ui.fps.clamp(15, 60) as u64;
    let tick_rate = Duration::from_millis(1000 / fps);
    let mut last_tick = Instant::now();

    loop {
        // Handle external $EDITOR handoff cleanly
        if let Some(edit_path) = app.pending_editor_path.take() {
            disable_raw_mode()?;
            execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
            terminal.show_cursor()?;

            let editor = app.config.resolve_editor();
            let status = Command::new(&editor).arg(&edit_path).status();

            enable_raw_mode()?;
            execute!(terminal.backend_mut(), EnterAlternateScreen)?;
            terminal.clear()?;

            match status {
                Ok(s) if s.success() => {
                    app.reload_vault_from_disk();
                    app.anim
                        .push_toast("Note saved & re-indexing", ToastLevel::Success);
                }
                Ok(_) => {
                    app.reload_vault_from_disk();
                }
                Err(e) => {
                    app.anim.push_toast(
                        format!("Failed to launch `{editor}`: {e}"),
                        ToastLevel::Error,
                    );
                }
            }
        }

        app.poll_background_events();
        terminal.draw(|f| ui::render(f, app))?;

        let timeout = tick_rate
            .checked_sub(last_tick.elapsed())
            .unwrap_or(Duration::from_millis(0));

        if event::poll(timeout)? {
            if let Event::Key(key) = event::read()? {
                handle_key(app, key);
            }
        }

        if last_tick.elapsed() >= tick_rate {
            app.anim.step(app.config.ui.animations);
            last_tick = Instant::now();
        }

        if app.should_quit {
            break;
        }
    }
    Ok(())
}

fn handle_key(app: &mut App, key: KeyEvent) {
    // Always allow Ctrl+C to quit
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        app.should_quit = true;
        return;
    }

    // Modal takes full priority
    if app.modal != Modal::None {
        handle_modal_key(app, key);
        return;
    }

    // Global Command Palette (Ctrl+P or Ctrl+K)
    if key.modifiers.contains(KeyModifiers::CONTROL)
        && matches!(key.code, KeyCode::Char('p') | KeyCode::Char('k'))
    {
        app.modal = Modal::CommandPalette {
            query: String::new(),
            selected: 0,
        };
        return;
    }

    // Check if we are in a text-input mode that should consume alphanumeric keys
    let text_input_active = (app.active_tab == ActiveTab::Search && app.search_input_active)
        || (app.active_tab == ActiveTab::AiChat && app.ai_input_active)
        || (app.active_tab == ActiveTab::Vault && !app.secrets.is_unlocked());

    if !text_input_active {
        match key.code {
            KeyCode::Char('q') => {
                app.should_quit = true;
                return;
            }
            KeyCode::Char('?') => {
                app.modal = Modal::Help;
                return;
            }
            KeyCode::Char('1') => {
                app.switch_tab(ActiveTab::Explorer);
                return;
            }
            KeyCode::Char('2') => {
                app.switch_tab(ActiveTab::Search);
                app.search_input_active = true;
                return;
            }
            KeyCode::Char('3') => {
                app.switch_tab(ActiveTab::Graph);
                return;
            }
            KeyCode::Char('4') => {
                app.switch_tab(ActiveTab::AiChat);
                app.ai_input_active = true;
                return;
            }
            KeyCode::Char('5') => {
                app.switch_tab(ActiveTab::Vault);
                return;
            }
            KeyCode::Char('6') => {
                app.switch_tab(ActiveTab::Settings);
                return;
            }
            KeyCode::BackTab => {
                app.switch_tab(app.active_tab.prev());
                return;
            }
            KeyCode::Char(']') => {
                app.switch_tab(app.active_tab.next());
                return;
            }
            KeyCode::Char('[') => {
                app.switch_tab(app.active_tab.prev());
                return;
            }
            KeyCode::Char('/') => {
                app.switch_tab(ActiveTab::Search);
                app.search_input_active = true;
                return;
            }
            KeyCode::Char('n') => {
                open_new_note_modal(app);
                return;
            }
            KeyCode::Char('r') => {
                app.reload_vault_from_disk();
                app.anim
                    .push_toast("Vault reloaded & syncing index", ToastLevel::Info);
                return;
            }
            KeyCode::Char('e') => {
                if let Some(note) = app.current_note() {
                    if note.is_encrypted_file {
                        app.anim.push_toast(
                            "Decrypt note first ([5 Vault] -> [x]) before editing externally",
                            ToastLevel::Warning,
                        );
                    } else {
                        app.pending_editor_path = Some(note.abs_path.clone());
                    }
                }
                return;
            }
            _ => {}
        }
    }

    // Dispatch to active tab
    match app.active_tab {
        ActiveTab::Explorer => handle_explorer_key(app, key),
        ActiveTab::Search => handle_search_key(app, key),
        ActiveTab::Graph => handle_graph_key(app, key),
        ActiveTab::AiChat => handle_ai_key(app, key),
        ActiveTab::Vault => handle_vault_key(app, key),
        ActiveTab::Settings => handle_settings_key(app, key),
    }
}

fn open_new_note_modal(app: &mut App) {
    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    app.modal = Modal::NewNote {
        rel_path: format!("00-inbox/{today}-new-note.md"),
        title: String::new(),
        note_type: "knowledge".to_string(),
        tags: String::new(),
        field_idx: 1,
    };
}

fn handle_explorer_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Tab => {
            app.explorer_focus = match app.explorer_focus {
                ExplorerFocus::Sidebar => ExplorerFocus::Reader,
                ExplorerFocus::Reader => ExplorerFocus::Inspector,
                ExplorerFocus::Inspector => ExplorerFocus::Sidebar,
            };
        }
        KeyCode::Left | KeyCode::Char('h') => {
            app.explorer_focus = match app.explorer_focus {
                ExplorerFocus::Inspector => ExplorerFocus::Reader,
                ExplorerFocus::Reader | ExplorerFocus::Sidebar => ExplorerFocus::Sidebar,
            };
        }
        KeyCode::Right | KeyCode::Char('l') => {
            app.explorer_focus = match app.explorer_focus {
                ExplorerFocus::Sidebar => ExplorerFocus::Reader,
                ExplorerFocus::Reader | ExplorerFocus::Inspector => ExplorerFocus::Inspector,
            };
        }
        KeyCode::Char('f') => {
            let folders = app.vault.all_folders();
            if folders.is_empty() {
                return;
            }
            app.folder_filter = match &app.folder_filter {
                None => Some(folders[0].clone()),
                Some(cur) => {
                    let idx = folders.iter().position(|f| f == cur).unwrap_or(0);
                    if idx + 1 < folders.len() {
                        Some(folders[idx + 1].clone())
                    } else {
                        None
                    }
                }
            };
            app.rebuild_filtered_notes();
            app.refresh_active_note_context();
        }
        KeyCode::Down | KeyCode::Char('j') => match app.explorer_focus {
            ExplorerFocus::Sidebar => {
                if !app.filtered_indices.is_empty() {
                    app.selected_note_pos =
                        (app.selected_note_pos + 1).min(app.filtered_indices.len() - 1);
                    app.anim.scroll_target = 0.0;
                    app.refresh_active_note_context();
                }
            }
            ExplorerFocus::Reader => {
                app.anim.scroll_target += 3.0;
            }
            ExplorerFocus::Inspector => {
                app.inspector_selected = app.inspector_selected.saturating_add(1);
            }
        },
        KeyCode::Up | KeyCode::Char('k') => match app.explorer_focus {
            ExplorerFocus::Sidebar => {
                app.selected_note_pos = app.selected_note_pos.saturating_sub(1);
                app.anim.scroll_target = 0.0;
                app.refresh_active_note_context();
            }
            ExplorerFocus::Reader => {
                app.anim.scroll_target = (app.anim.scroll_target - 3.0).max(0.0);
            }
            ExplorerFocus::Inspector => {
                app.inspector_selected = app.inspector_selected.saturating_sub(1);
            }
        },
        KeyCode::PageDown => {
            app.anim.scroll_target += 14.0;
        }
        KeyCode::PageUp => {
            app.anim.scroll_target = (app.anim.scroll_target - 14.0).max(0.0);
        }
        KeyCode::Enter => {
            if app.explorer_focus == ExplorerFocus::Inspector {
                if let Some(target) = resolve_inspector_item(app) {
                    app.select_note_by_path(&target);
                }
            } else {
                app.explorer_focus = ExplorerFocus::Reader;
            }
        }
        _ => {}
    }
}

fn resolve_inspector_item(app: &App) -> Option<String> {
    let note = app.current_note()?;
    let backlinks = app.vault.graph.backlinks_of(&note.rel_path);
    let outgoing = app.vault.graph.outgoing_of(&note.rel_path);

    let mut flat: Vec<Option<String>> = Vec::new();
    flat.push(None); // Backlinks header
    for b in backlinks {
        flat.push(Some(b.clone()));
    }
    flat.push(None); // Outgoing header
    for o in outgoing {
        flat.push(Some(o.clone()));
    }
    flat.push(None); // Semantic header
    for (r, _) in &app.related_cache {
        flat.push(Some(r.clone()));
    }
    flat.get(app.inspector_selected).cloned().flatten()
}

fn handle_search_key(app: &mut App, key: KeyEvent) {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('m') {
        app.search_mode = app.search_mode.next();
        app.trigger_search();
        return;
    }

    if app.search_input_active {
        match key.code {
            KeyCode::Esc => {
                app.search_input_active = false;
            }
            KeyCode::Enter => {
                if let Some(hit) = app.search_hits.get(app.search_selected).cloned() {
                    app.select_note_by_path(&hit.rel_path);
                    app.switch_tab(ActiveTab::Explorer);
                } else {
                    app.trigger_search();
                }
            }
            KeyCode::Down => {
                if !app.search_hits.is_empty() {
                    app.search_selected = (app.search_selected + 1).min(app.search_hits.len() - 1);
                }
            }
            KeyCode::Up => {
                app.search_selected = app.search_selected.saturating_sub(1);
            }
            KeyCode::Backspace => {
                app.search_query.pop();
                app.trigger_search();
            }
            KeyCode::Char(c) => {
                app.search_query.push(c);
                app.trigger_search();
            }
            _ => {}
        }
    } else {
        match key.code {
            KeyCode::Char('i') | KeyCode::Char('/') => {
                app.search_input_active = true;
            }
            KeyCode::Char('m') => {
                app.search_mode = app.search_mode.next();
                app.trigger_search();
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if !app.search_hits.is_empty() {
                    app.search_selected = (app.search_selected + 1).min(app.search_hits.len() - 1);
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                app.search_selected = app.search_selected.saturating_sub(1);
            }
            KeyCode::Enter => {
                if let Some(hit) = app.search_hits.get(app.search_selected).cloned() {
                    app.select_note_by_path(&hit.rel_path);
                    app.switch_tab(ActiveTab::Explorer);
                }
            }
            _ => {}
        }
    }
}

fn handle_graph_key(app: &mut App, key: KeyEvent) {
    let len = app.anim.graph_nodes.len();
    match key.code {
        KeyCode::Down | KeyCode::Char('j') => {
            if len > 0 {
                app.graph_selected_node = (app.graph_selected_node + 1) % len;
            }
        }
        KeyCode::Up | KeyCode::Char('k') => {
            if len > 0 {
                app.graph_selected_node = (app.graph_selected_node + len - 1) % len;
            }
        }
        KeyCode::Enter => {
            if let Some(node) = app.anim.graph_nodes.get(app.graph_selected_node).cloned() {
                app.select_note_by_path(&node.rel_path);
                app.rebuild_graph_for_current();
            }
        }
        KeyCode::Char('o') => {
            if let Some(node) = app.anim.graph_nodes.get(app.graph_selected_node).cloned() {
                app.select_note_by_path(&node.rel_path);
                app.switch_tab(ActiveTab::Explorer);
            }
        }
        _ => {}
    }
}

fn handle_ai_key(app: &mut App, key: KeyEvent) {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('t') {
        app.ai_show_thinking = !app.ai_show_thinking;
        return;
    }
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('s') {
        if let Some(note) = app.current_note() {
            let prompt = format!(
                "Summarize the note `{}` ({}) into concise bullet points and suggest 3 related topics or missing links.",
                note.title, note.rel_path
            );
            app.trigger_ai_question(prompt);
        }
        return;
    }

    if app.ai_input_active {
        match key.code {
            KeyCode::Esc => {
                app.ai_input_active = false;
            }
            KeyCode::Enter => {
                let q = std::mem::take(&mut app.ai_input);
                if !q.trim().is_empty() {
                    app.trigger_ai_question(q);
                }
            }
            KeyCode::Backspace => {
                app.ai_input.pop();
            }
            KeyCode::Char(c) => {
                app.ai_input.push(c);
            }
            _ => {}
        }
    } else {
        match key.code {
            KeyCode::Char('i') => app.ai_input_active = true,
            KeyCode::Char('t') => app.ai_show_thinking = !app.ai_show_thinking,
            KeyCode::Down | KeyCode::Char('j') => app.ai_scroll = app.ai_scroll.saturating_add(2),
            KeyCode::Up | KeyCode::Char('k') => app.ai_scroll = app.ai_scroll.saturating_sub(2),
            KeyCode::Char('s') => {
                if let Some(note) = app.current_note() {
                    let prompt = format!(
                        "Summarize the note `{}` ({}) concisely.",
                        note.title, note.rel_path
                    );
                    app.trigger_ai_question(prompt);
                }
            }
            _ => {}
        }
    }
}

fn handle_vault_key(app: &mut App, key: KeyEvent) {
    if !app.secrets.is_unlocked() {
        let exists = app.secrets.exists();
        match key.code {
            KeyCode::Esc => {
                app.switch_tab(ActiveTab::Explorer);
            }
            KeyCode::Tab if !exists => {
                app.vault_confirm_focus = !app.vault_confirm_focus;
            }
            KeyCode::Backspace => {
                if app.vault_confirm_focus {
                    app.vault_password_confirm.pop();
                } else {
                    app.vault_password_input.pop();
                }
            }
            KeyCode::Char(c) => {
                if app.vault_confirm_focus {
                    app.vault_password_confirm.push(c);
                } else {
                    app.vault_password_input.push(c);
                }
            }
            KeyCode::Enter => {
                if exists {
                    let pass = std::mem::take(&mut app.vault_password_input);
                    match app.secrets.unlock(&pass) {
                        Ok(cnt) => {
                            app.touch_vault_activity();
                            app.refresh_active_note_context();
                            app.anim.push_toast(
                                format!("Vault unlocked ({cnt} credentials)"),
                                ToastLevel::Success,
                            );
                        }
                        Err(e) => {
                            app.anim
                                .push_toast(format!("Unlock failed: {e}"), ToastLevel::Error);
                        }
                    }
                } else {
                    if app.vault_password_input != app.vault_password_confirm {
                        app.anim.push_toast(
                            "Passwords do not match!",
                            ToastLevel::Warning,
                        );
                        return;
                    }
                    let pass = std::mem::take(&mut app.vault_password_input);
                    app.vault_password_confirm.clear();
                    app.vault_confirm_focus = false;
                    let (m, i, p) = app.config.security.kdf_profile.params();
                    let kdf = KdfParams {
                        mem_kib: m,
                        iterations: i,
                        parallelism: p,
                    };
                    match app.secrets.initialize(&pass, kdf) {
                        Ok(()) => {
                            app.touch_vault_activity();
                            app.anim.push_toast(
                                "Encrypted vault created (.courvee-vault.cvec)",
                                ToastLevel::Success,
                            );
                        }
                        Err(e) => {
                            app.anim
                                .push_toast(format!("Init failed: {e}"), ToastLevel::Error);
                        }
                    }
                }
            }
            _ => {}
        }
        return;
    }

    // Unlocked Vault interactions
    app.touch_vault_activity();
    let count = app.secrets.entries().len();
    match key.code {
        KeyCode::Down | KeyCode::Char('j') if count > 0 => {
            app.vault_selected = (app.vault_selected + 1).min(count - 1);
            app.vault_reveal_secret = false;
        }
        KeyCode::Up | KeyCode::Char('k') => {
            app.vault_selected = app.vault_selected.saturating_sub(1);
            app.vault_reveal_secret = false;
        }
        KeyCode::Char(' ') => {
            app.vault_reveal_secret = !app.vault_reveal_secret;
        }
        KeyCode::Char('L') => {
            app.lock_vault();
        }
        KeyCode::Char('a') => {
            app.modal = Modal::AddSecret {
                title: String::new(),
                category: SecretCategory::ApiKey,
                username: String::new(),
                secret_value: String::new(),
                url: String::new(),
                tags: String::new(),
                notes: String::new(),
                field_idx: 0,
            };
        }
        KeyCode::Char('y') => {
            if let Some(entry) = app.selected_secret().cloned() {
                app.copy_to_clipboard(&entry.secret_value, true, &entry.title);
            }
        }
        KeyCode::Char('u') => {
            if let Some(entry) = app.selected_secret().cloned() {
                app.copy_to_clipboard(&entry.username, false, "username");
            }
        }
        KeyCode::Char('d') => {
            if let Some(entry) = app.selected_secret().cloned() {
                if app.secrets.delete_entry(&entry.id).unwrap_or(false) {
                    app.vault_selected = app.vault_selected.saturating_sub(1);
                    app.anim.push_toast(
                        format!("Deleted secret `{}`", entry.title),
                        ToastLevel::Warning,
                    );
                }
            }
        }
        KeyCode::Char('x') => {
            if let Some(note) = app.current_note().cloned() {
                if note.is_encrypted_file {
                    match app.secrets.decrypt_note_file_to_disk(&note.abs_path) {
                        Ok(out) => {
                            app.decrypted_cache.remove(&note.rel_path);
                            app.reload_vault_from_disk();
                            app.anim.push_toast(
                                format!("Decrypted note -> {}", out.file_name().unwrap_or_default().to_string_lossy()),
                                ToastLevel::Success,
                            );
                        }
                        Err(e) => app.anim.push_toast(format!("Decrypt error: {e}"), ToastLevel::Error),
                    }
                } else {
                    match app.secrets.encrypt_note_file(&note.abs_path) {
                        Ok(out) => {
                            app.reload_vault_from_disk();
                            app.anim.push_toast(
                                format!("Encrypted note -> {}", out.file_name().unwrap_or_default().to_string_lossy()),
                                ToastLevel::Success,
                            );
                        }
                        Err(e) => app.anim.push_toast(format!("Encrypt error: {e}"), ToastLevel::Error),
                    }
                }
            }
        }
        _ => {}
    }
}

fn handle_settings_key(app: &mut App, key: KeyEvent) {
    let total = SettingKind::ALL.len();
    match key.code {
        KeyCode::Down | KeyCode::Char('j') => {
            app.settings_selected = (app.settings_selected + 1) % total;
        }
        KeyCode::Up | KeyCode::Char('k') => {
            app.settings_selected = (app.settings_selected + total - 1) % total;
        }
        KeyCode::Enter | KeyCode::Char(' ') => {
            let kind = SettingKind::ALL[app.settings_selected];
            match kind {
                SettingKind::Theme => {
                    app.config.theme = app.config.theme.next();
                    app.save_config();
                    app.anim.push_toast(
                        format!("Theme: {}", app.config.theme.label()),
                        ToastLevel::Info,
                    );
                }
                SettingKind::EmbeddingProvider => {
                    app.config.embeddings.provider = app.config.embeddings.provider.next();
                    app.save_config();
                }
                SettingKind::EmbeddingDim => {
                    app.config.embeddings.embedding_dim = match app.config.embeddings.embedding_dim
                    {
                        768 => 512,
                        512 => 256,
                        256 => 128,
                        _ => 768,
                    };
                    app.save_config();
                    app.anim.push_toast(
                        format!(
                            "MRL Dimension: {}d (rebuild index to apply)",
                            app.config.embeddings.embedding_dim
                        ),
                        ToastLevel::Info,
                    );
                }
                SettingKind::MultimodalAssets => {
                    app.config.embeddings.multimodal_assets =
                        !app.config.embeddings.multimodal_assets;
                    app.save_config();
                }
                SettingKind::LlmProvider => {
                    app.config.llm.provider = app.config.llm.provider.next();
                    app.save_config();
                }
                SettingKind::KdfProfile => {
                    app.config.security.kdf_profile = app.config.security.kdf_profile.next();
                    app.save_config();
                }
                SettingKind::McpSecretPolicy => {
                    app.config.security.mcp_secret_policy =
                        app.config.security.mcp_secret_policy.next();
                    app.save_config();
                }
                SettingKind::AnimationsToggle => {
                    app.config.ui.animations = !app.config.ui.animations;
                    app.save_config();
                }
                SettingKind::GraphLabelsToggle => {
                    app.config.ui.show_graph_labels = !app.config.ui.show_graph_labels;
                    app.save_config();
                }
                SettingKind::RebuildIndex => {
                    app.trigger_index(true);
                    app.anim
                        .push_toast("Rebuilding full FTS5 + Vector index...", ToastLevel::Info);
                }
                SettingKind::ChangeMasterPassword => {
                    if !app.secrets.is_unlocked() {
                        app.anim.push_toast(
                            "Unlock [5 Vault] first to change master password",
                            ToastLevel::Warning,
                        );
                    } else {
                        app.modal = Modal::ChangePassword {
                            new_pass: String::new(),
                            confirm_pass: String::new(),
                            field_idx: 0,
                        };
                    }
                }
                SettingKind::CopyMcpConfig => {
                    let snippet = generate_mcp_client_snippet(&app.config.vault_path);
                    app.copy_to_clipboard(&snippet, false, "MCP JSON config");
                }
                _ => {
                    let current_val = match kind {
                        SettingKind::VaultPath => {
                            app.config.vault_path.to_string_lossy().to_string()
                        }
                        SettingKind::EmbeddingModel => app.config.embeddings.model.clone(),
                        SettingKind::EmbeddingBaseUrl => app.config.embeddings.base_url.clone(),
                        SettingKind::EmbeddingChunkSize => {
                            app.config.embeddings.chunk_size.to_string()
                        }
                        SettingKind::LlmModel => app.config.llm.model.clone(),
                        SettingKind::LlmBaseUrl => app.config.llm.base_url.clone(),
                        SettingKind::LlmApiKeyEnv => app.config.llm.api_key_env.clone(),
                        SettingKind::LlmRagTopK => app.config.llm.rag_top_k.to_string(),
                        SettingKind::AutoLockSecs => {
                            app.config.security.auto_lock_secs.to_string()
                        }
                        SettingKind::ClipboardClearSecs => {
                            app.config.security.clipboard_clear_secs.to_string()
                        }
                        SettingKind::EditorCmd => app.config.resolve_editor(),
                        _ => String::new(),
                    };
                    app.modal = Modal::EditSettingText {
                        setting_idx: app.settings_selected,
                        label: kind.label().to_string(),
                        value: current_val,
                    };
                }
            }
        }
        _ => {}
    }
}

fn handle_modal_key(app: &mut App, key: KeyEvent) {
    if key.code == KeyCode::Esc {
        app.modal = Modal::None;
        return;
    }

    let modal = std::mem::replace(&mut app.modal, Modal::None);
    match modal {
        Modal::None => {}
        Modal::Help => {
            if key.code != KeyCode::Char('?') {
                app.modal = Modal::Help;
            }
        }
        Modal::CommandPalette {
            mut query,
            mut selected,
        } => match key.code {
            KeyCode::Down => {
                let len = palette_matches(app, &query).len();
                if len > 0 {
                    selected = (selected + 1) % len;
                }
                app.modal = Modal::CommandPalette { query, selected };
            }
            KeyCode::Up => {
                let len = palette_matches(app, &query).len();
                if len > 0 {
                    selected = (selected + len - 1) % len;
                }
                app.modal = Modal::CommandPalette { query, selected };
            }
            KeyCode::Backspace => {
                query.pop();
                selected = 0;
                app.modal = Modal::CommandPalette { query, selected };
            }
            KeyCode::Char(c) => {
                query.push(c);
                selected = 0;
                app.modal = Modal::CommandPalette { query, selected };
            }
            KeyCode::Enter => {
                let matches = palette_matches(app, &query);
                if let Some((cmd, _)) = matches.get(selected).cloned() {
                    match cmd.as_str() {
                        ":new" => open_new_note_modal(app),
                        ":reindex" => {
                            app.trigger_index(true);
                            app.anim.push_toast("Rebuilding index...", ToastLevel::Info);
                        }
                        ":lock" => app.lock_vault(),
                        ":theme" => {
                            app.config.theme = app.config.theme.next();
                            app.save_config();
                            app.anim.push_toast(
                                format!("Theme: {}", app.config.theme.label()),
                                ToastLevel::Info,
                            );
                        }
                        ":mcp" => {
                            let snippet = generate_mcp_client_snippet(&app.config.vault_path);
                            app.copy_to_clipboard(&snippet, false, "MCP JSON config");
                        }
                        path => {
                            app.select_note_by_path(path);
                            app.switch_tab(ActiveTab::Explorer);
                        }
                    }
                }
            }
            _ => {
                app.modal = Modal::CommandPalette { query, selected };
            }
        },
        Modal::NewNote {
            mut rel_path,
            mut title,
            mut note_type,
            mut tags,
            mut field_idx,
        } => match key.code {
            KeyCode::Tab => {
                field_idx = (field_idx + 1) % 4;
                app.modal = Modal::NewNote {
                    rel_path,
                    title,
                    note_type,
                    tags,
                    field_idx,
                };
            }
            KeyCode::Backspace => {
                match field_idx {
                    0 => { rel_path.pop(); }
                    1 => { title.pop(); }
                    2 => { note_type.pop(); }
                    _ => { tags.pop(); }
                }
                app.modal = Modal::NewNote {
                    rel_path,
                    title,
                    note_type,
                    tags,
                    field_idx,
                };
            }
            KeyCode::Char(c) => {
                match field_idx {
                    0 => rel_path.push(c),
                    1 => title.push(c),
                    2 => note_type.push(c),
                    _ => tags.push(c),
                }
                app.modal = Modal::NewNote {
                    rel_path,
                    title,
                    note_type,
                    tags,
                    field_idx,
                };
            }
            KeyCode::Enter => {
                let final_title = if title.trim().is_empty() {
                    "Untitled Note".to_string()
                } else {
                    title.trim().to_string()
                };
                let mut final_path = rel_path.trim().to_string();
                if !final_path.ends_with(".md") {
                    final_path.push_str(".md");
                }
                let tag_vec: Vec<String> = tags
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                match app.vault.create_note_from_template(
                    &final_path,
                    &final_title,
                    note_type.trim(),
                    &tag_vec,
                ) {
                    Ok(_) => {
                        app.rebuild_filtered_notes();
                        app.select_note_by_path(&final_path);
                        app.trigger_index(false);
                        app.anim.push_toast(
                            format!("Created {final_path}"),
                            ToastLevel::Success,
                        );
                    }
                    Err(e) => app
                        .anim
                        .push_toast(format!("Create failed: {e}"), ToastLevel::Error),
                }
            }
            _ => {
                app.modal = Modal::NewNote {
                    rel_path,
                    title,
                    note_type,
                    tags,
                    field_idx,
                };
            }
        },
        Modal::AddSecret {
            mut title,
            mut category,
            mut username,
            mut secret_value,
            mut url,
            mut tags,
            mut notes,
            mut field_idx,
        } => {
            if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('g') {
                secret_value = generate_password(24);
                app.modal = Modal::AddSecret {
                    title,
                    category,
                    username,
                    secret_value,
                    url,
                    tags,
                    notes,
                    field_idx,
                };
                return;
            }
            match key.code {
                KeyCode::Tab => {
                    field_idx = (field_idx + 1) % 7;
                    app.modal = Modal::AddSecret {
                        title,
                        category,
                        username,
                        secret_value,
                        url,
                        tags,
                        notes,
                        field_idx,
                    };
                }
                KeyCode::Char(' ') if field_idx == 1 => {
                    category = category.next();
                    app.modal = Modal::AddSecret {
                        title,
                        category,
                        username,
                        secret_value,
                        url,
                        tags,
                        notes,
                        field_idx,
                    };
                }
                KeyCode::Backspace => {
                    match field_idx {
                        0 => { title.pop(); }
                        2 => { username.pop(); }
                        3 => { secret_value.pop(); }
                        4 => { url.pop(); }
                        5 => { tags.pop(); }
                        6 => { notes.pop(); }
                        _ => {}
                    }
                    app.modal = Modal::AddSecret {
                        title,
                        category,
                        username,
                        secret_value,
                        url,
                        tags,
                        notes,
                        field_idx,
                    };
                }
                KeyCode::Char(c) => {
                    match field_idx {
                        0 => title.push(c),
                        2 => username.push(c),
                        3 => secret_value.push(c),
                        4 => url.push(c),
                        5 => tags.push(c),
                        6 => notes.push(c),
                        _ => {}
                    }
                    app.modal = Modal::AddSecret {
                        title,
                        category,
                        username,
                        secret_value,
                        url,
                        tags,
                        notes,
                        field_idx,
                    };
                }
                KeyCode::Enter => {
                    if title.trim().is_empty() {
                        app.anim
                            .push_toast("Secret title cannot be empty", ToastLevel::Warning);
                        app.modal = Modal::AddSecret {
                            title,
                            category,
                            username,
                            secret_value,
                            url,
                            tags,
                            notes,
                            field_idx,
                        };
                        return;
                    }
                    let entry = SecretEntry {
                        id: String::new(),
                        title: title.trim().to_string(),
                        category,
                        username: username.trim().to_string(),
                        secret_value,
                        url: url.trim().to_string(),
                        tags: tags
                            .split(',')
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect(),
                        notes,
                        created_at: String::new(),
                        updated_at: String::new(),
                    };
                    match app.secrets.upsert_entry(entry) {
                        Ok(_) => app
                            .anim
                            .push_toast("Encrypted secret saved", ToastLevel::Success),
                        Err(e) => app
                            .anim
                            .push_toast(format!("Save failed: {e}"), ToastLevel::Error),
                    }
                }
                _ => {
                    app.modal = Modal::AddSecret {
                        title,
                        category,
                        username,
                        secret_value,
                        url,
                        tags,
                        notes,
                        field_idx,
                    };
                }
            }
        }
        Modal::ChangePassword {
            mut new_pass,
            mut confirm_pass,
            mut field_idx,
        } => match key.code {
            KeyCode::Tab => {
                field_idx = (field_idx + 1) % 2;
                app.modal = Modal::ChangePassword {
                    new_pass,
                    confirm_pass,
                    field_idx,
                };
            }
            KeyCode::Backspace => {
                if field_idx == 0 {
                    new_pass.pop();
                } else {
                    confirm_pass.pop();
                }
                app.modal = Modal::ChangePassword {
                    new_pass,
                    confirm_pass,
                    field_idx,
                };
            }
            KeyCode::Char(c) => {
                if field_idx == 0 {
                    new_pass.push(c);
                } else {
                    confirm_pass.push(c);
                }
                app.modal = Modal::ChangePassword {
                    new_pass,
                    confirm_pass,
                    field_idx,
                };
            }
            KeyCode::Enter => {
                if new_pass != confirm_pass {
                    app.anim
                        .push_toast("Passwords do not match", ToastLevel::Warning);
                    app.modal = Modal::ChangePassword {
                        new_pass,
                        confirm_pass,
                        field_idx,
                    };
                    return;
                }
                let (m, i, p) = app.config.security.kdf_profile.params();
                let kdf = KdfParams {
                    mem_kib: m,
                    iterations: i,
                    parallelism: p,
                };
                match app.secrets.change_master_password(&new_pass, kdf) {
                    Ok(()) => app.anim.push_toast(
                        "Master password updated & vault re-encrypted",
                        ToastLevel::Success,
                    ),
                    Err(e) => app
                        .anim
                        .push_toast(format!("Password change failed: {e}"), ToastLevel::Error),
                }
            }
            _ => {
                app.modal = Modal::ChangePassword {
                    new_pass,
                    confirm_pass,
                    field_idx,
                };
            }
        },
        Modal::EditSettingText {
            setting_idx,
            label,
            mut value,
        } => match key.code {
            KeyCode::Backspace => {
                value.pop();
                app.modal = Modal::EditSettingText {
                    setting_idx,
                    label,
                    value,
                };
            }
            KeyCode::Char(c) => {
                value.push(c);
                app.modal = Modal::EditSettingText {
                    setting_idx,
                    label,
                    value,
                };
            }
            KeyCode::Enter => {
                let kind = SettingKind::ALL[setting_idx];
                match kind {
                    SettingKind::VaultPath => {
                        app.config.vault_path = PathBuf::from(value.trim());
                        app.save_config();
                        app.anim.push_toast(
                            "Vault path saved (restart or press r)",
                            ToastLevel::Success,
                        );
                    }
                    SettingKind::EmbeddingModel => {
                        app.config.embeddings.model = value.trim().to_string();
                        app.save_config();
                    }
                    SettingKind::EmbeddingBaseUrl => {
                        app.config.embeddings.base_url = value.trim().to_string();
                        app.save_config();
                    }
                    SettingKind::EmbeddingChunkSize => {
                        if let Ok(n) = value.trim().parse::<usize>() {
                            app.config.embeddings.chunk_size = n.clamp(250, 4000);
                            app.save_config();
                        }
                    }
                    SettingKind::LlmModel => {
                        app.config.llm.model = value.trim().to_string();
                        app.save_config();
                    }
                    SettingKind::LlmBaseUrl => {
                        app.config.llm.base_url = value.trim().to_string();
                        app.save_config();
                    }
                    SettingKind::LlmApiKeyEnv => {
                        app.config.llm.api_key_env = value.trim().to_string();
                        app.save_config();
                    }
                    SettingKind::LlmRagTopK => {
                        if let Ok(n) = value.trim().parse::<usize>() {
                            app.config.llm.rag_top_k = n.clamp(1, 20);
                            app.save_config();
                        }
                    }
                    SettingKind::AutoLockSecs => {
                        if let Ok(n) = value.trim().parse::<u64>() {
                            app.config.security.auto_lock_secs = n;
                            app.save_config();
                        }
                    }
                    SettingKind::ClipboardClearSecs => {
                        if let Ok(n) = value.trim().parse::<u64>() {
                            app.config.security.clipboard_clear_secs = n.clamp(5, 300);
                            app.save_config();
                        }
                    }
                    SettingKind::EditorCmd => {
                        let v = value.trim();
                        app.config.ui.editor = if v.is_empty() {
                            None
                        } else {
                            Some(v.to_string())
                        };
                        app.save_config();
                    }
                    _ => {}
                }
                app.anim
                    .push_toast(format!("Saved {label}"), ToastLevel::Success);
            }
            _ => {
                app.modal = Modal::EditSettingText {
                    setting_idx,
                    label,
                    value,
                };
            }
        },
    }
}
