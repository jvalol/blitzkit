# 0110 A normal off a texture

**Status:** implemented
**Date:** 2026-11-21
**Built:** 2026-11-22.

## Goal

A surface can carry a second texture that bends its normal per fragment, so a
flat quad can read as stone with grooves between it, and the light that falls
on those grooves moves when the light moves.

## Why this engine does not already have it

Jake, having spent an evening paving a street: normal maps and occlusion
should be added, what kind of 3d engine doesn't have those.

Half of that is already here and is worth saying first. This engine has a sun
shadow map, spot shadow maps, point shadow maps for two lamps at a time, and
spec 0029's contact shadows, which is a short march through the depth buffer
and is the occlusion family. What it has no way to do at all is perturb a
normal per fragment, and that is the one a cobbled street wants.

The want is concrete rather than theoretical. xanadu's spec 0124 laid a
village street in fan-set cobbles and could not make them read as stone.
Baking a dome into the albedo gets most of the way at a glance and never
changes when the sun crosses the sky, which is the one thing a stone floor
does. Cutting the grooves as real geometry was tried and abandoned: a
`MeshData::surface` at three cells to a sett came back as bright streaks, and
a groove of four millimetres drew pixel identical streaks to one of thirty
five, which is its own puzzle and not the point here. The point is that a
street is one quad and wants the detail of ten thousand.

## Behavior

**A second texture in the surface bind group.** Group 1 carries
`surface_texture` and `surface_sampler` today. It gains `bump_texture` on a
third binding, sampled with the same sampler, in the usual tangent-space
encoding: x and y in the red and green channels about a half, z in blue.

**Bound for every draw, flat by default.** `TextureData::flat()` is the
one-pixel 128, 128, 255 that means no bend, and is to the bump binding what
`TextureData::white()` already is to the surface one. A draw that says nothing
about bumps binds it and the shader's arithmetic comes out as the vertex
normal to within rounding.

**The scene keys on both.** `Scene`'s batches are keyed `(mesh, texture)`
today and become `(mesh, texture, bump)`. A game asks for one with
`push_bumped`, beside `push_textured` and `push_surface`.

**The tangent frame comes off the derivatives and not off the vertex.** The
expensive way to do this is a tangent attribute on `Vertex`, which changes the
vertex format every one of sixteen games builds against, every mesh builder in
`mesh.rs`, and the OBJ loader. The cheap way is to build the frame in the
fragment shader from `dpdx` and `dpdy` of the world position and of the
texture coordinate, which costs nothing outside `mesh.wgsl`.

It is not free in quality: a frame rebuilt per fragment is the plane's frame
rather than the mesh's, so it is right for a floor, a wall and a road and
wrong where the uv is stretched hard or the surface folds inside a triangle.
That is the trade this spec takes, and a tangent attribute stays available to
a later spec if something needs it.

**And the normal it produces is the one everything already uses.** The shadow
lookup takes a normal along which to offset its sample, the specular takes a
half vector, and spec 0098's tracer shades what a ray meets. The bent normal
replaces the interpolated one at the top of the fragment shader, so every one
of those gets it without being told.

## What it costs

A texture fetch per fragment on every surface in every game, including the
ones that bind the flat default.

**Nine tenths of one per cent of a frame, and it lands in the mesh pass.**
Measured 2026-11-22 on the arcade's own staged hall shot, which is 1,202
draws and 4,329,236 triangles at 1200 by 948 with no bump asked for
anywhere in it. The engine at `d9afbe4`, where this works, against
`b05de4d`, the commit before any of it, with one game build between them:
xanadu at `8bc0fe5`, which predates the village street and so binds the
flat default on every surface it has. That is the case this paragraph is
about, a game paying for a feature it does not use.

| | before | after | |
| --- | --- | --- | --- |
| the whole GPU frame | 3.0025 ms | 3.0305 ms | +0.028, +0.9% |
| the mesh pass | 1.5840 ms | 1.6220 ms | +0.038, +2.4% |

Six runs of each, the median of the last 240 frames of each run, and the
median of the six. The mesh pass is the number to read: its six befores run
1.5755 to 1.5925 and its six afters 1.5995 to 1.6320, which do not overlap,
where the frame totals do. Within one run a single frame's mesh pass runs
from 0.87 to 2.76 ms, so a median over the window is the only reading worth
taking and one frame says nothing at all.

