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

/// Where a ray enters and leaves every shell of a frame at once.
///
/// Spec 0157's union: the march runs from the nearest shell any of them
/// offers to the farthest, because two marches are two sets of samples
/// down one ray, and two clouds that overlap composited apart are two
/// sheets rather than air sharing a space.
///
/// Gives nothing when the ray meets none of them.
pub fn walk_them(shells: &[(Vec3, f32, f32)], from: Vec3, way: Vec3) -> Option<Walk> {
    shells
        .iter()
        .filter_map(|(at, floor, ceiling)| walk(from, way, *at, *floor, *ceiling))
        .reduce(|one, two| Walk {
            from: one.from.min(two.from),
            to: one.to.max(two.to),
        })
}

/// How far a bowl's band has climbed at a point, in metres. Spec 0157.
///
/// **With the square of the share, so the middle stays flat.** A floor
/// that climbs from the first metre is a cone, and what Valhalla stands on
/// is a yard with a lip round it. A `reach` or a `banks` of nought or less
/// is level, which is the weather.
///
/// `toward` is which way the axis runs from the shell's middle; it need not
/// be a unit vector.
pub fn banked(p: Vec3, at: Vec3, toward: Vec3, reach: f32, banks: f32) -> f32 {
    if reach <= 0.0 || banks <= 0.0 {
        return 0.0;
    }

    let axis = toward.normalize_or(Vec3::Y);
    let share = ((p - at).cross(axis).length() / reach).min(1.0);

    banks * share * share
}

/// How much of a cloud bounded to a disc stands at a point, as a share of
/// what the same point would hold if it reached everywhere. Spec 0157.
///
/// **The outer two thirds fade**, since a cut edge on cloud is a cut edge.
/// A `reach` of nought or less holds everywhere, which is the weather.
///
/// `toward` is which way the disc's axis runs from the shell's middle; it
/// need not be a unit vector.
pub fn held_at(p: Vec3, at: Vec3, toward: Vec3, reach: f32) -> f32 {
    if reach <= 0.0 {
        return 1.0;
    }

    let axis = toward.normalize_or(Vec3::Y);
    let out = (p - at).cross(axis).length();
    let fades = reach * FADES_OVER;

    match out <= fades {
        true => 1.0,
        false => (1.0 - (out - fades) / (reach - fades).max(1.0e-6)).clamp(0.0, 1.0),
    }
}

/// Where in its reach a disc starts to fade out.
///
/// **A third of the way, not four fifths.** Cloud feathers; a disc that
/// holds full density to within a fifth of its edge reads as a coin
/// however smooth that fifth is, which is what the first build of
/// Valhalla's gold looked like from the field. The billboards it replaces
/// rolled their reach flat, which puts more of them inward than outward
/// because the room out there is wider, and this is that in one number.
pub const FADES_OVER: f32 = 0.35;

