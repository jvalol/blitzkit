# 0139 A game can read back what it drew over the frame

**Status:** implemented
**Date:** 2026-12-06

## Goal

A game can test the 2D layer it pushed, since nothing else in this engine
can see it.

## Behavior

`Geometry::vertex_data` is public. It hands out the corners in the order the
quads were pushed, four to a quad, and `Vertex` carries each one's position
in points, per spec 0142, its colour, and where in its texture it sits.

**Nothing an engine test can reach holds this.** `picture::drawn_looks_right`
takes a scene and a camera, so a reference picture is the 3D half and only
the 3D half: anything a game pushes as a quad is in none of them. `runs` has
been public since spec 0024 and says how many draws there are and what
texture each wears, which is enough to know a quad was pushed and nothing at
all about what it looks like. For a full-window wash the colour is the whole
of the effect, so `runs` alone leaves it untested.

**It exposes no layout that was not already exposed.** `Vertex` is public,
its fields are public, and `Vertex::DESC` has described the buffer to anyone
who asked since this module was written. It was the reader that was shut, and
shutting it bought nothing.

`index_data` stays `pub(crate)`. The indices are two triangles a quad in one
order, which spec 0024's own tests hold, and a game that reads them is
reading the pipeline rather than its own picture.

## Acceptance criteria

The reader has no behaviour of its own to hold: it returns the vector the
quads were written into, which spec 0024's and spec 0112's tests already
read through it from inside the crate.

- A quad's colour reaches all four of its corners. — `geometry::tests::push_quad_carries_its_color_to_every_vertex`
- A quad's corners are where its position and size put them. — `geometry::tests::push_quad_makes_corner_vertices`
- A turn moves the corners and not the image on them. — `geometry::tests::a_turn_leaves_the_image_on_the_face_it_was_on`

### Verified by hand

Nothing. A visibility change either compiles for the caller or does not.

## Out of scope

**Reading back a `Quad`.** What went in was a quad and what comes out is four
corners, so a game comparing against what it pushed compares colours and
positions rather than the thing itself. Keeping the quads alongside would be
an allocation a frame in the drawing path to serve a test, which is the wrong
way round.

**Telling a game what covered what.** The runs are in order and a later quad
covers an earlier one, which is spec 0024's rule, but there is nothing here
that reports the result of that stacking. A game that wants to know which of
its own two quads won reads their order.
