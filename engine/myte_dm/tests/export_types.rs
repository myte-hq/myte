use myte_dm::config::Config;
use myte_dm::harness::HarnessPromptEvent;
use myte_dm::message::Message;
use myte_dm::prompt::PromptMode;
use myte_dm::usage::TokenUsage;
use ts_rs::TS;

// Writes generated bindings into shared/. Ignored so that plain `cargo test`
// does not rewrite shared/. Run via `bun run typegen`.
#[test]
#[ignore = "typegen only: run via `bun run typegen`"]
fn export_bindings() {
    let cfg = ts_rs::Config::from_env();
    Config::export_all(&cfg).unwrap();
    Message::export_all(&cfg).unwrap();
    PromptMode::export_all(&cfg).unwrap();
    HarnessPromptEvent::export_all(&cfg).unwrap();
    TokenUsage::export_all(&cfg).unwrap();
}
