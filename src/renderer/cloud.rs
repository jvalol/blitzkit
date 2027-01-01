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

/// The field's turn [`APART`] was chosen against, which was the only
/// scale there was when it was picked.
pub const CHOSEN_AT: f32 = 1_100.0;

/// How many of the frame's pixels one marched pixel stands for. Spec 0164.
///
/// **Two, which is a quarter of the fragments.** The march is linear in
/// pixels and nothing it draws has detail at the scale of one: its stride
/// is `APART` and its field turns over `CHOSEN_AT`, both of them hundreds
/// of metres where a pixel at arm's length is a fraction of one.
pub const MARCH_BY: u32 = 2;

/// How near two distances have to stand before they are taken for one
/// surface: this much of the nearer, and at least [`A_METRE`].
pub const TOGETHER: f32 = 0.02;
pub const A_METRE: f32 = 1.0;

/// How big the march's own picture is for a frame this size.
///
/// Rounded up, so the picture covers the frame rather than stopping a
/// pixel short of it, and never smaller than one pixel, because a surface
/// of none cannot be made.
pub fn small_of(wide: u32, tall: u32) -> (u32, u32) {
    (
        wide.div_ceil(MARCH_BY).max(1),
        tall.div_ceil(MARCH_BY).max(1),
    )
}

/// Which of the four marched samples around a pixel to lay on it, given
/// how far each of them stopped and how far the pixel itself did.
///
/// `None` where all four stand together, which means blend them: that is
/// the ordinary case, over open ground or open sky, and it is what keeps a
/// cloud smooth rather than blocky. Where they disagree the pixel is at an
/// edge, and it takes the nearest one outright, because an average there
/// is a cloud laid over the thing standing in front of it.
///
/// A pixel nothing was drawn into stands at infinity rather than at
/// nought, which is the march's own convention and what keeps the sky from
/// being read as very distant ground.
pub fn laid_from(theirs: [f32; 4], mine: f32) -> Option<usize> {
    let together = (mine * TOGETHER).max(A_METRE);
    let furthest = theirs
        .iter()
        .fold(0.0_f32, |most, one| most.max((one - mine).abs()));

    if furthest <= together {
        return None;
    }

    let mut best = 0;

    for (n, one) in theirs.iter().enumerate() {
        if (one - mine).abs() < (theirs[best] - mine).abs() {
            best = n;
        }
    }

    Some(best)
}

/// How far apart two samples stand, for a field laid this wide.
///
/// **A share of the field's own turn and not a distance.** Nothing in a
/// field stretched three times wider has anything three times finer in
/// it, so walking it at the same stride is three times the march for the
/// same picture.
///
/// **A multiply by how much wider it is, and not a division into samples
/// a turn**, which is the same number and is not the same arithmetic: a
/// field still laid at [`CHOSEN_AT`] has to come back at exactly
/// [`APART`], and 1,100 over 45.83 is 24.000002. That is a step count one
/// out wherever a ray's length lands on a boundary, which moved a tenth
/// of the fair sky's pixels for nothing.
pub fn apart_for(across: f32) -> f32 {
    (APART * (across / CHOSEN_AT)).max(1.0)
}

