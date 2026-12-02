# 0124 A sky that wears a bump

**Status:** implemented
**Date:** 2026-12-02

## Goal

A sky that takes the sun can take a bump map with it, so a surface cut out of
a field has the field's own relief on it.

## Why there is anything to fix

Spec 0123 gave a sky the sun's own angle, measured against the normal the mesh
carries. A cloud deck's mesh is a smooth shell, so every fragment of it has the
same normal and the cloud is flat however deep the field it was cut from runs
underneath. From below it is a ceiling with a pattern on it.

Spec 0110 already bends a normal by a bump map and `fs_main` already uses it.
`fs_sky` did not, and `Scene::push_sunlit` had nowhere to put one.

## Behavior

**`push_sunlit` takes a bump**, which goes in the run's key exactly as
`push_bumped`'s does. `TextureId::FLAT` is no bump at all, which spec 0110's
own early-out returns the normal untouched for, so every sky that came before
is unchanged.

**`fs_sky` bends the normal before anything branches.** `bent` takes screen
derivatives, which have to be reached by every lane in a group together, and
`sun_on_a_sky` returns early on `Instance::sun`, which is as non-uniform as a
value gets. So the bending happens in the entry point and the bent normal is
passed in. This is the same hazard spec 0110's own notes record about
`textureSampleCompareLevel`, reached a different way.

## Acceptance criteria

- The air is lit in one place, which both entry points that draw a surface
  ask. — `renderer::scene::tests::the_shader_and_the_ball_of_air_agree`
- The sun is put on a sky in one
  place. — `renderer::scene::tests::the_sun_is_put_on_a_sky_in_one_place`
- A sky pushed any other way takes none of the
  sun. — `renderer::scene::tests::a_sky_takes_none_of_the_sun_unless_it_asks`

### Verified by hand

- **xanadu's cloud from under it**, which was flat and now has lobes on it.

## Out of scope

**A bump on a sky that takes no sun.** The bend is only read where the sun is,
so a backdrop with a bump map on it is a backdrop with a bump map on it and
nothing more.
