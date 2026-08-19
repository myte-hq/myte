use crossterm::event::{Event, KeyCode, KeyModifiers, MouseEventKind};

use crate::action::UserAction;
use crate::state::AppState;

pub fn on_event(event: Event, state: &AppState) -> Option<UserAction> {
    match event {
        Event::Mouse(mouse_ev) => match mouse_ev.kind {
            MouseEventKind::ScrollUp => Some(UserAction::LineUp),
            MouseEventKind::ScrollDown => Some(UserAction::LineDown),
            _ => None,
        },
        Event::Key(key_event) => {
            if key_event.modifiers.contains(KeyModifiers::ALT) {
                match key_event.code {
                    KeyCode::Enter => Some(UserAction::Input('\n')),
                    _ => None,
                }
            } else if key_event.modifiers.contains(KeyModifiers::CONTROL) {
                match key_event.code {
                    KeyCode::Esc => Some(UserAction::Quit),
                    KeyCode::Enter => Some(UserAction::Input('\n')),
                    KeyCode::Char('c') => Some(if state.is_streaming() {
                        UserAction::Cancel
                    } else {
                        UserAction::Clear
                    }),
                    KeyCode::Char('w') => Some(UserAction::EraseWord),
                    //KeyCode::Char('j') => Some(UserAction::Input('\n')),
                    KeyCode::Char('u') => Some(UserAction::JumpUp),
                    KeyCode::Char('d') => Some(UserAction::JumpDown),
                    KeyCode::Char('k') => Some(UserAction::LineUp),
                    KeyCode::Char('j') => Some(UserAction::LineDown),
                    KeyCode::Char('t') => Some(UserAction::Top),
                    KeyCode::Char('b') => Some(UserAction::Bottom),
                    KeyCode::Char('y') => Some(UserAction::Copy),
                    _ => None,
                }
            } else {
                if let KeyCode::Char(char) = key_event.code {
                    Some(UserAction::Input(char))
                } else {
                    match key_event.code {
                        KeyCode::Esc => Some(UserAction::Quit),
                        KeyCode::Enter => Some(UserAction::Submit),
                        KeyCode::Backspace => Some(UserAction::EraseSymbol),
                        KeyCode::PageUp => Some(UserAction::PageUp),
                        KeyCode::PageDown => Some(UserAction::PageDown),
                        _ => None,
                    }
                }
            }
        }
        Event::Paste(value) => Some(UserAction::Paste(value)),
        _ => None,
    }
}
