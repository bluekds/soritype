use super::*;
use windows_sys::Win32::System::Registry::*;
pub trait Registry {
    fn read(&self) -> Result<Option<String>>;
    fn write(&self, value: Option<&str>) -> Result<()>;
}
pub struct Run;
const PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub fn installed(base: &Path) -> bool {
    let Ok(Some(dir)) = read_value(
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{6C1E2B7A-4F0D-4C8E-9B3A-50524F494E54}_is1",
        "InstallLocation",
    ) else {
        return false;
    };
    fn identity(p: &Path) -> Option<(u64, [u8; 16])> {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::*;
        let file = std::fs::File::options()
            .read(true)
            .access_mode(0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(p)
            .ok()?;
        let mut id = FILE_ID_INFO::default();
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileIdInfo,
                (&mut id as *mut FILE_ID_INFO).cast(),
                size_of::<FILE_ID_INFO>() as _,
            )
        };
        (ok != 0).then_some((id.VolumeSerialNumber, id.FileId.Identifier))
    }
    identity(base).is_some_and(|id| Some(id) == identity(Path::new(&dir)))
}
fn read_value(path: &str, name: &str) -> Result<Option<String>> {
    unsafe {
        let mut data = vec![0u16; 32768];
        let mut len = (data.len() * 2) as u32;
        let code = RegGetValueW(
            HKEY_CURRENT_USER,
            wide(path).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut len,
        );
        if code == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        ensure!(code == 0, crate::text::cannot_read_run_key(code));
        let text = String::from_utf16(&data[..len as usize / 2])?;
        Ok(Some(text.trim_end_matches('\0').to_owned()))
    }
}
impl Registry for Run {
    fn read(&self) -> Result<Option<String>> {
        read_value(PATH, "soritype")
    }
    fn write(&self, value: Option<&str>) -> Result<()> {
        unsafe {
            let mut key = null_mut();
            let rc = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                wide(PATH).as_ptr(),
                0,
                null(),
                0,
                KEY_SET_VALUE,
                null(),
                &mut key,
                null_mut(),
            );
            ensure!(rc == 0, crate::text::cannot_open_run_key(rc));
            let name = wide("soritype");
            let rc = if let Some(s) = value {
                let v = wide(s);
                RegSetValueExW(
                    key,
                    name.as_ptr(),
                    0,
                    REG_SZ,
                    v.as_ptr().cast(),
                    (v.len() * 2) as u32,
                )
            } else {
                RegDeleteValueW(key, name.as_ptr())
            };
            RegCloseKey(key);
            ensure!(rc == 0, crate::text::cannot_write_run_key(rc));
            Ok(())
        }
    }
}
pub fn startup(reg: &impl Registry, exe: &str, set: Option<bool>) -> Result<bool> {
    let current = reg.read()?;
    let cmd = format!("\"{exe}\"");
    let ours = current.as_ref().is_some_and(|c| {
        let line = c.trim().to_lowercase();
        let path = exe.to_lowercase();
        line == path
            || [cmd.to_lowercase(), path].iter().any(|v| {
                (v.starts_with('"') || !v.contains([' ', '\t']))
                    && line
                        .strip_prefix(v)
                        .is_some_and(|tail| tail.is_empty() || tail.starts_with([' ', '\t']))
            })
    });
    if let Some(on) = set
        && ours != on
    {
        ensure!(
            ours || current.is_none(),
            crate::text::startup_entry_belongs_to_another_app()
        );
        reg.write(on.then_some(cmd.as_str()))?;
        return startup(reg, exe, None);
    }
    Ok(ours)
}
pub fn autostart(set: Option<bool>) -> Result<bool> {
    let exe = std::env::current_exe()?;
    startup(
        &Run,
        exe.to_str().context(crate::text::invalid_app_path())?,
        set,
    )
}
