# 0122 A ball of air

**Status:** implemented
**Date:** 2026-12-01

## Goal

A world can be given an atmosphere: a ball of air round a ball of ground,
drawn as one surface whose depth at every pixel is worked out from the ray
rather than stacked out of layers.

## Why there is anything to fix

xanadu's air is thirty-six nested spheres, each two sided, each carrying a
share of the column in its alpha. It reads well from the ground and from a
distance, and at the limb you can count the shells.

**Every shell draws its own edge.** A shell contributes nothing outside the
radius where the ray grazes it and its whole depth just inside, so each one
is a step. Thirty-six steps are thirty-six arcs, and no amount of care
inside a shell removes the edge at its own tangent.

**The amplitude falls as one over the count and the cost rises with it.**
Measured in xanadu at 1800 metres out: the GPU is 5.87 milliseconds with
thirty-six shells and 11.37 with a hundred and eight, which is 76
microseconds a shell. A 120 Hz frame has 8.33. The air is already about
half of the GPU and it is fill rate rather than triangles: thirty-six two
sided shells is seventy-two layers of blending over the planet's disc.
Enough shells to hide the banding costs several frames.

**So the layers go.** One surface, and the depth through the air at a pixel
is the integral along that pixel's own ray. No steps to see, one layer
instead of seventy-two, and the geometry falls from 294,912 triangles to
4,096.

Measured after, at the same 1800 metres out: the GPU is 5.16 milliseconds
against the 5.87 above, of which the readout's own overlay is 2.97. The
saving is about a fifth of what is drawn and was never the point; the
banding was.

## Behavior

**A scene may name one ball of air**: where its middle is, how far the
ground reaches, how far the air reaches past that, and a picture of what
the air is like at each height. `Scene::air` takes them and `None` is what
every scene has until it says otherwise, so nothing drawn before this is
drawn differently.

**And where the shell's own column stops**, as a share of the air's
height over the ground, which is nought for the ground itself. A game
with something of its own inside the air wants this: a cloud deck is a
surface partway up, and a shell drawn in front of everything lays its
whole column over that deck when only the part above the deck is actually
in front of it. xanadu's deck sits at 60 metres of its air's 168, which is
79% of the column behind it, and the planet came back with its weather
washed out of it. Jake, from a ring: *from orbit, clouds aren't visible*.

Where the shell's own surface stands needs no saying: the fragment is on
it, so the shader reads the radius off the fragment. That is also what
would let a game stack shells, though the engine orders a translucent
surface against its own two sides and not against another mesh, so two
shells either side of a deck cannot be told which way round to go.

**It is drawn as the air's own outer sphere**, and its depth is not its own
surface: the fragment works out where its ray enters and leaves the air,
cuts that at the ground if the ray meets it, and integrates along what is
left.

**One face of that sphere and not two.** What a fragment returns is the
whole column on its own ray, so a sphere drawn two sided lays the whole
column down twice. The first build of this was two sided, for the reason
a stack of shells had to be, and it read as a blue shroud with the planet
faintly behind it. The game hands over whichever face its eye will see:
from outside, the near one, which is in front of the ground and covers the
whole of the disc.

**The picture is the air by height**, one row, read at the height of each
sample: rgb is what that air lends and alpha is how much of it there is per
metre. It is the same picture a game would hand a stack of shells, read
continuously instead of once a shell.

**What comes out is a colour and a cover.** The cover is `1 - exp(-depth)`,
which is what a depth of air means and what a stack of alphas was
approaching. The colour is the tint each sample lends, weighted by its own
share of the depth, so a ray that grazes the top is the colour of the top
and one that goes to the ground is mostly the colour of the bottom.

**The only light on it is whether the world is in the way**, per spec 0121,
tested at each sample's own place inside the integral. Nothing else: no
ambient, no diffuse, no sun's own colour. What colour daylight makes the air is the
game's, carried in the picture and the instance's tint, the same as it is
for every other thing a game hangs in its sky. The first build shaded it
again here, which put the scene's whole sun on top of a colour that already
had it: the planet went slate blue and its ground barely showed through
eight per cent of cover.

**At each sample and not once for the fragment.** It was once, on the
grounds that the air is thin against the distances spec 0121's test is
about. It is not: an atmosphere worth drawing is a fair share of its
world's radius, so the one place the question was asked at was the
sphere's own near face, a whole atmosphere's height in front of the
ground, and its terminator cut a clean arc across the planet's lit face.
Jake saw it as a shadow opposite the sun.

**And the air's terminator is twilight, where a wall's is an edge.**
`BLOCKED_SOFT` stands in for the sun being half a degree wide, which on a
wall is a band a few centimetres across; the sun goes on lighting a sky
long after it has left the ground, and on Earth civil twilight reaches
about six degrees past the terminator. `AIR_TWILIGHT` is a tenth of the
radius. It also buys the sampling: a hard edge crossed by sixteen steps
flips one whole sample's worth at a time, which drew the terminator as
sixteen concentric arcs, which is banding in the one spec that exists to
take banding out.

**Sampled and not solved.** A density that falls as a power of the height
left has no closed form worth having, so the ray is cut into `AIR_STEPS`
pieces. Sixteen, which at this thinness is under a thousandth of the column
against a hundred and twenty-eight, and is one pass rather than seventy-two.

## Acceptance criteria

- A scene with no ball of air named draws exactly what it drew
  before. — `renderer::scene::tests::a_scene_with_no_air_is_the_scene_it_was`
- The air is lit in one place, which both entry points that draw a surface
  ask. — `renderer::scene::tests::the_shader_and_the_ball_of_air_agree`
- The depth through the air is nothing along a ray that misses it, and most
  along one that grazes the
  ground. — `lighting::tests::the_air_is_deepest_where_the_ray_is_longest`
- It is the same depth whichever end of the ray it is measured
  from. — `lighting::tests::the_air_is_the_same_depth_either_way`
- A shell carries its own floor, and nought is still no air at
  all. — `renderer::scene::tests::a_scene_with_no_air_is_the_scene_it_was`
- The shader works it out the same way the CPU
  does. — `renderer::scene::tests::the_shader_and_the_ball_of_air_agree`

### Verified by hand

- **xanadu's limb from a ring**, which is where the shells could be counted.

## Out of scope

**Scattering.** No Rayleigh, no Mie, no sun's own glow through the limb.
What the air lends at a height is what the game's own picture says, which
is the same thing the shells were given.

**More than one ball.** One world, one atmosphere.
