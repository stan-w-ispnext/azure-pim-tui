use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

use crate::app::App;
use crate::ui::modals::key;

/// Width the status message keeps before counts and key hints are dropped.
const STATUS_MIN_WIDTH: u16 = 24;

/// `(key label, description, key)`; each hint is also a clickable button.
type Hint = (&'static str, &'static str, KeyCode);

const FULL_HINTS: &[Hint] = &[
    ("Tab", "pane", KeyCode::Tab),
    ("a", "activate", KeyCode::Char('a')),
    ("d", "deactivate", KeyCode::Char('d')),
    ("r", "refresh", KeyCode::Char('r')),
    ("?", "help", KeyCode::Char('?')),
];
const SHORT_HINTS: &[Hint] = &[("?", "help", KeyCode::Char('?'))];

fn hint_text(hint: &Hint) -> String {
    format!("{}:{}", hint.0, hint.1)
}

fn hint_line(hints: &[Hint]) -> Line<'static> {
    let key_style = Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD);
    let mut spans = Vec::new();
    for (i, (k, desc, _)) in hints.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw(" "));
        }
        spans.push(Span::styled(*k, key_style));
        spans.push(Span::raw(format!(":{desc}")));
    }
    spans.push(Span::raw(" "));
    Line::from(spans)
}

fn counts_line(app: &App) -> Line<'static> {
    Line::from(vec![
        Span::raw(format!(
            "  {} eligible, {} active",
            app.eligible_count(),
            app.active_count()
        )),
        Span::styled(
            format!(" [{}] ", app.view_filter.label()),
            Style::default().fg(Color::Cyan),
        ),
    ])
}

fn width(line: &Line) -> u16 {
    u16::try_from(line.width()).unwrap_or(u16::MAX)
}

/// Where the status message, counts and hints go, and which hints fit.
struct Parts {
    status: Rect,
    counts: Option<(Rect, Line<'static>)>,
    hints: (Rect, &'static [Hint]),
}

fn parts(area: Rect, app: &App) -> Parts {
    let counts = counts_line(app);
    let fits = |lines: &[&Line]| {
        let used: u16 = lines.iter().map(|l| width(l)).sum();
        area.width >= STATUS_MIN_WIDTH.saturating_add(used)
    };
    let full = hint_line(FULL_HINTS);
    let short = hint_line(SHORT_HINTS);

    // Most informative combination that still leaves room for the status.
    let (show_counts, hints) = if fits(&[&counts, &full]) {
        (true, FULL_HINTS)
    } else if fits(&[&counts, &short]) {
        (true, SHORT_HINTS)
    } else {
        (false, SHORT_HINTS)
    };
    let hints_width = width(&hint_line(hints));
    let counts_width = if show_counts { width(&counts) } else { 0 };
    let [status, counts_rect, hints_rect] = Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length(counts_width),
        Constraint::Length(hints_width),
    ])
    .areas(area);

    Parts {
        status,
        counts: show_counts.then_some((counts_rect, counts)),
        hints: (hints_rect, hints),
    }
}

/// Each visible key hint and the key it stands for, for mouse clicks.
pub fn buttons(area: Rect, app: &App) -> Vec<(Rect, KeyEvent)> {
    let (rect, hints) = parts(area, app).hints;
    let mut x = rect.x;
    hints
        .iter()
        .map(|hint| {
            let w = hint_text(hint).chars().count() as u16;
            let button = Rect::new(x, rect.y, w, 1).intersection(rect);
            x += w + 1;
            (button, key(hint.2))
        })
        .collect()
}

pub fn render(f: &mut Frame, area: Rect, app: &App) {
    let is_loading = app.active_loading();
    // Multi-line messages (device code prompts) are shown in full in the role
    // list; here they have to fit on one line.
    let status_msg = app.active_status().replace('\n', " ");

    let status_color = if is_loading {
        Color::Yellow
    } else if status_msg.starts_with("Failed") || status_msg.starts_with("Auth failed") {
        Color::Red
    } else {
        Color::Green
    };

    let status = Paragraph::new(Line::from(vec![
        Span::styled(
            if is_loading { "⟳ " } else { "● " },
            Style::default().fg(status_color),
        ),
        Span::styled(status_msg, Style::default().fg(status_color)),
    ]));

    let parts = parts(area, app);
    f.render_widget(status, parts.status);
    if let Some((rect, line)) = parts.counts {
        f.render_widget(Paragraph::new(line).alignment(Alignment::Right), rect);
    }
    let (rect, hints) = parts.hints;
    f.render_widget(Paragraph::new(hint_line(hints)), rect);
}