/// The stride for a frame's clouds taken together, each given as how wide
/// its field is laid and how far it reaches.
///
/// **A cloud with a reach does not set the pace.** One ray has one
/// stride, and a cloud that holds only within its own disc is a local
/// thing standing in somebody else's sky: Valhalla's gold is laid at 520
/// metres a turn against the weather's 1,100, and letting it in had the
/// whole sky walked at half the stride it wanted from anywhere that cloud
/// was in frame. It is walked at the weather's stride, which is the one
/// it was walked at before any of this.
pub fn pace_of(clouds: &[(f32, f32)]) -> f32 {
    let finest = clouds
        .iter()
        .filter(|(_, reach)| *reach <= 0.0)
        .map(|(across, _)| *across)
        .fold(f32::INFINITY, f32::min);

    // and the old stride where a frame holds no weather at all, which is
    // where it has always been
    apart_for(if finest.is_finite() {
        finest
    } else {
        CHOSEN_AT
    })
}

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

    /// How many samples that length is worth, for a field laid this wide.
    pub fn steps_across(&self, across: f32) -> u32 {
        ((self.long() / apart_for(across)).ceil() as u32).clamp(FEWEST, MOST)
    }

    /// And at the scale [`APART`] was chosen against, which is what the
    /// march's own tests ask about.
    pub fn steps(&self) -> u32 {
        self.steps_across(CHOSEN_AT)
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

/// How much of its band a cloud stands in, a share of the way up it.
///
/// Nothing at the floor, up over `rises`, holding, and thinning out over
/// the last `thins`. Spec 0162: the two shares are the cloud's own, where
/// they were one profile written into the shader for every sky there is.
///
/// **Neither may be nought**, since the band divides by both. A cloud
/// asking for a hard edge gets the least share the march can tell apart
/// rather than the whole shell, which is what dividing by nought would
/// hand it.
pub fn banded(high: f32, rises: f32, thins: f32) -> f32 {
    if !(0.0..=1.0).contains(&high) {
        return 0.0;
    }

    let up = (high / rises.max(LEAST_BAND)).clamp(0.0, 1.0);
    let down = ((1.0 - high) / thins.max(LEAST_BAND)).clamp(0.0, 1.0);

    up * down
}

/// The least share of a band either end may be given.
///
/// A march of a few hundred steps cannot tell a thousandth of a shell
/// from nothing, and this is what a nought is read as.
pub const LEAST_BAND: f32 = 0.001;

/// What a sheet stands in, which is what every cloud stood in before spec
/// 0162 and what the engine's own example still asks for.
pub const SHEET_RISES: f32 = 0.18;
pub const SHEET_THINS: f32 = 0.42;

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

    /// Spec 0163: the stride is a share of the field's own turn, and at
    /// the scale the old flat number was chosen against it is that number.
    #[test]
    fn the_stride_at_the_old_scale_is_the_old_stride() {
        let was = apart_for(CHOSEN_AT);

        assert_eq!(
            was, APART,
            "the stride at the scale it was chosen against is not that stride"
        );
        assert!(
            (was - APART).abs() < 0.1,
            "the stride at the old scale is {} and not {}",
            was,
            APART
        );
    }

    /// Spec 0163, which is the whole point: a wider field is bigger cloud
    /// and not finer cloud.
    #[test]
    fn a_wider_field_is_walked_in_fewer_steps() {
        let walk = Walk {
            from: 0.0,
            to: 2_000.0,
        };
        let near = walk.steps_across(1_100.0);
        let wide = walk.steps_across(3_400.0);

        assert!(
            near > wide * 2,
            "a field three times wider took {} steps against {}",
            wide,
            near
        );
    }

    /// Spec 0163: and the count is still held between its two bounds.
    #[test]
    fn the_steps_are_still_bounded() {
        let hair = Walk { from: 0.0, to: 0.5 };
        let far = Walk {
            from: 0.0,
            to: 400_000.0,
        };

        assert_eq!(
            hair.steps_across(1_100.0),
            FEWEST,
            "a ray that barely meets the shell is walked fewer than the fewest"
        );
        assert_eq!(
            far.steps_across(1_100.0),
            MOST,
            "a ray the length of the world is not capped"
        );
        // and a field laid at nothing does not divide by it
        assert!(
            apart_for(0.0) >= 1.0,
            "a field of no width gives a stride of {}",
            apart_for(0.0)
        );
    }

    /// Spec 0164: the march's own picture is a quarter of the frame's
    /// fragments, rounded up so it covers the frame.
    #[test]
    fn a_small_march_is_a_quarter_of_the_frame() {
        assert_eq!(
            small_of(1200, 948),
            (600, 474),
            "an even frame halved badly"
        );
        // an odd frame rounds up, or the last row of pixels has nothing to
        // read
        assert_eq!(small_of(1201, 949), (601, 475), "an odd frame rounded down");
        assert_eq!(small_of(1, 1), (1, 1), "a frame one pixel across");
        assert_eq!(small_of(0, 0), (1, 1), "a frame of nothing made no surface");
    }

    /// Spec 0164: the march reads the frame's depth at its own scale, and
    /// the shader is told which that is.
    #[test]
    fn the_small_march_reads_the_frame_s_depth() {
        let small = crate::renderer::cloud_source(8, 2);
        let whole = crate::renderer::cloud_source(8, 1);

        assert!(
            small.contains("const MARCH_BY: i32 = 2;"),
            "a march at half size walks the depth one pixel for one"
        );
        assert!(
            whole.contains("const MARCH_BY: i32 = 1;"),
            "a march at the frame's own size steps the depth by more than one"
        );
        assert!(
            crate::renderer::laid_source(8, 2).contains("const MARCH_BY: i32 = 2;"),
            "the laying reads the march's picture at a different scale from the march"
        );
    }

    /// Spec 0164: at an edge the pixel takes the sample that stopped where
    /// it did, not an average of a cloud and the hill in front of it.
    #[test]
    fn the_nearest_sample_is_the_one_laid_down() {
        // a pixel on a hill 2,000 metres off, with three of its four
        // samples looking past the hill into open sky
        let sky = 1.0e9;

        assert_eq!(
            laid_from([sky, sky, 2_000.0, sky], 2_000.0),
            Some(2),
            "the pixel took a sample that stopped somewhere else"
        );
        // and the same pixel one step over, where the near sample is the
        // last of the four
        assert_eq!(
            laid_from([sky, sky, sky, 2_010.0], 2_000.0),
            Some(3),
            "the nearest of four was not the one chosen"
        );
    }

    /// Spec 0164: and in the ordinary case all four are blended, which is
    /// what keeps a cloud smooth rather than blocky.
    #[test]
    fn samples_at_one_distance_are_blended() {
        let sky = 1.0e9;

        assert_eq!(
            laid_from([sky, sky, sky, sky], sky),
            None,
            "open sky was laid down from one sample of four"
        );
        // a hillside at three kilometres, the four samples a metre or two
        // apart on it, which is one surface
        assert_eq!(
            laid_from([3_000.0, 3_002.0, 2_998.0, 3_001.0], 3_000.0),
            None,
            "one hillside was read as four things"
        );
        // and the same spread at three metres, which is not one surface
        assert_eq!(
            laid_from([3.0, 5.0, 1.0, 4.0], 3.0),
            Some(0),
            "two things a couple of metres apart were blended into each other"
        );
    }

    /// Spec 0164: a pixel nothing was drawn into stands at infinity, so no
    /// distance of ground is ever near enough the sky to be blended with
    /// it.
    #[test]
    fn nothing_drawn_stands_at_infinity() {
        let sky = 1.0e9;
        // the furthest the world goes is the horizon, and even that is
        // nowhere near where the sky stands
        let far = 20_000.0;

        assert_eq!(
            laid_from([sky, far, sky, sky], sky),
            Some(0),
            "distant ground was taken for sky"
        );
        assert_eq!(
            laid_from([sky, far, far, far], far),
            Some(1),
            "sky was taken for distant ground"
        );
    }

    /// Spec 0164: and the shader lays it down by the same numbers this
    /// module holds, since the two are one rule written twice.
    #[test]
    fn the_laying_shader_says_what_the_rule_says() {
        let shader = crate::renderer::CLOUD_LAID;

        assert!(
            shader.contains(&format!("const TOGETHER: f32 = {:?};", TOGETHER)),
            "the shader calls two distances the same surface at a different spread"
        );
        assert!(
            shader.contains(&format!("const A_METRE: f32 = {:?};", A_METRE)),
            "the shader's floor on that spread is not this module's"
        );
        assert!(
            shader.contains("1.0e9"),
            "the shader stands an undrawn pixel somewhere other than infinity"
        );
    }

    /// Spec 0163: several clouds at once are walked by the finest weather
    /// among them, and a cloud with a reach is not weather.
    #[test]
    fn the_finest_field_sets_the_stride() {
        // two skies at once, which cannot happen and says which way the
        // rule runs
        assert_eq!(
            pace_of(&[(3_400.0, 0.0), (1_100.0, 0.0)]),
            apart_for(1_100.0),
            "the wider of two skies set the stride"
        );
        // a storm with Valhalla's gold in it, which is the case that
        // asked for this: the gold's 520 is finer than the storm's field
        // and does not drag the march down to it
        assert_eq!(
            pace_of(&[(3_400.0, 0.0), (520.0, 300.0)]),
            apart_for(3_400.0),
            "a cloud with a reach set the pace of the whole sky"
        );
        // and nothing but local clouds leaves the stride where it has
        // always been
        assert_eq!(
            pace_of(&[(520.0, 300.0)]),
            APART,
            "a frame of local clouds moved the stride off its old number"
        );
        assert_eq!(pace_of(&[]), APART, "an empty frame moved the stride");
    }

    /// Spec 0162: the band is the cloud's own shape in its band of air.
    #[test]
    fn a_band_is_nothing_at_its_own_edges() {
        let (rises, thins) = (SHEET_RISES, SHEET_THINS);

        assert_eq!(
            banded(0.0, rises, thins),
            0.0,
            "there is cloud at the floor"
        );
        assert_eq!(
            banded(1.0, rises, thins),
            0.0,
            "there is cloud at the ceiling"
        );
        assert_eq!(
            banded(0.4, rises, thins),
            1.0,
            "the middle of a sheet is not the whole of it"
        );
        // and nothing outside the shell at all
        assert_eq!(banded(-0.2, rises, thins), 0.0, "cloud under the floor");
        assert_eq!(banded(1.4, rises, thins), 0.0, "cloud over the ceiling");
    }

    /// Spec 0162, which is the whole point of the two numbers: the same
    /// height in the same shell is a thunderhead's weight and a sheet's
    /// thin top.
    #[test]
    fn a_tall_profile_holds_where_a_sheet_thins() {
        const HIGH: f32 = 0.8;

        let sheet = banded(HIGH, SHEET_RISES, SHEET_THINS);
        let tower = banded(HIGH, 0.05, 0.18);

        assert!(
            sheet < 0.5,
            "a sheet has not thinned by four fifths up: {}",
            sheet
        );
        assert!(
            tower > 0.9,
            "a thunderhead has thinned by four fifths up: {}",
            tower
        );
        // and at its own base the thunderhead is the one standing up
        assert!(
            banded(0.1, 0.05, 0.18) > banded(0.1, SHEET_RISES, SHEET_THINS),
            "the flat base is not the steeper of the two"
        );
    }

    /// Spec 0162: and nought is read as the least there is rather than
    /// dividing by it.
    #[test]
    fn a_profile_of_nothing_is_read_as_the_least_there_is() {
        let hard = banded(0.5, 0.0, 0.0);

        assert!(
            hard.is_finite(),
            "a band of nothing came back as {:?}",
            hard
        );
        assert_eq!(hard, 1.0, "a hard edged band is not full in the middle");
        assert_eq!(
            banded(0.0, 0.0, 0.0),
            0.0,
            "a hard edged band still has cloud at its floor"
        );
    }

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

        // **Both written off `MOST_CLOUDS` rather than off a 4.** A
        // shader cannot read a constant out of Rust, so the number is
        // said twice on purpose; this is the test that the two copies
        // agree, and it cannot be that while it holds a third copy of
        // its own. It held one, and raising the cap on 2027-01-01 was
        // a one line change that failed here with the shader already
        // right.
        let most = crate::renderer::scene::MOST_CLOUDS;

        assert!(
            body.contains(&format!("clouds: array<CloudOne, {}>", most)),
            "the walk carries an array of some other size than the scene's {} clouds",
            most
        );
        assert!(
            body.contains(&format!("const CLOUDS: i32 = {};", most)),
            "the shader's own count is not the scene's {}",
            most
        );
        assert!(
            body.contains(&format!("const FADES_OVER: f32 = {};", FADES_OVER)),
            "the shader fades a disc at a different place from this module"
        );

        for which in [
            crate::renderer::cloud_source(8, MARCH_BY).to_string(),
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
        let pass = crate::renderer::cloud_source(8, MARCH_BY);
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
