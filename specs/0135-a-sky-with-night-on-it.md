# 0135 A sky with night on it

**Status:** implemented
**Date:** 2026-12-04

## Goal

A sky that stands somewhere loses its fill as well as its sun where the
world is in the way, so the night side of a globe has night on its cloud.

## Why there is anything to fix

Spec 0123 gave a sky shell a lambert and spec 0121's ball with it, for the
reason written there: a deck drawn with no lambert at all is white from limb
to limb while the ground under it dims into the terminator, which reads as a
planet wrapped in cloud with no day on it.

Half of it was still white. `fs_sky` returns
`base * (ambient + sun_on_a_sky(..))`, and only the second term carried the
ball. The first is the scene's fill on every fragment the shell has, and a
deck's `base` is whatever daylight colour the game handed it, so the fill
alone put a full day on the dark half of the world.

Measured from 58 kilometres over xanadu, with the air and the ground taken
out in turn, the decks added twenty to thirty levels across the whole globe,
flat, with no lean toward the sun at all: +23 at the anti-sun limb against
+25 at the sunward one. The ground under them was correct, sitting at its
ambient the whole way across, which at that pose is right because the phase
angle is 151 degrees and the lit crescent is a sliver off the limb. What the
two came to together was a globe with a smooth gradient and no terminator
anywhere on it. Jake, from orbit: *the shadow of the earth doesn't seem to
match where the sun is.*

## Behavior

**`the_day_reaches_a_sky` is the ball asked once**, and `fs_sky` spends the
answer on both terms: `ambient * reaches + sun_on_a_sky(in, facing, reaches)`.
One call where there were two, since a shell lit on one side and filled on
both is a shell with no night on it.

**Only a sky that takes the sun's angle.** `in.sun` at nought returns 1.0 and
nothing changes. A backdrop at the far plane is spec 0086's, the stars behind
a world are not lit by that world's sun, and a shadow cast across them would
be a dark patch in the sky in the shape of a planet.

**And nothing at all without a blocking ball.** `the_world_in_the_way`
returns 1.0 when the scene names no ball, which is every game but xanadu on
its round world, so every sky this engine drew before is unchanged to the
bit.

## Acceptance criteria

- A sky that takes the sun goes dark where the world stands between it and
  the sun, with the sun itself turned off so the fill is what is measured. — `renderer::asked::a_sky_that_stands_somewhere_loses_its_fill_to_the_night`
- A sky that takes no sun is not dimmed by the same ball. — `renderer::asked::a_sky_that_stands_somewhere_loses_its_fill_to_the_night`
- The shader and `lighting::Light::reaches` still agree, and the ball is
  still read in three places. — `renderer::scene::tests::the_shader_and_the_blocking_ball_agree`

### Verified by hand

- `./stand -34535.13 30016.93 -33338.67 30018.47 -225.6 -32.7 130.7 --god --sky fair`,
  which is the pose this was reported from. The cloud's share of the night
  side falls from +23 levels to +0.8.

## Out of scope

**The air**, which is not this term and turns out not to be wrong either.
`the_air_along` tests the sun at each sample already. Drawn on its own at the
pose above, its lit share is 0.000 at the middle of the disc and 1.000 at the
sunward limb, and over the dark middle it darkens the ground it covers rather
than lifting it, 52 to 49. What it does leave is a bright ring round the
whole planet whatever the hour, because xanadu's air ball stands 1,680 metres
over a world of radius 3,183: the shadow behind a planet is the planet's own
width, so the outer third of the air's disc is outside it from every
direction. That is a thickness, not a fault.

An earlier reading here said the air lent 27 levels where it should lend
none. That was a band of samples averaged across the disc at a fixed
distance along the sun's axis, and the ends of each band reach past the
planet into the lit ring. The number was the ring, not the middle.

**What colour a deck is.** The engine multiplies by what the game hands over.
xanadu works its sky colour out at the eye and gives one answer for a whole
planet's worth of cloud, which is right standing in the garden and wrong from
orbit; this dims that colour where the sun cannot reach, and does not make it
a different colour in different places.

**How dark is dark.** The fill goes to nothing on the night side, so a cloud
there is black where the ground under it keeps the scene's ambient. That is
the ambient being the sun's own scattered light on a shell that is made of
daylight, and a night sky lit by something other than its sun is a thing no
game here has asked for.
