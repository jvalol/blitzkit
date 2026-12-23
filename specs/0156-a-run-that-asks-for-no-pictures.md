# 0156 A run that asks for no pictures

**Status:** implemented
**Date:** 2026-12-23

## Goal

The question "did I break anything" can be asked in seconds, so it stops
being asked by starting a ten minute run and waiting.

## Why it belongs here

A test that draws costs most of a second even offscreen, and a change far
from anything that draws still pays for every one of them. Five runs of
xanadu's eight minute suite went that way in one afternoon, two of them
thrown away unfinished.

**One place turns them all off, and it is not where the pictures are
compared.** It is `Renderer::offscreen`, because a third of this project's
GPU tests never reach the comparison: they build a renderer, draw, and read
the pixels themselves. In xanadu those five are eighty six seconds, where
the forty one that do reach it are a hundred and seventy three. Put beside
the comparison, the lever missed a third of its own subject.

Every one of those tests already has the no-adapter arm, because the engine
has always handed back nothing on a machine without one. So the lever is
read in one place, answered by code every caller already has, and no test
was touched.

A list of test names to skip would be a second list of the same thing and
would drift from the first the day a test was added. There is no list.

**And spec 0077 already built the guard.** That spec is about a run that
checked nothing by accident, and `PICTURES_REQUIRED` is how a gate says it
will not stand for one. The same lever answers a run that checked nothing
on purpose, which is why this is a sentence added to that mechanism rather
than a mechanism of its own.

## Behavior

**`SKIP_PICTURES` makes no renderer.** Set in the environment,
`Renderer::offscreen` writes a line and hands back nothing, which is what
it has always done on a machine with no adapter. Every test that draws
takes its existing no-adapter arm and passes. The engine's job is to offer
the lever, not to decide.

**`PICTURES_REQUIRED` beats it.** Both set, a picture test panics naming
the reference and which of the two stood it down. A gate that says
pictures are required cannot have that undone by something in the
environment it inherited, which is the whole use of a gate. `./check-all`
sets it, so the committed path is never the skipped one.

**`BLESS` beats it too, by refusing.** Blessing writes the drawn frame as
the new reference, and a frame that was never drawn cannot be written.
Both set, the run panics rather than passing forty one tests that blessed
nothing, which would leave every reference stale and every one of them
green.

**Both refusals are worked out away from the environment**, by `refused`
and `stood_down`, so they can be tested on a machine where none of the
three variables is set. The same division spec 0077 drew for `held`.

## Acceptance criteria

- A run asking for no pictures is refused
  nothing. — `picture::tests::a_run_can_ask_for_no_pictures`
- And its skip is not a
  failure. — `picture::tests::a_skip_asked_for_is_not_a_failure`
- A run that requires pictures refuses to skip
  them. — `picture::tests::a_run_that_requires_pictures_will_not_skip_them`
- A blessing refuses to skip them, since it would bless
  nothing. — `picture::tests::blessing_nothing_is_refused`
- A run asking for nothing is refused nothing, blessing or
  not. — `picture::tests::a_run_that_asks_for_nothing_is_refused_nothing`

### Verified by hand

- **The lever, all four ways.** An engine picture test run with
  `SKIP_PICTURES` alone (skipped and passed, with both lines on stderr),
  with `PICTURES_REQUIRED` beside it (failed, naming both), with `BLESS`
  beside it (failed, naming both), and with nothing set (drew, in 0.07s).

- **The saving, measured.** xanadu's suite, twice each way. The numbers
  are in the commit, and so is what they did not buy.

## Out of scope

**Deciding when to skip.** Nothing here looks at what changed. A person or
a script sets the variable; the engine does what it is told and the gate
refuses to be told.

**A fast run that is still a gate.** It is not one and must not be
reported as one. What makes that safe is `PICTURES_REQUIRED` on every path
that commits, not anything this says.

**Everything else that is slow.** Drawing is not where xanadu's suite
spends its time. Of 499 seconds, the pictures are 173 and the rest is a
dozen tests that walk the building: two of them replay a whole route at
sixty frames a second and take a minute each. This makes the suite a third
shorter and leaves it minutes long. Whether those walks want the same
treatment is a separate question with a separate answer, and pretending
this one settled it would be worse than leaving it open.
