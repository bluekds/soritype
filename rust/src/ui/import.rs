use super::*;
use crate::{
    catalog,
    update::{
        archive::{self, Stage},
        gpu,
        http::{self, Cancel, Http},
        models::{self, Fetch, Private},
    },
};
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
};
pub(super) enum InputModel {
    Local(PathBuf),
    Hub(Private),
}
pub(super) struct Request {
    pub name: String,
    pub input: InputModel,
    pub automatic: bool,
}
pub(super) fn candidate(p: &Path, id: &str) -> Option<PathBuf> {
    let zip = format!("{id}.zip");
    if p.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(id) || n.eq_ignore_ascii_case(&zip))
    {
        return Some(p.into());
    }
    [p.join(id), p.join(zip)].into_iter().find(|f| f.exists())
}
fn allowed_tag(tag: u32) -> bool {
    tag & 0x20000000 == 0 // IsReparseTagNameSurrogate
}
#[test]
fn cloud_files_are_allowed() {
    assert!(allowed_tag(0x9000001a));
    assert!(!allowed_tag(0xa0000019));
    assert!(!allowed_tag(0xa0000003) && !allowed_tag(0xa000000c));
}
fn source_handle(p: &Path, folder: bool) -> Result<fs::File> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::*;
    let handle = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(p)
        .context(crate::text::cannot_open_source_path())?;
    let mut info = FILE_ATTRIBUTE_TAG_INFO::default();
    ensure!(
        unsafe {
            GetFileInformationByHandleEx(
                handle.as_raw_handle(),
                FileAttributeTagInfo,
                (&mut info as *mut FILE_ATTRIBUTE_TAG_INFO).cast(),
                std::mem::size_of_val(&info) as u32,
            )
        } != 0,
        crate::text::cannot_check_file_attributes()
    );
    ensure!(
        allowed_tag(info.ReparseTag),
        crate::text::symbolic_links_and_junctions_are_not()
    );
    ensure!(
        (info.FileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) == folder,
        crate::text::invalid_file_or_folder_type()
    );
    // Only placeholders need a normal open to let the provider hydrate the file.
    // Keep the checked handle open without delete sharing during that open.
    if folder || info.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
        return Ok(handle);
    }
    let file = fs::File::open(p).context(crate::text::cannot_open_source_check_cloud_download())?;
    Ok(file)
}
fn copy_pack(p: &Path, dest: &Path, dev: Device, cancel: &Cancel) -> Result<()> {
    let dir = dest.join(dev.folder());
    archive::directory(&dir)?;
    if p.is_dir() {
        let _folder = source_handle(p, true)?;
        let mut sum = 0;
        for file in fs::read_dir(p)? {
            let file = file?;
            let name = file.file_name();
            ensure!(
                matches!(
                    name.to_str(),
                    Some(
                        "encoder.onnx"
                            | "decoder.onnx"
                            | "mel_filters.npy"
                            | "vocab.json"
                            | "LICENSE.txt"
                            | "NOTICE.txt"
                            | "SOURCE.txt"
                    )
                ),
                crate::text::unsupported_model_file()
            );
            let mut input = source_handle(&file.path(), false)?;
            let len = input.metadata()?.len();
            ensure!(len <= 1 << 30, crate::text::file_exceeds_gb());
            sum += len;
            ensure!(sum <= 3 << 30, crate::text::model_too_large());
            if name == "SOURCE.txt" {
                continue;
            }
            let mut out = fs::File::create_new(dir.join(name))?;
            let mut buf = vec![0; 65536];
            let mut left = len;
            loop {
                cancel.check()?;
                let n = input.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                left = left
                    .checked_sub(n as u64)
                    .context(crate::text::file_size_changed())?;
                out.write_all(&buf[..n])?;
            }
            ensure!(left == 0, crate::text::incomplete_file());
        }
    } else {
        let file = source_handle(p, false)?;
        ensure!(
            file.metadata()?.len() <= 1 << 30,
            crate::text::zip_too_large()
        );
        let mut pack = models::pack(dev).clone();
        pack.members.push(archive::Member {
            name: format!("{}/SOURCE.txt", dev.folder()),
            to: "SOURCE.txt".into(),
            size: 0,
            sha: String::new(),
        });
        archive::unpack_file(file, &dir, &pack, false, true, cancel)
            .context(crate::text::invalid_zip_or_missing_files())?;
    }
    fs::write(dir.join("SOURCE.txt"), "Local model")?;
    ensure!(
        models::valid(dest, dev),
        crate::text::missing_or_empty_encoder_decoder_mel()
    );
    Ok(())
}
fn run(
    req: Request,
    models: &Path,
    base: &Path,
    bus: &Bus,
    cancel: Cancel,
) -> Result<(catalog::Entry, Vec<crate::update::verify::ImportCheck>)> {
    let mut checks = Vec::new();
    let _selected = match &req.input {
        InputModel::Local(p) => Some(source_handle(p, p.is_dir())?),
        _ => None,
    };
    let source = match &req.input {
        InputModel::Hub(pr) => format!("{} @ {}", pr.repo, pr.revision),
        _ => "Local model".into(),
    };
    let mut e = catalog::create(models, &req.name, source)?;
    let mut packs = vec![];
    let mut bytes = 0;
    let net = if matches!(req.input, InputModel::Hub(_)) {
        Some(Http::new(60, cancel.clone())?)
    } else {
        None
    };
    for dev in [Device::Cpu, Device::Cuda] {
        cancel.check()?;
        if dev == Device::Cuda
            && (!crate::runtime::CUDA_SUPPORTED || gpu::available().check().is_err())
        {
            continue;
        }
        match &req.input {
            InputModel::Local(p) => {
                if candidate(p, dev.folder()).is_none() {
                    continue;
                }
            }
            InputModel::Hub(pr) => {
                let url = format!(
                    "{}/onnx/{}.zip",
                    models::origin(&pr.repo, &pr.revision)?,
                    dev.folder()
                );
                let Some(n) =
                    http::run(net.as_ref().unwrap().model_bytes(&url, pr.token.as_deref()))?
                else {
                    continue;
                };
                bytes += n;
            }
        }
        packs.push(dev)
    }
    ensure!(
        !packs.is_empty(),
        crate::text::no_compatible_int_or_gpu_int()
    );
    if packs.contains(&Device::Cuda) && !gpu::ready(&gpu::target(base), archive::manifest()) {
        bytes += archive::manifest()
            .wheels
            .iter()
            .map(|w| w.file.size)
            .sum::<u64>()
    }
    if bytes > 0 {
        let (tx, rx) = crossbeam_channel::bounded(1);
        bus.post(UiEvent::Confirm(bytes, tx));
        loop {
            cancel.check()?;
            match rx.recv_timeout(std::time::Duration::from_millis(100)) {
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => continue,
                Err(_) => anyhow::bail!(crate::text::canceled()),
                Ok(yes) => {
                    ensure!(yes, crate::text::canceled());
                    break;
                }
            }
        }
    }
    let stage = Stage::new(&models.join("custom"))?;
    archive::reserve_space(&stage.0, bytes + (3u64 << 30))?;
    catalog::init(models, &stage.0, &e)?;
    let mut language = None;
    for dev in packs {
        cancel.check()?;
        let mut last = 101;
        let mut progress = |_: &str, n: u64, total: u64, _| {
            let pct = n * 100 / total.max(1);
            if pct != last {
                last = pct;
                bus.post(UiEvent::Provisioning(crate::text::downloading_cancel(
                    pct,
                    dev.folder(),
                )))
            }
        };
        match &req.input {
            InputModel::Local(p) => {
                bus.post(UiEvent::Provisioning(
                    crate::text::copying_model_cancel().into(),
                ));
                copy_pack(
                    &candidate(p, dev.folder()).context(crate::text::file_not_found())?,
                    &stage.0,
                    dev,
                    &cancel,
                )?;
                bus.post(UiEvent::Provisioning(
                    crate::text::testing_recognition_cancel().into(),
                ));
                if let Ok(check) = crate::update::verify::ImportCheck::snapshot(base, &stage.0, dev)
                {
                    checks.push(check);
                }
                if dev == Device::Cpu {
                    gpu::self_test(&base.join("runtime"), &stage.0, dev, &cancel)?;
                } else {
                    gpu::prepare(base, &stage.0, true, cancel.clone(), &mut progress)?;
                }
            }
            InputModel::Hub(pr) => {
                let job = Fetch {
                    models: &stage.0,
                    runtime: &base.join("runtime"),
                    size: ModelSize::Standard,
                    device: dev,
                    private: Some(pr.clone()),
                };
                http::run(job.download(net.as_ref().unwrap(), &mut progress))?;
            }
        }
        let tag = crate::answer::language_tag(&stage.0.join(dev.folder()))?;
        e.language = e.language.or(tag);
        let current = tag.unwrap_or_default();
        ensure!(
            language.is_none_or(|l| l == current),
            if crate::text::ko() {
                "CPU와 GPU 모델의 학습 언어가 다릅니다."
            } else {
                "CPU and GPU training languages differ."
            }
        );
        language = Some(current);
    }
    cancel.check()?;
    let _ = fs::remove_dir(stage.0.join(".downloads"));
    fs::rename(&stage.0, catalog::root(models, Some(&e.id)))?;
    Ok((e, checks))
}
impl App {
    pub(super) fn manage(&mut self, id: u16) -> Result<()> {
        if self.model.preparing
            || self.model.restarting.is_some()
            || self.model.explicit_model
            || matches!(
                self.model.update,
                UpdateState::Downloading(_) | UpdateState::Installing
            )
        {
            return Ok(());
        }
        if self.model.capture.is_some() {
            self.send(Input::Change(crate::control::Command::CancelCapture))?;
            self.model.capture = None;
        }
        let Some(v) = &self.view else { return Ok(()) };
        let h = v.win.0;
        if id == 127 {
            let Some(key) = self.model.chosen().cloned() else {
                return Ok(());
            };
            ensure!(
                self.model.values.custom_model.as_ref() != Some(&key),
                crate::text::apply_another_model_first()
            );
            let e = catalog::entry(&self.plan.library, &key)?;
            if unsafe {
                message_box(
                    h,
                    wide(&crate::text::remove_from_this_pc(e.name)).as_ptr(),
                    wide(crate::text::remove_custom_model()).as_ptr(),
                    MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
                )
            } == IDYES
            {
                catalog::remove(
                    &self.plan.library,
                    &key,
                    self.model.values.custom_model.as_deref(),
                )?;
                self.model.entries = catalog::list(&self.plan.library);
                self.model.discard_selection(&self.plan.label);
                self.plan.confirmed_device = None;
            }
            return Ok(());
        }
        let Some(req) = super::picker::request(h, id)? else {
            return Ok(());
        };
        self.model.discard_selection(&self.plan.label);
        self.plan.confirmed_device = None;
        let bus = self.bus.clone();
        let models = self.plan.library.clone();
        let base = self.base.clone();
        let cancel = Cancel::default();
        self.plan.cancel = Some(cancel.clone());
        self.model.import_test_failed = false;
        self.model.preparing = true;
        self.model.gpu_task = crate::text::checking_model_cancel().into();
        self.plan.worker = Some(std::thread::spawn(move || {
            let automatic = req.automatic;
            let r = run(req, &models, &base, &bus, cancel).map_err(|e| login_error(e, automatic));
            bus.post(UiEvent::Imported(r));
        }));
        Ok(())
    }
}

