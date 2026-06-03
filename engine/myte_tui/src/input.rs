use std::time::Duration;

use color_eyre::eyre::{Context, Result};
use crossterm::event::{Event, KeyCode, KeyModifiers, MouseEvent, MouseEventKind};

use crate::action::UserAction;
use crate::state::AppState;

pub fn read_next_event() -> Result<Option<Event>> {
    if crossterm::event::poll(Duration::from_millis(250)).context("event poll failed")? {
        Ok(Some(crossterm::event::read()?))
    } else {
        Ok(None)
    }
}

pub fn on_event(event: Event, state: &AppState) -> Option<UserAction> {
    match event {
        Event::Mouse(mouse_ev) => match mouse_ev.kind {
            MouseEventKind::ScrollUp => Some(UserAction::LineUp),
            MouseEventKind::ScrollDown => Some(UserAction::LineDown),
            _ => None,
        },
        Event::Key(key_event) => {
            if key_event.modifiers.contains(KeyModifiers::CONTROL) {
                match key_event.code {
                    KeyCode::Esc => Some(UserAction::Quit),
                    KeyCode::Char('c') => {
                        if state.user_input.is_empty() {
                            Some(UserAction::Quit)
                        } else {
                            Some(UserAction::Clear)
                        }
                    }
                    KeyCode::Char('w') => Some(UserAction::EraseWord),
                    KeyCode::Char('j') => Some(UserAction::Input('\n')),
                    KeyCode::Char('u') => Some(UserAction::JumpUp),
                    KeyCode::Char('d') => Some(UserAction::JumpDown),
                    KeyCode::Char('p') => Some(UserAction::LineUp),
                    KeyCode::Char('n') => Some(UserAction::LineDown),
                    KeyCode::Char('t') => Some(UserAction::Top),
                    KeyCode::Char('b') => Some(UserAction::Bottom),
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
        _ => None,
    }
}
