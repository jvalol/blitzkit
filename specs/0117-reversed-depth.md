# 0117 Reversed depth

**Status:** implemented
**Date:** 2026-11-30

## Goal

Two surfaces laid a centimetre apart stay two surfaces however far away you
get. Before this they stopped being two at a couple of hundred metres, which
is nothing in a game with a horizon in it.

## Why there is anything to fix

Jake, flying over xanadu's village: there is stippling on the path to and the
floor of the village from a view high up.

The street stands 3.5 cm over the field it is laid on, which is
`village::TRACK_UP` at one and a half centimetres above nought against the
field's own ground at `-field::DROP`. The engine already knew what that
costs. `Depth::fights_past(0.035)` answered 242.3 metres, and
`resolves_at(250.0)` answered 3.73 cm, which is wider than the street stands
proud. The pictures walked straight through it: whole at 200 metres, half
eaten at 248 with the west end of it gone to grass, and gone altogether at
260, the village standing on a lawn.

242.3 metres is the same number at every height, which is the part worth
noticing. The far plane out there grows with how high you fly, 3150 metres at
120 up and 6825 at 260, and the distance at which a gap stops resolving does
not move with it at all, because with a near plane of 0.1 the far plane
barely enters the sum.

**What a plain depth buffer spends its range on.** The stored depth is
roughly one over the distance, so nearly the whole of a long view is crowded
into the last sliver before one. A float32 there steps by two to the minus
twenty fourth and no finer, because an exponent that cannot go up is an
exponent that buys nothing. Hence precision falling off with the square of
the distance.

Turn it over and the crowd sits against nought instead, where a float has an
exponent to spend and its step shrinks with the value. The two effects very
nearly cancel: precision falls off with the distance rather than its square,
and the near plane drops out of the arithmetic entirely.

This only works in a float depth buffer, which is usually the obstacle and
was already true here: [`FORMAT`] has been `Depth32Float` since spec 0009.

## Behavior

**The projection ends at one and starts at nought.** `Camera::projection`
puts the near plane at 1 and the far plane at 0. The depth state compares
`GreaterEqual` and the scene's buffer is cleared to `depth::CLEAR`, which is
0. Those three are one decision and a pair of them that disagrees is a frame
where nothing passes the test or everything does, so the clear lives in
`depth.rs` beside the compare rather than at the call site.

**A matrix after the fact and not a projection built reversed.** Swapping the
near and far arguments to the perspective gives the same matrix, and
`sheared` is why that is not enough. Spec 0093 shears the near plane onto a
mirror's glass, and the algebra it does that with is written for depth nought
at the near plane. So the shear happens in the old convention and
`reversed_depth` is applied after it, which leaves that proof standing and
still lands the glass on the near plane, now 1 rather than 0.

**What the buffer can tell apart.** `Depth::resolves_at` is now
`ULP * z * (1 - z / far)`, and `ULP` is a share of the value held rather than
an amount of depth: two to the minus twenty third, the step for a float just
over a power of two, taken rather than the minus twenty fourth because the
coarser of the two says a gap fights sooner than it does rather than later.

It is no longer a line that only rises. The buffer is at its coarsest half
way to the far plane and gets finer again past that, so `fights_past` returns
the nearer of two distances and a gap now has a band it fights in rather than
a point it fights after. A gap wider than `widest` never fights anywhere and
`fights_past` says so with an infinity, which used to be a failure and is now
an answer.

**`widest` is half way out and not at the far plane**, that being where
`resolves_at` peaks, and it is read off `resolves_at` rather than written out
so the two cannot drift.

**What the shadow maps do is unchanged.** `shadow.rs` builds its own
projections and does not go through `Camera`, so the shadow pipelines, the
comparison sampler and `shadow::POINT_CLEAR` all keep the plain convention.
A reversal would buy an orthographic map nothing anyway.

