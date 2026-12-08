//! Test-only helper that renders a frame to a plain string.

use ratatui::{backend::TestBackend, Frame, Terminal};

/// Render `f` into a `width` x `height` buffer and return the screen as text.
///
/// Each row's cell symbols are concatenated, trailing spaces are trimmed and
/// rows are joined with `\n`.
pub fn render_to_string<F: FnOnce(&mut Frame)>(width: u16, height: u16, f: F) -> String {
    let mut terminal =
        Terminal::new(TestBackend::new(width, height)).expect("test backend terminal");
    terminal.draw(|frame| f(frame)).expect("draw");
    let buffer = terminal.backend().buffer();
    let mut rows = Vec::with_capacity(height as usize);
    for y in 0..height {
        let mut row = String::new();
        for x in 0..width {
            row.push_str(buffer[(x, y)].symbol());
        }
        rows.push(row.trim_end().to_string());
    }
    rows.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::widgets::Paragraph;

    #[test]
    fn renders_text_and_trims_trailing_spaces() {
        let out = render_to_string(10, 2, |f| {
            f.render_widget(Paragraph::new("hi"), f.area());
        });
        assert_eq!(out, "hi\n");
    }
}
