use crate::app::{App, ExplorerFocus};
use crate::theme::Palette;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Frame;

pub fn render(f: &mut Frame, app: &App, area: Rect, pal: &Palette) {
    let sidebar_pct = app.config.ui.sidebar_width_pct.clamp(18, 36);
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(sidebar_pct),
            Constraint::Percentage(100 - sidebar_pct - 24),
            Constraint::Percentage(24),
        ])
        .split(area);

    render_sidebar(f, app, cols[0], pal);
    render_reader(f, app, cols[1], pal);
    render_inspector(f, app, cols[2], pal);
}

fn render_sidebar(f: &mut Frame, app: &App, area: Rect, pal: &Palette) {
    let focused = app.explorer_focus == ExplorerFocus::Sidebar;
    let border_col = if focused {
        Palette::lerp_color(pal.accent, pal.border_focus, app.anim.pulse())
    } else {
        pal.border
    };

    let filter_badge = match (&app.folder_filter, &app.tag_filter) {
        (Some(fld), _) => format!(" Notes [{fld}] (f:clear) "),
        (_, Some(tg)) => format!(" Notes [#{tg}] (f:clear) "),
        _ => format!(" Notes ({}) ", app.filtered_indices.len()),
    };

    let items: Vec<ListItem> = app
        .filtered_indices
        .iter()
        .map(|&idx| {
            let note = &app.vault.notes[idx];
            let icon = if note.is_encrypted_file {
                "🔒 "
            } else if note.has_secret_blocks {
                "🛡 "
            } else if note.is_context_contract {
                "◈ "
            } else if note.note_type.as_deref() == Some("moc") {
                "✦ "
            } else {
                "◦ "
            };
            let title_style = if note.is_encrypted_file {
                Style::default().fg(pal.warning)
            } else {
                Style::default().fg(pal.fg)
            };
            ListItem::new(vec![
                Line::from(vec![
                    Span::styled(icon, Style::default().fg(pal.accent)),
                    Span::styled(&note.title, title_style),
                ]),
                Line::from(Span::styled(
                    format!("   {}", note.rel_path),
                    Style::default().fg(pal.fg_muted),
                )),
            ])
        })
        .collect();

    let mut state = ListState::default();
    if !app.filtered_indices.is_empty() {
        state.select(Some(app.selected_note_pos));
    }

    let list = List::new(items)
        .block(
            Block::default()
                .title(filter_badge)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(border_col))
                .style(Style::default().bg(pal.bg)),
        )
        .highlight_style(
            Style::default()
                .bg(pal.selection_bg)
                .fg(pal.border_focus)
                .add_modifier(Modifier::BOLD),
        );

    f.render_stateful_widget(list, area, &mut state);
}

fn render_reader(f: &mut Frame, app: &App, area: Rect, pal: &Palette) {
    let focused = app.explorer_focus == ExplorerFocus::Reader;
    let border_col = if focused {
        Palette::lerp_color(pal.accent, pal.border_focus, app.anim.pulse())
    } else {
        pal.border
    };

    let Some(note) = app.current_note() else {
        let empty = Paragraph::new("No notes match the current filter. Press [n] to create a note.")
            .style(Style::default().fg(pal.fg_muted))
            .block(
                Block::default()
                    .title(" Reader ")
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(border_col)),
            );
        f.render_widget(empty, area);
        return;
    };

    let mut lines: Vec<Line> = Vec::new();

    // Frontmatter badges bar
    let mut meta_spans = Vec::new();
    if let Some(ty) = &note.note_type {
        meta_spans.push(Span::styled(
            format!(" {ty} "),
            Style::default()
                .fg(pal.bg)
                .bg(pal.accent)
                .add_modifier(Modifier::BOLD),
        ));
        meta_spans.push(Span::raw(" "));
    }
    if let Some(st) = &note.status {
        let st_col = match st.as_str() {
            "canonical" => pal.success,
            "draft" => pal.warning,
            "deprecated" | "encrypted" => pal.danger,
            _ => pal.accent_alt,
        };
        meta_spans.push(Span::styled(
            format!(" {st} "),
            Style::default().fg(pal.bg).bg(st_col),
        ));
        meta_spans.push(Span::raw(" "));
    }
    if let Some(upd) = &note.updated {
        meta_spans.push(Span::styled(
            format!("⏱ {upd}  "),
            Style::default().fg(pal.fg_muted),
        ));
    }
    for tag in note.tags.iter().take(6) {
        meta_spans.push(Span::styled(
            format!("#{tag} "),
            Style::default().fg(pal.accent_alt),
        ));
    }
    if !meta_spans.is_empty() {
        lines.push(Line::from(meta_spans));
        lines.push(Line::from(Span::styled(
            "─".repeat(area.width.saturating_sub(4) as usize),
            Style::default().fg(pal.border),
        )));
    }

    // Determine display body (handle encrypted notes and inline secret blocks)
    let raw_body = if note.is_encrypted_file {
        if let Some(decrypted) = app.decrypted_cache.get(&note.rel_path) {
            decrypted.clone()
        } else {
            format!(
                "🔒 Encrypted Note (`{}`)\n\n> [!warning] Vault is locked.\n> Switch to [5 Vault] to unlock with your master password, then return here to read in memory.",
                note.rel_path
            )
        }
    } else if note.has_secret_blocks && app.secrets.is_unlocked() {
        app.secrets.decrypt_inline_blocks(&note.body)
    } else {
        note.body.clone()
    };

    // Rich Markdown styling
    let mut in_code = false;
    for raw_line in raw_body.lines() {
        let trimmed = raw_line.trim_start();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            let color = if trimmed.contains("secret") {
                pal.warning
            } else {
                pal.fg_muted
            };
            lines.push(Line::from(Span::styled(
                raw_line.to_string(),
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            )));
            continue;
        }
        if in_code {
            lines.push(Line::from(Span::styled(
                format!("  {raw_line}"),
                Style::default().fg(pal.success).bg(pal.bg_alt),
            )));
            continue;
        }

        if let Some(h) = trimmed.strip_prefix("# ") {
            lines.push(Line::from(Span::styled(
                h.to_string(),
                Style::default()
                    .fg(pal.accent)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
            )));
        } else if let Some(h) = trimmed.strip_prefix("## ") {
            lines.push(Line::from(Span::styled(
                format!("▸ {h}"),
                Style::default()
                    .fg(pal.accent_alt)
                    .add_modifier(Modifier::BOLD),
            )));
        } else if let Some(h) = trimmed.strip_prefix("### ") {
            lines.push(Line::from(Span::styled(
                format!("  ▪ {h}"),
                Style::default()
                    .fg(pal.border_focus)
                    .add_modifier(Modifier::BOLD),
            )));
        } else if trimmed.starts_with("> [!") {
            let col = if trimmed.contains("[!warning]") || trimmed.contains("[!danger]") {
                pal.warning
            } else if trimmed.contains("[!todo]") {
                pal.accent_alt
            } else {
                pal.accent
            };
            lines.push(Line::from(Span::styled(
                raw_line.to_string(),
                Style::default().fg(col).add_modifier(Modifier::BOLD),
            )));
        } else if trimmed.starts_with('>') {
            lines.push(Line::from(Span::styled(
                raw_line.to_string(),
                Style::default().fg(pal.fg_muted).add_modifier(Modifier::ITALIC),
            )));
        } else {
            lines.push(style_inline_markdown(raw_line, pal));
        }
    }

    let title = format!(" {} ({}w) ", note.title, note.word_count);
    let scroll_y = app.anim.scroll_current.round().max(0.0) as u16;
    let paragraph = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .scroll((scroll_y, 0))
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(border_col))
                .style(Style::default().bg(pal.bg)),
        );

    f.render_widget(paragraph, area);
}

