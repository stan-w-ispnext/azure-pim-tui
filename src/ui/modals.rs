use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
    Frame,
};

use crate::app::{ActivationForm, ActiveModal, App, ModalField};
use crate::ui::{boxed_height, centered};

const ACTIVATE_WIDTH: u16 = 72;
const DEACTIVATE_WIDTH: u16 = 60;
const ACCOUNTS_WIDTH: u16 = 60;

pub fn render(f: &mut Frame, area: Rect, app: &App) {
    match &app.modal {
        ActiveModal::Activate { role_index, form } => {
            let role = &app.active_roles()[*role_index];
            render_activate_modal(
                f,
                area,
                &role.role_name,
                &role.scope_display_name,
                form,
                false,
                1,
            );
        }
        ActiveModal::BulkActivate { indices, form } => {
            render_activate_modal(f, area, "Multiple Roles", "", form, true, indices.len());
        }
        ActiveModal::DeactivateConfirm { role_index } => {
            let role = &app.active_roles()[*role_index];
            render_deactivate_modal(f, area, &role.role_name, &role.scope_display_name);
        }
        ActiveModal::Accounts { selected } => {
            render_accounts_modal(f, area, app, *selected);
        }
        ActiveModal::Help => {
            crate::ui::help::render(f, area);
        }
        ActiveModal::None => {}
    }
}

fn render_activate_modal(
    f: &mut Frame,
    area: Rect,
    role_name: &str,
    scope_name: &str,
    form: &ActivationForm,
    is_bulk: bool,
    count: usize,
) {
    let title = if is_bulk {
        format!(" Activate {count} Roles ")
    } else {
        " Activate Role ".to_string()
    };

    let mut lines = vec![];

    if !is_bulk {
        lines.push(Line::from(vec![
            Span::styled("Role: ", Style::default().add_modifier(Modifier::BOLD)),
            Span::raw(role_name),
        ]));
        lines.push(Line::from(vec![
            Span::styled("Scope: ", Style::default().add_modifier(Modifier::BOLD)),
            Span::raw(scope_name),
        ]));
    } else {
        lines.push(Line::from(Span::styled(
            format!("Activating {count} selected roles"),
            Style::default().add_modifier(Modifier::BOLD),
        )));
    }

    lines.push(Line::from(""));
    for &field in form.fields() {
        let focused = form.focused == field;
        let style = if focused {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        };
        lines.push(Line::from(vec![
            Span::styled(
                format!("{}: ", field.label()),
                Style::default().add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("[{}{}]", form.value(field), if focused { "▏" } else { "" }),
                style,
            ),
        ]));
        if field == ModalField::TicketNumber {
            let mut spans = vec![Span::raw("  ")];
            if let Some(issue) = form.current_issue() {
                spans.push(Span::styled(
                    issue.summary.clone(),
                    Style::default().fg(Color::Yellow),
                ));
            }
            if !form.jira_issues.is_empty() {
                let position = form
                    .jira_selected
                    .map_or("-".to_string(), |i| (i + 1).to_string());
                spans.push(Span::styled(
                    format!("  ({position}/{} ↑/↓)", form.jira_issues.len()),
                    Style::default().fg(Color::DarkGray),
                ));
            }
            if spans.len() > 1 {
                lines.push(Line::from(spans));
            }
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Tab/Shift+Tab: switch field  Enter: activate  Esc: cancel",
        Style::default().fg(Color::DarkGray),
    )));

    render_box(f, area, lines, title, Color::Cyan, ACTIVATE_WIDTH);
}

fn render_deactivate_modal(f: &mut Frame, area: Rect, role_name: &str, scope_name: &str) {
    let lines = vec![
        Line::from(vec![
            Span::styled("Role: ", Style::default().add_modifier(Modifier::BOLD)),
            Span::raw(role_name),
        ]),
        Line::from(vec![
            Span::styled("Scope: ", Style::default().add_modifier(Modifier::BOLD)),
            Span::raw(scope_name),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            "Deactivate this role?",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "Enter: confirm  Esc: cancel",
            Style::default().fg(Color::DarkGray),
        )),
    ];

    render_box(
        f,
        area,
        lines,
        " Deactivate Role ".to_string(),
        Color::Yellow,
        DEACTIVATE_WIDTH,
    );
}

fn render_accounts_modal(f: &mut Frame, area: Rect, app: &App, selected: usize) {
    let highlight = Style::default()
        .bg(Color::DarkGray)
        .add_modifier(Modifier::BOLD);
    let dim = Style::default().fg(Color::DarkGray);

    let mut lines = Vec::new();
    for (i, account) in app.accounts.iter().enumerate() {
        let in_use = app.current_account.as_ref() == Some(&account.oid);
        let style = if i == selected {
            highlight
        } else {
            Style::default()
        };
        let mut spans = vec![Span::styled(
            format!("{} {}", if in_use { "●" } else { " " }, account.upn),
            style,
        )];
        if in_use {
            spans.push(Span::styled(
                "  (in use)",
                Style::default().fg(Color::Green),
            ));
        }
        lines.push(Line::from(spans));
    }
    let add_style = if selected == app.accounts.len() {
        highlight
    } else {
        Style::default().fg(Color::Cyan)
    };
    lines.push(Line::from(Span::styled(
        "+ Sign in with another account",
        add_style,
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "↑/↓: choose  Enter: switch  x: remove  Esc: close",
        dim,
    )));

    render_box(
        f,
        area,
        lines,
        " Accounts ".to_string(),
        Color::Cyan,
        ACCOUNTS_WIDTH,
    );
}

/// Draws `lines` in a bordered box sized to its content, at most `max_width`
/// wide and never larger than the terminal. Long lines wrap.
fn render_box(
    f: &mut Frame,
    area: Rect,
    lines: Vec<Line>,
    title: String,
    color: Color,
    max_width: u16,
) {
    let width = max_width.min(area.width);
    let modal_area = centered(width, boxed_height(&lines, width), area);
    f.render_widget(Clear, modal_area);

    let paragraph = Paragraph::new(lines).wrap(Wrap { trim: false }).block(
        Block::default()
            .borders(Borders::ALL)
            .title(title)
            .border_style(Style::default().fg(color)),
    );
    f.render_widget(paragraph, modal_area);
}
