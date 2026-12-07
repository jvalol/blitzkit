//! The sun, the lamps, the spots, and the shading they produce.
//!
//! One sun with a direction and no place, up to eight lamps with a place and a
//! reach, and up to four spots, which are lamps with a direction. See
//! `specs/0012-lighting.md`, `0020-point-lights.md` and `0021-spot-lights.md`.
//!
//! The maths here also runs in `mesh.wgsl`, on the GPU. This copy exists so it
//! can be checked without one; the two are kept in step by hand, which is the
//! gap the spec's hand checks cover.

use glam::{Mat4, Vec3};

/// How wide the edge of a blocking ball's silhouette is, as a share of its
/// own radius. Spec 0121.
///
/// **A light has a width and this stands in for it.** The sun is half a
/// degree across, so its silhouette is not a line; drawn as one it is an
/// edge that sweeps over a wall at dawn. Chosen by eye rather than from the
/// sun's own angle, which this does not know and which would be a different
/// band at every distance.
pub const BLOCKED_SOFT: f32 = 0.012;

/// A light with no position, only a direction, like the sun.
#[derive(Debug, Copy, Clone)]
pub struct Light {
    /// The direction the light travels, so a light overhead points down.
    pub direction: Vec3,
    pub color: Vec3,
    pub intensity: f32,
    /// Fills the side facing away, so it is not pure black.
    pub ambient: Vec3,
    /// A ball standing in the world that this light does not reach
    /// through, as a middle and a radius. Spec 0121.
    ///
    /// **`None` for every light until a game says otherwise**, so nothing
    /// drawn before this is drawn differently.
    pub blocked_by: Option<(Vec3, f32)>,
    /// How much of [`Light::ambient`] a sky keeps where [`Light::blocked_by`]
    /// stands between it and the sun, nought to one. Spec 0138.
    ///
    /// **Read only where a sky takes the sun's angle**, which is
    /// `Scene::push_sunlit` and nothing else, so a game that draws no sky
    /// at a place has no opinion here.
    ///
    /// Nought is what every light did before this, and it is wrong in one
    /// direction the way a whole fill is wrong in the other: a deck with
    /// the fill taken off it entirely comes out pure black on the night
    /// side of a globe, under a sky the game has given a night colour and
    /// over ground that keeps its own fill.
    pub fill_in_the_shadow: f32,
}

impl Light {
    pub fn new() -> Self {
        Self {
            // from above and a little to one side, so a cube's faces differ
            direction: Vec3::new(-0.3, -1.0, -0.4).normalize(),
            color: Vec3::ONE,
            intensity: 1.0,
            ambient: Vec3::splat(0.15),
            blocked_by: None,
            fill_in_the_shadow: 0.0,
        }
    }

    /// How much of this light reaches `at`, with whatever ball it names in
    /// the way. One is the whole of it and nought is none. Spec 0121.
    ///
    /// **The ray from the point toward the light against the ball.** For a
    /// point on the ball's own surface this comes to the sign of
    /// `normal . to_light`, which is night; for one over it, the light
    /// under that point's own horizon, dip and all; and for one out past
    /// it, an eclipse.
    ///
    /// The shader is the other copy and
    /// `renderer::tests::the_shader_and_the_blocking_ball_agree` holds
    /// them together.
    pub fn reaches(&self, at: Vec3) -> f32 {
        let Some((middle, radius)) = self.blocked_by else {
            return 1.0;
        };

        if radius <= 0.0 {
            return 1.0;
        }

        let to_light = -self.direction.normalize_or_zero();
        let toward = middle - at;
        // how far along the ray the ball's middle lies. Behind the point is
        // a ball that is not in the way, whatever its size.
        let along = toward.dot(to_light);

        if along <= 0.0 {
            return 1.0;
        }

        // and how far off the ray the middle stands, which is what decides
        // whether the ray goes through it
        let off = (toward.length_squared() - along * along).max(0.0).sqrt();
        let soft = radius * BLOCKED_SOFT;

        ((off - (radius - soft)) / (2.0 * soft)).clamp(0.0, 1.0)
    }

    /// Blinn-Phong: ambient, plus diffuse from the angle to the light, plus a
    /// highlight from the half vector between the light and the viewer.
    ///
    /// `normal` and `to_viewer` are unit vectors in world space, `base` is the
    /// surface color, and `shininess` is how tight the highlight is.
    pub fn shade(
        &self,
        normal: Vec3,
        to_viewer: Vec3,
        base: Vec3,
        shininess: f32,
        specular_strength: f32,
    ) -> Vec3 {
        let to_light = -self.direction.normalize_or_zero();
        let normal = normal.normalize_or_zero();
        let lambert = normal.dot(to_light).max(0.0);

        let light = self.color * self.intensity;
        let diffuse = light * lambert;

        // A shininess of nought or less is a surface with no highlight at
        // all, the same as `mesh.wgsl`. Spec 0012.
        let specular = if lambert > 0.0 && shininess > 0.0 {
            let half = (to_light + to_viewer.normalize_or_zero()).normalize_or_zero();
            light * specular_strength * normal.dot(half).max(0.0).powf(shininess.max(1.0))
        } else {
            Vec3::ZERO
        };

        base * (self.ambient + diffuse) + specular
    }
}

impl Default for Light {
    fn default() -> Self {
        Self::new()
    }
}

/// How many steps a ball of air is cut into along a ray. Spec 0122.
///
/// Sixteen, and the shader's `AIR_STEPS` is the same number. A density that
/// falls as a power of the height left has no closed form worth having, so
/// the ray is sampled rather than solved.
pub const AIR_STEPS: usize = 16;

/// Where a ray from the eye meets a ball, as the two distances along it.
///
/// `way` is a unit vector and the eye is the origin, per spec 0051. `None` is
/// a ray that misses. The near distance is negative when the eye is inside.
pub fn through_a_ball(way: Vec3, middle: Vec3, radius: f32) -> Option<(f32, f32)> {
    let along = middle.dot(way);
    let off = middle.length_squared() - along * along;
    let half = radius * radius - off;

    if half <= 0.0 {
        return None;
    }

    let reach = half.sqrt();

    Some((along - reach, along + reach))
}

