//! Images, from bytes to something a mesh can be drawn with.
//!
//! See `specs/0011-textures.md`. Decoding and the mip chain happen here, on the
//! CPU, so they can be checked without a GPU. Uploading is the renderer's job.

use glam::vec3;

/// Color values are treated as sRGB, matching the surface format the renderer
/// picks, so a texture looks the way the image file looks.
pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// And the same bytes read as numbers rather than as a colour, per spec 0110.
///
/// **A bump map is a direction.** Read through [`FORMAT`], its flat pixel of
/// 128 comes back as 0.216 instead of a half, so the normal it describes
/// leans a long way off the surface and every draw in the engine is bent by
/// the default that was meant to bend nothing. Every texture is made with
/// this in its view formats so the bump binding can read the same upload
/// without a second copy of it.
pub const DATA: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// One level of an image: RGBA bytes and how wide a row is.
#[derive(Debug, Clone, PartialEq)]
pub struct MipLevel {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// A decoded image and every mip level below it, largest first.
#[derive(Debug, Clone)]
pub struct TextureData {
    pub levels: Vec<MipLevel>,
}

impl TextureData {
    /// Decodes PNG or JPEG bytes and builds the mip chain.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, image::ImageError> {
        let image = image::load_from_memory(bytes)?.to_rgba8();
        let (width, height) = image.dimensions();

        Ok(Self::from_pixels(width, height, image.into_raw()))
    }

    /// Builds a texture from RGBA bytes that are already decoded.
    pub fn from_pixels(width: u32, height: u32, pixels: Vec<u8>) -> Self {
        let base = MipLevel {
            width: width.max(1),
            height: height.max(1),
            pixels,
        };

        let mut data = Self { levels: vec![base] };
        data.bleed();
        data.build_mips();
        data
    }

    /// The stand-in for a mesh drawn without a texture. One white pixel, so the
    /// shader can multiply by it and there is one pipeline rather than two.
    pub fn white() -> Self {
        Self::from_pixels(1, 1, vec![255, 255, 255, 255])
    }

    /// And the stand-in for a surface with no bumps in it, per spec 0110.
    ///
    /// **What [`white`] is to the colour, this is to the normal.** A bump map
    /// is read as a direction about a half in red and green and one in blue,
    /// so 128, 128, 255 is straight out of the surface: a draw that says
    /// nothing about bumps binds this, the shader does the same arithmetic it
    /// does for everything else, and the answer comes back as the vertex
    /// normal to within a rounding. One pipeline rather than two, which is
    /// the same argument `white` is here for.
    ///
    /// [`white`]: TextureData::white
    pub fn flat() -> Self {
        Self::from_pixels(1, 1, vec![128, 128, 255, 255])
    }

    pub fn width(&self) -> u32 {
        self.levels[0].width
    }

    pub fn height(&self) -> u32 {
        self.levels[0].height
    }

