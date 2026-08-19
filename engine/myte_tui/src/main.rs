use color_eyre::eyre::Result;
use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use futures::StreamExt;
use myte_dm::config::Config;
use myte_dm::harness::Harness;
use myte_dm::provider::ProviderChoice;
use ratatui::backend::CrosstermBackend;
use ratatui::{DefaultTerminal, Terminal};
use tokio::sync::mpsc::unbounded_channel;
use walkdir::WalkDir;

mod action;
mod input;
mod persistence;
mod render;
mod scroll;
mod session;
mod state;
mod status;

#[tokio::main]
async fn main() -> Result<()> {
    color_eyre::install()?;
    dotenvy::dotenv()?;

    let load = std::env::args().any(|arg| arg == "--load");
    let session = if load {
        persistence::load_session().unwrap_or_default()
    } else {
        session::Session::default()
    };

    enable_raw_mode()?;
    let mut stdout = std::io::stdout();
    execute!(
        stdout,
        EnterAlternateScreen,
        EnableMouseCapture,
        EnableBracketedPaste
    )?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    run(&mut terminal, session).await?;

    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture,
        DisableBracketedPaste
    )?;

    Ok(())
}

async fn run(terminal: &mut DefaultTerminal, session: session::Session) -> Result<()> {
    let (stream_event_tx, mut stream_event_rx) = unbounded_channel();
    let mut crossterm_events = crossterm::event::EventStream::new();

    let harness_config = Config {
        base_url: std::env::var("BASE_URL")?,
        api_key: std::env::var("API_KEY")?,
        model_id: std::env::var("MODEL_ID")?,
        provider_choice: match std::env::var("PROVIDER").as_deref() {
            Ok("ollama") => ProviderChoice::Ollama,
            // Use the cultural norm as a default
            _ => ProviderChoice::Copilot,
        },
    };

    let mut harness = Harness::new(harness_config)?;

    for entry in WalkDir::new("templates").into_iter().filter_map(|e| e.ok()) {
        if entry.path().is_file() {
            harness.add_template(
                entry
                    .path()
                    .to_str()
                    .and_then(|path| path.strip_prefix("templates/"))
                    .unwrap_or_default(),
                &std::fs::read_to_string(entry.path()).expect("Failed to read tera template"),
            );
        }
    }

    let mut state = state::AppState::with_session(harness, stream_event_tx, session);

    'main: loop {
        terminal.draw(|frame| render::render(frame, &mut state))?;

        tokio::select! {
            Some(Ok(tui_event)) = crossterm_events.next() => {
                if let Some(action) = input::on_event(tui_event, &state) {
                    state.on_user_action(action);
                    if state.quit {
                        break 'main;
                    }
                }
            }
            Some(dm_event) = stream_event_rx.recv() => {
                state.on_prompt_event(dm_event);
            }
        }
    }

    if !state.session.is_empty() {
        persistence::save_session(&state.session)?;
    }
    Ok(())
}
