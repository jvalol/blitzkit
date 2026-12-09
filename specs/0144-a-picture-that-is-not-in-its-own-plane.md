# 0144 — A picture that is not in its own plane

**Status:** done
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
carry a bubble would be about 1800 across; the arcade's spec 0205 measured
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

### What the march costs

Sixteen steps, walked whether or not they are all needed. A loop that stops
early is the same picture for a third of the cost and it is a loop whose
length is per fragment, which puts every texture read after it in non-uniform
control flow. So every read inside names the gradients of the uv the fragment
came in with, taken before anything branches.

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
