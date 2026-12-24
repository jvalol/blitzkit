# 0159 Water gives back a mirror

**Status:** implemented
**Date:** 2026-12-23

## Goal

A body of water out of doors shows the sky, the bank and whatever stands
on it, by the angle you look at it, rather than a guess at the room.

## Behavior

Spec 0075's water shader says in its own comments that the reflection it
draws is *a stand-in until something draws what is actually above the
water*: the fill, a share of the sun and the highlight, which is right
for a pool in a room and comes out as milk under an open sky.

Spec 0091 already draws what is above the water. A game hangs a mirror in
the water's plane, as the arcade's pond does, and hands the water that
picture:

```rust
scene.mirror(&chain, on_plane, normal);
scene.water_glass(mesh, chain[0], &transform, tint, shininess);
```

[`Scene::water_glass`] is [`Scene::glass`] with a shininess, since water
carries the sun's own highlight and a mirror does not. **Which shader a
pane wears is the mesh's business**: a mesh made by `add_water_mesh` is
drawn by the water shader wherever it is drawn, the way it already is in
the mesh pass, so a pane of it is drawn by `fs_water_glass` and every
other pane by `fs_glass`.

`fs_water_glass` is `fs_water` with the picture in place of the guess:

- The picture is read at the fragment's own place on the screen, per spec
  0092, and never by a texture coordinate on the mesh.
- It is moved by how far the surface tilts there, which is the shaded
  normal against the one the derivatives give, in clip space and over
  `w`, so a ripple at your feet moves the reflection a hundred times what
  the same ripple moves a hundred metres off. `RIPPLES` is the scale, 0.5.
  At one the far bank came apart into stripes; under a quarter the water
  is a sheet of glass with a sheen on it.
- How much of it survives is the angle and nothing else: Schlick's
  fresnel, which is four parts in a hundred looking straight down and
  nearly all of it at grazing. The tint is the water's own colour and the
  other side of that mix, and none of it tints the picture.
- The rest is spec 0075's water unchanged, which is now written once and
  called twice: how deep the ray runs through the stuff, what comes up
  through it from a lamp below, and the air over it.

The tint's alpha is still what a metre of the water stops, per spec 0102,
and the alpha written is that deepened by the path and then mixed to one
at grazing. So a surface you look straight down into is as see-through as
it ever was, and one you look along is a mirror.

A pane whose mesh is water and whose game hung no mirror is simply not
pushed; the water is drawn in the mesh pass as before.

## Acceptance criteria

- `water_glass` carries the shininess a mirror's glass cannot. — `renderer::scene::tests::water_given_a_mirror_keeps_its_highlight`
- And hangs the pane the same way `glass` does. — `renderer::scene::tests::water_glass_hangs_a_pane_like_any_other`

### Verified by hand

- A water mesh with a mirror hung in its plane shows the sky and the far
  bank, broken by its own ripples, and is see-through where you look
  straight down into it. — xanadu's spec 0344: `./stand --layer 1 --fly`
  into Elysium and stand at the crossing.

## Out of scope

**What the mirror pass draws.** The picture is whatever the game put in
the scene, so a cloud the game draws is reflected and a cloud it fakes in
the sky's own shader is not.

**Blur with distance.** A real reflection softens as the water roughens;
this reads one texel wherever it is asked.

**More than the plane.** The mirror is a plane and the water is a
surface, so a wave high enough to reflect something the plane cannot see
reflects it anyway.
