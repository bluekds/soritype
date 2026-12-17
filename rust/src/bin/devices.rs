use anyhow::Result;
use soritype::{audio::PortAudio, runtime};
fn main() -> Result<()> {
    runtime::secure_search()?;
    let pa = PortAudio::load(std::path::Path::new(
        &std::env::args_os().nth(1).expect("runtime"),
    ))?;
    let list = pa.devices();
    println!(
        "devices={} inputs={} default={}",
        list.len(),
        list.iter().filter(|d| d.inputs > 0).count(),
        pa.default_index()
    );
    Ok(())
}
