//! Modal dialogs. Each dialog is described once by [`content`]: its lines and
//! which parts are clickable. Drawing and mouse hit-testing both use that
//! description, so clicks always land on what is shown.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    layout::{Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
    Frame,
};

use crate::app::{ActivationForm, ActiveModal, App, ModalField};
use crate::ui::{boxed_height, centered, wrapped_height};

const ACTIVATE_WIDTH: u16 = 72;
const DEACTIVATE_WIDTH: u16 = 60;
const ACCOUNTS_WIDTH: u16 = 60;
pub const HELP_WIDTH: u16 = 56;

/// What a mouse click on a modal does.
#[derive(Debug, Clone, PartialEq)]
pub enum ModalClick {
    /// Focus this activation form field.
    Field(ModalField),
    /// Act as if this key was pressed in the modal.
    Key(KeyEvent),
    /// Close the modal, then act as if this key was pressed in the main view.
    CloseThenKey(KeyEvent),
    /// Highlight this row of the account picker.
    AccountRow(usize),
    /// The click was outside the modal.
    Outside,
}

/// A clickable part of a modal: a whole line, or a column range of it.
pub struct Target {
    line: usize,
    /// Columns within the line; `None` makes the whole line clickable.
    cols: Option<(u16, u16)>,
    click: ModalClick,
}

/// Everything needed to draw a modal and resolve clicks on it.
pub struct ModalContent<'a> {
    lines: Vec<Line<'a>>,
    title: String,
    color: Color,
    max_width: u16,
    targets: Vec<Target>,
}

pub fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

pub fn char_key(c: char) -> KeyEvent {
    key(KeyCode::Char(c))
}

pub fn render(f: &mut Frame, area: Rect, app: &App) {
    let Some(content) = content(app) else {
        return;
    };
    let modal_area = box_area(area, &content);
    f.render_widget(Clear, modal_area);
    let paragraph = Paragraph::new(content.lines)
        .wrap(Wrap { trim: false })
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(content.title)
                .border_style(Style::default().fg(content.color)),
        );
    f.render_widget(paragraph, modal_area);
}

/// What clicking at `pos` does in the open modal, if anything.
pub fn click_at(area: Rect, app: &App, pos: Position) -> Option<ModalClick> {
    let content = content(app)?;
    let modal = box_area(area, &content);
    if !modal.contains(pos) {
        return Some(ModalClick::Outside);
    }
    let inner_x = modal.x + 1;
    let inner_width = modal.width.saturating_sub(2);
    if pos.x < inner_x || pos.x >= inner_x + inner_width {
        return None;
    }
    let col = pos.x - inner_x;
    let last_row = modal.bottom().saturating_sub(1);

    let lines = &content.lines;
    content.targets.iter().find_map(|target| {
        let row = modal.y + 1 + wrapped_height(&lines[..target.line], inner_width);
        let rows = wrapped_height(&lines[target.line..=target.line], inner_width);
        let hit = match target.cols {
            None => pos.y >= row && pos.y < row + rows,
            // Column ranges are only reliable when the line doesn't wrap.
            Some((start, end)) => rows == 1 && pos.y == row && col >= start && col < end,
        };
        (hit && pos.y < last_row).then(|| target.click.clone())
    })
}

fn box_area(area: Rect, content: &ModalContent) -> Rect {
    let width = content.max_width.min(area.width);
    centered(width, boxed_height(&content.lines, width), area)
}

fn content(app: &App) -> Option<ModalContent<'_>> {
    match &app.modal {
        ActiveModal::Activate { role, form } => {
            let role = app.find_role(app.active_pane, role)?;
            Some(activate_content(
                &role.role_name,
                &role.scope_display_name,
                form,
                None,
            ))
        }
        ActiveModal::BulkActivate { roles, form } => {
            Some(activate_content("", "", form, Some(roles.len())))
        }
        ActiveModal::DeactivateConfirm { role } => {
            let role = app.find_role(app.active_pane, role)?;
            Some(deactivate_content(
                &role.role_name,
                &role.scope_display_name,
            ))
        }
        ActiveModal::Accounts { selected } => Some(accounts_content(app, *selected)),
        ActiveModal::Help => Some(crate::ui::help::content()),
        ActiveModal::None => None,
    }
}

/// A row of buttons like `[Enter] Activate  [Esc] Cancel` on line `line`,
/// plus their click targets.
fn button_line(
    line: usize,
    buttons: &[(&'static str, &'static str, KeyEvent)],
) -> (Line<'static>, Vec<Target>) {
    let key_style = Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD);
    let mut spans = Vec::new();
    let mut targets = Vec::new();
    let mut col: u16 = 0;
    for (i, (key_label, label, event)) in buttons.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw("  "));
            col += 2;
        }
        let start = col;
        let key_text = format!("[{key_label}]");
        col += (key_text.chars().count() + 1 + label.chars().count()) as u16;
        spans.push(Span::styled(key_text, key_style));
        spans.push(Span::raw(format!(" {label}")));
        targets.push(Target {
            line,
            cols: Some((start, col)),
            click: ModalClick::Key(*event),
        });
    }
    (Line::from(spans), targets)
}

