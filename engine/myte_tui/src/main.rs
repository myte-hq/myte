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

/// Bounded set of user actions
mod action;
/// Main application loop
mod app;
/// Interface componennts - state and behaviour bundles
mod components;
/// Derive user action from terminal input
mod input;
/// Interface panes
mod pane;
/// Save and load sessions
mod persistence;
/// Text scrolling state
mod scroll;
/// UI element selection
mod select;
/// Game session state
mod session;
/// App state and core ops
mod state;
/// Terminal ui - layout and design
mod ui;
/// User input state
mod user_input;

#[tokio::main]
async fn main() -> Result<()> {
    // Route trace output into a channel: ratatui owns the terminal, so no
    // tracing bytes may reach stdout/stderr while the TUI runs.
    let (log_tx, log_rx) = mpsc::channel::<String>();
    tracing_subscriber::fmt()
        .with_writer(move || ChanWriter(log_tx.clone()))
        // Escape codes would draw as garbage once lines render inside ratatui.
        .with_ansi(false)
        // Filter with RUST_LOG, e.g. RUST_LOG=myte_dm=debug,engine=trace.
        // An unset RUST_LOG falls back to warn: failure paths that only log
        // (session switch bails) must reach the console pane.
        .with_env_filter(
            tracing_subscriber::filter::EnvFilter::builder()
                .with_default_directive(tracing_subscriber::filter::LevelFilter::DEBUG.into())
                .from_env_lossy(),
        )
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

/// io::Write over a channel, so tracing never touches the terminal fd.
struct ChanWriter(mpsc::Sender<String>);

impl Write for ChanWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let _ = self.0.send(String::from_utf8_lossy(buf).into_owned());
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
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
