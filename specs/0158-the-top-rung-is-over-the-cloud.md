# 0158 The top rung is over the cloud

**Status:** implemented
**Date:** 2026-12-23

## Goal

`OVER_ALL` means over everything, the weather included.

## Why

Jake, looking up the arc of Bifröst through a fair sky: *the rainbow
seems invisible, or drowned out by the clouds, it should stay visible and
translucent.*

Spec 0146 gave see-through meshes rungs, and `OVER_ALL` was the top one.
xanadu's own spec of that number used it to lift the bridge's deck clear of the sky,
which worked for as long as a cloud was a mesh drawn in the same pass.

Spec 0155 made the weather a body of air, which is a pass over the whole
frame after every mesh. **No rung of an earlier pass can be over a later
pass**, so that fix went quietly out from under itself: nothing
failed, nothing was logged, and the deck simply stopped being on top.

The march does stop at what the scene drew, but it reads the depth
buffer, and a see-through mesh writes no depth. So the ray walks straight
past the deck and lays the whole column of cloud over it.

## Behavior

**The mesh pass draws the rungs below the top one.** Its loop runs
`0..OVER_ALL` where it ran `0..=OVER_ALL`.

**A pass after the cloud draws the top rung**, on the same pipelines,
with the same read-only depth, loading the frame rather than clearing it.
It is skipped outright when no mesh in the frame stands on that rung,
which is almost every frame in almost every game.

**It is timed as its own pass**, `cost::OVER_CLOUD`, so `--cost` says what
it takes rather than hiding it in the mesh pass.

## Acceptance criteria

- The top rung is drawn after the cloud, and timed after
  it. — `renderer::asked::the_top_rung_is_drawn_after_the_cloud`

### Verified by hand

- From the foot of Bifröst under a fair sky, the arc rises through the
  weather whole, translucent, with cloud behind it.

## Out of scope

**Cloud in front of a thing on the top rung.** It is not drawn, which is
the trade xanadu's own spec of that number already names and accepts: a cloud between
you and the far end of the arc no longer covers it. Getting that right is
order-independent transparency, for a surface that is see-through anyway.
