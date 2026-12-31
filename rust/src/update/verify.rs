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
// A single handoff from local import to activation. Model paths change on
// publication, so compare names and file identities relative to the pack.
#[derive(PartialEq)]
pub(crate) struct ImportCheck {
    device: crate::runtime::Device,
    files: BTreeMap<std::path::PathBuf, String>,
    driver: Option<String>,
}
impl ImportCheck {
    pub(crate) fn snapshot(
        base: &Path,
        models: &Path,
        device: crate::runtime::Device,
    ) -> Result<Self> {
        let gpu = device == crate::runtime::Device::Cuda;
        let rt = if gpu {
            super::gpu::target(base)
        } else {
            base.join("runtime")
        };
        let mut files = BTreeMap::new();
        for (key, folder) in [("runtime", rt), ("pack", models.join(device.folder()))] {
            ensure!(folder.is_dir());
            archive::directory(&folder)?;
            for entry in folder.read_dir()? {
                let entry = entry?;
                if entry.path().is_file() {
                    files.insert(
                        Path::new(key).join(entry.file_name()),
                        identity(&entry.path())?,
                    );
                }
            }
        }
        files.insert("vad".into(), identity(&models.join("silero_vad.onnx"))?);
        files.insert("exe".into(), identity(&std::env::current_exe()?)?);
        let driver = if gpu {
            Some(driver_key().ok_or_else(|| anyhow::anyhow!("driver fingerprint"))?)
        } else {
            None
        };
        Ok(Self {
            device,
            files,
            driver,
        })
    }
    pub(crate) fn matches(
        &self,
        base: &Path,
        models: &Path,
        device: crate::runtime::Device,
    ) -> bool {
        self.device == device && Self::snapshot(base, models, device).is_ok_and(|now| now == *self)
    }
}
#[test]
fn import_check_survives_rename_but_not_replacement() -> Result<()> {
    use crate::runtime::Device;
    let tmp = archive::Stage::new(&std::env::temp_dir())?;
    let base = &tmp.0;
    let stage = base.join("stage");
    let dest = base.join("m1");
    fs::create_dir_all(stage.join("int8"))?;
    fs::create_dir(base.join("runtime"))?;
    fs::write(stage.join("int8/encoder.onnx"), "x")?;
    fs::write(stage.join("silero_vad.onnx"), "vad")?;
    let check = ImportCheck::snapshot(base, &stage, Device::Cpu)?;
    fs::rename(stage, &dest)?;
    assert!(check.matches(base, &dest, Device::Cpu));
    assert!(!check.matches(base, &dest, Device::Cuda));
    fs::write(dest.join("int8/encoder.onnx"), "changed")?;
    assert!(!check.matches(base, &dest, Device::Cpu));
    let check = ImportCheck::snapshot(base, &dest, Device::Cpu)?;
    fs::write(base.join("runtime/engine.dll"), "changed")?;
    assert!(!check.matches(base, &dest, Device::Cpu));
    Ok(())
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
pub(crate) fn cached_gpu(dir: &Path, manifest: &archive::Manifest) -> bool {
    let root = dir.parent().unwrap();
    let mut cache = Cache::load(root);
    let ready = cache.gpu_ready(dir, manifest);
    if cache.dirty {
        let _ = cache.save(root);
    }
    ready
}

impl Cache {
    pub(crate) fn gpu_ready(&mut self, dir: &Path, manifest: &archive::Manifest) -> bool {
        self.verify(dir, &manifest.core)
            && manifest.wheels.iter().all(|p| self.verify(dir, &p.members))
    }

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
    pub(crate) fn known(&self, path: &Path, sha: &str) -> bool {
        identity(path).is_ok_and(|key| self.hashes.get(&key).is_some_and(|hash| hash == sha))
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
    // Unlike the normal identity cache, an installer result must survive
    // copying files across volumes. Only compare bytes from the tested inputs.
    fn proof(&mut self, rt: &Path, models: &Path, dev: crate::runtime::Device) -> Result<String> {
        let mut hashes = BTreeMap::new();
        let mut files = vec![std::env::current_exe()?, models.join("silero_vad.onnx")];
        for e in rt.read_dir()? {
            let p = e?.path();
            if p.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
            {
                files.push(p);
            }
        }
        for name in [
            "encoder.onnx",
            "decoder.onnx",
            "mel_filters.npy",
            "vocab.json",
        ] {
            files.push(models.join(dev.folder()).join(name));
        }
        for p in files {
            let id = identity(&p)?;
            let hash = if let Some(h) = self.hashes.get(&id) {
                h.clone()
            } else {
                let h = http::hash(&p)?;
                self.hashes.insert(id, h.clone());
                self.dirty = true;
                h
            };
            ensure!(
                hashes
                    .insert(p.file_name().unwrap().to_owned(), hash)
                    .is_none()
            );
        }
        let driver = if dev == crate::runtime::Device::Cuda {
            driver_key().ok_or_else(|| anyhow::anyhow!("driver fingerprint"))?
        } else {
            String::new()
        };
        Ok(
            Sha256::digest(format!("{}:{dev:?}:{driver}:{hashes:?}", revision()))
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
        )
    }
    pub fn installer_proof(
        rt: &Path,
        models: &Path,
        dev: crate::runtime::Device,
    ) -> Result<String> {
        Self::default().proof(rt, models, dev)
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
                "{}:{}:{files:?}:{}:{:?}:{}",
                revision(),
                driver,
                identity(&models.join("silero_vad.onnx"))?,
                if driver != 0 { driver_key() } else { None },
                identity(&std::env::current_exe()?)?
            ))
        })();
        if let Ok(k) = &key
            && self.tests.contains(k)
        {
            return Ok(());
        }
        let receipt = rt.join("self-test.sha256");
        let accepted = archive::regular(&receipt).is_ok()
            && receipt.metadata().is_ok_and(|m| m.len() == 64)
            && fs::read_to_string(&receipt)
                .is_ok_and(|saved| self.proof(rt, models, dev).is_ok_and(|h| h == saved));
        if !accepted {
            run()?;
        }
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

