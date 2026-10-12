//! Session files on disk, one JSON file per session key.
//!
//! **Backward compatibility is not a concern.** The session format, and the campaign
//! snapshots inside it, are v0: unstable, and free to change in any commit. No code
//! migrates or tolerates files from an earlier shape. A file that no longer fits
//! fails to load. This holds until an explicit campaign versioning system exists.

use color_eyre::eyre::{Context, Report, Result};
use directories::ProjectDirs;
use std::path::PathBuf;

use crate::session::Session;

fn project_dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("", "myte", "myte")
}

fn session_dir() -> Option<PathBuf> {
    project_dirs().map(|dirs| dirs.data_dir().join("sessions"))
}

pub fn save_session(session: &Session, key: &str) -> Result<()> {
    let mut path =
        session_dir().ok_or_else(|| Report::msg("Could not determine session directory"))?;
    std::fs::create_dir_all(&path).wrap_err("Failed to create session directory")?;
    path.push(format!("{}.json", key));

    let json = serde_json::to_string_pretty(session).wrap_err("Failed to serialize session")?;

    std::fs::write(&path, json)
        .wrap_err_with(|| format!("Failed to write session to {}", path.display()))?;

    Ok(())
}

pub fn load_session(key: &str) -> Result<Session> {
    let mut path =
        session_dir().ok_or_else(|| Report::msg("Could not determine session directory"))?;
    path.push(format!("{key}.json"));

    let json = std::fs::read_to_string(&path)
        .wrap_err_with(|| format!("Failed to read session from {}", path.display()))?;

    let session: Session = serde_json::from_str(&json).wrap_err("Failed to deserialize session")?;
    Ok(session)
}

/// Whether a session file exists for `key`. The filesystem is the source
/// of truth for load-vs-create; in-memory session lists can hold sessions
/// that were never persisted.
pub fn session_exists(key: &str) -> bool {
    let Some(mut path) = session_dir() else {
        return false;
    };
    path.push(format!("{key}.json"));
    path.exists()
}

pub const ANON_KEY: &str = ".anonymous-session";
pub fn load_anon_session() -> Session {
    load_session(ANON_KEY).unwrap_or_default()
}

/// Characters a session key may contain besides letters and numbers.
/// The key becomes a filename: `{key}.json`. Keep this list restrictive.
const KEY_EXTRA_CHARS: &[char] = &['-', '_', ' ', '\''];

/// A valid key is non-empty, and contains only letters, numbers, or
/// `KEY_EXTRA_CHARS`. This keeps path separators and dots away from the
/// filesystem layer.
pub fn is_valid_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_alphanumeric() || KEY_EXTRA_CHARS.contains(&c))
}

pub struct SessionListItem {
    pub key: String,
    pub kind: SessionListItemKind,
}

pub enum SessionListItemKind {
    Valid {
        title: Option<String>,
        kind: SessionKind,
    },
    Invalid {
        error: String,
    },
    OtherFileExtension,
}

#[derive(Default)]
pub enum SessionKind {
    #[default]
    Standard,
    Anon,
}

pub fn find_sessions() -> Result<Vec<SessionListItem>> {
    let dir = session_dir().ok_or_else(|| Report::msg("Could not determine session directory"))?;
    let mut findings = Vec::new();

    // A missing sessions dir is a fresh install, not an error.
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(findings),
        Err(err) => return Err(err.into()),
    };

    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let Some(key) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };

        let is_file = entry.file_type().is_ok_and(|ft| ft.is_file());
        let is_json = path.extension().is_some_and(|e| e == "json");
        if is_file {
            let kind = if is_json {
                match load_session(key) {
                    Ok(s) => {
                        let title = s
                            .active_campaign()
                            .brief
                            .title
                            .as_ref()
                            .map(ToString::to_string);

                        SessionListItemKind::Valid {
                            title,
                            kind: if key == ANON_KEY {
                                SessionKind::Anon
                            } else {
                                SessionKind::Standard
                            },
                        }
                    }
                    Err(err) => SessionListItemKind::Invalid {
                        error: err.to_string(),
                    },
                }
            } else {
                SessionListItemKind::OtherFileExtension
            };
            findings.push(SessionListItem {
                key: key.to_string(),
                kind,
            });
        }
    }

    Ok(findings)
}
