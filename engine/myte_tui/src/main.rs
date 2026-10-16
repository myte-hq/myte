//! This project serves as a reference implementation of a minimal "frontend" using the Myte Engine directly.
//! It is also intended to be used for debugging of engine behaviour on a deeper level than what would be sensible to build as a full web app.
//!
//! ## Features
//!
//! - Prompt streaming from the harness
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
/// Interface components - state and behaviour bundles
mod components;
/// Persistent client config: provider settings and the last opened session
mod config;
/// Derive user action from terminal input
mod input;
/// Structured trace records and the tracing layer that produces them
mod log;
/// Single-value render caches
mod memo;
/// Interface panes
mod pane;
/// Save and load sessions
mod persistence;
/// Game session state
mod session;
/// Global Ctrl shortcuts, shared by the menu and the hint line
mod shortcut;
/// App state and core ops
mod state;
/// Background tasks and their events
mod tasks;
#[cfg(test)]
mod testing;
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
    install_panic_hook();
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

/// Route panics away from the TUI.
///
/// The main thread dies with its panic: restore the terminal first, then
/// delegate to the previous hook so the report prints on a clean screen.
/// Any other thread survives (tokio catches task panics): report through
/// tracing so the entry lands in the console log, with no stderr flash.
fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("<unnamed>");
        if name == "main" {
            let _ = disable_raw_mode();
            let _ = execute!(
                std::io::stdout(),
                LeaveAlternateScreen,
                DisableMouseCapture,
                DisableBracketedPaste,
                PopKeyboardEnhancementFlags
            );
            previous(info);
            return;
        }

        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown panic payload".to_string());
        let location = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "unknown location".to_string());
        tracing::error!(
            target: "panic",
            "panic in thread '{name}': {payload} at {location}\n{}",
            std::backtrace::Backtrace::force_capture()
        );
    }));
}
