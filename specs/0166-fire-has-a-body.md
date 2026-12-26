# 0166 Fire has a body

**Status:** implemented
**Date:** 2026-12-25

## Goal

Jake, looking at the cones in xanadu's new chess room: *flames should get as
much attention as the clouds did. Volumetric, alive, flowing naturally,
thermodynamically accurate.*

## What was wrong

A fire in this engine was whatever a game could build out of triangles. The
best one anybody had managed was three cones of an orange that was picked by
eye, leaning a little as the clock moved. It reads as three cones.

The sky got better than that in spec 0155: a body rather than a surface, with
a ray walked through it. Fire is the other thing in a room that has no
surface, and it had nothing.

## Behavior

**A fire is a diameter and a power, not a shape.** `Scene::push_flame` takes
how wide the burning base is, in metres, and how much heat the fire gives, in
kilowatts, and that is the whole of what a game says about how big it is.
Everything the eye can measure follows from those two by correlations that
were measured on real fires:

- **How tall it stands** is Heskestad's: `L = 0.235 Q^(2/5) - 1.02 D`. A
  kitchen fire of half a metre and 60 kW stands 0.70 m; the same width at 500
  kW stands 2.3 m. A game that doubles the wood gets a taller fire without
  being asked how tall.
- **How fast it puffs** is Cetegen and Ahmed's: `f = 1.5 / sqrt(D)` hertz. The
  slow billow of a bonfire and the flutter of a candle are the same law at two
  diameters, which is why neither needs a hand-tuned speed.
- **How hot it is up the middle** is McCaffrey's three regions: flat through
  the burning part, falling off as `z^-1` where the flame is intermittent, and
  as `z^-5/3` in the plume above it, all of them against `z / Q^(2/5)`.
- **What colour that is** is Planck's law through the CIE curves, and how
  bright is Stefan and Boltzmann's `T^4`. Nothing in a fire's colour is a
  number anybody chose: 1000 K is the dull red at the top of a flame and
  1900 K is the near-white at the root of it because that is what those
  temperatures look like.

**It is marched, not drawn.** The pass walks a ray through the fire's box and
adds up what each step gives off, so the fire has a near side and a far side,
thins at its edge, and is denser where more of it is between the eye and the
wall behind.

**It flows.** The field is carried upward at the speed a buoyant plume rises,
which grows with height, and stretched as it goes, because a parcel of hot gas
accelerates and thins. The turbulence it is broken up by grows with height for
the same reason: the root of a flame is steady and the top of it is ragged.

**Soot takes light out.** What a fire gives off is dimmed by the fire in front
of it, so a deep fire is not simply a brighter one.

**One pass, after everything that writes colour in the world.** The box is
depth tested, so what stands in front of a fire hides it.

**A fire stands along its own up.** Not the world's: a game pushes the way
out of the ground under the fire, and the box, the march and the wind are all
read against that. A world that is a ball has a different up in every village,
and a hearth drawn against the world's lies down and burns out through the
wall. A fire that names no up, or one too short to point anywhere, burns along
y.

## Acceptance criteria

- Flame height follows Heskestad, and a fire with no power has no height.
  `renderer::flame::tests::a_fire_s_height_is_heskestad_s`
- Puffing follows Cetegen and Ahmed, and a wider fire puffs slower.
  `renderer::flame::tests::a_wider_fire_puffs_slower`
- The centreline cools by McCaffrey's three regions, and never climbs with
  height. `renderer::flame::tests::the_plume_cools_the_way_mccaffrey_measured`
- The colour of a temperature is Planck's: its peak obeys Wien's displacement
  law. `renderer::flame::tests::the_peak_is_where_wien_says`
- Brightness follows Stefan and Boltzmann, so twice the temperature is sixteen
  times the light. `renderer::flame::tests::twice_as_hot_is_sixteen_times_as_bright`
- A hotter fire is a yellower one, through the whole range a fire burns at.
  `renderer::flame::tests::hotter_is_yellower`
- The march meets the box where the box is, and misses it where it is not.
  `renderer::flame::tests::a_ray_meets_the_box_where_it_meets_it`
- The box a fire is drawn in holds the flame it describes.
  `renderer::flame::tests::the_box_holds_the_flame`
- A frame carries no more flames than it has room for.
  `renderer::scene::tests::a_frame_takes_only_so_many_flames`
- A fire's three are square, right-handed and keep the up they were given,
  whatever that up is. `renderer::flame::tests::a_fire_s_own_three_are_square`
- A fire laid on its side burns out to the side.
  `renderer::asked::a_fire_burns_along_its_own_up`

## Verified by hand

The fire itself, which needs a GPU: that it reads as fire, that the puffing
is a billow and not a strobe, and that nothing of it is drawn over what
stands in front of it.

## What this does not do

**It is not a fluid solve.** Nothing is advected through a grid and no
pressure is projected. What is thermodynamic here is the shape of the thing:
the height, the frequency, the temperature profile and the colour are
published correlations, and the motion is a field carried by a velocity that
rises and spreads the way a buoyant plume does. A fire that puts out a real
vortex street would be a compute pass, and this engine has none.

**A fire gives no light.** It is emission through a volume, and the lamp that
lights the room around it is still the game's to place. Lighting a room from
the fire that is in it would be a lamp whose brightness is read out of this
pass, which is not done.

**The eye cannot be inside one.** The box is drawn front faces only, so
standing in the fire draws nothing.

**No smoke.** Soot takes light out of what is behind it inside the fire's own
box, and does not rise out of the top as a plume you can see.
