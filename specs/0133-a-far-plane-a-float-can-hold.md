# 0133 A far plane a float can hold

**Status:** implemented
**Date:** 2026-12-04

## Goal

A camera's far plane stands where it was asked for however far past the near
one it is, so a world with a sky a million times the near plane away has a
sky.

## Why there is anything to fix

Spec 0117 reverses the depth, and it does it by building the projection the
old way round and multiplying a small matrix onto it afterwards. The reason
is written beside `reversed_depth`: spec 0093's mirror shears the near plane
onto a pane of glass, and the algebra for that is written for depth nought at
the near plane, so shearing first and reversing after leaves that proof
standing.

The two are one matrix in real arithmetic. They are not one matrix in f32.

The forward projection carries `far / (far - near)`, which is one plus
`near / (far - near)`. Reversing subtracts one from it, so the far plane is
made of whatever survived storing a number a hair over one in a float that
steps by `2^-23` there. Past a ratio of about eight million the hair is finer
than the step. It rounds to nought, and there is no far plane at all; or it
rounds up to a whole step, and the far plane lands at `near * 2^23` whatever
`far` says. Which of the two happens turns on the last bit of a division, so
two worlds a metre apart in radius can differ.

xanadu's round world asks for a near of 0.1 and a far of 1,687,430, and got
the second one: the real far plane stood at 838,861 m. Its sky is hung at
876,814, which is past that, so a cap of the sky was clipped away. A cap of a
sphere centred on the eye, cut by a plane square to the view, is a disc about
whatever the camera is pointing at, and it moved with the camera because the
plane does. Nothing was drawn there, so what showed was the colour the frame
is cleared to.

Jake, flying at 30 km: *there's something black on the horizon*, and then,
with spec 0132's coast fixed and the band along it gone: *the black thing is
still there*. It was 33 degrees across and it sat wherever he looked.

## Behavior

**The projection is built reversed where there is no plane to shear onto.**
The same perspective with near and far handed over the other way round, which
is the matrix `reversed_depth` says it is: `near / (far - near)` and
`near * far / (far - near)` in the depth row instead of a number a hair over
one and the subtraction that was meant to take the hair off it. Both are small
numbers, and a float has exponent to spend on those.

**A camera with a clip plane is untouched.** It goes on shearing in the old
convention and reversing afterwards, for the reason `reversed_depth` gives. A
mirror's far plane is the room it hangs in, and the cancellation needs a ratio
of eight million.

**Nothing else about any picture moves.** At ordinary ranges the two
constructions agree to the last place or two, and where they differ the one
built reversed is the nearer of the two to the real answer: at a near of 0.1
and a far of 100 the depth row reads 0.001001001 against 0.0010010004, where
the arithmetic says 0.001001001001.

## Acceptance criteria

- A near of 0.1 and a far of 1,687,430 puts the far plane at the far plane,
  and the point xanadu hangs its sky at is inside it. —
  `camera::tests::a_far_plane_far_past_the_near_one_is_still_where_it_was_asked_for`
- A camera with no clip plane has the projection it had, to a part in a
  million. — `camera::tests::a_camera_with_no_clip_plane_is_unchanged`
- The reversal is still the whole of the difference at ordinary ranges. —
  `camera::tests::the_reversal_is_one_minus_the_depth_and_nothing_else`
- The near plane is still one and the far nought. —
  `camera::tests::projection_matches_wgpu_clip_space`

### Verified by hand

- Jake's own frame, shot before and after:
  `./stand -14993.50 29845.17 -10493.37 29846.71 8073.3 -35.1 653.1 --seed
  123124 --radius 213451`

## Out of scope

**How far a game should see.** This makes `far` mean what it says; it does
not say what to ask for. A ratio of eight million is still a depth buffer
spending its precision on nothing, and a game that wants both a near plane at
a hand's reach and a sky a thousand kilometres off is better served by moving
the near plane out.

**The mirror's own ratio.** Spec 0093's shear keeps the old construction and
so keeps the old limit. No mirror in any of these games is within four orders
of magnitude of it, and a mirror that ever is wants the shear redone in the
reversed convention rather than this patched.

**Depth precision.** Spec 0117 already says where that goes and why it falls
off with the distance rather than its square. Nothing here changes how finely
the buffer divides what is inside the frustum, only where the frustum ends.
