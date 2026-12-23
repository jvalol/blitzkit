# 0146 — A layer for see-through things

**Status:** implemented
**Date:** 2026-12-10

## Goal

Let a game say which of two see-through meshes is over the other, and draw
each layer whole before the next one begins.

## Why there is anything to fix

Nothing orders two see-through meshes against each other. Spec 0018's
far-then-near is the two sides of one mesh, and which of two runs goes first
is their meshes' ids, which is the order the meshes happened to be made in.
Spec 0099 met this once, with a cloud deck a world's trees painted themselves
over, and answered that one case with a flag meaning drawn last.

xanadu's baths are the general case. A sheet of water, a crust of foam a
centimetre over it, and bubbles standing half sunk in the crust, all three
see-through. The water's mesh is made after the crust's, in the same
function, so the water painted over the crust and the tub read as having no
foam in it at all. That the crust goes on top is a fact about the baths; that
its mesh is made first is a fact about a function.

Distance cannot answer it either. Two sheets a centimetre apart have the same
middle to within the error of measuring it, so a sort by distance picks
between them by rounding.

## Behavior

A mesh carries `over`, which is how late it is drawn among the see-through
things. Nought is among the world's own and is where every mesh starts;
`OVER_THE_WORLD` is over all of them and is where `add_shell_mesh` puts a
shell, which is spec 0099 unchanged and stated in the general lever rather
than beside it. `Renderer::draw_over` is how a game asks for one of the rungs
between. A number above `OVER_ALL` is held at the top rather than dropped out
of the picture.

The layers are inside spec 0018's two sides and not outside them. Each pass
is already a rough sort, the far side of a thing being behind its near side,
and the layers order what that cannot. Swapped round so that a layer is drawn
whole, both its sides before the next layer begins, a cloud deck overhead goes
in after the trees under it rather than before them, since from below a deck
is drawn by its far side: measured 2026-12-10, the garden's crowns came out
washed over with cloud.

What that costs is that a higher layer's far side is still drawn before a
lower layer's near side. xanadu's bubbles are see-through and stand half sunk
in the crust, so a bubble's far half goes down before the crust does and the
crust paints over it: a bubble is one coat now where it used to be two, and
xanadu answers that by asking for one coat twice as thick.

The solid batches are walked with the same loop, which they do not need, the
depth buffer ordering that pass whatever order it is drawn in.

`OVER_THE_WORLD` is four, which is the deepest stack anything has asked for:
the baths are water, crust, bubbles and steam at nought to three, and a shell
is over the lot. Raising it costs one more walk of a frame's batch list.

`OVER_THE_SKY` is five, and is over the shell. **Because a cloud is two
meshes and one of them stands on the other.** `add_shell_mesh` puts
everything it makes at `OVER_THE_WORLD`, which is right for a cloud deck's
painted sphere and leaves the lumps standing on that sphere in the layer with
it, where the order is mesh order and the sphere in xanadu is made seventeen
lines later. Measured on the garden frame under an overcast sky: where the
paint and the lumps disagreed, the paint was on top of 82.9% of them, and
lifting the paint half a kilometre above every lump changed nothing, because
none of it was ever about where the two were. Jake: *the clouds are hidden*.
It is the same fault this layering was written for, where the baths' water
painted over the foam above it.

`OVER_ALL` is six, and is over that. **Because over the world is the
wrong answer for a thing that leaves it.** This was `OVER_THE_WORLD` and said
in the same breath as it until 2026-12-20, when xanadu's Bifröst climbed past
the sky: the bridge reaches 2,600 metres, that world's highest cloud deck
hangs at a thousand, and the rail at the top of the climb had cloud painted
over it a metre from the eye. Jake: *clouds appear over it*. A game puts a
thing that stands above its own sky here.

## Acceptance criteria

- a mesh given a layer is drawn after one in a lower layer, whatever order the two were made in — `renderer::asked::a_see_through_mesh_is_drawn_in_the_layer_it_was_given`
- a shell of sky is still drawn over what is under it — `renderer::asked::a_shell_of_sky_is_drawn_over_what_is_under_it`
- and is still a sky, now at `OVER_THE_WORLD` — `renderer::asked::a_shell_of_sky_is_a_sky`
- a mesh at `OVER_ALL` is drawn over a shell of sky, whatever order the two were made in — `renderer::asked::a_mesh_at_the_top_layer_is_drawn_over_a_shell`
- a shell at `OVER_THE_SKY` is drawn over another shell, whatever order the two were made in — `renderer::asked::a_shell_over_the_sky_is_drawn_over_another_shell`

## Out of scope

- Sorting see-through meshes within a layer. Inside one, the order is still
  the meshes' ids, which is what the layers are for saying when it matters.
- Depth from a see-through surface. The crust that asked for this writes
  none, so a bubble behind a ridge of it is no longer hidden by that ridge;
  xanadu answers the one case this cost it, the sunk half of a bubble, by
  drawing a dome rather than a ball.
- Sorting the two sides against the layers. A layer drawn whole is the
  arrangement a bubble standing in a sheet wants and the arrangement a cloud
  deck overhead refuses, and nothing here can tell which a game meant: what
  decides is where the eye is, which the engine knows and the layer, written
  once at the upload, does not.
- The `shell` flag, which this replaces. It was the order and nothing else,
  `sky` being what picks the shader.
