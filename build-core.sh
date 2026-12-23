#!/bin/sh
set -e
cd "$(dirname "$0")"
VERSION=0.2.130
rustup target list --installed | grep -q wasm32-unknown-unknown || rustup target add wasm32-unknown-unknown
.tools/bin/wasm-bindgen --version 2>/dev/null | grep -q "$VERSION" ||
  cargo install wasm-bindgen-cli --version "$VERSION" --root .tools --locked --quiet
cargo build --quiet --release --target wasm32-unknown-unknown -p smokey-wasm
.tools/bin/wasm-bindgen --target web --out-dir web/src/wasm target/wasm32-unknown-unknown/release/smokey_wasm.wasm
