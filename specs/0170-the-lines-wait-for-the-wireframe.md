# 0170 The lines wait for the wireframe

**Status:** implemented
**Date:** 2026-12-30

## Goal

Spec 0153 says of the wireframe that "off costs nothing: no pass, no buffer
written, no draw". That was true of the pass and not of the upload. Every mesh
rebuilt in a frame had its edges traced whether or not anybody had asked to see
them, and a game rebuilding a surface every frame paid it every frame.

## Behavior

A mesh rebuilt while no wireframe is up is not traced. Its lines are marked as
older than its triangles, and it is traced when a wireframe is next asked for.

A game hands its meshes over before it builds the frame, so the answer
available at the upload is the frame before this one. That is right on every
frame but the one the key goes down, and on that one whatever is marked is
traced before the pass draws. While a wireframe is held, meshes are traced at
the upload as they always were.

The late trace reads the index pool, which is the only copy of a mesh's
triangles the renderer keeps, and it traces what a mesh traces of its own. A
trace that still fits its range is written over it; one that does not takes a
new range at the end, the way a tree that outgrew its own does.

Spec 0169's rule comes first: a mesh handed back its own triangles is not
traced either way, and it is not marked, since nothing about its lines has
changed.

## Acceptance criteria

- A list of triangles traces the edges the mesh holding it does, so a mesh
  traced late is traced the same as one traced at the upload. —
  `mesh::tests::a_list_of_triangles_traces_what_the_mesh_does`

### Verified by hand

Measured in xanadu's baths, at the pose Jake sent on 2026-12-30, looking across
the hot tub from the far side of the pool.

- The crust of foam is four bands of 44,608 nodes together, and its triangles
  really do change every frame, so spec 0169 has nothing to skip there.
  Building it costs 1.6 ms and padding it 0.03; handing it over was 6.0 ms and
  is 1.95.
- Pressing E still draws the lines, and on the foam they trace the shape it has
  rather than an older one. Four meshes are marked on the frame the key goes
  down, and none on any frame after it while the key is held.
- The aim at the foot of the well looking back went 17.16 ms to 12.62, its 95th
  frame 20.86 to 15.90, and its worst 42.30 to 17.39. Over this night's three
  specs that aim went 29.24 to 12.62 and its worst 93.68 to 17.39.

## Out of scope

A picture of the single frame the key goes down, which is what the late trace
is for. The play file's events land on a frame boundary and the picture is
taken on one, and the two could not be made to meet: the stale count standing
at four on that frame and nought after it is what was checked instead.

The first upload of a mesh still traces. It is paid once, at load, where the
building already spends its time, and it is what keeps the late trace to the
handful of surfaces a game rebuilds rather than every mesh in the world.
