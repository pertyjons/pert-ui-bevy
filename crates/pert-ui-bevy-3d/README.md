# pert-ui-bevy-3d

An experiment: a [`pert-ui`](https://github.com/pertyjons/pert-ui) interface as
solid entities in a 3D Bevy scene. Components become entities, drawing commands
become meshes with height, and the mouse, touch, the keyboard and input methods work
through any camera angle.

```bash
cargo run -p pert-ui-bevy-3d --example farseed_3d               # the panels of Farseed
cargo run -p pert-ui-bevy-3d --example farseed_3d -- --market   # another page
cargo run -p pert-ui-bevy-3d --example controls                 # ordinary controls and a live camera view
```

Drag with the right button to turn the panels. In `farseed_3d`, also hold W or S to
come closer or go away, hold E or Q to pull the layers apart or push them together,
and press R to start over. The planet there is a mesh of the application that sits
on a component.

Text is flat. The crate documentation lists the limits, and
[plans/solid-3d-plan.md](../../plans/solid-3d-plan.md) what comes next.
