//! The global Ctrl shortcuts. The main menu and the hint line both show them.

use myte_core::icons;

use crate::state::AppData;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    Open,
    Save,
    Import,
    Export,
    Settings,
    Console,
    Help,
    Quit,
}

pub const SHORTCUTS: [Shortcut; 8] = [
    Shortcut::Open,
    Shortcut::Save,
    Shortcut::Import,
    Shortcut::Export,
    Shortcut::Settings,
    Shortcut::Console,
    Shortcut::Help,
    Shortcut::Quit,
];

impl Shortcut {
    /// The letter that goes with Ctrl.
    pub fn key(self) -> &'static str {
        match self {
            Shortcut::Open => "O",
            Shortcut::Save => "S",
            Shortcut::Import => "I",
            Shortcut::Export => "E",
            Shortcut::Settings => "V",
            Shortcut::Console => "L",
            Shortcut::Help => "H",
            Shortcut::Quit => "Q",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Shortcut::Open => "Open",
            Shortcut::Save => "Save",
            Shortcut::Import => "Import",
            Shortcut::Export => "Export",
            Shortcut::Settings => "Settings",
            Shortcut::Console => "Console",
            Shortcut::Help => "Help",
            Shortcut::Quit => "Save & quit",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Shortcut::Open => icons::session(),
            Shortcut::Save => icons::save(),
            Shortcut::Import => icons::import(),
            Shortcut::Export => icons::export(),
            Shortcut::Settings => icons::config(),
            Shortcut::Console => icons::console(),
            Shortcut::Help => icons::help(),
            Shortcut::Quit => icons::quit(),
        }
    }

    /// A session switch drops the round in flight, so Open waits for the round.
    /// The round in flight would commit over an import, so Import waits too.
    pub fn enabled(self, data: &AppData) -> bool {
        !(matches!(self, Shortcut::Open | Shortcut::Import) && data.streaming.is_streaming())
    }
}
