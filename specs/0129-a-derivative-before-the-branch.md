# 0129 A derivative before the branch

**Status:** implemented
**Date:** 2026-12-03

## Goal

The engine's shader compiles in a browser, so the examples on the site draw
what they draw on this machine.

## Why there is anything to fix

Jake, looking at the site: *on the blog the app that says its running is just
a black rectangle. did we break something or just forget to refresh?* Broken.

Spec 0122 gave the engine a ball of air, and the way it reached the fragment
stage was a test at the top of the two entry points that draw a surface:

    if in.air > 0.0 {
        return the_air_here(in);
    }

`in.air` is interpolated per fragment, so that branch is as non-uniform as a
value gets. Everything below it is reached by some lanes of a quad and not
others, and a screen derivative needs all four. WGSL says so, and a browser
holds it:

    error: 'dpdx' must only be called from uniform control flow
    note: called by 'bent' from 'fs_main'
    note: control flow depends on possibly non-uniform value

**What it costs is the module and not the draw.** A browser refuses the whole
shader, so every pipeline built from it is invalid, so every mesh in every
example draws nothing. The canvas is the clear colour and the console fills
with `[Invalid RenderPipeline "Depth Prepass Pipeline"] is invalid due to a
previous error`.

**It is both entry points and two hazards.** `fs_main` reached `bent`, which
is `dpdx` outright, and `lit_surface`, whose `textureSample` has no level and
so picks its mip from the same derivatives. `fs_sky` reached both as well.
Hoisting the derivative alone moves the refusal to the sample and the canvas
stays black, which is how this was found twice over.

**And spec 0124's comment already said it.** `fs_sky` carried the line *bent
before anything branches*, written when the only branch was
`sun_on_a_sky`'s. Spec 0122's air test went in above it the next day and the
comment went on reading true. A reason written into a comment outlives the
code it was true of.

**Nothing in the toolchain catches it.** naga parses the exact shape Dawn
refuses and returns `Ok`, measured against naga 30.0.1 with
`ValidationFlags::all()` and `Capabilities::all()`. So `cargo build`,
`cargo test` and `./check-all` all pass on a shader no browser will take, and
`./build-web` writes eighteen builds of it without a word. Tint is what
refuses it and Tint is not a Rust crate.

**The dates.** The air's branch landed 2026-12-01 in `dbbd7cf`. The first
browser rebuild carrying it went out 2026-12-02. Jake saw it 2026-12-03.

## Behavior

**Each entry point bends and samples before it branches**, in its opening
statements, and hands both results down.

**`lit_surface` takes the normal and the texel rather than reading either.**
It already took the normal, per spec 0124; now it takes the texel for the same
reason and from the same place.

**An air fragment pays for one texture fetch it throws away.** The branch is
what makes the fragment cheap and the hoist is what makes the module legal, so
one of the two has to give. The other answer is an entry point of its own,
which is what this file does for water and for glass, and that is a pipeline
and a kind for the air to be pushed as. Not worth it for a fetch.

**And a test reads the shader for the shape.** `flow_faults` builds the set of
functions that want uniform control flow, by fixpoint over the call graph, and
says whether any fragment entry point reaches one after an `if`.

The rule is stricter than WGSL, which allows an `if` on a uniform value.
Telling a uniform branch from a varying one is the analysis naga already
declined to do, and no entry point in this engine has one. The comment on
`flow_faults` is where to argue with that if ever one does.

## Acceptance criteria

- No fragment entry point in any of the three shaders reaches a derivative
  after it branches.
  — `shaders::tests::no_fragment_entry_point_reads_a_derivative_after_it_branches`
- And the rule names the fault that
  shipped. — `shaders::tests::the_rule_catches_the_shape_that_shipped`

**The control is the file itself.** Run the first test against
`git show HEAD:res/shaders/mesh.wgsl` as it stood before this and it names all
three faults:

    fs_main calls lit_surface after it branches, and lit_surface wants uniform control flow
    fs_sky reads a derivative after it branches
    fs_sky calls bent after it branches, and bent wants uniform control flow

### Verified by hand

- **`cubes` in a browser**, which is what Jake was looking at. Served from
  `site/public` and loaded through the launcher: a checkerboard floor, the
  cubes on it and a lamp over them, with nothing in the console but the
  engine's own lines.

## Out of scope

**Running a browser in the gate.** The only thing that truly validates a
browser build is a browser, and a headless Chrome with WebGPU loading each of
eighteen builds is a piece of infrastructure rather than a test. The reading
above catches the shape that has now cost two rounds; it does not catch
whatever Dawn refuses next.

**The air as its own entry point**, which would make the branch disappear
rather than be hoisted over.