/// Whether a cloud is its own light rather than the sun's. Spec 0157.
///
/// **Nought in `sunward` and not a flag of its own.** A cloud with no sun
/// in it has nowhere to march toward, so the question the renderer has to
/// answer and the question the game is asking are the same question, and
/// one of them is already written down.
pub fn its_own_light(sunward: Vec3) -> bool {
    sunward.length_squared() < 1.0e-6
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
    /// Spec 0157: one walk covers every shell of the frame, so a ray
    /// crossing two clouds takes one set of samples.
    #[test]
    fn one_walk_covers_every_shell() {
        let at = Vec3::ZERO;
        let from = Vec3::new(0.0, 0.0, 0.0);
        let way = Vec3::Y;

        let low = walk(from, way, at, 1000.0, 1400.0).expect("the low shell");
        let high = walk(from, way, at, 1800.0, 2200.0).expect("the high shell");
        let both =
            walk_them(&[(at, 1000.0, 1400.0), (at, 1800.0, 2200.0)], from, way).expect("both");

        assert_eq!(
            (both.from, both.to),
            (low.from.min(high.from), low.to.max(high.to)),
            "the walk does not run from the nearest shell to the farthest"
        );
        assert!(
            both.to > low.to,
            "the walk stopped at the near shell, so the far one is never \
             sampled at all"
        );

        // and nothing at all when the ray meets none of them
        assert!(
            walk_them(
                &[(at, 1000.0, 1400.0)],
                Vec3::new(0.0, 4000.0, 0.0),
                Vec3::Y
            )
            .is_none(),
            "a ray leaving the world was given something to walk"
        );
    }

    /// Spec 0157: a cloud that belongs to a place holds nothing away from
    /// it, so the weather is not gold wherever Valhalla's reach ends.
    #[test]
    fn a_disc_holds_nothing_outside_its_reach() {
        let at = Vec3::ZERO;
        let toward = Vec3::Y;
        let reach = 300.0;
        // a point a kilometre off the axis, at the same height
        let far = Vec3::new(1000.0, 600.0, 0.0);

        assert_eq!(
            held_at(far, at, toward, reach),
            0.0,
            "a disc held something a kilometre outside a three hundred \
             metre reach"
        );

        // and the edge fades rather than being cut
        let edge = Vec3::new(reach * 0.9, 600.0, 0.0);
        let held = held_at(edge, at, toward, reach);

        assert!(
            held > 0.0 && held < 1.0,
            "the edge of a disc is cut rather than faded: {}",
            held
        );
    }

    /// And the other half of it, so the test above is asking something.
    #[test]
    fn a_disc_holds_inside_its_reach() {
        let at = Vec3::ZERO;

        assert_eq!(
            held_at(Vec3::new(10.0, 600.0, 0.0), at, Vec3::Y, 300.0),
            1.0,
            "a point on a disc's own axis was not held"
        );

        // and a reach of nought is the weather, which is everywhere
        assert_eq!(
            held_at(Vec3::new(9000.0, 600.0, 0.0), at, Vec3::Y, 0.0),
            1.0,
            "a cloud reaching everywhere was bounded"
        );
    }

    /// Spec 0157: nought in `sunward` is how a cloud says it has no hour,
    /// so the march toward the sun is not walked at all.
    #[test]
    fn a_bowl_climbs_away_from_its_axis() {
        let at = Vec3::ZERO;
        let up = Vec3::Y;
        let rim = banked(Vec3::new(600.0, 0.0, 0.0), at, up, 600.0, 300.0);
        let half = banked(Vec3::new(300.0, 0.0, 0.0), at, up, 600.0, 300.0);

        assert!(
            (rim - 300.0).abs() < 0.01,
            "a bowl's floor should be its whole bank up at the rim, and was {}",
            rim
        );
        assert!(
            half < rim * 0.5,
            "halfway out a bowl should have climbed less than half its bank, and climbed {} of {}",
            half,
            rim
        );
        assert!(
            banked(Vec3::new(5_000.0, 0.0, 0.0), at, up, 600.0, 300.0) == 300.0,
            "past the rim a bowl should hold its bank rather than going on up"
        );
    }

    #[test]
    fn a_bowl_is_level_over_what_it_holds() {
        let at = Vec3::ZERO;
        let up = Vec3::Y;

        assert_eq!(
            banked(Vec3::new(0.0, 90.0, 0.0), at, up, 600.0, 300.0),
            0.0,
            "on its axis a bowl should be level, whatever the height"
        );
        assert_eq!(
            banked(Vec3::new(600.0, 0.0, 0.0), at, up, 600.0, 0.0),
            0.0,
            "a cloud told to bank nowhere should be level at its rim"
        );
        assert_eq!(
            banked(Vec3::new(600.0, 0.0, 0.0), at, up, 0.0, 300.0),
            0.0,
            "a cloud that reaches everywhere has no rim to bank at"
        );
    }

    #[test]
    fn a_cloud_with_no_sun_is_its_own_light() {
        assert!(
            its_own_light(Vec3::ZERO),
            "a cloud with no sun in it was given one"
        );
        assert!(
            !its_own_light(Vec3::Y),
            "a cloud with a sun in it was taken for a glow"
        );
    }

    /// Spec 0157: and both passes walk every one of them, not the first.
    #[test]
    fn both_passes_are_told_every_cloud() {
        let body = crate::renderer::CLOUD_BODY;

        assert!(
            body.contains("clouds: array<CloudOne, 4>"),
            "the walk does not carry a frame's clouds"
        );
        assert_eq!(
            crate::renderer::scene::MOST_CLOUDS,
            4,
            "the shader's array and the scene's cap have come apart"
        );
        assert!(
            body.contains("const CLOUDS: i32 = 4;"),
            "the shader's own count does not match its array"
        );
        assert!(
            body.contains(&format!("const FADES_OVER: f32 = {};", FADES_OVER)),
            "the shader fades a disc at a different place from this module"
        );

        for which in [
            crate::renderer::cloud_source(8).to_string(),
            crate::renderer::trace_source(),
        ] {
            assert!(
                which.contains("for (var n = 0; n < many; n = n + 1)"),
                "a pass walks one cloud rather than every one of them"
            );
        }
    }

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
