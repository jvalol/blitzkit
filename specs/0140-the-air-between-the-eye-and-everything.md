# 0140 The air between the eye and everything

**Status:** implemented
**Date:** 2026-12-07

## Goal

A game can say what air the eye is standing in, and every solid surface it
draws is covered by that air over the distance to it. This is what puts a
horizon at the end of open ground instead of a cut edge.

## Behavior

`Scene::air_about_you(lends, a_metre)` names the air for a frame. `lends` is
the colour a metre of it gives and `a_metre` is how much of it there is per
metre. A surface `d` away is drawn as `mix(shaded, lends, 1 - exp(-d *
a_metre))`, with `d` the straight line from the eye, which per spec 0051 is
the length of the fragment's own position.

`a_metre` at or under nought is no air, which is what a scene starts at and
what `reset` puts it back to. So a game that has never called it draws what
it always drew, and one fading the air out as it climbs has one way to say
so rather than two.

It reaches `fs_main` and `fs_water`. Not the shadow or depth passes, which
are shapes with no colour in them; not `fs_sky`, a backdrop standing at the
far plane being the colour the air is heading toward anyway.

`lighting::air_covers` is the same sum in Rust, for a game that wants to
test what it asked for.

**One term where spec 0122 walks sixteen.** That one answers for a shell:
the column in front of a surface standing at its own radius, running away
from the eye to wherever the air ends, which crosses a lot of heights and
has to be marched. Asked about an ordinary surface it marches from that
surface away through the world, which is the air behind what you are looking
at. This one runs from the eye to the surface, and on a world whose air is
deep against what you can see of its ground that column is at one thickness
the whole way: the sum of it is then exactly `1 - exp(-d * a_metre)`, and the
cost is one `exp` a fragment against sixteen texture reads.

Where that stops being true is a ray climbing a real share of the air's own
height. Measured against a walked column: a ray climbing under a thousandth
of it is within 0.1 per cent, and one climbing a third of it comes out 40
per cent over. A game flying out of its own air is the case, and the game
owns that curve because it already has one.

**And it keeps no ball.** Spec 0122 needs the world's middle and its ground's
reach to know where the air is. This needs neither, so where the air stops is
the game's and the engine holds no second copy of it.

The scene uniform gains `air_near`, rgb and a per metre, at offset 176.
`light_view_projection` and everything after it move 16 bytes.

## Acceptance criteria

- The air about the eye is named for a frame and forgotten at `reset`, and is nothing until a game says so. — `renderer::scene::tests::the_air_about_the_eye_is_its_own_frame`
- Naming it draws no shell, and drawing a shell names no air about the eye. — `renderer::scene::tests::the_air_about_the_eye_is_its_own_frame`
- The one term is within a hundredth of the walked column where the ray barely climbs, and is over a quarter out where it climbs a third of the air. — `lighting::tests::the_air_about_you_is_the_column_you_walk`
- The shader's uniform block and the Rust struct hold the same fields in the same order. — `renderer::scene::tests::the_shader_and_the_ball_of_air_agree`
- The block is laid out where the GPU expects it. — `renderer::uniform_tests::the_scene_uniform_is_laid_out_for_the_gpu`

- A frame with no air about the eye is the frame it was. — `tests/pictures.rs`, all 29 of which pass untouched, none of them calling it.

## Out of scope

**The air's height.** A game hands over one thickness and this spends it over
a straight line. How that thickness came about, and whether it should thin as
the ray climbs, is the game's.

**The sky.** A cloud deck far enough off to want this is drawn through
`fs_sky`, which does not take it. On a world whose decks stand well inside
what the ground reaches that costs nothing; on one where they do not, the
deck will read nearer than the ground under it.

**Glass.** `fs_glass` is left alone. Glass in these games is a window a few
metres off, where the cover is a thousandth and the term would be noise.