Three runs were taken with the old engine first and three with the new one
first, because the first measurement had the new build second in every
round and a machine that warms up would have produced this result on its
own. Both orders give the same answer to within a hundredth of a
millisecond.

What is not explained is that the overlay and lens passes rose by about the
same absolute amount as the mesh pass, 0.044 and 0.041, and neither runs
`mesh.wgsl`. The passes also sum to more than the frame they are in, so
they are not disjoint stretches of the timeline and only the total is a
frame cost. Worth knowing before anybody reads a column of `--cost` as a
budget.

So: nothing need be done, and the answers below stay written down for the
day a scene makes them necessary rather than being tried now.

Spec 0068 refused a second field on every instance in a scene of sixty four
thousand for a thing a handful use, and the same objection applies here. The
answers if the fetch is too dear, in the order they should be tried: a second
pipeline for bumped draws, since the batches are already sorted by their bind
group; or a scalar on the instance that the fragment multiplies the bend by,
which costs a field but lets the compiler skip nothing and so probably does
not help; or nothing, and the feature stays a thing a game opts into with a
pipeline of its own.

## What the building of it found

**A bump map is data and this engine's one texture format is sRGB.** Read
through `Rgba8UnormSrgb`, the flat pixel of 128 comes back as 0.216 rather
than a half, so the direction it describes leans a long way off the surface:
the default that was meant to bend nothing bent everything, and three picture
tests came back 28 per cent different. Every texture is made with
`texture::DATA`, the same format without the curve, in its view formats, and
the bump binding takes a view in that while the colour binding keeps the sRGB
one. One upload, two views.

**The pair is the bind group and not the texture.** `add_texture` leaves one
bind group per texture with the flat bump in it, which is what all but a
handful of draws want. A draw that asks for a bump needs a group holding both,
so `want_surface` builds one the first time a frame asks and keeps it. It is
called while the instances go up, because a render pass holds the renderer
immutably and a draw that wanted a group it had not got could not make one.

**Three bind groups wore that layout, not one.** The target a game renders
into and the one the glass pass binds are built from the same layout as an
ordinary texture, so all three had to take the third binding before anything
drew at all.

**Spec 0059's standing runs take no bump yet.** A kept run carries
`TextureId::FLAT` and nothing asks it otherwise. Named here rather than left
as a surprise.

## What using it found

The first game to ask for one was xanadu's village street, the day after
this was built, and it came back wrong twice. Both faults are the kind that
only a user finds, which is the argument for building the feature and the
street in that order.

**Two lists of one thing drift, and this had one.** Every uploaded texture's
view was kept in a `views` vector beside `textures` and `images` so a bumped
bind group could be built without a second upload. `add_texture` pushed to all
three and `add_target` pushed to two, so from the first target a game adds,
every later texture's view belonged to somebody else. The street came out
bound to a page of glyphs. There is no second list now: `want_surface` takes
both views off `images`, which is the one list that is pushed in both places,
and it refuses a pair where either side is a target, a target's texture
carrying only the view formats a render pass needs.

**And the tangent frame was scaled by the longer of its two axes.** The
derivative frame comes out with the uv's own anisotropy in it: on a quad 72
metres along by 10 across with its texture running nought to one each way, the
tangent is seven times the bitangent. Scaled by the longer, as the usual
snippet does, the green channel arrived at a seventh of what it asked for.
A bump map is written in tangent space, where a half in green means half a
unit along v whatever v is worth in metres, so each axis is scaled to its own
length now. What the street did between those two numbers is the whole of the
difference between reading flat and reading like stone.

**It reads up close and not down the road.** The mips average a normal map
toward flat, which is what stops it crawling at distance and also means the
far end of a 72 metre street is lit as the flat quad it is. The albedo still
carries the joints there, so the street does not lose them; what it loses is
the part that moves when the sun does. Nothing to fix, but worth writing down
before somebody reads the near field and expects the far one.

## What writing the tests found

