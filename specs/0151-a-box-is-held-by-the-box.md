# 0151 A box is held by the box

**Status:** implemented
**Date:** 2026-12-19

## Goal

`Frustum` can be asked whether any part of an axis-aligned box is in
front of the camera, rather than only whether a sphere round it is.

## Why

The renderer culls by sphere and is right to. It asks the question once
per instance of every mesh in the frame, a sphere is four operations
against a box's eight with a select each, and the error a sphere makes
is the harmless one: it keeps some things that are wholly outside,
never drops one that is in.

A caller that asks the same question six times a frame is not that
caller. Xanadu's spec 0308 gates every water surface in the building on
whether anybody can see it, and one of those is a brook a hundred and
sixty metres long and three across. The sphere round that reaches
eighty metres in every direction from its middle, so it is in front of
you from nearly anywhere in the world, and asked by sphere the gate
saved a tenth of a millisecond of the sixteen it was built for.

The box is the honest shape of a long thin thing.

## The thing that decides the whole of it

Taken a plane at a time, against the corner of the box furthest along
that plane's own normal. If even that corner is behind the plane, every
other corner is too and the whole box is out. Six planes, one corner
selected per plane, no loop over eight corners and no transform.

It keeps `holds_sphere`'s error, and on purpose: it says yes to some
boxes wholly outside, in the corners where two planes both pass them,
and never no to one that is in. The whole file is written round that
being the right way round.

## Behavior

- `Frustum::holds_aabb(Aabb) -> bool`, beside `holds_sphere` and
  `holds_all_of`.
- Nothing in the engine calls it. The renderer's own culling is
  unchanged and stays by sphere.

## Acceptance criteria

- A box in front is held and one behind is not. —
  `camera::tests::a_frustum_holds_a_box_by_the_box`
- And a long run beside you is not held, where the sphere round it is,
  which is the case this exists for. — the same test

## Out of scope

**The renderer's cull.** Changing that to boxes is a different question
with a different answer: it is per instance, it is in the hot path, and
the sphere's error costs it nothing it can measure.

**An oriented box.** Every caller so far has an axis-aligned one, and a
turned box wants its own question rather than this one with a transform
bolted on.
