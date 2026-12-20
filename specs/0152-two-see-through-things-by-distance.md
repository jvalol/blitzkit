# 0152 — Two see-through things, by distance

**Status:** draft
**Date:** 2026-12-20

## Goal

Inside a layer, draw two see-through meshes in the order their distance from
the eye says, so which one comes out on top stops depending on the order
their meshes happened to be made in.

## Why there is anything to fix

Spec 0146 says it in its own words: *which of two runs goes first is their
meshes' ids, which is the order the meshes happened to be made in.* It gave
the game a lever for the cases where that is wrong and left the general
question open, because the case in front of it was two sheets a centimetre
apart, where distance picks by rounding.

That lever is the right answer for sheets that are always in the same order,
like the baths' water and the crust over it. It is the wrong shape for things
whose order changes as you walk, and a bridge is exactly that. xanadu's
climb has four see-through surfaces over one another up at the head: the
deck, the soffit under it, a kerb either side, and the cloud decks the bridge
passes through. Which of them is nearer the eye depends on where you stand
and which way you look, and nothing in the engine asks.

**What this does not claim.** Jake, 2026-12-20, standing on the landing nine
hundred metres up: *there is stippling from the rails or interference with
clouds.* That report is what sent anybody looking here, and the link is not
proved. The ordering gap above is real and is in writing in spec 0146
whatever the stippling turns out to be; a wrong order between two blended
surfaces gives a wrong colour over the whole overlap, and a hard edge that
follows a cloud's own shape wants something that varies pixel by pixel. The
two may be the same fault and may not. This spec is worth doing on its own
account, and closing it is not the same as answering him.

Two things that were checked and are not the cause. The see-through pass
already tests the depth buffer without writing to it, per `depth::
translucent_state`, so it is not opaque geometry's rule applied to glass.
And each run is already drawn twice, front faces culled then back, which is
spec 0018's back-to-front for one roughly convex mesh.

## Behavior

Inside each of spec 0146's layers, the see-through runs of that layer are
drawn farthest first.

A run's distance is that of the instance in it that is farthest from the eye.
One number for a run is the whole of what batching allows, and it is right
whenever a run's instances do not straddle another run's, which covers every
case named above: the deck, the soffit and each kerb are one instance each.

The sort is stable, and two runs whose distances are nearer together than the
depth buffer can tell apart at that range count as equal. `Depth::resolves_at`
is already that number and is already in the engine. So spec 0146's two sheets
a centimetre apart are equal here at every distance where the rounding it
describes would bite, the layer decides them as it does now, and inside a
layer they keep the order they have today.

The layers stay outside this and spec 0018's two sides stay inside it, which
is the arrangement spec 0146 settled and measured. A layer is drawn whole,
its far side then its near, and this orders the runs within each of those.

The opaque pass is not sorted. The depth buffer orders it whatever order it
is drawn in, and spec 0146 already pays for walking the solid batches once a
rung rather than branching.

## Acceptance criteria

- Two see-through runs in one layer come back farthest first, whichever order
  their meshes were made in. —
  `renderer::scene::tests::see_through_runs_are_ordered_by_distance`
- Reversing the order the two meshes are made in does not change the order
  they are drawn in. —
  `renderer::scene::tests::the_order_meshes_were_made_in_stops_deciding`
- Two runs closer together than the depth buffer resolves at that range keep
  the order they have now, at every distance inside the band
  `Depth::fights_past` names. —
  `renderer::scene::tests::runs_the_buffer_cannot_separate_keep_their_order`
- A layer is still drawn whole, and the sort does not move a run out of its
  own layer. — `renderer::scene::tests::the_layers_still_come_first`
- The solid pass comes back in the order it comes back in now. —
  `renderer::scene::tests::the_solid_pass_is_not_sorted`

### Verified by hand

- **The head of a part-built bridge.** `./stand --spans 3` in xanadu, walked
  up to the landing and turned on the spot. The deck, its soffit, both kerbs
  and a cloud deck are all in view at once and their order changes as you
  turn.
- **The baths**, which is spec 0146's own case and must be unchanged.
  `./stand --go baths`, looking down into the water from above and up at the
  crust from inside the pool.
- **What a frame costs.** `--cost` in xanadu, per spec 0148, before and after.
  The arcade pushes a few hundred runs a frame and sorting that is expected to
  be nothing, but expected is not measured.

## Out of scope

**A run whose instances straddle another run's.** One distance a run cannot
order those, and ordering them wants the see-through pass drawn instance by
instance rather than run by run. That is a bigger change, it gives up the
batching, and nothing in these games has yet wanted it. Say so here rather
than leaving the next reader to find out by looking.

**Order-independent transparency.** Depth peeling or a weighted blend would
make all of this unnecessary and would cost a second target and a second pass
of every see-through thing in the frame. A sort of a few hundred runs is the
cheap nine tenths.

**Triangles inside one mesh.** Spec 0018's two sides are the answer there and
are unchanged. A mesh that is not roughly convex still blends its own
triangles in the order they are indexed.

**Whatever the stippling turns out to be**, per the note above. If this does
not answer it, that is a separate hunt and wants its own spec.
