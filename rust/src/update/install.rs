use super::{
    archive::{directory, regular},
    http::{self, Cancel, Http, Progress},
    release::Release,
};
use anyhow::{Context, Result, ensure};
use std::{fs, os::windows::process::CommandExt, path::Path, process::Command};
pub fn clean(folder: &Path) {
    if !folder.exists() || directory(folder).is_err() {
        return;
    }
    if let Ok(entries) = folder.read_dir() {
        for e in entries.flatten() {
            if e.file_name()
                .to_string_lossy()
                .starts_with("soritype-update-")
                && regular(&e.path()).is_ok()
            {
                let _ = fs::remove_file(e.path());
            }
        }
    }
}
pub fn installed(base: &Path) -> bool {
    let marker = base.join("soritype.install");
    regular(&marker).is_ok()
        && regular(&base.join("soritype.exe")).is_ok()
        && crate::ui::startup::installed(base)
}
pub fn launch(exe: &Path) -> Result<()> {
    ensure!(exe.is_absolute());
    regular(exe)?;
    let mut cmd = Command::new(exe);
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .args(["/SILENT", "/SP-", "/NOCANCEL", "/relaunch=1"]);
    cmd.creation_flags(0x01000208)
        .spawn()
        .or_else(|_| cmd.creation_flags(0x208).spawn())
        .context("설치기를 시작하지 못했습니다")?;
    Ok(())
}
pub fn apply(
    folder: &Path,
    info: &Release,
    cancel: Cancel,
    progress: &mut Progress<'_>,
    check: impl FnOnce() -> bool,
    start: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    http::run(async {
        apply_with(
            &Http::new(60, cancel)?,
            folder,
            info,
            progress,
            check,
            start,
        )
        .await
    })
}
pub async fn apply_with(
    net: &Http,
    folder: &Path,
    info: &Release,
    progress: &mut Progress<'_>,
    check: impl FnOnce() -> bool,
    start: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    clean(folder);
    let exe = net
        .fetch(&info.file, folder, None, true, progress)
        .await
        .context("받지 못했습니다")?;
    net.cancel.check()?;
    ensure!(
        check(),
        "설치된 soritype을 찾지 못했습니다. 설치 파일로 직접 업데이트하세요"
    );
    start(&exe)
}
