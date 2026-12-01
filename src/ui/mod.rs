pub mod detail;
pub mod help;
pub mod layout;
pub mod modals;
pub mod role_list;
pub mod status_bar;

use ratatui::{layout::Rect, text::Line};

/// Terminals narrower than this stack the details panel under the role list.
pub const NARROW_WIDTH: u16 = 100;

/// A `width` x `height` rect centred in `area`, shrunk to fit when the
/// terminal is smaller than that.
pub fn centered(width: u16, height: u16, area: Rect) -> Rect {
    let w = width.min(area.width);
    let h = height.min(area.height);
    Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    )
}

/// Rows `lines` take up when wrapped to `width` columns.
pub fn wrapped_height(lines: &[Line], width: u16) -> u16 {
    let width = usize::from(width.max(1));
    let rows: usize = lines.iter().map(|l| l.width().div_ceil(width).max(1)).sum();
    u16::try_from(rows).unwrap_or(u16::MAX)
}

/// Height of a bordered box that shows `lines` wrapped inside `width` columns.
pub fn boxed_height(lines: &[Line], width: u16) -> u16 {
    wrapped_height(lines, width.saturating_sub(2)).saturating_add(2)
}
