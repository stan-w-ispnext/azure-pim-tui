use ratatui::{
    layout::{Alignment, Constraint, Layout, Position, Rect},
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

const APP_NAME: &str = " Azure PIM";
const VERSION: &str = concat!(" v", env!("CARGO_PKG_VERSION"));
/// Between the app name (or version) and the pane tabs.
const TAB_LEAD: &str = "  ";
/// Between the Groups and Resources tabs.
const TAB_GAP: &str = " ";
const LOADING_WIDTH: u16 = 9;
const TAB_HINT: &str = " (Tab)";
/// Between the tabs (or tab hint) and the signed-in account.
const ACCOUNT_SEP: &str = "  ·  ";
const SWITCH_HINT: &str = " (S: switch account)";

fn show_tab_hint(width: u16) -> bool {
    width >= 70
}

fn show_switch_hint(width: u16) -> bool {
    width >= 90
}

/// Where each part of the screen is drawn. Rendering and mouse handling both
/// use this, so clicks always land on what is shown. A hidden details panel
/// gets an empty rect.
pub struct Areas {
    pub title: Rect,
    pub tabs: Rect,
    /// The signed-in account (and switch hint); clicking it opens the picker.
    pub account: Rect,
    pub title_status: Rect,
    pub role_list: Rect,
    pub detail: Rect,
    pub status_bar: Rect,
}

fn show_version(width: u16) -> bool {
    width >= 80
}

fn tabs_width() -> u16 {
    (Pane::Groups.label().len() + TAB_GAP.len() + Pane::Resources.label().len()) as u16
}

pub fn areas(size: Rect, app: &App) -> Areas {
    let [title, content, status_bar] = Layout::vertical([
        Constraint::Length(1), // Title bar
        Constraint::Min(3),    // Content area
        Constraint::Length(1), // Status bar
    ])
    .areas(size);

    let [_, title_status] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(LOADING_WIDTH)]).areas(title);

    let mut tabs_x = APP_NAME.len() + TAB_LEAD.len();
    if show_version(title.width) {
        tabs_x += VERSION.len();
    }
    let tabs = Rect::new(title.x + tabs_x as u16, title.y, tabs_width(), 1).intersection(title);

    // Mirrors the spans after the tabs in `render_title_bar`.
    let account = if app.user_display.is_empty() {
        Rect::default()
    } else {
        let mut x = tabs.right() as usize + ACCOUNT_SEP.chars().count();
        if show_tab_hint(title.width) {
            x += TAB_HINT.len();
        }
        let mut w = app.user_display.chars().count();
        if show_switch_hint(title.width) {
            w += SWITCH_HINT.chars().count();
        }
        let left_width = title.width.saturating_sub(title_status.width);
        let left = Rect {
            width: left_width,
            ..title
        };
        Rect::new(x as u16, title.y, w as u16, 1).intersection(left)
    };

    let (role_list, detail) = if !app.show_details {
        (content, Rect::default())
    } else if content.width >= NARROW_WIDTH {
        // Wide: role list (left) | details (right)
        let [list, details] =
            Layout::horizontal([Constraint::Percentage(68), Constraint::Percentage(32)])
                .areas(content);
        (list, details)
    } else if content.height >= STACKED_DETAILS_MIN_HEIGHT {
        // Narrow: role list on top, details underneath
        let [list, details] =
            Layout::vertical([Constraint::Min(6), Constraint::Percentage(35)]).areas(content);
        (list, details)
    } else {
        (content, Rect::default())
    };

    Areas {
        title,
        tabs,
        account,
        title_status,
        role_list,
        detail,
        status_bar,
    }
}

/// The pane tab under a click in the title bar, if any.
pub fn pane_tab_at(tabs: Rect, pos: Position) -> Option<Pane> {
    if !tabs.contains(pos) {
        return None;
    }
    let col = usize::from(pos.x - tabs.x);
    // Tabs are drawn Groups first, then Resources.
    let grp_end = Pane::Groups.label().len();
    let res_start = grp_end + TAB_GAP.len();
    if col < grp_end {
        Some(Pane::Groups)
    } else if col >= res_start {
        Some(Pane::Resources)
    } else {
        None
    }
}

