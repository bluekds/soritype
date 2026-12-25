use super::{Device, Ring, rate};
use anyhow::{Context, Result, ensure};
use libloading::Library;
use std::{
    ffi::{CStr, c_char, c_void},
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::Globalization::MultiByteToWideChar;
#[repr(C)]
struct Info {
    version: i32,
    name: *const c_char,
    host: i32,
    input: i32,
    output: i32,
    low_in: f64,
    low_out: f64,
    high_in: f64,
    high_out: f64,
    rate: f64,
}
#[repr(C)]
struct Params {
    device: i32,
    channels: i32,
    format: u32,
    latency: f64,
    host: *mut c_void,
}
type Call = unsafe extern "C" fn() -> i32;
type StreamCall = unsafe extern "C" fn(*mut c_void) -> i32;
type Callback =
    unsafe extern "C" fn(*const f32, *mut c_void, u32, *const c_void, u32, *mut c_void) -> i32;
type Open = unsafe extern "C" fn(
    *mut *mut c_void,
    *const Params,
    *const Params,
    f64,
    u32,
    u32,
    Callback,
    *mut c_void,
) -> i32;
pub struct PortAudio {
    initialized: bool,
    terminate: Call,
    default: Call,
    count: Call,
    info: unsafe extern "C" fn(i32) -> *const Info,
    supported: unsafe extern "C" fn(*const Params, *const Params, f64) -> i32,
    open: Open,
    start: StreamCall,
    stop: StreamCall,
    close: StreamCall,
    spare: std::cell::Cell<Option<Box<Ring>>>,
    _lib: Library,
}
fn check(code: i32) -> Result<()> {
    ensure!(code >= 0, "PortAudio {code}");
    Ok(())
}
fn name(raw: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(raw) {
        return s.to_owned();
    }
    let mut w = vec![0; raw.len()];
    // SAFETY: Windows ACP decoding writes at most one UTF-16 unit per byte.
    let n = unsafe {
        MultiByteToWideChar(
            0,
            0,
            raw.as_ptr(),
            raw.len() as i32,
            w.as_mut_ptr(),
            w.len() as i32,
        )
    };
    String::from_utf16_lossy(&w[..n as usize])
}
impl PortAudio {
    pub fn load(dir: &Path) -> Result<Self> {
        // PortAudio imports only system DLLs. Do not pin the ORT directory
        // before the managed GPU decision has been made.
        crate::runtime::secure_search()?;
        let dir = dir.canonicalize()?;
        // SAFETY: Windows x64 and ARM64 PortAudio C ABI (32-bit unsigned long). Resolve all symbols before initialization.
        unsafe {
            let lib = Library::new(dir.join("libportaudio64bit.dll"))?;
            let init = *lib.get::<Call>(b"Pa_Initialize")?;
            let mut pa = Self {
                initialized: false,
                terminate: *lib.get(b"Pa_Terminate")?,
                default: *lib.get(b"Pa_GetDefaultInputDevice")?,
                count: *lib.get(b"Pa_GetDeviceCount")?,
                info: *lib.get(b"Pa_GetDeviceInfo")?,
                supported: *lib.get(b"Pa_IsFormatSupported")?,
                open: *lib.get(b"Pa_OpenStream")?,
                start: *lib.get(b"Pa_StartStream")?,
                stop: *lib.get(b"Pa_StopStream")?,
                close: *lib.get(b"Pa_CloseStream")?,
                spare: Default::default(),
                _lib: lib,
            };
            check(init())?;
            pa.initialized = true;
            Ok(pa)
        }
    }
    pub fn default_index(&self) -> i32 {
        unsafe { (self.default)() }
    }
    fn info(&self, i: i32) -> Option<&Info> {
        // SAFETY: borrowed device info remains valid until Pa_Terminate.
        if i < 0 {
            return None;
        }
        unsafe { (self.info)(i).as_ref() }
    }
    pub fn devices(&self) -> Vec<Device> {
        (0..unsafe { (self.count)() })
            .filter_map(|index| {
                let d = self.info(index)?;
                if d.name.is_null() {
                    return None;
                }
                Some(Device {
                    index,
                    name: name(unsafe { CStr::from_ptr(d.name) }.to_bytes()),
                    host: d.host,
                    inputs: d.input,
                    rate: d.rate,
                })
            })
            .collect()
    }
    fn params(&self, index: Option<i32>) -> Result<(Params, usize)> {
        let device = index.unwrap_or_else(|| self.default_index());
        let info = self
            .info(device)
            .filter(|i| i.input > 0)
            .context(crate::text::no_input_device_found())?;
        ensure!(
            info.high_in.is_finite() && info.high_in >= 0.,
            "bad latency"
        );
        let p = Params {
            device,
            channels: 1,
            format: 1,
            latency: info.high_in,
            host: null_mut(),
        };
        let hz = if unsafe { (self.supported)(&p, null(), 16000.) } == 0 {
            16000
        } else {
            rate(info.rate)?
        };
        Ok((p, hz))
    }
    pub fn probe(&self, index: Option<i32>) -> Result<()> {
        self.params(index).map(|_| ())
    }
    pub fn start(&self, index: Option<i32>) -> Result<Stream<'_>> {
        self.open_once(index).or_else(|_| self.open_once(index))
    }
    fn open_once(&self, index: Option<i32>) -> Result<Stream<'_>> {
        let (p, hz) = self.params(index)?;
        let ring = if let Some(mut r) = self.spare.take().filter(|r| r.rate == hz) {
            r.reset();
            r
        } else {
            Box::new(Ring::new(hz)?)
        };
        let mut raw = null_mut();
        // SAFETY: stable Box, mono float32. The stream borrows this library and
        // synchronously closes before its callback storage can be dropped.
        unsafe {
            check((self.open)(
                &mut raw,
                &p,
                null(),
                hz as f64,
                0,
                0,
                callback,
                (&*ring as *const Ring).cast_mut().cast(),
            ))?;
            let mut stream = Stream {
                pa: self,
                raw,
                ring: Some(ring),
                running: false,
            };
            check((self.start)(raw))?;
            stream.running = true;
            Ok(stream)
        }
    }
}
impl Drop for PortAudio {
    fn drop(&mut self) {
        if self.initialized {
            unsafe {
                (self.terminate)();
            }
        }
    }
}
unsafe extern "C" fn callback(
    input: *const f32,
    _: *mut c_void,
    n: u32,
    _: *const c_void,
    flags: u32,
    user: *mut c_void,
) -> i32 {
    std::panic::catch_unwind(|| {
        if input.is_null() || user.is_null() {
            return 0;
        }
        // SAFETY: PortAudio supplies n mono f32 samples and our registered ring.
        let ring = unsafe { &*user.cast::<Ring>() };
        ring.push(
            unsafe { std::slice::from_raw_parts(input, n as usize) },
            flags & 2 != 0,
            ring.start.elapsed().as_micros() as usize,
        );
        0
    })
    .unwrap_or(2)
}
pub struct Stream<'a> {
    pa: &'a PortAudio,
    raw: *mut c_void,
    ring: Option<Box<Ring>>,
    running: bool,
}
impl Stream<'_> {
    pub fn ring(&self) -> &Ring {
        self.ring.as_deref().unwrap()
    }
    pub fn stop(&mut self) -> Result<()> {
        if self.running {
            self.running = false;
            check(unsafe { (self.pa.stop)(self.raw) })?
        }
        Ok(())
    }
}
impl Drop for Stream<'_> {
    fn drop(&mut self) {
        let _ = self.stop();
        unsafe {
            if (self.pa.close)(self.raw) == 0 {
                self.pa.spare.set(self.ring.take());
            }
        }
    }
}

#[test]
fn callback_without_device() -> Result<()> {
    // Exercise the actual C ABI entry with borrowed synthetic samples only.
    let ring = Ring::new(44100)?;
    let samples = [0.25f32; 441];
    let user = std::ptr::from_ref(&ring).cast_mut().cast();
    let code = unsafe { callback(samples.as_ptr(), null_mut(), 441, null(), 2, user) };
    assert_eq!(code, 0);
    let mut out = vec![];
    ring.drain(&mut out);
    assert_eq!(out, samples);
    assert_eq!(ring.loss(), (1, 0));
    assert!(ring.first_us().is_some());
    Ok(())
}
