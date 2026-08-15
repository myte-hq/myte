use myte_dm::acting::CharacterAction;
use myte_dm::config::Config;
use myte_dm::prompt::{PromptEvent, PromptInput};
use myte_dm::transcript::Transcript;
use ts_rs::TS;

#[test]
fn export_bindings() {
    let cfg = ts_rs::Config::from_env();
    Config::export_all(&cfg).unwrap();
    Transcript::export_all(&cfg).unwrap();
    PromptInput::export_all(&cfg).unwrap();
    PromptEvent::export_all(&cfg).unwrap();
    CharacterAction::export_all(&cfg).unwrap();
}
