# Web demos

The desktop examples in [`examples/`](../../examples), compiled for a browser.
There is no demo code here: `src/lib.rs` includes the example files, so a new
example needs a `mod`, a `match` arm and a link in `web/index.html`.

```bash
rustup target add wasm32-unknown-unknown
cargo install --locked wasm-bindgen-cli --version 0.2.131
apps/web-demos/build.sh
python3 -m http.server --bind 127.0.0.1 -d apps/web-demos/dist 8080
```

Then open <http://127.0.0.1:8080/>, which starts Farseed. `?seed=1234` opens
another of its star systems, and `?demo=cube`, `?demo=standalone` or
`?demo=hud_3d` another example. If `wasm-opt` is installed, the build uses it to make the module smaller.

## WebGPU is required

Both Bevy and the UI are drawn with WebGPU. There is no WebGL 2 version, since
that lacks the storage buffers `pert-ui-wgpu` uses. The page asks the browser for
a graphics adapter first, and explains what is missing if there is none. Browsers
offer WebGPU only over HTTPS and from localhost.

## Differences from the desktop

- The event loop is continuous, since no thread can wait for UI deadlines.
- Fonts are fetched by the page; a browser offers no system fonts.
- Copy, cut and paste do not work.
- Shortcuts use Ctrl, also on macOS.
- Browsers do not report what a key types without Shift. Letters and digits are
  derived, but shortcuts on shifted punctuation are not recognized.
- Touch input is not translated, and as on the desktop IME is missing.
