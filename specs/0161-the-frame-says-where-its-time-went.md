# 0161 The frame says where its time went

**Status:** implemented
**Date:** 2026-12-24
**Built:** 2026-12-24. The first plate it drew answered the question it was
written for: standing in xanadu's village, of 13.90 ms of work, thinking is
1.90, describing is 6.90, submitting is 2.95 and the rest is 2.15. Building
the scene is half the frame.

## Goal

Split the one work number into the three jobs inside it, so a frame that
costs too much says which of them is spending it.

Spec 0056 times the whole frame: everything from the top of it to the end of
the submit, with the wait for the display taken out. That number has done its
job for a year. It is also where a measurement stops, and it stopped one on
2026-12-24.

Jake, having walked xanadu in a browser: *the framerate in the browser leaves
a lot to be desired.* The measurement that followed put the same view in a
browser and in an offscreen run on the machine itself:

| run | work | gpu | pixels | draws |
| --- | --- | --- | --- | --- |
| the machine, offscreen | 14.84 ms | 3.63 ms | 1.14M | 1169 |
| a browser, as shipped | 15.20 ms | 11.34 ms | 3.15M | 1189 |
| a browser, a quarter of the pixels | 15.10 ms | 6.75 ms | 0.79M | 1191 |
| a browser, clouds off | 15.20 ms | 9.63 ms | 3.15M | 1189 |

Fifteen milliseconds of work a frame, and nothing moved it. The GPU column
answered its own questions: pixels cost what pixels cost, the clouds are
1.7 ms, a browser is a tenth dearer a pixel than the machine. The work column
answered nothing at all, because one number for three jobs can only say that
something is slow.

The three jobs are `Game::update`, `Game::draw` and `Renderer::render`, and
each has a different fix. Thinking is the game's own code. Describing is how
the scene gets built. Submitting is the draw calls. Picking between them by
hunch is how an afternoon gets spent on the wrong one.

## Behavior

The loop times each of the three and tells the renderer, the way it already
tells it the whole. Both loops do it: the windowed one and the offscreen one
a picture run uses, because the offscreen one is where a frame can be
measured without a window over somebody's screen.

`Renderer` answers for each of them in seconds, beside `work_seconds`:
`update_seconds`, `draw_seconds` and `submit_seconds`.

**The submit has the wait taken out, the same as the whole does.** Acquiring
the surface texture blocks until the display is ready, which on a machine
that paces redraws is most of a frame and is not the engine's time. Spec 0056
takes it off the whole; taking it off the part keeps the three summing to it.

**What is left over is named.** The three do not account for the whole
frame: a game hands over meshes and textures in `Game::before_frame` at the
top of it, and there is bookkeeping between the calls. A readout says that
remainder as a fourth number rather than leaving a reader to subtract and
wonder. In xanadu's village it is 2.15 ms of 13.90, which is not a rounding
error and would have been read as one.

**And the work clock starts above `before_frame`, not below it.** Spec 0056
says the work is everything from the top of the frame, and the top of the
frame is that call. The windowed loop started its clock under it and the
offscreen loop over it, so the same scene measured smaller in a window than
in a picture run by however much the game did up there. Nothing had shown the
gap until the three parts failed to add up. The window's clock moved; the
numbers a window reports are that much bigger than they were, and they now
mean what the offscreen ones mean.

A frame that was never timed answers nought rather than nothing. These are
measurements of calls that always happen, unlike the GPU's clock, which a
device may refuse.

`cost::Frame` carries the three beside `seconds`, and `cost::Costs` gives the
middle of each over its window, so a readout reads them the way it already
reads the whole.

## Acceptance criteria

- A part is reported with the wait for the display taken out of it, the same
  way the whole frame is, and never below nought. —
  `renderer::asked::the_submit_leaves_out_the_wait_for_the_display`
- Both loops report the three, the offscreen one included, since that is
  where a frame is measured without a window over somebody's screen. —
  `renderer::asked::both_loops_report_the_three_parts`
- The three parts of a window of frames each have a middle, and a window with
  no frames in it has none of them. —
  `cost::tests::the_middle_of_each_part_is_there_once_frames_are`
- The parts of a frame sum to its work, bar the remainder a readout names. —
  `cost::tests::the_three_parts_add_up_to_the_frame`

### Verified by hand

- The plate shows the three and the rest under the work line, and they move
  as you walk from a room to the village. — `./stand --cost`, or press F.
  Offscreen, with no window over anybody's screen:
  `./target/release/xanadu --go village --at 0.25 --day 3600 --sky fair
  --cost --picture-for 8 --picture-to /tmp/plate.png`.

## Out of scope

Splitting them further. Which of xanadu's rooms spends the update, or which
draw call is dear inside the submit, are the next questions and they want
their own instruments. This one says which of the three to point those at.

Timing the GPU side by part. The GPU's own clock is already split by pass,
per spec 0067, and the two splits answer different questions.
