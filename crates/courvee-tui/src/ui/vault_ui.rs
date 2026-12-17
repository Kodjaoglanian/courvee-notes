use crate::app::App;
use crate::theme::Palette;
use courvee_crypto::password_strength;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Gauge, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Frame;

pub fn render(f: &mut Frame, app: &App, area: Rect, pal: &Palette) {
    if !app.secrets.is_unlocked() {
        render_locked_screen(f, app, area, pal);
    } else {
        render_unlocked_vault(f, app, area, pal);
    }
}

fn render_locked_screen(f: &mut Frame, app: &App, area: Rect, pal: &Palette) {
    let exists = app.secrets.exists();
    let glow = Palette::lerp_color(pal.accent, pal.warning, app.anim.pulse());

    let box_area = crate::ui::centered_rect(64, 62, area);
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([
            Constraint::Length(5),
            Constraint::Length(3),
            Constraint::Length(if exists { 1 } else { 3 }),
            Constraint::Length(3),
            Constraint::Min(3),
        ])
        .split(box_area);

    let outer = Block::default()
        .title(if exists {
            " 🔒 Encrypted Vault — Unlock Required "
        } else {
            " 🛡 Initialize Zero-Trust Encrypted Vault "
        })
        .borders(Borders::ALL)
        .border_style(Style::default().fg(glow))
        .style(Style::default().bg(pal.surface));
    f.render_widget(outer, box_area);

    let intro = Paragraph::new(vec![
        Line::from(Span::styled(
            "Argon2id + XChaCha20-Poly1305 Authenticated Encryption",
            Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            format!(
                "KDF Profile: {}  │  MCP Policy: {}",
                app.config.security.kdf_profile.label(),
                app.config.security.mcp_secret_policy.label()
            ),
            Style::default().fg(pal.fg_muted),
        )),
        Line::from(Span::styled(
            if exists {
                "Enter your master password to decrypt credentials, .md.cvec notes, and inline ```secret``` blocks."
            } else {
                "Create a strong master password. Your encrypted vault (.courvee-vault.cvec) is safe to commit to Git!"
            },
            Style::default().fg(pal.fg),
        )),
    ])
    .wrap(Wrap { trim: true });
    f.render_widget(intro, rows[0]);

    let masked: String = "•".repeat(app.vault_password_input.chars().count());
    let cursor1 = if !app.vault_confirm_focus && (app.anim.tick / 20) % 2 == 0 {
        "▎"
    } else {
        ""
    };
    let pass_box = Paragraph::new(Line::from(vec![
        Span::styled(" 🔑 ", Style::default().fg(pal.warning)),
        Span::styled(masked, Style::default().fg(pal.fg)),
        Span::styled(cursor1, Style::default().fg(pal.accent)),
    ]))
    .block(
        Block::default()
            .title(" Master Password ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(if !app.vault_confirm_focus {
                pal.border_focus
            } else {
                pal.border
            }))
            .style(Style::default().bg(pal.bg)),
    );
    f.render_widget(pass_box, rows[1]);

    if !exists {
        let masked2: String = "•".repeat(app.vault_password_confirm.chars().count());
        let cursor2 = if app.vault_confirm_focus && (app.anim.tick / 20) % 2 == 0 {
            "▎"
        } else {
            ""
        };
        let confirm_box = Paragraph::new(Line::from(vec![
            Span::styled(" ✓ ", Style::default().fg(pal.success)),
            Span::styled(masked2, Style::default().fg(pal.fg)),
            Span::styled(cursor2, Style::default().fg(pal.accent)),
        ]))
        .block(
            Block::default()
                .title(" Confirm Master Password (Tab to switch) ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(if app.vault_confirm_focus {
                    pal.border_focus
                } else {
                    pal.border
                }))
                .style(Style::default().bg(pal.bg)),
        );
        f.render_widget(confirm_box, rows[2]);
    }

    // Live Password Strength Gauge
    let (score, label) = password_strength(&app.vault_password_input);
    let gauge_col = match score {
        0..=29 => pal.danger,
        30..=59 => pal.warning,
        _ => pal.success,
    };
    let gauge = Gauge::default()
        .block(
            Block::default()
                .title(format!(" Entropy Meter: {label} ({score}/100) "))
                .borders(Borders::ALL)
                .border_style(Style::default().fg(pal.border)),
        )
        .gauge_style(Style::default().fg(gauge_col).bg(pal.bg_alt))
        .percent(score as u16);
    f.render_widget(gauge, rows[3]);

    let hint = Paragraph::new(Line::from(vec![
        Span::styled("Enter", Style::default().fg(pal.accent).add_modifier(Modifier::BOLD)),
        Span::styled(
            if exists {
                ": Unlock Vault   "
            } else {
                ": Create & Unlock Vault   Tab: Next Field   "
            },
            Style::default().fg(pal.fg_muted),
        ),
        Span::styled("6", Style::default().fg(pal.accent).add_modifier(Modifier::BOLD)),
        Span::styled(": Encryption Settings", Style::default().fg(pal.fg_muted)),
    ]));
    f.render_widget(hint, rows[4]);
}

