# 0126 A key with one spelling

**Status:** implemented
**Date:** 2026-12-02

## Goal

A recording writes the name a replay reads, for every key a script can name.

## Why there is anything to fix

Spec 0080 gives a script the names `w`, `space`, `right`. Spec 0081's recorder
wrote `{:?}`, which is this enum's own spelling. The two agree by accident for
every letter, every digit and the arrows, because the parser lowercases what it
is given, and they do not agree for `LShift`, which a script calls `shift`.

Every recording ever made holds `down LShift`. The parser drops it and says
nothing, so a replay of anybody running is a replay of somebody walking, and it
diverges from the first stride.

Found by replaying one of Jake's own clips, per xanadu's spec 0154: his run
climbed two kilometres in four and a half seconds and the replay of it was
three hundred and fifty metres up and crawling. His own note on the play log
has said *`shift`, never `LShift`* since the format was written; nothing in the
code did.

Spec 0081's round trip test did not catch it because it presses a letter, and a
letter is one of the ones that agree.

## Behavior

**`KeyboardKey::name` is the inverse of `KeyboardKey::named`**, written beside
it, and the recorder writes that.

**`None` for a key no script can name**, which the recorder still writes in the
enum's own spelling. Unparseable is better than missing, and the line can be
read by a person.

## Acceptance criteria

- Every key a script can name says that name
  back. — `keyboard::tests::every_key_a_script_can_name_says_that_name_back`
- And what a recording writes is what a replay
  reads. — `tests::a_recording_can_be_played_back`

### Verified by hand

- **The log of one of Jake's sessions**, whose `down shift` now replays as a
  run.

## Out of scope

**Recordings made before this.** They hold `down LShift` and always will, and
nothing reads it. A session worth replaying is one recorded again.

**The other 185 keys.** They have no spelling, the same as before, and the
recorder writes them down in the enum's own words so a reader can see what was
pressed.
