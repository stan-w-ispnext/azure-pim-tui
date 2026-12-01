use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

use crate::ui::modals::{char_key, help_content, key, ModalContent};

/// The help modal. Clicking a line runs its shortcut, so everything the
/// keyboard can do is also reachable with the mouse.
pub fn content() -> ModalContent<'static> {
    let header = vec![
        Line::from(Span::styled(
            "Shortcuts (click a line to run it)",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
    ];
    let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let rows: &[(&str, &str, Option<KeyEvent>)] = &[
        ("j/↓", "Move down", Some(key(KeyCode::Down))),
        ("k/↑", "Move up", Some(key(KeyCode::Up))),
        ("g", "Go to first", Some(char_key('g'))),
        ("G", "Go to last", Some(char_key('G'))),
        ("a / Enter", "Activate role", Some(char_key('a'))),
        ("d", "Deactivate role", Some(char_key('d'))),
        ("Space", "Toggle selection", Some(char_key(' '))),
        ("A (Shift)", "Bulk activate selected", Some(char_key('A'))),
        ("r / F5", "Refresh roles", Some(char_key('r'))),
        ("/", "Filter roles", Some(char_key('/'))),
        ("Esc", "Clear filter / close modal", None),
        ("v", "Cycle view: all/eligible/active", Some(char_key('v'))),
        ("i", "Show/hide details panel", Some(char_key('i'))),
        ("Ctrl+D", "Scroll details down", Some(ctrl('d'))),
        ("Ctrl+U", "Scroll details up", Some(ctrl('u'))),
        ("S (Shift)", "Switch or add account", Some(char_key('S'))),
        ("Tab", "Switch pane", Some(key(KeyCode::Tab))),
        ("?", "Toggle help", Some(char_key('?'))),
        ("Ctrl+L", "Redraw screen", None),
        ("q / Ctrl+C", "Quit", Some(char_key('q'))),
    ];
    let dim = Style::default().fg(Color::DarkGray);
    let footer = vec![
        Line::from(""),
        Line::from(Span::styled(
            "Mouse: click to select, double-click to activate,",
            dim,
        )),
        Line::from(Span::styled(
            "click your account in the title to switch.",
            dim,
        )),
        Line::from(Span::styled(
            "Any key or a click outside closes this help.",
            dim,
        )),
    ];
    help_content(header, rows, footer)
}
