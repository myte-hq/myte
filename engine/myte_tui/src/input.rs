use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};

use crate::action::{Action, Edit, Scroll, Select};

pub fn on_event(event: Event) -> Option<Action> {
    tracing::info!("{event:#?}");
    match event {
        Event::Mouse(ev) => mouse_bindings(ev),
        Event::Key(ev) => {
            if ev.modifiers.contains(KeyModifiers::ALT) {
                alt_bindings(ev)
            } else if ev.modifiers.contains(KeyModifiers::CONTROL) {
                ctrl_bindings(ev)
            } else if ev.modifiers.contains(KeyModifiers::SHIFT) && ev.code == KeyCode::Enter {
                Some(Action::Edit(Edit::Type('\n')))
            } else {
                base_bindings(ev)
            }
        }
        Event::Paste(value) => Some(Action::Edit(Edit::Paste(value))),
        _ => None,
    }
}

fn mouse_bindings(ev: MouseEvent) -> Option<Action> {
    match ev.kind {
        MouseEventKind::ScrollUp => Some(Action::Scroll(Scroll::ScrollUp)),
        MouseEventKind::ScrollDown => Some(Action::Scroll(Scroll::ScrollDown)),
        _ => None,
    }
}

fn base_bindings(ev: KeyEvent) -> Option<Action> {
    if let KeyCode::Char(char) = ev.code {
        Some(Action::Edit(Edit::Type(char)))
    } else {
        match ev.code {
            KeyCode::Esc => Some(Action::Close),
            KeyCode::Enter => Some(Action::Submit),
            KeyCode::Backspace => Some(Action::Edit(Edit::EraseSymbol)),

            KeyCode::Up => Some(Action::Select(Select::Up)),
            KeyCode::Down => Some(Action::Select(Select::Down)),
            KeyCode::Left => Some(Action::Select(Select::Left)),
            KeyCode::Right => Some(Action::Select(Select::Right)),

            KeyCode::PageUp => Some(Action::Scroll(Scroll::PageUp)),
            KeyCode::PageDown => Some(Action::Scroll(Scroll::PageDown)),
            _ => None,
        }
    }
}

fn ctrl_bindings(ev: KeyEvent) -> Option<Action> {
    match ev.code {
        KeyCode::Esc => Some(Action::Close),
        KeyCode::Char('n') => Some(Action::Select(Select::Next)),
        KeyCode::Char('p') => Some(Action::Select(Select::Prev)),
        KeyCode::Char(' ') => Some(Action::Submit),
        KeyCode::Char('c') => Some(Action::Cancel),
        KeyCode::Char('o') => Some(Action::Open),
        KeyCode::Char('s') => Some(Action::SaveAs),
        KeyCode::Char('l') => Some(Action::ConsoleLog),
        KeyCode::Char('r') => Some(Action::ShowReasoning),

        KeyCode::Char('x') => Some(Action::Edit(Edit::Clear)),
        KeyCode::Char('w') => Some(Action::Edit(Edit::EraseWord)),
        KeyCode::Char('y') => Some(Action::Edit(Edit::Copy)),

        KeyCode::Char('t') => Some(Action::Scroll(Scroll::Top)),
        KeyCode::Char('b') => Some(Action::Scroll(Scroll::Bottom)),
        KeyCode::Char('u') => Some(Action::Scroll(Scroll::JumpUp)),
        KeyCode::Char('d') => Some(Action::Scroll(Scroll::JumpDown)),
        KeyCode::Char('k') => Some(Action::Scroll(Scroll::LineUp)),
        KeyCode::Char('j') => Some(Action::Scroll(Scroll::LineDown)),

        _ => None,
    }
}

fn alt_bindings(ev: KeyEvent) -> Option<Action> {
    match ev.code {
        KeyCode::Enter => Some(Action::Edit(Edit::Type('\n'))),
        _ => None,
    }
}
