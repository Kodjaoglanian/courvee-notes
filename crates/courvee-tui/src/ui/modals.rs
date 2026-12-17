use crate::app::{App, Modal};
use crate::theme::Palette;
use crate::ui::centered_rect;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Frame;

pub fn render(f: &mut Frame, app: &App, area: Rect, pal: &Palette) {
    match &app.modal {
        Modal::None => {}
        Modal::Help => render_help(f, area, pal),
        Modal::CommandPalette { query, selected } => {
            render_command_palette(f, app, area, pal, query, *selected)
        }
        Modal::NewNote {
            rel_path,
            title,
            note_type,
            tags,
            field_idx,
        } => render_new_note(f, area, pal, rel_path, title, note_type, tags, *field_idx),
        Modal::AddSecret {
            title,
            category,
            username,
            secret_value,
            url,
            tags,
            notes,
            field_idx,
        } => render_add_secret(
            f,
            area,
            pal,
            title,
            category.label(),
            username,
            secret_value,
            url,
            tags,
            notes,
            *field_idx,
        ),
        Modal::ChangePassword {
            new_pass,
            confirm_pass,
            field_idx,
        } => render_change_password(f, area, pal, new_pass, confirm_pass, *field_idx),
        Modal::EditSettingText { label, value, .. } => {
            render_edit_setting(f, area, pal, label, value)
        }
    }
}

