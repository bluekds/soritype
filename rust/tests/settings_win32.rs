#![cfg(feature = "measure")]
#[test]
#[ignore = "Hidden windows, isolated PID-scoped named objects and temporary tray registration"]
fn hidden() -> anyhow::Result<()> {
    soritype::ui::diagnostics::verify()
}
