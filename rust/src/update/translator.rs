use super::{
    archive::*,
    http::{self, Cancel, FileSpec, Http},
    verify::Cache,
};
use crate::translate::{DIR, ENGINE, Place, Translator};
use anyhow::{Result, ensure};
use std::{fs, path::Path};

/// Windows searches System32 before PATH, and an old copy there can crash the server.
const VC: [&str; 3] = ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"];
#[derive(serde::Deserialize)]
struct Packages {
    translator: Package,
}
#[derive(serde::Deserialize)]
pub struct Package {
    // The ARM64 server only has the CPU: Adreno gave garbage through Vulkan.
    #[cfg_attr(target_arch = "aarch64", serde(rename = "server_arm64"))]
    pub server: Pack,
    pub files: Vec<FileSpec>,
}
pub fn package() -> Package {
    serde_json::from_str::<Packages>(include_str!("manifest.json"))
        .unwrap()
        .translator
}
impl Package {
    pub fn bytes(&self) -> u64 {
        self.server.file.size + self.files.iter().map(|f| f.size).sum::<u64>()
    }
    /// Whether the server and the model are complete.
    fn verify(&self, root: &Path) -> Result<[bool; 2]> {
        let mut cache = Cache::load(root);
        let server = cache.verify(&root.join(ENGINE), &self.server.members) && has_vc(root);
        let model = self.files.iter().all(|f| {
            cache.matches(
                &root.join(DIR).join(&f.id),
                &Member {
                    name: f.id.clone(),
                    to: f.id.clone(),
                    size: f.size,
                    sha: f.sha.clone(),
                },
            )
        });
        cache.save(root)?;
        Ok([server, model])
    }
    pub async fn download(
        &self,
        root: &Path,
        http: &Http,
        cancel: &Cancel,
        [server_ok, model_ok]: [bool; 2],
        mut progress: impl FnMut(u64),
    ) -> Result<()> {
        directory(root)?;
        recover(root, &[ENGINE, DIR])?;
        let cache = root.join("cache");
        directory(&cache)?;
        let zip = &self.server.file;
        let total = self.bytes();
        let mut space = 0;
        if !server_ok {
            space += zip.left(&cache) + self.server.members.iter().map(|m| m.size).sum::<u64>();
        }
        if !model_ok {
            space += self.files.iter().map(|f| f.left(&cache)).sum::<u64>();
        }
        reserve_space(root, space)?;
        let stage = Stage::new(root)?;
        if !server_ok {
            let path = http
                .fetch(zip, &cache, None, false, &mut |_, n, _, _| {
                    progress(n * 100 / total)
                })
                .await?;
            let server = stage.0.join(ENGINE);
            unpack(&path, &server, &self.server, true, false, cancel)?;
            for name in VC {
                let dll = root.with_file_name("runtime").join(name);
                if dll.is_file() {
                    fs::copy(dll, server.join(name))?;
                }
            }
            stage.publish(&server, &root.join(ENGINE))?;
            fs::remove_file(path)?;
        }
        if model_ok {
            return Ok(());
        }
        let model = stage.0.join(DIR);
        directory(&model)?;
        let mut done = zip.size;
        let mut files = vec![];
        for f in &self.files {
            let p = http
                .fetch(f, &cache, None, false, &mut |_, n, _, _| {
                    progress((done + n) * 100 / total)
                })
                .await?;
            done += f.size;
            files.push((p, model.join(&f.id)));
        }
        cancel.check()?;
        for (from, to) in &files {
            fs::rename(from, to)?
        }
        stage.publish(&model, &root.join(DIR)).inspect_err(|_| {
            // Keep the 1.3 GB for the next attempt.
            for (from, to) in &files {
                let _ = fs::rename(to, from);
            }
        })
    }
}
fn has_vc(root: &Path) -> bool {
    let runtime = root.with_file_name("runtime");
    VC.iter()
        .all(|name| root.join(ENGINE).join(name).is_file() || !runtime.join(name).is_file())
}
/// Files from a finished or interrupted download.
pub fn leftovers(root: &Path) -> bool {
    root.join(ENGINE).exists()
        || root.join(DIR).exists()
        || root
            .join("cache")
            .read_dir()
            .is_ok_and(|mut d| d.next().is_some())
}
pub fn remove(root: &Path) -> Result<()> {
    if !root.try_exists()? {
        return Ok(());
    }
    directory(root)?;
    // Antivirus can hold the files for a moment after the server ends.
    for _ in 0..10 {
        if fs::remove_dir_all(root).is_ok() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    Ok(fs::remove_dir_all(root)?)
}
pub fn ready(root: &Path) -> bool {
    if !root.is_dir()
        || recover(root, &[ENGINE, DIR]).is_err()
        || fs::read(root.join("ready")).as_deref().ok() != Some(ENGINE.as_bytes())
        || !has_vc(root)
    {
        return false;
    }
    let spec = package();
    let cache = Cache::load(root);
    spec.server
        .members
        .iter()
        .all(|m| cache.known(&root.join(ENGINE).join(&m.to), &m.sha))
        && spec
            .files
            .iter()
            .all(|f| cache.known(&root.join(DIR).join(&f.id), &f.sha))
}
pub fn install(
    root: &Path,
    cancel: &Cancel,
    gpu: bool,
    mut progress: impl FnMut(u64),
) -> Result<Place> {
    directory(root)?;
    recover(root, &[ENGINE, DIR])?;
    if root.join("ready").exists() {
        fs::remove_file(root.join("ready"))?
    }
    let spec = package();
    let have = spec.verify(root)?;
    if have != [true; 2] {
        let http = Http::new(90, cancel.clone())?;
        http::run(spec.download(root, &http, cancel, have, &mut progress))?;
    }
    progress(100);
    ensure!(
        spec.verify(root)? == [true; 2],
        super::models::Failure::Hash
    );
    cancel.check()?;
    let mut mt = Translator::new(root.to_owned(), gpu, 0);
    mt.cancel = cancel.clone();
    let answer = mt.translate(
        "안녕하세요.",
        crate::language::Language::parse("en").unwrap(),
    )?;
    ensure!(
        answer.bytes().any(|b| b.is_ascii_alphabetic()),
        crate::text::mt_test()
    );
    cancel.check()?;
    fs::write(root.join("ready"), ENGINE)?;
    ensure!(ready(root), crate::text::mt_test());
    Ok(mt.place())
}
