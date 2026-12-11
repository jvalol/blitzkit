# 0145 — Light of its own, and eaten by its picture

**Status:** implemented
**Date:** 2026-12-09

## Goal

Let one draw both give off light and be cut by its own alpha.

## Why there is anything to fix

A thing lit from inside takes `push_glowing_textured`. A thing eaten away by
its picture takes `push_cut`. Anything wanting both had to pick one, although
the instance has carried a glow and a cut side by side since spec 0132 and the
shader has applied the cut to every fragment it draws, whichever push put it
there. Only the way in was missing.

What asked is xanadu's foam: a sheet whose brightness is not its colour but
each bubble's own light baked into the paint, which has to dissolve into the
water at its edge rather than stop on a line. Nothing per-fragment knows how
far through that dissolve a place is, so the only handle left is which draw it
came in, and that handle needs a draw that can carry both.

## Behavior

`push_glowing_cut` takes what `push_glowing_textured` takes and a `Cut` as
well. Both go through the one private push, so there is a single place
deciding which bracket a thing with light of its own belongs in, and
`push_glowing_textured` passes `Cut::WHOLE`, which is the picture's alpha
untouched.

## Acceptance criteria

- a surface can give off light and be cut at once — `renderer::scene::tests::a_surface_can_give_off_light_and_be_cut_at_once`
- an instance is still small — `renderer::scene::tests::an_instance_is_small`

## Out of scope

- Any new field on the instance. The glow and the cut were both already there.
