# 0144 — A picture that is not in its own plane

**Status:** implemented
**Date:** 2026-12-09

## Goal

Let a surface have depth in its picture, not only a lean in its light.

## Why there is anything to fix

Jake, of xanadu's foam, 2026-12-09: *bubbles still look like texture on the
water without their own volume.*

Spec 0110 bends the normal, which tells the light where a surface faces and
tells the eye nothing about where it is. A painted dome is lit as a dome and
sits in exactly the plane of the quad it is painted on, so when you move it
slides with the surface instead of against it. That sliding is what reads as
paint, and no amount of bending fixes it.

xanadu cannot fix it with geometry either. Its foam's painted bubbles are
2.6 cm and the crust's own grid cells are 12.9, and a grid fine enough to
carry a bubble would be about 1800 across; xanadu's spec 0205 measured
240 at fifteen frames a second against fifty four.

## Behavior

**A ray that comes in at a slant enters the height field at one place and
meets its surface at another**, so the texel you see is not the texel under
your pixel, and the two part further the more edge-on you are. That parting
is the whole of what reads as depth.

`Instance::relief` is how deep that field runs, **in metres**, so a game says
how deep its relief is in the world it built and the same picture on a wall
and on a pebble says the same thing about both. Nought is no relief, which is
every surface in every game before this.

**The height is the bump map's alpha**, which spec 0110 does not read, so a
surface gets depth by writing one more channel of a texture it already has
rather than by binding another.

**The light is bent where the ray met the surface and not where the pixel
is.** A relief map that moves the colour and leaves the shading behind is two
surfaces in one, and at a slant they part by more than a bubble.

**The frame this is built on is not metres per unit of uv.** The cotangent
construction spec 0110 uses is the dual basis times the volume the screen
derivatives span, which spec 0110 never had to care about: it normalises both
axes and uses their directions alone. Relief needs the size as well, and
taking the length for the size is wrong by a factor that moves with the screen
derivatives. That is a per pixel error, and it draws as salt and pepper: it
did, for an hour, 2026-12-09.

### What the march costs

Twenty four steps, each read naming the gradients of the uv the fragment came
in with, taken before anything branches, because the loop stops when it has
crossed and its length is therefore per fragment.

**And the slant stops counting past a quarter.** The shift is the depth over
the cosine, so a pool seen from eye level asks for a march six bubbles long,
which at this many steps samples the field at random. Held at a quarter, the
furthest a ray travels is four times the depth, which over this many steps is
finer than a texel. What it gives up is that relief stops deepening past that
slant.

## Acceptance criteria

- depth moves where a slanted ray reads a picture — `relief::tests::depth_in_a_bump_map_moves_where_a_slanted_ray_reads_a_picture`
- a surface with no relief reads its picture where it lies — `renderer::scene::tests::a_surface_with_no_relief_reads_its_picture_where_it_lies`
- and relief moves it away from the eye, by more at a slant — `renderer::scene::tests::relief_moves_the_reading_away_from_the_eye_and_more_so_at_a_slant`
- the shader is the copy that runs — `renderer::scene::tests::the_shader_walks_a_height_field_the_way_the_engine_says`
- an instance is still small — `renderer::scene::tests::an_instance_is_small`

## Out of scope

- The silhouette. The quad's own outline is where it always was: relief
  moves what is read across a surface, not where the surface ends.
- Shadows cast by the height field onto itself.
- **xanadu's foam, which is what asked for this and cannot use it.**
  xanadu's spec 0205 bakes each bubble's own light into the paint, because that room's
  lamps are ten metres off and under the water and its crust carries a glow
  rather than a lit surface. Taken out and handed to the engine as a normal
  map instead, the crust comes out flat white: measured 2026-12-09, the
  bubbles survive only as a faint outline. So the paint shows a lit sphere,
  and relief then drags that painted highlight along the surface, which reads
  as a plate with a hard rim rather than a bubble with depth. Relief wants a
  surface the engine lights. The foam gets one only if that room gets enough
  light to shade a bubble, and how light that room is is Jake's.

## And the strength of the highlight with it

xanadu's street is the first surface to use this, a year's worth of reasons
after the foam that asked for it could not. It brought one term back with it.

A surface with depth has walls in it, and a wall sweeps the whole of its
angle in a texel or two. A lobe tighter than a texel then lands on scattered
ones rather than drawing a line, which reads as stippling along every joint,
and widening the lobe makes it worse because a wider lobe lights more of the
wall: measured on that street, 608 blown pixels at a pinpoint against 1532 at
a lobe five times wider. Only the strength turns it down, so `push_in_relief`
says it, as `push_bumped_surface` does.

The one caller before this was the picture test, whose shininess is nought,
so no highlight is drawn whatever the strength says.
