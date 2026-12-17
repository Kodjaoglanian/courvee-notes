use crate::app::App;
use crate::theme::Palette;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::canvas::{Canvas, Line as CanvasLine};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState};
use ratatui::Frame;

pub fn render(f: &mut Frame, app: &App, area: Rect, pal: &Palette) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(72), Constraint::Percentage(28)])
        .split(area);

    let nodes = &app.anim.graph_nodes;
    let edges = &app.anim.graph_edges;
    let selected_idx = app.graph_selected_node.min(nodes.len().saturating_sub(1));
    let show_labels = app.config.ui.show_graph_labels;

    let canvas = Canvas::default()
        .block(
            Block::default()
                .title(" Interactive 2D Knowledge Graph (j/k: Select · Enter: Jump & Recenter) ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(pal.accent))
                .style(Style::default().bg(pal.bg_alt)),
        )
        .marker(Marker::Braille)
        .x_bounds([-110.0, 110.0])
        .y_bounds([-85.0, 85.0])
        .paint(|ctx| {
            // Draw edges first
            for &(si, di) in edges {
                if let (Some(a), Some(b)) = (nodes.get(si), nodes.get(di)) {
                    let edge_col = if si == selected_idx || di == selected_idx {
                        pal.border_focus
                    } else {
                        pal.border
                    };
                    ctx.draw(&CanvasLine {
                        x1: a.x,
                        y1: a.y,
                        x2: b.x,
                        y2: b.y,
                        color: edge_col,
                    });
                }
            }

            // Draw nodes + labels
            for (idx, n) in nodes.iter().enumerate() {
                let is_sel = idx == selected_idx;
                let col = if is_sel {
                    pal.warning
                } else if n.hop == 0 {
                    pal.accent
                } else if n.hop == 1 {
                    pal.success
                } else {
                    pal.accent_alt
                };
                let glyph = if n.hop == 0 {
                    "◈"
                } else if is_sel {
                    "◉"
                } else {
                    "●"
                };
                let short_label: String = n.label.chars().take(20).collect();
                let text = if show_labels || is_sel || n.hop == 0 {
                    format!("{glyph} {short_label}")
                } else {
                    glyph.to_string()
                };
                ctx.print(
                    n.x,
                    n.y,
                    Span::styled(
                        text,
                        Style::default().fg(col).add_modifier(if is_sel || n.hop == 0 {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                    ),
                );
            }
        });

    f.render_widget(canvas, cols[0]);

    // Right panel: node list
    let items: Vec<ListItem> = nodes
        .iter()
        .map(|n| {
            let (badge, col) = match n.hop {
                0 => ("CENTER", pal.accent),
                1 => ("1-HOP ", pal.success),
                _ => ("2-HOP ", pal.accent_alt),
            };
            ListItem::new(vec![
                Line::from(vec![
                    Span::styled(
                        format!(" {badge} "),
                        Style::default().fg(pal.bg).bg(col).add_modifier(Modifier::BOLD),
                    ),
                    Span::raw(" "),
                    Span::styled(&n.label, Style::default().fg(pal.fg)),
                ]),
                Line::from(Span::styled(
                    format!("   {}", n.rel_path),
                    Style::default().fg(pal.fg_muted),
                )),
            ])
        })
        .collect();

    let mut state = ListState::default();
    if !nodes.is_empty() {
        state.select(Some(selected_idx));
    }

    let list = List::new(items)
        .block(
            Block::default()
                .title(format!(" Local Nodes ({}) ", nodes.len()))
                .borders(Borders::ALL)
                .border_style(Style::default().fg(pal.border))
                .style(Style::default().bg(pal.bg)),
        )
        .highlight_style(
            Style::default()
                .bg(pal.selection_bg)
                .fg(pal.warning)
                .add_modifier(Modifier::BOLD),
        );

    f.render_stateful_widget(list, cols[1], &mut state);
}