    /// Whether any texel of it is see-through enough to be cut away, per
    /// spec 0047.
    ///
    /// Read once when a texture is added rather than asked of a draw. What it
    /// decides is which passes a thing drawn with it belongs in: a texture
    /// with holes cannot write depth in a pass that has no texture bound,
    /// because that pass would stop the holes being holes.
    pub fn has_holes(&self) -> bool {
        self.levels
            .first()
            .map(|level| {
                level
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|texel| (texel[3] as f32) / 255.0 < crate::text::CUTOUT)
            })
            .unwrap_or(false)
    }

    pub fn mip_level_count(&self) -> u32 {
        self.levels.len() as u32
    }

    /// Spreads the colour of what is there into what is not, leaving every
    /// alpha exactly where it was.
    ///
    /// **Because the sampler blends colour and alpha the same way and they
    /// do not mean the same thing.** A cut-out texture stores the gaps as a
    /// transparent black, and a bilinear read anywhere near the edge of a
    /// shape mixes that black into the colour: it comes back dark, and its
    /// alpha comes back part way down but often still over `CUTOUT`, so the
    /// dark is drawn. Every leaf in xanadu's crowns wore a black outline
    /// from it, and where a leaf's edge ran along the view it drew as a dark
    /// line reaching out past the crown into the sky. Measured on one of
    /// those: a texel reading 48 where the leaf it came from is 118.
    ///
    /// Spec 0011's sampler is the engine's and not a game's to change, and
    /// this is the half of the problem that can be answered before the GPU
    /// ever sees it: give the transparent texels the colour of what is
    /// beside them and there is no black left to blend toward.
    ///
    /// **Sixteen passes at most**, each spreading the colour one texel
    /// further. Bilinear reaches one texel past an edge, and `halve` weights
    /// its colour by alpha so the levels below carry the right colour
    /// anyway; sixteen is well past what either needs, and it is a bound, so
    /// a large and mostly empty picture cannot turn this into a walk across
    /// the whole of it once per texel of its width.
    ///
    /// A texture with no transparency has nothing to spread into and leaves
    /// on the first pass, which is all but a handful of these.
    fn bleed(&mut self) {
        let level = self
            .levels
            .first_mut()
            .expect("there is always a base level");
        let (width, height) = (level.width as i64, level.height as i64);
        let mut lit: Vec<bool> = level
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|texel| texel[3] > 0)
            .collect();

        for _ in 0..16 {
            let mut filled: Vec<(usize, [u8; 3])> = Vec::new();

            for y in 0..height {
                for x in 0..width {
                    let at = (y * width + x) as usize;

                    if lit[at] {
                        continue;
                    }

                    let mut total = [0u32; 3];
                    let mut count = 0u32;

                    for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                        let (nx, ny) = (x + dx, y + dy);

                        if nx < 0 || nx >= width || ny < 0 || ny >= height {
                            continue;
                        }

                        let beside = (ny * width + nx) as usize;

                        if !lit[beside] {
                            continue;
                        }

                        for (channel, sum) in total.iter_mut().enumerate() {
                            *sum += level.pixels[beside * 4 + channel] as u32;
                        }

                        count += 1;
                    }

                    if let Some(first) = total[0].checked_div(count) {
                        filled.push((
                            at,
                            [
                                first as u8,
                                (total[1] / count) as u8,
                                (total[2] / count) as u8,
                            ],
                        ));
                    }
                }
            }

            if filled.is_empty() {
                return;
            }

            for (at, colour) in filled {
                level.pixels[at * 4..at * 4 + 3].copy_from_slice(&colour);
                lit[at] = true;
            }
        }
    }

    /// Halves the image until it is one pixel. Without this, a textured floor
    /// seen at an angle shimmers.
    fn build_mips(&mut self) {
        while self
            .levels
            .last()
            .map(|level| level.width.max(level.height))
            > Some(1)
        {
            let previous = self.levels.last().expect("there is always a base level");
            self.levels.push(halve(previous));
        }
    }
}

/// A box filter: each pixel is the average of the four above it, with the
/// colour weighted by how much of each of those four is there at all.
///
/// **The weight is the whole of it.** A texture that is mostly nothing
/// stores that nothing as a transparent black, and a straight average over
/// all four channels mixes those blacks into the colour. Measured on
/// xanadu's leaf, which is a grey of 118 where it is a leaf and empty
/// elsewhere: every level below the first came out at 31, the same leaf at
/// a quarter of the light. The alpha was right all the way down, holding
/// at 0.321 of the texture covered, so the shape of the thing was never in
/// question. Only its colour, which went dark the moment anything was far
/// enough away to take a smaller level.
///
/// A texture with no transparency in it has every weight at 255 and so is
/// the plain mean it always was, which is all but a handful of these.
fn halve(level: &MipLevel) -> MipLevel {
    let width = (level.width / 2).max(1);
    let height = (level.height / 2).max(1);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);

    for y in 0..height {
        for x in 0..width {
            let four: Vec<usize> = [(0, 0), (1, 0), (0, 1), (1, 1)]
                .iter()
                .map(|(dx, dy)| {
                    let sx = (x * 2 + dx).min(level.width - 1);
                    let sy = (y * 2 + dy).min(level.height - 1);
                    ((sy * level.width + sx) * 4) as usize
                })
                .collect();

            let covered: u32 = four.iter().map(|at| level.pixels[at + 3] as u32).sum();

            for channel in 0..3 {
                let weighted: u32 = four
                    .iter()
                    .map(|at| level.pixels[at + channel] as u32 * level.pixels[at + 3] as u32)
                    .sum();

                // **And a plain mean where nothing is there**, because a
                // weighted mean of four nothings is a division by nought.
                // What colour is stored under a wholly transparent texel
                // is nobody's business, but it has to be some number.
                let colour = weighted.checked_div(covered).unwrap_or_else(|| {
                    four.iter()
                        .map(|at| level.pixels[at + channel] as u32)
                        .sum::<u32>()
                        / 4
                });

                pixels.push(colour as u8);
            }

            pixels.push((covered / 4) as u8);
        }
    }

    MipLevel {
        width,
        height,
        pixels,
    }
}

