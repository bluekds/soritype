use anyhow::Result;
use soritype::{
    config::ModelSize,
    runtime::Device,
    update::{
        archive::{self, Stage},
        http::{self, Cancel},
        models,
    },
};
use std::{fs, path::Path};
#[test]
#[ignore = "requires local models-v3 archives"]
fn local_packs() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../.cache/tmp/models-v3")
        .canonicalize()?;
    let work = Stage::new(&root)?;
    fs::create_dir(work.0.join("int8"))?;
    fs::write(work.0.join("int8/SOURCE.txt"), "private")?;
    for size in [ModelSize::Light, ModelSize::Tiny] {
        let pack = models::pack_for(Device::Cpu, size);
        let id = &pack.file.id;
        let zip = root.join(format!("{id}.zip"));
        assert_eq!(http::hash(&zip)?, pack.file.sha);
        assert_eq!(zip.metadata()?.len(), pack.file.size);
        let dest = work.0.join(id);
        let cli = soritype::config::Cli::parse(
            [
                "--model-size".into(),
                "standard".into(),
                "--model".into(),
                root.join(id).to_string_lossy().into_owned(),
            ],
            &root,
        )?;
        assert_eq!(cli.size(), size);
        if size == ModelSize::Light {
            let private = work.0.join("int8");
            fs::copy(root.join(id).join("NOTICE.txt"), private.join("NOTICE.txt"))?;
            let mut c = cli;
            c.model = Some(private);
            assert_eq!(c.size(), ModelSize::Standard);
        }
        let stage = Stage::new(&work.0)?;
        let src = stage.0.join(id);
        let stop = Cancel::default();
        stop.stop();
        assert!(archive::unpack(&zip, &src, pack, false, false, &stop).is_err());
        assert!(!dest.exists());
        archive::unpack(&zip, &src, pack, false, false, &Cancel::default())?;
        stage.publish(&src, &dest)?;
        assert!(models::valid_for(&work.0, Device::Cpu, size));
        let backup = work.0.join(format!("{id}.previous-.staging-4294967294-0"));
        fs::rename(&dest, backup)?;
        archive::recover(&work.0, &[id])?;
        assert!(dest.exists());
        assert_eq!(
            fs::read_to_string(work.0.join("int8/SOURCE.txt"))?,
            "private"
        );
    }
    Ok(())
}
