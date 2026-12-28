# 0167 A shape that is not a rectangle

**Status:** implemented
**Date:** 2026-12-28

## Goal

Let a game draw a 2D shape with a sloping edge.

Until now the 2D half had exactly one primitive, and the only edge a
rectangle has is horizontal or vertical. `Quad::turned` does not help:
it turns all four edges together, so a turned rectangle is a rectangle
seen from a tilt and still has no side that slopes against its
neighbours.

Everything a game builds out of quads is therefore a staircase, and
giving it more detail makes the steps finer rather than the line
smoother. Xanadu's chess panel found the ceiling. Jake, having had the
board in the corner grown and its bands taken from 28 to 48: *retro
blocky is cool but I think this is a case for far higher detail.* At 48
bands a bishop is a 48-step staircase, and at 480 it would be a
480-step one.

## Behavior

`Geometry::push_corners` takes a `Corners`: four points in the same
points a quad is measured in, going round from the top left, then the
colour, texture, uv corners and clip rectangle a quad already has, all
meaning the same things.

The corners are used as given. They need not make a rectangle and need
not be convex. They do have to go round rather than cross: the shape is
split into two triangles on the first-to-third diagonal, so a bowtie is
drawn as a bowtie rather than rejected.

The uv corners are laid on the points in the same order, so an image is
stretched over whatever shape it is given rather than cut to a
rectangle inside it.

**A quad is now one of these.** `push_quad` works out its four corners,
turn included, and hands them over. The vertices, the indices and the
run bookkeeping are written once, so a quad and a shape gather into one
draw exactly as two quads do, and the order they were pushed in still
decides which covers which.

**`num_quads` counts both**, because what it is read for is how much the
overlay drew, and the three games and the building that read it have no
notion of a shape that is not a quad. The index base is read off the
vertex buffer rather than worked out from that count, so the two cannot
drift if something ever puts in a different number of corners.

**There is no anti-aliasing here, and a sloping edge shows it.** The
overlay pass draws into the resolved surface at one sample, which is
free and invisible while every edge is square to the screen. It stops
being invisible the moment an edge slopes. Whether that matters is
something to look at rather than to assume, so it is not fixed here.

## Acceptance criteria

- A shape keeps the four corners it was given, and the test's own shape
  is one no quad can draw. — `geometry::tests::a_shape_keeps_the_corners_it_was_given`
- A quad and a shape go into one run of twelve indices, and the shape
  indexes its own corners. — `geometry::tests::a_quad_and_a_shape_draw_together`
- A quad still puts its corners where it always did, turned and not. —
  `geometry::tests::push_quad_makes_corner_vertices`,
  `geometry::tests::a_turned_quad_puts_its_corners_round_its_middle`
- A quad still carries its colour to every corner. —
  `geometry::tests::push_quad_carries_its_color_to_every_vertex`

### Verified by hand

Xanadu's chess panel draws its pieces out of these. Stand at the board
and the silhouettes have sloping sides rather than steps.

## Out of scope

**Anti-aliasing the overlay.** Multisampling this pass means a
full-screen multisampled colour target and a resolve every frame, which
at a retina window is over a hundred megabytes and a bandwidth cost the
browser budget of spec 0165 exists to avoid. The cheaper answer is
coverage worked out in the fragment shader, and neither is worth
building until a picture says the hard edges are the thing wrong.

**More than four corners.** A shape swept up an axis is one span at each
height, so a strip of these is its natural shape and no triangulation is
needed. A primitive taking an arbitrary outline needs one, and nothing
has asked.
