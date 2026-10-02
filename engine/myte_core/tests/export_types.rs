use myte_core::campaign::Campaign;
use ts_rs::TS;

// Writes generated bindings into shared/. Ignored so that plain `cargo test`
// does not rewrite shared/. Run via `bun run typegen`.
#[test]
#[ignore = "typegen only: run via `bun run typegen`"]
fn export_bindings() {
    Campaign::export_all(&ts_rs::Config::from_env()).unwrap();
}
