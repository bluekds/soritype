//! Real download from the original distributors. Needs about 3 GB of free space.
use soritype::update::{http::Cancel, translator};
use std::{path::PathBuf, time::Instant};

#[test]
#[ignore = "downloads 1.4 GB; set SORITYPE_TRANSLATOR_DOWNLOAD to an empty absolute folder"]
fn cancel_resume_install() -> anyhow::Result<()> {
    let base = PathBuf::from(std::env::var_os("SORITYPE_TRANSLATOR_DOWNLOAD").unwrap());
    let root = base.join("translator");
    let cancel = Cancel::default();
    let token = cancel.clone();
    let stopped = translator::install(&root, &cancel, false, |n| {
        if n >= 20 {
            token.stop()
        }
    });
    assert!(stopped.is_err() && !translator::ready(&root));
    let start = Instant::now();
    let mut first = None;
    translator::install(&root, &Cancel::default(), false, |n| {
        first.get_or_insert(n);
    })?;
    println!(
        "resumed at {first:?}%, {:.0} s",
        start.elapsed().as_secs_f64()
    );
    assert!(translator::ready(&root));
    let left: Vec<_> = root
        .join("cache")
        .read_dir()?
        .map(|e| e.unwrap().file_name())
        .collect();
    println!("cache {left:?}");
    Ok(())
}
