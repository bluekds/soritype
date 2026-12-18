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
        let stage = archive::Stage::new(root)?;
        let temp = stage.0.join("verified.json");
        fs::write(&temp, serde_json::to_vec(self)?)?;
        fs::rename(temp, root.join("verified.json"))?;
        Ok(())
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
            self.tests.insert(k);
        }
        Ok(())
    }
}
