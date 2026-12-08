//! A string drawn into a texture, so a word can go on a thing in the world
//! rather than on the glass in front of it. See `specs/0037-a-word-on-a-surface.md`.
//!
//! Every word this engine drew before this one was in screen space. The arcade
//! asked for it: a cabinet's neon band in its own game's colour is a coloured
//! bar until the game's name is lit across it.
//!
//! White letters on black, because colour here is an unclamped multiplier.
//! Black stays black however it is tinted and white becomes whatever the caller
//! asks for, which is how the arcade's bands take their colour already. Alpha
//! would mean a quad to be sorted against everything else in the scene, and a
//! sign is not worth that.
//!
//! All of it is on the CPU and none of it needs a window, so it is checked the
//! way the mesh builders are rather than by eye.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};

use crate::texture::TextureData;

/// The one copy of the font in this crate, so a label and the readout above it
/// are the same typeface and the bytes are in the binary once.
///
/// The renderer had its own `include_bytes!` of this file. Two of them is the
/// font twice over in anything that links this.
pub(crate) const FONT_BYTES: &[u8] = include_bytes!("../res/fonts/PressStart2P-Regular.ttf");

/// The other one, for sentences. Spec 0106.
///
/// **Two faces in one building, on purpose this time.** The stencilling test
/// below names that as a fault, and it is one for a sign and the readout
/// above it: those are the same object seen twice and have to match. A
/// marquee and a sentence are not. `PressStart2P` is eight by eight with no
/// descenders and no lower case worth the name, which is right over a
/// cabinet and wrong under a crosshair, where the arcade asks you to read a
/// line about which key does what.
///
/// Monospaced, so `room_for`'s note about advances and kerning still holds
/// for both. It is the face the engine's own site is set in, and its bytes
/// were already in this repo as a `woff`: this is that file with its tables
/// decompressed, which is why nothing was fetched to add it.
pub(crate) const PLAIN_BYTES: &[u8] = include_bytes!("../res/fonts/RobotoMono-Regular.ttf");

/// Which of the two faces a line is set in.
///
/// Arcade everywhere by default, so every game that never heard of this
/// draws exactly what it drew before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Face {
    #[default]
    Arcade,
    Plain,
}

impl Face {
    pub(crate) fn bytes(self) -> &'static [u8] {
        match self {
            Face::Arcade => FONT_BYTES,
            Face::Plain => PLAIN_BYTES,
        }
    }
}

/// How much room a line is given above and below the letters themselves, as a
/// fraction of the line.
///
/// The font's own ascent and descent, not the tallest glyph in this particular
/// string, so "arcade" and "Arcade" come back the same height and two labels
/// side by side line up.
const BREATHING: f32 = 0.08;

/// Draws a string, white on black, `tall` texels from the top of a line to the
/// bottom of it.
///
/// Comes back with something in it whatever it is given. An empty string, one
/// of spaces, or a character this font never heard of is a sign with nothing on
/// it, which is a sign. A panic in a draw call is a crash.
/// How much of a letter has to cover a texel for it to be drawn at all, per
/// spec 0047.
///
/// Matches `CUTOUT` in `mesh.wgsl`. Keep the two in step.
///
/// Under a half, because small text is mostly edge: at a half the thin
/// strokes of a title a centimetre tall go first and the letters come apart
/// before they are small enough to be unreadable anyway. Much lower and the
/// halo the font's antialiasing leaves starts being kept.
pub const CUTOUT: f32 = 0.35;

/// The same word with its ground cut away, per spec 0047.
///
/// Letters as [`drawn`] makes them, and alpha that is how much of a letter
/// covers each texel rather than always full. The mesh shader drops a
/// fragment under `CUTOUT`, so what is behind the quad shows between the
/// letters.
///
/// Both of these exist because a sign on a dark panel wants the black: it is
/// a plate behind the letters at no cost, which is spec 0037's reasoning and
/// is still right. A title on a coloured book spine wants the spine.
pub fn stencilled(words: &str, tall: f32) -> TextureData {
    let (wide, high, pixels) = lettered(words, tall);

    TextureData::from_pixels(wide, high, pixels)
}

