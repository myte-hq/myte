//! Session files on disk, one JSON file per session key. Campaign files on disk, one JSON
//! file per campaign key: raw campaign dumps for export and import.
//!
//! **Backward compatibility is not a concern for sessions.** The session format is unstable
//! and free to change in any commit. No code migrates or tolerates sessions from an earlier
//! shape. A file that no longer fits fails to load.
//!
//! Campaigns, in campaign files and inside sessions, carry a format version. See
//! [campaign formats](myte_core#campaign-formats). While the current format is
//! [unstable](myte_core::UNSTABLE), any commit can break saved campaigns too. The status line
//! warns about it.

use color_eyre::eyre::{Context, Report, Result};
use directories::ProjectDirs;
use std::path::{Path, PathBuf};

use myte_core::Campaign;

use crate::session::Session;

fn project_dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("", "myte", "myte")
}

fn session_dir() -> Option<PathBuf> {
    project_dirs().map(|dirs| dirs.data_dir().join("sessions"))
}

fn campaign_dir() -> Option<PathBuf> {
    project_dirs().map(|dirs| dirs.data_dir().join("campaigns"))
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

/// Move the session file of `key` to the trash dir, see [`trash`].
pub fn delete_session(key: &str) -> Result<PathBuf> {
    let dir = session_dir().ok_or_else(|| Report::msg("Could not determine session directory"))?;
    trash(&dir, key)
}

/// Move the campaign file of `key` to the trash dir, see [`trash`].
pub fn delete_campaign(key: &str) -> Result<PathBuf> {
    let dir =
        campaign_dir().ok_or_else(|| Report::msg("Could not determine campaign directory"))?;
    trash(&dir, key)
}

/// The dir inside a session or campaign dir that holds deleted files.
/// [`scan_dir`] lists files only, so the pickers never show it.
const TRASH_DIR: &str = ".deleted";

/// Move `{key}.json` in `dir` to the trash dir in `dir`. A name that is taken in the
/// trash dir gets a number: `{key}-1.json`, `{key}-2.json` and so on.
/// Returns the new path.
fn trash(dir: &Path, key: &str) -> Result<PathBuf> {
    let from = dir.join(format!("{key}.json"));
    let trash = dir.join(TRASH_DIR);
    std::fs::create_dir_all(&trash)
        .wrap_err_with(|| format!("Failed to create {}", trash.display()))?;
    let mut to = trash.join(format!("{key}.json"));
    let mut n = 0;
    while to.try_exists()? {
        n += 1;
        to = trash.join(format!("{key}-{n}.json"));
    }
    std::fs::rename(&from, &to)
        .wrap_err_with(|| format!("Failed to move {} to {}", from.display(), to.display()))?;
    Ok(to)
}

/// A session key for the code version in the working directory: `jj-{change}` for the
/// newest non-empty change at or before `@`, else `git-{commit}` for `HEAD`.
/// A jj change keeps its ID over rewrites, a git commit does not.
///
/// The first jj call snapshots the working copy, later calls skip the snapshot.
#[cfg(debug_assertions)]
pub fn dev_session_key() -> Option<String> {
    use std::process::Command;
    use std::sync::atomic::{AtomicBool, Ordering};

    static SNAPSHOT_TAKEN: AtomicBool = AtomicBool::new(false);

    fn run(command: &mut Command) -> Option<String> {
        let output = command.output().ok()?;
        let id = String::from_utf8(output.stdout).ok()?.trim().to_string();
        (output.status.success() && !id.is_empty()).then_some(id)
    }

    let mut jj = Command::new("jj");
    jj.args(["log", "--no-graph", "--color=never", "--limit=1"])
        .args(["-r", "heads(::@ ~ empty())", "-T", "change_id.short()"]);
    if SNAPSHOT_TAKEN.swap(true, Ordering::Relaxed) {
        jj.arg("--ignore-working-copy");
    }
    let key = run(&mut jj).map(|change| format!("jj-{change}")).or_else(|| {
        run(Command::new("git").args(["rev-parse", "--short=12", "HEAD"]))
            .map(|commit| format!("git-{commit}"))
    })?;
    is_valid_key(&key).then_some(key)
}

#[cfg(not(debug_assertions))]
pub fn dev_session_key() -> Option<String> {
    None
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
    let findings = scan_dir(&dir)?
        .into_iter()
        .map(|(key, is_json)| {
            let kind = if !is_json {
                SessionListItemKind::OtherFileExtension
            } else {
                match load_session(&key) {
                    Ok(s) => SessionListItemKind::Valid {
                        title: s.active_campaign().title().map(ToString::to_string),
                        kind: if key == ANON_KEY {
                            SessionKind::Anon
                        } else {
                            SessionKind::Standard
                        },
                    },
                    Err(err) => SessionListItemKind::Invalid {
                        error: err.to_string(),
                    },
                }
            };
            SessionListItem { key, kind }
        })
        .collect();
    Ok(findings)
}

/// The files in `dir`: the file stem, and whether the extension is `json`.
/// A missing dir is a fresh install, not an error.
fn scan_dir(dir: &Path) -> Result<Vec<(String, bool)>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err.into()),
    };

    let mut findings = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let Some(key) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if entry.file_type().is_ok_and(|ft| ft.is_file()) {
            let is_json = path.extension().is_some_and(|e| e == "json");
            findings.push((key.to_string(), is_json));
        }
    }
    Ok(findings)
}

