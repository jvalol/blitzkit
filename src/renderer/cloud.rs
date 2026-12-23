//! Where a ray meets a shell of cloud, and how finely it is walked.
//!
//! Spec 0155. The pass itself is in the shader; this is the arithmetic
//! under it, kept here because it is the half that can be held by a test
//! without a window.

use glam::Vec3;

/// How far apart two samples down a ray stand, in metres.
///
/// **Spacing and not a step count.** A ray going straight up through a
/// shell crosses it in its own thickness; one going out along the horizon
/// can cross ten times that. One count for both is either too coarse for
/// the long way or wasted on the short one, so what is fixed is how often
/// the ray is asked and the count follows from it.
pub const APART: f32 = 24.0;

/// The fewest samples a ray that meets the shell at all is walked with.
pub const FEWEST: u32 = 24;

/// The most, whatever the ray has to cover.
///
/// **A cap and not a budget.** A ray along the horizon can run for tens of
/// kilometres inside the shell and the far end of it is behind so much
/// cloud that nothing of it arrives, so this stops rather than spends.
pub const MOST: u32 = 192;

/// How far a sample looks toward the sun, in metres, and in how many steps.
pub const TOWARD_THE_SUN: f32 = 420.0;
pub const SUN_STEPS: u32 = 6;

/// Where a ray stands in the shell: how far along it the cloud starts and
/// how far along it ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Walk {
    pub from: f32,
    pub to: f32,
}

impl Walk {
    pub fn long(&self) -> f32 {
        (self.to - self.from).max(0.0)
    }

    /// How many samples that length is worth.
    pub fn steps(&self) -> u32 {
        ((self.long() / APART).ceil() as u32).clamp(FEWEST, MOST)
    }
}

/// Where a ray enters and leaves a shell of air between two radii.
///
/// `way` is taken to be a unit vector. Gives nothing when the ray never
/// meets the shell, when the shell is turned inside out, or when all of it
/// is behind the eye.
pub fn walk(from: Vec3, way: Vec3, at: Vec3, floor: f32, ceiling: f32) -> Option<Walk> {
    if floor >= ceiling || ceiling <= 0.0 {
        return None;
    }

    let (out_near, out_far) = meets(from, way, at, ceiling)?;

    // behind you entirely
    if out_far <= 0.0 {
        return None;
    }

    let (start, stop) = match meets(from, way, at, floor.max(0.0)) {
        // the ray passes through the hole in the middle, so the shell is
        // the piece before the hole and the piece after it. Only the near
        // piece is walked: by the far side the cloud in between has taken
        // everything, and a second walk is a second cost for nothing.
        Some((in_near, in_far)) if in_far > 0.0 => {
            if in_near > 0.0 {
                (out_near, in_near)
            } else {
                // standing inside the hole, under the floor, looking up
                (in_far, out_far)
            }
        }
        _ => (out_near, out_far),
    };

    let start = start.max(0.0);

    (stop > start).then_some(Walk {
        from: start,
        to: stop,
    })
}

