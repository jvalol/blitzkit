# 0169 A mesh handed back its own triangles

**Status:** implemented
**Date:** 2026-12-30

## Goal

`update_mesh` is the one path a game runs every frame, and water runs it: a
surface that moves is the same triangles in new places. It was tracing the
edges of those triangles twice and sending the index list back to the card,
all of it work on a list that had not changed.

## Behavior

A mesh handed an index list identical to the one already in the pool for it
keeps the edges it has. Nothing is traced, nothing is written to the index or
the edge pool, and neither range is sent to the card. The compare that decides
this is a memcmp against the pool, which already holds what was uploaded.

The trace reads the index list and nothing else, so identical lists trace
identical edges. A mesh whose triangles do change is unaffected: xanadu's crust
of foam rebuilds its triangles every frame and costs exactly what it did.

A tree that outgrows the room it had is given a quarter more than it needs. A
tree over the same triangles in new places can want a different number of
boxes, so a surface rebuilt every frame can want a handful more most frames,
and each of those wants abandoned a range, appended another, and sent the whole
pool back to the card.

And a mesh whose tree outgrew its room reports the edge count it was just
written, rather than the one it had. The two branches disagreed about that: the
one that wrote a tree in place took the new count and the one that appended
kept the old, which is larger, so the trace drew whatever was past the end of
the mesh's own edges.

## Acceptance criteria

- The same triangles trace the same edges wherever their corners have moved to,
  and two different lists do not. —
  `mesh::tests::the_same_triangles_trace_the_same_edges`
- A regrown tree is given room for the wobble measured in xanadu's baths, and
  never less room than it holds. —
  `renderer::tests::a_regrown_tree_has_room_to_wobble`

### Verified by hand

Measured in xanadu's baths, standing at the foot of the well and looking back
at the pool and the hot tub, which is where Jake reported the stutter.

- One upload of the pool's surface, 24,001 nodes: 6.4 ms, of which the surface
  itself was 0.06 and holding it in the tub 0.03. Tracing the edges was 2.43 ms
  to decide the fit and 2.48 ms again to write them; the tree was 1.6. After
  this, 1.7 ms. The hot tub went 7.4 to 2.2 the same way.
- The crust of foam, whose triangles genuinely change, cost 7.7 ms before and
  7.5 after, which is the control: the compare fires on the two sheets whose
  triangles do not change and on neither of the ones that do.
- 345 regrows in eight seconds became rare, and with them the frame that sent
  8.8 million nodes back to the card. The 95th frame went 43.7 ms to 20.9 and
  the worst 93.7 to 42.3.
- The whole aim went 29.2 ms to 17.2.

## Out of scope

The crust of foam at 7.5 ms a frame, which is the largest thing left in that
room and is real work: its triangles change, so there is nothing here to skip.

A regrow still sends the whole pool to the card rather than the range that
moved. With a quarter of room a regrow is rare, so the frame it costs is rare
too, and the fix is a second question about what `upload_pool` is for.
