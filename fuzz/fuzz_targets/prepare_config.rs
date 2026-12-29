#![no_main]

use bird_core::{PrepareConfig, RunPolicy, validate_prepare};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(s) = std::str::from_utf8(data) else {
        return;
    };
    let Ok(cfg) = toml::from_str::<PrepareConfig>(s) else {
        return;
    };
    let _ = validate_prepare(&cfg, RunPolicy::default());
});
