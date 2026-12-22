# 0154 A mirror that goes on

**Status:** implemented
**Date:** 2026-12-22

## Goal

A mirror wears a chain of pictures rather than two, so a pair of them recedes
as far as the game pays for instead of stopping at the second bounce.

## Why it belongs here

Spec 0091 capped a mirror at two textures and spec 0094 said why: a target is
right for one camera, so the picture a pane shows depends on which pass is
looking at it. The screen's one, and the one it wears inside the mirror
facing it. Two cameras, two pictures.

Two is also where it stopped. `is_the_deepest` leaves the glass out of the
second pass entirely, so the far wall at that depth is drawn as the wall
behind it. That is deliberate and it is what Jake saw: *the background is
brown in one and grey in the other when really the reflection should be of
the opposite mirror.* One mirror's recession ends on its own panelling and
the other's on brick, so the pair disagree about a room that is supposed to
be symmetric. The disagreement is not a bug in either picture. It is the
second bounce being the last one, and the two walls having different things
behind them.

**Two is not a property of the problem.** It is one number in one `const`
and a pair of fields on `Mirror`. The recursion is the same at every depth:
the picture at level *n* is the room seen from the camera that fills level
*n − 1* of the mirror facing this one, reflected again. Nothing in that
needs to know how deep it is.

## Behavior

**`Scene::mirror(chain, on_plane, normal)`** takes a slice of targets
instead of two. `chain[0]` is what the glass wears on the screen, and each
one after it is what the glass wears inside the picture before it. A chain
of two is exactly what spec 0091 did.

**The deepest level holds no glass**, unchanged from spec 0091: a mirror
there would want a picture that does not exist, and a black rectangle at the
end of the recession is worse than the wall behind it. What changes is only
how far away that end is.

**Deepest first**, so a level always samples this frame's picture of the one
below it rather than last frame's.

**Capped at `MAX_BOUNCES`, which is eight.** Each level of each mirror is a
whole pass over the scene, so two mirrors eight deep is sixteen passes and a
screen. A chain longer than that is cut to it and the overflow counted
through `Turned`, the way a mirror over `MAX_MIRRORS` already is. Eight is
not a measurement; it is the point past which the next copy of a room is
under a pixel across in anything this engine has drawn.

**A game pays for depth in pixels as well as passes**, and it chooses: the
targets are the game's own, so it may make each level smaller than the one
above it. The engine never picks a size.

**`Renderer::resize_target`** makes an existing target over at a new size,
keeping its id, so a game that sizes its mirrors off the frame can say so
again when the frame changes. A target's size is a resolution: spec 0092's
glass samples by screen position, so anything smaller than the frame is the
picture the screen would show read off fewer pixels than it is drawn on.
xanadu's were 640 square against a window half as many again across, which
Jake read as blur in the Rubik's cube. It does nothing to a texture that is
not a target or to one already that size, so a game may call it every
frame.

## Acceptance criteria

- A chain of two orders the same four passes spec 0091 ordered, deepest
  first — `renderer::tests::two_mirrors_two_deep_order_as_they_always_did`
- A chain of four orders eight passes, deepest level first — `renderer::tests::a_longer_chain_is_filled_from_the_bottom`
- Each level is drawn from the camera that fills the level above it in the
  mirror facing it — `renderer::tests::each_level_looks_through_the_one_before_it`
- The glass in a pass wears the level below the one being filled — `renderer::tests::a_pane_inside_a_mirror_wears_the_next_level_down`
- And no glass at all in the deepest — `renderer::tests::the_deepest_pass_has_no_glass_in_it`
- A chain longer than the cap is cut and counted — `renderer::scene::tests::a_chain_past_the_cap_is_cut_and_counted`
- A chain of one is a mirror with no recession rather than a panic — `renderer::tests::a_chain_of_one_is_a_mirror_that_shows_no_mirror`
- No chain is no mirror — `renderer::scene::tests::a_mirror_with_no_pictures_is_not_hung`

## Verified by hand

- `resize_target` gives a target the new size and leaves its id alone. It
  makes GPU textures, which no test in this crate may do. Measured instead
  through xanadu's corridor: at 640 square the reflected room is soft and
  at the frame's own size it is not, same pose, same frame.

## Out of scope

- Resizing the deeper targets. The game makes them and knows how small the
  fourth copy of its room is on the screen; the engine would be guessing.
- More than two mirrors. `in_what_order` reads "the other one", which is
  what spec 0091's cap of two makes meaningful. A third wants saying which
  mirror a level looks through, and nothing has asked for one.
