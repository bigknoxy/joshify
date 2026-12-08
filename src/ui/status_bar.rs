//! One-line status bar: the current status message plus a permanent `? help` hint.

use crate::state::status::{StatusLevel, StatusMessage};
use crate::ui::theme::Catppuccin;
use ratatui::{
    layout::Rect,
    text::{Line, Span},
    widgets::Paragraph,
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

const HINT: &str = "? help";

/// Render the status bar into `area` (one row).
pub fn render_status_bar(frame: &mut ratatui::Frame, area: Rect, status: Option<&StatusMessage>) {
    let text = status.map_or("", |s| s.text.as_str());
    let line = status_line(text, status.map(|s| s.level), area.width as usize);
    frame.render_widget(Paragraph::new(line), area);
}

/// Build the status line for `width` columns: the text on the left (truncated
/// with an ellipsis when needed) and `? help` right-aligned.
pub fn status_line(text: &str, level: Option<StatusLevel>, width: usize) -> Line<'static> {
    let style = match level {
        Some(StatusLevel::Warn) => Catppuccin::warning(),
        Some(StatusLevel::Error) => Catppuccin::error(),
        _ => Catppuccin::text(),
    };
    let hint_len = HINT.width();

    if width < hint_len + 2 {
        return Line::from(Span::styled(truncate_to(text, width), style));
    }

    let available = width - hint_len - 1;
    let shown = if text.width() <= available {
        text.to_string()
    } else {
        let mut cut = truncate_to(text, available.saturating_sub(1));
        cut.push('…');
        cut
    };
    let padding = width - shown.width() - hint_len;
    Line::from(vec![
        Span::styled(shown, style),
        Span::raw(" ".repeat(padding)),
        Span::styled(HINT, Catppuccin::dim()),
    ])
}

/// Longest prefix of `text` that fits in `max` columns.
fn truncate_to(text: &str, max: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    for ch in text.chars() {
        let w = ch.width().unwrap_or(0);
        if used + w > max {
            break;
        }
        out.push(ch);
        used += w;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    #[test]
    fn status_bar_shows_help_hint_at_right_end() {
        let mut terminal = Terminal::new(TestBackend::new(80, 1)).unwrap();
        let status = StatusMessage::info("hello", 0);
        terminal
            .draw(|frame| render_status_bar(frame, frame.area(), Some(&status)))
            .unwrap();
        let content: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(content.ends_with("? help"), "{content:?}");
        assert!(content.contains("hello"));
    }

    #[test]
    fn status_line_truncates_long_text() {
        let line = status_line(&"a".repeat(200), Some(StatusLevel::Info), 40);
        let content: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(content.width(), 40);
        assert!(content.ends_with("? help"));
        assert!(content.contains('…'));
    }

    #[test]
    fn status_bar_without_message_still_shows_hint() {
        let line = status_line("", None, 20);
        let content: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(content.ends_with("? help"));
        assert_eq!(content.width(), 20);
    }
}
