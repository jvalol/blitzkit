# 0162 A cloud says how it stands in its band

**Status:** implemented
**Date:** 2026-12-24

## Goal

Let a game draw a thunderhead and a marine layer out of the same march, by
saying where in its own band of air a cloud's weight sits.

## Behavior

Spec 0155's cloud is a shell between a floor and a ceiling, and the field
inside it is shaped by a band: nothing at the floor, rising over the first
share of the height, holding, then thinning out under the ceiling. Those
two shares were written into the shader as 0.18 and 0.42, one profile for
every sky there is, and the comment on them said so: one band of air
holding every kind of cloud.

That is enough for weather that lies in sheets and not for weather that
piles up. A thunderhead has a flat base you could put a ruler on, its
weight low, and the rest of it standing up through the whole of its own
depth. Given a taller shell the old profile thinned it out from two fifths
of the way up, so a storm came back as a deeper haze rather than a tower.

So the two shares belong to the cloud and not to the shader. `Cloud::rises`
is how much of the height it takes to come up off the floor, and
`Cloud::thins` is how much of it, at the top, is spent thinning out under
the ceiling. Both are shares of the band's own height.

A sheet is 0.18 and 0.42, which is what every cloud drawn before this used
and what the engine's own example still passes: up over the first fifth
and thinning away through the top two fifths. A thunderhead is nearer 0.05
and 0.18, a flat base with its weight held until the last fifth of the way
up.

Neither may be nought, since the band divides by them. Nought or less is
read as the least share the march can tell apart, which keeps a cloud that
asks for a hard edge from taking the whole shell with it.

The arithmetic is in `renderer::cloud::banded`, beside the rest of the
march's CPU half, and the shader works the same expression on the numbers
it is handed in `banks.y` and `banks.z`, which were spare.

## Acceptance criteria

- The band is nought at the floor and at the ceiling, and full between. —
  `renderer::cloud::tests::a_band_is_nothing_at_its_own_edges`
- A thunderhead's profile still has its weight near the top where a
  sheet's has thinned away. — `renderer::cloud::tests::a_tall_profile_holds_where_a_sheet_thins`
- A share of nought does not divide by it. —
  `renderer::cloud::tests::a_profile_of_nothing_is_read_as_the_least_there_is`
- A cloud carries its profile to the shader. —
  `renderer::asked::a_cloud_hands_over_its_band`

### Verified by hand

- A storm reads as a tower rather than a haze. — xanadu's spec 0347, which
  is what asked for this.

## Out of scope

The threshold the field is cut at, which stays one number for the whole
height. An anvil spreading out at the top wants coverage that grows with
height, and that is a second thing to measure rather than a number to add
beside these two.
