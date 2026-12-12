# 0148 What a frame offscreen costs

**Status:** implemented

**Date:** 2026-12-11

## Goal

A picture run reports what its frames cost the CPU, the way a window does.

## Why

Spec 0056 times a frame's own work in the window loop, because on this
machine the gap between frames is the display's and the work is the
engine's. The offscreen loop that `--picture-to` and `--film-to` share
never took that reading, so a `--cost` picture came back with
`work 0.00 ms   95th 0.00 ms   worst 0.00 ms` on the plate and a non-zero
`gpu`.

Nobody noticed, because the GPU number is the one a still picture invites
you to look at. What it cost was a whole class of question: a stutter is a
spike in the work, and the one instrument that can be pointed at a pose or
a replayed clip without a window could not see one.

Found measuring xanadu. Jake, with a recording: *I still see stutters in
the frame rate.* Offscreen, `gpu` at the spot he was standing reads 46 ms
and the work reads 98, so the half that was missing was the larger half,
and the report written from the GPU alone had the cause wrong.

## Behavior

The offscreen loop times each frame from the top to the end of its draw
and tells the renderer, exactly as the window loop does, so `work_seconds`
and the plate's three numbers mean the same thing in both.

**And it says nothing about the step.** `frame_took` offscreen would be
`PICTURE_STEP`, which this loop chose rather than measured, so it is left
alone and the plate reads `between frames 0.00 ms`. There is no display
out here to pace against, and a number that looks like a measurement and
is a constant is worse than a zero.

**What the reading is worth.** Offscreen nothing waits for a display, so
work that blocks on the GPU queue lands in this number where in a window
it would land in the gap. It is a bound and a comparison between poses,
not the frame time a player sees; the window's own plate is still what
says that.

## Acceptance criteria

### Verified by hand

- `xanadu --cost --fly --pose ... --picture-to` printed
  `work 0.00 ms   95th 0.00 ms   worst 0.00 ms` before and
  `work 97.98 ms   95th 123.79 ms   worst 157.36 ms` after, at a spot
  whose `gpu` reads 46.01 both times.
- And it moves with the pose rather than being one number: the same
  command in the arcade's garden reads `work 22.70 ms`, out in its field
  24.75, and a hundred metres over it 84.50.
- A clip replayed with `--play` reports a worst of 120 ms where its
  median is 29, which is the shape of a stutter and is what this was
  wanted for.

## Out of scope

**Which part of the frame the work is in.** This says a frame cost 98
milliseconds of CPU and nothing about where they went. Spec 0067 does that
job for the GPU; there is no equivalent for the work, and whoever needs
one should read this spec's last paragraph first, because an instrument
that measures waiting as work cannot be split.
