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

## Acceptance criteria

- A marked recording plays back as an unmarked
  one. — `tests::a_marked_recording_plays_back_as_an_unmarked_one`
- And what a recording writes is still what a replay
  reads. — `tests::a_recording_can_be_played_back`

### Verified by hand

- **xanadu's `C`**, which marks a clip at both ends and prints the command to
  replay the run.

## Out of scope

**Replaying one mark to the next.** `--play` plays a log from its start. A
clip is the whole run with two marks in it, and what the marks save is finding
the seconds, not the replaying.

**Marks from a browser.** `--record` is native only and so is this; the wasm
build takes the call and does nothing.
