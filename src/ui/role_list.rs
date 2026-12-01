use chrono::Utc;
use ratatui::{
    layout::{Constraint, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Row, Table, TableState, Wrap},
    Frame,
};

use crate::app::{App, Pane};
use crate::client::models::{RoleStatus, RoleType};

/// Below these widths the Scope (resources) or Access (groups) column is
/// dropped so the role name stays readable; it is still in the details panel.
const SCOPE_COLUMN_MIN_WIDTH: u16 = 80;
const ACCESS_COLUMN_MIN_WIDTH: u16 = 50;

pub fn render(f: &mut Frame, area: Rect, app: &App) {
    let is_groups = app.active_pane == Pane::Groups;
    let show_second = if is_groups {
        area.width >= ACCESS_COLUMN_MIN_WIDTH
    } else {
        area.width >= SCOPE_COLUMN_MIN_WIDTH
    };

    let pane_label = app.active_pane.label();
    let title = if app.filter_text.is_empty() {
        format!(" {pane_label} ")
    } else {
        format!(" {pane_label} [/{}] ", app.filter_text)
    };
    let border_color = if is_groups {
        Color::Magenta
    } else {
        Color::Cyan
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .border_style(Style::default().fg(border_color));

    if app.filtered_indices.is_empty() {
        render_empty(f, area, app, block);
        return;
    }

    let mut header_cols = if is_groups {
        vec!["", "Group", "Access", "Status", "Expires"]
    } else {
        vec!["", "Role", "Scope", "Status", "Expires"]
    };
    if !show_second {
        header_cols.remove(2);
    }

    let header = Row::new(header_cols)
        .style(
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )
        .bottom_margin(0);

    let roles = app.active_roles();

    let rows: Vec<Row> = app
        .filtered_indices
        .iter()
        .map(|&role_idx| {
            let role = &roles[role_idx];

            let selector = if role.selected { "●" } else { " " };

            let (col1, col2) = if is_groups {
                let access = match role.role_type {
                    RoleType::GroupOwner => "Owner",
                    RoleType::GroupMember => "Member",
                    _ => "",
                };
                (role.role_name.clone(), access.to_string())
            } else {
                (role.role_name.clone(), role.scope_display_name.clone())
            };

            let status_span = match &role.status {
                RoleStatus::Eligible => Span::styled("Eligible", Style::default().fg(Color::Gray)),
                RoleStatus::Active { .. } => {
                    Span::styled("Active", Style::default().fg(Color::Green))
                }
                RoleStatus::Activating => {
                    Span::styled("Activating", Style::default().fg(Color::Yellow))
                }
                RoleStatus::Failed(_) => Span::styled("Failed", Style::default().fg(Color::Red)),
            };

            let expires = match &role.status {
                RoleStatus::Active {
                    expires_at: Some(exp),
                } => {
                    let remaining = *exp - Utc::now();
                    if remaining.num_seconds() > 0 {
                        let hours = remaining.num_hours();
                        let mins = remaining.num_minutes() % 60;
                        format!("{hours}h {mins:02}m")
                    } else {
                        "Expired".to_string()
                    }
                }
                _ => String::new(),
            };

            let mut cells = vec![
                Line::from(selector),
                Line::from(col1),
                Line::from(col2),
                Line::from(status_span),
                Line::from(expires),
            ];
            if !show_second {
                cells.remove(2);
            }
            Row::new(cells)
        })
        .collect();

    // Name takes the spare width; fixed columns fit their longest value
    // ("Activating", "12h 05m").
    let second = if is_groups {
        Constraint::Length(6)
    } else {
        Constraint::Fill(2)
    };
    let mut widths = vec![
        Constraint::Length(1),
        Constraint::Fill(3),
        second,
        Constraint::Length(10),
        Constraint::Length(7),
    ];
    if !show_second {
        widths.remove(2);
    }

    let table = Table::new(rows, widths)
        .column_spacing(2)
        .header(header)
        .block(block)
        .row_highlight_style(
            Style::default()
                .bg(Color::DarkGray)
                .add_modifier(Modifier::BOLD),
        );

    // Keep the scroll offset between frames so the cursor stays visible
    // when the list is taller than the terminal.
    let mut state = TableState::default()
        .with_offset(app.table_offset.get())
        .with_selected(Some(app.selected));
    f.render_stateful_widget(table, area, &mut state);
    app.table_offset.set(state.offset());
}

/// Shown instead of the table when there is nothing to list, so long sign-in
/// prompts (device code, sign-in URL) wrap and stay readable.
fn render_empty(f: &mut Frame, area: Rect, app: &App, block: Block) {
    let status = app.active_status();
    let (text, color) = if !app.active_roles().is_empty() {
        (
            "No roles match the current filter".to_string(),
            Color::DarkGray,
        )
    } else if app.active_loading() || app.auth.is_none() || status != "Ready" {
        (status.to_string(), Color::Yellow)
    } else {
        ("No roles found".to_string(), Color::DarkGray)
    };
    let paragraph = Paragraph::new(text)
        .style(Style::default().fg(color))
        .wrap(Wrap { trim: false })
        .block(block);
    f.render_widget(paragraph, area);
}