/// Write the campaign as `{key}.json` in the campaign dir. An existing file is overwritten.
pub fn save_campaign(campaign: &Campaign, key: &str) -> Result<()> {
    let mut path =
        campaign_dir().ok_or_else(|| Report::msg("Could not determine campaign directory"))?;
    std::fs::create_dir_all(&path).wrap_err("Failed to create campaign directory")?;
    path.push(format!("{key}.json"));

    let json = serde_json::to_string_pretty(campaign).wrap_err("Failed to serialize campaign")?;

    std::fs::write(&path, json)
        .wrap_err_with(|| format!("Failed to write campaign to {}", path.display()))?;

    Ok(())
}

pub fn load_campaign(key: &str) -> Result<Campaign> {
    let mut path =
        campaign_dir().ok_or_else(|| Report::msg("Could not determine campaign directory"))?;
    path.push(format!("{key}.json"));

    let json = std::fs::read_to_string(&path)
        .wrap_err_with(|| format!("Failed to read campaign from {}", path.display()))?;

    let campaign: Campaign =
        serde_json::from_str(&json).wrap_err("Failed to deserialize campaign")?;
    Ok(campaign)
}

pub struct CampaignListItem {
    pub key: String,
    pub kind: CampaignListItemKind,
}

pub enum CampaignListItemKind {
    Valid { title: Option<String> },
    Invalid { error: String },
    OtherFileExtension,
}

pub fn find_campaigns() -> Result<Vec<CampaignListItem>> {
    let dir =
        campaign_dir().ok_or_else(|| Report::msg("Could not determine campaign directory"))?;
    let findings = scan_dir(&dir)?
        .into_iter()
        .map(|(key, is_json)| {
            let kind = if !is_json {
                CampaignListItemKind::OtherFileExtension
            } else {
                match load_campaign(&key) {
                    Ok(campaign) => CampaignListItemKind::Valid {
                        title: campaign.title().map(ToString::to_string),
                    },
                    Err(err) => CampaignListItemKind::Invalid {
                        error: err.to_string(),
                    },
                }
            };
            CampaignListItem { key, kind }
        })
        .collect();
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn trash_numbers_a_taken_name() {
        let dir = scratch("myte_tui_trash_test");
        for content in ["first", "second", "third"] {
            std::fs::write(dir.join("foo.json"), content).unwrap();
            trash(&dir, "foo").unwrap();
        }
        assert!(!dir.join("foo.json").exists());
        let read = |name: &str| std::fs::read_to_string(dir.join(TRASH_DIR).join(name)).unwrap();
        assert_eq!(read("foo.json"), "first");
        assert_eq!(read("foo-1.json"), "second");
        assert_eq!(read("foo-2.json"), "third");
        assert!(scan_dir(&dir).unwrap().is_empty());
    }

    #[test]
    fn trash_of_a_missing_file_fails() {
        let dir = scratch("myte_tui_trash_missing_test");
        assert!(trash(&dir, "foo").is_err());
    }
}
