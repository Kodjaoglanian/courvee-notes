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

    let mut lines: Vec<Line> = Vec::new();
    for msg in &app.ai_messages {
        let (prefix, col) = if msg.role == "user" {
            ("YOU", pal.accent)
        } else {
            ("COURVEE AI", pal.accent_alt)
        };
        lines.push(Line::from(Span::styled(
            format!("── {prefix} ──"),
            Style::default().fg(col).add_modifier(Modifier::BOLD),
        )));
        for l in msg.content.lines() {
            lines.push(Line::from(Span::styled(
                l.to_string(),
                Style::default().fg(pal.fg),
            )));
        }
        lines.push(Line::from(""));
    }

    if app.ai_busy {
        lines.push(Line::from(vec![
            Span::styled(
                format!(" {} Retrieving vault context & querying {}...", app.anim.spinner(), app.config.llm.model),
                Style::default().fg(pal.warning).add_modifier(Modifier::BOLD),
            ),
        ]));
    }

    let chat_title = format!(
        " AI Memory RAG ({} · {}) — Esc: Scroll · Ctrl+S: Summarize Active Note ",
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
        Span::styled(" ✦ ", Style::default().fg(glow).add_modifier(Modifier::BOLD)),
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
