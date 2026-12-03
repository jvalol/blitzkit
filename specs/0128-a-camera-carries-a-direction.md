# 0128 A camera carries a direction

**Status:** implemented
**Date:** 2026-12-02

## Goal

A camera looks the same way whether it stands at the origin or six hundred
kilometres out, so a game on a world the size of a world has a view that holds
still.

## Why there is anything to fix

A camera held `position` and `target`, two points, and the direction it looked
was the difference between them. Every matrix that mattered took that
difference: `view`, and `view_projection_from_the_eye`, which is what the GPU
is handed.

A first-person game sets that pair as `position + facing`, facing being a unit
vector. Near the origin the pair is exact. It is not a representation that
survives distance: f32 keeps a fixed number of digits, so a coordinate's step
is a share of its own size, and at six hundred kilometres the step is 6.25 cm.
A unit vector added to a number that size lands on that grid, and almost all
of the unit vector is gone before anything reads it back.

**Measured on xanadu's own orbit, instrumented and replayed from one of Jake's
clips.** Riding the moon's ring on a world of radius 213451, which puts the
eye around six hundred kilometres out and moves it 2,668 m a frame, the
direction the camera actually looked was off from the direction it was given
by a median of **0.70 degrees** over 200 frames, a worst of **1.87**, and a
different wrong number every frame, the eye landing somewhere new on the grid
each time. At the 60 degree field of view those are 13 and 34 pixels. A view
that moves 13 pixels at random every frame is the thing Jake reported: *there's
just a lot of jerking either the camera or the objects*. Both, as it turns out,
and neither: the whole frame shakes together, which is what makes it hard to
say which.

**Spec 0051 could not help.** It shifts the world so the eye is at nought
before the GPU multiplies anything, and it is right, but the aim was already
rounded away by then. A shift cannot put back digits that are gone.

**Walking never showed it.** At 4 m/s the eye moves 3.3 cm a frame, less than
one step of the grid, so the error is about a degree and *the same* degree
frame after frame. A constant degree of aim is a view pointed a little wrong,
which nobody can see. It is the changing that is visible, and only a fast
camera a long way out changes it.

## Behavior

**The aim is a unit direction, and it is the only account of where a camera
looks.** `Camera::aim` reads it. It is private, so it cannot be set from a
point near a far-off eye, and `position + target` is no longer a pair that can
disagree with itself.

**Three ways to use it.**

- `look_along(direction)` is the one a first-person game wants. The length does
  not matter, and a direction of nothing leaves the camera looking where it
  was rather than sending the view to NaN.
- `look_at(point)` is the same thing from a point, for a camera that orbits
  something. It reads the position, so set that first.
- `target()` gives a point one metre ahead, for reading. It is the lossy pair
  again, so nothing should aim with it.

**Moving the eye now keeps the direction, not the point.** This is the one
behaviour that changed rather than moving. A camera used to swing round to keep
its target centred when the position alone moved; it now carries on facing the
way it faced. Nothing leaned on the old rule: all 36 call sites in the engine,
in xanadu and in the fourteen games set the aim after the position, every
frame, so each aims itself afresh anyway. Six of them computed the position
*from* the target, and those now name the watched point in a local and look at
it afterwards.

**A mirror reflects the aim as a direction**, where it reflected the target as
a point. The two are the same reflection, the plane's translation cancelling in
`target - position`, and `up` was already done this way for the reason stated
beside it: moved as a point it would tilt the image by however far the glass is
from the origin.

## Acceptance criteria

- An aim set as a direction is that direction at the origin and two thousand
  kilometres out. — `camera::tests::an_aim_survives_a_long_way_from_the_origin`
- A thing dead ahead lands in the middle of the picture through the matrix the
  GPU is handed, at any distance from the
  origin. — `camera::tests::the_eyes_own_matrix_keeps_the_aim_a_long_way_out`
- Moving the eye alone keeps the way the camera looks, and what it was looking
  at slides off. — `camera::tests::moving_the_eye_keeps_the_way_it_looks`
- Standing behind the glass twice is standing
  still. — `camera::tests::standing_behind_the_glass_twice_is_standing_still`

### Verified by hand

- The ride holds still. Run xanadu's orbit on a big world and watch it:
  `./orbit --seed 123124 --radius 213451`. Before this the view shook every
  frame.

## Out of scope

**The world-space `view` matrix and the frustum built from it.** Both still
take the position as it is, and at six hundred kilometres its own 6.25 cm step
is in them. That is a quantisation of where the camera is rather than of which
way it looks, so it moves everything together by centimetres instead of turning
the view by degrees, and nothing has reported it. If culling at that distance
ever misbehaves, this is the next thing to read.

**Where the far plane is put.** xanadu sets it to exactly the corner of its own
star box, with no clearance at all, and the stars come and go. That is a
separate fault in a separate repo and this does not touch it.
