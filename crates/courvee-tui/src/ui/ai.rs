use crate::app::App;
use crate::theme::Palette;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, Paragraph, Wrap};
use ratatui::Frame;

pub fn render(f: &mut Frame, app: &App, area: Rect, pal: &Palette) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(72), Constraint::Percentage(28)])
        .split(area);

    let chat_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(6), Constraint::Length(3)])
        .split(cols[0]);

    let mut lines: Vec<Line<'static>> = Vec::new();
    let msg_count = app.ai_messages.len();

    for (msg_idx, msg) in app.ai_messages.iter().enumerate() {
        let is_last = msg_idx + 1 == msg_count;
        let is_streaming_this = is_last && app.ai_busy && msg.role == "assistant";

        let (prefix, col) = if msg.role == "user" {
            ("YOU", pal.accent)
        } else {
            ("COURVEE AI", pal.accent_alt)
        };
        lines.push(Line::from(Span::styled(
            format!("── {prefix} ──"),
            Style::default().fg(col).add_modifier(Modifier::BOLD),
        )));

        // Collapsible Thinking & Context trace for assistant messages
        if msg.role == "assistant" {
            let thinking_text = msg.thinking.as_deref().unwrap_or("").trim();
            let has_trace = !thinking_text.is_empty()
                || !msg.retrieved_notes.is_empty()
                || is_streaming_this;

            if has_trace {
                let think_lines: Vec<&str> = if thinking_text.is_empty() {
                    Vec::new()
                } else {
                    thinking_text.lines().collect()
                };
                let arrow = if app.ai_show_thinking { "▾" } else { "▸" };
                let live_badge = if is_streaming_this {
                    format!(" {} {}", app.anim.spinner(), app.ai_status_text)
                } else {
                    String::new()
                };
                let summary = format!(
                    " {arrow} 💭 Thinking & Context ({} notes · {} lines){live_badge}  [Ctrl+T]",
                    msg.retrieved_notes.len(),
                    think_lines.len()
                );
                lines.push(Line::from(Span::styled(
                    summary,
                    Style::default()
                        .fg(if is_streaming_this {
                            pal.warning
                        } else {
                            pal.fg_muted
                        })
                        .add_modifier(Modifier::ITALIC),
                )));

                if app.ai_show_thinking {
                    if !msg.retrieved_notes.is_empty() {
                        lines.push(Line::from(vec![
                            Span::styled(" │ ", Style::default().fg(pal.border)),
                            Span::styled(
                                "Context notes: ",
                                Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
                            ),
                            Span::styled(
                                msg.retrieved_notes.join(", "),
                                Style::default().fg(pal.fg_muted),
                            ),
                        ]));
                    }
                    for tl in think_lines.iter().take(40) {
                        lines.push(Line::from(vec![
                            Span::styled(" │ ", Style::default().fg(pal.border)),
                            Span::styled(
                                (*tl).to_string(),
                                Style::default()
                                    .fg(pal.fg_muted)
                                    .add_modifier(Modifier::ITALIC),
                            ),
                        ]));
                    }
                    if think_lines.len() > 40 {
                        lines.push(Line::from(Span::styled(
                            format!(" │ … ({} more thinking lines)", think_lines.len() - 40),
                            Style::default().fg(pal.fg_muted),
                        )));
                    }
                }
            }
        }

        // Render Markdown content
        render_markdown_lines(&msg.content, pal, &mut lines);
        lines.push(Line::from(""));
    }

    let think_hint = if app.ai_show_thinking {
        "Ctrl+T: Hide Thinking"
    } else {
        "Ctrl+T: Show Thinking"
    };
    let chat_title = format!(
        " AI Memory RAG ({} · {}) — {think_hint} · Ctrl+S: Summarize · Esc: Scroll ",
        app.config.llm.provider.label(),
        app.config.llm.model
    );

    let inner_height = chat_rows[0].height.saturating_sub(2) as usize;
    let total_lines = lines.len();
    let auto_scroll = total_lines.saturating_sub(inner_height) as u16;
    let scroll_y = if app.ai_input_active {
        auto_scroll
    } else {
        app.ai_scroll.min(auto_scroll)
    };

    let chat_widget = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .scroll((scroll_y, 0))
        .block(
            Block::default()
                .title(chat_title)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(pal.border))
                .style(Style::default().bg(pal.bg)),
        );
    f.render_widget(chat_widget, chat_rows[0]);

    // Input bar
    let glow = Palette::lerp_color(pal.accent, pal.accent_alt, app.anim.pulse());
    let cursor = if app.ai_input_active && (app.anim.tick / 20) % 2 == 0 {
        "▎"
    } else {
        ""
    };
    let input = Paragraph::new(Line::from(vec![
        Span::styled(
            " ✦ ",
            Style::default().fg(glow).add_modifier(Modifier::BOLD),
        ),
        Span::styled(&app.ai_input, Style::default().fg(pal.fg)),
        Span::styled(cursor, Style::default().fg(pal.accent)),
    ]))
    .block(
        Block::default()
            .title(" Ask your Knowledge Base (Enter to send) ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(if app.ai_input_active {
                glow
            } else {
                pal.border
            }))
            .style(Style::default().bg(pal.surface)),
    );
    f.render_widget(input, chat_rows[1]);

    // Right sidebar: Retrieved RAG Citations
    let items: Vec<ListItem> = if app.ai_citations.is_empty() {
        vec![
            ListItem::new(Line::from(Span::styled(
                "No citations yet.",
                Style::default().fg(pal.fg_muted),
            ))),
            ListItem::new(Line::from(Span::styled(
                "Ask a question to retrieve",
                Style::default().fg(pal.fg_muted),
            ))),
            ListItem::new(Line::from(Span::styled(
                "top-K grounded notes.",
                Style::default().fg(pal.fg_muted),
            ))),
        ]
    } else {
        app.ai_citations
            .iter()
            .enumerate()
            .map(|(i, c)| {
                ListItem::new(vec![
                    Line::from(vec![
                        Span::styled(
                            format!(" [{}] ", i + 1),
                            Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(&c.title, Style::default().fg(pal.fg)),
                    ]),
                    Line::from(Span::styled(
                        format!("     {} ({:.0}%)", c.rel_path, c.vector_score * 100.0),
                        Style::default().fg(pal.fg_muted),
                    )),
                ])
            })
            .collect()
    };

    let cites = List::new(items).block(
        Block::default()
            .title(format!(" RAG Sources (Top-{}) ", app.config.llm.rag_top_k))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(pal.border))
            .style(Style::default().bg(pal.bg)),
    );
    f.render_widget(cites, cols[1]);
}