**Three places that read depth had a sign in them.**
`contact::linear_depth` and its copy in `mesh.wgsl` turn a stored depth back
into metres and now add the near plane where they took the depth off the far.
`outline.wgsl` nudges an edge toward the camera and now adds where it
subtracted, toward the camera being up.

## What it buys

Taken off the engine's own `Depth`, at the camera xanadu flies with:

| | before | after |
| --- | --- | --- |
| what it resolves at 250 m | 37.3 mm | 0.029 mm |
| across the arcade's hall, 16.6 m | 0.164 mm | 0.00165 mm |
| the widest gap that can fight, from 260 m up | 203 mm | 0.203 mm |
| where the village street starts to fight | 242.3 m | never |

**What it costs is nothing measurable.** It is the same matrix multiply, the
same format and the same number of samples. No pass was added and none was
taken away.

**One picture moved**, out of the engine's twenty nine.
`a-pool-answers-the-angle` had a one pixel cream line along the far edge of
the water, which is the floor beneath winning a row it should have lost: the
floor's far edge projects below the water's, so between the two shoulders
there is no floor to see. The line is gone and the reference is re-blessed.
Nothing else in either repository moved, which is the point. The reversal is
not meant to change what is drawn, only which of two surfaces wins where the
buffer could not say.

## Acceptance criteria

- The near plane lands at one and the far plane at nought. —
  `camera::tests::projection_matches_wgpu_clip_space`
- And the reversal is the whole of the difference, with the picture and the
  w untouched. — `camera::tests::the_reversal_is_one_minus_the_depth_and_nothing_else`
- The clear and the compare agree with each other. —
  `renderer::depth::tests::what_the_buffer_is_cleared_to_is_the_far_plane`
- What the buffer resolves grows with the distance and not its square, and
  comes back in again on the way to the far plane. —
  `renderer::depth::tests::what_the_buffer_resolves_grows_with_the_distance_and_not_its_square`
- Across the arcade's hall it resolves under two microns, where it resolved a
  seventh of a millimetre. —
  `renderer::depth::tests::the_buffer_resolves_under_two_microns_across_the_hall`
- The widest gap that fights is the one that only fights half way out, and
  anything wider never fights. —
  `renderer::depth::tests::the_widest_gap_that_fights_is_the_one_half_way_out`
- A gap and the distance it fights past are still each other backwards. —
  `renderer::depth::tests::a_gap_and_the_distance_it_fights_past_undo_each_other`
- A mirror's own glass still lands on the near plane, and what is behind it
  is still clipped. — `camera::tests::the_clip_plane_lands_on_the_near_plane`,
  `camera::tests::what_is_behind_the_glass_is_clipped`
- The ends of the contact march's buffer are still the camera's planes. —
  `contact::tests::the_ends_of_the_buffer_are_the_planes_of_the_camera`
- A pair in one plane still sorts above a pair that only just fights, at the
  new size. — `renderer::coplanar::tests::one_plane_sorts_above_a_pair_that_only_just_fights`

### Verified by hand

- **The village street from the air in xanadu.** `--fly --pose
  -74.85,248,-10,1.6,0,-85,510` is the frame that was half eaten and is now
  whole, and `-45,260,-5,1.6,0,-80,510` is the one where the street had gone
  entirely.
- **A mirror.** The hall of mirrors is the only thing in these repos that
  uses `clipped_at`, and a seam down the middle of a pane is what a wrong
  shear looks like.
- **An outline.** Spec 0046's wireframe traces colliders that agree with the
  walls they are drawn over, so a sign flip here puts every outline behind
  its wall rather than in front.

## Out of scope

**An infinite far plane.** Reversed depth makes one practical, since the far
plane stops being what holds the precision together, and nothing here wants
one yet.

**The shadow maps.** Said above and repeated here so it is not filed as a
gap.

**A smaller near plane.** The near plane no longer buys or costs anything in
`resolves_at`, which is an argument for lowering it and not a reason to.
Nothing has asked.

[`FORMAT`]: ../src/renderer/depth.rs
