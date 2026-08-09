use myte_core::campaign::Campaign;
use ts_rs::TS;

#[test]
fn export_bindings() {
    Campaign::export_all(&ts_rs::Config::from_env()).unwrap();
}
