# 0147 — A surface the room does not light

**Status:** implemented
**Date:** 2026-12-10

## Goal

Let a game say that a surface is its own light and takes none of the room's,
so that fog stops paying for shading it cannot use.

## Why there is anything to fix

xanadu put steam over its baths on 2026-12-10 and Jake felt the frame rate
drop in a clip. Measured at his own pose, three interleaved runs of 300
frames: the room went from about 10 ms of GPU a frame to about 17, which is
past the 16.7 that a sixtieth of a second allows.

The steam added eight draws and 448 triangles. None of the seven milliseconds
is geometry.

It is `lit_surface`, which every fragment in the mesh pass runs: two ray
marches for the shadow, the sun's lambert and highlight, the lamp loop and
the spots. Steam is a hundred soft quads blended over half the frame, and it
uses none of that answer, because its colour is its own. It was paying the
full price of the room's light to throw the result away.

Nothing in the engine could say so. `glow` adds light to a surface and spec
0105 is clear that it is an addition: a lamp's glass is a lit surface with
light coming out of it. What was missing is the other thing, a surface that
is not lit at all.

## Behavior

`Instance::unlit` is the flag, `ROOM_LIT` nought and `ITS_OWN_LIGHT` one, and
`Scene::push_its_own_light` is the push that sets it. No shininess in that
signature, which is the signature saying what this is: a highlight is the sun
reflected and nothing here reflects.

In `mesh.wgsl` the branch sits after the picture is sampled, the cut applied
and the base colour taken, and before anything in the room is asked for.
What it returns is `base.rgb * glow`, the base, the normal and the way to the
eye, with no highlight and the sun's own colour unchanged, since spec 0102's
water reads that last to work out what a surface hands back.

The shadow trio moved down with it, from above the sample to below it. That
was already what the file wanted: the comment over spec 0047's cutout says a
discarded texel should cost the sample and no more, and until now it cost two
ray marches as well.

## What it measures

xanadu's baths at Jake's pose, median GPU over 300 frames, three interleaved
runs each: 17.5, 17.0, 16.0 ms before and 10.8, 11.0, 10.5 after, against
10.4, 9.3, 10.4 for the same frame with the steam taken out. The steam went
from about 7.2 ms a frame to about 0.6.

Not one pixel of it moved. The steam was already saturating, so the room's
light had been adding nothing to it that could be seen.

## Acceptance criteria

- a surface of its own light does not take the room's — `renderer::asked::a_surface_of_its_own_light_does_not_take_the_rooms`
- and every instance field the shader reads is one the layout hands it — `renderer::scene::tests::every_instance_field_the_shader_reads_is_in_the_layout`
- with the four bytes it costs accounted for — `renderer::scene::tests::an_instance_is_small`

## Out of scope

- An entry point of its own, the way water and the sky have one. That is a
  pipeline in every variant the mesh pass already keeps, against four bytes
  an instance for the flag.
- The ambient fill. A surface that is its own light takes none of that
  either, which is the whole of what the flag says; a game that wants the
  room's fill wants `push_glowing_textured` and is asking for a lit surface.
- Shadows cast by one. A glowing thing already throws nothing, per spec 0039,
  and this is a stronger version of the same thing.
