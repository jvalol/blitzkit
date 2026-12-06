# 0138 A night cloud is not a black one

**Status:** implemented
**Date:** 2026-12-06

## Goal

A sky that stands somewhere keeps the share of the fill its game asks for
where the world is between it and the sun, instead of keeping none of it.

## Why there is anything to fix

Spec 0135 took the fill out along with the sun. The reason was good: a deck
lit on one side and filled on both is a deck with no night on it, and the
dark half of xanadu's globe was wearing a full day's cloud.

Taken all the way it goes past the thing it was fixing. `fs_sky` multiplied
both of its terms by the shadow, so a cloud over the night side came out at
nought in every channel, under a sky whose own night colour is
`(0.055, 0.062, 0.085)` and over ground that keeps its fill and reads as
`(6, 16, 36)`. The only pure black in the frame was the weather.

Jake found it in a clip of his own, flying down to the arcade from 190 km
up: hard-edged ink shards scattered over a lit planet, following the shapes
of the cloud. `--clouds none` took every one of them away, and one deck at
a time said stratus and cumulus, the two whose shells the terminator
crossed in that frame.

## Behavior

**`Light::fill_in_the_shadow` says what a sky keeps**, nought to one, and is
nought unless a game sets it, so nothing drawn before this is drawn
differently. The fill a fragment has is `mix(fill_in_the_shadow, 1.0,
reaches)` of `Light::ambient`, where `reaches` is spec 0121's ball.

**Read only where a sky takes the sun's angle**, which is `push_sunlit` and
nothing else. A backdrop at the far plane has `Instance::sun` at nought, is
not lit by a world's sun and is not dimmed by its shadow, which is spec 0086
and is unchanged.

**Carried in the fourth of the ambient**, which was spare. A field of its
own in `SceneUniform` is four bytes and twelve of padding, and the fill and
the share of it that survives a shadow are one thought.

**What xanadu hands over is its night fill over this frame's**, in
`sky::shadowed_share`. A sky in the world's shadow is a sky at night, and
the fill at night is `sky::NIGHT_FILL`; the engine has one fill a frame and
it is the one at the eye, so the game divides and the shader multiplies
back. At noon that comes to 0.20, 0.22 and 0.31 of the fill per channel, and
one number has to stand for the three.

## Acceptance criteria

- A sky in the world's shadow keeps the share the game leaves it, and
  nothing when the game leaves
  nothing. — `renderer::asked::a_sky_in_the_world_s_shadow_keeps_the_fill_a_game_leaves_it`
- And a sky that takes no sun takes no night
  either. — `renderer::asked::a_sky_that_stands_somewhere_loses_its_fill_to_the_night`

### Verified by hand

- **The shards are gone from xanadu's terminator.** The same frame, the same
  build, the one number moved: the deck over the night side goes from
  `(0, 0, 0)` to `(22, 27, 40)`, which is a touch above the `(6, 16, 36)` of
  the ground under it and reads as cloud at night rather than as a hole.
  20,168 pixels of that frame are under 45 and 15,695 of them move, which is
  every one that the world's shadow touches.

  /Users/jake/Developer/blitzkit-project/stand 259262.08 293127.53 -105770.46 293129.06 8167.8 -46.3 931.4 --seed 123124 --radius 213451

## Out of scope

**The hardness of the edge.** `BLOCKED_SOFT` is 0.012 of the blocking ball's
radius, which on xanadu's 213 km world is a band under four written metres
wide, so the terminator on a deck is nearly a line. That is spec 0121's
number and the same one every wall at dawn uses, and widening it for a sky
alone is a second number for the same idea.

**One share for three channels.** The night fill is bluer than the day fill,
so a mean of the three is a touch warm at the blue end. A `vec3` would want
its own field and the difference is 0.20 against 0.31 of a fill that is
already the dark part of the frame.

**The fill being the eye's hour at all.** Every point on a globe has its own
hour and the engine hands one fill to the frame, which is the fault this
only patches at the two ends. Naming it is the whole of what is done here.