pub fn drawn(words: &str, tall: f32) -> TextureData {
    let (wide, high, mut pixels) = lettered(words, tall);

    // opaque, ground and all, per spec 0037
    for texel in pixels.as_chunks_mut::<4>().0 {
        texel[3] = 255;
    }

    TextureData::from_pixels(wide, high, pixels)
}

/// The letters themselves: coverage in every channel, alpha included, which
/// is what the two above differ over.
fn lettered(words: &str, tall: f32) -> (u32, u32, Vec<u8>) {
    let tall = tall.max(1.0);
    let Ok(font) = FontRef::try_from_slice(FONT_BYTES) else {
        // one white texel, which is what a missing font leaves either of
        // these as rather than a panic
        return (1, 1, vec![255, 255, 255, 255]);
    };

    let scaled = font.as_scaled(PxScale::from(tall * (1.0 - BREATHING * 2.0)));
    let baseline = scaled.ascent() + tall * BREATHING;

    // where each glyph sits along the line, and how far the whole run reaches
    let mut pen = 0.0f32;
    let mut placed = Vec::new();
    let mut last = None;
    for letter in words.chars() {
        let id = font.glyph_id(letter);
        if let Some(before) = last {
            pen += scaled.kern(before, id);
        }
        placed.push((id, pen));
        pen += scaled.h_advance(id);
        last = Some(id);
    }

    let wide = pen.ceil().max(1.0) as u32;
    let high = tall.ceil().max(1.0) as u32;
    let mut pixels = vec![0u8; (wide * high * 4) as usize];

    for (id, at) in placed {
        let glyph = id.with_scale_and_position(scaled.scale(), ab_glyph::point(at, baseline));
        let Some(outline) = font.outline_glyph(glyph) else {
            continue;
        };
        let bounds = outline.px_bounds();

        outline.draw(|x, y, covered| {
            let x = bounds.min.x as i32 + x as i32;
            let y = bounds.min.y as i32 + y as i32;
            if x < 0 || y < 0 || x >= wide as i32 || y >= high as i32 {
                return;
            }

            let ink = (covered.clamp(0.0, 1.0) * 255.0) as u8;
            let n = ((y as u32 * wide + x as u32) * 4) as usize;
            // alpha too, which is the whole difference between the two
            for channel in 0..4 {
                pixels[n + channel] = pixels[n + channel].max(ink);
            }
        });
    }

    (wide, high, pixels)
}

/// How much of the window a line takes at `size`, in pixels: the widest line's
/// letters across, and the font's own line height down, once per line.
///
/// The same font and the same scale the renderer draws with, so a frame built
/// from this agrees with the letters that land inside it. Lines break on `\n`
/// and nowhere else, so a string the renderer wraps itself will measure wider
/// than it draws.
///
/// Advances only. This font is monospaced and kerns nothing, so a pair's width
/// is its two advances; a font that kerned would measure a hair wide here.
/// The same words with newlines put in so no line is wider than `width`.
///
/// For the engine's own measuring to agree with its own drawing.
/// [`room_for`] breaks on `\n` and nowhere else, so a string left to the
/// renderer's own wrapping measures as one long line and anything sized from
/// that measurement, a plate behind the text most of all, comes out the
/// wrong shape. Wrapped here, the newlines are in the string and both see
/// the same thing.
///
/// Breaks between words. A single word longer than `width` is left whole and
/// over-long, because the alternative is breaking a word in half and a word
/// in half is harder to read than a word that runs on.
///
/// Newlines already in the string are kept, and each of their lines is
/// wrapped on its own.
pub fn wrapped(words: &str, size: f32, width: f32) -> String {
    wrapped_in(words, size, width, Face::default())
}