/// Rich Markdown renderer for AI chat responses: headings, code blocks, tables,
/// blockquotes, bullet lists, **bold**, `inline code`, and [[wikilinks]].
fn render_markdown_lines(text: &str, pal: &Palette, out: &mut Vec<Line<'static>>) {
    let mut in_code = false;
    for raw in text.lines() {
        let trimmed = raw.trim_start();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            let lang = trimmed.trim_start_matches("```").trim();
            let label = if in_code && !lang.is_empty() {
                format!("┌─ {lang} ")
            } else if in_code {
                "┌─ code ".to_string()
            } else {
                "└───────".to_string()
            };
            out.push(Line::from(Span::styled(
                label,
                Style::default().fg(pal.fg_muted),
            )));
            continue;
        }
        if in_code {
            out.push(Line::from(Span::styled(
                format!("│ {raw}"),
                Style::default().fg(pal.success).bg(pal.bg_alt),
            )));
            continue;
        }

        // Markdown table separator row (`|---|---|`)
        if trimmed.starts_with('|')
            && trimmed.ends_with('|')
            && trimmed
                .chars()
                .all(|c| matches!(c, '|' | '-' | ':' | ' '))
        {
            out.push(Line::from(Span::styled(
                "  ──────────────────────────────────────────────────",
                Style::default().fg(pal.border),
            )));
            continue;
        }

        // Markdown table row (`| col1 | col2 |`)
        if trimmed.starts_with('|') && trimmed.ends_with('|') {
            let cells: Vec<&str> = trimmed
                .trim_matches('|')
                .split('|')
                .map(|c| c.trim())
                .collect();
            let mut spans = vec![Span::styled("  │ ", Style::default().fg(pal.border))];
            for (ci, cell) in cells.iter().enumerate() {
                if ci > 0 {
                    spans.push(Span::styled(" │ ", Style::default().fg(pal.border)));
                }
                spans.extend(parse_inline_spans(cell, pal, pal.fg));
            }
            spans.push(Span::styled(" │", Style::default().fg(pal.border)));
            out.push(Line::from(spans));
            continue;
        }

        if let Some(h) = trimmed.strip_prefix("# ") {
            out.push(Line::from(Span::styled(
                h.to_string(),
                Style::default()
                    .fg(pal.accent)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
            )));
        } else if let Some(h) = trimmed.strip_prefix("## ") {
            out.push(Line::from(Span::styled(
                format!("▸ {h}"),
                Style::default()
                    .fg(pal.accent_alt)
                    .add_modifier(Modifier::BOLD),
            )));
        } else if let Some(h) = trimmed.strip_prefix("### ") {
            out.push(Line::from(Span::styled(
                format!("  ▪ {h}"),
                Style::default()
                    .fg(pal.border_focus)
                    .add_modifier(Modifier::BOLD),
            )));
        } else if let Some(q) = trimmed.strip_prefix("> ") {
            let mut spans = vec![Span::styled("▎ ", Style::default().fg(pal.warning))];
            spans.extend(parse_inline_spans(q, pal, pal.fg_muted));
            out.push(Line::from(spans));
        } else if let Some(item) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            let mut spans = vec![Span::styled("  • ", Style::default().fg(pal.accent))];
            spans.extend(parse_inline_spans(item, pal, pal.fg));
            out.push(Line::from(spans));
        } else {
            out.push(Line::from(parse_inline_spans(raw, pal, pal.fg)));
        }
    }
}

