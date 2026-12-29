# `pert-ui-bevy-3d` — Solid 3D plan

## Goal

Show a `pert-ui` interface as entities in a 3D Bevy scene, without drawing a
picture of it first: each component an entity below its parent, each drawing
command a mesh with a height, lit by the lights of the application. `pert-ui`
keeps layout, state, text and hit testing, in two dimensions.

The crate is an experiment in `crates/pert-ui-bevy-3d`, and is not published. It is
a crate of its own, so that 2D applications do not build Bevy's PBR renderer.

## Status

The first step works: a mapping from 2D to 3D through the public API of `pert-ui`.
`cargo run -p pert-ui-bevy-3d --example farseed_3d` shows all pages of Farseed.

| Part | How it works today |
|---|---|
| Tree | One entity for each visible component with a box, keyed by its inspection ID. |
| Owner of a command | A guess: the smallest component around it. See below. |
| Height | A command lies on the highest thing it covers. A border alone covers only its edges. Popups start 40 pixels up. |
| Forms | Chamfered plates, raised borders, half tubes for arcs, prisms for triangles. Buttons are thicker than panels. |
| Text, vectors, images | Flat unlit pictures of the coverage. |
| Updates | Only meshes whose form, color or place differs are touched. A static interface costs no paint, query or upload. |
| Pointer | A ray hits a mesh, and is taken back to the plane through the transform of its component. A drag goes on in the plane it began in. |

## 1. Exact owners (needs a change in `pert-ui`)

A scene does not say which component a command comes from. In a prototype with a
patched `pert-ui`, the guess was right for 954 of the 962 commands on the seven
pages of Farseed. A wrong guess leaves the command in its right place, but it
follows the wrong component when that moves, and can get the wrong thickness.
Popups are guessed worst: 58 of 61 with one open.

The wish for `pert-ui` is one public way to paint that also returns the
inspection ID behind each command. The prototype needed about 20 lines for it,
where captured commands are composed. With it, `Tree::owner` disappears.

## 2. Transparency

Bevy sorts transparent meshes by their middle, which is wrong for a small thing on a
large one. The options:

| Option | For | Against |
|---|---|---|
| `OrderIndependentTransparencySettings` on the camera (today, in the example) | Right order, no work here | Excludes MSAA, so edges are jagged. Costs memory and time for each pixel. |
| `StandardMaterial::depth_bias` from the drawing order | Keeps MSAA | A render pipeline for each distinct value, and the order holds only from the front. |
| Own material that sorts by the drawing order | Keeps MSAA, exact from the front | More code, and wrong from behind. |
| Opaque panels, with only text blended | Fast, and nothing to sort but text | Changes the look of glass themes. |

Next step: try FXAA or SMAA after the ordering, since that could settle it without
new code here. Otherwise build the own material.

## 3. Clipping

- A straight clip cuts the box of a command. A cut side gets square corners, and
  its border follows the cut instead of leaving the picture.
- Arcs and triangles ignore their clips.
- Rounded clips around several components are ignored and counted in
  `SolidStats::unsupported`.

Bevy's PBR has no clip planes, so all three need a fragment shader: a
`MaterialExtension` with the clip box, its corners and its plane, which discards
what is outside. It should be shared with the own material of step 2, if that is
built. Discarding also has to apply to the shadow pass.

## 4. Text

Text is a picture at the scale of the host's viewport, so it blurs up close and
lies flat. Letters with depth need outlines, but a scene has only coverage. In order:

1. Choose the scale of the viewport from the distance to the camera, in steps.
2. Distance fields from the coverage, which stay sharp closer up.
3. Outlines from `pert-ui`, extruded for large headings only. It is a second wish
   for `pert-ui`, and small text has too many triangles for it.

Vectors have their paths in the scene already, so charts and icons can get depth
before text does.

## 5. Speed

On an Intel UHD 770 with a debug build at 1600x1000, frames took 35 to 60 ms while
other builds were running. The same setting gave 47 and 60 ms, so these numbers are
only a hint. Without the transparency order and shadows it was 28 ms. To do:

- Measure on an idle machine with a release build, CPU and GPU apart.
- Batch: a mesh for each form and size prevents instancing. A unit plate that a
  shader stretches would let most of the interface be one draw.
- `Stack` compares each command with all before it. Fine for hundreds of commands,
  not for tens of thousands.

## 6. Also missing

- Keyboard and text input. The 2D plugin owns that routing for the window.
- External textures, so views into a Bevy scene are empty.
- Sweep gradients get their mean color, and gradients with several stops are only
  sampled at the points of the mesh.
- Waking a reactive application for the deadlines of the interface.
- A look at `wasm32`, macOS and Windows. None has been tried.
