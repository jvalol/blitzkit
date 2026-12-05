# 0136 The air's column at its own texel centres

**Status:** implemented
**Date:** 2026-12-04

## Goal

The row that says how thick the air is at a height is read inside its first
and last texel, so the top of the column is never the bottom of it.

## Why there is anything to fix

Spec 0122 draws the air as one sphere at its own top and works the column
out from the ray, reading a game's row of texels at the height of each
sample. This engine has one texture sampler and it repeats, which is what a
model's wrapped picture wants and what a ramp never does: at the top of the
column the linear filter blends the thinnest air in the row with the
thickest, because the thickest is the first texel and the first texel is
what lies across the seam.

Seen from orbit that drew a bright arc round the planet, detached from its
limb by a band of nothing, with the densest air in the table painted on the
outside of the sky. Jake, of the whole of it: *go after the air.*

**Four readings, three of them negative**, because the arc looked like
every other thing first:

- With `--clouds none` the arc, the dark band and the faceted darts are
  unchanged, so no deck draws any of it.
- With the arcade's air `floor` set to the ground rather than to
  `sky::air_stops_at`, unchanged, so the deck's cut is not what chops the
  column.
- With the air mesh refined from 64 by 32 to 512 by 256 the arc brightened
  from 0.39 to 0.88 and its cliff stayed put, which says it is a function of
  how finely the shell is sampled and not of where the shell's edge is.
- The march itself, dumped into the colour: across the dark band the chord
  and the light are both continuous and the densest texel read is exactly
  nought, and a few pixels further out it is 0.21, higher than anywhere in
  the fifty pixels before it. A row that reads denser as the ray climbs is a
  row being read from the wrong end.

`lighting::through_air_between`, the Rust copy of the march, could not have
caught this: it is handed `thick` as a function and calls it, where the
shader is handed a picture of `thick` and samples it. The two have disagreed
since the picture existed.

## Behavior

**`a_texel_of_its_own` clamps the height to the row's own texel centres.**
Half a texel in at each end, so the filter never reaches across the seam and
a row of any length is read where its values actually stand.

**The width comes from the texture.** `textureDimensions` rather than a
number in the shader or a uniform, so nothing has to be told how long a
game's row is, and a game that changes it changes nothing here.

**It costs nothing below the air.** Spec 0122's ball is only drawn from
outside itself, so a frame from the ground and a frame from a thousand
metres up are byte identical either way; measured on both, nought pixels of
1,137,600 moved. What changes is the limb, which is the only place the top
of the column is most of what a ray sees.

## Acceptance criteria

- A ball of air whose row is empty above its halfway mark draws a visibly
  smaller disc than one whose row is solid, rather than reaching the rim
  either way. — `renderer::asked::the_air_s_column_does_not_wrap_round_to_its_own_floor`

### Verified by hand

- `--orbit --seed 123124 --radius 213451 --day 40` at 26 seconds, scanned
  across the limb: the profile falls from 0.96 to nothing over fifty pixels
  and stays there, where it used to fall to nothing, hold for eight pixels
  and climb back to 0.39.

## Out of scope

**Every other read through this sampler.** A model's own picture and spec
0132's mask both want the repeat, which is why the sampler has it. Only a
ramp is read by a coordinate that means a position in the row rather than a
position on a surface, and the air's is the only ramp.

**A clamping sampler of its own.** A second sampler in the surface bind
group would say this in the type rather than in the one call that needs it,
and would be a bind group layout, a binding and a shader entry to carry one
clamp.

**Whether the limb should drown the stars.** It does not, at this density,
and spec 0122's `DENSEST` was tuned on the claim that it does. That is a
number in the arcade and a separate question from where the row is read.