fn login_error(e: anyhow::Error, automatic: bool) -> anyhow::Error {
    let message = format!("{e:#}");
    if automatic && (message.contains("HTTP 401") || message.contains("HTTP 403")) {
        anyhow::anyhow!(crate::text::check_that_your_hugging_face_token(&e))
    } else {
        e
    }
}
#[test]
fn automatic_login_hint() {
    for (code, auto, expected) in [
        (401, true, true),
        (403, true, true),
        (404, true, false),
        (401, false, false),
    ] {
        let err = login_error(anyhow::anyhow!("HTTP {code}"), auto);
        assert_eq!(err.to_string().contains("로그인 정보"), expected);
    }
}
#[test]
fn local_validation() -> Result<()> {
    let t = Stage::new(&std::env::temp_dir())?;
    let p = t.0.join("int8");
    fs::create_dir(&p)?;
    let check = || -> Result<()> {
        let dest = Stage::new(&t.0)?;
        copy_pack(&p, &dest.0, Device::Cpu, &Cancel::default())
    };
    assert!(check().is_err());
    for n in [
        "encoder.onnx",
        "decoder.onnx",
        "vocab.json",
        "mel_filters.npy",
    ] {
        fs::write(p.join(n), "x")?;
    }
    fs::hard_link(p.join("encoder.onnx"), t.0.join("cached"))?;
    check()?;
    let link = p.join("NOTICE.txt");
    match std::os::windows::fs::symlink_file(t.0.join("cached"), &link) {
        Ok(()) => {
            assert!(check().unwrap_err().to_string().contains("심볼릭"));
            fs::remove_file(link)?;
        }
        Err(e) if e.raw_os_error() == Some(1314) => {
            eprintln!("symlink creation privilege unavailable")
        }
        Err(e) => return Err(e.into()),
    }
    let file = t.0.join("int8.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&file)?);
    for name in [
        "encoder.onnx",
        "decoder.onnx",
        "mel_filters.npy",
        "vocab.json",
        "SOURCE.txt",
    ] {
        zip.start_file(
            format!("int8/{name}"),
            zip::write::SimpleFileOptions::default(),
        )?;
        zip.write_all(b"x")?;
    }
    zip.start_file("int8/NOTICE.txt", zip::write::SimpleFileOptions::default())?;
    zip.write_all(b"Training language: en\n")?;
    zip.finish()?;
    fs::hard_link(&file, t.0.join("cached.zip"))?;
    let dest = Stage::new(&t.0)?;
    copy_pack(&file, &dest.0, Device::Cpu, &Cancel::default())?;
    assert_eq!(
        fs::read_to_string(dest.0.join("int8/SOURCE.txt"))?,
        "Local model"
    );
    assert_eq!(
        crate::answer::training_language(&dest.0.join("int8"))?.code(),
        "en"
    );
    assert!(crate::answer::training_language(&p)?.korean());
    fs::write(p.join("NOTICE.txt"), "Training language: zz")?;
    assert!(crate::answer::training_language(&p).is_err());
    fs::write(p.join("other"), "x")?;
    assert!(check().is_err());
    fs::remove_file(p.join("other"))?;
    fs::File::create(p.join("encoder.onnx"))?.set_len((1 << 30) + 1)?;
    assert!(check().is_err());
    for n in ["int8/../escape", "int8/unexpected", "int8/vocab.json"] {
        let file = t.0.join("int8.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&file)?);
        zip.start_file(n, zip::write::SimpleFileOptions::default())?;
        zip.write_all(b"x")?;
        zip.finish()?;
        let dest = Stage::new(&t.0)?;
        assert!(copy_pack(&file, &dest.0, Device::Cpu, &Cancel::default()).is_err());
    }
    Ok(())
}

#[test]
#[ignore = "local English fine-tuned pack and ORT runtime"]
fn english_pack() -> Result<()> {
    let w = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let env = crate::runtime::load(&w.join(".cache/soritype-runtime/cpu"), Device::Cpu)?;
    let stage = Stage::new(&std::env::temp_dir())?;
    let path = PathBuf::from(
        std::env::var_os("SORITYPE_TEST_EN").context("Set SORITYPE_TEST_EN to int8.zip or int8")?,
    );
    copy_pack(&path, &stage.0, Device::Cpu, &Cancel::default())?;
    let dir = stage.0.join("int8");
    assert_eq!(crate::answer::training_language(&dir)?.code(), "en");
    let mut e = crate::engine::Engine::new(&env, &dir, Device::Cpu, 8)?;
    let rate = crate::answer::measure_pack(&mut e, &dir)?;
    println!("English {rate}, Korean {}", crate::answer::measure(&mut e)?);
    crate::answer::validate(rate)
}
