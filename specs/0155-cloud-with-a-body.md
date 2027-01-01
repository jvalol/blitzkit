# 0155 Cloud with a body

**Status:** implemented
**Date:** 2026-12-23

## Goal

Let a game put weather in the sky that has a body rather than a surface: a
shell of air with density in it, lit by walking toward the sun, so a cloud is
thick where it is thick and thin at its edges without any of that being painted
into a picture first.

## Why

A game drawing clouds today stands a few thousand flat cards in the sky and
turns each one to face the eye. Everything a cloud does with light then has to
be painted into the card and aimed, and aiming is a rotation: xanadu's spec 0339
records a card having to spin 1007 degrees a second when the sun passes close
behind it, which is a direct consequence of the cloud having no body to be lit.

## Behavior

**A game pushes a cloud, not a mesh.** `Scene::push_cloud` takes a `Cloud`:
where its shell is centred, the radius of its floor and of its ceiling, which
volume carries its shape, how far the shape is stretched over the world, how
much of the sky it covers, where the sun is, and what colours it takes from the
sun and from the sky around it. The engine drew at most one cloud a frame and
a second push replaced the first; **spec 0157 takes that up to four**, walked
by one ray, which is what this one's cap was really about.

**A volume is a texture with depth.** `Renderer::add_volume` takes width,
height, depth and that many RGBA bytes, and gives back a `TextureId` that only
the cloud pass will read. It is sampled with repeat on all three axes, so a
game hands over a field that tiles. A volume whose bytes do not match its size
is refused and the call gives back no id.

**The pass runs after everything else that writes colour**, reads the depth the
scene left, and stops a ray where the scene already drew. So a cloud is behind
a hill and in front of the stars, and nothing has to be sorted against it.

**A ray is marched, not sampled once.** For each pixel the engine finds where
the view ray enters and leaves the shell, and walks it at a fixed spacing: the
engine chooses how many steps from the length it has to cover, up to a cap, so
a ray crossing the shell edge-on costs more steps than one going straight up
through it but neither runs away. A ray that misses the shell costs nothing.

**Light at a sample is a second, shorter march toward the sun**, six steps
spread over a fixed distance, giving how much of the sun reaches that point
through the cloud above it. Density becomes extinction by Beer's law, and what
the eye receives is accumulated front to back until the ray is opaque, where it
stops early.

**How dense the cloud is belongs to the game**, not to the engine: a thin
high sheet and a summer thunderhead are the same march at two values of it.

**Each ray starts a different fraction of a step in.** Every ray starting at
the same place puts all their samples on the same shells of air, which read
as pale diagonal streaks across the sky wherever the cloud is thin. Scattered
starts turn that banding into grain.

**Coverage is a threshold on the volume**, not a second texture: nought is a
clear sky and one is a solid ceiling. The shape is read at two scales, the
second at eight times the first, so the field has both a cloud's mass and its
ragged edge from one volume.

**One shell holds every kind of cloud**, because what makes a cloud flat or
heaped or wispy is where in the shell it stands. The shell is one band of air
from its floor to its ceiling and the density at a sample is shaped by how far
up that band the sample is: flat and level near the floor, piled and
cauliflower in the middle, drawn out and thin near the ceiling. So a game
wanting three kinds of cloud at three heights hands over one tall shell rather
than three, and the ray is walked once.

**A ray that leaves the world finds the cloud wherever it is asked.** The
trace pass of spec 0107 marches rays against meshes for glass and for mirrors,
and a ray that reaches the sky there takes the same walk through the same shell
as a ray from the eye. So a mirror standing outdoors holds the weather, and a
pair of them holds it all the way down the chain of spec 0154.

Jake, who has no mirror that can see the sky yet: *i'd rather do the work now
for when i want mirrors outside.* The cost of leaving it is not the marching,
which is written once either way; it is that the shell and its volume would
reach one pass and not the other, and a second way of saying the same thing is
the fault spec 0067 exists to stop.

**Nothing is drawn when there is no volume, no cloud, or a shell with its floor
above its ceiling.** None of these is an error; the frame simply has no cloud
in it.

## Acceptance criteria

- A view ray crossing the shell reports where it enters and leaves. —
  `renderer::cloud::tests::a_ray_through_the_shell_knows_where_it_starts_and_stops`
- A ray that misses the shell reports nothing to march. —
  `renderer::cloud::tests::a_ray_that_misses_the_shell_has_nothing_to_walk`
- A ray starting inside the shell starts where it stands. —
  `renderer::cloud::tests::a_ray_already_in_the_cloud_starts_where_it_is`
- The step count rises with how far a ray has to cover and stops at the cap. —
  `renderer::cloud::tests::a_longer_way_through_takes_more_steps_up_to_a_cap`
- A volume whose bytes do not match its size is refused. —
  `renderer::asked::a_volume_that_does_not_match_its_size_is_refused`
- A second cloud in one frame is kept too, since spec 0157. —
  `renderer::scene::tests::a_frame_holds_most_clouds_and_no_more`
- A cloud pushed with no volume draws nothing. —
  `renderer::scene::tests::a_cloud_without_a_volume_is_not_drawn`
- The pass asks for the depth the device gives it. —
  `renderer::depth::shader::the_cloud_shader_asks_for_the_depth_it_is_given`
- The cloud a traced ray walks is the one the eye walks, read from one
  place. — `renderer::cloud::tests::both_passes_are_told_the_same_cloud`
- A ray leaving the shell outward stops at the floor rather than walking
  the far side of the hole. —
  `renderer::cloud::tests::a_ray_across_the_sky_stops_at_the_floor`

### Verified by hand

- A cloud has a lit side and a shaded side that follow the sun without
  anything turning. — run xanadu with the sun low and walk under it.
- A cloud is hidden behind a hill and in front of the stars. — run xanadu at
  the field and look along the horizon.

## Not yet

Jake, on reading this: *i'll want clouds shadowing the ground.* It is wanted
and it is not here, so this says what it needs rather than filing it as
settled. The other half of what he asked for, a cloud in a mirror, is in the
behaviour above instead.

- **Cloud shadow on the ground.** The sun's shadow map is drawn from meshes
  and a body of air is not one, so this is not a matter of adding the cloud to
  that pass. What it wants is the ground's own shading to read the same volume
  the cloud pass reads, once, along the line to the sun, and dim itself by what
  comes back. That is one lookup where the sun is already being asked about, so
  it is the cheap half of the two below.
## Out of scope

- More than one march a frame. One shell is one walk down the ray, and the
  shell holds every kind of cloud by shaping density with height, so this is
  a cap on cost rather than on what the sky can look like. **Spec 0157 keeps
  the march and lets four clouds share it**, which is this line read as what
  it says rather than as a cap on how many clouds there are.
- Weather that moves itself. The game hands over an offset each frame.
