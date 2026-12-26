# Web demos

The desktop examples in [`examples/`](../../examples), compiled for a browser.
There is no demo code here: `src/lib.rs` includes the example files, so a new
example needs a `mod`, a `match` arm and a link in `web/demo.html`.

```bash
rustup target add wasm32-unknown-unknown
cargo install --locked wasm-bindgen-cli --version 0.2.131
apps/web-demos/build.sh
python3 -m http.server --bind 127.0.0.1 -d apps/web-demos/dist 8080
```

Then open <http://127.0.0.1:8080/>, the front page, which presents the plugin
and links to the demos. `demo.html` starts Farseed, `demo.html?seed=1234` another of
its star systems, `demo.html?demo=cube` the cube and `demo.html?demo=preview` the
camera panel. Press Space in the panel demo to pause or resume. `dist/` uses relative
links only, so it can be served from any folder, for example by GitHub Pages.

The module is about 31 MB, and 9.5 MB when the server compresses it with gzip. Python's
server does not compress. A feature of Bevy that an example needs has to be listed
in `Cargo.toml` here too. `wasm-opt` is not used, since the compressed module grew
by about 5 % with it.

## Publishing

`.github/workflows/pages.yml` builds `dist/` and publishes it with GitHub Pages on
every push to `main`. `Cargo.lock` decides which commit of `pert-ui` it uses;
`cargo update pert-ui` in this folder moves it to the latest. The repository needs
"GitHub Actions" as the source under Settings, Pages.

## WebGPU is required

Both Bevy and the UI are drawn with WebGPU. There is no WebGL 2 version, since
that lacks the storage buffers `pert-ui-wgpu` uses. The page asks the browser for
a graphics adapter first, and explains what is missing if there is none. Browsers
offer WebGPU only over HTTPS and from localhost.

## Differences from the desktop

- The event loop is continuous, since no thread can wait for UI deadlines.
- Copy, cut and paste do not work.
- Shortcuts use Ctrl, also on macOS.
- Browsers do not report what a key types without Shift. Letters and digits are
  derived, but shortcuts on shifted punctuation are not recognized.
- Touch input is not translated, and as on the desktop IME is missing.