/// Wraps a line to a width in one of the two faces.
///
/// The face has to come in here as well as into the drawing. A line measured
/// in one face and drawn in another wraps somewhere else, which is the plate
/// being the wrong shape all over again.
pub fn wrapped_in(words: &str, size: f32, width: f32, face: Face) -> String {
    let mut out = String::with_capacity(words.len());

    for (n, line) in words.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
        }

        let mut room = String::new();

        for word in line.split(' ') {
            let longer = if room.is_empty() {
                String::from(word)
            } else {
                format!("{} {}", room, word)
            };

            if !room.is_empty() && room_for_in(&longer, size, face).x > width {
                out.push_str(&room);
                out.push('\n');
                room = String::from(word);
            } else {
                room = longer;
            }
        }

        out.push_str(&room);
    }

    out
}

pub fn room_for(words: &str, size: f32) -> glam::Vec2 {
    room_for_in(words, size, Face::default())
}

/// How much room a line takes in one of the two faces.
pub fn room_for_in(words: &str, size: f32, face: Face) -> glam::Vec2 {
    let font = FontRef::try_from_slice(face.bytes()).expect("the font is in this binary");
    let scaled = font.as_scaled(PxScale::from(size));

    let lines = words.split('\n');
    let mut widest: f32 = 0.0;
    let mut count = 0;

    for line in lines {
        let width: f32 = line
            .chars()
            .map(|letter| scaled.h_advance(font.glyph_id(letter)))
            .sum();
        widest = widest.max(width);
        count += 1;
    }

    glam::vec2(widest, scaled.height() * count as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How much ink a texture carries, as a fraction of how much it could.
    fn ink(drawn: &TextureData) -> f32 {
        let level = &drawn.levels[0];
        let lit = level
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|texel| texel[0] > 32)
            .count();

        lit as f32 / (level.pixels.len() / 4).max(1) as f32
    }

    /// Spec 0037: a word comes back as a texture with ink in it.
    #[test]
    fn a_word_is_drawn() {
        let sign = drawn("poolhall", 32.0);

        assert!(sign.width() > 0 && sign.height() > 0);
        assert!(
            ink(&sign) > 0.02,
            "only {:.3} of it is lit, which is a blank sign",
            ink(&sign)
        );
    }

    /// Spec 0037: as wide as the word and as tall as a line was asked for.
    #[test]
    fn it_is_tight_to_the_words() {
        for tall in [16.0f32, 32.0, 64.0] {
            let sign = drawn("cairn", tall);

            assert_eq!(
                sign.height(),
                tall as u32,
                "a line of {} came back wrong",
                tall
            );
            assert!(
                sign.width() > sign.height(),
                "five letters at {} came back {} wide",
                tall,
                sign.width()
            );
        }
    }

    /// Spec 0037: a longer word is a wider texture.
    #[test]
    fn more_letters_are_wider() {
        let short = drawn("pong", 32.0);
        let long = drawn("securitysweep", 32.0);

        assert!(
            long.width() > short.width(),
            "{} against {}",
            long.width(),
            short.width()
        );
        assert_eq!(long.height(), short.height(), "the lines are not the same");
    }

    /// Spec 0037: letters are white and the ground is black, so a tint can
    /// Spec 0047: a stencilled word has nothing behind it.
    #[test]
    fn a_stencilled_word_has_nothing_behind_it() {
        let sign = stencilled("snake", 32.0);
        let level = &sign.levels[0];

        let bare = level
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|texel| texel[3] == 0)
            .count();
        let inked = level
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|texel| texel[3] > 200)
            .count();

        assert!(bare > 0, "every texel is covered, so nothing was cut away");
        assert!(inked > 0, "no texel is a letter");
    }

    /// Spec 0106: there are two faces, and the one nobody asks for is the
    /// one every game already drew.
    ///
    /// **The default is the whole of the compatibility claim.** Six games
    /// push `RenderText` without naming a face and six games' screenshots
    /// are checked in, so the day `Face::default` stops being the arcade
    /// one, every one of them silently changes typeface.
    ///
    /// The widths are measured rather than the bytes compared, because what
    /// matters is that a line laid out in one face is not laid out right in
    /// the other: that is the fault `wrapped_in` exists to prevent.
    #[test]
    fn the_two_faces_are_two_faces_and_the_arcade_one_is_the_default() {
        let words = "Left or right turns this face.";
        let size = 15.0;

        assert_eq!(Face::default(), Face::Arcade, "the default face moved");
        assert_eq!(
            room_for(words, size),
            room_for_in(words, size, Face::Arcade),
            "the unnamed face is not the arcade one"
        );

        let arcade = room_for_in(words, size, Face::Arcade);
        let plain = room_for_in(words, size, Face::Plain);

        assert!(arcade.x > 0.0 && plain.x > 0.0, "a face measured nothing");
        assert!(
            plain.x < arcade.x * 0.8,
            "the plain face is {:.0} wide against the arcade's {:.0}, which is \
             not a sentence face",
            plain.x,
            arcade.x
        );

        // and a width that fits one does not fit the other, which is why the
        // face goes into the wrapping and not only into the drawing
        let width = plain.x + 1.0;

        assert!(
            !wrapped_in(words, size, width, Face::Plain).contains('\n'),
            "the plain face wrapped a line it fits"
        );
        assert!(
            wrapped_in(words, size, width, Face::Arcade).contains('\n'),
            "the arcade face did not wrap a line it cannot fit"
        );
    }

    /// Spec 0047: and the letters themselves are the ones `drawn` draws.
    ///
    /// The two share their glyph work, so this is here to catch the day they
    /// stop: a stencil whose letters have drifted from the sign's is two
    /// fonts in one building.
    ///
    /// **Which spec 0106 then put there on purpose, and this still holds.**
    /// A sign and the readout above it are one object seen twice and have to
    /// match; a marquee and a sentence are two things. Both of these draw in
    /// the arcade face and neither takes a `Face`, so what this guards is
    /// untouched by there being a second one.
    #[test]
    fn stencilling_moves_nothing_but_the_alpha() {
        let sign = drawn("Middlemarch", 24.0);
        let cut = stencilled("Middlemarch", 24.0);

        for (one, other) in sign.levels[0]
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(cut.levels[0].pixels.as_chunks::<4>().0)
        {
            // **Where the letter is, and not where it is not.** A stencil
            // has transparent texels and `TextureData` bleeds colour into
            // those so the sampler has nothing black to blend toward, so
            // what lies under the gaps is no longer the nought the sign
            // carries there. What this test is about is the letters.
            if other[3] == 0 {
                continue;
            }

            assert_eq!(
                (one[0], one[1], one[2]),
                (other[0], other[1], other[2]),
                "a letter is a different colour stencilled than drawn"
            );
        }
    }

    /// Spec 0047: and it is the same size.
    #[test]
    fn a_stencilled_word_is_tight_to_the_words() {
        let sign = drawn("Persuasion", 18.0);
        let cut = stencilled("Persuasion", 18.0);

        assert_eq!((cut.width(), cut.height()), (sign.width(), sign.height()));
    }

    /// Spec 0047: the same words twice give the same texture.
    #[test]
    fn the_same_words_stencil_the_same() {
        assert_eq!(
            stencilled("Utopia", 20.0).levels[0].pixels,
            stencilled("Utopia", 20.0).levels[0].pixels
        );
    }

    /// Spec 0047: and nothing still comes back.
    #[test]
    fn nothing_still_stencils() {
        for words in ["", "   ", "\u{1F600}"] {
            let cut = stencilled(words, 16.0);

            assert!(
                cut.width() > 0 && cut.height() > 0,
                "{:?} stencilled to nothing at all",
                words
            );
        }
    }

    /// Spec 0047: the shader cuts out at the number this says it does.
    ///
    /// Read out of the shader rather than trusted to a comment, the way spec
    /// 0022's face table is. A comment saying to keep two numbers in step is
    /// not a thing that keeps two numbers in step.
    #[test]
    fn the_shader_cuts_out_at_the_same_number() {
        let theirs: f32 = crate::shaders::says(crate::shaders::MESH, "CUTOUT");

        assert_eq!(
            theirs, CUTOUT,
            "the shader cuts out at {theirs} and text::CUTOUT is {CUTOUT}"
        );
        const { assert!(CUTOUT < 0.5, "the cutout is not under a half") };
    }

    /// Spec 0038: wrapped words fit, and measure the way they draw.
    ///
    /// The point of wrapping here rather than leaving it to the renderer:
    /// `room_for` breaks on a newline and nowhere else, so a line the
    /// renderer wraps by itself measures as one long line and the plate
    /// drawn behind it comes out the wrong shape. The arcade's help line ran
    /// off the right of its window for exactly that reason.
    ///
    /// Checked by measuring, not by counting newlines, so it holds whatever
    /// the font does.
    #[test]
    fn wrapped_words_fit_the_width_they_were_given() {
        let size = 16.0;
        let words = "Use WASD and the mouse to get about. Hold Shift to run. \
                     Press the arrow keys to look around, or to work the toy \
                     you are looking at. Press Escape to quit.";

        for width in [200.0f32, 400.0, 700.0] {
            let out = wrapped(words, size, width);

            for line in out.split('\n') {
                assert!(
                    room_for(line, size).x <= width,
                    "{:?} is {:.0} wide against {:.0}",
                    line,
                    room_for(line, size).x,
                    width
                );
            }

            // and the words are all still there, in order
            assert_eq!(
                out.split_whitespace().collect::<Vec<_>>(),
                words.split_whitespace().collect::<Vec<_>>(),
                "wrapping lost or moved a word at {:.0} wide",
                width
            );

            // and it did not wrap more than it had to
            assert!(
                out.split('\n').count() > 1,
                "nothing wrapped at {:.0} wide",
                width
            );
        }

        // wide enough for the lot, and nothing is broken up
        assert_eq!(wrapped(words, size, 100_000.0), words);
    }

    /// Spec 0038: a word too long for the width is left whole.
    ///
    /// Running on past the edge is easier to read than being cut in half,
    /// and the alternative is a hyphen this font has no rule for.
    #[test]
    fn a_word_wider_than_the_width_is_left_alone() {
        let size = 16.0;
        let long = "supercalifragilistic";
        let out = wrapped(&format!("a {} b", long), size, 10.0);

        assert!(out.contains(long), "the long word was broken: {:?}", out);
        assert_eq!(out.split('\n').collect::<Vec<_>>(), vec!["a", long, "b"]);
    }

    /// Spec 0038: newlines already in the words are kept.
    #[test]
    fn wrapping_keeps_the_breaks_it_was_given() {
        let out = wrapped("one\ntwo three", 16.0, 100_000.0);

        assert_eq!(out, "one\ntwo three");
    }

    /// Spec 0047: both halves of the cutout ask the same question.
    ///
    /// `fs_cutout` writes the depth and `fs_main` writes the colour, and a
    /// fragment that survives one has to survive the other or a surface
    /// hides what it does not draw and draws what it does not hide.
    ///
    /// Read out of the shader, like the test above, because the two are four
    /// hundred lines apart and the thing that keeps them in step cannot be a
    /// comment. The control is to change one of them: drop the `<` to `<=` in
    /// either and this still passes, which is fair, because that is the same
    /// question on all but one texel. Change the constant either side of and
    /// it fails.
    #[test]
    fn the_cutout_is_one_number_in_three_places() {
        let source = crate::shaders::MESH;

        // the depth half exists at all. It is the whole of why a cut-out
        // surface hides anything, and nothing else in the shader needs it,
        // so a tidy-up would take it out without a word.
        assert!(
            source.contains("fn fs_cutout("),
            "the shader has no cut-out prepass entry point"
        );

        let tests: Vec<&str> = source
            .lines()
            .filter(|line| line.contains("< CUTOUT"))
            .map(|line| line.trim())
            .collect();

        assert_eq!(
            tests.len(),
            2,
            "the shader tests the cutout {} times, not twice: {:?}",
            tests.len(),
            tests
        );

        for test in &tests {
            assert!(
                test.contains(".a < CUTOUT"),
                "a cutout test reads {:?}, which is not an alpha against the \
                 constant",
                test
            );
        }
    }

    /// Spec 0047: and the mesh pass asks it only of a draw that is not
    /// already blending.
    ///
    /// **Written because the guard looks like belt and braces.** A
    /// discard inside a pass that blends reads as redundant, and taking
    /// it out is a one-line tidy-up that costs the arcade's runestone
    /// every value of coverage under the cutout: a staircase on every
    /// stroke and a hard collar round the glow.
    #[test]
    fn only_an_opaque_draw_is_cut_out() {
        let source = crate::shaders::MESH;
        let guarded = source
            .lines()
            .filter(|line| line.contains("< CUTOUT"))
            .filter(|line| line.contains("in.color.a >= 1.0"))
            .count();

        assert_eq!(
            guarded, 1,
            "the mesh pass cuts a fragment out without first asking whether \
             the draw is opaque"
        );
    }

    /// colour them the way everything else in this engine is coloured.
    #[test]
    fn it_is_white_on_black() {
        let sign = drawn("snake", 32.0);
        let level = &sign.levels[0];

        for texel in level.pixels.as_chunks::<4>().0 {
            assert_eq!(
                (texel[0], texel[1], texel[2]),
                (texel[0], texel[0], texel[0]),
                "a texel is coloured rather than grey"
            );
            assert_eq!(texel[3], 255, "a texel is not opaque");
        }

        let darkest = level
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|texel| texel[0])
            .min()
            .unwrap_or(255);
        let brightest = level
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|texel| texel[0])
            .max()
            .unwrap_or(0);

        assert_eq!(darkest, 0, "nothing in it is black");
        assert!(brightest > 200, "the brightest texel is only {}", brightest);
    }

    /// Spec 0037: the same words twice give the same texture.
    #[test]
    fn the_same_words_draw_the_same() {
        assert_eq!(
            drawn("tessera", 24.0).levels[0],
            drawn("tessera", 24.0).levels[0]
        );
    }

    /// Spec 0037: an empty string is a texture rather than a panic.
    #[test]
    fn nothing_still_comes_back() {
        for words in ["", "   ", "\n"] {
            let sign = drawn(words, 32.0);

            assert!(
                sign.width() > 0 && sign.height() > 0,
                "{:?} came back {} by {}",
                words,
                sign.width(),
                sign.height()
            );
        }
    }

    /// Spec 0037: and so is a character this font has never heard of.
    #[test]
    fn an_unknown_character_does_not_panic() {
        let sign = drawn("cascada \u{1F3AE}\u{4E2D}", 32.0);

        assert!(sign.width() > 0 && sign.height() > 0);
        assert!(ink(&sign) > 0.01, "the letters it does have went missing");
    }

    #[test]
    fn a_line_takes_the_room_its_letters_need() {
        let font = FontRef::try_from_slice(FONT_BYTES).unwrap();
        let scaled = font.as_scaled(PxScale::from(32.0));
        let letter = scaled.h_advance(font.glyph_id('A'));

        let room = room_for("AAAA", 32.0);

        assert!((room.x - letter * 4.0).abs() < 1e-3, "{}", room.x);
        assert!((room.y - scaled.height()).abs() < 1e-3, "{}", room.y);
    }

    #[test]
    fn more_letters_need_more_room() {
        assert!(room_for("Game Over  206", 32.0).x > room_for("Game Over", 32.0).x);
    }

    #[test]
    fn room_scales_with_the_size() {
        let small = room_for("Game Over", 16.0);
        let large = room_for("Game Over", 32.0);

        assert!(
            (large.x - small.x * 2.0).abs() < 1e-2,
            "{} {}",
            small.x,
            large.x
        );
        assert!(
            (large.y - small.y * 2.0).abs() < 1e-2,
            "{} {}",
            small.y,
            large.y
        );
    }

    #[test]
    fn a_second_line_adds_a_line_of_height() {
        let one = room_for("Game Over", 32.0);
        let two = room_for("Game Over\n206", 32.0);

        assert!((two.y - one.y * 2.0).abs() < 1e-3);
        // the wider of the two lines, not their sum
        assert!((two.x - one.x).abs() < 1e-3);
    }

    #[test]
    fn an_empty_line_still_has_a_height() {
        let room = room_for("", 32.0);

        assert_eq!(room.x, 0.0);
        assert!(room.y > 0.0);
    }
}