/// Parse inline `**bold**`, `` `code` ``, and `[[wikilinks]]` into styled spans.
fn parse_inline_spans(text: &str, pal: &Palette, base_fg: ratatui::style::Color) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut rest = text;

    while !rest.is_empty() {
        let next_bold = rest.find("**");
        let next_code = rest.find('`');
        let next_wiki = rest.find("[[");

        let earliest = [next_bold, next_code, next_wiki]
            .into_iter()
            .flatten()
            .min();

        let Some(pos) = earliest else {
            spans.push(Span::styled(rest.to_string(), Style::default().fg(base_fg)));
            break;
        };

        if pos > 0 {
            spans.push(Span::styled(
                rest[..pos].to_string(),
                Style::default().fg(base_fg),
            ));
        }
        let after = &rest[pos..];

        if after.starts_with("**") {
            let inner = &after[2..];
            if let Some(end) = inner.find("**") {
                spans.push(Span::styled(
                    inner[..end].to_string(),
                    Style::default()
                        .fg(pal.fg)
                        .add_modifier(Modifier::BOLD),
                ));
                rest = &inner[end + 2..];
            } else {
                spans.push(Span::styled("**".to_string(), Style::default().fg(base_fg)));
                rest = inner;
            }
        } else if after.starts_with('`') {
            let inner = &after[1..];
            if let Some(end) = inner.find('`') {
                spans.push(Span::styled(
                    format!(" {} ", &inner[..end]),
                    Style::default().fg(pal.success).bg(pal.bg_alt),
                ));
                rest = &inner[end + 1..];
            } else {
                spans.push(Span::styled("`".to_string(), Style::default().fg(base_fg)));
                rest = inner;
            }
        } else if after.starts_with("[[") {
            let inner = &after[2..];
            if let Some(end) = inner.find("]]") {
                spans.push(Span::styled(
                    format!("⟦{}⟧", &inner[..end]),
                    Style::default()
                        .fg(pal.border_focus)
                        .add_modifier(Modifier::BOLD),
                ));
                rest = &inner[end + 2..];
            } else {
                spans.push(Span::styled("[[".to_string(), Style::default().fg(base_fg)));
                rest = inner;
            }
        }
    }

    spans
}
