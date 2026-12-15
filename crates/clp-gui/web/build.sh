#!/usr/bin/env bash
# Run from the workspace root. Match wasm-bindgen-cli to Cargo.lock.
set -euo pipefail
cargo build --locked -p clp-gui --target wasm32-unknown-unknown --release
wasm-bindgen --target web --out-dir target/web --out-name clpsim \
    target/wasm32-unknown-unknown/release/clp-gui.wasm
cp crates/clp-gui/web/index.html target/web/
