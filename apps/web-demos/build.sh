#!/usr/bin/env bash
# Builds the demo page into apps/web-demos/dist/. Publishes nothing.
set -euo pipefail
cd "$(dirname "$0")"

expected="$(sed -n 's/^wasm-bindgen = "=\(.*\)"$/\1/p' Cargo.toml)"
actual="$(wasm-bindgen --version 2>/dev/null | awk '{print $2}' || true)"
if [ "$actual" != "$expected" ]; then
    echo "error: wasm-bindgen $expected is required, found ${actual:-none}." >&2
    echo "Install it: cargo install --locked wasm-bindgen-cli --version $expected" >&2
    exit 1
fi

cargo build --release --target wasm32-unknown-unknown
target="${CARGO_TARGET_DIR:-target}"

rm -rf dist
mkdir -p dist/licenses dist/fonts dist/images
wasm-bindgen --target web --no-typescript --remove-name-section --out-dir dist/pkg \
    "$target/wasm32-unknown-unknown/release/pert_ui_bevy_web_demos.wasm"
cp web/index.html web/demo.html web/app.js dist/
cp ../../docs/images/*.webp dist/images/
# The demos have the fonts in the module; these are for the front page. Their license
# goes with every copy.
cp ../../examples/assets/fonts/*.ttf dist/fonts/
cp ../../examples/assets/fonts/OFL-*.txt dist/licenses/

module=dist/pkg/pert_ui_bevy_web_demos_bg.wasm
# No `wasm-opt`: it makes the file smaller, but the compressed download larger.
echo "Built dist/ ($(($(wc -c < "$module") / 1024)) KiB wasm, $(($(gzip -c "$module" | wc -c) / 1024)) KiB gzipped)."
echo "Serve it: python3 -m http.server --bind 127.0.0.1 -d apps/web-demos/dist 8080"
