use crate::app::App;
use crate::theme::Palette;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Frame;

pub fn render(f: &mut Frame, app: &App, area: Rect, pal: &Palette) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(6)])
        .split(area);

    // Search input bar
    let glow = Palette::lerp_color(pal.accent, pal.border_focus, app.anim.pulse());
    let spinner = if app.search_busy {
        format!(" {} ", app.anim.spinner())
    } else {
        " ⌕ ".to_string()
    };
    let mode_badge = format!(" [{}] ", app.search_mode.short());
    let cursor = if app.search_input_active && (app.anim.tick / 20) % 2 == 0 {
        "▎"
    } else {
        ""
    };

    let input_line = Line::from(vec![
        Span::styled(spinner, Style::default().fg(glow).add_modifier(Modifier::BOLD)),
        Span::styled(
            mode_badge,
            Style::default()
                .fg(pal.bg)
                .bg(pal.accent_alt)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(&app.search_query, Style::default().fg(pal.fg)),
        Span::styled(cursor, Style::default().fg(pal.accent)),
    ]);

    let search_bar = Paragraph::new(input_line).block(
        Block::default()
            .title(" Hybrid Search (Ctrl+M: Mode · Enter: Open · Esc: Toggle Nav) ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(if app.search_input_active {
                glow
            } else {
                pal.border
            }))
            .style(Style::default().bg(pal.surface)),
    );
    f.render_widget(search_bar, rows[0]);

    // Results + Preview split
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(46), Constraint::Percentage(54)])
        .split(rows[1]);

    let items: Vec<ListItem> = app
        .search_hits
        .iter()
        .map(|h| {
            let bar_len = ((h.vector_score.clamp(0.0, 1.0)) * 8.0).round() as usize;
            let vec_bar = format!("{}{}", "█".repeat(bar_len), "░".repeat(8 - bar_len));
            ListItem::new(vec![
                Line::from(vec![
                    Span::styled(
                        &h.title,
                        Style::default().fg(pal.fg).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!("  ({})", h.rel_path),
                        Style::default().fg(pal.fg_muted),
                    ),
                ]),
                Line::from(vec![
                    Span::styled(
                        format!("  VEC {vec_bar} {:.0}%  ", h.vector_score * 100.0),
                        Style::default().fg(pal.accent),
                    ),
                    Span::styled(
                        format!("BM25 {:.2}  ", h.bm25_score),
                        Style::default().fg(pal.success),
                    ),
                    Span::styled(
                        format!("GRAPH {:.2}", h.graph_score),
                        Style::default().fg(pal.accent_alt),
                    ),
                ]),
                Line::from(Span::styled(
                    format!("  {}", h.snippet),
                    Style::default().fg(pal.fg_muted),
                )),
            ])
        })
        .collect();

    let mut state = ListState::default();
    if !app.search_hits.is_empty() {
        state.select(Some(app.search_selected.min(app.search_hits.len() - 1)));
    }

    let results_title = format!(
        " Results ({}) — {} ",
        app.search_hits.len(),
        app.search_mode.label()
    );
    let list = List::new(items)
        .block(
            Block::default()
                .title(results_title)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(pal.border))
                .style(Style::default().bg(pal.bg)),
        )
        .highlight_style(
            Style::default()
                .bg(pal.selection_bg)
                .add_modifier(Modifier::BOLD),
        );
    f.render_stateful_widget(list, cols[0], &mut state);

    // Preview pane
    let preview_text = app
        .search_hits
        .get(app.search_selected)
        .and_then(|hit| app.vault.get_note(&hit.rel_path))
        .map(|n| {
            format!(
                "# {}\nPath: {}\nTags: {}\n\n{}",
                n.title,
                n.rel_path,
                n.tags.join(", "),
                n.body_plain
            )
        })
        .unwrap_or_else(|| {
            "Type a natural-language query, keyword, or tag to search across your entire knowledge base.\n\n• HYBRID fuses SQLite FTS5 BM25 + Native Vector Embeddings + Knowledge Graph Centrality (RRF)\n• VECTOR searches pure semantic meaning\n• BM25 searches exact keywords\n• TAG filters hierarchical tags (e.g., projetos/courvee)".to_string()
        });

    let preview = Paragraph::new(preview_text)
        .style(Style::default().fg(pal.fg))
        .wrap(Wrap { trim: false })
        .block(
            Block::default()
                .title(" Live Preview ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(pal.border))
                .style(Style::default().bg(pal.bg)),
        );
    f.render_widget(preview, cols[1]);
}
