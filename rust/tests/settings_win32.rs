#![cfg(feature = "measure")]
#[test]
#[ignore = "Hidden windows, isolated PID-scoped named objects and temporary tray registration"]
fn hidden() -> anyhow::Result<()> {
    let out = soritype::ui::diagnostics::capture_dir();
    let mut files = vec!["overlay.bmp".to_string(), "languages.bmp".to_string()];
    files.extend(
        [
            "add-folder.bmp",
            "add-zip.bmp",
            "model-folder.bmp",
            "model-selected.bmp",
            "model-download.bmp",
            "model-progress.bmp",
            "model-failed.bmp",
            "add-hub.bmp",
            "add-login.bmp",
        ]
        .map(String::from),
    );
    for dpi in [96, 120, 144, 192] {
        for state in ["task", "mic", "mic-bottom", "error"] {
            files.push(format!("{state}-{dpi}.bmp"));
        }
        for i in 0..5 {
            files.push(format!("settings-{dpi}-{i}.bmp"));
        }
    }
    for i in 0..5 {
        files.push(format!("contrast-{i}.bmp"));
    }
    for dpi in [96, 192, 120] {
        files.push(format!("move-{dpi}.bmp"));
    }
    files.extend(
        [
            "model-1080p-150.bmp",
            "model-768p-150.bmp",
            "model-768p-150-bottom.bmp",
        ]
        .map(String::from),
    );
    for file in &files {
        let path = out.join(file);
        if path.is_file() {
            std::fs::remove_file(path)?;
        }
    }
    soritype::ui::diagnostics::verify()?;
    for file in files {
        assert!(
            out.join("en").join(&file).is_file(),
            "missing English {file}"
        );
        assert!(out.join(&file).is_file(), "missing {file}");
    }
    Ok(())
}
