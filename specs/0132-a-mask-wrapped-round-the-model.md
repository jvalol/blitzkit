# 0132 A mask wrapped round the model

**Status:** implemented
**Date:** 2026-12-03

## Goal

A game can cut a surface with a second picture read by direction rather than
by `uv`, so one mesh can be two materials with a coastline between them that
no triangle edge decides.

## Why there is anything to fix

A cut-out so far has been the surface's own alpha, per spec 0047 and spec
0119, which means the hole and the colour come from the same picture. Where
the same shape has to be cut several ways that is several pictures of the same
thing, and where the colour is a tiling pattern it cannot be cut at all: a
pattern repeats and a coastline does not.

xanadu's round world is the case. The ball is 480 by 240 quads, which at its
radius is a triangle 2.8 km on a side, and `land::ground_meshes` decides
whether a triangle is land or sea once, at its middle. So the coast is a
staircase of 2.8 km steps, and from a few hundred metres up it reads as a comb
of sea-coloured wedges running into the land. Jake, with a clip of it: *there
are those stripes again*. Forcing the map to be read from everywhere took the
comb away and cost the whole world its distance, which is how the staircase
was confirmed to be the shape rather than the lighting.

What the far ball already does is the answer at the other end: it is one
sphere with the world map laid over it and no decision per triangle at all.
The near ground wants the same cut and cannot share the same picture, its
colour being grass and rock and sand rather than a map.

## Behavior

**`push_cut_wrapped` takes a mask beside the texture.** Mesh, texture, mask,
transform, colour, shininess, cut: the same call as `push_cut` with one
picture more. The mask's alpha is a field in spec 0119's sense, so the cut
term the instance carries thresholds it exactly as it thresholds a surface's
own alpha.

**The lower of the two alphas is what is cut.** `min(read.a, masked(in))`, in
both `fs_cutout` and `lit_surface`. A surface with holes of its own keeps
them, and a draw that asked for no mask reads `TextureId::FLAT`, which is
opaque, so every surface drawn on this engine before the mask existed is
unchanged to the bit.

**Read by direction from the model's own middle**, the middle in model space
being the origin: latitude from `acos(y)` and longitude from `atan2(z, x)`,
laid down as `1 - u` to match `MeshData::sphere`'s own uv. So a mask is a
picture wrapped round the model the way a map is wrapped round a globe, and a
mesh that is a patch of a sphere is cut by the part of the map it covers
without being told which part that is.

**The position is carried, not the uv.** `atan2` jumps by a whole turn at the
seam, and a jump interpolated across the triangles either side of it is a
stripe of the whole picture squeezed into one column. Answered per fragment
from an interpolated position, there is no seam to smear.

**At mip level nought.** A mip of a cut-out is an average of a field and an
average sits near the threshold, so a coast three levels down dissolves into a
band of half-land. That the explicit level also needs no derivatives, and so
is allowed after a branch where spec 0129 forbids the implicit kind, is the
second reason and not the first.

**A mask makes a run cut-out.** The depth prepass writes depth with no
texture bound, and the shadow passes cast with none, so both ask whether a
run has holes in it and both asked the texture. A mask cuts a run whose own
picture has no holes at all, so they called it solid: the prepass wrote depth
over the holes, the colour pass cut them out, and what showed through was the
clear colour. On xanadu's round world that is a black band along every coast,
two and a half kilometres wide and seen edge-on from the ground. Jake, from
four hundred metres up: *there's something black on the horizon.* Asked in one
place now, of the run rather than of its picture.

**The mask is part of a run's key**, as spec 0124's bump is: mesh, texture,
bump, mask. One mesh under two masks is two runs, because whichever was bound
last would otherwise draw both.

## Acceptance criteria

- One mesh and one texture under two masks come back as two runs. — `renderer::scene::tests::one_mesh_under_two_masks_is_two_batches`
- A push that says nothing about a mask is keyed to the flat one, so it shares
  a run with everything else that said nothing. — `renderer::scene::tests::a_push_that_says_nothing_about_a_mask_is_keyed_flat`
- A run under a mask has holes in it whatever its own picture says. — `renderer::asked::a_mask_makes_a_run_cut_out`

### Verified by hand

- The near ground's coast follows the map rather than the triangles: stand on
  xanadu's round world a few hundred metres up and look at a shore. The comb
  is what this is for.

## Out of scope

**Which way round a mask is.** The engine reads one mapping and xanadu's
`world::maps_at` is that mapping forwards; a map built the other way is a
world mirrored, and nothing here can tell.

**Colour.** A mask decides whether a fragment is there, not what it looks
like. A surface wanting two colours either side of a line is two draws.

*Superseded by spec 0134*, which has the mask tint as well, and for exactly
the case named above: xanadu's ground is one mesh per kind and the line
between two of them was a triangle's edge.

**Anything but a sphere.** The wrapping is spherical, so a mask on a cube or a
mesh that does not surround its own origin is read somewhere, but not
anywhere a picture was laid out for.