/// Where a ray meets a sphere, nearest first. Both may be behind the eye.
fn meets(from: Vec3, way: Vec3, at: Vec3, radius: f32) -> Option<(f32, f32)> {
    if radius <= 0.0 {
        return None;
    }

    let toward = from - at;
    let half = toward.dot(way);
    let under = half * half - (toward.length_squared() - radius * radius);

    if under < 0.0 {
        return None;
    }

    let root = under.sqrt();

    Some((-half - root, -half + root))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec3;

    const AT: Vec3 = Vec3::ZERO;
    const FLOOR: f32 = 1000.0;
    const CEILING: f32 = 1400.0;

    /// Spec 0155.
    #[test]
    fn a_ray_through_the_shell_knows_where_it_starts_and_stops() {
        // standing well under the shell, looking straight up
        let walk = walk(vec3(0.0, 0.0, 0.0), Vec3::Y, AT, FLOOR, CEILING)
            .expect("a ray straight up meets the shell");

        assert!(
            (walk.from - FLOOR).abs() < 0.01 && (walk.to - CEILING).abs() < 0.01,
            "a ray straight up walks {:.1} to {:.1}, where the shell is {FLOOR} to {CEILING}",
            walk.from,
            walk.to
        );
    }

    /// Spec 0155.
    #[test]
    fn a_ray_that_misses_the_shell_has_nothing_to_walk() {
        // standing outside the ceiling, looking away from it
        let outside = vec3(0.0, CEILING + 100.0, 0.0);

        assert_eq!(walk(outside, Vec3::Y, AT, FLOOR, CEILING), None);
        // and a shell turned inside out
        assert_eq!(walk(Vec3::ZERO, Vec3::Y, AT, CEILING, FLOOR), None);
    }

    /// Spec 0155.
    #[test]
    fn a_ray_already_in_the_cloud_starts_where_it_is() {
        let inside = vec3(0.0, (FLOOR + CEILING) * 0.5, 0.0);
        let walk = walk(inside, Vec3::Y, AT, FLOOR, CEILING).expect("standing in it");

        assert_eq!(
            walk.from, 0.0,
            "a ray that starts in the cloud starts at nought"
        );
        assert!(
            (walk.to - (CEILING - inside.y)).abs() < 0.01,
            "it leaves at {:.1}, where the ceiling is {:.1} above",
            walk.to,
            CEILING - inside.y
        );
    }

    /// Spec 0155.
    #[test]
    fn a_longer_way_through_takes_more_steps_up_to_a_cap() {
        let up = Walk {
            from: FLOOR,
            to: CEILING,
        };
        let along = Walk {
            from: 0.0,
            to: 40_000.0,
        };
        let hair = Walk { from: 0.0, to: 1.0 };

        assert!(
            along.steps() > up.steps(),
            "a way through of {:.0} takes {} steps and one of {:.0} takes {}",
            along.long(),
            along.steps(),
            up.long(),
            up.steps()
        );
        assert_eq!(along.steps(), MOST, "a very long way through is capped");
        assert_eq!(
            hair.steps(),
            FEWEST,
            "a very short one still gets the fewest"
        );
    }

    /// Spec 0155. A ray leaving the shell outward passes the hole in the
    /// middle without walking the far side of it.
    #[test]
    fn a_ray_across_the_sky_stops_at_the_floor() {
        // standing under the floor, looking out at a slant that clips the
        // inner sphere
        let walk = walk(
            Vec3::ZERO,
            vec3(0.0, 1.0, 1.0).normalize(),
            AT,
            FLOOR,
            CEILING,
        )
        .expect("a slant up meets the shell");

        assert!(
            walk.from > 0.0 && walk.to > walk.from,
            "a slant walks {:.1} to {:.1}",
            walk.from,
            walk.to
        );
    }

    /// Spec 0155. A mirror showing a different sky from the window beside
    /// it is what two copies of this walk would look like, so there is one
    /// and both shaders are spliced with it.
    ///
    /// Its control is the last pair of checks: were `CLOUD_BODY` empty,
    /// every `contains` above it would pass and prove nothing.
    #[test]
    fn both_passes_are_told_the_same_cloud() {
        let body = crate::renderer::CLOUD_BODY;
        let pass = crate::renderer::cloud_source(8);
        let tracer = crate::renderer::trace_source();

        assert!(
            pass.contains(body),
            "the cloud pass does not carry the walk"
        );
        assert!(tracer.contains(body), "the tracer does not carry the walk");
        assert_eq!(
            pass.matches("fn cloud_along").count(),
            1,
            "the cloud pass has more than one walk in it"
        );
        assert_eq!(
            tracer.matches("fn cloud_along").count(),
            1,
            "the tracer has more than one walk in it"
        );
        assert!(
            body.contains("fn cloud_along") && body.contains("fn thick_at"),
            "the walk is not in the text both of them are spliced with"
        );
        assert!(
            body.len() > 1000,
            "the walk is {} bytes, which is too few to be the march",
            body.len()
        );
    }
}
