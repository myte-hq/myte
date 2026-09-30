use std::io::Write;
use std::time::Duration;

use color_eyre::eyre::Result;
use futures::StreamExt;
use myte_dm::config::Config;
use myte_dm::engine::Engine;
use myte_dm::provider::ProviderChoice;
use ratatui::Terminal;
use ratatui::prelude::Backend;
use tokio::sync::mpsc::unbounded_channel;
use walkdir::WalkDir;

use crate::session::Session;
use crate::state::AppState;

pub async fn run<B: Backend + Write>(
    terminal: &mut Terminal<B>,
    session: Session,
    log_rx: std::sync::mpsc::Receiver<String>,
) -> Result<()>
where
    B::Error: Send + Sync + 'static,
{
    let (stream_event_tx, mut stream_event_rx) = unbounded_channel();
    let mut crossterm_events = crossterm::event::EventStream::new();
    let mut status_tick = tokio::time::interval(Duration::from_millis(250));

    let config = build_config()?;
    let mut engine = Engine::new(config)?;

    load_templates(&mut engine);

    let mut state = AppState::with_session(engine, stream_event_tx, session);

    'main: loop {
        state.drain_logs(&log_rx);
        terminal.draw(|frame| crate::ui::render(frame, &mut state))?;

        tokio::select! {
            biased;

            _ = status_tick.tick() => {}
            Some(Ok(ev)) = crossterm_events.next() => {
                if let Some(action) = crate::input::on_event(ev) {
                    state.on_user_action(action);
                    if state.quit {
                        break 'main;
                    }
                }
            }
            Some(ev) = stream_event_rx.recv() => {
                let was_streaming = state.streaming.is_streaming();
                state.streaming.on_stream_event(ev, &mut state.session, &mut state.worker_list);
                if was_streaming && !state.streaming.is_streaming() {
                    state.selected_worker = None;
                }
            }
        }
    }

    if !state.session.is_empty() {
        crate::persistence::save_session(&state.session)?;
    }
    Ok(())
}

fn build_config() -> Result<Config> {
    Ok(Config {
        base_url: std::env::var("BASE_URL")?,
        api_key: std::env::var("API_KEY")?,
        master_model_id: std::env::var("MASTER_MODEL_ID").or(std::env::var("MODEL_ID"))?,
        worker_model_id: std::env::var("WORKER_MODEL_ID").or(std::env::var("MODEL_ID"))?,
        provider_choice: match std::env::var("PROVIDER").as_deref() {
            Ok("ollama") => ProviderChoice::Ollama,
            // Use the cultural norm as a default
            _ => ProviderChoice::Copilot,
        },
    })
}

fn load_templates(engine: &mut Engine) {
    // The TUI just registers all files under `templates/` in the working dir (usually `engine/`)
    // A web backend would do a similar strategy but sourced from database.
    for entry in WalkDir::new("templates").into_iter().filter_map(|e| e.ok()) {
        if entry.path().is_file() {
            engine.add_template(
                entry
                    .path()
                    .to_str()
                    .and_then(|path| path.strip_prefix("templates/"))
                    .unwrap_or_default(),
                &std::fs::read_to_string(entry.path()).expect("Failed to read tera template"),
            );
        }
    }
}