fn render_help(f: &mut Frame, area: Rect, pal: &Palette) {
    let rect = centered_rect(68, 72, area);
    f.render_widget(Clear, rect);
    let lines = vec![
        Line::from(Span::styled(
            "Courvee Notes — Keybindings",
            Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled("Global Navigation", Style::default().fg(pal.accent_alt).add_modifier(Modifier::BOLD))),
        Line::from("  1..6            Switch tabs (Explorer, Search, Graph, AI, Vault, Settings)"),
        Line::from("  Tab / Shift+Tab Cycle tabs or panes"),
        Line::from("  Ctrl+P / Ctrl+K Open Command Palette (quick note & action switcher)"),
        Line::from("  /               Jump straight to Hybrid Search"),
        Line::from("  n               Create a new Markdown note from template"),
        Line::from("  e               Edit active note in $EDITOR (auto-reloads & re-indexes)"),
        Line::from("  r               Reload vault & sync embeddings"),
        Line::from("  ?               Toggle this help overlay"),
        Line::from("  q / Ctrl+C      Quit"),
        Line::from(""),
        Line::from(Span::styled("Explorer & Graph", Style::default().fg(pal.accent_alt).add_modifier(Modifier::BOLD))),
        Line::from("  j / k / ↑ / ↓   Move selection or smooth-scroll reader"),
        Line::from("  h / l / ← / →   Switch focus between Sidebar, Reader, and Graph Inspector"),
        Line::from("  Enter           Open note / jump to backlink, outgoing link, or graph node"),
        Line::from("  f               Cycle folder filter"),
        Line::from(""),
        Line::from(Span::styled("Encrypted Vault (5)", Style::default().fg(pal.accent_alt).add_modifier(Modifier::BOLD))),
        Line::from("  a               Add new encrypted credential (API key, login, env, note)"),
        Line::from("  Space           Reveal / mask selected secret value"),
        Line::from("  y / u           Copy secret (with auto-clear) / copy username"),
        Line::from("  x               Encrypt or decrypt active Markdown note (.md <-> .md.cvec)"),
        Line::from("  L               Lock vault immediately & zeroize keys from RAM"),
    ];
    let p = Paragraph::new(lines)
        .style(Style::default().fg(pal.fg))
        .wrap(Wrap { trim: false })
        .block(
            Block::default()
                .title(" ? Help (Esc or ? to close) ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(pal.accent))
                .style(Style::default().bg(pal.surface)),
        );
    f.render_widget(p, rect);
}

pub fn palette_matches(app: &App, query: &str) -> Vec<(String, String)> {
    let q = query.to_lowercase();
    let mut results = Vec::new();

    let actions = [
        (":new", "Create new Markdown note"),
        (":reindex", "Rebuild full FTS5 + Vector embedding index"),
        (":lock", "Lock encrypted vault immediately"),
        (":theme", "Cycle color theme"),
        (":mcp", "Copy MCP client JSON config to clipboard"),
    ];
    for (cmd, desc) in actions {
        if q.is_empty() || cmd.contains(&q) || desc.to_lowercase().contains(&q) {
            results.push((cmd.to_string(), format!("Action — {desc}")));
        }
    }

    for n in &app.vault.notes {
        if q.is_empty()
            || n.title.to_lowercase().contains(&q)
            || n.rel_path.to_lowercase().contains(&q)
            || n.tags.iter().any(|t| t.to_lowercase().contains(&q))
        {
            results.push((n.rel_path.clone(), n.title.clone()));
            if results.len() >= 24 {
                break;
            }
        }
    }
    results
}

fn render_command_palette(
    f: &mut Frame,
    app: &App,
    area: Rect,
    pal: &Palette,
    query: &str,
    selected: usize,
) {
    let rect = centered_rect(64, 58, area);
    f.render_widget(Clear, rect);

    let matches = palette_matches(app, query);
    let items: Vec<ListItem> = matches
        .iter()
        .map(|(k, v)| {
            ListItem::new(Line::from(vec![
                Span::styled(format!(" {k:<34} "), Style::default().fg(pal.accent)),
                Span::styled(v, Style::default().fg(pal.fg)),
            ]))
        })
        .collect();

    let mut state = ListState::default();
    if !matches.is_empty() {
        state.select(Some(selected.min(matches.len() - 1)));
    }

    let list = List::new(items)
        .block(
            Block::default()
                .title(format!(" ⌘ Command Palette > {query}▎ "))
                .borders(Borders::ALL)
                .border_style(Style::default().fg(pal.border_focus))
                .style(Style::default().bg(pal.surface)),
        )
        .highlight_style(
            Style::default()
                .bg(pal.selection_bg)
                .fg(pal.warning)
                .add_modifier(Modifier::BOLD),
        );
    f.render_stateful_widget(list, rect, &mut state);
}

#[allow(clippy::too_many_arguments)]
fn render_new_note(
    f: &mut Frame,
    area: Rect,
    pal: &Palette,
    rel_path: &str,
    title: &str,
    note_type: &str,
    tags: &str,
    field_idx: usize,
) {
    let rect = centered_rect(58, 44, area);
    f.render_widget(Clear, rect);
    let fields = [
        ("Relative Path (.md)", rel_path),
        ("Title", title),
        ("Type (knowledge/context/inbox/procedure/memory)", note_type),
        ("Tags (comma separated)", tags),
    ];
    let mut lines = vec![Line::from("")];
    for (i, (lbl, val)) in fields.iter().enumerate() {
        let active = i == field_idx;
        lines.push(Line::from(vec![
            Span::styled(
                if active { " ▸ " } else { "   " },
                Style::default().fg(pal.warning),
            ),
            Span::styled(
                format!("{lbl}: "),
                Style::default()
                    .fg(if active { pal.accent } else { pal.fg_muted })
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                if active {
                    format!("{val}▎")
                } else {
                    val.to_string()
                },
                Style::default().fg(pal.fg),
            ),
        ]));
        lines.push(Line::from(""));
    }
    lines.push(Line::from(Span::styled(
        "  Tab: Next Field · Enter: Create Note · Esc: Cancel",
        Style::default().fg(pal.fg_muted),
    )));
    let p = Paragraph::new(lines).block(
        Block::default()
            .title(" ✦ New Markdown Note ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(pal.accent))
            .style(Style::default().bg(pal.surface)),
    );
    f.render_widget(p, rect);
}

#[allow(clippy::too_many_arguments)]
fn render_add_secret(
    f: &mut Frame,
    area: Rect,
    pal: &Palette,
    title: &str,
    category: &str,
    username: &str,
    secret_value: &str,
    url: &str,
    tags: &str,
    notes: &str,
    field_idx: usize,
) {
    let rect = centered_rect(64, 58, area);
    f.render_widget(Clear, rect);
    let fields = [
        ("Title (e.g. llm-api-key, GitHub Token)", title),
        ("Category (Space to cycle)", category),
        ("Username / Account", username),
        ("Secret Value (Ctrl+G to generate strong password)", secret_value),
        ("URL / Host", url),
        ("Tags (comma separated)", tags),
        ("Notes", notes),
    ];
    let mut lines = vec![Line::from("")];
    for (i, (lbl, val)) in fields.iter().enumerate() {
        let active = i == field_idx;
        lines.push(Line::from(vec![
            Span::styled(
                if active { " ▸ " } else { "   " },
                Style::default().fg(pal.warning),
            ),
            Span::styled(
                format!("{lbl}: "),
                Style::default()
                    .fg(if active { pal.success } else { pal.fg_muted })
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                if active {
                    format!("{val}▎")
                } else {
                    val.to_string()
                },
                Style::default().fg(pal.fg),
            ),
        ]));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "  Tab: Next · Ctrl+G: Gen Password · Enter: Save Encrypted · Esc: Cancel",
        Style::default().fg(pal.fg_muted),
    )));
    let p = Paragraph::new(lines).wrap(Wrap { trim: false }).block(
        Block::default()
            .title(" 🔑 Add Encrypted Secret ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(pal.success))
            .style(Style::default().bg(pal.surface)),
    );
    f.render_widget(p, rect);
}

fn render_change_password(
    f: &mut Frame,
    area: Rect,
    pal: &Palette,
    new_pass: &str,
    confirm_pass: &str,
    field_idx: usize,
) {
    let rect = centered_rect(54, 34, area);
    f.render_widget(Clear, rect);
    let m1 = "•".repeat(new_pass.chars().count());
    let m2 = "•".repeat(confirm_pass.chars().count());
    let lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled(if field_idx == 0 { " ▸ " } else { "   " }, Style::default().fg(pal.warning)),
            Span::styled("New Master Password:     ", Style::default().fg(pal.accent)),
            Span::styled(format!("{m1}{}", if field_idx == 0 { "▎" } else { "" }), Style::default().fg(pal.fg)),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::styled(if field_idx == 1 { " ▸ " } else { "   " }, Style::default().fg(pal.warning)),
            Span::styled("Confirm Master Password: ", Style::default().fg(pal.accent)),
            Span::styled(format!("{m2}{}", if field_idx == 1 { "▎" } else { "" }), Style::default().fg(pal.fg)),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            "  Tab: Next · Enter: Re-encrypt Vault · Esc: Cancel",
            Style::default().fg(pal.fg_muted),
        )),
    ];
    let p = Paragraph::new(lines).block(
        Block::default()
            .title(" 🔑 Change Master Password ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(pal.warning))
            .style(Style::default().bg(pal.surface)),
    );
    f.render_widget(p, rect);
}

fn render_edit_setting(f: &mut Frame, area: Rect, pal: &Palette, label: &str, value: &str) {
    let rect = centered_rect(58, 24, area);
    f.render_widget(Clear, rect);
    let lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled(format!(" {label}: "), Style::default().fg(pal.accent).add_modifier(Modifier::BOLD)),
            Span::styled(format!("{value}▎"), Style::default().fg(pal.fg)),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            "  Enter: Save · Esc: Cancel",
            Style::default().fg(pal.fg_muted),
        )),
    ];
    let p = Paragraph::new(lines).block(
        Block::default()
            .title(" ⚙ Edit Setting ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(pal.border_focus))
            .style(Style::default().bg(pal.surface)),
    );
    f.render_widget(p, rect);
}
