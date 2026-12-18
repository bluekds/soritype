//! Startup hints only. Downloads and staging always use fresh SHA-256.
use super::{
    archive::{self, Member},
    http,
};
use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    os::windows::{fs::MetadataExt, io::AsRawHandle},
    path::Path,
};
use windows_sys::Win32::Storage::FileSystem::*;

pub fn revision() -> String {
    Sha256::digest(include_bytes!("manifest.json"))
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn identity(path: &Path) -> Result<String> {
    archive::regular(path)?;
    let file = fs::File::open(path)?;
    let mut id = FILE_ID_INFO::default();
    ensure!(
        unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileIdInfo,
                (&mut id as *mut FILE_ID_INFO).cast(),
                std::mem::size_of_val(&id) as u32,
            )
        } != 0
    );
    let meta = file.metadata()?;
    Ok(format!(
        "{}:{:?}:{}:{}",
        id.VolumeSerialNumber,
        id.FileId.Identifier,
        meta.len(),
        meta.last_write_time()
    ))
}
#[derive(serde::Serialize, serde::Deserialize, Default)]
pub struct Cache {
    #[serde(default)]
    driver: Option<(String, super::gpu::Driver)>,
    #[serde(skip)]
    dirty: bool,
    hashes: BTreeMap<String, String>,
    tests: BTreeSet<String>,
}
impl Cache {
    pub fn load(root: &Path) -> Self {
        let path = root.join("verified.json");
        archive::regular(&path)
            .ok()
            .and_then(|_| fs::read(path).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, root: &Path) -> Result<()> {
        if !self.dirty && archive::regular(&root.join("verified.json")).is_ok() {
            return Ok(());
        }
        let stage = archive::Stage::new(root)?;
        let temp = stage.0.join("verified.json");
        fs::write(&temp, serde_json::to_vec(self)?)?;
        fs::rename(temp, root.join("verified.json"))?;
        Ok(())
    }
    pub fn driver(&mut self) -> super::gpu::Driver {
        self.lookup_driver(driver_key(), super::gpu::available)
    }
    fn lookup_driver(
        &mut self,
        key: Option<String>,
        probe: impl FnOnce() -> super::gpu::Driver,
    ) -> super::gpu::Driver {
        if let Some((old, d)) = &self.driver
            && Some(old) == key.as_ref()
            && d.check().is_ok()
        {
            return d.clone();
        }
        let driver = probe();
        if let Some(k) = key
            && driver.check().is_ok()
        {
            self.driver = Some((k, driver.clone()));
            self.dirty = true;
        } else if self.driver.take().is_some() {
            self.dirty = true;
        }
        driver
    }
    pub fn matches(&mut self, path: &Path, m: &Member) -> bool {
        if !path.metadata().is_ok_and(|v| v.len() == m.size) {
            return false;
        }
        let Ok(key) = identity(path) else {
            return http::matches(path, m.size, &m.sha);
        };
        if let Some(hash) = self.hashes.get(&key) {
            return hash == &m.sha;
        }
        let Ok(hash) = http::hash(path) else {
            return false;
        };
        let ok = hash == m.sha;
        self.dirty = true;
        self.hashes.insert(key, hash);
        ok
    }
    pub fn verify(&mut self, dir: &Path, members: &[Member]) -> bool {
        members.iter().all(|m| self.matches(&dir.join(&m.to), m))
    }
    pub fn tested(
        &mut self,
        rt: &Path,
        models: &Path,
        dev: crate::runtime::Device,
        driver: u64,
        run: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let key = (|| -> Result<String> {
            let mut files = BTreeMap::new();
            for folder in [rt.to_owned(), models.join(dev.folder())] {
                for e in folder.read_dir()? {
                    let path = e?.path();
                    if path.is_file() {
                        files.insert(path.clone(), identity(&path)?);
                    }
                }
            }
            Ok(format!(
                "{}:{}:{files:?}:{}",
                revision(),
                driver,
                identity(&models.join("silero_vad.onnx"))?
            ))
        })();
        if let Ok(k) = &key
            && self.tests.contains(k)
        {
            return Ok(());
        }
        run()?;
        if let Ok(k) = key {
            self.dirty = true;
            self.tests.insert(k);
        }
        Ok(())
    }
}

fn driver_key() -> Option<String> {
    use windows_sys::Win32::{Graphics::Gdi::*, System::SystemInformation::GetSystemDirectoryW};
    if std::env::var_os("CUDA_VISIBLE_DEVICES").is_some()
        || std::env::var_os("CUDA_DEVICE_ORDER").is_some()
    {
        return None;
    }
    let mut buf = [0u16; 1024];
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    let dll = std::path::PathBuf::from(String::from_utf16(&buf[..n]).ok()?).join("nvcuda.dll");
    let mut key = identity(&dll).ok()?;
    for i in 0.. {
        let mut d = DISPLAY_DEVICEW {
            cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        if unsafe { EnumDisplayDevicesW(std::ptr::null(), i, &mut d, 0) } == 0 {
            if i == 0 {
                return None;
            }
            break;
        }
        key.push_str(&format!("{:?}:{}", d.DeviceID, d.StateFlags));
    }
    Some(
        Sha256::digest(key.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
    )
}
#[test]
fn driver_change() {
    let mut c = Cache::default();
    let good = || super::gpu::Driver {
        version: 13000,
        sm: 89,
        build: 1,
    };
    c.lookup_driver(Some("a".into()), good);
    assert_eq!(
        c.lookup_driver(Some("a".into()), || panic!("cache miss"))
            .build,
        1
    );
    assert_eq!(c.lookup_driver(Some("b".into()), Default::default).build, 0);
    assert_eq!(c.lookup_driver(Some("b".into()), good).build, 1);
}
