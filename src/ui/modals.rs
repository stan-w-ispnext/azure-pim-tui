use ratatui::{
    layout::{Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph},
    Frame,
};

use crate::app::{ActivationForm, ActiveModal, App, ModalField};

pub fn render(f: &mut Frame, area: Rect, app: &App) {
    match &app.modal {
        ActiveModal::Activate { role, form } => {
            let Some(role) = app.find_role(app.active_pane, role) else {
                return;
            };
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
        ActiveModal::BulkActivate { roles, form } => {
            render_activate_modal(f, area, "Multiple Roles", "", form, true, roles.len());
        }
        ActiveModal::DeactivateConfirm { role } => {
            let Some(role) = app.find_role(app.active_pane, role) else {
                return;
            };
            render_deactivate_modal(f, area, &role.role_name, &role.scope_display_name);
        }
        ActiveModal::Help => {
            crate::ui::help::render(f, area);
        }
        ActiveModal::None => {}
    }
}

fn activate_modal_area(area: Rect, form: &ActivationForm) -> Rect {
    let height = if form.show_ticket { 50 } else { 40 };
    centered_rect(50, height, area)
}

/// Line inside the border that each field is drawn on; mirrors the layout
/// built in `render_activate_modal`.
fn field_lines(form: &ActivationForm, is_bulk: bool) -> Vec<(u16, ModalField)> {
    // Role + scope (or the bulk summary), then a blank line.
    let mut line: u16 = if is_bulk { 2 } else { 3 };
    let mut out = Vec::new();
    for &field in form.fields() {
        out.push((line, field));
        line += 1;
        let has_issue_line = form.current_issue().is_some() || !form.jira_issues.is_empty();
        if field == ModalField::TicketNumber && has_issue_line {
            line += 1;
        }
    }
    out
}

/// The form field under a mouse click, if any.
pub fn activate_field_at(
    area: Rect,
    form: &ActivationForm,
    is_bulk: bool,
    pos: Position,
) -> Option<ModalField> {
    let modal = activate_modal_area(area, form);
    let inside_x = pos.x > modal.x && pos.x < modal.right().saturating_sub(1);
    let inside_y = pos.y > modal.y && pos.y < modal.bottom().saturating_sub(1);
    if !inside_x || !inside_y {
        return None;
    }
    let line = pos.y - modal.y - 1;
    field_lines(form, is_bulk)
        .into_iter()
        .find_map(|(l, field)| (l == line).then_some(field))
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
    let modal_area = activate_modal_area(area, form);
    f.render_widget(Clear, modal_area);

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

    let paragraph = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::ALL)
            .title(title)
            .border_style(Style::default().fg(Color::Cyan)),
    );

    f.render_widget(paragraph, modal_area);
}

fn render_deactivate_modal(f: &mut Frame, area: Rect, role_name: &str, scope_name: &str) {
    let modal_area = centered_rect(45, 25, area);
    f.render_widget(Clear, modal_area);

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

    let paragraph = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Deactivate Role ")
            .border_style(Style::default().fg(Color::Yellow)),
    );

    f.render_widget(paragraph, modal_area);
}

fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let x = area.width.saturating_sub(area.width * percent_x / 100) / 2;
    let y = area.height.saturating_sub(area.height * percent_y / 100) / 2;
    let w = area.width * percent_x / 100;
    let h = area.height * percent_y / 100;
    Rect::new(area.x + x, area.y + y, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use ratatui::{backend::TestBackend, Terminal};

    /// Clicking each field's row in the drawn modal focuses that field.
    #[test]
    fn clicks_land_on_the_drawn_field() {
        let config = Config {
            ticket_fields_enabled: true,
            ..Config::default()
        };
        let form = ActivationForm::new(&config);
        let area = Rect::new(0, 0, 100, 40);

        let mut terminal = Terminal::new(TestBackend::new(100, 40)).unwrap();
        terminal
            .draw(|f| render_activate_modal(f, area, "Reader", "/s/a", &form, false, 1))
            .unwrap();
        let buf = terminal.backend().buffer().clone();
        let modal = activate_modal_area(area, &form);

        for &field in form.fields() {
            let label = format!("{}: ", field.label());
            let row = (modal.y..modal.bottom())
                .find(|&y| {
                    let text: String = (modal.x..modal.right())
                        .map(|x| buf[(x, y)].symbol().to_string())
                        .collect();
                    text.contains(&label)
                })
                .unwrap_or_else(|| panic!("{label} not drawn"));
            let pos = Position::new(modal.x + 3, row);
            assert_eq!(activate_field_at(area, &form, false, pos), Some(field));
        }
    }
}
