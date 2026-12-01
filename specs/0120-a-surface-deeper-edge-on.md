# 0120 A surface deeper edge-on

**Status:** superseded by spec 0122
**Date:** 2026-12-01

**Superseded the same day it landed.** This spec's only user was xanadu's
stack of air shells, and the stack itself is what spec 0122 takes out: one
surface whose depth is the ray's own integral has no edge to thicken. The
`slant` field is now `air`, the flag that says which surface is that one,
and `Instance::NOT_AIR` is the default spec 0120's `NO_SLANT` was. What
0120 was right about is kept there: a ray that grazes a shell is inside it
for longer, which is now worked out from the ray rather than from the
surface's own normal.

## Goal

A surface can say that a ray crossing it edge-on goes through more of it
than one crossing it square, so that a thin shell drawn round something
reads as a depth of air rather than as a bubble of tinted glass.

## Why there is anything to fix

Jake, looking at xanadu's planet from a thousand metres with space behind
it: the edge of it is a clean cut, and a planet's edge is not. Air seen
from outside is bright at the limb because a ray that grazes the shell is
inside it for a long way and one that crosses it square is barely inside it
at all.

Nothing here knew how edge-on a surface was to the eye. The three `grazing`
terms in `mesh.wgsl` are shadow bias and lamp falloff, both about the light
and neither about the camera, and an `Instance` carried a colour, a
shininess, a specular, a glow and spec 0119's cut, with no per-vertex
colour to smuggle one in.

## Behavior

**One number on the instance**, `slant`: the most its alpha may be
multiplied by where a ray crosses it edge-on. The alpha is multiplied by
one over how square the surface is to your eye, capped at that number,
which is the path through a thin shell and is why the cap is needed at all:
a ray exactly along the surface is inside it for ever.

**One is no change at every angle there is**, which is what every surface in
every game had before this. All twenty-nine pictures here came back
unmoved. — `renderer::scene::tests::a_surface_with_no_slant_asked_of_it_is_the_alpha_it_has`

**Per instance, where spec 0075's water is per mesh.** That one had to be:
it makes alpha mean a thickness for the surface it is on, and the arcade
draws its grass see-through, so a blade edge-on from nearly everywhere
turned the whole field grey. A number that defaults to one asks nothing of
anybody and is read by whoever wants it.

**The sign of it is nothing.** The far side of a shell is as deep as the
near one, so the dot product is taken absolute. A two-sided shell therefore
brightens twice at its own limb, where you see both of its surfaces, and
once across its middle, where you see one. That doubling is the limb, and
it comes out of the geometry rather than out of a term.

**`fs_main` and `fs_sky` read it and `fs_cutout` does not.** The third is
the shadow prepass. How deep a surface is to your eye is a thing about your
eye, and a shadow is not: a shape that thickened as you walked round it
would carry that walk onto the ground.

## What it costs

Four bytes on every instance, 84 to 88, and one attribute. The cap in
`an_instance_is_small` is 88 and is now met exactly.

## Acceptance criteria

- A surface with no slant asked of it is the alpha it has, at every angle.
  — `renderer::scene::tests::a_surface_with_no_slant_asked_of_it_is_the_alpha_it_has`
- And one that asks goes as one over how square it is, up to what it asked
  for, with the sign of it nothing.
  — `renderer::scene::tests::a_slanted_surface_is_as_deep_as_the_ray_is_long`
- The formula is one formula, in the shader and here, and is read in two of
  the three fragment entry points.
  — `renderer::scene::tests::the_slant_is_the_same_formula_in_the_shader`
- An instance is still small. — `renderer::scene::tests::an_instance_is_small`

### Verified by hand

- **xanadu's planet from `./stand far`**, which is the picture this was
  written for.

## Out of scope

**A rim of its own colour.** This multiplies what is there rather than
adding anything, so a surface cannot glow at its edge in a colour it does
not have. Air does not want that; a force field would.

**Real scattering.** The colour of air depends on the angle to the sun as
well as to the eye, which is why a sunset is red at the horizon. One number
cannot say that.
