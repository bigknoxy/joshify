//! Pure key-to-action mapping for the global and navigation keys.
//!
//! The event loop in `main.rs` owns the side effects; this module only
//! answers "which logical action does this key press mean?" so the mapping
//! can be unit tested without a terminal.
//!
//! The search box captures every key, so while it is active only the quit
//! chord is mapped here. The device picker consumes movement, Enter and `d`
//! itself and lets every other key fall through to the global handlers, so
//! only those keys are suppressed while it is open.

use crate::input::is_quit_key;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// A logical action produced by a key press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Leave the application.
    Quit,
    /// Move the selection up one row.
    MoveUp,
    /// Move the selection down one row.
    MoveDown,
    /// Move focus from the content pane back to the sidebar (`h`).
    FocusSidebar,
    /// Move focus from the sidebar into the content pane (`l`).
    FocusContent,
    /// Cycle focus forward (`Tab`).
    NextPane,
    /// Cycle focus backward (`Shift+Tab`).
    PrevPane,
    /// Activate the highlighted item (`Enter`).
    Activate,
    /// Toggle play and pause (`Space`).
    TogglePlayPause,
    /// Skip to the next track (`n`).
    NextTrack,
    /// Return to the previous track (`p`).
    PrevTrack,
    /// Toggle shuffle (`s`).
    ToggleShuffle,
    /// Cycle the repeat mode (`r`).
    CycleRepeat,
    /// Raise the volume (`+`).
    VolumeUp,
    /// Lower the volume (`-`).
    VolumeDown,
    /// Open the search overlay (`/`).
    OpenSearch,
    /// Show or hide the help overlay (`?`).
    ToggleHelp,
    /// Open the device picker (`d`).
    OpenDevices,
    /// Show or hide the queue (`Q`).
    ToggleQueue,
}

/// The slice of application state that changes what a key means.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyContext {
    /// The search overlay is capturing text input.
    pub search_active: bool,
    /// The help overlay is visible. Global keys still work while it is open.
    pub help_open: bool,
    /// The device picker is visible; it consumes movement, Enter and `d`.
    pub device_selector_open: bool,
}

/// Map a key press to an [`Action`], or `None` if the key is not a global or
/// navigation key in this context.
///
/// Ctrl+C quits everywhere. A plain `q` quits unless text input is active.
/// Characters combined with Ctrl or Alt are never mapped (other than the
/// quit chord).
pub fn map_key(ctx: &KeyContext, key: KeyEvent) -> Option<Action> {
    if is_quit_key(key.code, key.modifiers, ctx.search_active) {
        return Some(Action::Quit);
    }
    if ctx.search_active {
        return None;
    }
    if key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
    {
        return None;
    }
    match key.code {
        KeyCode::Char('j') | KeyCode::Down => Some(Action::MoveDown),
        KeyCode::Char('k') | KeyCode::Up => Some(Action::MoveUp),
        KeyCode::Char('h') => Some(Action::FocusSidebar),
        KeyCode::Char('l') => Some(Action::FocusContent),
        KeyCode::Tab if key.modifiers.contains(KeyModifiers::SHIFT) => Some(Action::PrevPane),
        KeyCode::Tab => Some(Action::NextPane),
        KeyCode::BackTab => Some(Action::PrevPane),
        KeyCode::Enter => Some(Action::Activate),
        KeyCode::Char(' ') => Some(Action::TogglePlayPause),
        KeyCode::Char('n') => Some(Action::NextTrack),
        KeyCode::Char('p') => Some(Action::PrevTrack),
        KeyCode::Char('s') => Some(Action::ToggleShuffle),
        KeyCode::Char('r') => Some(Action::CycleRepeat),
        KeyCode::Char('+') => Some(Action::VolumeUp),
        KeyCode::Char('-') => Some(Action::VolumeDown),
        KeyCode::Char('/') => Some(Action::OpenSearch),
        KeyCode::Char('?') => Some(Action::ToggleHelp),
        KeyCode::Char('d') => Some(Action::OpenDevices),
        KeyCode::Char('Q') => Some(Action::ToggleQueue),
        _ => None,
    }
    .filter(|action| !(ctx.device_selector_open && picker_consumes(*action)))
}

