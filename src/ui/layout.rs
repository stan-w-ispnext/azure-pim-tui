use ratatui::{
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

use crate::app::{ActiveModal, App, Pane};
use crate::ui::NARROW_WIDTH;

/// Below this height a stacked details panel would squeeze the role list too
/// much, so it is hidden.
const STACKED_DETAILS_MIN_HEIGHT: u16 = 14;

pub fn render(f: &mut Frame, app: &App) {
    let size = f.area();

    let [title, content, status] = Layout::vertical([
        Constraint::Length(1), // Title bar
        Constraint::Min(3),    // Content area
        Constraint::Length(1), // Status bar
    ])
    .areas(size);

    render_title_bar(f, title, app);

    if !app.show_details {
        crate::ui::role_list::render(f, content, app);
    } else if content.width >= NARROW_WIDTH {
        // Wide: role list (left) | details (right)
        let [list, details] =
            Layout::horizontal([Constraint::Percentage(68), Constraint::Percentage(32)])
                .areas(content);
        crate::ui::role_list::render(f, list, app);
        crate::ui::detail::render(f, details, app);
    } else if content.height >= STACKED_DETAILS_MIN_HEIGHT {
        // Narrow: role list on top, details underneath
        let [list, details] =
            Layout::vertical([Constraint::Min(6), Constraint::Percentage(35)]).areas(content);
        crate::ui::role_list::render(f, list, app);
        crate::ui::detail::render(f, details, app);
    } else {
        crate::ui::role_list::render(f, content, app);
    }

    crate::ui::status_bar::render(f, status, app);

    if app.modal != ActiveModal::None {
        crate::ui::modals::render(f, size, app);
    }
}

/// One-line title: app name, pane tabs, signed-in account, loading indicator.
/// Less important parts are dropped as the terminal gets narrower.
fn render_title_bar(f: &mut Frame, area: Rect, app: &App) {
    let tab_style = |pane: Pane, color: Color| {
        if app.active_pane == pane {
            Style::default()
                .fg(color)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            Style::default().fg(Color::DarkGray)
        }
    };
    let dim = Style::default().fg(Color::DarkGray);

    let mut spans = vec![Span::styled(
        " Azure PIM",
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )];
    if area.width >= 80 {
        spans.push(Span::styled(concat!(" v", env!("CARGO_PKG_VERSION")), dim));
    }
    spans.extend([
        Span::raw("  "),
        Span::styled("Groups", tab_style(Pane::Groups, Color::Magenta)),
        Span::raw(" "),
        Span::styled("Resources", tab_style(Pane::Resources, Color::Cyan)),
    ]);
    if area.width >= 70 {
        spans.push(Span::styled(" (Tab)", dim));
    }
    if !app.user_display.is_empty() {
        spans.push(Span::styled("  ·  ", dim));
        spans.push(Span::styled(
            app.user_display.as_str(),
            Style::default().fg(Color::White),
        ));
        if area.width >= 90 {
            spans.push(Span::styled(" (S: switch account)", dim));
        }
    }

    let loading = if app.active_loading() {
        "Loading… "
    } else {
        ""
    };
    let [left, right] = Layout::horizontal([Constraint::Min(0), Constraint::Length(9)]).areas(area);

    f.render_widget(Paragraph::new(Line::from(spans)), left);
    f.render_widget(
        Paragraph::new(Span::styled(loading, Style::default().fg(Color::Yellow)))
            .alignment(Alignment::Right),
        right,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::ActivationForm;
    use crate::client::accounts::SavedAccount;
    use crate::client::models::{PimRole, RoleStatus, RoleType};
    use crate::config::Config;
    use ratatui::{backend::TestBackend, Terminal};

    fn role(i: usize) -> PimRole {
        PimRole {
            eligibility_id: format!("e{i}"),
            role_definition_id: format!("rd{i}"),
            principal_id: "p".into(),
            scope: format!("/subscriptions/{i}"),
            role_name: format!("Contributor with a fairly long role name {i}"),
            scope_display_name: format!("Sub {i}"),
            role_type: RoleType::Resource,
            group_id: None,
            status: if i.is_multiple_of(3) {
                RoleStatus::Active { expires_at: None }
            } else {
                RoleStatus::Eligible
            },
            selected: false,
        }
    }

    fn app_with_roles(n: usize) -> App {
        let mut app = App::new(Config::default());
        app.active_pane = Pane::Resources;
        app.user_display = "admin.user@example.com".into();
        app.status_message = "Ready".into();
        app.loading = false;
        app.roles = (0..n).map(role).collect();
        app.update_filtered_indices();
        app
    }

    fn draw(app: &App, w: u16, h: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal.draw(|f| render(f, app)).unwrap();
        let buf = terminal.backend().buffer().clone();
        (0..h)
            .map(|y| {
                (0..w)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn renders_at_any_size_without_panicking() {
        let mut app = app_with_roles(40);
        app.accounts = ["me@example.com", "admin-me@example.com"]
            .iter()
            .map(|upn| SavedAccount {
                oid: upn.to_string(),
                upn: upn.to_string(),
                tenant_id: "t".into(),
            })
            .collect();
        app.current_account = Some("me@example.com".into());
        for (w, h) in [(1, 1), (10, 4), (40, 10), (60, 20), (80, 24), (200, 60)] {
            draw(&app, w, h);
            app.modal = ActiveModal::Help;
            draw(&app, w, h);
            app.modal = ActiveModal::Activate {
                role_index: 0,
                form: ActivationForm::new(&app.config),
            };
            draw(&app, w, h);
            app.modal = ActiveModal::Accounts { selected: 1 };
            draw(&app, w, h);
            app.modal = ActiveModal::None;
        }
    }

    #[test]
    fn selected_row_stays_visible_when_scrolled() {
        let mut app = app_with_roles(40);
        app.selected = 35;
        let screen = draw(&app, 80, 15);
        assert!(screen.contains("Sub 35 "), "{screen}");
    }

    #[test]
    fn narrow_terminal_keeps_status_and_help_hint() {
        let app = app_with_roles(5);
        let screen = draw(&app, 50, 12);
        let last = screen.lines().last().unwrap();
        assert!(last.contains("Ready") && last.contains("?:help"), "{last}");
    }
}
