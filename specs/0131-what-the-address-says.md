# 0131 What the address says

**Status:** implemented
**Date:** 2026-12-03

## Goal

A build running in a browser reads its arguments out of the page's address,
so a reader can start a game somewhere other than where it opens.

## Why there is anything to fix

`asked_for` and `one_argument` are the engine's two questions about what was
said, and on wasm both answered nothing at all: there is no command line, so
the stub returned `false` and `None` and every build in `blitzkit/web` ran
with its own opening state and no other.

The orbit is what that costs. It is this same arcade with `--orbit` said to
it, riding the moon's ring with the planet under you, and the site could show
a clip of it and nothing more, because the launcher starts `xanadu.js` and
there was nowhere to put the word. Jake, on the site: *the orbit can have
default values.*

## Behavior

**`with=` in the address is what was said.** The launcher already writes the
address rather than starting an example in place, spec 0053's reason being
that `?play=ripple` is a link somebody can send to somebody; `&with=--orbit`
rides in the same link. A global set before the import would have done the
same job for the reader at the keyboard and none of it for the one who was
sent the link.

**Read as a command line and split on spaces**, so `with=--orbit --day 20` is
three words in the order a shell would have handed them over, and `one_of`
reads them with the parser everything else is read with. Not a second
grammar: spec 0100's point was that one parser is one convention, and a page
is just another thing doing the saying.

**`writing_frames` stays false whatever the address says.** Spec 0130 has it
false on wasm for two reasons, no command line and nowhere to write. This
spec takes the first one away and the second one holds: a browser has nowhere
to put a frame, so a link asking for one would be a link that lied.

## Acceptance criteria

**No test.** The split is std's and everything above it is one read of
`location.search`, which no native test can perform: `#[cfg(target_arch =
"wasm32")]` is the whole function.

### Verified by hand

- `?play=xanadu` on the site's xanadu page starts the arcade in its hall,
  the same as it did before this.
- `?play=orbit&with=--orbit` starts the same build out on the ring.

## Out of scope

**Which arguments a game offers.** This says how a word reaches the engine's
reader, not which words any game cares about, and a game that reads nothing
is unchanged.

**The clip.** The ride is still filmed for the page, because a clip plays
where a browser has no WebGPU and on the touch screens the launcher refuses.
