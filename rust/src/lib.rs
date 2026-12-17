#[cfg(not(target_feature = "crt-static"))]
compile_error!(
    "soritype requires +crt-static. Build from rust/ with the checked-in Cargo configuration."
);

pub mod clean;
pub mod dsp;
pub mod engine;
pub mod runtime;
pub mod vad;
