pub mod ai;
pub mod explorer;
pub mod graph;
pub mod modals;
pub mod search;
pub mod settings;
pub mod vault_ui;

use crate::anim::ToastLevel;
use crate::app::{ActiveTab, App, Modal};
use crate::theme::Palette;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};
use ratatui::Frame;

pub fn render(f: &mut Frame, app: &App) {
    let pal = app.palette();
    let area = f.area();

    // Fill background
    f.render_widget(Block::default().style(Style::default().bg(pal.bg)), area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(8),
            Constraint::Length(1),
        ])
        .split(area);

    render_header(f, app, chunks[0], &pal);

    match app.active_tab {
        ActiveTab::Explorer => explorer::render(f, app, chunks[1], &pal),
        ActiveTab::Search => search::render(f, app, chunks[1], &pal),
        ActiveTab::Graph => graph::render(f, app, chunks[1], &pal),
        ActiveTab::AiChat => ai::render(f, app, chunks[1], &pal),
        ActiveTab::Vault => vault_ui::render(f, app, chunks[1], &pal),
        ActiveTab::Settings => settings::render(f, app, chunks[1], &pal),
    }

    render_status_bar(f, app, chunks[2], &pal);
    render_toasts(f, app, area, &pal);

    if app.modal != Modal::None {
        modals::render(f, app, area, &pal);
    }
}

fn render_header(f: &mut Frame, app: &App, area: Rect, pal: &Palette) {
    let pulse_color = if app.config.ui.animations {
        Palette::lerp_color(pal.accent, pal.accent_alt, app.anim.pulse())
    } else {
        pal.accent
    };

    let mut spans = vec![
        Span::styled(
            " ◈ COURVEE ",
            Style::default()
                .fg(pal.bg)
                .bg(pulse_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
    ];

    for tab in ActiveTab::ALL {
        let active = *tab == app.active_tab;
        if active {
            let tab_bg = Palette::lerp_color(pal.surface, pal.selection_bg, app.anim.tab_transition);
            spans.push(Span::styled(
                format!(" {} ", tab.label()),
                Style::default()
                    .fg(pal.border_focus)
                    .bg(tab_bg)
                    .add_modifier(Modifier::BOLD),
            ));
        } else {
            spans.push(Span::styled(
                format!(" {} ", tab.label()),
                Style::default().fg(pal.fg_muted),
            ));
        }
        spans.push(Span::raw(" "));
    }

    // Right-aligned status pills
    if app.index_busy {
        spans.push(Span::styled(
            format!("  {} Indexing ", app.anim.spinner()),
            Style::default().fg(pal.warning).add_modifier(Modifier::BOLD),
        ));
    }

    if app.secrets.is_unlocked() {
        let rem = app.vault_auto_lock_remaining().unwrap_or(0);
        spans.push(Span::styled(
            format!("  🔓 UNLOCKED ({}m{:02}s) ", rem / 60, rem % 60),
            Style::default().fg(pal.success).add_modifier(Modifier::BOLD),
        ));
    } else {
        spans.push(Span::styled(
            "  🔒 LOCKED ",
            Style::default().fg(pal.fg_muted),
        ));
    }

    let header = Paragraph::new(Line::from(spans)).block(
        Block::default()
            .borders(Borders::BOTTOM)
            .border_style(Style::default().fg(pal.border))
            .style(Style::default().bg(pal.bg_alt)),
    );
    f.render_widget(header, area);
}

fn render_status_bar(f: &mut Frame, app: &App, area: Rect, pal: &Palette) {
    let vault_name = app
        .config
        .vault_path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "vault".to_string());

    let activity = if app.index_busy || app.search_busy || app.ai_busy {
        format!(" {} ", app.anim.pulse_bar())
    } else {
        " ● ".to_string()
    };

    let line = Line::from(vec![
        Span::styled(
            activity,
            Style::default().fg(if app.index_busy || app.ai_busy {
                pal.warning
            } else {
                pal.success
            }),
        ),
        Span::styled(
            format!("{vault_name} "),
            Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(
                "│ {} notes │ {} chunks ({}) │ ",
                app.vault.notes.len(),
                app.index_stats.total_chunks,
                app.index_stats.provider
            ),
            Style::default().fg(pal.fg_muted),
        ),
        Span::styled(
            "1-6:Tabs  /:Search  Ctrl+P:Palette  n:New  e:Edit  ?:Help  q:Quit",
            Style::default().fg(pal.fg),
        ),
    ]);

    f.render_widget(
        Paragraph::new(line).style(Style::default().bg(pal.bg_alt)),
        area,
    );
}

fn render_toasts(f: &mut Frame, app: &App, area: Rect, pal: &Palette) {
    if app.anim.toasts.is_empty() || area.width < 30 || area.height < 8 {
        return;
    }

    for (i, toast) in app.anim.toasts.iter().rev().enumerate() {
        let progress = toast.slide_progress();
        let width = (toast.message.chars().count() as u16 + 8)
            .min(area.width.saturating_sub(4))
            .max(20);
        let slide_offset = ((1.0 - progress) * 10.0) as u16;
        let x = area.width.saturating_sub(width + 2).saturating_add(slide_offset);
        let y = area.height.saturating_sub(4 + (i as u16) * 3);
        if x >= area.width || y < 3 {
            continue;
        }
        let rect = Rect {
            x,
            y,
            width: width.min(area.width - x),
            height: 3,
        };
        let (icon, color) = match toast.level {
            ToastLevel::Info => ("ℹ", pal.accent),
            ToastLevel::Success => ("✓", pal.success),
            ToastLevel::Warning => ("⚠", pal.warning),
            ToastLevel::Error => ("✗", pal.danger),
        };
        f.render_widget(Clear, rect);
        let widget = Paragraph::new(Line::from(vec![
            Span::styled(format!(" {icon} "), Style::default().fg(color).add_modifier(Modifier::BOLD)),
            Span::styled(&toast.message, Style::default().fg(pal.fg)),
        ]))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(color))
                .style(Style::default().bg(pal.surface)),
        );
        f.render_widget(widget, rect);
    }
}

pub fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let v = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(v[1])[1]
}
