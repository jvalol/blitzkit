# 0143 — A scissor is not in points

**Status:** implemented
**Date:** 2026-12-09

## Goal

Cut a clipped quad where the game asked, on a display where a point is not
a pixel.

## Why there is anything to fix

Jake, 2026-12-09, with a clip of the arcade's baths: *there's a strange
white thing in this image. i've seen it pop up from different angles and
positions too.*

It was a flat cream quadrilateral hanging in mid air in a dark room, with
no shading on it and hard edges. It is a piece of the map that belongs in
the panel in the window's bottom corner, drawn in the middle of the screen.

Spec 0142 made the overlay's own unit the point: `Quad::clipped_to` is
handed the same numbers that place the quad, and the quad shader divides a
position by the window in points. `set_scissor_rect` does not. It counts
the surface's own pixels, and `scissor_of` passed the rectangle through
untouched.

On a 2x display that puts the scissor at half the panel's place and half
its size, up near the middle of the screen. Two things follow and Jake saw
both without knowing they were one fault: the map is cut away to nothing,
and the one corner of a room rectangle that reaches the stray box is drawn
there instead.

**Nothing caught it because `scale_factor` is 1 wherever there is no
window.** Every picture test, every offscreen render and every screenshot
in this project had the two units agreeing by accident. A render at his
exact pose came back clean; only his own window showed it.

## Behavior

`scissor_of` takes the scale factor and multiplies the rectangle by it
before rounding and clamping. Nothing else moves: positions stay in points,
because that is spec 0142 and it is right.

## Acceptance criteria

- a panel in the bottom corner of a 2x window is cut in the bottom corner of the surface — `renderer::tests::a_scissor_counts_pixels_where_the_rectangle_counted_points`
- and at 1x the two units still agree, which is the control that passes against the old code — `renderer::tests::a_scissor_counts_pixels_where_the_rectangle_counted_points`
- a run with no clip still gets the whole frame, and one reaching past it still gets the frame — `renderer::tests::a_scissor_is_cut_to_the_frame_it_is_drawn_into`

  Both tests are in `renderer::tests` and always were. This spec said
  `renderer::asked`, which is a real module in the same file holding
  other tests, so the names looked plausible and resolved to nothing.
  Nobody saw it because the Status line said "done".

## Out of scope

- Whether a game should be able to ask for a scissor in pixels. One unit
  for the overlay is spec 0142's answer and this spec does not reopen it.
- The arcade's map itself, which was never wrong.