/// The depth of air along a ray through a ball of it. Spec 0122.
///
/// The ray starts at the eye, which is the origin, and runs along `way`. The
/// air is the shell between `ground` and `ground + top` round `middle`, and
/// `thick` says how much air there is per metre at a height, given as the
/// share of `top` that height is. What comes back is the integral, so a cover
/// is `1 - (-depth).exp()`.
///
/// **The other copy is `the_air_along` in `mesh.wgsl`**, which reads the
/// thickness off a picture instead of a function and is otherwise this.
pub fn through_air(
    way: Vec3,
    middle: Vec3,
    ground: f32,
    top: f32,
    thick: impl Fn(f32) -> f32,
) -> f32 {
    through_air_between(way, middle, ground, top, ground + top, 0.0, thick)
}

/// The same, for a shell of air that is not the whole of it. Spec 0122.
///
/// `over` is the radius the shell's own surface stands at and `floor` is
/// where its column stops, as a share of `top` over the ground. A game
/// stacks these: the air over a cloud deck is one shell and the air under
/// it is another, so the deck gets the share of the column that is
/// actually in front of it rather than all of it.
pub fn through_air_between(
    way: Vec3,
    middle: Vec3,
    ground: f32,
    top: f32,
    over: f32,
    floor: f32,
    thick: impl Fn(f32) -> f32,
) -> f32 {
    if top <= 0.0 {
        return 0.0;
    }

    let under = ground + floor.clamp(0.0, 1.0) * top;

    let Some((enters, leaves)) = through_a_ball(way, middle, over) else {
        return 0.0;
    };

    if leaves <= enters {
        return 0.0;
    }

    // from the eye or from where the air begins, whichever is further along,
    // so that standing inside it the column starts at your own feet
    let from = enters.max(0.0);
    let mut to = leaves;

    // and cut at the floor, which the air cannot be seen through
    if let Some((lands, out)) = through_a_ball(way, middle, under) {
        if out > lands && lands > from {
            to = to.min(lands);
        }
    }

    if to <= from {
        return 0.0;
    }

    let step = (to - from) / AIR_STEPS as f32;
    let mut deep = 0.0;

    for n in 0..AIR_STEPS {
        let at = way * (from + step * (n as f32 + 0.5));
        let up = ((at - middle).length() - ground) / top;

        deep += thick(up.clamp(0.0, 1.0)) * step;
    }

    deep
}

/// How much of the air between the eye and a surface covers it. Spec 0140.
///
/// **The whole of the column in one term, where [`through_air`] walks it.**
/// A shell's column runs from the shell out to wherever the air ends, and
/// how thick the air is changes a lot along it, so that one is marched. This
/// one runs from the eye to a surface, which on any world whose air is deep
/// against what you can see of its ground is a column at one thickness: the
/// sum of it is then `1 - exp(-d * a_metre)` exactly, and the shader spends
/// one `exp` a fragment instead of sixteen texture reads.
///
/// Where that stops being true is a ray that climbs a real share of the
/// air's own height. `the_air_about_you_is_the_column_you_walk` holds where
/// the two part.
///
/// **The other copy is `through_the_air_about_you` in `mesh.wgsl`.**
pub fn air_covers(how_far: f32, a_metre: f32) -> f32 {
    if how_far <= 0.0 || a_metre <= 0.0 {
        return 0.0;
    }

    1.0 - (-how_far * a_metre).exp()
}

/// How many lamps fit in the block the shader reads. See spec 0020.
///
/// It was eight, which was never a number about hardware. A lamp is two vec4s,
/// so eight of them is 256 bytes of a block that a uniform binding has
/// kilobytes of room for, and the number came from the first scene that wanted
/// more than one light rather than from anything measured.
///
/// Sixty four, because a building is not a scene. The arcade alone has thirteen
/// sconces, thirteen lit marquees and a pendant over a sign, which is twenty
/// seven before anybody opens another room, and it was spending six of its eight
/// on one room's walls whether or not you were standing in it.
///
/// What a lamp costs is the loop in the shader, not the block it sits in, and
/// that loop now skips a lamp whose range does not reach the surface before it
/// does any work. The falloff is zero at the range rather than merely small, so
/// a lamp in another room contributes exactly nothing and is charged exactly
/// nothing for it.
///
/// **A hundred and twenty eight since 2026-11-09**, because the thing spec
/// 0089 said would change the answer happened. That spec measured sixty four
/// against a hundred and twenty eight and found the pictures byte for byte the
/// same, and said plainly what would undo that: a view where the surplus is in
/// open sight rather than behind a wall. The arcade's ceiling became lit
/// panels, which is a room's worth of lamps in front of you rather than
/// through a wall, and four views of eleven then differed past the share the
/// picture tests call a difference, the worst by 3.3%. See spec 0089's own
/// second measurement for what it costs, which is about a fifth of a
/// millisecond in the one room.
pub const MAX_POINT_LIGHTS: usize = 128;

/// How many lamps may cast a shadow, out of the [`MAX_POINT_LIGHTS`] that may
/// light. Each one is six passes over the scene, which is why it is two and not
/// eight. See spec 0022.
pub const MAX_SHADOWING_POINT_LIGHTS: usize = 2;

/// Which lamps out of a list cast, by their place in it, capped at
/// [`MAX_SHADOWING_POINT_LIGHTS`].
///
/// One rule in one place, because three things ask: the scene, the uniform the
/// shader reads, and the passes that fill the maps. Any two of them disagreeing
/// would light one lamp and shadow another.
pub fn casting_lamps(lamps: &[PointLight]) -> Vec<usize> {
    lamps
        .iter()
        .enumerate()
        .filter(|(_, light)| light.casts)
        .map(|(index, _)| index)
        .take(MAX_SHADOWING_POINT_LIGHTS)
        .collect()
}

