# 0125 A mark in the recording

**Status:** implemented
**Date:** 2026-12-02

## Goal

A game can write a line of its own into `--record`'s log, so a run can be
marked while it is being played.

## Why there is anything to fix

Spec 0081 records a whole run and replays it. What is usually worth looking at
is a few seconds of one, and nothing in the log says which few.

Jake, who plays the building and reports what he sees: *can you add a way for
when i run, to mark the beginning and end of a clip from my session so i can
give you better reproducibility when I see something odd that only shows while
i'm moving.*

## Behavior

**`blitzkit::mark` writes a line into the log**, stamped with the recording's
own clock, as a comment. `without_a_comment` already takes those out, so a
marked recording replays exactly as an unmarked one: the mark is for the eye
reading the file.

**A queue and not a call into the recorder.** A game has no handle on one:
`Game::update` is handed a frame's worth of the engine and the recording is
the app's, so the only thing that can cross is something outliving both. The
app drains the queue each frame, beside the clock it advances.

**Dropped where there is no log.** A run nobody is recording would otherwise
keep every mark it was ever given, for a recording that never starts.

**And a recording's first line is the command that plays it back.** A log of
input says nothing about the world it was made in: since a game's radius and
its seed can be flags, the same presses replayed under different ones put the
camera where it went in a world that is not the world. Jake marked a clip and
the file could not say which planet it was of, so the seed and the radius had
to be inferred off the clock.

Written as the command and not as the arguments, with `--record` turned into
`--play`, so the first line is a line somebody can run: a path is a thing to
look up. Both spellings of the flag come out as the spaced one, partly so a
recording reads the same whichever way it was asked for and partly because a
joined spelling written here is a flag the engine's own help test reads, and
that list names flags rather than spellings. A comment, like a mark, so it replays as though it were not there.
And a recording a game asked for itself, rather than through the flag, still
says where it went.

## Acceptance criteria

- A marked recording plays back as an unmarked
  one. — `tests::a_marked_recording_plays_back_as_an_unmarked_one`
- And its first line is the command that plays it
  back. — `tests::a_recording_says_the_command_that_plays_it_back`
- And what a recording writes is still what a replay
  reads. — `tests::a_recording_can_be_played_back`

### Verified by hand

- **xanadu's `C`**, which marks a clip at both ends and prints the command to
  replay the run.
- **A run's own log**, whose first line reads
  `--fly --pose 0,70,0,1.7,20,14,5 --day 4000 --seed 123124 --radius 213451
  --play /tmp/xanadu2.play`.

## Out of scope

**Replaying one mark to the next.** `--play` plays a log from its start. A
clip is the whole run with two marks in it, and what the marks save is finding
the seconds, not the replaying.

**Marks from a browser.** `--record` is native only and so is this; the wasm
build takes the call and does nothing.
