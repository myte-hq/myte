use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};

use crate::action::{Action, Caret, Edit, Global, Scroll, Select};

pub fn on_event(event: Event) -> Option<Action> {
    match event {
        Event::Mouse(ev) => mouse_bindings(ev),
        Event::Key(ev) if ev.is_press() => {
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
        MouseEventKind::ScrollUp => Some(Action::Scroll(Scroll::WheelUp)),
        MouseEventKind::ScrollDown => Some(Action::Scroll(Scroll::WheelDown)),
        _ => None,
    }
}

fn base_bindings(ev: KeyEvent) -> Option<Action> {
    if let KeyCode::Char(char) = ev.code {
        Some(Action::Edit(Edit::Type(char)))
    } else {
        match ev.code {
            KeyCode::Esc => Some(Action::Global(Global::Close)),
            KeyCode::Enter => Some(Action::Submit),
            KeyCode::Backspace => Some(Action::Edit(Edit::EraseSymbol)),
            KeyCode::Delete => Some(Action::Delete),
            KeyCode::Tab => Some(Action::Global(Global::CycleView)),
            KeyCode::F(12) => Some(Action::Global(Global::Doctor)),

            KeyCode::Up => Some(Action::Select(Select::Up)),
            KeyCode::Down => Some(Action::Select(Select::Down)),
            KeyCode::Left => Some(Action::Select(Select::Left)),
            KeyCode::Right => Some(Action::Select(Select::Right)),
            KeyCode::Home => Some(Action::Caret(Caret::Home)),
            KeyCode::End => Some(Action::Caret(Caret::End)),

            KeyCode::PageUp => Some(Action::Scroll(Scroll::PageUp)),
            KeyCode::PageDown => Some(Action::Scroll(Scroll::PageDown)),
            _ => None,
        }
    }
}

fn ctrl_bindings(ev: KeyEvent) -> Option<Action> {
    match ev.code {
        KeyCode::Char(' ') => Some(Action::Submit),
        KeyCode::Enter => Some(Action::SubmitNew),
        KeyCode::Left => Some(Action::Caret(Caret::WordLeft)),
        KeyCode::Right => Some(Action::Caret(Caret::WordRight)),

        KeyCode::Char('n') => Some(Action::Select(Select::Next)),
        KeyCode::Char('p') => Some(Action::Select(Select::Prev)),

        KeyCode::Char('q') => Some(Action::Global(Global::Quit)),
        KeyCode::Char('c') => Some(Action::Global(Global::Interrupt)),
        KeyCode::Char('z') => Some(Action::Global(Global::Undo)),
        KeyCode::Char('y') => Some(Action::Global(Global::Redo)),
        KeyCode::Char('s') => Some(Action::Global(Global::Save)),
        KeyCode::Char('l') => Some(Action::Global(Global::ShowConsole)),
        KeyCode::Char('f') => Some(Action::Global(Global::Find)),
        KeyCode::Char('g') => Some(Action::Global(Global::JumpActive)),
        KeyCode::Char('a') => Some(Action::Global(Global::ShowAgents)),
        KeyCode::Char('e') => Some(Action::Global(Global::Export)),
        KeyCode::Char('i') => Some(Action::Global(Global::Import)),
        KeyCode::Char('r') => Some(Action::Global(Global::CycleDetail)),
        KeyCode::Char('h') => Some(Action::Global(Global::ShowHelp)),
        KeyCode::Char('o') => Some(Action::Global(Global::Open)),
        KeyCode::Char('v') => Some(Action::Global(Global::ShowConfig)),

        KeyCode::Char('w') => Some(Action::Edit(Edit::EraseWord)),
        KeyCode::Char('x') => Some(Action::Edit(Edit::Clear)),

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
        KeyCode::Left => Some(Action::Global(Global::Back)),
        KeyCode::Right => Some(Action::Global(Global::Forward)),
        // TODO: Find a better bind
        KeyCode::Char('y') => Some(Action::Edit(Edit::Copy)),
        _ => None,
    }
}
