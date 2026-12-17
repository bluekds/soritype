use soritype::clean::Cleaner;
#[test]
fn reload_and_fillers() {
    let path = std::env::temp_dir().join(format!("clean-test-{}.txt", std::process::id()));
    std::fs::File::create_new(&path).unwrap();
    let mut c = Cleaner::new(&path);
    std::fs::write(
        &path,
        "\u{feff}마이크로소프트 => MS\r목소리 => 음성\r\n이제 =>\nMS => 재치환",
    )
    .unwrap();
    assert_eq!(
        c.clean("어어 목소리, 이제 마이크로소프트.", true),
        "음성, MS."
    );
    assert_eq!(c.clean("어어 목소리", false), "어어 음성");
    std::fs::write(&path, [0xb0, 0xa1, 61, 62, 88]).unwrap();
    assert_eq!(c.clean("가", true), "X");
    std::fs::remove_file(&path).unwrap();
    assert_eq!(c.clean("가", true), "가");
}
