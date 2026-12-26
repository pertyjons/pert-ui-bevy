# Wishlist

## Show a Bevy render target inside a pert-ui component

- Requester: Voxel Galaga, 2026-12-26.
- **Status: Implemented in pert-ui-bevy 0.8.0** and pushed to `main` in
  [c989941](https://github.com/pertyjons/pert-ui-bevy/commit/c989941891663054fa7d93e77a2d6ecce77e5753).
- **Use case.** Voxel Galaga's sprite editor can now show a live 3D preview
  inside its side panel. The component controls clipping and stacking, so the
  editor no longer needs to position a camera viewport behind a transparent
  opening. The application still owns the camera and sizes its target in
  physical pixels.
- **Integration.** Register the camera's `Handle<Image>` with
  `PertUiExternalTextures::register` and pass the returned `ExternalTextureId`
  to `Painter::draw_external_texture`. Use `TextureUpdate::EveryFrame` for
  rotation or `TextureUpdate::OnRequest` with `mark_dirty` for occasional
  updates. Use `replace` to keep the ID when switching images and `unregister`
  to release the handle. See the [integration guide](README.md#a-camera-inside-a-ui-panel).
- **Rendering.** The GPU draws the prepared UI scene after the cameras and
  before the window composite. New camera pixels need no new UI paint.
  The CPU presenter and missing images supply transparent black, or opaque
  black with `ExternalTextureAlpha::Opaque`.
- **Verification.** Run `cargo run --example preview` to see the rotating cube
  in a rounded panel. Resize the window and press Space to pause or resume.
  The [demo](examples/preview/main.rs) ran on Linux and in Chrome with WebGPU.
  [GPU tests](src/tests.rs) verified same-frame camera updates, image
  replacement, resizing and device recovery without a new UI paint.
