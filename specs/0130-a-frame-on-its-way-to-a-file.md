# 0130 A frame on its way to a file

**Status:** implemented
**Date:** 2026-12-03

## Goal

A game can ask whether this run's frames are being written out, so it can
leave its debugging off a picture a stranger will see.

## Why there is anything to fix

xanadu draws a plate in the corner carrying the command the run was typed as,
per xanadu's spec 0151, so a screenshot says which world it is a screenshot of. For
a run Jake makes that is his own words coming back. For a run that is being
staged it is the staging: a temp path on this machine, printed across the top
of `media/xanadu.mp4` and every one of its 1,802 frames, one step from the site
and from YouTube. xanadu's spec 0159 has that hunt.

**The game could not ask.** The engine reads `--film-to`, `--film-for`,
`--picture-to` and `--picture-for` in `frames_asked_for` and keeps the answer
to itself. A game wanting to know had the command line and nothing else, which
is how xanadu came to name `--film-to` itself, and the arcade's own test for
whether its help lists every option it reads is what said no: a game that
reads a flag has to document it, and a game has no business documenting the
engine's.

## Behavior

**`writing_frames` is whether a frame is on its way to a file** rather than to
whoever is at the machine.

**Both ways a frame leaves, not only film.** `--picture-to` stages a still the
same way `--film-to` stages a clip, and `./refresh-screenshots` makes the
twelve-panel grid of xanadu's rooms with it. A rule covering film alone would
have left every staged still carrying the plate, and `media/rooms.png` is
nineteen engine commits stale, so the next refresh of it was the next place
this was going to land.

**Asked of `frames_asked_for` rather than of the flags**, so the engine names
them in one place. Which flag writes a frame out is a question it already
answers, and a game asking the flags itself is that answer written twice.

**False on wasm**, where there is no command line and nowhere to write, the
same answer [`one_argument`] already gives there.

## Acceptance criteria

- The reading underneath it is the one the engine already
  had. — `tests::a_film_on_its_own_keeps_no_poster`,
  `tests::a_film_can_be_asked_for_a_poster_as_well`

**No test over `writing_frames` itself**, which reads the real command line:
every test in this crate runs with the same one, so the only assertion
available is the one the harness happens to make true. The reading it
delegates to takes a list and is tested over several.

### Verified by hand

- xanadu's clip and its orbit ride both open on the help text and nothing
  under it, checked on the first frame of each.

## Out of scope

**What a game does with the answer.** Whether a plate, a readout or a frame
counter belongs in a staged picture is the game's to decide; this says only
what is being staged.
