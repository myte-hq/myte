use std::io::Write;
use std::time::{Duration, Instant};

use color_eyre::eyre::Result;
use crossterm::event::Event;
use futures::StreamExt;
use myte_dm::harness::Harness;
use ratatui::Terminal;
use ratatui::prelude::Backend;
use tokio::sync::mpsc::unbounded_channel;
use walkdir::WalkDir;

use crate::config::ClientConfig;
use crate::log::LogEntry;
use crate::state::AppState;

/// The wake-up interval of the main loop. A wake-up draws only when something moves.
const TICK: Duration = Duration::from_millis(100);

pub async fn run<B: Backend + Write>(
    terminal: &mut Terminal<B>,
    log_rx: std::sync::mpsc::Receiver<LogEntry>,
) -> Result<()>
where
    B::Error: Send + Sync + 'static,
{
    let (streaming_pipe_tx, mut streaming_pipe_rx) = unbounded_channel();
    let mut crossterm_events = crossterm::event::EventStream::new();
    let mut tick = tokio::time::interval(TICK);

    let settings = ClientConfig::load();
    let mut harness = Harness::new(settings.provider.config())?;
    load_templates(&mut harness);

    let (task_pipe_tx, mut task_pipe_rx) = unbounded_channel();
    let mut state = AppState::new(harness, streaming_pipe_tx, task_pipe_tx, settings)?;
    state.restart_oauth_session();
    if !state.settings.provider.is_ready() {
        state.open_config(Some("Choose a provider to get started.".into()));
    }

    // The screen redraws after a state change, and on a tick only when something on it moves.
    let mut dirty = true;
    let mut ticked = false;
    let mut last_draw = Instant::now();

    'main: loop {
        dirty |= state.drain_logs(&log_rx);
        let due = ticked
            && state
                .redraw_every()
                .is_some_and(|every| last_draw.elapsed() + TICK > every);
        if dirty || due {
            terminal.draw(|frame| crate::ui::render(frame, &mut state))?;
            last_draw = Instant::now();
            dirty = false;
        }
        ticked = false;

        tokio::select! {
            biased;

            // The tick also picks up log records: their channel does not wake the loop.
            _ = tick.tick() => {
                ticked = true;
                dirty |= state.on_tick();
            }
            Some(Ok(ev)) = crossterm_events.next() => {
                dirty |= matches!(ev, Event::Resize(..));
                if let Some(action) = crate::input::on_event(ev) {
                    dirty = true;
                    state.on_action(action);
                    if state.quit {
                        break 'main;
                    }
                }
            }
            Some(ev) = streaming_pipe_rx.recv() => {
                dirty = true;
                state.on_round_event(ev);
                // Fold the whole backlog before the next draw: one draw per batch, not per token.
                while let Ok(ev) = streaming_pipe_rx.try_recv() {
                    state.on_round_event(ev);
                }
            }
            Some(ev) = task_pipe_rx.recv() => {
                dirty = true;
                state.on_task_event(ev);
            }
        }
    }

    Ok(())
}

pub fn load_templates(harness: &mut Harness) {
    // The TUI just registers all files under `templates/` in the working dir (usually `engine/`)
    // A web backend would do a similar strategy but sourced from database.
    load_templates_from(harness, std::path::Path::new("templates"));
}

/// Register all files under `root`, named by their path below `root` with `/` separators.
pub fn load_templates_from(harness: &mut Harness, root: &std::path::Path) {
    for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
        if entry.path().is_file() {
            let name = entry
                .path()
                .strip_prefix(root)
                .unwrap_or(entry.path())
                .components()
                .filter_map(|part| part.as_os_str().to_str())
                .collect::<Vec<_>>()
                .join("/");
            harness.add_template(
                &name,
                &std::fs::read_to_string(entry.path()).expect("Failed to read tera template"),
            );
        }
    }
}
