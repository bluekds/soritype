use super::http::{Cancel, FileSpec, matches};
use anyhow::{Context, Result, ensure};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    os::windows::{fs::MetadataExt, io::AsRawHandle},
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::*;

#[derive(serde::Deserialize, Clone, Debug)]
pub struct Member {
    pub name: String,
    pub to: String,
    pub size: u64,
    pub sha: String,
}
#[derive(serde::Deserialize, Clone)]
pub struct Pack {
    pub file: FileSpec,
    pub members: Vec<Member>,
}
#[derive(serde::Deserialize, Default)]
pub struct Manifest {
    pub legacy: Vec<Pack>,
    pub driver_min: i32,
    pub sm_min: i32,
    pub sm_max: i32,
    pub models: Vec<Pack>,
    pub wheels: Vec<Pack>,
    pub core: Vec<Member>,
}
pub fn manifest() -> &'static Manifest {
    static M: std::sync::OnceLock<Manifest> = std::sync::OnceLock::new();
    M.get_or_init(|| {
        serde_json::from_str(include_str!("manifest.json")).expect("embedded manifest")
    })
}
pub fn regular(p: &Path) -> Result<()> {
    let m = p.symlink_metadata()?;
    ensure!(
        m.is_file() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        crate::text::invalid_file_path()
    );
    Ok(())
}
pub fn single_link(f: &File) -> Result<()> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    ensure!(
        unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut info) } != 0
            && info.nNumberOfLinks == 1
            && info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        crate::text::linked_partial_file_rejected()
    );
    Ok(())
}
pub fn directory(p: &Path) -> Result<()> {
    ensure!(p.is_absolute(), crate::text::absolute_path_required());
    // The directory containing the running executable is the trust boundary.
    // Installer paths outside that tree keep the conservative ancestor checks.
    static BASE: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    let root = BASE.get_or_init(|| std::env::current_exe().ok()?.parent().map(Path::to_owned));
    for q in p
        .ancestors()
        .take_while(|q| Some(*q) != root.as_deref())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        if q.as_os_str().is_empty() {
            continue;
        }
        if !q.try_exists()? {
            fs::create_dir(q)?;
        }
        let m = q.symlink_metadata()?;
        ensure!(
            m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
            crate::text::links_and_junctions_in_the_install()
        );
    }
    Ok(())
}
pub fn safe(name: &str) -> bool {
    name.is_ascii()
        && !name.bytes().any(|b| b.is_ascii_control())
        && name.strip_suffix('/').unwrap_or(name).split('/').all(|p| {
            let base = p.split('.').next().unwrap_or("").to_ascii_uppercase();
            !p.is_empty()
                && !p.ends_with([' ', '.'])
                && !p.contains(['\\', ':', '\0', '?', '*', '|', '<', '>', '"'])
                && !matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                && !(base.len() == 4
                    && (base.starts_with("COM") || base.starts_with("LPT"))
                    && base.as_bytes()[3].is_ascii_digit())
        })
}
pub fn verify(dir: &Path, members: &[Member]) -> bool {
    members
        .iter()
        .all(|m| safe(&m.to) && matches(&dir.join(&m.to), m.size, &m.sha))
}
// zip's name index can collapse duplicate central entries. Inspect raw records before extraction.
fn central(f: &mut File, start: u64, count: usize) -> Result<()> {
    ensure!(count <= 50000);
    f.seek(SeekFrom::Start(start))?;
    let mut seen = HashSet::new();
    loop {
        let mut h = [0u8; 46];
        f.read_exact(&mut h[..4])?;
        if &h[..4] != b"PK\x01\x02" {
            break;
        }
        f.read_exact(&mut h[4..])?;
        let word = |i| u16::from_le_bytes([h[i], h[i + 1]]);
        ensure!(
            word(28) <= 1024 && word(38) & 0x400 == 0,
            crate::text::reparse_point_or_long_path()
        );
        let mode = word(40) & 0xf000;
        ensure!(
            matches!(mode, 0 | 0x4000 | 0x8000),
            crate::text::link_rejected()
        );
        let mut name = vec![0; word(28) as usize];
        f.read_exact(&mut name)?;
        let n = std::str::from_utf8(&name)?;
        ensure!(
            safe(n) && seen.insert(n.trim_end_matches('/').to_ascii_lowercase()),
            crate::text::invalid_or_duplicate_path()
        );
        f.seek(SeekFrom::Current(word(30) as i64 + word(32) as i64))?;
    }
    ensure!(seen.len() == count, crate::text::duplicate_path());
    Ok(())
}
pub fn unpack(
    path: &Path,
    dir: &Path,
    pack: &Pack,
    wheel: bool,
    private: bool,
    cancel: &Cancel,
) -> Result<()> {
    regular(path)?;
    directory(dir)?;
    unpack_file(File::open(path)?, dir, pack, wheel, private, cancel)
}
pub(crate) fn unpack_file(
    file: File,
    dir: &Path,
    pack: &Pack,
    wheel: bool,
    private: bool,
    cancel: &Cancel,
) -> Result<()> {
    let mut header = file.try_clone()?;
    let mut z = zip::ZipArchive::new(file)?;
    central(&mut header, z.central_directory_start(), z.len())?;
    let mut sum = 0u64;
    for i in 0..z.len() {
        cancel.check()?;
        let mut entry = z.by_index(i)?;
        let name = entry.name().to_owned();
        ensure!(
            safe(&name) && !entry.is_symlink(),
            crate::text::invalid_path()
        );
        sum = sum
            .checked_add(entry.size())
            .context(crate::text::invalid_archive_size())?;
        ensure!(
            sum <= 3 << 30,
            crate::text::archive_exceeds_extraction_limit()
        );
        if entry.is_dir() {
            ensure!(wheel || name == format!("{}/", pack.file.id));
            continue;
        }
        let Some(m) = pack.members.iter().find(|m| m.name == name) else {
            ensure!(wheel, crate::text::unsupported_model_file());
            continue;
        };
        ensure!(
            safe(&m.to)
                && if private {
                    entry.size() <= 1 << 30
                } else {
                    entry.size() == m.size
                },
            crate::text::invalid_entry_size()
        );
        let out = dir.join(&m.to);
        directory(out.parent().unwrap())?;
        if wheel && matches(&out, m.size, &m.sha) {
            continue;
        }
        let mut file = File::create_new(&out)?;
        let mut left = entry.size();
        let mut buf = vec![0; 65536];
        loop {
            cancel.check()?;
            let n = entry.read(&mut buf)?;
            if n == 0 {
                break;
            }
            left = left
                .checked_sub(n as u64)
                .context(crate::text::archive_too_large())?;
            file.write_all(&buf[..n])?;
        }
        ensure!(left == 0);
        file.sync_all()?;
    }
    if private {
        for f in [
            "encoder.onnx",
            "decoder.onnx",
            "mel_filters.npy",
            "vocab.json",
        ] {
            let p = dir.join(f);
            regular(&p)?;
            ensure!(p.metadata()?.len() > 0);
        }
    } else {
        ensure!(verify(dir, &pack.members), super::models::Failure::Hash);
    }
    Ok(())
}
pub struct Stage(pub PathBuf);
impl Stage {
    pub fn new(dir: &Path) -> Result<Self> {
        directory(dir)?;
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let unique = dir.join(format!(
            ".staging-{}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&unique)?;
        Ok(Self(unique))
    }
    pub fn publish(&self, source: &Path, dest: &Path) -> Result<()> {
        let old = dest.with_file_name(format!(
            "{}.previous-{}",
            dest.file_name().unwrap().to_string_lossy(),
            self.0.file_name().unwrap().to_string_lossy()
        ));
        let had = dest.try_exists()?;
        if had {
            directory(dest)?;
            fs::rename(dest, &old)?;
        }
        if let Err(e) = fs::rename(source, dest) {
            if had {
                fs::rename(&old, dest).context(crate::text::cannot_restore_previous_folder())?;
            }
            return Err(e.into());
        }
        if had {
            let _ = fs::remove_dir_all(old);
        }
        Ok(())
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Only reclaim stages from a demonstrably dead owner. Keep an interrupted backup
/// when the destination vanished between the two renames.
pub fn recover(dir: &Path, names: &[&str]) -> Result<()> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, GetLastError},
        System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    if !dir.try_exists()? {
        return Ok(());
    }
    directory(dir)?;
    for e in dir.read_dir()?.flatten() {
        let n = e.file_name();
        let Some(n) = n.to_str() else { continue };
        let (dest, suffix) = match n.split_once(".previous-") {
            Some((d, s)) if names.contains(&d) => (Some(dir.join(d)), s),
            None => (None, n),
            _ => continue,
        };
        let Some(rest) = suffix.strip_prefix(".staging-") else {
            continue;
        };
        let fields: Vec<_> = rest.split('-').collect();
        if !(2..=3).contains(&fields.len()) || fields.iter().any(|v| v.parse::<u64>().is_err()) {
            continue;
        }
        let Ok(pid) = fields[0].parse::<u32>() else {
            continue;
        };
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if !process.is_null() {
                CloseHandle(process);
                continue;
            }
            if GetLastError() != ERROR_INVALID_PARAMETER {
                continue;
            }
        }
        let p = e.path();
        if !e.file_type()?.is_dir() || directory(&p).is_err() {
            continue;
        }
        if let Some(d) = dest
            && !d.try_exists()?
        {
            fs::rename(p, d)?;
        } else {
            let _ = fs::remove_dir_all(p);
        }
    }
    Ok(())
}

pub(crate) fn reserve_space(dir: &Path, bytes: u64) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<_> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    // SAFETY: nul-terminated path and a writable count for caller-available bytes.
    if unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    if free < bytes {
        return Err(std::io::Error::from_raw_os_error(112)).with_context(|| {
            crate::text::mib_required_mib_available(bytes.div_ceil(1 << 20), free >> 20)
        });
    }
    Ok(())
}
#[test]
fn insufficient_disk_is_classified_before_writing() {
    let error = reserve_space(&std::env::temp_dir(), u64::MAX).unwrap_err();
    assert_eq!(super::models::classify(&error, 6).0, 9);
}
