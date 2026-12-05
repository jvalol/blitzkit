# 0137 A written picture says where it went

**Status:** implemented
**Date:** 2026-12-05

## Goal

A run that writes a still prints the full path of the file it wrote, so the
picture can be found without knowing which directory the game was started
in.

## Why there is anything to fix

`--picture-to` wrote its file and said nothing. The last thing on screen
was the renderer's own line, `drawing 1200 by 948`, and then the process
sat for however many seconds `--picture-for` asked for and quit. Nothing
marked the moment the file appeared and nothing named it afterwards.

That is worse than it sounds in this project, where a dozen checkouts share
one `target` under one root. A relative path only means something beside
the working directory, and the working directory is not on screen. Jake,
having run a picture and watched the log stop at the renderer's line:
*always print at least the path to the image.*

## Behaviour

Both places a still is written say so, the poster a film keeps and the
picture a `--picture-to` run ends with. The line is

    the picture is at /private/tmp/limb.png

A relative path is resolved against the working directory and then
canonicalised. One that cannot be canonicalised, which is to say one whose
file is not where it was joined to, is said as it was joined rather than
not said at all: the write has already happened either way and half an
answer beats none. An absolute path is left alone.

It goes to stderr, with the rest of the engine's talk, so a game keeps
stdout to itself. It is not a `log::info!`, because the point of the line
is to be selected and pasted and a timestamp and a module name in front of
it are in the way.

The line is built by `where_it_went`, which is handed the directory to
resolve against rather than reading it. `set_current_dir` is the process's,
so a test that moved it to check this would be moving it under every other
test in the binary.

## Acceptance criteria

- A bare name comes back as a whole path, hung off the directory it was
  given. — `tests::a_written_picture_says_its_whole_path`
- A path that is already whole is not hung off that directory as well. —
  the same test's second half.

### Verified by hand

- The line appears after a real run, with a relative path made absolute.
  From `/tmp`, `xanadu --orbit --picture-to say-test.png --picture-for 1`
  ends with `the picture is at /private/tmp/say-test.png`.

## Out of scope

**Opening the file.** `refresh-examples` writes seventeen stills in a row,
and seventeen viewer windows is not what anybody asked for. The engine has
no way to tell a batch from a single run, and guessing from whether stdout
is a terminal would get it wrong in both directions. Opening one is the
caller's to do after the run, with `&& open <path>`.

**Saying anything about a film.** `--film-to` is usually a fifo with
something reading the other end, and the caller already knows where it
pointed. Only the still is announced.

**Saying anything when nothing was written.** `picture::save` skips the
write when the file already holds that picture within its tolerance. The
line is still printed, because the path still holds the picture, which is
what the line claims.
