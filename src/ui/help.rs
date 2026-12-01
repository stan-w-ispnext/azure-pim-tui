use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
    Frame,
};

use crate::ui::{boxed_height, centered};

const HELP_WIDTH: u16 = 52;

pub fn render(f: &mut Frame, area: Rect) {
    let lines = vec![
        Line::from(Span::styled(
            "Keyboard Shortcuts",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        help_line("j/↓", "Move down"),
        help_line("k/↑", "Move up"),
        help_line("g", "Go to first"),
        help_line("G", "Go to last"),
        help_line("a / Enter", "Activate role"),
        help_line("d", "Deactivate role"),
        help_line("Space", "Toggle selection"),
        help_line("A (Shift)", "Bulk activate selected"),
        help_line("r / F5", "Refresh roles"),
        help_line("/", "Filter roles"),
        help_line("Esc", "Clear filter / close modal"),
        help_line("v", "Cycle view: all/eligible/active"),
        help_line("i", "Show/hide details panel"),
        help_line("Ctrl+D/U", "Scroll details"),
        help_line("S (Shift)", "Switch or add account"),
        help_line("?", "Toggle help"),
        help_line("Ctrl+L", "Redraw screen"),
        help_line("q / Ctrl+C", "Quit"),
        Line::from(""),
        Line::from(Span::styled(
            "Press any key to close",
            Style::default().fg(Color::DarkGray),
        )),
    ];

    let width = HELP_WIDTH.min(area.width);
    let help_area = centered(width, boxed_height(&lines, width), area);
    f.render_widget(Clear, help_area);
    let paragraph = Paragraph::new(lines).wrap(Wrap { trim: false }).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Help ")
            .border_style(Style::default().fg(Color::Cyan)),
    );
    f.render_widget(paragraph, help_area);
}

fn help_line<'a>(key: &'a str, desc: &'a str) -> Line<'a> {
    Line::from(vec![
        Span::styled(
            format!("{key:>14}"),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::raw(desc),
    ])
}
