# `pert-ui-bevy-3d` — Solid 3D plan

## Goal

Show a `pert-ui` interface as entities in a 3D Bevy scene, without drawing a
picture of it first: each component an entity below its parent, each drawing
command a mesh with a height, lit by the lights of the application. `pert-ui`
keeps layout, state, text and hit testing, in two dimensions.

The crate is an experiment in `crates/pert-ui-bevy-3d`, and is not published. It is
a crate of its own, so that 2D applications do not build Bevy's PBR renderer.

## Status

An interface can be seen and used in 3D through the public API of `pert-ui`.
`cargo run -p pert-ui-bevy-3d --example farseed_3d` shows all pages of Farseed, and
`--example controls` the ordinary controls.

| Part | How it works today |
|---|---|
| Tree | One entity for each visible component with a box, keyed by its inspection ID. `SolidUi::entity` finds it, for things of the application. |
| Owner of a command | A guess: the smallest component around it. See below. |
| Height | A command lies on the highest thing it covers. A border alone covers only its edges. Popups start 40 pixels up. |
| Forms | Chamfered plates, raised borders, half tubes for arcs, prisms for triangles. Buttons are thicker than panels. |
| Text, vectors, images, external textures | Flat unlit pictures with smaller copies for a distance. |
| Material | An own one, for Bevy's lighting, clips and gradients. Gradients follow `pert-ui` for each pixel. |
| Clips | Plates and pictures are cut to straight clips, and a plate takes the corner of a rounded one. The shader does the rest. |
| Shadows | Those of the lights. A shadow with a light color becomes a glow. |
| Updates | Only meshes whose form, color or place differs are touched. A static interface costs no paint, query or upload. |
| Pointer | A ray from the front hits a mesh where no straight clip hides it, or the plane of the canvas, and is taken back to the plane of the interface. A drag goes on in the plane it began in. |
| Mouse, touch, keyboard, input method, cursor | From the window of a `SolidCamera`. `SolidInputState` tells the application what it may use. The first finger is the pointer. A pinch on a touchpad is passed on where Bevy reports it. |
| Hiding | While the canvas is hidden or missing, the interface counts as occluded: timers run, but it neither paints nor has focus. |
| Waking | A thread wakes a reactive application at the deadlines of the interface. |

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
large one. The material therefore adds its place in the drawing order to the depth
that Bevy sorts by, times the size of the whole interface. That keeps MSAA, unlike
order-independent transparency. What is left:

- The interface comes after every other translucent thing in the scene, also those
  in front of it. Sorting inside the render phase, with one place for the whole
  interface, would fix that and the order from behind.
- The opacity of a layer applies to each mesh in it, where `pert-ui` fades the layer
  as one picture. Overlapping things in a faded layer show through each other.
- A see-through panel shows the things behind it, but they are not blurred.

## 3. Clipping

A mesh can have two rounded clips that reach it, which no page of Farseed exceeds.
A ray still hits what only a rounded clip hides.
A mesh that the shader cuts casts no shadow, and no mesh is part of Bevy's depth
prepass, so effects that need it, such as ambient occlusion, do not see the interface.

## 4. Text

Text is a picture at the scale of the host's viewport, so it blurs up close and
lies flat. Letters with depth need outlines, but a scene has only coverage. The
examples use a fixed scale of 2. In order:

1. Choose the scale of the viewport from the distance to the camera, in steps.
2. Distance fields from the coverage, which stay sharp closer up.
3. Outlines from `pert-ui`, extruded for large headings only. It is a second wish
   for `pert-ui`, and small text has too many triangles for it.

Vectors have their paths in the scene already, so charts and icons can get depth
before text does.

## 5. Speed

A release build on an Intel UHD 770 at 1600x1000 with 4x MSAA and one shadow map
took 11 to 12 ms for each frame of the planet page, and 8 to 10 ms without shadows.
The scene without the interface took 4 ms. Bevy's four default shadow maps made it
20 ms. Other programs were running, so these are hints. To do:

- Batch: a mesh for each form and size, and a material for each color and place in a
  gradient, prevent instancing. A unit plate that a shader stretches would let most
  of the interface be one draw.
- An update takes 0.5 to 1.2 ms on the processor, and three quarters of it is the
  tree query. Components are only asked what they are when they are new, are shown
  again or have moved to another parent.
- `Stack` compares each command with all before it. Fine for hundreds of commands,
  not for tens of thousands.

## 6. Also missing

- Input in the order it arrived. Bevy has separate queues for the mouse, touches and
  the keyboard, and each is emptied in turn, so typing and a click in the same update
  can swap places. `WindowEvent` of `bevy_window` has them in one queue, which one
  system should read.
- `HostImeSession` of `pert-ui`, in place of the own `Composition`.
- Accessibility.
- Gestures with several fingers, and scrolling by dragging one. `pert-ui` has one
  pointer.
- The names of what is under a pointer that is not the mouse, for controllers.
- Several interfaces at the same time. There is one `SolidUi`.
- A look at `wasm32`, macOS and Windows. The library compiles for `wasm32`, but none
  has been run.

## 7. Wishes for `pert-ui`

In order of what they would give:

1. The inspection ID behind each command (step 1).
2. Outlines of glyphs, for letters with depth (step 4).
3. A key for a vector that also covers whether it is filled or drawn as a line.
   `VectorGeometry::content_key` covers the path, so hits have to be compared.
4. The presentation layer of a component as a type. Today it is a text among the
   inspection properties, and this crate depends on its name to raise popups. It also
   takes the most expensive query to get.