fn bold(text: &str) -> Span<'_> {
    Span::styled(text, Style::default().add_modifier(Modifier::BOLD))
}

fn dim_line(text: &str) -> Line<'_> {
    Line::from(Span::styled(text, Style::default().fg(Color::DarkGray)))
}

fn activate_content<'a>(
    role_name: &'a str,
    scope_name: &'a str,
    form: &'a ActivationForm,
    bulk_count: Option<usize>,
) -> ModalContent<'a> {
    let mut lines = vec![];
    let mut targets = vec![];

    match bulk_count {
        None => {
            lines.push(Line::from(vec![bold("Role: "), Span::raw(role_name)]));
            lines.push(Line::from(vec![bold("Scope: "), Span::raw(scope_name)]));
        }
        Some(count) => lines.push(Line::from(Span::styled(
            format!("Activating {count} selected roles"),
            Style::default().add_modifier(Modifier::BOLD),
        ))),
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
        targets.push(Target {
            line: lines.len(),
            cols: None,
            click: ModalClick::Field(field),
        });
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
                    format!("  ({position}/{} ←/→ or click)", form.jira_issues.len()),
                    Style::default().fg(Color::DarkGray),
                ));
                // Clicking the issue line steps to the next issue.
                targets.push(Target {
                    line: lines.len(),
                    cols: None,
                    click: ModalClick::Key(key(KeyCode::Right)),
                });
            }
            if spans.len() > 1 {
                lines.push(Line::from(spans));
            }
        }
    }
    lines.push(Line::from(""));
    lines.push(dim_line("↑/↓ or Tab: switch field"));
    let (buttons, button_targets) = button_line(
        lines.len(),
        &[
            ("Enter", "Activate", key(KeyCode::Enter)),
            ("Esc", "Cancel", key(KeyCode::Esc)),
        ],
    );
    lines.push(buttons);
    targets.extend(button_targets);

    let title = match bulk_count {
        Some(count) => format!(" Activate {count} Roles "),
        None => " Activate Role ".to_string(),
    };
    ModalContent {
        lines,
        title,
        color: Color::Cyan,
        max_width: ACTIVATE_WIDTH,
        targets,
    }
}

fn deactivate_content<'a>(role_name: &'a str, scope_name: &'a str) -> ModalContent<'a> {
    let mut lines = vec![
        Line::from(vec![bold("Role: "), Span::raw(role_name)]),
        Line::from(vec![bold("Scope: "), Span::raw(scope_name)]),
        Line::from(""),
        Line::from(Span::styled(
            "Deactivate this role?",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
    ];
    let (buttons, targets) = button_line(
        lines.len(),
        &[
            ("Enter", "Deactivate", key(KeyCode::Enter)),
            ("Esc", "Cancel", key(KeyCode::Esc)),
        ],
    );
    lines.push(buttons);
    ModalContent {
        lines,
        title: " Deactivate Role ".to_string(),
        color: Color::Yellow,
        max_width: DEACTIVATE_WIDTH,
        targets,
    }
}

fn accounts_content(app: &App, selected: usize) -> ModalContent<'_> {
    let highlight = Style::default()
        .bg(Color::DarkGray)
        .add_modifier(Modifier::BOLD);

    let mut lines = Vec::new();
    let mut targets = Vec::new();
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
        targets.push(Target {
            line: lines.len(),
            cols: None,
            click: ModalClick::AccountRow(i),
        });
        lines.push(Line::from(spans));
    }
    let add_row = app.accounts.len();
    let add_style = if selected == add_row {
        highlight
    } else {
        Style::default().fg(Color::Cyan)
    };
    targets.push(Target {
        line: lines.len(),
        cols: None,
        click: ModalClick::AccountRow(add_row),
    });
    lines.push(Line::from(Span::styled(
        "+ Sign in with another account",
        add_style,
    )));
    lines.push(Line::from(""));
    lines.push(dim_line("↑/↓ or click to choose, double-click to switch"));
    let (buttons, button_targets) = button_line(
        lines.len(),
        &[
            ("Enter", "Switch", key(KeyCode::Enter)),
            ("x", "Remove", char_key('x')),
            ("Esc", "Close", key(KeyCode::Esc)),
        ],
    );
    lines.push(buttons);
    targets.extend(button_targets);

    ModalContent {
        lines,
        title: " Accounts ".to_string(),
        color: Color::Cyan,
        max_width: ACCOUNTS_WIDTH,
        targets,
    }
}

