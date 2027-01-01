# 0172 A frame carries five clouds

**Status:** implemented
**Date:** 2027-01-01

## Goal

Spec 0157 let a frame carry four clouds and drop the rest, on the
grounds that a frame which quietly grew a pass is worse than one which
quietly loses a cloud. That is still the right trade. Four was the
wrong number for the game that asked for it.

## Behavior

`MOST_CLOUDS` is five. `Scene::push_cloud` keeps the first five of a
frame and drops the rest, as before.

Xanadu hangs three sky decks and a weather body, which is four, and the
glitter over its bridge's growing edge is the fifth. It was being
dropped. Because `push_cloud` says nothing when it refuses, the fault
showed up as a sky deck going missing for the six seconds a span winds
out, and nobody caught it in the six weeks the glitter has existed. It
surfaced only when that game made the glitter stand all the time, and
twenty of its picture tests moved at once: the zenith by 24%, a pond's
reflection by 22%, the sun and the moon behind cloud by 19% each.

## What it costs

Nothing for a frame that carries four. The walk runs
`min(how many this frame carries, CLOUDS)` steps a sample, so the array
being longer costs only the frames that fill it, and those pay for one
more shell test a sample.

## The number is said twice

A shader cannot read a constant out of Rust, so `MOST_CLOUDS` is
written again in `res/shaders/cloud_body.wgsl`, once as `CLOUDS` and
once as the array's size. `both_passes_are_told_every_cloud` is what
holds the copies together, and it held a third copy of its own: it
compared the shader against a literal four rather than against
`MOST_CLOUDS`, so this change failed there with the shader already
correct. It reads the constant now.

## Acceptance criteria

- Five clouds are kept and a sixth is dropped. —
  `renderer::scene::tests::a_frame_holds_most_clouds_and_no_more`
- The shader's array and its own count are both `MOST_CLOUDS`. —
  `renderer::cloud::tests::both_passes_are_told_every_cloud`

## Out of scope

Telling the game that a cloud was refused. A return value or a log would
have caught this in a day, and it is a change to a call every game makes
every frame. Worth doing; not here.