#[test]
fn transferred_proof_is_bound_to_content() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("sori-receipt-{}", std::process::id()));
    let rt = dir.join("runtime");
    let dev = crate::runtime::Device::Cpu;
    let model = dir.join(dev.folder());
    fs::create_dir_all(&model)?;
    fs::create_dir_all(&rt)?;
    for name in [
        "encoder.onnx",
        "decoder.onnx",
        "mel_filters.npy",
        "vocab.json",
    ] {
        fs::write(model.join(name), b"one")?;
    }
    fs::write(dir.join("silero_vad.onnx"), b"vad")?;
    fs::write(rt.join("a.dll"), b"dll")?;
    fs::write(
        rt.join("self-test.sha256"),
        Cache::installer_proof(&rt, &dir, dev)?,
    )?;
    Cache::default().tested(&rt, &dir, dev, 0, || panic!("repeat"))?;
    fs::write(rt.join("a.dll"), b"new")?;
    assert!(
        Cache::default()
            .tested(&rt, &dir, dev, 0, || anyhow::bail!("must retest"))
            .is_err()
    );
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn custom_gpu_cache_tracks_replacements() -> Result<()> {
    let root = std::env::temp_dir().join(format!("sori-custom-{}", std::process::id()));
    let dir = super::gpu::target(&root);
    fs::create_dir_all(&dir)?;
    let dll = dir.join("core.dll");
    fs::write(&dll, b"old")?;
    let mut manifest = archive::Manifest::default();
    manifest.core.push(Member {
        name: "core.dll".into(),
        to: "core.dll".into(),
        size: 3,
        sha: http::hash(&dll)?,
    });
    assert!(cached_gpu(&dir, &manifest));
    let mut cache = Cache::load(dir.parent().unwrap());
    assert!(cache.gpu_ready(&dir, &manifest));
    assert!(!cache.dirty, "second start rehashed the DLL");
    fs::rename(&dll, dir.join("previous.dll"))?;
    fs::write(&dll, b"new")?;
    assert!(!cached_gpu(&dir, &manifest));
    fs::remove_dir_all(root)?;
    Ok(())
}