**Both axes of the tangent frame were backwards, and had been from the
first day.** The frame is built the way the published snippet for it builds
one, and that snippet is written for OpenGL, whose window y runs up the
picture. This engine's runs down, so `dpdy` is the negative of the
derivative the formula asks for: taken across unchanged, the tangent and the
bitangent both come out negated, which is the bump map turned half a turn
about the normal. A bend asked for along +u arrived along -u.

**And a half turn about the normal is a height field negated.** The map
xanadu lays on its street is the textbook one, `(-dh/du, -dh/dv, 1)`
normalised, so what the street was lit as was the negative of the stones it
was cut from: proud setts and sunken joints, read as sunken setts and proud
joints.

**Nothing that was watching could have caught it.** Every picture test in
both repos passed, because a reference says only that this is what it looked
like when somebody was happy with it, and a street of domes lit as a street
of hollows still reads as a cobbled street. A blessed picture of the wrong
one would have held it for ever and looked right doing it. That is why the
two tests below compare frames with each other rather than with a reference,
and it is the argument for having written them at all rather than leaving
them on a list.

The three xanadu references that draw through a real bump map differ by
2.0, 2.6 and 17.2 per cent of their pixels between the two.

## Making one is the engine's job too

2026-11-28. The engine could read a bump map and had no way to make one,
so the first game that wanted one wrote `normals_of` for itself, and the
second game to want one was about to write it again. It is arithmetic on a
field of numbers with no GPU in it, which is what this module is for, so
it lives here now and xanadu calls it.

What it carries with it is the two lessons above, which are the two things
a caller gets wrong. The sign: the map is `(-dh/du, -dh/dv, 1)`
normalised, and the negative of that is a height field turned inside out,
which lights domes as hollows and looks fine doing it. And the scale: each
axis is divided by how much world its own texel is worth, so a half in
green is half a unit along v whatever v is worth in metres.

`texture::tests::a_field_of_heights_leans_the_way_it_rises` holds both,
against `flat` and against itself rather than against a reference, for the
reason the section above gives: a blessed picture of the inside-out one
would have held it for ever.

## Acceptance criteria

- Two draws of one mesh with different bump maps are two batches, and a draw
  with no bump of its own does not land in
  theirs. — `renderer::scene::tests::a_bump_map_keys_a_batch`
- A flat bump map leaves the shading alone. Every picture test in this repo
  and all twenty of xanadu's render through the new binding and match
  their references, which is a stronger claim than one test of it would make
  and is how the sRGB fault above was caught at all.
- A bump map that is not flat leans the normal the way its channels say, on
  both axes, which one axis alone cannot tell from a frame whose axes are
  swapped. — `bumps::tests::a_bump_leans_the_normal_the_way_its_channels_say`
- And a uv that does not change across the screen leaves the normal
  alone. — `bumps::tests::a_surface_whose_uv_never_changes_is_left_alone`

### Verified by hand

- Whether a cobbled street reads as stone, which is the thing this is for.
  Run xanadu, walk to the village, and watch the grooves as the hour goes
  round: the test of it is that they change. Xanadu's spec 0125 is that
  street.
- And whether it still reads right now the bend has been turned round. The
  street's own bump map was drawn against the engine that bent it backwards,
  so whatever the two of them agreed on, they agreed in the wrong frame.
  Xanadu's three references wait on that judgment.
- What it costs on the arcade, against the same frame before. Taken
  2026-11-22 and written into "What it costs" above. Not with `--cost` in
  the end: that flag puts the readout in the window, and six runs of a
  number read off six photographs is worse than six runs of a number
  printed. The readout's own figures come from `Renderer::gpu_passes` and
  `gpu_seconds`, so a print beside the line that fills the readout reads
  the same clock.

## Out of scope

- **A tangent attribute on `Vertex`.** Named above and deliberately not
  taken.
- **Occlusion.** The engine has spec 0029's contact shadows and xanadu
  turns them off in one line, because the bath house ceiling is eleven ribs
  under a lid lit from below and the march stripes them. The real want there
  is not a new feature but a switch per draw rather than per frame, so a
  street can have them and a rib cannot. That is a different change and wants
  its own number.
- **Parallax of any kind.** A bent normal is a lit groove and not a deep one,
  and the silhouette stays flat. That is the next thing somebody will ask for
  and it is not this.
