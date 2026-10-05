//! This project serves as a reference implementation of a minimal "frontend" using the Myte Engine directly.
//! It is also intented to be used for debugging of engine behaiour on a deeper level than what would be sensible to build as a full web app.
//!
//! ## Features
//!
//! - Prompt streaming from the engine
//! - Markdown rendering of the message history
//! - See streaming messages from worker agents
//! - Simple session structure to hold game sessions, auto-saves on exit.

use std::io::Write;
use std::sync::mpsc;

use color_eyre::eyre::Result;
use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::prelude::Backend;
use tracing_subscriber::filter::EnvFilter;
use tracing_subscriber::prelude::*;

use crate::log::{ChannelWriter, LogEntry};

/// Bounded set of user actions
mod action;
/// Main application loop
mod app;
/// Interface componennts - state and behaviour bundles
mod components;
/// Derive user action from terminal input
mod input;
/// Structured trace records and the tracing layer that produces them
mod log;
/// Interface panes
mod pane;
/// Save and load sessions
mod persistence;
/// Game session state
mod session;
/// App state and core ops
mod state;
/// Terminal ui - layout and design
mod ui;

#[tokio::main]
async fn main() -> Result<()> {
    // Route trace output into a channel, since ratatui takes over the terminal
    let (log_tx, log_rx) = mpsc::channel::<LogEntry>();
    tracing_subscriber::registry()
        .with(EnvFilter::new(
            "myte_core=debug,myte_dm=debug,myte_tui=debug,info",
        ))
        .with(ChannelWriter::new(log_tx))
        .init();
    color_eyre::install()?;
    dotenvy::dotenv()?;

    let mut terminal = setup(std::io::stdout())?;
    app::run(&mut terminal, log_rx).await?;
    teardown(&mut terminal)?;

    Ok(())
}

fn setup<W: Write>(mut out: W) -> Result<Terminal<CrosstermBackend<W>>> {
    enable_raw_mode()?;
    execute!(
        out,
        EnterAlternateScreen,
        EnableMouseCapture,
        EnableBracketedPaste,
        PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
    )?;
    let backend = CrosstermBackend::new(out);
    let terminal = Terminal::new(backend)?;
    Ok(terminal)
}

fn teardown<B: Backend + Write>(terminal: &mut Terminal<B>) -> Result<()> {
    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture,
        DisableBracketedPaste,
        PopKeyboardEnhancementFlags
    )?;
    Ok(())
}
