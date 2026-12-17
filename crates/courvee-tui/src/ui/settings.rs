use crate::app::{App, SettingKind};
use crate::theme::Palette;
use courvee_mcp::generate_mcp_client_snippet;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Frame;

pub fn render(f: &mut Frame, app: &App, area: Rect, pal: &Palette) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(58), Constraint::Percentage(42)])
        .split(area);

    let mut items: Vec<ListItem> = Vec::new();
    for kind in SettingKind::ALL {
        let value = setting_value(app, *kind);
        let is_action = matches!(
            kind,
            SettingKind::RebuildIndex | SettingKind::ChangeMasterPassword | SettingKind::CopyMcpConfig
        );
        let val_style = if is_action {
            Style::default().fg(pal.success).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(pal.border_focus)
        };
        items.push(ListItem::new(Line::from(vec![
            Span::styled(
                format!(" [{:<25}] ", kind.section()),
                Style::default().fg(pal.fg_muted),
            ),
            Span::styled(
                format!("{:<32} ", kind.label()),
                Style::default().fg(pal.fg),
            ),
            Span::styled(value, val_style),
        ])));
    }

    let mut state = ListState::default();
    state.select(Some(app.settings_selected.min(SettingKind::ALL.len() - 1)));

    let list = List::new(items)
        .block(
            Block::default()
                .title(" ⚙ Settings & Encryption Configuration (j/k: Navigate · Enter/Space: Edit/Toggle) ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(pal.accent))
                .style(Style::default().bg(pal.bg)),
        )
        .highlight_style(
            Style::default()
                .bg(pal.selection_bg)
                .fg(pal.warning)
                .add_modifier(Modifier::BOLD),
        );
    f.render_stateful_widget(list, cols[0], &mut state);

    // Right side: Live Crypto & MCP Inspector
    let right_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(48), Constraint::Percentage(52)])
        .split(cols[1]);

    let stats = app.vault.stats();
    let crypto_info = vec![
        Line::from(Span::styled(
            "Security & Encryption Posture",
            Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled("Cipher:         ", Style::default().fg(pal.fg_muted)),
            Span::styled("XChaCha20-Poly1305 (AEAD)", Style::default().fg(pal.success)),
        ]),
        Line::from(vec![
            Span::styled("Key Derivation: ", Style::default().fg(pal.fg_muted)),
            Span::styled(
                format!("Argon2id — {}", app.config.security.kdf_profile.label()),
                Style::default().fg(pal.fg),
            ),
        ]),
        Line::from(vec![
            Span::styled("Vault File:     ", Style::default().fg(pal.fg_muted)),
            Span::styled(
                if app.secrets.exists() {
                    ".courvee-vault.cvec (Git-safe)"
                } else {
                    "Not initialized yet (open 5 Vault)"
                },
                Style::default().fg(pal.warning),
            ),
        ]),
        Line::from(vec![
            Span::styled("Encrypted .md:  ", Style::default().fg(pal.fg_muted)),
            Span::styled(format!("{} files", stats.encrypted_files), Style::default().fg(pal.fg)),
        ]),
        Line::from(vec![
            Span::styled("Secret Blocks:  ", Style::default().fg(pal.fg_muted)),
            Span::styled(
                format!("{} notes (auto-stripped from index & LLM)", stats.notes_with_secrets),
                Style::default().fg(pal.fg),
            ),
        ]),
        Line::from(vec![
            Span::styled("Index Health:   ", Style::default().fg(pal.fg_muted)),
            Span::styled(
                format!(
                    "{} notes · {} chunks · {} broken links",
                    app.index_stats.indexed_notes, app.index_stats.total_chunks, stats.broken_links
                ),
                Style::default().fg(pal.accent_alt),
            ),
        ]),
    ];

    let crypto_panel = Paragraph::new(crypto_info)
        .wrap(Wrap { trim: false })
        .block(
            Block::default()
                .title(" 🛡 Security & Index Telemetry ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(pal.border))
                .style(Style::default().bg(pal.bg)),
        );
    f.render_widget(crypto_panel, right_rows[0]);

    let mcp_json = generate_mcp_client_snippet(&app.config.vault_path);
    let mcp_panel = Paragraph::new(mcp_json)
        .style(Style::default().fg(pal.success))
        .wrap(Wrap { trim: false })
        .block(
            Block::default()
                .title(" 🔌 MCP Server Config (Antigravity / Claude / Cursor) ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(pal.border))
                .style(Style::default().bg(pal.bg_alt)),
        );
    f.render_widget(mcp_panel, right_rows[1]);
}

pub fn setting_value(app: &App, kind: SettingKind) -> String {
    match kind {
        SettingKind::Theme => app.config.theme.label().to_string(),
        SettingKind::VaultPath => app.config.vault_path.to_string_lossy().to_string(),
        SettingKind::EmbeddingProvider => app.config.embeddings.provider.label().to_string(),
        SettingKind::EmbeddingModel => app.config.embeddings.model.clone(),
        SettingKind::EmbeddingDim => format!("{}d (Matryoshka MRL)", app.config.embeddings.embedding_dim),
        SettingKind::MultimodalAssets => {
            if app.config.embeddings.multimodal_assets {
                "Enabled (Images + Audio)".to_string()
            } else {
                "Text Only".to_string()
            }
        }
        SettingKind::EmbeddingBaseUrl => app.config.embeddings.base_url.clone(),
        SettingKind::EmbeddingChunkSize => app.config.embeddings.chunk_size.to_string(),
        SettingKind::RebuildIndex => {
            if app.index_busy {
                format!("{} Indexing...", app.anim.spinner())
            } else {
                "[Press Enter]".to_string()
            }
        }
        SettingKind::LlmProvider => app.config.llm.provider.label().to_string(),
        SettingKind::LlmModel => app.config.llm.model.clone(),
        SettingKind::LlmBaseUrl => app.config.llm.base_url.clone(),
        SettingKind::LlmApiKeyEnv => app.config.llm.api_key_env.clone(),
        SettingKind::LlmRagTopK => app.config.llm.rag_top_k.to_string(),
        SettingKind::KdfProfile => app.config.security.kdf_profile.label().to_string(),
        SettingKind::AutoLockSecs => format!("{}s", app.config.security.auto_lock_secs),
        SettingKind::ClipboardClearSecs => format!("{}s", app.config.security.clipboard_clear_secs),
        SettingKind::McpSecretPolicy => app.config.security.mcp_secret_policy.label().to_string(),
        SettingKind::ChangeMasterPassword => "[Press Enter]".to_string(),
        SettingKind::AnimationsToggle => {
            if app.config.ui.animations {
                "Enabled (60fps)".to_string()
            } else {
                "Disabled".to_string()
            }
        }
        SettingKind::GraphLabelsToggle => {
            if app.config.ui.show_graph_labels {
                "Shown".to_string()
            } else {
                "Selected Only".to_string()
            }
        }
        SettingKind::EditorCmd => app.config.resolve_editor(),
        SettingKind::CopyMcpConfig => "[Press Enter]".to_string(),
    }
}
