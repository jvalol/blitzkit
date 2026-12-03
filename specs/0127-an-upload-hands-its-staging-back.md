# 0127 An upload hands its staging back

**Status:** implemented
**Date:** 2026-12-02

## Goal

Loading a game's meshes and textures costs what they are worth and not what
the whole of them is worth at once, so a big world can be loaded on an
ordinary machine.

## Why there is anything to fix

`write_texture` and `write_buffer` copy into wgpu's staging, and that staging
comes back on a submit and at no other time. A game's `load` is hundreds of
uploads with no frame between them, so until the first frame every byte
uploaded is held twice: once where it was put and once in the staging it was
put through.

Flat, xanadu survives that. On its round world, where `load` uploads a
2048 by 1024 world map with its mips, the ball cut six ways, the far ball
and a texture a planet, it does not. xanadu's own `nobody_is_in_it`
reached **130.53 GB on a 48 GB machine** and was killed by the kernel rather
than failing, twice in one evening, taking Jake into swap both times. Run
alone under a watchdog it went 5 MB, 264 MB, 9 GB inside seven seconds.

**It is the fault spec 0056 already paid for, in the other place an upload
can happen without a submit.** There, a frame that acquired no surface
texture returned without submitting and the arcade grew by half a gigabyte a
second, reaching a hundred and sixty-six gigabytes. That one was fixed with
an empty submit. The upload path never got the same treatment, and the shape
of the fault is identical: bytes staged, nothing submitted, staging kept for
ever.

**A count is the only thing a test can see.** What goes wrong here is
memory, and memory is not something an assertion can read portably. The
renderer counts the times it has handed the staging back, and the test asks
that an upload is one of them.

## Behavior

**Every upload hands wgpu's staging back when it is done.** That is
`Renderer::hand_the_staging_back`, an empty `queue.submit([])`, called from
the two places an upload happens: `add_texture`, and `upload_pool`, which is
what every mesh goes through, plain or water or sky or shell.

**It costs nothing and it pays.** With it, `nobody_is_in_it` on the flat
world runs in 9.63 seconds against 12.97 without, because staging the
renderer is not keeping is work it is not doing. On the round world it runs
at all: 39 seconds, peak 1365 MB, where before it had no ceiling.

**`Renderer::staged_back` says how many times.** It is there for the test
and for anybody measuring, and it counts handings rather than bytes.

## Acceptance criteria

- A texture upload hands the staging back, and so does a mesh
  upload. — `renderer::tests::every_upload_hands_the_staging_back`
- A frame that draws nothing still hands its staging back, which is spec
  0056's half of this and still
  holds. — `renderer::asked::a_frame_that_draws_nothing_still_flushes`

### Verified by hand

- xanadu's round world loads without running away. Run
  `ROUND=1 cargo test --release --bin xanadu nobody_is_in_it` under a
  watchdog sampling RSS at a tenth of a second. It passes, and the peak was
  1365 MB where the same run before this reached 130.53 GB.

## Out of scope

**Batching the submits.** One empty submit an upload is what this does, and
at a few hundred uploads a load that is not worth measuring against. A
threshold on staged bytes would be the thing to reach for if it ever is, and
it is not.

**The staging a frame uses.** A frame submits at its end already. This is
about the uploads that happen before any frame exists.
