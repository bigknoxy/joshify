//! Keyboard helpers shared by the event loop.

use crossterm::event::{KeyCode, KeyModifiers};

/// Whether a key press should quit the app.
///
/// Ctrl+C always quits. A plain `q` quits only when no text input (such as
/// the search overlay) is active, so queries containing `q` can be typed.
pub fn is_quit_key(code: KeyCode, modifiers: KeyModifiers, text_input_active: bool) -> bool {
    match code {
        KeyCode::Char('c') => modifiers.contains(KeyModifiers::CONTROL),
        KeyCode::Char('q') => {
            !text_input_active && !modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn q_quits_when_not_typing() {
        assert!(is_quit_key(KeyCode::Char('q'), KeyModifiers::NONE, false));
    }

    #[test]
    fn q_does_not_quit_while_typing() {
        assert!(!is_quit_key(KeyCode::Char('q'), KeyModifiers::NONE, true));
    }

    #[test]
    fn ctrl_c_always_quits() {
        assert!(is_quit_key(
            KeyCode::Char('c'),
            KeyModifiers::CONTROL,
            false
        ));
        assert!(is_quit_key(KeyCode::Char('c'), KeyModifiers::CONTROL, true));
    }

    #[test]
    fn other_keys_never_quit() {
        assert!(!is_quit_key(KeyCode::Char('x'), KeyModifiers::NONE, false));
        assert!(!is_quit_key(KeyCode::Char('x'), KeyModifiers::NONE, true));
        assert!(!is_quit_key(KeyCode::Char('c'), KeyModifiers::NONE, false));
        assert!(!is_quit_key(KeyCode::Char('q'), KeyModifiers::ALT, false));
    }
}
