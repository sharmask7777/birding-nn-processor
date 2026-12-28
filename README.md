# Birdproc

Tool prerequisites:

- Rust toolchain `1.100.0` with `rustfmt` and `clippy` (pinned via `rust-toolchain.toml`)
- Rust `nightly` toolchain with `miri` component (`rustup toolchain install nightly --component miri`)
- `cargo-deny` (`cargo install --locked cargo-deny`)
- `cargo-machete` (`cargo install --locked cargo-machete`)
- Lean 4 `v4.37.1` (for formal verification in `verification/lean`)
- Kani `0.68.0` (for bounded model checking of `bird-core`)

Run checks with:

```sh
./scripts/ci.sh
```
