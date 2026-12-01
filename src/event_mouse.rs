//! Mouse input. Clicks on buttons, hints, help lines and the account name
//! resolve to the key they stand for, which the caller then handles exactly
//! like a key press, so mouse and keyboard behave the same.

use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};

use crate::app::{ActiveModal, App};
use crate::ui::modals::{self, char_key, key, ModalClick};
use crate::ui::{layout, role_list, status_bar};

const DOUBLE_CLICK: Duration = Duration::from_millis(400);
const DETAIL_SCROLL_STEP: usize = 3;

/// Handles a mouse event. Returns a key to process as if it was pressed.
pub fn handle_mouse(app: &mut App, mouse: MouseEvent, size: Rect) -> Option<KeyEvent> {
    let pos = Position::new(mouse.column, mouse.row);

    if app.modal != ActiveModal::None {
        return handle_modal_mouse(app, mouse.kind, pos, size);
    }

    let areas = layout::areas(size, app);

    match mouse.kind {
        MouseEventKind::Down(MouseButton::Left) => {
            if let Some(pane) = layout::pane_tab_at(areas.tabs, pos) {
                if pane != app.active_pane {
                    app.switch_pane();
                    app.last_click = None;
                }
                return None;
            }
            if areas.account.contains(pos) {
                return Some(char_key('S'));
            }
            if let Some((_, event)) = status_bar::buttons(areas.status_bar, app)
                .into_iter()
                .find(|(rect, _)| rect.contains(pos))
            {
                return Some(event);
            }

            let row = role_list::row_at(areas.role_list, pos)? + app.list_offset.get();
            if row >= app.filtered_indices.len() {
                return None;
            }

            app.select(row);

            if role_list::in_selector_column(areas.role_list, pos) {
                app.toggle_selected();
                app.last_click = None;
                return None;
            }

            if is_double_click(app, row) {
                return Some(char_key('a'));
            }
            None
        }
        MouseEventKind::ScrollDown => {
            if areas.role_list.contains(pos) {
                app.select(app.selected.saturating_add(1));
            } else if areas.detail.contains(pos) {
                app.detail_scroll = app.detail_scroll.saturating_add(DETAIL_SCROLL_STEP);
            }
            None
        }
        MouseEventKind::ScrollUp => {
            if areas.role_list.contains(pos) {
                app.select(app.selected.saturating_sub(1));
            } else if areas.detail.contains(pos) {
                app.detail_scroll = app.detail_scroll.saturating_sub(DETAIL_SCROLL_STEP);
            }
            None
        }
        _ => None,
    }
}

/// Records a click on `row`; true when it completes a double-click.
fn is_double_click(app: &mut App, row: usize) -> bool {
    let now = Instant::now();
    let double = matches!(
        app.last_click,
        Some((at, r)) if r == row && now.duration_since(at) <= DOUBLE_CLICK
    );
    app.last_click = if double { None } else { Some((now, row)) };
    double
}

fn handle_modal_mouse(
    app: &mut App,
    kind: MouseEventKind,
    pos: Position,
    size: Rect,
) -> Option<KeyEvent> {
    match kind {
        MouseEventKind::Down(MouseButton::Left) => {}
        // The wheel moves through the account list.
        MouseEventKind::ScrollDown if matches!(app.modal, ActiveModal::Accounts { .. }) => {
            return Some(key(KeyCode::Down));
        }
        MouseEventKind::ScrollUp if matches!(app.modal, ActiveModal::Accounts { .. }) => {
            return Some(key(KeyCode::Up));
        }
        _ => return None,
    }

    match modals::click_at(size, app, pos)? {
        ModalClick::Field(field) => {
            if let Some(form) = app.activation_form_mut() {
                form.focused = field;
            }
            None
        }
        ModalClick::Key(event) => Some(event),
        ModalClick::CloseThenKey(event) => {
            app.modal = ActiveModal::None;
            Some(event)
        }
        ModalClick::AccountRow(row) => {
            if let ActiveModal::Accounts { selected } = &mut app.modal {
                *selected = row;
            }
            // Double-click switches, like Enter.
            is_double_click(app, row).then(|| key(KeyCode::Enter))
        }
        ModalClick::Outside => {
            app.last_click = None;
            Some(key(KeyCode::Esc))
        }
    }
}