/// A light with a place, and a distance past which it stops.
///
/// By default it casts no shadow, because a lamp shines every way at once and
/// covering that takes six passes over the scene. A lamp that wants one asks
/// with [`PointLight::casting`], and at most [`MAX_SHADOWING_POINT_LIGHTS`] of
/// them are granted.
#[derive(Debug, Copy, Clone)]
pub struct PointLight {
    pub position: Vec3,
    pub color: Vec3,
    pub intensity: f32,
    /// How far it reaches. Past this it contributes nothing at all.
    pub range: f32,
    /// Whether it asks for a shadow. Nothing about the light it gives depends
    /// on this; see spec 0022.
    pub casts: bool,
}

impl PointLight {
    pub fn new(position: Vec3, color: Vec3, intensity: f32, range: f32) -> Self {
        Self {
            position,
            color,
            intensity,
            range,
            casts: false,
        }
    }

    /// The same lamp, asking for a shadow.
    pub fn casting(mut self) -> Self {
        self.casts = true;
        self
    }

    /// How much of the light is left at `distance`: one where it sits, nothing
    /// at its range, and smooth between.
    ///
    /// Not inverse square. That never reaches zero, so every light would have
    /// to be weighed against every surface, and it goes to infinity where the
    /// light is, so anything touching a lamp turns white. The square here is
    /// what keeps the middle from reading as a flat disc. See spec 0020.
    pub fn falloff(&self, distance: f32) -> f32 {
        if self.range <= 0.0 {
            return 0.0;
        }

        let left = 1.0 - (distance / self.range).clamp(0.0, 1.0);

        left * left
    }

    /// What this light adds at a point on a surface. Diffuse and highlight, the
    /// same Blinn-Phong the sun uses, faded by distance. No ambient: the sun
    /// owns that, and eight lamps each adding their own would wash the scene
    /// out.
    ///
    /// `base` tints the diffuse and not the highlight, the same way
    /// [`Light::shade`] does it, because a highlight is the light reflected
    /// rather than the surface lit.
    ///
    /// Matches the loop in `mesh.wgsl`. Keep the two in step.
    pub fn shade(
        &self,
        at: Vec3,
        normal: Vec3,
        to_viewer: Vec3,
        base: Vec3,
        shininess: f32,
        specular_strength: f32,
    ) -> Vec3 {
        let offset = self.position - at;
        let distance = offset.length();
        let faded = self.falloff(distance);
        if faded <= 0.0 {
            return Vec3::ZERO;
        }

        let to_light = offset.normalize_or_zero();
        let normal = normal.normalize_or_zero();
        let lambert = normal.dot(to_light).max(0.0);
        if lambert <= 0.0 {
            return Vec3::ZERO;
        }

        let light = self.color * self.intensity * faded;
        let half = (to_light + to_viewer.normalize_or_zero()).normalize_or_zero();
        // A shininess of nought or less is a surface with no highlight at all,
        // the same as `mesh.wgsl`. Spec 0012.
        let specular = if shininess > 0.0 {
            light * specular_strength * normal.dot(half).max(0.0).powf(shininess.max(1.0))
        } else {
            Vec3::ZERO
        };

        base * light * lambert + specular
    }
}

/// How many spots fit. Far fewer than lamps, because each one costs a whole
/// pass over the scene to fill its shadow map. See spec 0021.
pub const MAX_SPOT_LIGHTS: usize = 4;

/// A lamp with a direction: a cone, which is the cheapest light that can be
/// moved and still cast a shadow. One direction is one projection is one depth
/// map, which is the machinery spec 0015 already built for the sun.
#[derive(Debug, Copy, Clone)]
pub struct SpotLight {
    pub position: Vec3,
    /// The way the cone points. Need not be normalized.
    pub direction: Vec3,
    pub color: Vec3,
    pub intensity: f32,
    pub range: f32,
    /// Filled to the brim inside this angle from the middle, in radians.
    pub inner: f32,
    /// Nothing at all outside this one.
    pub outer: f32,
}

impl SpotLight {
    /// The matrix that puts a world position on this spot's shadow map.
    ///
    /// Here rather than at each of the two places that wanted it: the
    /// uniform the shader reads, and the frustum spec 0057 culls that map
    /// against. Two accounts of one matrix would come apart the first time
    /// one of them learned about a straight down cone.
    pub fn view_projection(&self) -> Mat4 {
        let direction = self.direction.normalize_or_zero();
        // a cone pointing nowhere points down, because a view matrix built
        // on a zero direction is all NaN and a map full of NaN is a room
        // full of shadow
        let direction = if direction.length_squared() < 0.5 {
            Vec3::NEG_Y
        } else {
            direction
        };

        crate::shadow::spot_view_projection(
            self.position,
            direction,
            self.outer.max(self.inner),
            self.range.max(0.0),
        )
    }

    pub fn new(
        position: Vec3,
        direction: Vec3,
        color: Vec3,
        intensity: f32,
        range: f32,
        inner: f32,
        outer: f32,
    ) -> Self {
        Self {
            position,
            direction,
            color,
            intensity,
            range,
            inner,
            outer,
        }
    }

    /// The cosines the shader compares against, outer first. Kept together
    /// because the order matters and getting it backwards turns the cone inside
    /// out: a wider angle has the smaller cosine.
    ///
    /// An inner angle wider than the outer is not an error, it is just a spot
    /// with no soft edge, so the two are put back in order rather than refused.
    pub fn cone_cosines(&self) -> (f32, f32) {
        let outer = self.outer.cos();
        let inner = self.inner.cos();

        if inner < outer {
            (inner, outer)
        } else {
            (outer, inner)
        }
    }

