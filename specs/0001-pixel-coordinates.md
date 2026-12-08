# 0001 Pixel coordinates

**Status:** implemented
**Date:** 2026-09-19

## Goal

One coordinate system for everything a game places on screen, so a game author
never converts between two of them.

## Behavior

Positions and sizes are in points, per spec 0142, which took this unit off the
surface's own pixels. The origin is the window's top-left corner and y points
down. This covers quads, text positions, and the size passed to `initialize`
and `resized`. `Renderer::width` and `height` are the exception and answer in
the surface's own pixels, for the things measured against the framebuffer.

A `Quad`'s `position` is its center and its `size` is its full width and height.
`Geometry::push_quad` turns one into four vertices and six indices, two triangles,
with indices offset by the quads already pushed. `Geometry::reset` empties it, and
a game rebuilds its geometry every frame.

The shader converts points to clip space with the window's size in points, which
the renderer updates whenever the surface is reconfigured or the scale changes.
A quad is drawn at the same point whatever the window's shape, so a square quad
stays square.

~~Physical pixels are not logical points. On a 2x display a 32 pixel quad is
half the size it would be on a 1x display, and text sizes behave the same way.
A game that wants to scale with the display does it from the size given to
`resized`.~~

Struck by spec 0142 on 2026-12-07. The first two sentences were true and the
third was not: the size given to `resized` was the surface's pixel count, and a
3456 pixel window at 2x and a 3456 pixel window at 1x hand a game the same pair
of numbers, so there was nothing a game could have asked. Every overlay in this
project drew at half the size it was written at for as long as this paragraph
stood. A point is now the unit, and `Renderer::scale_factor` is what a game
asks if it wants the other one.

## Acceptance criteria

- A quad becomes four vertices at its corners. — `geometry::tests::push_quad_makes_corner_vertices`
- A quad becomes six indices forming two triangles. — `geometry::tests::push_quad_makes_two_triangles`
- A second quad's indices are offset by four. — `geometry::tests::second_quad_indices_are_offset`
- `reset` clears vertices, indices, and the quad count. — `geometry::tests::reset_clears_geometry`

### Verified by hand

- A square quad stays square in a wide or tall window. — run snake and resize it.
- Quads and text line up in the same space. — run pong, where the win text is
  centered with the same numbers the quads use.

## Out of scope

Rotation, scaling, and textures. Color is spec 0006.
