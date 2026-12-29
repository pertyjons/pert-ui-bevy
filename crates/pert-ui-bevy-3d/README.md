# pert-ui-bevy-3d

An experiment: a [`pert-ui`](https://github.com/pertyjons/pert-ui) interface as
solid entities in a 3D Bevy scene. Components become entities, drawing commands
become meshes with height, and the pointer works through any camera angle.

```bash
cargo run -p pert-ui-bevy-3d --example farseed_3d               # the panels of Farseed
cargo run -p pert-ui-bevy-3d --example farseed_3d -- --market   # another page
```

Drag with the right button to turn the panels, hold Ctrl and scroll to come closer,
hold E or Q to pull the layers apart or push them together, and press R to start
over.

It has no keyboard input, flat text, and no rounded clipping of groups. The crate
documentation lists the limits, and
[plans/solid-3d-plan.md](../../plans/solid-3d-plan.md) what comes next.
