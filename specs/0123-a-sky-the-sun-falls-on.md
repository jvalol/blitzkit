# 0123 A sky the sun falls on

**Status:** implemented
**Date:** 2026-12-02

## Goal

A sky that is a surface at a place can take the sun's own angle, so a cloud
deck on a round world has a lit side, a terminator and a dark limb, where a
backdrop round the eye still takes none.

## Why there is anything to fix

Spec 0086 took the lambert off a sky and was right to. A dome drawn round the
camera shaded like a solid wears its own terminator as a hard edge across the
sky, and xanadu had that edge over its garden; it was read as a fault in the
storm's picture four times before anybody turned the sun off and watched it
go.

**But a shell on a world is not a dome round your eye.** Spec 0099 already
tells the two apart, because a shell can be below you and a backdrop cannot.
A cloud deck over a globe stands somewhere. The sun reaches one side of it and
not the other, exactly as it reaches one side of the ground under it.

Drawn with no lambert at all the deck is white from limb to limb while the
ground beneath it dims into the terminator. Measured at xanadu's orbit pose:
the ground's own albedo is about 0.2, which is grass, and the brightest
lambert on the visible disc is about 0.31, so the ground lands near 0.06 while
the cloud over it stays at 1. Fifteen to one, where the real ratio is four or
five. Jake, from a ring: *the globe is almost entirely covered with that
layer*, then *do the ground brightness*. The ground was never the thing that
was wrong.

## Behavior

**An instance says how much of the sun it takes**, nought to one, as
`Instance::sun`. Nought is spec 0086 and is what every sky in every game had
before this, so not one pixel of any of them moved.

**A share and not a flag.** Cloud is lit by the sky as well as by the sun, so
a game that wants two thirds of one and a third of the other can say so.

**It is read where a sky is drawn and nowhere else.** `fs_main` works the sun
out from the fragment either way, so the field says nothing at all about a
solid surface. That is the same bargain spec 0122's `air` strikes.

**Pushed by `Scene::push_sunlit`**, which is `push_cut` plus the share and
minus the shininess, since a sky takes no highlight whatever it is handed. Its
own push rather than a parameter on `push_cut`, for the reason `push_cut` gives
about `push_surface`: that one is called by name all over sixteen games and the
share of the sun they want is nought.

**The sun's own term and none of the rest of a surface's.** The lambert
`fs_main` works out, the light's colour and strength, and spec 0121's test for
whether the world itself is in the way, which is what gives a shell its night.
Not the shadow map, not the lamps, not the highlight: each of those was one of
spec 0086's ways for a sky to come out in patches, and a cloud deck is a
hundred metres of nothing away from all three.

**Spec 0121's band and not spec 0122's.** `BLOCKED_SOFT`, because a deck is a
surface and not a column of air: where it crosses into the planet's shadow it
goes out the way the ground does rather than holding a twilight.

**What a game hands in changes with it.** A deck drawn under `ambient` alone
is a thing that cancels the fill to land on a colour the game chose, which is
what xanadu's `gives_off` does. A deck the sun falls on is a surface, so what
it is handed is divided by the light that will land on it square on instead,
or the lit face is four times brighter than it was and clips to white.

## Acceptance criteria

- A sky pushed any other way takes none of the
  sun. — `renderer::scene::tests::a_sky_takes_none_of_the_sun_unless_it_asks`
- And one that asks carries what it asked for,
  clamped. — `renderer::scene::tests::a_sky_takes_none_of_the_sun_unless_it_asks`
- The sun is put on a sky in one place, inside the one entry point that draws
  one. — `renderer::scene::tests::the_sun_is_put_on_a_sky_in_one_place`
- It asks spec 0121's question, which is read in three places and not
  two. — `renderer::scene::tests::the_shader_and_the_blocking_ball_agree`
- Every per-instance field the shader reads is one the layout hands
  it. — `renderer::scene::tests::every_instance_field_the_shader_reads_is_in_the_layout`
- An instance is still small, and the field is where the layout says it
  is. — `renderer::scene::tests::an_instance_is_small`

### Verified by hand

- **xanadu's globe from a ring**, which is where the cloud had no day on it.

## Out of scope

**Lighting the backdrop.** Spec 0086 stands. A dome round the eye takes
nought, and that is the default.

**Two sides of a deck.** What a fragment gets is its own normal, so the
underside of a shell is lit by the sun under the world rather than by the
light coming through the cloud. A deck thick enough for that to matter wants
scattering, which spec 0122 also leaves out.

**Shadowing the ground with the cloud.** A deck does not darken what is under
it. That is the shadow map's job and a sky is not in it.