/// Builds the help modal from `(keys, description, key to run)` rows. Rows
/// with a key are clickable: they close help and run that key.
pub fn help_content(
    header: Vec<Line<'static>>,
    rows: &[(&'static str, &'static str, Option<KeyEvent>)],
    footer: Vec<Line<'static>>,
) -> ModalContent<'static> {
    let mut lines = header;
    let mut targets = Vec::new();
    for (keys, desc, event) in rows {
        if let Some(event) = event {
            // `?` only closes help; everything else runs after closing it.
            let click = if event.code == KeyCode::Char('?') {
                ModalClick::Key(key(KeyCode::Esc))
            } else {
                ModalClick::CloseThenKey(*event)
            };
            targets.push(Target {
                line: lines.len(),
                cols: None,
                click,
            });
        }
        lines.push(Line::from(vec![
            Span::styled(
                format!("{keys:>14}"),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            Span::raw(*desc),
        ]));
    }
    lines.extend(footer);
    ModalContent {
        lines,
        title: " Help ".to_string(),
        color: Color::Cyan,
        max_width: HELP_WIDTH,
        targets,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Pane;
    use crate::client::accounts::SavedAccount;
    use crate::client::models::{PimRole, RoleStatus, RoleType};
    use crate::config::Config;
    use ratatui::{backend::TestBackend, Terminal};

    fn app_with_role() -> App {
        let config = Config {
            ticket_fields_enabled: true,
            ..Config::default()
        };
        let mut app = App::new(config);
        app.active_pane = Pane::Resources;
        app.roles = vec![PimRole {
            eligibility_id: "e".into(),
            role_definition_id: "rd".into(),
            principal_id: "p".into(),
            scope: "/s/a".into(),
            role_name: "A role name long enough to wrap in a narrow terminal window".into(),
            scope_display_name: "Subscription A".into(),
            role_type: RoleType::Resource,
            group_id: None,
            status: RoleStatus::Eligible,
            selected: false,
        }];
        app.update_filtered_indices();
        app
    }

    fn screen(app: &App, w: u16, h: u16) -> Vec<String> {
        let area = Rect::new(0, 0, w, h);
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal.draw(|f| render(f, area, app)).unwrap();
        let buf = terminal.backend().buffer().clone();
        (0..h)
            .map(|y| (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect())
            .collect()
    }

    /// Screen position of the first character of `text`.
    fn find(screen: &[String], text: &str) -> Position {
        for (y, line) in screen.iter().enumerate() {
            if let Some(byte) = line.find(text) {
                let x = line[..byte].chars().count();
                return Position::new(x as u16, y as u16);
            }
        }
        panic!("{text:?} not drawn:\n{}", screen.join("\n"));
    }

    /// Clicking each field's label focuses that field, also when a long role
    /// name wraps onto extra lines; the buttons send their keys.
    #[test]
    fn activate_clicks_land_on_what_is_drawn() {
        let mut app = app_with_role();
        app.open_activate_modal();

        for (w, h) in [(100, 40), (40, 30)] {
            let area = Rect::new(0, 0, w, h);
            let screen = screen(&app, w, h);
            let form = app.activation_form_mut().unwrap().clone();
            for &field in form.fields() {
                let pos = find(&screen, &format!("{}: ", field.label()));
                assert_eq!(
                    click_at(area, &app, Position::new(pos.x + 1, pos.y)),
                    Some(ModalClick::Field(field)),
                    "{w}x{h}"
                );
            }
            for (label, code) in [
                ("[Enter] Activate", KeyCode::Enter),
                ("[Esc] Cancel", KeyCode::Esc),
            ] {
                let pos = find(&screen, label);
                assert_eq!(
                    click_at(area, &app, Position::new(pos.x + 2, pos.y)),
                    Some(ModalClick::Key(key(code))),
                    "{label} at {w}x{h}"
                );
            }
            assert_eq!(
                click_at(area, &app, Position::new(0, 0)),
                Some(ModalClick::Outside)
            );
        }
    }

    #[test]
    fn account_rows_and_buttons_are_clickable() {
        let mut app = app_with_role();
        app.accounts = ["me@example.com", "admin-me@example.com"]
            .iter()
            .map(|upn| SavedAccount {
                oid: upn.to_string(),
                upn: upn.to_string(),
                tenant_id: "t".into(),
            })
            .collect();
        app.current_account = Some("me@example.com".into());
        app.modal = ActiveModal::Accounts { selected: 0 };

        let area = Rect::new(0, 0, 80, 24);
        let screen = screen(&app, 80, 24);
        let pos = find(&screen, "admin-me@example.com");
        assert_eq!(click_at(area, &app, pos), Some(ModalClick::AccountRow(1)));
        let pos = find(&screen, "+ Sign in with another account");
        assert_eq!(click_at(area, &app, pos), Some(ModalClick::AccountRow(2)));
        let pos = find(&screen, "[x] Remove");
        assert_eq!(
            click_at(area, &app, pos),
            Some(ModalClick::Key(char_key('x')))
        );
    }

    #[test]
    fn help_lines_run_their_key() {
        let mut app = app_with_role();
        app.modal = ActiveModal::Help;
        let area = Rect::new(0, 0, 80, 40);
        let screen = screen(&app, 80, 40);
        let pos = find(&screen, "Bulk activate selected");
        assert_eq!(
            click_at(area, &app, pos),
            Some(ModalClick::CloseThenKey(char_key('A')))
        );
    }
}
