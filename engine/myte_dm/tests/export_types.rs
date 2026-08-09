use myte_dm::event_stream::{PromptOutputDto, StreamEventDto};
use myte_dm::transcript::Exchange;
use ts_rs::TS;

#[test]
fn export_bindings() {
    Exchange::export_all(&ts_rs::Config::from_env()).unwrap();
    StreamEventDto::export_all(&ts_rs::Config::from_env()).unwrap();
    PromptOutputDto::export_all(&ts_rs::Config::from_env()).unwrap();
}