fn render_unlocked_vault(f: &mut Frame, app: &App, area: Rect, pal: &Palette) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(42), Constraint::Percentage(58)])
        .split(area);

    let entries = app.secrets.entries();
    let items: Vec<ListItem> = entries
        .iter()
        .map(|e| {
            ListItem::new(vec![
                Line::from(vec![
                    Span::styled(format!(" {} ", e.category.icon()), Style::default().fg(pal.accent)),
                    Span::styled(&e.title, Style::default().fg(pal.fg).add_modifier(Modifier::BOLD)),
                    Span::styled(
                        format!("  [{}]", e.category.label()),
                        Style::default().fg(pal.accent_alt),
                    ),
                ]),
                Line::from(Span::styled(
                    format!("    {}  {}", e.username, e.url),
                    Style::default().fg(pal.fg_muted),
                )),
            ])
        })
        .collect();

    let mut state = ListState::default();
    if !entries.is_empty() {
        state.select(Some(app.vault_selected.min(entries.len() - 1)));
    }

    let rem = app.vault_auto_lock_remaining().unwrap_or(0);
    let left_title = format!(
        " 🔓 Credentials ({}) · Auto-lock {}m{:02}s ",
        entries.len(),
        rem / 60,
        rem % 60
    );
    let list = List::new(items)
        .block(
            Block::default()
                .title(left_title)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(pal.success))
                .style(Style::default().bg(pal.bg)),
        )
        .highlight_style(
            Style::default()
                .bg(pal.selection_bg)
                .fg(pal.border_focus)
                .add_modifier(Modifier::BOLD),
        );
    f.render_stateful_widget(list, cols[0], &mut state);

    // Right panel: Credential Inspector + Actions
    let detail_lines = if let Some(e) = app.selected_secret() {
        let secret_display = if app.vault_reveal_secret {
            e.secret_value.clone()
        } else {
            "•".repeat(e.secret_value.chars().count().clamp(8, 28))
        };
        vec![
            Line::from(vec![
                Span::styled("Title:      ", Style::default().fg(pal.fg_muted)),
                Span::styled(&e.title, Style::default().fg(pal.accent).add_modifier(Modifier::BOLD)),
            ]),
            Line::from(vec![
                Span::styled("Category:   ", Style::default().fg(pal.fg_muted)),
                Span::styled(
                    format!("{} {}", e.category.icon(), e.category.label()),
                    Style::default().fg(pal.accent_alt),
                ),
            ]),
            Line::from(vec![
                Span::styled("Username:   ", Style::default().fg(pal.fg_muted)),
                Span::styled(&e.username, Style::default().fg(pal.fg)),
            ]),
            Line::from(vec![
                Span::styled("Secret:     ", Style::default().fg(pal.fg_muted)),
                Span::styled(
                    secret_display,
                    Style::default()
                        .fg(if app.vault_reveal_secret {
                            pal.warning
                        } else {
                            pal.fg_muted
                        })
                        .add_modifier(Modifier::BOLD),
                ),
            ]),
            Line::from(vec![
                Span::styled("URL / Host: ", Style::default().fg(pal.fg_muted)),
                Span::styled(&e.url, Style::default().fg(pal.border_focus)),
            ]),
            Line::from(vec![
                Span::styled("Tags:       ", Style::default().fg(pal.fg_muted)),
                Span::styled(e.tags.join(", "), Style::default().fg(pal.success)),
            ]),
            Line::from(vec![
                Span::styled("Updated:    ", Style::default().fg(pal.fg_muted)),
                Span::styled(&e.updated_at, Style::default().fg(pal.fg_muted)),
            ]),
            Line::from(""),
            Line::from(Span::styled("Notes:", Style::default().fg(pal.accent))),
            Line::from(Span::styled(&e.notes, Style::default().fg(pal.fg))),
            Line::from(""),
            Line::from(Span::styled(
                "──────────────────────────────────────────",
                Style::default().fg(pal.border),
            )),
            Line::from(Span::styled(
                "Actions: [a] Add Secret  [Space] Reveal/Hide  [y] Copy Secret (auto-clear)",
                Style::default().fg(pal.accent),
            )),
            Line::from(Span::styled(
                "         [u] Copy User   [d] Delete           [x] Encrypt/Decrypt Active Note",
                Style::default().fg(pal.accent_alt),
            )),
            Line::from(Span::styled(
                "         [L] Lock Vault Immediately           [Tip] Name an entry `llm-api-key` for AI",
                Style::default().fg(pal.fg_muted),
            )),
        ]
    } else {
        vec![
            Line::from(Span::styled(
                "Your encrypted vault is unlocked and empty.",
                Style::default().fg(pal.fg),
            )),
            Line::from(""),
            Line::from(Span::styled(
                "• Press [a] to store your first API key, password, or env secret.",
                Style::default().fg(pal.accent),
            )),
            Line::from(Span::styled(
                "• Tip: Store an entry titled `llm-api-key` to power [4 AI Memory] without plaintext env vars!",
                Style::default().fg(pal.success),
            )),
            Line::from(Span::styled(
                "• Press [x] to encrypt/decrypt the active Markdown note (.md <-> .md.cvec).",
                Style::default().fg(pal.accent_alt),
            )),
            Line::from(Span::styled(
                "• Press [L] to lock & zeroize master key from memory.",
                Style::default().fg(pal.warning),
            )),
        ]
    };

    let detail = Paragraph::new(detail_lines)
        .wrap(Wrap { trim: false })
        .block(
            Block::default()
                .title(" Secret Details & Zero-Trust Controls ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(pal.border))
                .style(Style::default().bg(pal.bg)),
        );
    f.render_widget(detail, cols[1]);
}
