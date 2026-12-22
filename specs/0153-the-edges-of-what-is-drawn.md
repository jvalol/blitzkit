# 0153: The edges of what is drawn

**Status:** implemented

## Goal

A game can ask for every mesh in the frame to be traced in one colour over
the finished scene, so you can see the geometry you are actually drawing
rather than the surface it wears.

Jake, standing at xanadu's test rig: *is there a way to toggle visualizing
the actual meshes, like with a green outline or something.*

## What exists and why it is not this

Spec 0046 draws collision boxes. `Scene::outline` takes an `Aabb` and a
colour, `outline::edges` turns it into the twelve edges of that box, and the
line pipeline draws them over the scene. That answers a different question:
where the thing you can walk into is, against the thing you can see.

It cannot answer this one. A box is not a mesh, and the pass builds its
vertices on the CPU every frame into a buffer capped at 4,096 boxes. The
arcade's heaviest frame is a little over a million triangles; expanded that
way it would be seconds a frame.

## Behavior

A mesh keeps a second index list beside its triangles: its edges, each one
once. A triangle has three, and two triangles that share one share the index
pair, so the list is near half of three per triangle rather than three.

When a scene asks for it, every run the mesh pass drew is drawn again as
lines, through the same instance buffer, the same vertex pool and the same
per-run standing, with only the index buffer and the pipeline changed. So a
wireframe of thirteen thousand cubes is one more draw and not thirteen
thousand, and the cost is one more vertex pass over the frame's geometry.

Unlit, in the colour the scene asked for, and tested against the depth it
was drawn into but not written, which is spec 0046's reasoning: a line that
hides the line behind it hides the comparison.

Nudged toward the camera by the same amount an outline is, and for the same
reason. An edge traces a surface it agrees with exactly, and two surfaces at
one depth fight.

A scene that does not ask for it pays nothing: no pass, no buffer written,
no draw. The edge list is built once when the mesh is uploaded, as the
triangles and the tree already are.

## What a game sees

```rust
scene.wireframe(Some(vec4(0.2, 1.4, 0.3, 1.0)));   // on, in that colour
scene.wireframe(None);                              // off
```

And `MeshData::edges()`, which is the list itself and needs no GPU, so what
a mesh's edges are can be read and tested on its own.

## Acceptance criteria

- A cube's edges are its twelve, not its thirty six: every triangle's three
  sides with the shared ones counted once. —
  `mesh::tests::a_cubes_edges_are_counted_once`
- An edge is the same edge whichever way round its two ends are given. —
  `mesh::tests::an_edge_is_itself_reversed`
- Every edge names two different vertices that the mesh has, and every
  triangle's three sides are in the list. —
  `mesh::tests::every_side_of_every_triangle_is_an_edge`
- A mesh with no triangles has no edges, which is the empty mesh the pool
  already allows. — `mesh::tests::nothing_has_no_edges`
- A scene starts with the wireframe off, and says so. —
  `renderer::scene::tests::a_scene_is_not_wireframed_until_it_is_asked`

## Verified by hand

That the lines land on the geometry rather than through it, and that the
nudge is enough at thirty kilometres and not so much that a near edge floats
off its surface. Both want a GPU and an eye.

**2026-12-21, in xanadu.** The rig's cubes come out as their outline and a
diagonal across each face, which is the twelve triangles they are. The
garden's fence and its ground come out as a solid green field, because their
lines are closer together than a pixel at that distance: that is the mesh
being that dense and is the thing worth knowing about it, so it is left
alone. An alpha under one was tried and only dimmed the lines that were
already readable.

**What it costs**, in the garden at 6.57 million triangles, three rounds
interleaved on and off:

| | work | 95th | gpu | draws |
| --- | --- | --- | --- | --- |
| off | 16.57 | 17.79 | 4.44 | 602 |
| on | 16.87 | 18.29 | 4.62 | 774 |
| off | 16.87 | 17.95 | 4.33 | 602 |
| on | 17.51 | 18.42 | 5.67 | 774 |
| off | 17.38 | 18.31 | 5.20 | 602 |
| on | 17.90 | 19.73 | 6.10 | 774 |

Half a millisecond of work and a hundred and seventy two draws, for a second
vertex pass over a frame of that size. That is what reusing the instance
buffer buys: drawn a line at a time on the CPU it would be seconds.

## Out of scope

Per-mesh and per-instance wireframes. The question this answers is what the
frame is made of, which is a whole-frame question, and a game that wants one
mesh traced can already put a box round it with spec 0046.

Hidden line removal, and lines of a width other than one. wgpu draws
one-pixel lines and nothing here needs more.

A wireframe of the quads, the text or the sky. Quads are the interface and
the sky is the backdrop; neither is geometry anybody is asking about.
