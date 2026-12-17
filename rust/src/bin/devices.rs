//! Development probe. No streams are opened. Only report counts, not device names.
use anyhow::{Result, ensure};
use soritype::runtime;
use std::ffi::{CStr, c_char, c_int};

#[repr(C)]
struct Info {
    version: c_int,
    name: *const c_char,
    host: c_int,
    input: c_int,
    output: c_int,
    low_in: f64,
    low_out: f64,
    high_in: f64,
    high_out: f64,
    rate: f64,
}
type Call = unsafe extern "C" fn() -> c_int;
type Get = unsafe extern "C" fn(c_int) -> *const Info;
fn main() -> Result<()> {
    let root = runtime::register(std::path::Path::new(
        &std::env::args_os().nth(1).expect("runtime"),
    ))?;
    // SAFETY: local, trusted PortAudio C ABI. Device info belongs to the library
    // until termination. Never retain pointers beyond this scope.
    unsafe {
        let lib = libloading::Library::new(root.join("libportaudio64bit.dll"))?;
        let init = lib.get::<Call>(b"Pa_Initialize")?;
        let term = lib.get::<Call>(b"Pa_Terminate")?;
        let count = lib.get::<Call>(b"Pa_GetDeviceCount")?;
        let info = lib.get::<Get>(b"Pa_GetDeviceInfo")?;
        let default = lib.get::<Call>(b"Pa_GetDefaultInputDevice")?;
        ensure!(init() == 0, "PortAudio init failed");
        let n = count();
        let d = default();
        let mut inputs = 0;
        let mut named = 0;
        for i in 0..n {
            if let Some(x) = info(i).as_ref() {
                if x.input > 0 {
                    inputs += 1;
                }
                if !x.name.is_null() && !CStr::from_ptr(x.name).is_empty() {
                    named += 1;
                }
            }
        }
        ensure!(
            term() == 0 && n >= 0 && named == n,
            "PortAudio enumeration failed"
        );
        println!("devices={n} inputs={inputs} default={d}");
    }
    Ok(())
}
