# 0119 Where a surface begins

**Status:** implemented
**Date:** 2026-11-30

## Goal

A texture can be a field rather than a stencil, and the instance wearing it
says how thick that field has to be before there is a surface there.

## Why there is anything to fix

Jake, looking at a photograph of a real sky: the clouds could look like
this, and in general be more dynamic, it doesn't always have to be stormy,
sunny, cloudy, clear blue.

xanadu's sky is one of four baked pictures. What makes cloud out of a field
of noise is a threshold, and that threshold was applied when the picture was
baked, so the only way to have a different amount of cloud was to bake
another picture. Four of them at the size the sky now needs is 64 MB, and
every weather between two of them was a weather that could not be drawn at
all.

**And it cannot be faked by fading.** The obvious cheap answer is to
cross-fade two of the four, which that game already does for a minute at
midnight. It does not work and the picture says so: overcast is biased past
one precisely so the noise is cleared and there are no breaks, and half of a
lid is a lid at half strength. What comes out is a flat grey veil, not a
broken sky.

So the threshold has to move at draw time.

## Behavior

**Two numbers on an instance, as one type.** `Cut::at` is where in the
texture's alpha the surface begins and `Cut::over` is how much further up it
takes to arrive in full. One type rather than two arguments because they are
one idea and neither says anything alone, and because a push that takes them
apart runs out of arguments. The alpha a fragment ends up with is

    saturate((sampled - cut.at) / cut.over)

before the instance's own alpha tints it, so a game can still dim a cut
surface the way it dims any other.

**`Cut::WHOLE` is the picture itself**, which is what `Instance::new`
hands out and therefore what every push but `push_cut` carries. Not one
pixel of any game moved: all twenty nine of this engine's pictures came back
unchanged.

**Before the discard and before the tint.** A texel cut away costs the
sample and no more, and spec 0047's cutout tests the cut alpha rather than
the raw one, so a surface casts the shape it is actually drawn in.

**Three entry points read it**, through one `cut_alpha` in the shader:
`fs_main`, `fs_cutout` and `fs_sky`. A surface that is cut is cut wherever
it is drawn, including into a shadow map's depth and behind everything as a
backdrop.

**A width and not a slope**, because a width is the thing you can see: it is
how soft the edge is, in the units the picture is written in.

**Two floats and not one, which is the part worth defending.** A threshold
on its own cannot say how soft the edge is, and baking the softness into the
picture does not work: a field scaled steep enough to ramp over a third of
its range saturates at both ends, and the threshold then has nothing left to
move through. It is eight bytes on every instance in the engine, twice the
bargain spec 0105 struck for `glow`, and it takes the struct from 76 bytes
to 84. One vertex attribute and not two, the pair going up as a `Float32x2`. The cap in `an_instance_is_small` moved from 80 to 88 and the reason
is written beside it.

What it buys is four textures down to one wherever a game has been baking a
threshold, which for xanadu's sky alone is 48 MB: six times what the field
costs back at any instance count this engine has ever drawn.

**Its own push.** `Scene::push_cut`, for the reason `push_bumped` gives:
`push_surface` is the funnel sixteen games call by name, and two more
arguments there is two numbers typed out at every one of those call sites
for a thing a handful of surfaces use.

## Acceptance criteria

- A surface with no cut asked of it is the picture itself. —
  `renderer::scene::tests::the_default_cut_is_the_alpha_as_sampled`
- And a cut says where a field stops being nothing and starts being a
  surface, as a ramp and not a step. —
  `renderer::scene::tests::a_cut_says_where_a_field_becomes_a_surface`
- The shader runs that same formula, written out rather than compared
  loosely, since a near miss is the shape the drift takes. —
  `renderer::scene::tests::the_cut_is_the_same_formula_in_the_shader`
- An instance is still small, and the two floats are where the pipeline
  expects them. — `renderer::scene::tests::an_instance_is_small`
- The cutout still tests one number in the places it is tested, now against
  the cut alpha. — `text::tests::the_cutout_is_one_number_in_three_places`

### Verified by hand

- **All twenty nine of this engine's pictures**, which is the claim that the
  default changes nothing, asked of every surface the engine draws at once.
- **xanadu's sky**, which is the thing this was built for and where the
  regression guard actually lives: its blessed sky references are drawn
  through a cut from one texture, so a change to this arithmetic moves them.

## Out of scope

**A cut on the glass and water passes.** Both have their own account of
alpha, spec 0018's thickness and spec 0092's refraction, and neither reads
the texture's alpha as a coverage. Nothing has asked.

**Per-texture softness.** `cuts_over` is a property of how a picture was
baked rather than of the instance wearing it, so it arguably belongs with
the texture. The engine has no per-texture metadata and inventing some for
one float is the larger change.
