//! # Myte TUI
//!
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

/// Bounded set of user actions
mod action;
/// Main application loop
mod app;
/// Derive user action from terminal input
mod input;
/// Save and load sessions
mod persistence;
/// Terminal rendering - layout and design
mod render;
/// Text scrolling state
mod scroll;
/// Game session state
mod session;
/// App state and core ops
mod state;

#[tokio::main]
async fn main() -> Result<()> {
    color_eyre::install()?;
    dotenvy::dotenv()?;

    // Dirty args check for --load
    let load = std::env::args().any(|arg| arg == "--load");
    let session = if load {
        persistence::load_session().unwrap_or_default()
    } else {
        session::Session::default()
    };

    let mut terminal = setup(std::io::stdout())?;
    app::run(&mut terminal, session).await?;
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