fn style_inline_markdown(line: &str, pal: &Palette) -> Line<'static> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find("[[") {
        if start > 0 {
            spans.push(Span::styled(
                rest[..start].to_string(),
                Style::default().fg(pal.fg),
            ));
        }
        let after = &rest[start + 2..];
        if let Some(end) = after.find("]]") {
            let target = &after[..end];
            spans.push(Span::styled(
                format!("⟦{target}⟧"),
                Style::default()
                    .fg(pal.border_focus)
                    .add_modifier(Modifier::BOLD),
            ));
            rest = &after[end + 2..];
        } else {
            spans.push(Span::styled(
                rest[start..].to_string(),
                Style::default().fg(pal.fg),
            ));
            rest = "";
            break;
        }
    }
    if !rest.is_empty() {
        spans.push(Span::styled(rest.to_string(), Style::default().fg(pal.fg)));
    }
    Line::from(spans)
}

fn render_inspector(f: &mut Frame, app: &App, area: Rect, pal: &Palette) {
    let focused = app.explorer_focus == ExplorerFocus::Inspector;
    let border_col = if focused {
        Palette::lerp_color(pal.accent, pal.border_focus, app.anim.pulse())
    } else {
        pal.border
    };

    let Some(note) = app.current_note() else {
        return;
    };

    let backlinks = app.vault.graph.backlinks_of(&note.rel_path);
    let outgoing = app.vault.graph.outgoing_of(&note.rel_path);

    let mut items: Vec<ListItem> = Vec::new();

    items.push(ListItem::new(Line::from(Span::styled(
        format!("── Backlinks ({}) ──", backlinks.len()),
        Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
    ))));
    for bl in backlinks {
        items.push(ListItem::new(Line::from(vec![
            Span::styled(" ← ", Style::default().fg(pal.success)),
            Span::styled(bl.clone(), Style::default().fg(pal.fg)),
        ])));
    }

    items.push(ListItem::new(Line::from(Span::styled(
        format!("── Outgoing ({}) ──", outgoing.len()),
        Style::default().fg(pal.accent_alt).add_modifier(Modifier::BOLD),
    ))));
    for out in outgoing {
        items.push(ListItem::new(Line::from(vec![
            Span::styled(" → ", Style::default().fg(pal.border_focus)),
            Span::styled(out.clone(), Style::default().fg(pal.fg)),
        ])));
    }

    items.push(ListItem::new(Line::from(Span::styled(
        format!("── Semantic Related ({}) ──", app.related_cache.len()),
        Style::default().fg(pal.warning).add_modifier(Modifier::BOLD),
    ))));
    for (rel, score) in &app.related_cache {
        items.push(ListItem::new(Line::from(vec![
            Span::styled(format!(" {:.0}% ", score * 100.0), Style::default().fg(pal.warning)),
            Span::styled(rel.clone(), Style::default().fg(pal.fg)),
        ])));
    }

    let mut state = ListState::default();
    if focused && !items.is_empty() {
        state.select(Some(app.inspector_selected.min(items.len() - 1)));
    }

    let list = List::new(items)
        .block(
            Block::default()
                .title(" Graph & Related ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(border_col))
                .style(Style::default().bg(pal.bg)),
        )
        .highlight_style(
            Style::default()
                .bg(pal.selection_bg)
                .fg(pal.border_focus)
                .add_modifier(Modifier::BOLD),
        );

    f.render_stateful_widget(list, area, &mut state);
}
