# 0149: a pool that grows is not copied whole

**Status:** implemented
**Date:** 2026-12-12

## Goal

A mesh handed over with a few more triangles than last time costs what
changed, rather than every vertex, index, hierarchy node and triangle in the
building.

## Why there is anything to fix

Jake made a clip and said the framerate was choppy. Watching the arcade's
memory while it rendered offscreen said why something was wrong even if it
did not say what he was seeing: 9 MB after five seconds, 414 MB after ten,
9,807 MB after fifteen. About two gigabytes a second, which is the shape of
fault the `blitzkit-walk-the-building` skill already warns about and a
different cause.

Two things together did it, and each one covered for the other.

`room` asks for exactly what is wanted and never shrinks, which is right for
a surface that is the same size every frame. xanadu's field pond and the
baths' crust of foam are not that: they are handed over every frame with a
few more triangles than last time, so each one took a brand new buffer and
dropped the one before it. At 242 MB of pool that is some eighty five
megabytes made and thrown away, about twenty times every two hundred frames.

And `upload_pool` wrote the whole pool whichever branch it took. Spec 0107's
note in `patch` already said so: "a tree that outgrew its place still goes
the long way". A pool is only ever appended to or written over in place, so
everything before the first changed byte was already on the card.

`write_buffer` only stages its bytes, and staging comes back when something
is submitted. Offscreen, where nothing waits for a display, that is what the
gigabytes were.

## Behavior

`upload_pool` is told where the first changed byte lies in each of the four
pools, and writes from there. A buffer it has to make again is made half as
big again as it needs, so a mesh that creeps settles rather than allocating
every frame.

`Renderer::pooling` says what the pool has cost: how many buffers have been
made, and how many bytes have been handed to the queue.

The top level is not this. It is built again rather than appended to, so
every node may have moved and it writes the whole of itself.

## Acceptance criteria

- the same updates cost the same in a big building as in a small one — `renderer::tests::a_creeping_mesh_costs_what_changed_and_not_what_else_is_pooled`
- a mesh handed over at the same size still moves nothing — `renderer::tests::an_updated_mesh_does_not_grow_the_pools_for_ever`
- a mesh still lies where the pool says it does — `renderer::tests::the_pool_holds_every_mesh_where_it_says`

### Verified by hand

Sixty updates of a mesh that gains a cube each time, in a building with four
other meshes and in one with eighty:

| | small building | big building |
| --- | --- | --- |
| as it was | 51.3 MB | 160.2 MB |
| now | 7.77 MB | 7.71 MB |

The point is the second row being flat, not the figure. Both halves are
needed for it: with no room to grow, every update takes the allocating branch
and writes everything anyway.

In the arcade, from Jake's clip at `-201.43 11.56 -12.82 / eye 13.11 / yaw
121.2 / pitch 8.1`, pool bytes written per 150 frames fell from 1,711 MB to
10 MB by the end of a fifteen second run. The process settled at about 3.2 GB
and stayed there for eighty seconds, against 9,807 MB and climbing after
fifteen.

## Out of scope

**What Jake is seeing.** The frame at that pose is about 51 ms of work at
every hour of the day, measured at eight of them, and `MAX_DELTA_TIME` is 50
ms. A frame sitting on the cap is a world whose speed changes with the
weather, which is the choppiness. This spec takes away a leak that was
making the machine worse the longer he played; it does not take 51 ms down to
30. That is the field's triangle count and xanadu's business.

**The dead ranges.** A range a regrown mesh left behind is still dead. It is
now dead and quiet rather than dead and copied, which is the difference that
mattered; reclaiming it is a free list and nobody has needed one.
