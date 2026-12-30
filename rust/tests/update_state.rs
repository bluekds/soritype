use serde_json::{Value, json};
use soritype::{
    config::Settings,
    ui::model::UpdateState::*,
    update::{install, release::*, state::*},
};
fn row() -> Value {
    json!({"draft":false,"prerelease":false,"tag_name":"v9.10.1","assets":[{"name":"soritype-update-9.10.1.exe","browser_download_url":"https://github.com/bluekds/soritype/releases/download/v9.10.1/soritype-update-9.10.1.exe","digest":format!("sha256:{}","a".repeat(64)),"size":1}]})
}
fn latest(v: Value) -> anyhow::Result<Option<Release>> {
    select(v.to_string().as_bytes(), "1.0.0")
}
#[test]
fn versions() {
    assert!(parse("1.10.0") > parse("v1.9.0"));
    for v in [
        "10000.0.0",
        "1.1",
        "V1.1.0",
        "1.2.3-alpha",
        "1.2.3.4",
        "1.-1.0",
        "v1.2.٣",
    ] {
        assert!(parse(v).is_none());
    }
    let mut tie = row();
    tie["tag_name"] = json!("9.10.1");
    tie["assets"] = json!([]);
    assert!(latest(json!([row(), tie])).unwrap().is_some());
    let mut r = row();
    r["html_url"] = json!("https://example.org");
    let list = json!([{"tag_name":"models-v2"},{"draft":true,"prerelease":false,"tag_name":"11.0.0"},{"draft":false,"prerelease":true,"tag_name":"10.0.0"},{"tag_name":"12.0.0"},r]);
    let a = latest(list.clone()).unwrap().unwrap();
    assert_eq!(a.version, "9.10.1");
    assert!(a.page.ends_with("releases/latest"));
    for current in ["9.10.1", "11.0.0"] {
        assert!(
            select(list.to_string().as_bytes(), current)
                .unwrap()
                .is_none()
        );
    }
    assert!(latest(json!([row(),{"draft":false,"prerelease":false,"tag_name":"12.0.0"}])).is_err());
    assert!(latest(json!([])).is_err());
    assert!(latest(json!({})).is_err());
    assert!(select(b"x", "1.0.0").is_err());
    assert!(select(list.to_string().as_bytes(), "dev").is_err());
}
#[test]
fn invalid_asset() {
    for (k, cases) in [
        ("size", json!([true, 0, -1, 1.5, "1", 67108865])),
        (
            "digest",
            json!([null, "sha256:abc", format!("sha256:{}", "A".repeat(64))]),
        ),
        (
            "browser_download_url",
            json!([
                "https://other.invalid/soritype-update-9.10.1.exe",
                "https://github.com/bluekds/soritype/releases/download/a/test.exe",
                "http://github.com/bluekds/soritype/releases/download/a/soritype-update-9.10.1.exe"
            ]),
        ),
    ] {
        for x in cases.as_array().unwrap() {
            let mut r = row();
            r["assets"][0][k] = x.clone();
            assert!(latest(json!([r])).is_err());
        }
    }
}
#[test]
fn daily_manual_and_failure() {
    let mut s = State::new(&Settings::default(), false);
    s.enabled = false;
    assert!(s.check(false, 100000.).is_none());
    let old = s.check(true, 100000.).unwrap();
    assert!(s.check(true, 100000.).is_none());
    assert!(
        s.finish(latest(json!([row()])), old, true, 100000.)
            .is_none()
    );
    assert_eq!(s.notified, "9.10.1");
    assert!(!s.begin_install());
    s.enabled = true;
    assert!(!s.due(103600.));
    assert!(s.due(186400.) && s.due(99999.));
    let old = s.check(true, 100000.).unwrap();
    s.finish(latest(json!([])), old, true, 200000.);
    assert!(matches!(s.phase, Available(Some(_))));
    assert_eq!(s.checked, 100000.);
    s.installed = true;
    assert!(s.begin_install());
    assert!(!s.begin_install() && s.check(true, 200000.).is_none());
    s.info = None;
    assert!(s.due(100010.));
    s.notified = current().into();
    assert!(!s.due(100010.));
    assert!(!install::installed(std::path::Path::new(env!(
        "CARGO_MANIFEST_DIR"
    ))));
}
#[test]
fn settings_merge() -> anyhow::Result<()> {
    use soritype::update::archive::Stage;
    let tmp = Stage::new(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../.cache/tmp")
            .canonicalize()?,
    )?;
    let path = tmp.0.join("settings.json");
    Settings::save_check(&path, 10.0, "")?;
    let initial: Value = serde_json::from_slice(&std::fs::read(&path)?)?;
    assert_eq!(
        initial,
        json!({"keys":[162],"toggle":[[162],[91,92]],"update_checked":10.0,"update_notified":""})
    );
    std::fs::write(&path, r#"{"update_check":false,"typing":true}"#)?;
    Settings::save_check(&path, 123., "1.2.3")?;
    let s = Settings::load(&path);
    assert!(!s.update_check && s.typing);
    assert_eq!(
        (s.update_checked, s.update_notified.as_str()),
        (123., "1.2.3")
    );
    Ok(())
}
#[test]
fn toast_and_quiet() {
    let mut s = State::new(&Settings::default(), true);
    for manual in [false, true] {
        let before = s.check(manual, 100000.).unwrap();
        s.finish(latest(json!([])), before, manual, 100000.);
        assert_eq!(matches!(s.phase, Failed(_)), manual);
    }
    for i in 1..=2 {
        let t = 100000. * i as f64;
        let before = s.check(false, t).unwrap();
        assert_eq!(
            s.finish(latest(json!([row()])), before, false, t).is_some(),
            i == 1
        );
    }
    let mut s = State::new(&Settings::default(), false);
    let before = s.check(false, 100000.).unwrap();
    s.enabled = false;
    assert!(
        s.finish(latest(json!([row()])), before, false, 100000.)
            .is_none()
    );
}
