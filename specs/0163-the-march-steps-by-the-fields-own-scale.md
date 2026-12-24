# 0163 The march steps by the field's own scale

**Status:** implemented
**Date:** 2026-12-24

## Goal

Keep a cloud that is stretched wider from costing more to walk than one
that is not, since nothing in a bigger field needs finer sampling.

## Behavior

Spec 0155's march steps 24 metres down the ray, whatever it is walking
through. That number was picked against a field laid at 1,100 metres a
turn, which is to say the stride was always a share of the field's own
scale, written as a distance because there was only ever one scale.

A game that stretches the same field wider is drawing bigger clouds out of
the same noise, and bigger clouds do not want finer samples. Stepping them
at 24 metres spends three times the march on a field whose smallest
feature is three times as big: xanadu's storm, which lays the field at
3,400 metres a turn, took the cloud pass from 6.2 milliseconds to 9.1
before this and reads the same after it.

So the stride is a share of the field's own turn: `cloud::apart_for`, the
turn over `SAMPLES_A_TURN`, which is written as the 1,100 metres the old
stride was chosen against over the 24 metres it was. A field still laid at
that scale is still walked at 24 metres to the metre, so every sky drawn
before this is drawn the same after it and only a field stretched off that
scale moves at all. A frame that walks several clouds at
once steps by the finest of them, since one ray cannot have two strides
and the smallest field is the one with something to lose.

The sample count is still bounded: at least `FEWEST` for a ray that meets
the shell at all, and at most `MOST`, which is a cap and not a budget.

## Acceptance criteria

- The stride at the scale the old number was chosen against is still that
  number, within a tenth of a metre. —
  `renderer::cloud::tests::the_stride_at_the_old_scale_is_the_old_stride`
- A field stretched three times as wide is walked in about a third of the
  samples. — `renderer::cloud::tests::a_wider_field_is_walked_in_fewer_steps`
- A ray that meets the shell at all is walked at least `FEWEST` times, and
  no ray more than `MOST`. — `renderer::cloud::tests::the_steps_are_still_bounded`
- Several clouds at once are walked by the finest field among them. —
  `renderer::cloud::tests::the_finest_field_sets_the_stride`

### Verified by hand

- The storm costs what the fair sky costs. — xanadu's village with
  `--sky storm --cost`, reading the cloud line.

## Out of scope

A stride that grows with distance down the ray, which is the other way to
spend less on the far end of a march and is a different measurement.