/// Actions the device picker handles itself while it is open.
fn picker_consumes(action: Action) -> bool {
    matches!(
        action,
        Action::MoveUp | Action::MoveDown | Action::Activate | Action::OpenDevices
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> KeyContext {
        KeyContext::default()
    }

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ch(c: char) -> KeyEvent {
        press(KeyCode::Char(c))
    }

    #[test]
    fn q_quits_when_not_searching() {
        assert_eq!(map_key(&ctx(), ch('q')), Some(Action::Quit));
    }

    #[test]
    fn ctrl_c_quits_in_any_context() {
        let key = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        for search_active in [false, true] {
            for help_open in [false, true] {
                for device_selector_open in [false, true] {
                    let c = KeyContext {
                        search_active,
                        help_open,
                        device_selector_open,
                    };
                    assert_eq!(map_key(&c, key), Some(Action::Quit));
                }
            }
        }
    }

    #[test]
    fn j_and_down_move_down() {
        assert_eq!(map_key(&ctx(), ch('j')), Some(Action::MoveDown));
        assert_eq!(
            map_key(&ctx(), press(KeyCode::Down)),
            Some(Action::MoveDown)
        );
    }

    #[test]
    fn k_and_up_move_up() {
        assert_eq!(map_key(&ctx(), ch('k')), Some(Action::MoveUp));
        assert_eq!(map_key(&ctx(), press(KeyCode::Up)), Some(Action::MoveUp));
    }

    #[test]
    fn h_focuses_sidebar() {
        assert_eq!(map_key(&ctx(), ch('h')), Some(Action::FocusSidebar));
    }

    #[test]
    fn l_focuses_content() {
        assert_eq!(map_key(&ctx(), ch('l')), Some(Action::FocusContent));
    }

    #[test]
    fn tab_cycles_panes() {
        assert_eq!(map_key(&ctx(), press(KeyCode::Tab)), Some(Action::NextPane));
        assert_eq!(
            map_key(&ctx(), press(KeyCode::BackTab)),
            Some(Action::PrevPane)
        );
        let shift_tab = KeyEvent::new(KeyCode::Tab, KeyModifiers::SHIFT);
        assert_eq!(map_key(&ctx(), shift_tab), Some(Action::PrevPane));
    }

    #[test]
    fn enter_activates() {
        assert_eq!(
            map_key(&ctx(), press(KeyCode::Enter)),
            Some(Action::Activate)
        );
    }

    #[test]
    fn space_toggles_play_pause() {
        assert_eq!(map_key(&ctx(), ch(' ')), Some(Action::TogglePlayPause));
    }

    #[test]
    fn n_and_p_skip_tracks() {
        assert_eq!(map_key(&ctx(), ch('n')), Some(Action::NextTrack));
        assert_eq!(map_key(&ctx(), ch('p')), Some(Action::PrevTrack));
    }

    #[test]
    fn s_and_r_toggle_shuffle_and_repeat() {
        assert_eq!(map_key(&ctx(), ch('s')), Some(Action::ToggleShuffle));
        assert_eq!(map_key(&ctx(), ch('r')), Some(Action::CycleRepeat));
    }

    #[test]
    fn plus_and_minus_change_volume() {
        assert_eq!(map_key(&ctx(), ch('+')), Some(Action::VolumeUp));
        assert_eq!(map_key(&ctx(), ch('-')), Some(Action::VolumeDown));
    }

    #[test]
    fn slash_opens_search() {
        assert_eq!(map_key(&ctx(), ch('/')), Some(Action::OpenSearch));
    }

    #[test]
    fn question_mark_toggles_help_even_when_help_is_open() {
        assert_eq!(map_key(&ctx(), ch('?')), Some(Action::ToggleHelp));
        let open = KeyContext {
            help_open: true,
            ..ctx()
        };
        assert_eq!(map_key(&open, ch('?')), Some(Action::ToggleHelp));
    }

    #[test]
    fn d_opens_devices_and_capital_q_toggles_queue() {
        assert_eq!(map_key(&ctx(), ch('d')), Some(Action::OpenDevices));
        assert_eq!(map_key(&ctx(), ch('Q')), Some(Action::ToggleQueue));
    }

    #[test]
    fn search_active_swallows_letters() {
        let c = KeyContext {
            search_active: true,
            ..ctx()
        };
        for key in ['n', 'q', 'j', ' ', '/', 'Q'] {
            assert_eq!(map_key(&c, ch(key)), None, "key {key:?}");
        }
        assert_eq!(map_key(&c, press(KeyCode::Enter)), None);
    }

    #[test]
    fn device_selector_keeps_its_own_handler() {
        let c = KeyContext {
            device_selector_open: true,
            ..ctx()
        };
        assert_eq!(map_key(&c, ch('j')), None);
        assert_eq!(map_key(&c, press(KeyCode::Enter)), None);
        assert_eq!(map_key(&c, ch('d')), None);
        assert_eq!(map_key(&c, ch('q')), Some(Action::Quit));
        // Everything else falls through to the global handlers.
        assert_eq!(map_key(&c, ch(' ')), Some(Action::TogglePlayPause));
        assert_eq!(map_key(&c, ch('n')), Some(Action::NextTrack));
    }

    #[test]
    fn ctrl_or_alt_letters_are_unbound() {
        let ctrl_n = KeyEvent::new(KeyCode::Char('n'), KeyModifiers::CONTROL);
        let alt_s = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::ALT);
        assert_eq!(map_key(&ctx(), ctrl_n), None);
        assert_eq!(map_key(&ctx(), alt_s), None);
    }

    #[test]
    fn unbound_key_returns_none() {
        assert_eq!(map_key(&ctx(), ch('z')), None);
        assert_eq!(map_key(&ctx(), press(KeyCode::F(5))), None);
        assert_eq!(map_key(&ctx(), press(KeyCode::Esc)), None);
    }
}
