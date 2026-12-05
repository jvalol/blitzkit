# 0134 A mask with a colour in it

**Status:** implemented
**Date:** 2026-12-04

## Goal

A mask tints the surface it is laid over as well as cutting it, so one mesh
can change colour across its face along a line no triangle edge decides.

## Why there is anything to fix

Spec 0132 gave a surface a second picture read by direction, and said in its
own out-of-scope that a mask decides whether a fragment is there and not what
it looks like. A surface wanting two colours either side of a line was two
draws.

xanadu is where that stopped being true. Its near ground is one mesh per kind
and a mesh's edge is a triangle's edge, so grass met sand along a sawtooth.
The building stands on the ground ball's own pole, where a quad is 42 metres
out from the building by 3.5 across it, so the sawtooth is a comb of slivers
rather than a stair you could mistake for a coast. Jake, with a clip taken
from over the water: *there's still weird triangles*.

The map that answers the question was already bound to that draw. It is read
by direction, it says what kind of ground is at a place, and the shader was
sampling it, taking its alpha and throwing its colour away.

## Behavior

**`fs_main` multiplies the surface by the mask's rgb.** `read.rgb *
masked(in).rgb`, one sample doing both jobs. The colour is per fragment where
the instance's own tint is per draw, so a run can change colour across itself.

**A draw with no mask binds a plain white one.** 1x1, 255 in every channel,
built beside the flat bump before the first upload. Not the flat bump, which
the two shared while only the mask's alpha was read: a normal is 128, 128,
255, and binding it here is a lilac wash over every surface in every game on
this engine. White multiplies by one, so everything drawn before the mask
existed is unchanged.

**The mask is read as a colour, not as data.** Its view is the sRGB one,
unlike the bump beside it, because a mask's rgb is a colour somebody wrote
and its alpha was never touched by sRGB either way.

**`fs_cutout` still reads the alpha alone.** A shadow and a depth prepass are
a shape and have no colour.

## Acceptance criteria

- A draw with no mask comes out the same frame as a draw under a white mask, so
  the no-mask default is white and not the bump. — `renderer::asked::a_mask_tints_and_no_mask_tints_by_one`
- A grey mask draws darker than a white one. — `renderer::asked::a_mask_tints_and_no_mask_tints_by_one`
- A run under a mask has holes in it whatever its own picture says, which spec
  0132 holds and this does not move. — `renderer::asked::a_mask_makes_a_run_cut_out`

### Verified by hand

- The near ground's sawtooth is gone: stand on xanadu's round world where
  grass meets sand and look along the line. `./stand -271.42 -1.34 2.63 0.21
  -97.0 -28.7 654.6 --god --sky fair` is the pose the comb was reported from.

## Out of scope

**What the mask is of.** The engine multiplies by it. Whether that number
means a colour, a shadow or a stain is the game's business, and xanadu's spec
0169 is one answer.

**The grain under it.** A mask tints what the texture drew; it does not
choose the texture. A surface whose *pattern* has to change across its face
is still two draws, and xanadu's ground still switches grain at a triangle
edge even now its colour does not.

**The bump.** Still read as data, still flat by default, still its own
picture. Only the mask changed.
