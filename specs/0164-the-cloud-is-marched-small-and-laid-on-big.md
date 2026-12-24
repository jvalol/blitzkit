# 0164 The cloud is marched small and laid on big

**Status:** implemented
**Date:** 2026-12-24

## Goal

Draw the same sky for a quarter of the fragments, because the march is what
the frame cannot afford.

## Why there is anything to fix

Jake, flying over xanadu's field: *things have gotten stuttery*. His own
recording, replayed with the cloud pass in and out, two rounds each, on a
machine with nothing else on it:

| | without the march | with it |
| --- | --- | --- |
| 1200 by 948 | 4.1 ms | 8.3 |
| 3120 by 2465 | 7.3 ms | 39.1 |

Everything the engine draws except the cloud costs 7.3 ms of GPU at the size
his own window runs at. The march alone costs 31.9, and it is near enough
exactly linear in the number of pixels: 6.8 times the fragments for 7.5 times
the cost. Nothing structural, no cliff. It is simply a long walk run once a
pixel, and there are a great many pixels on a retina screen.

A cloud is also the softest thing in the frame. The march's own stride is 24
metres and its field turns over 1,100, so what it draws has no detail at the
scale of a pixel to lose.

## Behavior

**The march runs into a picture half the frame each way**, a quarter of the
fragments, rounded up and never smaller than a pixel. It reads the same depth
the rest of the frame left behind, at twice its own coordinates, so a ray
still stops where the scene stopped.

**Laying it back is not a blow-up.** A pixel takes the four samples around it
and asks each what distance it stopped at. Where all four stand together, near
enough the pixel's own distance, the four are blended, which is what keeps a
cloud smooth. Where they disagree, the one nearest the pixel's own distance
wins outright. That is the difference between a cloud that ends at a hill and
a cloud smeared two pixels past it.

A pixel that nothing was drawn into stands at infinity rather than at nought,
the same convention the march itself uses, so sky and hill are never within a
threshold of each other by accident.

**Together is a fiftieth of the distance**, and at least a metre. A ratio
rather than a fixed span, because a metre apart at three kilometres is the
same surface and a metre apart at three metres is not.

**The laying is timed in its own slot**, beside the march rather than inside
it, since the whole point is a trade between the two.

## Acceptance criteria

- The march's picture is half the frame each way, rounded up, never smaller
  than a pixel. — `renderer::cloud::tests::a_small_march_is_a_quarter_of_the_frame`
- The march reads the frame's own depth at its own scale, and a march at full
  size reads it one for one. — `renderer::cloud::tests::the_small_march_reads_the_frame_s_depth`
- Where the four samples disagree, the nearest in distance is the one laid
  down. — `renderer::cloud::tests::the_nearest_sample_is_the_one_laid_down`
- Where they stand together, all four are blended. —
  `renderer::cloud::tests::samples_at_one_distance_are_blended`
- Sky and ground are never taken for one another, however far away the ground
  is. — `renderer::cloud::tests::nothing_drawn_stands_at_infinity`
- The shader lays it down by the same rule the test holds. —
  `renderer::cloud::tests::the_laying_shader_says_what_the_rule_says`

### Verified by hand

- The same flight, before and after, measured with the pass in and out.
- The sky still reads as cloud rather than as blocks, at a window's size.

## Out of scope

Marching smaller than half, and carrying a sample from one frame to the next
to make up for it. Both are worth having and both want the half-size step
proved first.