    /// How much of the cone reaches a point, from its angle alone. One down the
    /// middle, nothing past the outer angle, and smooth between: a hard circle
    /// of light on a floor is what gives a cheap spot away.
    ///
    /// Matches `spot_cone` in `mesh.wgsl`. Keep the two in step.
    pub fn cone(&self, toward_surface: Vec3) -> f32 {
        let facing = self.direction.normalize_or_zero();
        let toward = toward_surface.normalize_or_zero();
        if facing == Vec3::ZERO || toward == Vec3::ZERO {
            return 0.0;
        }

        let (cos_outer, cos_inner) = self.cone_cosines();
        let cosine = facing.dot(toward);
        let width = cos_inner - cos_outer;
        if width <= 0.0 {
            // no soft edge to speak of, so it is in or it is out
            return if cosine >= cos_inner { 1.0 } else { 0.0 };
        }

        let along = ((cosine - cos_outer) / width).clamp(0.0, 1.0);

        // smooth at both ends rather than a straight ramp, so the edge does not
        // show a line where the falloff starts
        along * along * (3.0 - 2.0 * along)
    }

    /// The same distance falloff a lamp uses, per spec 0020. A spot is a lamp
    /// with a direction, not a different kind of thing.
    pub fn falloff(&self, distance: f32) -> f32 {
        PointLight::new(self.position, self.color, self.intensity, self.range).falloff(distance)
    }

