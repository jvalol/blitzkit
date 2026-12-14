# 0150 A picture that slides

**Status:** implemented
**Date:** 2026-12-14

## Goal

A surface can say how far its picture is slid along its own u and v, so that
a pattern a game already baked can move without the game baking it again.

Jake, of xanadu's rainbow bridge: *make the rainbow move*. That bridge is a
hundred metres of light and sat perfectly still, which is the whole of why it
read as painted plastic rather than as light.

## Behavior

`Instance::drift` is two floats, in units of the picture: a half is half the
picture however many metres of surface that is. `Scene::push_drifting` is the
way a game asks for one, and every other push leaves it at
`Instance::NO_DRIFT`, which is where every picture in every game on this
engine already lay. Not one pixel moved when the term arrived.

**Added in the vertex stage.** One add a vertex and nothing a fragment. It
also means everything downstream of `uv` sees the slid one for free, which is
what spec 0144's relief march wants: the march starts from `in.uv`, and a
surface with both terms is a relief map that moves rather than a relief map
with a moving picture painted over it.

**And a constant offset leaves the derivatives alone.** `dpdx` and `dpdy` of
a uv are what spec 0110 builds its tangent frame out of, and adding the same
vector at every vertex changes neither. So a bump map on a drifting surface
is read in the frame it was always read in, and nothing about the lighting
moves with the picture.

**The sampler repeats**, which it has since this engine had one, so a picture
meant to slide has to meet itself at its own edges. One that does not will
show its own seam going past, and there is nothing here that can soften that:
a seam is a property of the picture, not of the slide.

**Why not rewrite the texture instead.** That is what a game without this has
to do, and what it is doing with a bake and an upload every frame is moving a
pattern it already had. xanadu's ribbon is 192 by 256, which is cheap enough
that the cost is not the argument; the argument is that a picture which moves
is a picture, and a texture upload is the engine being told it is a different
picture sixty times a second.

**Eight bytes on every instance in every frame.** `an_instance_is_small`
holds the ceiling and the ceiling moved from 100 to 112 to let this in. The
ceiling is round and deliberately not the sum of the terms under it: what it
is there to catch is a term that doubles the struct, not one that costs eight
bytes, and the arcade's heaviest frame writes tens of thousands of these.

## Acceptance criteria

- A drifting surface carries its slide, and the push sixteen games call leaves the picture where its quad put it. — `renderer::scene::tests::only_a_drifting_surface_slides_its_picture`
- The layout hands the shader the term at the location the shader reads it from. — `renderer::scene::tests::every_instance_field_the_shader_reads_is_in_the_layout`
- The struct is still small, and every term is still where the layout says. — `renderer::scene::tests::an_instance_is_small`

### Verified by hand

- A drifting picture actually moves on screen, and a still one does not. — run xanadu, finish the trail or pass `--done`, and watch the bridge.

## Out of scope

**Rotating or scaling a picture.** A slide is an add and costs one. Either of
the others is a matrix per instance, and nothing has asked.

**Saying how fast.** The engine is handed where the picture is this frame,
not a rate and a clock. A game already knows what time it is, and a rate here
would be a second clock to keep in step with the first.
