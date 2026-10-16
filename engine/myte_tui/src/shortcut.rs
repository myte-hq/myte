//! The global Ctrl shortcuts. The main menu and the hint line both show them.

use myte_core::icons;

use crate::state::AppData;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    Sessions,
    Settings,
    Export,
    Import,
    SaveAs,
    Console,
    Help,
    Quit,
}

pub const SHORTCUTS: [Shortcut; 8] = [
    Shortcut::Sessions,
    Shortcut::Settings,
    Shortcut::Export,
    Shortcut::Import,
    Shortcut::SaveAs,
    Shortcut::Console,
    Shortcut::Help,
    Shortcut::Quit,
];

impl Shortcut {
    /// The letter that goes with Ctrl.
    pub fn key(self) -> &'static str {
        match self {
            Shortcut::Sessions => "O",
            Shortcut::Settings => "V",
            Shortcut::Export => "E",
            Shortcut::Import => "I",
            Shortcut::SaveAs => "S",
            Shortcut::Console => "L",
            Shortcut::Help => "H",
            Shortcut::Quit => "Q",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Shortcut::Sessions => "Sessions",
            Shortcut::Settings => "Settings",
            Shortcut::Export => "Export",
            Shortcut::Import => "Import",
            Shortcut::SaveAs => "Save as",
            Shortcut::Console => "Console",
            Shortcut::Help => "Help",
            Shortcut::Quit => "Save & quit",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Shortcut::Sessions => icons::session(),
            Shortcut::Settings => icons::config(),
            Shortcut::Export => icons::export(),
            Shortcut::Import => icons::import(),
            Shortcut::SaveAs => icons::save(),
            Shortcut::Console => icons::console(),
            Shortcut::Help => icons::help(),
            Shortcut::Quit => icons::quit(),
        }
    }

    /// A session switch drops the round in flight, so Sessions waits for the round.
    /// The round in flight would commit over an import, so Import waits too.
    pub fn enabled(self, data: &AppData) -> bool {
        !(matches!(self, Shortcut::Sessions | Shortcut::Import) && data.streaming.is_streaming())
    }
}