pub fn render(f: &mut Frame, app: &App) {
    let size = f.area();
    let areas = areas(size, app);

    render_title_bar(f, &areas, app);
    crate::ui::role_list::render(f, areas.role_list, app);
    if !areas.detail.is_empty() {
        crate::ui::detail::render(f, areas.detail, app);
    }
    crate::ui::status_bar::render(f, areas.status_bar, app);

    if app.modal != ActiveModal::None {
        crate::ui::modals::render(f, size, app);
    }
}

/// One-line title: app name, pane tabs, signed-in account, loading indicator.
/// Less important parts are dropped as the terminal gets narrower.
fn render_title_bar(f: &mut Frame, areas: &Areas, app: &App) {
    let width = areas.title.width;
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
        APP_NAME,
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    )];
    if show_version(width) {
        spans.push(Span::styled(VERSION, dim));
    }
    spans.extend([
        Span::raw(TAB_LEAD),
        Span::styled(
            Pane::Groups.label(),
            tab_style(Pane::Groups, Color::Magenta),
        ),
        Span::raw(TAB_GAP),
        Span::styled(
            Pane::Resources.label(),
            tab_style(Pane::Resources, Color::Cyan),
        ),
    ]);
    if show_tab_hint(width) {
        spans.push(Span::styled(TAB_HINT, dim));
    }
    if !app.user_display.is_empty() {
        spans.push(Span::styled(ACCOUNT_SEP, dim));
        spans.push(Span::styled(
            app.user_display.as_str(),
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::UNDERLINED),
        ));
        if show_switch_hint(width) {
            spans.push(Span::styled(SWITCH_HINT, dim));
        }
    }

    let loading = if app.active_loading() {
        "Loading… "
    } else {
        ""
    };
    let left = Rect {
        width: areas.title.width.saturating_sub(areas.title_status.width),
        ..areas.title
    };
    f.render_widget(Paragraph::new(Line::from(spans)), left);
    f.render_widget(
        Paragraph::new(Span::styled(loading, Style::default().fg(Color::Yellow)))
            .alignment(Alignment::Right),
        areas.title_status,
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
                role: app.roles[1].key(),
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

    #[test]
    fn clicking_a_drawn_tab_selects_that_pane() {
        let app = app_with_roles(3);
        for w in [60, 120] {
            let screen = draw(&app, w, 20);
            let title = screen.lines().next().unwrap();
            let areas = areas(Rect::new(0, 0, w, 20), &app);
            for pane in [Pane::Groups, Pane::Resources] {
                let col = title.find(pane.label()).unwrap() as u16;
                for x in [col, col + pane.label().len() as u16 - 1] {
                    assert_eq!(
                        pane_tab_at(areas.tabs, Position::new(x, 0)),
                        Some(pane),
                        "{w} cols, x={x}"
                    );
                }
            }
        }
    }

    #[test]
    fn account_name_and_status_hints_are_clickable() {
        use crate::ui::status_bar;
        use crossterm::event::KeyCode;
        let app = app_with_roles(3);
        for w in [60, 100, 140] {
            let screen = draw(&app, w, 20);
            let size = Rect::new(0, 0, w, 20);
            let areas = areas(size, &app);

            let title = screen.lines().next().unwrap();
            let byte = title.find("admin.user").unwrap();
            let x = title[..byte].chars().count() as u16;
            assert!(areas.account.contains(Position::new(x, 0)), "{w} cols");

            let status = screen.lines().last().unwrap();
            for (rect, event) in status_bar::buttons(areas.status_bar, &app) {
                let label = match event.code {
                    KeyCode::Tab => "Tab:pane".to_string(),
                    KeyCode::Char(c) => format!("{c}:"),
                    other => panic!("unexpected {other:?}"),
                };
                let drawn: String = status
                    .chars()
                    .skip(rect.x as usize)
                    .take(rect.width as usize)
                    .collect();
                assert!(
                    drawn.starts_with(&label),
                    "{w} cols: {drawn:?} vs {label:?}"
                );
            }
        }
    }
}
