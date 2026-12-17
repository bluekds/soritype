// Split the existing ICO into Win32 RT_ICON records and one RT_GROUP_ICON.
fn record(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    for n in [
        0xffff,
        kind,
        0xffff,
        id,
        0,
        0,
        if kind == 0 { 0 } else { 0x1030 },
        0,
        0,
        0,
        0,
        0,
    ] {
        out.extend(n.to_le_bytes());
    }
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
}
fn main() {
    println!("cargo:rerun-if-changed=../assets/icon.ico");
    let ico = include_bytes!("../assets/icon.ico");
    let mut group = ico[..6].to_vec();
    let mut out = Vec::new();
    record(&mut out, 0, 0, &[]);
    for id in 1..=u16::from_le_bytes([ico[4], ico[5]]) {
        let entry = &ico[6 + (id as usize - 1) * 16..];
        let field = |i| u32::from_le_bytes(entry[i..i + 4].try_into().unwrap()) as usize;
        record(&mut out, 3, id, &ico[field(12)..field(12) + field(8)]);
        group.extend(&entry[..12]);
        group.extend(id.to_le_bytes());
    }
    record(&mut out, 14, 1, &group);
    let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("icon.res");
    std::fs::write(&path, out).unwrap();
    println!("cargo:rustc-link-arg-bin=soritype={}", path.display());
    println!("cargo:rustc-link-arg-tests={}", path.display());
    println!("cargo:rerun-if-changed=app.manifest");
    for arg in ["/MANIFEST:EMBED", "/MANIFESTINPUT:app.manifest"] {
        println!("cargo:rustc-link-arg-bin=soritype={arg}");
        println!("cargo:rustc-link-arg-tests={arg}");
    }
}
