use color_eyre::eyre::{Context, Result, Report};
use directories::ProjectDirs;
use std::path::PathBuf;

use crate::session::Session;

fn project_dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("", "myte", "myte")
}

fn session_dir() -> Option<PathBuf> {
    project_dirs().map(|dirs| dirs.data_dir().join("sessions"))
}

fn autosave_path() -> Option<PathBuf> {
    session_dir().map(|dir| dir.join("autosave.json"))
}

pub fn save_session(session: &Session) -> Result<()> {
    let path = autosave_path()
        .ok_or_else(|| Report::msg("Could not determine session directory"))?;

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .wrap_err("Failed to create session directory")?;
    }

    let json = serde_json::to_string_pretty(session)
        .wrap_err("Failed to serialize session")?;

    std::fs::write(&path, json)
        .wrap_err_with(|| format!("Failed to write autosave to {}", path.display()))?;

    Ok(())
}

pub fn load_session() -> Result<Session> {
    let path = autosave_path()
        .ok_or_else(|| Report::msg("Could not determine session directory"))?;

    let json = std::fs::read_to_string(&path)
        .wrap_err_with(|| format!("Failed to read autosave from {}", path.display()))?;

    let session: Session = serde_json::from_str(&json)
        .wrap_err("Failed to deserialize session")?;

    Ok(session)
}