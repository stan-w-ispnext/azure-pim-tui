use ratatui::{
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

use crate::app::App;

/// Width the status message keeps before counts and key hints are dropped.
const STATUS_MIN_WIDTH: u16 = 24;

const FULL_HINTS: &[(&str, &str)] = &[
    ("Tab", "pane"),
    ("a", "activate"),
    ("d", "deactivate"),
    ("r", "refresh"),
    ("?", "help"),
];
const SHORT_HINTS: &[(&str, &str)] = &[("?", "help")];

fn hint_line(hints: &[(&'static str, &'static str)]) -> Line<'static> {
    let key = Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD);
    let mut spans = Vec::new();
    for (i, (k, desc)) in hints.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw(" "));
        }
        spans.push(Span::styled(*k, key));
        spans.push(Span::raw(format!(":{desc}")));
    }
    spans.push(Span::raw(" "));
    Line::from(spans)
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

    let counts = Line::from(vec![
        Span::raw(format!(
            "  {} eligible, {} active",
            app.eligible_count(),
            app.active_count()
        )),
        Span::styled(
            format!(" [{}] ", app.view_filter.label()),
            Style::default().fg(Color::Cyan),
        ),
    ]);
    let full = hint_line(FULL_HINTS);
    let short = hint_line(SHORT_HINTS);

    let width = |line: &Line| u16::try_from(line.width()).unwrap_or(u16::MAX);
    let fits = |parts: &[&Line]| {
        let used: u16 = parts.iter().map(|l| width(l)).sum();
        area.width >= STATUS_MIN_WIDTH.saturating_add(used)
    };

    // Most informative combination that still leaves room for the status.
    let parts: Vec<&Line> = if fits(&[&counts, &full]) {
        vec![&counts, &full]
    } else if fits(&[&counts, &short]) {
        vec![&counts, &short]
    } else {
        vec![&short]
    };

    let mut constraints = vec![Constraint::Min(0)];
    constraints.extend(parts.iter().map(|l| Constraint::Length(width(l))));
    let chunks = Layout::horizontal(constraints).split(area);

    f.render_widget(status, chunks[0]);
    for (line, chunk) in parts.into_iter().zip(chunks.iter().skip(1)) {
        f.render_widget(
            Paragraph::new(line.clone()).alignment(Alignment::Right),
            *chunk,
        );
    }
}
