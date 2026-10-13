//! Shared helpers for tests.

use myte_dm::provider::ProviderChoice;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::{Frame, Terminal};

use crate::session::Session;
use crate::state::AppData;
use crate::state::streaming::Streaming;

/// App data around `session`, with no round in flight and both toggles off.
pub fn app_data(session: Session) -> AppData {
    let (pipe, _) = tokio::sync::mpsc::unbounded_channel();
    AppData {
        session_dir: Vec::new(),
        session_key: None,
        session,
        session_epoch: 0,
        streaming: Streaming::new(pipe),
        provider: ProviderChoice::Ollama,
        show_tool_calls: false,
        show_reasoning: false,
        show_console: false,
        auth_error: None,
    }
}

/// Draw one frame of `width` by `height` cells and return the cells.
pub fn draw(width: u16, height: u16, render: impl FnOnce(&mut Frame)) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(render).unwrap();
    terminal.backend().buffer().clone()
}

/// Move the new timestamps of `session` two hours back. Past the first minute, age labels
/// leave out the seconds, so two draws in a row show the same ages. Each timestamp moves
/// only once: nodes never change after they are made, and the render caches rely on that.
pub fn age(session: &mut Session) {
    let now = jiff::Timestamp::now();
    let shift = |at: &mut jiff::Timestamp| {
        if now.duration_since(*at) < jiff::SignedDuration::from_hours(1) {
            *at -= jiff::SignedDuration::from_hours(2);
        }
    };
    for checkpoint in session.tree.values_mut() {
        shift(&mut checkpoint.created_at);
        for node in checkpoint
            .nodes
            .iter_mut()
            .chain(checkpoint.redo.iter_mut())
        {
            shift(&mut node.at);
        }
    }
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
