# 0121 A light the world stands in the way of

**Status:** implemented
**Date:** 2026-12-01

## Goal

A directional light can be told that a ball stands in the world. A surface
the ball is between is not lit, whatever its own normal says.

## Why there is anything to fix

A game on a round world has two ways to make night and neither works.

**The shadow map cannot.** It is fitted to the scene's own bounding sphere,
which for xanadu's arcade is 225 metres across and gives a texel of 78
millimetres. Make the planet a caster and the bounds become its own 636
metres, every shadow in the building goes to a 300 millimetre texel, and the
map still has to hold a hemisphere of depth that is almost entirely the same
smooth curve.

**Turning the light down cannot either.** That is what xanadu does: the sun's
strength is the height of the sun over the *eye's* horizon, raised to a
power. It works for the ground under your feet and it is wrong about
everything else. A wall at midnight is unlit because the number is nought,
not because anything is in the way, so there is nowhere for the rule to come
from; and anything that is not near the eye gets the eye's night rather than
its own. A moon in orbit is the case that found it: lit by that light it goes
out when you walk into the shade, which is a moon with a lamp on a switch.

## Behavior

**A light may name a ball.** `Light::blocked_by` is a middle and a radius, or
nothing, and nothing is what every light has until it is told otherwise, so
no game drawn before this is drawn differently.

**A fragment is unlit when the ball is between it and the light.** The test
is the ray from the fragment toward the light against the ball: the light is
blocked when the ray meets it ahead of the fragment. Diffuse and specular
both go; the ambient fill does not, being the sky and not the sun, which is
the same line spec 0029 draws for shadows.

**It is one test and it answers four questions.** For a point on the ball it
reduces to the sign of `normal . to_light`, which is night. For a point above
the ball it is the sun below that point's own horizon, dip and all, which is
why a tower catches the sun before the ground does. For a surface facing a
sun that is under the horizon it is the planet, which is why a wall at
midnight is dark however it is turned. And for a body out on a ring it is an
eclipse.

**The edge is softened** over `BLOCKED_SOFT` of the ball's radius, which
stands in for the light having a width. A sun is half a degree across and a
hard silhouette is a line that sweeps over a wall at dawn.

## What it does not do

The ball blocks the sun. It does not block the lamps, which have their own
shadows per spec 0022, and it does not cast into the tracer's own lighting,
which runs from its own uniform block.

## Acceptance criteria

- A light with no ball named lights exactly what it lit
  before. — `lighting::tests::a_light_with_no_ball_is_the_light_it_was`
- A point on the ball's own surface is lit when it faces the light and dark
  when it does not. — `lighting::tests::the_ball_s_own_surface_is_its_own_night`
- A point over the ball keeps the light after the surface under it has lost
  it, by its own dip. — `lighting::tests::standing_higher_sees_the_light_longer`
- A point out past the ball loses the light only when the ball is between it
  and the light. — `lighting::tests::a_body_out_past_the_ball_is_eclipsed`
- The shader works it out the same way the CPU
  does. — `renderer::scene::tests::the_shader_and_the_blocking_ball_agree`
- And every shader sharing the scene's uniform block declares the same
  block, a field added to one having moved where the others thought
  everything after it
  was. — `renderer::scene::tests::every_shader_sharing_the_block_declares_it_whole`

### Verified by hand

- **Standing in xanadu's garden at dusk**, where the terminator has to cross
  the building rather than the whole world going out at once.

## The block is laid out in two files, 2026-12-01

Adding the field to `mesh.wgsl` and not to `shadow.wgsl` moved the shadow
pass's idea of where `light_view_projection` begins by sixteen bytes. Seven
of xanadu's blessed pictures changed, the clock and the frame readout among
them, which have nothing to do with the sun: that is what a uniform read off
by one looks like. The pictures caught it, which is what they are for, and
`every_shader_sharing_the_block_declares_it_whole` now says the block's own
fields and their order once for every shader that declares it.

## Out of scope

**A ball that is not a ball.** An ellipsoid, a ring, a second world. The one
shape here is the one a world is.

**Light bending round it.** No atmosphere on the terminator and no red at the
edge of an eclipse. The ball is opaque and the edge is a smoothstep.
