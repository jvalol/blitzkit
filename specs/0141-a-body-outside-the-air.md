# 0141 A body outside the air

**Status:** implemented
**Date:** 2026-12-07

## Goal

A game can say that a mesh stands outside the air it named rather than
behind it, so a moon is a moon and not a patch of haze.

## Behaviour

`Renderer::add_airless_mesh` marks a mesh at the upload, beside
`add_water_mesh` and `add_sky_mesh` and for the same reason: it is a fact
about the mesh rather than about one copy of it. A mesh so marked is drawn
by `fs_airless` instead of `fs_main`, which is the same surface with spec
0140's air left off the end. Nothing else about it moves. It is depth
tested and depth writing, it is in the cut-out prepass, it takes the sun,
the lamps, the shadow map and the bump map, and a hill in front of it cuts
it off.

**Because spec 0140's haze is a depth and some things have no air in front
of them.** `fs_main` ends on `1 - exp(-d * a_metre)` of the colour a metre
of air lends, which closes at about two and a half kilometres on xanadu's
settings. Anything beyond that is drawn as the air and nothing else. Spec
0188 found the sun that way, 12,147 metres out, and xanadu's moon stands
5,880 metres from a garden, where the sum covers 0.998 of it.

**Where spec 0099's shell is the other answer, and is not this one.**
`add_shell_mesh` leaves the haze behind as well, because `fs_sky` never had
it. That is the right trade for a sun: a disc past one in every channel
wants no lambert on it, and the shell buys the deck ordering besides. It is
the wrong trade for a body. `fs_sky` lights a surface with
`abs(dot(facing, to_light))` times a share the instance carries, which is
no terminator, no highlight and no shadow, and the share is nought unless
the game set one. Measured on xanadu's moon at midnight against a night sky
of 15, 30, 61: hazed it draws 22, 36, 61; as a shell 35, 42, 66, a flat
blue disc with the seas on it and no shading anywhere; with the air off,
96, 95, 104. The shell is a quarter of the way and it is flat.

**A pipeline and not an instance field.** `fs_main` is split into
`a_solid_here`, which takes whether the air is drawn over it, and two entry
points one line each. The branch is one way for every fragment of a draw,
so nothing is decided per pixel, and `Instance` is unchanged: the
alternative was four more bytes on every cube in a scene of sixty four
thousand for a thing two meshes use, which is the argument `add_water_mesh`
already writes down.

**Three pipelines and not one.** The mark gets the mesh pass's own states
and each of spec 0018's two see-through ones. Every body anybody has wanted
outside the air so far is opaque, so the pair is there for the sky's reason
rather than for a use: a mark that quietly did nothing on a see-through
mesh would be a trap, and the states are the only thing that differs.

Every game that has never heard of this draws what it always drew, the
flag being false on every mesh `add_mesh` makes.

## Acceptance criteria

- A wall through the air reads the air's colour and the same wall marked
  airless reads its own, at one distance under one air in one frame. —
  `renderer::asked::an_airless_mesh_is_not_drawn_through_the_air`

### Verified by hand

- The moon over xanadu's garden has its seas, its craters and its
  terminator on it. Run `./stand` and look up at midnight, or read
  `xanadu/tests/rooms/moon.png`, reblessed under xanadu's spec 0196.

## Out of scope

**The sun stays on its shell.** Xanadu's spec 0188 put it there and the shell buys
it the deck ordering as well as the haze, which a disc that wants no
lambert loses nothing by. Moving it would be a second account of one thing.

**A share rather than a flag.** `air` and `sun` are each a number an
instance carries, because a game may want some of the term. This is on or
off, because the thing it answers is where a body stands and not how much
of the air it is behind.

**Nothing says the mark is right.** A mesh forty metres away marked airless
is drawn crisp with the field behind it hazed, which is a fault no test can
see. The haze is the game's own and so is which of its meshes stand outside
it.