/// A field of heights turned into the bytes of a normal map.
///
/// **The other half of spec 0110.** The engine reads a bump map and had no
/// way to make one, so the first game to want one wrote this, and the
/// second would have written it again. It is arithmetic on a field of
/// numbers with no GPU in it, which is this module's whole job.
///
/// **Raw bytes and not an encoded image.** The bump binding reads the
/// upload through `DATA`, which is the same bytes as numbers rather than as
/// a colour. Put the sRGB curve on a direction and it is not that
/// direction: a half encodes to 188, so a surface meant to lean a little
/// leans a long way.
///
/// `per_u` and `per_v` are how much world a texel is worth each way, which
/// is what turns a difference in height into a slope rather than into a
/// number of texels.
///
/// **`wrapped` is a question about what the texture is for.** The street's
/// face is laid on the street once and its edges are its kerbs, so a slope
/// read there is read from the edge inward. A tile of grit is repeated down
/// a path, so its left neighbour is its own right edge and that is where the
/// slope at its border comes from.
///
/// It is a correctness worth having and not a fault anybody would see: a
/// clamped border reads its own height twice over half the span, which on a
/// smooth field comes out within a byte of the right answer. What keeps a
/// tile seamless is sowing its stones across the border, which is the
/// caller's business.
pub fn normals_of(
    wide: usize,
    tall: usize,
    high: &[f32],
    per_u: f32,
    per_v: f32,
    wrapped: bool,
) -> Vec<u8> {
    let step = |n: usize, by: isize, many: usize| {
        if wrapped {
            (n as isize + by).rem_euclid(many as isize) as usize
        } else if by < 0 {
            n.saturating_sub(1)
        } else {
            (n + 1).min(many - 1)
        }
    };
    // how many texels apart the two samples are, which is two everywhere
    // but at a clamped edge, where one of them is the texel itself
    let apart = |a: usize, b: usize| if wrapped { 2.0 } else { (b - a) as f32 };
    let byte = |n: f32| ((n * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
    let mut pixels = Vec::with_capacity(wide * tall * 4);

    for y in 0..tall {
        for x in 0..wide {
            let (left, right) = (step(x, -1, wide), step(x, 1, wide));
            let (near, far) = (step(y, -1, tall), step(y, 1, tall));
            let du =
                (high[y * wide + right] - high[y * wide + left]) / (apart(left, right) * per_u);
            let dv = (high[far * wide + x] - high[near * wide + x]) / (apart(near, far) * per_v);
            let out = vec3(-du, -dv, 1.0).normalize();

            pixels.extend_from_slice(&[byte(out.x), byte(out.y), byte(out.z), 255]);
        }
    }

    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spec 0110: a field with nothing in it is the flat map, and a slope
    /// leans away from the way it rises.
    ///
    /// **Compared with each other and with `flat`, never with a reference.**
    /// That spec's own lesson: a bump map turned half a turn about the
    /// normal lights a street of domes as a street of hollows, every
    /// picture test in both repos passed through it, and a blessed picture
    /// of the wrong one would have held it for ever.
    #[test]
    fn a_field_of_heights_leans_the_way_it_rises() {
        let flat = normals_of(4, 4, &[0.0; 16], 0.1, 0.1, false);
        let one = TextureData::flat().levels[0].pixels.clone();

        for texel in flat.as_chunks::<4>().0 {
            assert_eq!(texel, &one[..], "a field with no shape in it is not flat");
        }

        // a ramp going up with u, which is a surface leaning back against it
        let mut up = [0.0f32; 16];

        for (n, one) in up.iter_mut().enumerate() {
            *one = (n % 4) as f32 * 0.05;
        }

        let leaning = normals_of(4, 4, &up, 0.1, 0.1, false);
        let middle = &leaning[5 * 4..][..3];

        assert!(
            middle[0] < 120,
            "a surface rising with u leans to {} in red, which is toward it",
            middle[0]
        );
        assert_eq!(middle[1], 128, "a ramp across u leans in green");

        // and the steeper it is, the further it leans
        let mut steeper = up;

        for one in steeper.iter_mut() {
            *one *= 3.0;
        }

        let more = normals_of(4, 4, &steeper, 0.1, 0.1, false);

        assert!(
            more[5 * 4] < middle[0],
            "three times the slope leans no further: {} against {}",
            more[5 * 4],
            middle[0]
        );
    }

    /// Spec 0047: a stencilled word has holes and a drawn one does not.
    #[test]
    fn a_stencilled_texture_has_holes() {
        assert!(
            crate::text::stencilled("Utopia", 24.0).has_holes(),
            "a stencilled word has nothing to cut away"
        );
        assert!(
            !crate::text::drawn("Utopia", 24.0).has_holes(),
            "a drawn word has holes in it, which would take it out of the \
             passes spec 0037 wants it in"
        );
    }

    /// A small checkerboard, encoded however the caller asks. JPEG has no
    /// alpha channel, so that one is encoded without one; decoding gives RGBA
    /// back either way.
    fn encode(format: image::ImageFormat) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        let shade = |x: u32, y: u32| {
            if (x + y).is_multiple_of(2) {
                255u8
            } else {
                0u8
            }
        };

        if format == image::ImageFormat::Jpeg {
            let mut image = image::RgbImage::new(8, 8);
            for (x, y, pixel) in image.enumerate_pixels_mut() {
                *pixel = image::Rgb([shade(x, y); 3]);
            }
            image
                .write_to(&mut bytes, format)
                .expect("the image encodes");
        } else {
            let mut image = image::RgbaImage::new(8, 8);
            for (x, y, pixel) in image.enumerate_pixels_mut() {
                *pixel = image::Rgba([shade(x, y), shade(x, y), shade(x, y), 255]);
            }
            image
                .write_to(&mut bytes, format)
                .expect("the image encodes");
        }

        bytes.into_inner()
    }

    #[test]
    fn loads_a_png() {
        let texture = TextureData::from_bytes(&encode(image::ImageFormat::Png)).expect("valid png");

        assert_eq!(texture.width(), 8);
        assert_eq!(texture.height(), 8);
        assert_eq!(texture.levels[0].pixels.len(), 8 * 8 * 4);
    }

    #[test]
    fn loads_a_jpeg() {
        let texture =
            TextureData::from_bytes(&encode(image::ImageFormat::Jpeg)).expect("valid jpeg");

        assert_eq!(texture.width(), 8);
        assert_eq!(texture.height(), 8);
    }

    #[test]
    fn uploads_as_srgb() {
        // the surface is sRGB too, so a texture matches the file it came from
        assert_eq!(FORMAT, wgpu::TextureFormat::Rgba8UnormSrgb);
    }

    #[test]
    fn builds_a_full_mip_chain() {
        let texture = TextureData::from_bytes(&encode(image::ImageFormat::Png)).expect("valid png");

        // 8, 4, 2, 1
        assert_eq!(texture.mip_level_count(), 4);
        let smallest = texture.levels.last().expect("there is a smallest level");
        assert_eq!((smallest.width, smallest.height), (1, 1));

        // averaging a black and white checkerboard gives grey
        assert!(smallest.pixels[0] > 100 && smallest.pixels[0] < 160);
    }

    #[test]
    fn a_wide_image_keeps_halving_until_both_sides_are_one() {
        let texture = TextureData::from_pixels(4, 1, vec![255; 4 * 4]);

        // 4x1, 2x1, 1x1
        assert_eq!(texture.mip_level_count(), 3);
        assert_eq!(texture.levels[1].height, 1);
    }

    #[test]
    fn untextured_meshes_get_white() {
        let white = TextureData::white();

        assert_eq!((white.width(), white.height()), (1, 1));
        assert_eq!(white.levels[0].pixels, vec![255, 255, 255, 255]);
        assert_eq!(white.mip_level_count(), 1);
    }

    #[test]
    fn rejects_bad_bytes() {
        let result = TextureData::from_bytes(b"this is not an image");

        assert!(result.is_err(), "bad bytes should be an error, not a panic");
    }

    /// What a leaf's edge is: a texel that is there beside texels that are
    /// not. The sampler blends colour and alpha together, so the gaps have
    /// to carry the leaf's own colour or every edge reads dark.
    #[test]
    fn a_gap_takes_the_colour_of_what_is_beside_it() {
        let grey = 118;
        let mut pixels = vec![0u8; 3 * 3 * 4];

        // the middle one, and nothing else
        pixels[4 * 4..4 * 4 + 4].copy_from_slice(&[grey, grey, grey, 255]);

        let texture = TextureData::from_pixels(3, 3, pixels);
        let base = &texture.levels[0];

        for (at, texel) in base.pixels.as_chunks::<4>().0.iter().enumerate() {
            assert_eq!(
                texel[0], grey,
                "texel {} is {} where the only colour in the picture is {}",
                at, texel[0], grey
            );
        }

        // and not one alpha moved, which is the shape of the thing
        for (at, texel) in base.pixels.as_chunks::<4>().0.iter().enumerate() {
            let want = if at == 4 { 255 } else { 0 };

            assert_eq!(texel[3], want, "texel {} is {} alpha", at, texel[3]);
        }
    }

    /// What xanadu's leaf is: a quarter covered, and that quarter a grey of
    /// its own. The level below it has to be the same grey at a quarter of
    /// the alpha, and not a quarter of the grey.
    #[test]
    fn a_mip_keeps_the_colour_of_what_is_actually_there() {
        let grey = 118;
        let pixels = vec![
            grey, grey, grey, 255, // the one texel that is a leaf
            0, 0, 0, 0, //
            0, 0, 0, 0, //
            0, 0, 0, 0, //
        ];

        let smaller = halve(&MipLevel {
            width: 2,
            height: 2,
            pixels,
        });

        assert_eq!(
            smaller.pixels[0], grey,
            "the colour is the leaf's own, not the leaf mixed with three nothings"
        );
        assert_eq!(
            smaller.pixels[3], 63,
            "and the alpha still says a quarter of it is there"
        );
    }
}
