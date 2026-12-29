#![no_main]

use bird_core::{FinishConfig, ImageDims, PolicyFlags, validate_finish, validate_finish_fields};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(s) = std::str::from_utf8(data) else {
        return;
    };
    let Ok(cfg) = toml::from_str::<FinishConfig>(s) else {
        return;
    };
    let _ = validate_finish_fields(&cfg);
    let policy = PolicyFlags {
        allow_generative: false,
        allow_4x: false,
        overwrite: false,
    };
    let dims = ImageDims {
        width: 1024,
        height: 1024,
    };
    let _ = validate_finish(&cfg, policy, dims);
});
