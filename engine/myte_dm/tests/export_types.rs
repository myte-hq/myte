use myte_dm::transcript::Exchange;
use ts_rs::TS;

#[test]
fn export_bindings() {
    Exchange::export_all(&ts_rs::Config::from_env()).unwrap();
}
