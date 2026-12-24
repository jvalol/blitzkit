# 0165 The browser draws to a budget

**Status:** implemented
**Date:** 2026-12-24

## Goal

Jake asked for a knob on the browser's pixel ratio. What he gets instead is a
budget, because a ratio is not the thing that costs.

## What it costs

Measured on xanadu.jva.lol in Chrome on an M5 MacBook Pro, 2026-12-24, by
laying the canvas out smaller and reading the frame deltas back. The screen
draws at a ratio of two and lays the window out at 1728 by 969:

| pixels | frame |
| --- | --- |
| 6.70 M | 66.4 ms |
| 3.35 M | 41.0 ms |
| 1.68 M | 33.3 ms |
| 0.84 M | 33.3 ms |

Linear in pixels down to 1.7 million, where something that is not pixels
becomes the limit. Fifteen frames a second at the top of that table.

## Behavior

**A budget in pixels, not a cap on the ratio.** What costs is the pixels, and
a ratio only says how many of them one particular screen has. Bounded by area,
the page runs at one speed on a retina laptop, a phone and a four thousand
pixel monitor.

**Two million of them**, which is a 1920 by 1080 screen's worth and sits just
past the knee in that table. On the machine above it is the difference between
fifteen frames a second and thirty.

**Both sides come down together**, so the picture keeps the shape of the box
it is stretched over.

**And it is a budget, so it rounds down.** 1728 by 969 at a ratio of two came
back four hundred pixels over it when the two sides were rounded to the
nearest.

**The size winit wrote on the canvas comes off before the canvas is
measured.** Having been handed a size, winit writes it back as the canvas's
own inline style, divided by the ratio. While the engine asked for exactly the
laid-out size times the ratio, that was a fixed point and nobody noticed. Hand
back anything smaller and the canvas is laid out smaller next frame, which
asks for smaller again: capped at the ratio alone, a canvas 1024 across halved
every frame down to two pixels. With the inline size taken off, the page's own
stylesheet decides how big the canvas is, which is the only answer that does
not depend on how many pixels the engine chose to draw.

A page that supplies a canvas and gives it no size of its own is unchanged by
this: it had whatever winit settled on before and it still does, because what
is taken off is written again the moment a resize is asked for.

## Acceptance criteria

- A canvas the budget can afford is drawn at the screen's own ratio. —
  `tests::a_canvas_within_the_budget_keeps_its_ratio`
- One past it is brought back to it, whole, without giving up sharpness it
  could have had. — `tests::a_canvas_past_the_budget_is_brought_back_to_it`
- And it is never drawn at no pixels at all. —
  `tests::a_canvas_is_never_drawn_at_no_pixels`

### Verified by hand

- xanadu in a browser on a retina screen: the canvas fills the window, the
  picture is softer than it was, and the frame runs at twice the rate.

## Out of scope

Letting the page or the player choose the budget. One number that holds a
frame rate is worth more than a knob nobody can see the effect of, and the
engine has no place to put a knob anyway.
