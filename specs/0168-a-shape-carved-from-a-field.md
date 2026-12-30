# 0168 A shape carved from a field

**Status:** implemented
**Date:** 2026-12-29

## Goal

Let a game build a mesh by saying how far every point is from the shape,
rather than by writing a formula for the shape's skin.

`MeshData::surface` covers anything with a seam to run two parameters
along: a lathe, a swept section, a torus, a Klein bottle. What it cannot
make is a shape that is two pieces of material at one place. A surface's
parameters name one point each, so a ring at a height is one closed
curve, and a jaw hanging under a muzzle is two.

Xanadu's chess knight is the shape that found the wall. Built as one
sweep it is a tube, which Jake read off a picture as a bent finger.
Built as two sweeps pushed through each other it has a jaw, and the
curve where the two surfaces cross carries a step in brightness rather
than a turn, because on one side of it you see one surface's normals
and on the other the other's. Jake: *the hard U shape makes the muzzle
feel inverted.* Neither table has a number that removes it, since the
fault is that two surfaces meet at all.

## Behavior

`MeshData::carved(low, high, apart, distance)` returns the skin where
`distance` crosses zero inside the box from `low` to `high`, walked in
cubic cells `apart` across. `distance` is negative inside the shape and
positive outside it, and it is called on the grid's corners and a little
either side of the skin.

A spacing and not a count, which is spec 0166's lesson about the fire's
march: a count on a box that is not a cube gives cells that are not
cubes, so one axis is sampled finer than another for no reason anybody
asked for. The box grows to a whole number of cells rather than the
cells stretching to fit it.

A cell the skin passes through contributes one corner, placed at the
middle of the points where the skin met that cell's twelve edges, each
found by reading along the edge between its two ends. Four such corners
stand round every grid edge the skin crosses, and those four are a quad,
wound counter-clockwise seen from the side the field rises towards, per
spec 0009. A quad with fewer than four corners available is dropped,
which is what closes the mesh off at the box's faces.

Normals are the field's own slope, read as a difference across half a
cell either side of the corner. That is what makes several parts one
surface: two shapes smoothly unioned into one field have no seam to
shade, so where they meet is a fillet rather than a crease.

A spacing so fine that the grid would not fit in `MOST_CELLS`, four
million corners, is coarsened until it does, rather than filling the
machine. A field that is nowhere negative in the box carves an empty
mesh rather than panicking. Texture coordinates
are where the corner sits across and up the box, since a carved shape
has no seam for a parameter to start at.

Cost is the grid: one call to `distance` per grid corner, and three more
pairs per corner the carving puts down. A box 75 millimetres each way at
a millimetre is half a million calls, which is work for a shape built
once at startup and not for one built every frame.

## Acceptance criteria

- Every corner the carving puts down sits on the skin. —
  `mesh::tests::a_carved_ball_is_round`
- Triangles and normals both face out of the shape. —
  `mesh::tests::a_carved_ball_faces_out`
- A shape well inside its box is closed: every side belongs to exactly
  two triangles. — `mesh::tests::a_carved_shape_is_closed`
- A field with nothing in it carves an empty mesh. —
  `mesh::tests::a_field_with_nothing_in_it_carves_nothing`
- A spacing too fine to fit is coarsened. —
  `mesh::tests::a_carving_too_fine_to_fit_is_coarsened`

### Verified by hand

- A ball carved at a fortieth of its width draws as a ball with no
  facets at the distance xanadu's chess pieces are seen from. —
  xanadu's chess room.

## Out of scope

Sharp edges. One corner per cell cannot hold two normals, so a carved
cube's edges are rounded by about a cell. A shape that wants a crease
wants `surface`, or two meshes.

Carving every frame, and carving on the GPU. Both are about a field
that moves, and nothing here has one.

A field that is not a true distance. The carving only reads the sign
and the ratio along an edge, so a field that merely has the right sign
still works, with corners placed less accurately.
