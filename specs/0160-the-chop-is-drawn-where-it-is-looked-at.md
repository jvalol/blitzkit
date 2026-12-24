# 0160 The chop is drawn where it is looked at

**Status:** implemented
**Date:** 2026-12-23

## Goal

Water has the same fine ripples on it whatever its grid is and however
far off it is.

## Behavior

Spec 0043 paints six ripples on a body of water: each goes its own way
at its own speed, each crest bends along its own length, and together
they are what makes a surface read as water rather than as a sheet. They
were summed per node and folded into the normal the mesh carries.

A node is where the simulation is, not where the eye is. The waves are
between ten centimetres and eighty-six long; the arcade's pool has nodes
17 centimetres apart and holds most of them, and Elysium's crossing is
150 metres of water on nodes 2.3 metres apart, where every one of the
six fell through the grid and the water came out a smooth sheet with the
sky lying flat on it.

So the sum moved into the fragment stage:

- A water mesh carries what its body is doing, from
  [`Renderer::add_water_mesh`] and [`Renderer::update_water_mesh`], both
  of which now take the [`Water`] as well as the mesh: how steep its
  chop is and what its own clock reads. Said at the upload and not at
  the push, for the reason `add_water_mesh` already gives: it is a fact
  about the body and not about one draw of it, and the arcade draws one
  body as plain material, another as glowing glass and a third as a pane
  of a mirror.
- The renderer writes those two numbers into every instance of that mesh,
  in the mesh pass and in the glass pass both.
- `mesh.wgsl` sums the six waves at the fragment, in the world's own x
  and z, and tilts the normal by them. `water::ripples` is the same sum
  in Rust and is the record of what the shader does.
- `Water::surface` hands over the grid's slope and nothing finer. The
  chop is no longer anywhere in the mesh.

**And a wave smaller than the pixel looking at it is dropped.** Each of
the six is faded by how much water one pixel covers, from half of its
own Nyquist limit to all of it. Without this, water seen from any
distance is a moire of the sampling grid rather than of water: from 45
metres up Elysium's crossing came out as chicken wire. What is left when
the last of the six goes is the mean, which is the flat the surface
would have had anyway, so a body far enough off is a mirror again and a
body at your feet is chop.

What it costs: nothing measurable. Six waves a fragment on water that
fills half a frame read 2.41, 2.47 and 2.47 milliseconds of GPU against
2.52, 2.49 and 2.47 without them, interleaved on the same view.

## Acceptance criteria

- The chop is not in the mesh any more, and the ripples are. — `water::tests::the_chop_is_shading_and_not_water`
- A ripple finer than the pixel looking at it is not drawn, and it goes rather than stops. — `water::tests::a_ripple_finer_than_the_eye_is_not_drawn`
- The shader's table is the Rust table. — `water::tests::the_ripples_are_what_the_shader_draws`
- The instance carries the two numbers, and what that costs. — `renderer::scene::tests::an_instance_is_small`

### Verified by hand

- Elysium's crossing has ripples at your feet that fade to a mirror at
  its far end. — xanadu's spec 0344: `./stand --layer 1 --go elysium --sky fair`

## What it cost the browser, and the fix

The first cut asked the two derivatives after the early return that
answers water with no chop. On this machine that is a shader naga
compiles and a window that looks right. In a browser it is not a
shader at all: Tint holds WGSL to its own rule, that a derivative may
only be asked where every fragment of the quad is going to ask it, and
refuses the module outright with `'dpdy' must only be called from
uniform control flow`. A refused module is every mesh pipeline invalid,
and the arcadium page at the site went black. Jake found it by opening
the page: *it lands on a black screen*.

The derivatives are taken at the top of `chopped` now, before anything
has branched, which costs a fragment of still water two instructions it
throws away.

- No derivative in the mesh shader is asked after its function has
  branched. — `renderer::tests::no_derivative_in_the_mesh_shader_is_asked_after_a_branch`

Naga has no check to lend here: it validates the shipped shader and the
fixed one alike, with every validation flag and capability turned on.
The test reads the file instead, which catches a derivative inside a
block and a derivative after one. A derivative in a function called
from a branch is still refused by a browser and still invisible here.

## Out of scope

**The height.** The chop is shading and nothing floats on it, which is
spec 0043's own rule and is unchanged.

**A body of water lit by its own ripples.** The normal is tilted, so the
sun's highlight and the reflection follow it. Nothing scatters light
into the trough of a wave or shadows the far side of a crest.

**Ripples that know about the shore.** The six waves run across the
whole world; they neither refract in the shallows nor break on anything.
