use myte_dm::acting::CharacterAction;
use myte_dm::event_stream::{PromptOutputDto, StreamEventDto};
use myte_dm::transcript::Transcript;
use ts_rs::TS;

#[test]
fn export_bindings() {
    let cfg = ts_rs::Config::from_env();
    Transcript::export_all(&cfg).unwrap();
    StreamEventDto::export_all(&cfg).unwrap();
    PromptOutputDto::export_all(&cfg).unwrap();
    CharacterAction::export_all(&cfg).unwrap();
}
