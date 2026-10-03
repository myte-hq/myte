use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};

use crate::action::UserAction;

pub fn on_event(event: Event) -> Option<UserAction> {
    tracing::info!("{event:#?}");
    match event {
        Event::Mouse(ev) => mouse_bindings(ev),
        Event::Key(ev) => {
            if ev.modifiers.contains(KeyModifiers::ALT) {
                alt_bindings(ev)
            } else if ev.modifiers.contains(KeyModifiers::CONTROL) {
                ctrl_bindings(ev)
            } else if ev.modifiers.contains(KeyModifiers::SHIFT) && ev.code == KeyCode::Enter {
                Some(UserAction::Input('\n'))
            } else {
                base_bindings(ev)
            }
        }
        Event::Paste(value) => Some(UserAction::Paste(value)),
        _ => None,
    }
}

fn mouse_bindings(ev: MouseEvent) -> Option<UserAction> {
    match ev.kind {
        MouseEventKind::ScrollUp => Some(UserAction::ScrollUp),
        MouseEventKind::ScrollDown => Some(UserAction::ScrollDown),
        _ => None,
    }
}

fn base_bindings(ev: KeyEvent) -> Option<UserAction> {
    if let KeyCode::Char(char) = ev.code {
        Some(UserAction::Input(char))
    } else {
        match ev.code {
            KeyCode::Esc => Some(UserAction::Close),
            KeyCode::Enter => Some(UserAction::Submit),
            KeyCode::Backspace => Some(UserAction::EraseSymbol),

            KeyCode::Up => Some(UserAction::Up),
            KeyCode::Down => Some(UserAction::Down),
            KeyCode::Left => Some(UserAction::Left),
            KeyCode::Right => Some(UserAction::Right),

            // Page scroll
            KeyCode::PageUp => Some(UserAction::PageUp),
            KeyCode::PageDown => Some(UserAction::PageDown),
            _ => None,
        }
    }
}

fn ctrl_bindings(ev: KeyEvent) -> Option<UserAction> {
    match ev.code {
        KeyCode::Esc => Some(UserAction::Close),
        KeyCode::Char('n') => Some(UserAction::Next),
        KeyCode::Char('p') => Some(UserAction::Prev),
        KeyCode::Char('c') => Some(UserAction::Cancel),
        KeyCode::Char('o') => Some(UserAction::Open),
        KeyCode::Char('l') => Some(UserAction::ConsoleLog),
        KeyCode::Char(' ') => Some(UserAction::Submit),

        // Option toggle binds
        KeyCode::Char('r') => Some(UserAction::ShowReasoning),

        // Input binds
        KeyCode::Char('x') => Some(UserAction::Clear),
        KeyCode::Char('w') => Some(UserAction::EraseWord),
        KeyCode::Char('y') => Some(UserAction::Copy),
        KeyCode::Char('s') => Some(UserAction::SaveAs),

        // Scroll binds
        KeyCode::Char('t') => Some(UserAction::Top),
        KeyCode::Char('b') => Some(UserAction::Bottom),
        KeyCode::Char('u') => Some(UserAction::JumpUp),
        KeyCode::Char('d') => Some(UserAction::JumpDown),
        KeyCode::Char('k') => Some(UserAction::LineUp),
        KeyCode::Char('j') => Some(UserAction::LineDown),

        _ => None,
    }
}

fn alt_bindings(ev: KeyEvent) -> Option<UserAction> {
    match ev.code {
        KeyCode::Enter => Some(UserAction::Input('\n')),
        _ => None,
    }
}
