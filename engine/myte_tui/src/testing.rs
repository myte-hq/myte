//! Shared helpers for tests.

use myte_core::campaign::Campaign;
use myte_core::entry::Stored;
use myte_core::field::NameField;
use myte_core::lore::item::Item;
use myte_core::lore::{Character, LoreId};
use myte_dm::provider::ProviderChoice;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::{Frame, Terminal};

use crate::session::Session;
use crate::state::streaming::Streaming;
use crate::state::{AppData, Detail};

/// App data around `session`, with no round in flight and the slim chat detail.
pub fn app_data(session: Session) -> AppData {
    let (pipe, _) = tokio::sync::mpsc::unbounded_channel();
    AppData {
        session_dir: Vec::new(),
        campaign_dir: Vec::new(),
        session_key: None,
        session,
        streaming: Streaming::new(pipe),
        provider: ProviderChoice::Ollama,
        detail: Detail::Slim,
        show_console: false,
        auth_error: None,
    }
}

/// A lorebook with a ferryman, then a bell. Returns the IDs in lorebook order.
pub fn lorebook() -> (Campaign, LoreId, LoreId) {
    let mut campaign = Campaign::default();
    let ferryman = Character {
        name: NameField::new("Brannoc".into()),
        description: Some("A tired ferryman.".into()),
        personality: None,
        background: None,
    }
    .insert_new(&mut campaign);
    let bell = Item {
        name: NameField::new("Ferry Bell".into()),
        description: Some("It rings at the crossing.".into()),
    }
    .insert_new(&mut campaign);
    (campaign, ferryman.into(), bell.into())
}

/// Draw one frame of `width` by `height` cells and return the cells.
pub fn draw(width: u16, height: u16, render: impl FnOnce(&mut Frame)) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(render).unwrap();
    terminal.backend().buffer().clone()
}

/// See [`crate::session::Checkpoint::backdate`].
pub fn age(session: &mut Session) {
    session
        .tree
        .values_mut()
        .for_each(|checkpoint| checkpoint.backdate());
}

/// The symbols of `buffer`, one line per row.
pub fn text(buffer: &Buffer) -> String {
    let width = buffer.area.width as usize;
    let symbols: Vec<&str> = buffer.content.iter().map(|cell| cell.symbol()).collect();
    symbols
        .chunks(width)
        .map(|row| row.concat())
        .collect::<Vec<_>>()
        .join("\n")
}
