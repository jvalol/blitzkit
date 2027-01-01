# 0157 More than one cloud in a frame

**Status:** implemented
**Date:** 2026-12-23

## Goal

A place can have its own cloud as well as the weather's, with a body rather
than a surface, and both are walked by one march.

## Why it belongs here

Spec 0155 took one cloud a frame and said why: a second march is a second
pass over every pixel of sky, and one shell holds every kind of weather
because what makes cloud flat or heaped or wispy is where in the shell it
stands.

That holds for a second sky and not for what xanadu asks next. Valhalla
stands in a gold cloud of its own, five thousand two hundred billboards at
six hundred metres, and Jake wants it to read the way the weather now does.
It is not a second sky: it is a disc a few hundred metres across with the
weather's own shell already crossing it, and most rays in a frame miss it
entirely.

**So the answer is not a second march but a longer one.** The clouds of a
frame are walked together, by one ray taking one set of samples and asking
each cloud what it has at each. A cloud whose shell the sample is outside
answers nought for the cost of a subtraction, before any of the field is
read. What a second cloud costs is the pixels it is actually in.

**And two things Valhalla needs that the weather does not.** Its cloud is a
disc rather than a band round the world, and it is lit by nothing: spec
0298 argues that at length, since a cloud the sun lights goes grey at dusk
and the thing at the top of the bridge is not supposed to have an hour.
Jake, asked directly, kept it: the gold glows at every hour.

## Behavior

**A frame carries up to four clouds.** `Scene::push_cloud` appends rather
than replacing. A fifth is dropped, because the uniform holds four and a
frame that quietly grew a pass is worse than one that quietly lost a cloud.

**They are walked by one ray.** The march runs from the nearest shell any
of them offers to the farthest, and at each sample every cloud is asked
what it holds there. What the step takes is their densities together, and
what colour it takes is each cloud's own light weighted by how much of that
density is its.

**One field a frame.** Every cloud reads the volume the first one named, at
its own scale and its own drift, because a shader binds the textures it was
built with and a texture per cloud is a bind group per cloud. A cloud
naming a different volume is not drawn, the same answer spec 0155 gives one
naming none.

**A cloud may be a disc.** `Cloud::reach` is how far from its own axis it
holds, in metres, fading out over the outer two thirds of that; the axis
runs from the shell's middle through `Cloud::toward`. Nought reaches
everywhere, which is the weather and the default.

**And a disc may be a bowl.** `Cloud::banks` is how far its band's floor
climbs by the edge of the reach, with the square of the share of it, so
the middle stays flat and the rim turns up. Nought is level, which is the
weather. It means nothing without a reach, since what it climbs with is
the share of one.

This is the one shape the out-of-scope section below said to look at
before designing, and looking at it settled it. A level band at Valhalla's
own height is a lid: standing on the landing the eye is inside the cloud
and the hall, the tree and the bridge all go out at once in gold fog. No
placing of the shell's middle fixes that, because a sphere's surface
curves away from its middle whichever side you stand on, so a cloud that
is low over a place and banked up round it is not a shell at all.

**A cloud with no sun is its own light.** `Cloud::sunward` of zero means
the march toward the sun is not walked and the sample's colour is
`Cloud::sunlit` whole. It costs nothing where it applies, since the sun
march is six samples of the field per step and skipping it is most of what
a second cloud would have cost.

## Acceptance criteria

- `MOST_CLOUDS` are kept and the one after that is dropped. Four until
  spec 0172 raised it to five. —
  `renderer::scene::tests::a_frame_holds_most_clouds_and_no_more`
- A cloud reading another field is not
  drawn. — `renderer::scene::tests::a_cloud_reading_another_field_is_not_drawn`
- The walk covers every cloud's
  shell. — `renderer::cloud::tests::one_walk_covers_every_shell`
- A cloud that reaches nowhere near a point holds nothing
  there. — `renderer::cloud::tests::a_disc_holds_nothing_outside_its_reach`
- And holds within it, so the test above is asking
  something. — `renderer::cloud::tests::a_disc_holds_inside_its_reach`
- A cloud with no sun is its own
  light. — `renderer::cloud::tests::a_cloud_with_no_sun_is_its_own_light`
- A bowl's floor climbs away from its
  axis. — `renderer::cloud::tests::a_bowl_climbs_away_from_its_axis`
- And is level in the
  middle. — `renderer::cloud::tests::a_bowl_is_level_over_what_it_holds`
- Both passes are told every
  cloud. — `renderer::cloud::tests::both_passes_are_told_every_cloud`

### Verified by hand

- **What the second cloud costs.** `--cost` from the head of the bridge,
  with Valhalla's gold as a body and as the five thousand two hundred
  billboards it replaces, three rounds interleaved. The body is the
  cheaper of the two: 6.94 and 7.42 ms of work against 13.50 and 13.84,
  96 draws against 124, and 1,842,592 triangles against 2,637,348. The
  cloud pass itself is 3.55 and 3.91 ms of that, which is what the whole
  sky and the gold cost together.

## Out of scope

**Clouds that shadow each other's ground.** Spec 0155's "not yet" is still
not yet, and a second cloud does not change the question.

**A cloud shaped by anything but a shell, a disc and a bowl.** Three
numbers is where this stops. Anything a place wants past that is a field
of its own rather than another knob on the one the weather uses.