    /// What this spot adds at a point on a surface.
    ///
    /// Matches the loop in `mesh.wgsl`. Keep the two in step.
    pub fn shade(
        &self,
        at: Vec3,
        normal: Vec3,
        to_viewer: Vec3,
        base: Vec3,
        shininess: f32,
        specular_strength: f32,
    ) -> Vec3 {
        let offset = self.position - at;
        let distance = offset.length();
        let faded = self.falloff(distance) * self.cone(-offset);
        if faded <= 0.0 {
            return Vec3::ZERO;
        }

        let to_light = offset.normalize_or_zero();
        let normal = normal.normalize_or_zero();
        let lambert = normal.dot(to_light).max(0.0);
        if lambert <= 0.0 {
            return Vec3::ZERO;
        }

        let light = self.color * self.intensity * faded;
        let half = (to_light + to_viewer.normalize_or_zero()).normalize_or_zero();
        // A shininess of nought or less is a surface with no highlight at all,
        // the same as `mesh.wgsl`. Spec 0012.
        let specular = if shininess > 0.0 {
            light * specular_strength * normal.dot(half).max(0.0).powf(shininess.max(1.0))
        } else {
            Vec3::ZERO
        };

        base * light * lambert + specular
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A spot two units up, pointing straight down, a 20 degree core inside a
    /// 35 degree cone.
    fn spot() -> SpotLight {
        SpotLight::new(
            Vec3::Y * 2.0,
            -Vec3::Y,
            Vec3::ONE,
            1.0,
            6.0,
            20f32.to_radians(),
            35f32.to_radians(),
        )
    }

    #[test]
    fn a_spot_is_full_strength_down_its_middle() {
        // straight down the axis, and anywhere inside the inner angle
        assert!((spot().cone(-Vec3::Y) - 1.0).abs() < 1e-6);

        let just_inside = glam::vec3(15f32.to_radians().tan(), -1.0, 0.0);
        assert!((spot().cone(just_inside) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn a_spot_stops_at_its_outer_angle() {
        let past = glam::vec3(40f32.to_radians().tan(), -1.0, 0.0);
        assert_eq!(spot().cone(past), 0.0);

        // and straight out the back is nothing, not a second cone
        assert_eq!(spot().cone(Vec3::Y), 0.0);
    }

    #[test]
    fn a_spot_edge_is_soft() {
        let spot = spot();
        let at = |degrees: f32| spot.cone(glam::vec3(degrees.to_radians().tan(), -1.0, 0.0));

        let mut last = 1.0;
        for step in 0..=30 {
            let degrees = 20.0 + step as f32 * 0.5;
            let now = at(degrees);

            assert!(
                now <= last + 1e-6,
                "it brightened at {:.1} degrees",
                degrees
            );
            assert!((0.0..=1.0).contains(&now));
            last = now;
        }

        // partway across the soft edge it is neither on nor off, which is the
        // whole point of having one
        let middle = at(27.5);
        assert!(
            (0.05..0.95).contains(&middle),
            "the edge is a step, at {}",
            middle
        );
    }

    #[test]
    fn a_spot_with_its_angles_backwards_still_behaves() {
        let mut backwards = spot();
        std::mem::swap(&mut backwards.inner, &mut backwards.outer);

        // the wider of the two is still the outer one, so the cone does not
        // turn inside out
        assert!((backwards.cone(-Vec3::Y) - 1.0).abs() < 1e-6);
        assert_eq!(
            backwards.cone(glam::vec3(40f32.to_radians().tan(), -1.0, 0.0)),
            0.0
        );

        let (cos_outer, cos_inner) = backwards.cone_cosines();
        assert!(
            cos_outer <= cos_inner,
            "a wider angle has the smaller cosine"
        );
    }

    #[test]
    fn a_spot_fades_with_distance_like_a_lamp() {
        let spot = spot();
        let lamp = PointLight::new(spot.position, spot.color, spot.intensity, spot.range);

        for step in 0..=10 {
            let distance = spot.range * step as f32 / 10.0;
            assert!((spot.falloff(distance) - lamp.falloff(distance)).abs() < 1e-6);
        }
    }

    #[test]
    fn a_spot_does_not_light_the_back_of_a_surface() {
        let away = spot().shade(Vec3::ZERO, -Vec3::Y, -Vec3::Y, WHITE, 32.0, 1.0);
        assert_eq!(away, Vec3::ZERO);

        let toward = spot().shade(Vec3::ZERO, Vec3::Y, Vec3::Y, WHITE, 32.0, 1.0);
        assert!(toward.length() > 0.0, "the floor under it was dark");
    }

    #[test]
    fn a_spot_carries_its_color() {
        let mut green = spot();
        green.color = Vec3::new(0.0, 1.0, 0.0);
        let lit = green.shade(Vec3::ZERO, Vec3::Y, Vec3::Y, WHITE, 32.0, 1.0);

        assert!(lit.y > 0.0);
        assert!(
            lit.x.abs() < 1e-6 && lit.z.abs() < 1e-6,
            "green turned up {:?}",
            lit
        );
    }

    #[test]
    fn a_spot_aimed_nowhere_lights_nothing() {
        let mut broken = spot();
        broken.direction = Vec3::ZERO;

        assert_eq!(broken.cone(-Vec3::Y), 0.0);
        assert_eq!(
            broken.shade(Vec3::ZERO, Vec3::Y, Vec3::Y, WHITE, 32.0, 1.0),
            Vec3::ZERO
        );
    }

    const WHITE: Vec3 = Vec3::ONE;

    /// A lamp one unit above the origin, reaching four.
    fn lamp() -> PointLight {
        PointLight::new(Vec3::Y, Vec3::ONE, 1.0, 4.0)
    }

    #[test]
    fn a_point_light_is_full_strength_at_its_own_position() {
        assert!((lamp().falloff(0.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_point_light_stops_at_its_range() {
        let lamp = lamp();

        assert!(lamp.falloff(lamp.range).abs() < 1e-6);
        assert_eq!(lamp.falloff(lamp.range + 1.0), 0.0);
        assert_eq!(lamp.falloff(1_000.0), 0.0);
    }

    #[test]
    fn a_point_light_fades_the_whole_way() {
        let lamp = lamp();
        let mut last = f32::INFINITY;

        for step in 0..=40 {
            let distance = lamp.range * step as f32 / 40.0;
            let now = lamp.falloff(distance);

            assert!(now <= last + 1e-6, "it brightened at {:.2}", distance);
            assert!((0.0..=1.0).contains(&now));
            last = now;
        }
        // and it is a curve rather than a straight line, which is what stops
        // the lit patch reading as a flat disc
        assert!(lamp.falloff(lamp.range * 0.5) < 0.5 - 0.05);
    }

    #[test]
    fn a_light_with_no_range_lights_nothing() {
        let dead = PointLight::new(Vec3::ZERO, Vec3::ONE, 1.0, 0.0);

        assert_eq!(dead.falloff(0.0), 0.0);
        assert_eq!(
            dead.shade(Vec3::ZERO, Vec3::Y, Vec3::Y, WHITE, 32.0, 1.0),
            Vec3::ZERO
        );
    }

    #[test]
    fn a_point_light_does_not_light_the_back_of_a_surface() {
        // a floor at the origin facing down, with the lamp above it
        let away = lamp().shade(Vec3::ZERO, -Vec3::Y, -Vec3::Y, WHITE, 32.0, 1.0);

        assert_eq!(away, Vec3::ZERO);
        // and the same surface turned over is lit
        let toward = lamp().shade(Vec3::ZERO, Vec3::Y, Vec3::Y, WHITE, 32.0, 1.0);
        assert!(toward.length() > 0.0);
    }

    #[test]
    fn a_point_light_carries_its_color() {
        let red = PointLight::new(Vec3::Y, Vec3::new(1.0, 0.0, 0.0), 1.0, 4.0);
        let lit = red.shade(Vec3::ZERO, Vec3::Y, Vec3::Y, WHITE, 32.0, 1.0);

        assert!(lit.x > 0.0);
        assert!(lit.y.abs() < 1e-6, "red light turned up green");
        assert!(lit.z.abs() < 1e-6, "red light turned up blue");

        // and twice the intensity is brighter
        let brighter = PointLight::new(Vec3::Y, Vec3::new(1.0, 0.0, 0.0), 2.0, 4.0);
        assert!(
            brighter
                .shade(Vec3::ZERO, Vec3::Y, Vec3::Y, WHITE, 32.0, 1.0)
                .x
                > lit.x
        );
    }

    #[test]
    fn point_lights_add_together() {
        let red = PointLight::new(Vec3::Y, Vec3::new(1.0, 0.0, 0.0), 1.0, 4.0);
        let blue = PointLight::new(Vec3::Y, Vec3::new(0.0, 0.0, 1.0), 1.0, 4.0);

        let both = red.shade(Vec3::ZERO, Vec3::Y, Vec3::Y, WHITE, 32.0, 1.0)
            + blue.shade(Vec3::ZERO, Vec3::Y, Vec3::Y, WHITE, 32.0, 1.0);

        assert!(both.x > 0.0 && both.z > 0.0, "one of them won outright");
    }

    #[test]
    fn no_point_lights_is_the_old_shading() {
        // nothing added is nothing changed, which is what keeps every game that
        // never asks for a lamp looking the way it looked
        let sun = Light::new();
        let none: &[PointLight] = &[];

        let from_sun = sun.shade(Vec3::Y, Vec3::Y, WHITE, 32.0, 1.0);
        let from_lamps = none.iter().fold(Vec3::ZERO, |total, lamp| {
            total + lamp.shade(Vec3::ZERO, Vec3::Y, Vec3::Y, WHITE, 32.0, 1.0)
        });

        assert_eq!(from_lamps, Vec3::ZERO);
        assert_eq!(from_sun + from_lamps, from_sun);
    }

    fn white() -> Vec3 {
        Vec3::ONE
    }

    #[test]
    fn facing_the_light_is_brighter() {
        let light = Light::new();
        let to_light = -light.direction;
        let away = light.direction;

        let lit = light.shade(to_light, to_light, white(), 32.0, 1.0);
        let dark = light.shade(away, to_light, white(), 32.0, 1.0);

        assert!(lit.x > dark.x, "lit {:?} dark {:?}", lit, dark);
    }

    #[test]
    fn the_dark_side_is_ambient() {
        let light = Light::new();
        // facing directly away, so no diffuse and no highlight
        let shaded = light.shade(light.direction, -light.direction, white(), 32.0, 1.0);

        assert!((shaded - light.ambient).length() < 1e-5, "{:?}", shaded);
    }

    #[test]
    fn intensity_scales_the_light() {
        let mut light = Light::new();
        let normal = -light.direction;

        let dim = light.shade(normal, normal, white(), 32.0, 1.0);
        light.intensity = 2.0;
        let bright = light.shade(normal, normal, white(), 32.0, 1.0);

        assert!(bright.x > dim.x);
        // ambient is not scaled by intensity, only the light itself
        light.intensity = 0.0;
        let unlit = light.shade(normal, normal, white(), 32.0, 1.0);
        assert!((unlit - light.ambient).length() < 1e-5, "{:?}", unlit);
    }

    #[test]
    fn the_default_light_is_overhead() {
        let light = Light::new();

        // it travels downward, which means it comes from above
        assert!(light.direction.y < 0.0);
        assert!((light.direction.length() - 1.0).abs() < 1e-5);
        assert_eq!(light.color, Vec3::ONE);
    }

    #[test]
    fn a_tighter_highlight_is_smaller() {
        let light = Light::new();
        let normal = -light.direction;

        let broad = light.shade(normal, Vec3::Y, white(), 4.0, 1.0);
        let tight = light.shade(normal, Vec3::Y, white(), 128.0, 1.0);

        // same diffuse, so any difference is the highlight
        assert!(broad.x >= tight.x);
    }

    /// The sun, a lamp and a spot all take a shininess of nought the way
    /// `mesh.wgsl` does: no highlight at all.
    ///
    /// The shader grew that on 2026-11-09 and these three did not, so for a
    /// day spec 0012 said one thing and half the engine did another. Nought
    /// clamped to a power of one here, which is the broadest highlight there
    /// is, so the surfaces asking for none were the ones furthest out. That
    /// is also why this compares nought against one rather than against
    /// something tighter: the two used to be the same number.
    #[test]
    fn nought_shininess_is_no_highlight_anywhere() {
        let normal = Vec3::Y;
        let to_viewer = Vec3::Y;

        let sun = Light::new();
        let lit = sun.shade(-sun.direction, to_viewer, white(), 1.0, 1.0);
        let matte = sun.shade(-sun.direction, to_viewer, white(), 0.0, 1.0);
        assert!(matte.x < lit.x, "the sun: {} against {}", matte.x, lit.x);

        let lamp = lamp();
        let lit = lamp.shade(Vec3::ZERO, normal, to_viewer, white(), 1.0, 1.0);
        let matte = lamp.shade(Vec3::ZERO, normal, to_viewer, white(), 0.0, 1.0);
        assert!(matte.x < lit.x, "a lamp: {} against {}", matte.x, lit.x);

        let spot = spot();
        let lit = spot.shade(Vec3::ZERO, normal, to_viewer, white(), 1.0, 1.0);
        let matte = spot.shade(Vec3::ZERO, normal, to_viewer, white(), 0.0, 1.0);
        assert!(matte.x < lit.x, "a spot: {} against {}", matte.x, lit.x);
    }

    /// Strength scales the highlight and leaves everything else alone, for
    /// the sun, a lamp and a spot alike. Spec 0012.
    ///
    /// **A strength of one is what this engine did before it had the term**,
    /// which is why no game's picture moved when it arrived. Half is half a
    /// highlight on the same surface, and nought is the same as no highlight
    /// at all, reached the other way.
    #[test]
    fn strength_scales_the_highlight() {
        let normal = Vec3::Y;
        let to_viewer = Vec3::Y;

        let sun = Light::new();
        let full = sun.shade(-sun.direction, to_viewer, white(), 32.0, 1.0);
        let half = sun.shade(-sun.direction, to_viewer, white(), 32.0, 0.5);
        let none = sun.shade(-sun.direction, to_viewer, white(), 32.0, 0.0);
        let matte = sun.shade(-sun.direction, to_viewer, white(), 0.0, 1.0);

        assert!(none.x < half.x && half.x < full.x, "the sun does not scale");
        assert!(
            (none.x - matte.x).abs() < 1e-6,
            "no strength is not the same surface as no highlight: {} against {}",
            none.x,
            matte.x
        );
        // the highlight is what moved and nothing else did
        assert!(
            (full.x - none.x - (full.x - half.x) * 2.0).abs() < 1e-5,
            "the sun's highlight does not scale linearly"
        );

        for (who, full, half) in [
            (
                "a lamp",
                lamp().shade(Vec3::ZERO, normal, to_viewer, white(), 32.0, 1.0),
                lamp().shade(Vec3::ZERO, normal, to_viewer, white(), 32.0, 0.5),
            ),
            (
                "a spot",
                spot().shade(Vec3::ZERO, normal, to_viewer, white(), 32.0, 1.0),
                spot().shade(Vec3::ZERO, normal, to_viewer, white(), 32.0, 0.5),
            ),
        ] {
            assert!(half.x < full.x, "{} does not scale", who);
        }
    }

    /// The caps, read out of the shaders rather than trusted to a comment.
    ///
    /// Three of these numbers are written twice, once in this file and once in
    /// the mesh shader. The Rust constant sizes the buffer, since the
    /// uniform's own array is `[GpuPointLight; MAX_POINT_LIGHTS]` in
    /// `renderer/mod.rs`, and the shader constant sizes the block the shader
    /// declares reading. Too small in the shader and the last lamps of a full
    /// block light nothing, with no complaint from anywhere; too large and the
    /// block no longer describes the buffer it is bound to.
    ///
    /// Found while measuring what a bigger `MAX_POINT_LIGHTS` would cost:
    /// raising it is an edit to two files, and nothing failed when only one of
    /// them was edited.
    #[test]
    fn the_shaders_hold_the_same_caps() {
        use crate::shaders::{says, MESH, SHADOW};

        assert_eq!(says::<usize>(MESH, "MAX_POINT_LIGHTS"), MAX_POINT_LIGHTS);
        assert_eq!(says::<usize>(MESH, "MAX_SPOT_LIGHTS"), MAX_SPOT_LIGHTS);
        assert_eq!(
            says::<usize>(MESH, "MAX_SHADOWING_POINT_LIGHTS"),
            MAX_SHADOWING_POINT_LIGHTS
        );

        // and the shadow pass fills the layers the mesh pass reads, so its own
        // spot count is the same number a third time
        assert_eq!(says::<usize>(SHADOW, "MAX_SPOT_LIGHTS"), MAX_SPOT_LIGHTS);
    }

    #[test]
    fn a_lamp_does_not_cast_unless_it_asks() {
        // five games and every example built before spec 0022 make lamps this
        // way, and none of them should start paying for six passes
        let plain = PointLight::new(Vec3::ZERO, Vec3::ONE, 1.0, 5.0);
        assert!(!plain.casts);

        assert!(plain.casting().casts);
    }

    #[test]
    fn casting_does_not_change_what_a_lamp_lights() {
        let plain = PointLight::new(Vec3::Y * 3.0, Vec3::new(1.0, 0.4, 0.2), 1.4, 9.0);
        let asking = plain.casting();

        let at = Vec3::new(1.0, 0.0, 0.5);
        let normal = Vec3::Y;
        let to_viewer = Vec3::new(0.0, 1.0, 1.0).normalize();

        assert_eq!(
            plain.shade(at, normal, to_viewer, Vec3::ONE, 32.0, 1.0),
            asking.shade(at, normal, to_viewer, Vec3::ONE, 32.0, 1.0),
            "asking for a shadow changed the light itself"
        );
        assert_eq!(plain.falloff(4.0), asking.falloff(4.0));
    }
    fn ball() -> Light {
        let mut light = Light::new();
        // straight down from overhead, so "toward the light" is +y
        light.direction = -Vec3::Y;
        light.blocked_by = Some((Vec3::ZERO, 100.0));

        light
    }

    /// Spec 0121: a light with no ball named lights exactly what it lit
    /// before.
    ///
    /// **Which is the whole of what keeps nine other games where they
    /// are.** Nothing asks for this, so nothing may pay for it.
    #[test]
    fn a_light_with_no_ball_is_the_light_it_was() {
        let plain = Light::new();

        assert_eq!(plain.blocked_by, None);

        for at in [Vec3::ZERO, Vec3::Y * 50.0, Vec3::X * 1000.0, -Vec3::Y * 7.0] {
            assert_eq!(
                plain.reaches(at),
                1.0,
                "a light with no ball dimmed at {}",
                at
            );
        }

        // and a ball with no size is no ball
        let mut none = Light::new();
        none.blocked_by = Some((Vec3::ZERO, 0.0));

        assert_eq!(none.reaches(Vec3::X * 3.0), 1.0);
    }

    /// Spec 0121: a point on the ball's own surface is lit when it faces
    /// the light and dark when it does not, which is night.
    #[test]
    fn the_ball_s_own_surface_is_its_own_night() {
        let light = ball();
        let (middle, radius) = light.blocked_by.expect("a ball");

        assert_eq!(
            light.reaches(middle + Vec3::Y * radius),
            1.0,
            "the top of the ball is in the dark at noon"
        );
        assert_eq!(
            light.reaches(middle - Vec3::Y * radius),
            0.0,
            "the bottom of the ball has the sun on it at midnight"
        );
        // and just past the terminator, which is the one place the
        // softening shows.
        //
        // **Past it and not on it.** On the edge exactly, the middle lies
        // sideways from the point and the ray toward the light grazes away
        // from the ball, so the band is on the night side alone. That is
        // the geometry rather than a choice: a point on the day side of the
        // silhouette has nothing ahead of it to meet.
        let side = light.reaches(middle + Vec3::new(1.0, -0.005, 0.0).normalize() * radius);

        assert!(
            side > 0.0 && side < 1.0,
            "the terminator is {} rather than partway between",
            side
        );
    }

    /// Spec 0121: a point over the ball keeps the light after the surface
    /// under it has lost it, by its own dip.
    ///
    /// **Which is why a tower catches the sun before the ground does**, and
    /// is the same dip `xanadu::world::dips_by` works out. Here the sun is
    /// on the horizon of the ball's own equator, so everything at the
    /// surface there is on the edge and everything over it is in the light.
    #[test]
    fn standing_higher_sees_the_light_longer() {
        let mut light = ball();
        // from the side, so the equator is the terminator
        light.direction = -Vec3::X;
        let (middle, radius) = light.blocked_by.expect("a ball");
        // a little round the back, where the ground has lost it. Round the
        // terminator and not straight down-sun: the shadow behind a ball is
        // a column that goes on for ever, so a point on that line is in it
        // however high it stands.
        let round = Vec3::new(-0.3f32, 1.0, 0.0).normalize();
        let under = middle + round * radius;

        assert_eq!(light.reaches(under), 0.0, "the ground still has the sun");

        let mut was = 0.0;

        for up in [1.0f32, 5.0, 20.0, 60.0] {
            let now = light.reaches(middle + round * (radius + up));

            assert!(
                now >= was,
                "{} up has {} of the light where lower had {}",
                up,
                now,
                was
            );

            was = now;
        }

        assert_eq!(was, 1.0, "sixty metres up is still in the ball's shadow");
    }

    /// Spec 0121: a point out past the ball loses the light only when the
    /// ball is between it and the light, which is an eclipse.
    #[test]
    fn a_body_out_past_the_ball_is_eclipsed() {
        let light = ball();
        let (middle, radius) = light.blocked_by.expect("a ball");
        let out = radius * 7.0;

        // under the ball with the light overhead: in its shadow
        assert_eq!(
            light.reaches(middle - Vec3::Y * out),
            0.0,
            "a body behind the ball is in the sun"
        );
        // over it: nothing in the way at all
        assert_eq!(
            light.reaches(middle + Vec3::Y * out),
            1.0,
            "a body between the ball and the light is eclipsed"
        );
        // and off to the side, clear of the shadow's own column
        assert_eq!(
            light.reaches(middle + Vec3::X * out - Vec3::Y * out),
            1.0,
            "a body beside the ball's shadow is in it"
        );
    }

    /// Spec 0122: the depth of air is nothing along a ray that misses the
    /// ball, least along one that goes straight down at the ground, and
    /// most along one that runs the long way round it.
    ///
    /// **A ray at the middle is the short one, which reads backwards until
    /// you draw it.** Straight down, the air is only as deep as the air is
    /// tall. A ray that grazes the ground comes in at a slant and is inside
    /// the shell for its whole chord.
    #[test]
    fn the_air_is_deepest_where_the_ray_is_longest() {
        // the eye at the origin, per spec 0051, and a world a thousand out
        let middle = Vec3::new(0.0, 0.0, -1000.0);
        let ground = 300.0;
        let top = 60.0;
        let air = |_: f32| 1.0;

        let missed = through_air(Vec3::X, middle, ground, top, air);
        assert_eq!(missed, 0.0, "a ray past the world found {} of air", missed);

        // straight at it, where the column is the air's own height
        let down = through_air(-Vec3::Z, middle, ground, top, air);
        assert!(
            (down - top).abs() < 0.5,
            "a ray at the middle found {} of air and not {}",
            down,
            top
        );

        // and just clear of the ground, where the chord of the shell is
        // twice `sqrt(360^2 - 301^2)`, about 395
        let off = (ground + 1.0) / 1000.0;
        let graze = Vec3::new(off, 0.0, -(1.0 - off * off).sqrt());
        let along = through_air(graze, middle, ground, top, air);

        assert!(
            along > down * 3.0,
            "a ray round the limb found {} of air against {} straight down",
            along,
            down
        );
    }

    /// Spec 0122: and it is the same depth whichever end of the ray it is
    /// measured from.
    ///
    /// **Which is the half a one ended integral can get wrong.** The column
    /// starts at the eye when the eye is inside the air and at the shell
    /// when it is outside, and those two have to meet in the middle.
    #[test]
    fn the_air_is_the_same_depth_either_way() {
        let middle = Vec3::new(0.0, 0.0, -1000.0);
        let ground = 300.0;
        let top = 60.0;
        let air = |up: f32| 0.001 * (1.0 - up);

        // a ray clean through the shell: past the ground at 300 and inside
        // the top at 360
        let off = 330.0 / 1000.0;
        let way = Vec3::new(off, 0.0, -(1.0 - off * off).sqrt());

        let one = through_air(way, middle, ground, top, air);
        assert!(one > 0.0, "the ray found no air to measure");

        // and the same ray from its far end, which is the eye moved to where
        // it leaves and turned round. Spec 0051 puts the eye at the origin,
        // so the world moves instead.
        let (_, leaves) = through_a_ball(way, middle, ground + top).expect("the ray is in the air");
        let other = through_air(-way, middle - way * leaves, ground, top, air);

        assert!(
            (one - other).abs() < one * 1e-3,
            "the same column measured {} one way and {} the other",
            one,
            other
        );
    }

    /// Spec 0140: where the one term stands in for the walked column, and
    /// where it stops standing in for it.
    ///
    /// **Two sided, because this is an approximation and not a fact.**
    /// [`air_covers`] holds the air at one thickness the whole way from the
    /// eye to a surface, and the thing that makes that true is the ray
    /// barely climbing against how deep the air is. A test that only held
    /// the near case would pass a column that had left the atmosphere.
    ///
    /// The march below is the third account on purpose: the shader's loop
    /// and `through_air_between` both walk a shell's column, which starts at
    /// a surface and runs away from the eye, and neither can be pointed at
    /// this one. What it walks is a straight ray from an eye at `h` over a
    /// ball of radius `r`, sampling the same `(1 - up)^2.5` the games draw
    /// their air by.
    ///
    /// Two worlds, both real: a ball 3,183 metres through, which is what
    /// `--radius` leaves alone, and one 213,451, which is the one a game
    /// flies over.
    #[test]
    fn the_air_about_you_is_the_column_you_walk() {
        /// How much air a ray from `h` over a ball of `r` actually crosses
        /// in `d`, where the air is `top` deep and `a_metre` thick at the
        /// ground.
        fn walked(r: f32, top: f32, a_metre: f32, h: f32, d: f32) -> f32 {
            let steps = 8192;
            let step = d / steps as f32;

            (0..steps)
                .map(|n| {
                    let along = step * (n as f32 + 0.5);
                    let up = ((along.hypot(r + h) - r) / top).clamp(0.0, 1.0);

                    a_metre * (1.0 - up).powf(2.5) * step
                })
                .sum()
        }

        /// And what [`air_covers`] says it crosses, which is the thickness
        /// at the eye all the way out.
        fn flat(top: f32, a_metre: f32, h: f32, d: f32) -> f32 {
            a_metre * (1.0 - (h / top).clamp(0.0, 1.0)).powf(2.5) * d
        }

        // **The near cases, where the ray climbs almost nothing.** Both are
        // the horizon of their own world: 99.3 metres from standing height
        // on the small one, which rises 1.55 metres over its 1,680 of air,
        // and 5,845 from 80 metres up on the big one, which rises 80 over
        // its 112,657. Each climbs under a thousandth of its own air.
        for (what, r, top, a_metre, h, d) in [
            (
                "standing on the small world",
                3183.1_f32,
                1680.0_f32,
                0.0023_f32,
                1.55_f32,
                99.3_f32,
            ),
            (
                "80 metres over the big one",
                213451.0,
                112_657.0,
                3.43e-5,
                80.0,
                5845.0,
            ),
        ] {
            let walked = walked(r, top, a_metre, h, d);
            let said = flat(top, a_metre, h, d);

            assert!(
                (said / walked - 1.0).abs() < 0.01,
                "{}: the one term says {:.5} of air where walking it crosses {:.5}, which is {:.1} per cent out",
                what,
                said,
                walked,
                (said / walked - 1.0) * 100.0
            );
        }

        // **And the far case, which is the one the near ones cannot see.**
        // Four hundred metres up over the small world, looking two
        // kilometres out: the ray starts a quarter of the way up that
        // world's air and ends past half, so the air it crosses is nothing
        // like the air at the eye.
        let walked = walked(3183.1, 1680.0, 0.0023, 400.0, 2000.0);
        let said = flat(1680.0, 0.0023, 400.0, 2000.0);

        assert!(
            said / walked > 1.25,
            "a ray climbing a third of its own air came out {:.1} per cent over, so the one term is still standing in for the column and this test is holding nothing",
            (said / walked - 1.0) * 100.0
        );
    }
}
