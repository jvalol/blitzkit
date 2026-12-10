# 0142 The overlay is measured in points

**Status:** implemented
**Date:** 2026-12-07

## Goal

One layout, written once, reads the same on a laptop's own screen and on the
monitor beside it.

## Behaviour

Positions, sizes and bounds for text and quads are in points. A point is one
pixel of the surface on an ordinary monitor and two on a Mac's built-in
display, which is what the window system calls the scale factor.

`Renderer::scale_factor` is that number, asked of the window each frame it is
wanted rather than kept, so a window dragged between screens needs nothing
remembered. `Renderer::in_points` is the surface in points, and is what
`Game::initialize` and `Game::resized` are handed. `Renderer::width` and
`height` still answer in the surface's own pixels, for the things that are
sized to the framebuffer: a depth texture, the text atlas's view, the
multisampled colour target.

The cursor arrives in points too, through `mouse::cursor_points`, because what
a game does with a cursor is compare it against something it placed.
`Camera::set_viewport` is in points for the same reason: `ray_through` divides
a cursor by it, and cairn and cascada pick through the scene that way. The
aspect ratio is a ratio and does not notice.

`Renderer::rescaled` is the one place that says what the scale touches, which
is the quad shader's uniform and the camera's viewport. `resize` ends there,
and so does `WindowEvent::ScaleFactorChanged`, which is the case a window
keeps its pixel size and changes what a point is worth.

A renderer with no window answers 1.0, so a point is a pixel in every picture
this project has blessed and nothing about the machine a test runs on can move
a reference frame. Spec 0062's `offscreen` passes no window, so that is where
the answer is decided.

**Because spec 0001 chose pixels, wrote down what it cost, and offered a way
out that does not exist.** Its own words: "On a 2x display a 32 pixel quad is
half the size it would be on a 1x display, and text sizes behave the same way.
A game that wants to scale with the display does it from the size given to
`resized`." The second sentence is the fault. The size given to `resized` was
the surface's pixel count, and a 3456 pixel window at 2x and a 3456 pixel
window at 1x hand a game the same pair of numbers. There was nothing in the
engine a game could have asked: `scale_factor` appears nowhere in it, nor in
any of the fifteen game crates, before this.

So every overlay in this project has been drawing at half the size it was
written at, on the only screen it was ever looked at. Measured on the machine
this was written on: 1728 by 1117 points, a backing scale factor of 2.0, 3456
by 2234 pixels. xanadu's `SAYS_SIZE` is 18, which drew nine points of letter.
Jake, with a screenshot of the arcade: *the font in the upper left, and the
other display(s) like it is too small.* Xanadu's spec 0198 gave that corner a knob and
a flag, which is worth having and is not this: a knob whose middle setting is
half the right size is a knob somebody has to find.

**The quad shader did not have to change.** `quad.wgsl` divides a position by
a uniform this engine writes, so writing the points across instead of the
pixels across turns the same two lines from pixels into points. `wgpu_text` is
the other half and cannot be told a unit: it rasterises a glyph at the size it
is handed and places it at the screen position it is handed, both in the
target's own pixels. So `text_section` multiplies, at the one boundary, and
the division and the multiplication are each written once.

**Nothing a game wrote has to change.** The overlay sizes written across the
fifteen game crates run from 14 to 32, and every one of them reads as a point
size: a 14 for a readout, a 32 for a title. They were all written as though
this spec were already true. What they get is the size they asked for.

**A scroll is not a position, and is left alone.** Dividing it would change
how far one notch of a wheel moves a camera, which is the only thing any game
reads it for: cairn and cascada both zoom by it. Raw mouse movement is the
same kind of number and is also untouched, being what a locked cursor turns a
head by. `SCROLL_LINE_HEIGHT` stays in pixels with them.

## Acceptance criteria

- A line placed in points reaches the brush in pixels, position, bounds and
  letter together. — `renderer::text_tests::a_line_is_placed_and_sized_in_points`
- A screen with a pixel to the point is unchanged, which is every screen this
  engine drew for before. —
  `renderer::text_tests::one_point_to_one_pixel_changes_nothing`
- One layout lands at the same fraction of either surface. —
  `renderer::text_tests::the_same_point_lands_in_the_same_place_on_either_screen`
- An unbounded line stays unbounded. —
  `renderer::text_tests::a_line_with_no_bound_keeps_having_none`
- A surface is fewer points than pixels when a point is several, and the same
  count when it is one. —
  `renderer::text_tests::a_surface_is_fewer_points_than_pixels_when_a_point_is_several`
- A picture has a point to a pixel, so no blessed frame moves. —
  `renderer::asked::a_picture_has_a_point_to_a_pixel`
- The cursor arrives in the points a game laid out in. —
  `mouse::tests::the_cursor_is_in_the_points_a_game_laid_out_in`

### Verified by hand

- The arcade's corner readouts at the size they were written at. — run
  `./stand far` and read the top left.

## Out of scope

A game asking for a size in pixels. Nothing wants one: a thing measured
against the framebuffer is the engine's own business, and a game that wanted a
hairline would be asking for a different feature.

Fractional scales. A Windows machine set to 150% gives 1.5, and a point is
then a pixel and a half: the arithmetic is the same and the letters land where
the rasteriser puts them. Nothing here rounds, because rounding a layout to
whole pixels is a separate question and a worse-looking answer at 2x.

The canvas's own CSS size in a browser, which is the page's and not this
engine's. `wanted` still reads it and multiplies by the ratio, so the surface
is as sharp as the screen; what changed there is that the ratio now comes
through `Window::scale_factor` rather than a second `devicePixelRatio` call of
its own.

A recording's cursor lines are in points from here, so one made with `--record`
before this and replayed after is out by the scale. Nothing committed in any
of these repos holds one.
