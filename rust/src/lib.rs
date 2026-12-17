#[cfg(not(target_feature = "crt-static"))]
compile_error!(
    "soritype requires +crt-static. Build from rust/ with the checked-in Cargo configuration."
);

pub mod audio;
pub mod clean;
pub mod config;
pub mod console;
pub mod control;
pub mod dsp;
pub mod engine;
pub mod job;
mod notice;
pub mod output;
pub mod runtime;
pub mod vad;
pub mod win;
