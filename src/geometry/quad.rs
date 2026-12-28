use crate::renderer::scene::TextureId;

/// A rectangle in points, per spec 0142: `position` is its center, measured from the
/// window's top-left corner with y pointing down, and `size` is its full width and height.
///
/// `color` is linear RGBA in the 0 to 1 range, and defaults to opaque white.
///
/// `texture` is what it samples and `uv_min` and `uv_max` are the part of that
/// image to use, `uv_min` at the quad's top-left corner. A quad that says
/// nothing about either samples the one white pixel at [`TextureId::WHITE`]
/// over its whole face, which multiplies to its colour exactly, so there is no
/// untextured path beside the textured one. Spec 0024.
#[derive(Debug, Copy, Clone)]
pub struct Quad {
    pub position: glam::Vec2,
    pub size: glam::Vec2,
    pub color: glam::Vec4,
    pub texture: TextureId,
    pub uv_min: glam::Vec2,
    pub uv_max: glam::Vec2,
    pub turn: f32,
    pub clip: Option<(glam::Vec2, glam::Vec2)>,
}

/// Opaque white, what a quad is drawn in unless it says otherwise.
pub const WHITE: glam::Vec4 = glam::Vec4::ONE;

/// The whole image, which is what a quad uses unless it asks for a part.
pub const WHOLE: (glam::Vec2, glam::Vec2) = (glam::Vec2::ZERO, glam::Vec2::ONE);

impl Quad {
    pub fn new(position: glam::Vec2, size: glam::Vec2) -> Quad {
        Quad {
            position,
            size,
            color: WHITE,
            texture: TextureId::WHITE,
            uv_min: WHOLE.0,
            uv_max: WHOLE.1,
            turn: 0.0,
            clip: None,
        }
    }

    /// The same rectangle turned about its own middle, in radians.
    ///
    /// **Clockwise, because y points down here.** The sign follows the space
    /// the rest of this struct is written in rather than the one a maths
    /// book is, and the two disagree. Said out loud because a turn that goes
    /// the wrong way looks like a sign error anywhere else in the caller.
    ///
    /// The uv does not turn with it. A turned quad shows its image turned,
    /// which is the whole point, and a quad wanting its image turned inside
    /// a rectangle that is not wants two of these.
    pub fn turned(self, radians: f32) -> Quad {
        Quad {
            turn: radians,
            ..self
        }
    }

    /// Drawn only inside this rectangle of the window, given as two corners
    /// in the same pixels as `position`.
    ///
    /// **What a turned quad is for.** Rectangles square to the screen can be
    /// cut to a panel by shrinking them, which is what a map in a corner did
    /// while it was north up. A turned one cannot: the overlap of a turned
    /// rectangle and a panel is a polygon with up to eight sides, and the
    /// thing that used to clip it was arithmetic on two corners.
    pub fn clipped_to(self, least: glam::Vec2, most: glam::Vec2) -> Quad {
        Quad {
            clip: Some((least, most)),
            ..self
        }
    }

    pub fn colored(position: glam::Vec2, size: glam::Vec2, color: glam::Vec4) -> Quad {
        Quad {
            color,
            ..Quad::new(position, size)
        }
    }

    /// The whole of an image, untinted.
    pub fn textured(position: glam::Vec2, size: glam::Vec2, texture: TextureId) -> Quad {
        Quad {
            texture,
            ..Quad::new(position, size)
        }
    }

    /// The part of an image between two corners of its own 0 to 1 space.
    ///
    /// **Not clamped**, because spec 0011 opened the sampler in repeating
    /// wrap: a `uv_max` of 4 tiles the image four times across the quad,
    /// which is the one use for a rectangle bigger than the picture and a use
    /// rather than a mistake to reject.
    pub fn part_of(
        position: glam::Vec2,
        size: glam::Vec2,
        texture: TextureId,
        uv_min: glam::Vec2,
        uv_max: glam::Vec2,
    ) -> Quad {
        Quad {
            texture,
            uv_min,
            uv_max,
            ..Quad::new(position, size)
        }
    }
}

/// A four-cornered shape in points, with every corner given rather than
/// worked out from a middle. Spec 0167.
///
/// **The only edge a [`Quad`] has is horizontal or vertical**, turn and
/// all: turning one turns all four of its edges together, so there is no
/// way to ask this engine for a shape with one sloping side. Everything
/// built out of quads is therefore a staircase, and the more detail it is
/// given the finer the steps rather than the smoother the line. Xanadu's
/// chess panel found the ceiling: a piece drawn as a stack of forty-eight
/// bars is a forty-eight-step staircase, and Jake, looking at it: *retro
/// blocky is cool but I think this is a case for far higher detail.*
///
/// So the corners come in directly. A silhouette swept up an axis is one
/// span at each height, which makes it a strip of these, and the sloping
/// sides are the shape rather than an approximation of it.
///
/// The corners go round: top left, top right, bottom right, bottom left.
/// They need not be a rectangle and need not be convex, but they do have
/// to go round rather than cross, since the two triangles are split on the
/// first-to-third diagonal and a bowtie draws as a bowtie.
///
/// Everything else is a [`Quad`]'s and means the same, the uv corners
/// included, which is how an image is stretched over a shape that is not
/// square.
#[derive(Debug, Copy, Clone)]
pub struct Corners {
    pub points: [glam::Vec2; 4],
    pub color: glam::Vec4,
    pub texture: TextureId,
    pub uv_min: glam::Vec2,
    pub uv_max: glam::Vec2,
    pub clip: Option<(glam::Vec2, glam::Vec2)>,
}

impl Corners {
    pub fn new(points: [glam::Vec2; 4]) -> Corners {
        Corners {
            points,
            color: WHITE,
            texture: TextureId::WHITE,
            uv_min: WHOLE.0,
            uv_max: WHOLE.1,
            clip: None,
        }
    }

    pub fn colored(points: [glam::Vec2; 4], color: glam::Vec4) -> Corners {
        Corners {
            color,
            ..Corners::new(points)
        }
    }

    pub fn clipped_to(self, least: glam::Vec2, most: glam::Vec2) -> Corners {
        Corners {
            clip: Some((least, most)),
            ..self
        }
    }
}
