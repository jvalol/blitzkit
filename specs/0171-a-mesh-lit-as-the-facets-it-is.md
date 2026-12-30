# 0171 A mesh lit as the facets it is

**Status:** implemented
**Date:** 2026-12-30

## Goal

Spec 0168 gave this engine a shape carved out of a field. The normals it
writes come from the field's own slope, which is right for the case that
spec was for: a knight at a hand's distance, cut fine enough that the
facets are gone and the shading should be the smooth thing underneath.

A carving cut coarse is the other case. Xanadu's spec 0390 cuts a head at
four millimetres on purpose, to show the chisel: the geometry steps and
the shading does not, so what comes out is a stain on a smooth surface
rather than a cut into a rough one. Neither half is wrong on its own and
together they are worse than either.

## Behavior

`MeshData::faceted` returns the same mesh with every triangle on its own
three vertices, each carrying that triangle's own normal. The shared
corners go, the geometry does not move, and each triangle is lit as the
flat thing it actually is.

**A method and not a flag on `carved`.** A mesh from `surface`, from a
file or from any other source can want it, and `carved` already takes
four arguments that are all about the cut rather than about the lighting.
It follows `two_sided` and `lattice`, which are the same shape of thing:
a mesh in, a mesh out, one decision each.

**Three vertices a triangle and no sharing**, so the vertex count rises.
On a ball cut at a fifth of its radius it roughly triples. Nothing is
done about that: a mesh that wants flat normals wants the split, and one
that does not should not call this.

## Acceptance criteria

- Every corner of a faceted mesh carries its own triangle's normal, and
  the triangle count does not change. —
  `mesh::tests::faceted_gives_every_triangle_its_own_normal`

## Out of scope

**Deciding it for the caller.** Nothing here looks at how coarse a cut
was and picks. The spacing is the caller's and so is the finish.
