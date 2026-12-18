//! Compare two release builds with the public parity fixtures. No app or audio devices.
use anyhow::Result;
use soritype::{
    engine::Engine,
    runtime::{self, Device},
    vad::Vad,
    win,
};
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};
fn cpu() -> f64 {
    use windows_sys::Win32::{Foundation::FILETIME, System::Threading::*};
    let [mut a, mut b, mut k, mut u] = [FILETIME::default(); 4];
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut k, &mut u) };
    let f = |t: FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 1e7;
    f(k) + f(u)
}
fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.
}
fn mark(name: &str) {
    println!("MEM {} {name}", std::process::id());
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).unwrap();
    assert_eq!(line.trim(), "ok");
}
fn main() -> Result<()> {
    runtime::secure_search()?;
    let root = Path::new(&std::env::args().nth(1).unwrap()).canonicalize()?;
    let name = std::env::args().nth(2).unwrap();
    let device = Device::parse(&name)?;
    let models = root.join("dist/soritype/models");
    let env = runtime::load(&root.join(".cache/soritype-runtime").join(name), device)?;
    let data = std::fs::read(root.join(".cache/tmp/parity/0.pcm"))?;
    let x: Vec<_> = data[..320000]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&b| f32::from_le_bytes(b))
        .collect();
    let long = x.repeat(6);
    let start = Instant::now();
    let (mut e, vad) = thread::scope(|s| -> Result<_> {
        let v = s.spawn(|| Vad::new(&env, &models));
        Ok((
            Engine::new(&env, &models.join(device.folder()), device, 8)?,
            v.join().unwrap()?,
        ))
    })?;
    let _live = vad.clone();
    for _ in 0..2 {
        e.transcribe(&[0.; 16000])?;
    }
    if device == Device::Cuda {
        win::trim();
        e.transcribe(&[0.; 16000])?;
    }
    println!("ready {}", ms(start));
    for i in 0..8 {
        thread::sleep(Duration::from_millis(550));
        let t = Instant::now();
        e.transcribe(&x)?;
        let latency = ms(t);
        let c = cpu();
        thread::sleep(Duration::from_millis(540));
        println!("five {latency} {}", cpu() - c);
        if i == 0 {
            mark("idle");
        }
    }
    for _ in 0..3 {
        let t = Instant::now();
        e.transcribe(&long)?;
        println!("long {}", ms(t));
    }
    mark("after");
    if device == Device::Cuda {
        for i in 0..7 {
            let (tx, rx) = crossbeam_channel::bounded(1);
            let h = thread::spawn(move || {
                thread::sleep(Duration::from_millis(2000 + i * 17));
                tx.send(Instant::now()).unwrap();
            });
            let up = loop {
                if let Ok(t) = rx.try_recv() {
                    break t;
                }
                e.warm_until(|| !rx.is_empty())?;
                if let Ok(t) = soritype::job::warm_pause(&rx) {
                    break t;
                }
            };
            let wait = ms(up);
            let t = Instant::now();
            e.transcribe(&x)?;
            println!("warm {wait} {}", ms(t));
            h.join().unwrap();
        }
    }
    Ok(())
}
