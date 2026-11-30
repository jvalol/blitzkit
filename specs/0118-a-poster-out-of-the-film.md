# 0118 A poster out of the film

**Status:** implemented
**Date:** 2026-11-30

## Goal

A film can keep one of its own frames as a picture, so nothing has to draw
the same seconds twice to get a poster for the clip it already made.

## Why there is anything to fix

Jake, after watching `./refresh-examples` take nine minutes: 9 minutes still
feels long, can't we improve it?

Measured rather than guessed, on 2026-11-30:

| | film | still | together |
| --- | --- | --- | --- |
| `load` | 143 s | 156 s | 299 s |
| `tunnel`, and the twelve like it | 2.7 s | 0.5 s | about 3 s each |
| the rest, by subtraction | | | about 241 s, nearly all xanadu |

The run was 540 seconds and `load` was 299 of them. Its still is 156 of
those, spent redrawing twelve seconds of 13824 separate meshes, the heaviest
thing in these repositories, in order to keep one frame.

**And the film had already drawn every one of them.** A film calls
`Renderer::picture` once a frame, which is `drew` plus `read_back`, so each
frame's pixels are in hand before ffmpeg ever sees them. The poster is frame
`poster x 60` of a run that is already happening.

The script's own reason for a second run was that a poster drawn again is
"the frame the engine made rather than that frame through x264 and back out
of yuv420". Taking it from the film's read back satisfies that exactly: it is
the engine's frame, before the encoder.

Its other reason has expired. It says menger and load do not film the same
twice, so a frame cut out of their clips would move with them. That was
measured on 2026-11-04. On 2026-11-30 every one of the sixteen came back
0 differing frames at worst 0.00000, those two included.

## Behavior

**A run that asks for both does both.** `--picture-to` alongside `--film-to`
used to mean the picture and not the film, on the reasoning that the picture
was the cheaper thing to have asked for by accident. It now means a film that
keeps one frame. No new option: `--picture-for` already means "how far into
the run that picture is", which is the same question asked of a film.

**The poster is the frame a picture run of that length would have ended on**,
which is `(at / step).round().max(1) - 1` and not `(at / step).round()`. A
picture run of four seconds draws frames 0 to 239 and keeps the last, so the
poster is frame 239. Off by one here and the two ways of getting the same
poster give two different pictures, which is how this was found: tunnel's
came out 809728 bytes against the old way's 807271.

**A poster past the end of the film is the last frame, and says so.** Two
numbers that disagree is a table to go and fix, and taking the last frame
silently would make the picture right about nothing in particular.

**A film with no picture asked of it keeps none**, which is every caller but
`refresh-examples`. **A picture with no film is unchanged**, drawn for as
long as `--picture-for` says and five seconds when it says nothing.

## What it buys

The full refresh, before and after, same machine, same sixteen examples:

| | before | after |
| --- | --- | --- |
| `./refresh-examples` | 540 s | 331 s |

209 seconds, a cut of 39 per cent, and the saving is where the measurement
said it would be.

**Nothing in the output moved.** All sixteen stills came out byte for byte
what was already committed and all sixteen clips came back the clip they
already were. The only files the run touched were `media/MADE`'s timestamps.

**And the poster is now a frame of the clip it fronts.** It never was before:
it came from a second run of the same seconds, so for any example that does
not draw the same twice the poster was of a take nobody kept.

## Acceptance criteria

- A run asked for both a film and a picture is a film that keeps a frame. —
  `tests::a_film_can_be_asked_for_a_poster_as_well`
- A film on its own keeps none. — `tests::a_film_on_its_own_keeps_no_poster`
- A picture on its own is unchanged. —
  `tests::a_picture_on_its_own_is_unchanged`
- And one with no second named is five seconds in. —
  `tests::a_picture_with_no_second_named_is_the_default_one`

### Verified by hand

The frame itself needs a GPU, so the check that matters is a comparison:

- **The poster out of a film is byte for byte the poster from a run of its
  own.** `tunnel --picture-to a.png --picture-for 4` against
  `tunnel --film-to f.rgba --film-for 7 --picture-to b.png --picture-for 4`,
  then `cmp a.png b.png`. Done for tunnel and for knot, which has keys in it.
  This is the check that caught the off-by-one.
- **The whole refresh.** `./refresh-examples` leaves every still and every
  clip untouched, which is sixteen of these comparisons at once.

## Out of scope

**The `|| true` on the film line.** `refresh-examples` swallows the result of
the run, so a film that dies still moves its clip into `media/` and carries
on. That mattered less when the still was a separate run and matters more
now, since one swallowed failure loses both. It is a one word change and a
behaviour change, so it is its own decision.

**Several posters out of one film.** One frame is what anything here wants.

**Parallelism across examples.** The other obvious lever and not worth it:
the fourteen cheap examples come to about 42 seconds between them, so the
whole of what parallelising them could save is already small against xanadu
and load.
