use myte_dm::config::Config;
use myte_dm::engine::EnginePromptEvent;
use myte_dm::message::Message;
use myte_dm::prompt::PromptInput;
use ts_rs::TS;

#[test]
fn export_bindings() {
    let cfg = ts_rs::Config::from_env();
    Config::export_all(&cfg).unwrap();
    Message::export_all(&cfg).unwrap();
    PromptInput::export_all(&cfg).unwrap();
    EnginePromptEvent::export_all(&cfg).unwrap();
}
