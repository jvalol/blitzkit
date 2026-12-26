//! What a fire is, in the numbers somebody measured off a real one.
//!
//! Spec 0166. The march is in the shader; this is the half of it that can
//! be held by a test without a window, and it is the half that decides
//! what the fire looks like. A game says how wide the fire is and how
//! much heat it gives, and everything the eye can measure comes out of
//! these functions.
//!
//! The correlations are named where they are used. They are all of the
//! same kind: somebody burnt a measured amount of fuel in a measured
//! dish and wrote down what happened, and the fit holds over the range
//! of fires a room has in it.

use glam::Vec3;

/// How many fires a frame may carry.
///
/// **Twenty, because a village is not a room.** This was eight, which
/// is more hearths than a room has, and xanadu's six cabins with the
/// cellar and the chess room came to exactly eight: one more hearth
/// anywhere and a cabin's fire would have gone out with nothing said.
/// A fire costs what its box covers on the screen rather than what it
/// costs to carry, and a hearth a street away covers almost nothing,
/// so the bound that matters is not this one.
pub const MOST_FLAMES: usize = 20;

/// The air a fire burns in, in kelvin.
pub const AMBIENT: f32 = 293.0;

/// Where McCaffrey's three regions meet, in metres per kilowatt to the
/// two fifths.
///
/// Under the first the flame is burning the whole time; between them it
/// is there and gone; over the second there is no flame at all and what
/// rises is hot air.
pub const BURNS_TO: f32 = 0.08;
pub const FLICKERS_TO: f32 = 0.20;

/// What the centreline stands above the air at the top of the burning
/// region, in kelvin. The other two regions are written to meet this.
pub const HOTTEST: f32 = 63.0 / BURNS_TO;

/// How much hotter than its own mean the hot part of a turbulent flame
/// runs.
///
/// **Because McCaffrey's numbers are a time average and a fire is not.**
/// A thermocouple on the centreline of a wood fire reads about 1080 K
/// where the flame is continuous; the flame itself is nearer 1700 at the
/// moment it is in front of the probe, because it is there about half
/// the time. The field's own turbulence is what carries a sample between
/// the two, and this is how far it may go.
pub const PEAKS_AT: f32 = 1.9;

/// What `D` is for a base that is not round: the round pan that needs
/// the same reach of air, which is four times the area of it over the
/// way round it.
///
/// **Because the `- 1.02 D` below is about how far air has to come.** A
/// pan burns lower the wider it is because the air the middle of it
/// needs has further to travel. A trench sixteen metres long and a yard
/// across is not a hard pan by that account: the air comes in over the
/// side of it wherever you stand along it, and how far it comes is the
/// width however long the trench is.
///
/// **Two conventions, and this is the second.** A pan that is not round
/// is stood in for by a circle of either the same area or the same
/// hydraulic diameter, and the two disagree about exactly this shape:
/// the first grows without bound with the length, so a trench made
/// longer at one power burns lower and lower, and the second holds at
/// twice the width. The paragraph above is the argument for this one.
/// It is a convention and not Heskestad's own word, who wrote the
/// correlation for round pans and said nothing about trenches.
///
/// A base with no length is a round pan already, and this hands its
/// width straight back.
pub fn pan_of(across: f32, long: f32) -> f32 {
    let (across, long) = (across.max(0.0), long.max(0.0));
    let area = across * long + std::f32::consts::PI * across * across * 0.25;
    let round = 2.0 * long + std::f32::consts::PI * across;

    match round > 1e-6 {
        true => 4.0 * area / round,
        false => 0.0,
    }
}

/// How tall a fire stands, in metres: Heskestad's correlation.
///
/// `L = 0.235 Q^(2/5) - 1.02 D`, for `Q` in kilowatts and `D` in metres.
/// The negative term is the fire's own width: a wide shallow pan burns
/// lower than a narrow one of the same power, because the air it needs
/// reaches the middle of it sooner. `D` is `pan_of`, so a fire with a
/// length is held to the same correlation as a round one.
///
/// Clamped at nought, which is what the correlation means when it goes
/// negative: a fire too wide for its power is a sheet of flame lying in
/// the pan with no plume to speak of.
pub fn tall_of(across: f32, long: f32, kilowatts: f32) -> f32 {
    (0.235 * kilowatts.max(0.0).powf(0.4) - 1.02 * pan_of(across, long)).max(0.0)
}

/// How often a fire puffs, in hertz: Cetegen and Ahmed's correlation.
///
/// `f = 1.5 / sqrt(D)`. A fire's billow is a buoyant instability at the
/// rim of it and nothing to do with how hard it burns, which is why this
/// takes no power: a candle flutters at about seven hertz and a metre of
/// bonfire rolls over at one and a half.
pub fn puffs_at(across: f32) -> f32 {
    1.5 / across.max(0.01).sqrt()
}

/// How far up the fire a height stands, in McCaffrey's own measure:
/// metres over kilowatts to the two fifths.
pub fn along(high: f32, kilowatts: f32) -> f32 {
    high.max(0.0) / kilowatts.max(0.001).powf(0.4)
}

/// How much hotter than the air around it the middle of a fire is at a
/// height, in kelvin: McCaffrey's three regions.
///
/// Flat through the part that is always burning, falling as `z^-1`
/// through the part where the flame is there and gone, and as `z^-5/3`
/// in the plume over it. The three meet: the constants are written so
/// that each region starts where the one under it left off, which is
/// what McCaffrey's own numbers do to within two per cent.
pub fn hot_at(high: f32, kilowatts: f32) -> f32 {
    let z = along(high, kilowatts);

    if z <= BURNS_TO {
        HOTTEST
    } else if z <= FLICKERS_TO {
        63.0 / z
    } else {
        21.6 * z.powf(-5.0 / 3.0)
    }
}

/// How fast the gas is going up at a height, in metres a second:
/// McCaffrey's velocity, over the same three regions.
///
/// It accelerates through the flame, holds through the flickering part,
/// and slows in the plume as the air it has pulled in is carried along
/// with it.
pub fn rises_at(high: f32, kilowatts: f32) -> f32 {
    let z = along(high, kilowatts);
    let q = kilowatts.max(0.001).powf(0.2);

    if z <= BURNS_TO {
        6.8 * high.max(0.0).sqrt()
    } else if z <= FLICKERS_TO {
        1.9 * q
    } else {
        1.1 * q * z.powf(-1.0 / 3.0)
    }
}

/// How long the gas takes to get to a height, in seconds.
///
/// **The travel time**, which is [`rises_at`] integrated: a parcel that
/// left the base at one moment is at the height this says it is. It is
/// what the field is read against, because a flame is not a pattern
/// sliding upward at one speed. It accelerates, and a pattern that is
/// stretched as it rises is the whole difference between fire and a
/// scrolling texture.
///
/// Closed form in each of McCaffrey's three regions, since each is a
/// power of the height and each integrates by hand.
pub fn carried_to(high: f32, kilowatts: f32) -> f32 {
    let kw = kilowatts.max(0.001);
    let q = kw.powf(0.2);
    let (burns, flickers) = (BURNS_TO * kw.powf(0.4), FLICKERS_TO * kw.powf(0.4));
    let high = high.max(0.0);

    // through the flame, where the gas is getting faster as the square
    // root of the height
    let flame = |z: f32| 2.0 * z.sqrt() / 6.8;

    if high <= burns {
        return flame(high);
    }

    // through the part where it is there and gone, where it holds one
    // speed
    let steady = |z: f32| flame(burns) + (z - burns) / (1.9 * q);

    if high <= flickers {
        return steady(high);
    }

    // and the plume over it, where it is slowing as the cube root
    let along = |z: f32| z / kw.powf(0.4);
    let over = (3.0 / 4.0) * (kw.powf(0.4) / (1.1 * q));

    steady(flickers) + over * (along(high).powf(4.0 / 3.0) - FLICKERS_TO.powf(4.0 / 3.0))
}

/// How long the field takes to come round again, in seconds, and how
/// many of its own units a second of travel is.
///
/// **Because a game's clock is not small and a float is not long.** The
/// field is read at a point the gas has been carried to, and after
/// twenty minutes of play that is tens of thousands of units out, where
/// a float has four thousandths of resolution and a fire is a stack of
/// horizontal bands. So the clock is wrapped, and the two numbers are
/// chosen together so that nothing jumps when it comes round: the
/// period is a whole number of puffs, and a period of travel is a whole
/// turn of the field.
pub const ROUND: f32 = 512.0;
pub const COMES_ROUND: f32 = 20.0;

pub fn turns_in(across: f32) -> (f32, f32) {
    let puffs = puffs_at(across);
    let period = (COMES_ROUND * puffs).round().max(1.0) / puffs;

    (period, ROUND / period)
}

/// A clock wrapped into that period.
pub fn wrapped(since: f32, period: f32) -> f32 {
    let period = period.max(1e-3);

    since - period * (since / period).floor()
}

/// How wide the fire is at a height, in metres.
///
/// **Two different things above and below the tip.** What is burning
/// is about as wide as what it is burning off, necking in a little as
/// it goes, because the gas is getting faster and there is no more of
/// it. It is the plume over the flame that opens out, at about one in
/// five, which is the entrainment angle every buoyant plume rises at
/// whatever is under it.
///
/// Written as one rule for both, this drew a fire as wide as it was
/// tall: half a metre of flame over a pan a foot across came out a
/// mushroom. The two are not one rule.
pub fn wide_at(high: f32, across: f32, tall: f32) -> f32 {
    let (across, high, tall) = (across.max(0.0), high.max(0.0), tall.max(1e-3));

    match high <= tall {
        true => across * (1.0 - 0.15 * high / tall),
        false => across * 0.85 + 0.4 * (high - tall),
    }
}

/// Squaring up a fire's own up: the three it is drawn against, as
/// across, up and ahead.
///
/// **The across is any across.** What a fire is made of has no
/// preferred way round the compass, so the only thing asked of this
/// one is that the three are a right-handed set and the middle one is
/// the game's up. A fire whose up is too short to point anywhere burns
/// the way every fire did before there was a globe to stand it on.
pub fn frame_of(up: Vec3, long: Vec3) -> (Vec3, Vec3, Vec3, f32) {
    let up = match up.length() > 1e-4 {
        true => up.normalize(),
        false => Vec3::Y,
    };
    // **The length with the up taken off it**, since a fire runs along
    // the ground and not up its own flame. A length handed over leaning
    // runs as far as its level part, and one standing straight up is no
    // length at all.
    let runs = long - up * long.dot(up);
    let across = match runs.length() > 1e-4 {
        true => runs.normalize(),
        // the world axis this fire leans on least, so the cross is a
        // long one however the fire is standing
        false => {
            let lean = match (up.x.abs(), up.y.abs(), up.z.abs()) {
                (x, y, z) if x <= y && x <= z => Vec3::X,
                (_, y, z) if y <= z => Vec3::Y,
                _ => Vec3::Z,
            };

            lean.cross(up).normalize()
        }
    };

    (across, up, across.cross(up), runs.length())
}

/// The box a fire is drawn in: half of it, in each of the three.
///
/// **Half in the y as well**, so the box's foot is the fire's base and
/// its head is twice this up. Written as the whole height once, the
/// box was two and a half flames tall: most of the march was spent in
/// air over the fire and the plume was reckoned half way up it.
///
/// A third again as tall as the flame, since the top of a fire is the
/// part that is there and gone and cutting it off at the tip is a
/// flame with a lid.
pub fn box_of(across: f32, long: f32, kilowatts: f32) -> Vec3 {
    let flame = tall_of(across, long, kilowatts);
    let tall = flame * 1.35 * 0.5;
    // and wider than the plume is at the top of the box, since the
    // field is torn sideways as well as carried up
    let wide = wide_at(tall * 2.0, across, flame).max(across) * 0.62;

    // and longer by whatever it runs, since the fire is drawn round a
    // line of that length and not round the middle of it
    Vec3::new(wide + long.max(0.0) * 0.5, tall, wide)
}

/// Where a ray meets a box standing at the origin, nearest first.
///
/// The slab test. `None` where it misses it, or where the whole of it is
/// behind the eye.
pub fn box_at(from: Vec3, way: Vec3, half: Vec3) -> Option<(f32, f32)> {
    let near = (-half - from) / way;
    let far = (half - from) / way;
    let low = near.min(far);
    let high = near.max(far);
    let into = low.x.max(low.y).max(low.z);
    let out = high.x.min(high.y).min(high.z);

    match out >= into.max(0.0) {
        true => Some((into.max(0.0), out)),
        false => None,
    }
}

/// How many steps a ray takes through a box that deep.
///
/// **A spacing and not a count**, the way the cloud march is: a ray
/// across the corner of a fire has three times the way to go of one
/// straight through the side, and one count for both is either coarse
/// where it matters or wasted where it does not.
pub const APART: f32 = 0.018;
pub const FEWEST: u32 = 16;
pub const MOST: u32 = 192;

pub fn steps_for(deep: f32) -> u32 {
    ((deep / APART).ceil() as u32).clamp(FEWEST, MOST)
}

/// And how far into a fire a ray is walked at all, which is as far as
/// those steps reach.
///
/// **Because a box can be longer than a fire can be seen through.** The
/// count above was a clamp on a spacing, so a box deeper than it
/// stretched the spacing to fit: a sixteen metre trench came out at a
/// step of 0.17, which is ten flames to a step, and what it drew was a
/// smooth bar with horizontal bands in it. Walking the first stretch of
/// it properly and stopping is the other way to spend the same steps,
/// and it is the right one here, because what is behind the stretch is
/// behind a metre of burning gas.
///
/// Three and a half metres, which walks the whole way across the
/// widest fire this engine draws, that being the ray a fire is looked
/// at by. — `tests::the_box_holds_the_flame`
///
/// A ray that goes further than this is one up the length of a long
/// fire, or through the corner of a very large round one, and what it
/// drops is what lies behind three and a half metres of burning gas.
/// With any soot at all that is nothing, and the march gives up before
/// it gets here anyway. A fire with no soot and a box deeper than this
/// would lose its back, and the answer then is more steps rather than
/// longer ones.
pub fn reaches() -> f32 {
    MOST as f32 * APART
}

/// What a black body at this temperature gives off at this wavelength,
/// in watts a square metre a metre of wavelength a steradian.
///
/// Planck's law, written out. The constants are the real ones, so the
/// number this returns is the real spectral radiance and Wien's
/// displacement law falls out of it rather than being put in.
pub fn planck(metres: f64, kelvin: f64) -> f64 {
    const H: f64 = 6.626_070_15e-34;
    const C: f64 = 2.997_924_58e8;
    const K: f64 = 1.380_649e-23;

    let top = 2.0 * H * C * C / metres.powi(5);
    let turn = (H * C / (metres * K * kelvin)).exp() - 1.0;

    top / turn
}

/// What the eye makes of one wavelength: the CIE 1931 colour matching
/// functions, by Wyman, Sloan and Shirley's multi-lobe fit.
///
/// Close enough to the tabulated curves for a fire, and a tenth of the
/// size of the table.
fn seen_at(nm: f32) -> Vec3 {
    fn lobe(x: f32, at: f32, low: f32, high: f32) -> f32 {
        let t = (x - at) * if x < at { low } else { high };

        (-0.5 * t * t).exp()
    }

    Vec3::new(
        1.056 * lobe(nm, 599.8, 0.0264, 0.0323) + 0.362 * lobe(nm, 442.0, 0.0624, 0.0374)
            - 0.065 * lobe(nm, 501.1, 0.0490, 0.0382),
        0.821 * lobe(nm, 568.8, 0.0213, 0.0247) + 0.286 * lobe(nm, 530.9, 0.0613, 0.0322),
        1.217 * lobe(nm, 437.0, 0.0845, 0.0278) + 0.681 * lobe(nm, 459.0, 0.0385, 0.0725),
    )
}

/// The colour of a black body at this temperature, as light rather than
/// as a tint: Planck through the eye's own curves, then into the red,
/// green and blue a screen has, and scaled by Stefan and Boltzmann's
/// fourth power against a fire's own hottest.
///
/// **So nothing in a fire's colour is a number anybody chose.** The red
/// at the top of a flame and the white at the root of it are a thousand
/// kelvin and nineteen hundred, and they look like that because that is
/// what those temperatures look like.
pub fn glow(kelvin: f32) -> Vec3 {
    let mut xyz = Vec3::ZERO;
    let mut nm = 380.0f32;

    while nm <= 780.0 {
        let watts = planck(nm as f64 * 1e-9, kelvin.max(1.0) as f64) as f32;

        xyz += seen_at(nm) * watts;
        nm += 5.0;
    }

    if xyz.y <= 0.0 {
        return Vec3::ZERO;
    }

    // to linear sRGB, and the negatives that are out of the gamut
    // clipped rather than scaled, since a fire sits well inside it
    let rgb = Vec3::new(
        3.2406 * xyz.x - 1.5372 * xyz.y - 0.4986 * xyz.z,
        -0.9689 * xyz.x + 1.8758 * xyz.y + 0.0415 * xyz.z,
        0.0557 * xyz.x - 0.2040 * xyz.y + 1.0570 * xyz.z,
    )
    .max(Vec3::ZERO)
        / xyz.y;

    // and how much of it there is, which is the light the eye gets out
    // of that same curve: `xyz.y` is Planck through the eye's own
    // brightness curve, so a fire's colour and its brightness are read
    // off one integral rather than one being a law and the other a
    // number. Against the hottest a wood fire runs, so the numbers a
    // game sees are about one.
    //
    // **Steeper than the fourth power, and that is right.** Stefan and
    // Boltzmann's law is the whole of what a body gives off and most of
    // what a fire gives off is heat nobody can see. The part the eye
    // gets is out on the short side of the peak, where Planck's curve
    // climbs with temperature far faster than the total does: between
    // 900 K and 1800 K the total goes up sixteen times and the light
    // goes up by hundreds.
    rgb * (lit_at(kelvin) / lit_at(HOTTEST_FIRE))
}

/// The hottest a wood fire's own turbulence carries it.
pub const HOTTEST_FIRE: f32 = AMBIENT + HOTTEST * PEAKS_AT;

/// What the eye gets out of a black body at this temperature: Planck
/// through the CIE brightness curve, over the band a screen can show.
pub fn lit_at(kelvin: f32) -> f32 {
    let mut out = 0.0;
    let mut nm = 380.0f32;

    while nm <= 780.0 {
        out += seen_at(nm).y * planck(nm as f64 * 1e-9, kelvin.max(1.0) as f64) as f32;
        nm += 5.0;
    }

    out
}

/// Everything a black body gives off at this temperature, over every
/// wavelength there is, by walking Planck's curve rather than by
/// Stefan and Boltzmann's constant.
///
/// Only the tests ask this, and what they ask it is whether the curve
/// they are walking really is Planck's: the integral of it has to come
/// out at `sigma T^4` and nothing in `planck` was written to make that
/// so.
pub fn all_of(kelvin: f64) -> f64 {
    let (from, to, steps) = (1e-7f64, 1e-3f64, 4000);
    let turn = (to / from).ln() / steps as f64;
    let mut out = 0.0;

    for step in 0..steps {
        let metres = from * (turn * (step as f64 + 0.5)).exp();

        // in log space, so the long tail costs no more than the peak
        out += planck(metres, kelvin) * metres * turn;
    }

    out
}

/// The colours a fire is drawn out of, from the air it burns in to the
/// hottest it runs, for the shader to read instead of integrating
/// Planck's law at every step of every ray.
///
/// **So what the screen shows is the function the tests hold.** The
/// shader looks this up and blends between two of them; the table
/// itself is [`glow`] at even temperatures, worked out once.
pub const SHADES: usize = 64;

pub fn table() -> Vec<[f32; 4]> {
    (0..SHADES)
        .map(|step| {
            let kelvin = shade_at(step as f32 / (SHADES - 1) as f32);
            let glow = glow(kelvin);

            [glow.x, glow.y, glow.z, 0.0]
        })
        .collect()
}

/// Which temperature a place in that table stands for, and the inverse
/// the shader does to find its place.
pub fn shade_at(share: f32) -> f32 {
    AMBIENT + (HOTTEST_FIRE - AMBIENT) * share.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spec 0166: a fire's height is Heskestad's correlation.
    ///
    /// Two fires anybody can picture, and the clamp at the bottom: a
    /// fire with no power has no plume, and the correlation says so by
    /// going negative rather than by stopping.
    #[test]
    fn a_fire_s_height_is_heskestad_s() {
        let waste_bin = tall_of(0.5, 0.0, 60.0);
        let hearth = tall_of(0.5, 0.0, 500.0);

        assert!(
            (waste_bin - 0.70).abs() < 0.03,
            "half a metre at 60 kW stands {:.2} and Heskestad says 0.70",
            waste_bin
        );
        assert!(
            (hearth - 2.31).abs() < 0.03,
            "half a metre at 500 kW stands {:.2} and Heskestad says 2.31",
            hearth
        );
        assert_eq!(
            tall_of(0.5, 0.0, 0.0),
            0.0,
            "a fire with no power has no height"
        );
        assert!(
            tall_of(2.0, 0.0, 60.0) < tall_of(0.5, 0.0, 60.0),
            "the same power in a wider pan should burn lower"
        );
    }

    /// Spec 0166: a base with no length is the round pan it already
    /// is, and a long one holds near its own width however far it
    /// runs.
    ///
    /// **The second half is the whole reason this function exists.**
    /// Put back as the circle of the same area instead, a trench's `D`
    /// climbs with its length without stopping, and a hall's fire made
    /// longer at one power burns lower and lower until it lies flat.
    #[test]
    fn a_long_base_is_as_wide_as_its_own_width() {
        for across in [0.04, 0.38, 0.7, 2.25] {
            assert!(
                (pan_of(across, 0.0) - across).abs() < 1e-6,
                "a round pan {:.2} across stands in for one {:.2} across",
                across,
                pan_of(across, 0.0)
            );

            let far = pan_of(across, 1000.0);

            assert!(
                far <= across * 2.0 + 1e-4 && far > across * 1.9,
                "a trench {:.2} across and a kilometre long stands in for a pan {:.2} across",
                across,
                far
            );

            // and it climbs the whole way there, so a longer trench is
            // never an easier one to burn
            let steps: Vec<f32> = [0.0, 0.5, 2.0, 8.0, 32.0]
                .iter()
                .map(|long| pan_of(across, *long))
                .collect();

            for pair in steps.windows(2) {
                assert!(
                    pair[1] > pair[0],
                    "a longer trench stood in for a narrower pan, {:.3} then {:.3}",
                    pair[0],
                    pair[1]
                );
            }
        }
    }

    /// Spec 0166: a wider fire puffs slower, by Cetegen and Ahmed.
    #[test]
    fn a_wider_fire_puffs_slower() {
        let candle = puffs_at(0.04);
        let hearth = puffs_at(0.5);
        let bonfire = puffs_at(2.25);

        assert!(
            (hearth - 2.12).abs() < 0.02,
            "half a metre puffs at {:.2} Hz and the correlation says 2.12",
            hearth
        );
        assert!(
            (bonfire - 1.0).abs() < 0.01,
            "two and a quarter metres puffs at {:.2} Hz and it should be 1.00",
            bonfire
        );
        assert!(
            candle > hearth && hearth > bonfire,
            "a candle at {:.2}, a hearth at {:.2} and a bonfire at {:.2} should be in \
             that order",
            candle,
            hearth,
            bonfire
        );
    }

    /// Spec 0166: the middle of a fire cools the way McCaffrey measured.
    ///
    /// Flat where it is burning, then falling, and the three regions
    /// meet rather than stepping. Nowhere does it climb.
    #[test]
    fn the_plume_cools_the_way_mccaffrey_measured() {
        let power = 500.0;
        let foot = hot_at(0.0, power);

        assert!(
            (foot - HOTTEST).abs() < 1e-3,
            "the root of the fire is {:.1} K over the air and should be {:.1}",
            foot,
            HOTTEST
        );

        let mut last = f32::INFINITY;

        for step in 0..400 {
            let high = step as f32 * 0.05;
            let hot = hot_at(high, power);

            assert!(
                hot <= last + 1e-3,
                "the plume is {:.1} K over the air at {:.2} and was {:.1} under it",
                hot,
                high,
                last
            );
            last = hot;
        }

        // where the regions meet, to within the two per cent McCaffrey's
        // own constants disagree by
        for join in [BURNS_TO, FLICKERS_TO] {
            let at = join * power.powf(0.4);
            let (under, over) = (hot_at(at - 1e-3, power), hot_at(at + 1e-3, power));

            assert!(
                (under - over).abs() / under < 0.02,
                "the regions step from {:.1} K to {:.2} K at {:.2} m",
                under,
                over,
                at
            );
        }
    }

    /// Spec 0166: the travel time is the velocity integrated.
    ///
    /// Checked against `rises_at` itself rather than against a number
    /// written down here: however long the gas takes to cross a
    /// centimetre, it has to be that centimetre over the speed it is
    /// going there.
    #[test]
    fn the_travel_time_is_the_speed_integrated() {
        for power in [0.08f32, 60.0, 500.0] {
            let mut last = 0.0;

            // and at the root it is the closed form, which is where the
            // midpoint cannot check it
            assert!(
                (carried_to(0.01, power) - 2.0 * 0.01f32.sqrt() / 6.8).abs() < 1e-5,
                "the gas took {:.5} s to reach a centimetre and McCaffrey says {:.5}",
                carried_to(0.01, power),
                2.0 * 0.01f32.sqrt() / 6.8
            );

            for step in 1..300 {
                let high = step as f32 * 0.01;
                let took = carried_to(high, power);
                let want = 0.01 / rises_at(high - 0.005, power);

                assert!(
                    took > last,
                    "the gas got to {:.2} m in {:.4} s and to the step under it in {:.4}",
                    high,
                    took,
                    last
                );
                // from a hand's width up, since right at the root the
                // speed goes as the square root of the height and the
                // midpoint this is checked against is no good there
                assert!(
                    high < 0.05 || ((took - last) - want).abs() / want < 0.03,
                    "it took {:.5} s to cross the centimetre at {:.2} m and it is going \
                     {:.2} m/s there, which is {:.5} s",
                    took - last,
                    high,
                    rises_at(high - 0.005, power),
                    want
                );
                last = took;
            }
        }
    }

    /// Spec 0166: the clock comes round without anything jumping.
    ///
    /// A whole number of puffs, so the billow is where it was, and a
    /// whole turn of the field, so the pattern is too.
    #[test]
    fn the_clock_comes_round_on_a_whole_turn() {
        for across in [0.04f32, 0.28, 0.5, 2.25] {
            let (period, scale) = turns_in(across);
            let puffs = period * puffs_at(across);

            assert!(
                (puffs - puffs.round()).abs() < 1e-3,
                "{:.2} m comes round after {:.3} puffs",
                across,
                puffs
            );
            assert!(
                (period * scale - ROUND).abs() < 1e-2,
                "{:.2} m carries the field {:.1} units before it comes round and it \
                 turns over every {:.1}",
                across,
                period * scale,
                ROUND
            );
            assert!(
                (period - COMES_ROUND).abs() < COMES_ROUND * 0.5,
                "{:.2} m comes round every {:.1} s, which is nowhere near {:.1}",
                across,
                period,
                COMES_ROUND
            );

            let far = wrapped(4_000.0, period);

            assert!(
                (0.0..period).contains(&far),
                "an hour of play wrapped to {:.3}, which is not inside {:.3}",
                far,
                period
            );
        }
    }

    /// Spec 0166: the colour is Planck's, which Wien's law proves.
    ///
    /// The wavelength the curve peaks at times the temperature is
    /// 2.898 mm K at every temperature, and nothing in `planck` was
    /// written to make that true.
    #[test]
    fn the_peak_is_where_wien_says() {
        for kelvin in [1000.0f64, 1800.0, 3000.0, 5800.0] {
            let mut best = (0.0f64, 0.0f64);
            let mut nm = 100.0f64;

            while nm <= 8000.0 {
                let watts = planck(nm * 1e-9, kelvin);

                if watts > best.1 {
                    best = (nm, watts);
                }
                nm += 0.5;
            }

            let wien = 2.897_771e-3 / kelvin * 1e9;

            assert!(
                (best.0 - wien).abs() / wien < 0.005,
                "at {kelvin} K the curve peaks at {:.0} nm and Wien says {wien:.0}",
                best.0
            );
        }
    }

    /// Spec 0166: everything a fire gives off is Stefan and Boltzmann's
    /// fourth power, and the light out of it climbs faster still.
    ///
    /// The first half is a check on Planck's curve itself: walked from
    /// a tenth of a micron to a millimetre, the area under it has to go
    /// up sixteen times when the temperature doubles, and nothing in
    /// `planck` was written to make that happen.
    ///
    /// The second half is why a fire's root is white and its tip is
    /// dull red. The eye only gets the short end of that curve, which
    /// is the end that climbs steeply, so twice as hot is far more than
    /// sixteen times as bright to look at.
    #[test]
    fn twice_as_hot_is_sixteen_times_as_bright() {
        for cool in [900.0f64, 1200.0, 1800.0] {
            let all = all_of(cool * 2.0) / all_of(cool);

            assert!(
                (all - 16.0).abs() / 16.0 < 0.01,
                "doubling {:.0} K multiplied everything it gives off by {:.2}, and Stefan \
                 and Boltzmann say 16",
                cool,
                all
            );
        }

        let seen = (lit_at(1800.0) / lit_at(900.0)) as f64;

        assert!(
            seen > 16.0,
            "doubling the temperature multiplied the light the eye gets by {:.1}, which \
             is not more than the sixteen the whole of it went up by",
            seen
        );
    }

    /// Spec 0166: a hotter fire is a yellower one, all the way up.
    #[test]
    fn hotter_is_yellower() {
        let mut last = 0.0;

        for step in 0..30 {
            let kelvin = 900.0 + step as f32 * 50.0;
            let colour = glow(kelvin);
            let yellow = colour.y / colour.x;

            assert!(
                yellow > last,
                "at {} K green is {:.3} of red, and it was {:.3} cooler",
                kelvin,
                yellow,
                last
            );
            assert!(
                colour.x >= colour.y && colour.y >= colour.z,
                "a fire at {} K came out {}, which is not a fire's colour",
                kelvin,
                colour
            );
            last = yellow;
        }
    }

    /// Spec 0166: the table the shader reads is the function the rest
    /// of these tests hold.
    ///
    /// Cold at the bottom, the hottest a fire runs at the top, never
    /// darker as it climbs, and no step in it dark enough to be a band
    /// you could see.
    #[test]
    fn the_table_is_the_same_fire() {
        let table = table();

        assert_eq!(table.len(), SHADES);
        assert_eq!(shade_at(0.0), AMBIENT, "the table starts at the air");
        assert!(
            (shade_at(1.0) - HOTTEST_FIRE).abs() < 1e-3,
            "the table stops at {:.0} K and a fire runs to {HOTTEST_FIRE:.0}",
            shade_at(1.0)
        );

        let first = table[0];
        assert!(
            first[0] < 1e-6 && first[1] < 1e-6,
            "air on its own is giving off light: {:?}",
            first
        );

        let mut last = -1.0;

        for (step, shade) in table.iter().enumerate() {
            let lit = shade[0] + shade[1] + shade[2];

            assert!(
                lit >= last,
                "the table goes dark at step {}, from {:e} to {:e}",
                step,
                last,
                lit
            );
            last = lit;
        }

        let top = table[SHADES - 1];
        let want = glow(HOTTEST_FIRE);

        assert!(
            (top[0] - want.x).abs() < 1e-4 && (top[1] - want.y).abs() < 1e-4,
            "the top of the table is {:?} and `glow` says {}",
            top,
            want
        );
    }

    /// Spec 0166: a fire's three are square, right-handed, and keep
    /// the up they were given.
    #[test]
    fn a_fire_s_own_three_are_square() {
        for up in [
            Vec3::Y,
            Vec3::X,
            -Vec3::Z,
            Vec3::new(0.3, -0.9, 0.2),
            Vec3::new(1.0, 1.0, 1.0),
            Vec3::ZERO,
        ] {
            let (across, stands, ahead, runs) = frame_of(up, Vec3::ZERO);

            assert_eq!(runs, 0.0, "a fire given no length ran somewhere");
            let named = match up.length() > 1e-4 {
                true => up.normalize(),
                false => Vec3::Y,
            };

            assert!(
                stands.distance(named) < 1e-5,
                "a fire told to stand along {:?} stands along {:?}",
                named,
                stands
            );

            for (a, b) in [(across, stands), (stands, ahead), (ahead, across)] {
                assert!(
                    a.dot(b).abs() < 1e-5,
                    "two of a fire's three are {:.4} off square",
                    a.dot(b)
                );
                assert!(
                    (a.length() - 1.0).abs() < 1e-5,
                    "one of a fire's three is {:.4} long",
                    a.length()
                );
            }

            assert!(
                across.cross(stands).distance(ahead) < 1e-5,
                "a fire's three are left-handed"
            );

            // **And a length is what the across is for**, where there
            // is one: the field, the box and the march all read it as
            // the fire's own x, so a trench that ran along any other
            // axis would be drawn across the hall.
            let along = named.cross(Vec3::new(0.21, 0.37, -0.63)).normalize() * 9.0;
            let (across, _, _, runs) = frame_of(up, along + named * 4.0);

            assert!(
                across.distance(along.normalize()) < 1e-4,
                "a fire told to run along {:?} runs along {:?}",
                along.normalize(),
                across
            );
            assert!(
                (runs - 9.0).abs() < 1e-3,
                "a fire nine metres long with four of lean runs {:.3}",
                runs
            );

            let (_, _, _, straight) = frame_of(up, named * 6.0);

            assert!(
                straight < 1e-4,
                "a length standing straight up the flame ran {:.3}",
                straight
            );
        }
    }

    /// Spec 0166: the march meets the box where the box is.
    #[test]
    fn a_ray_meets_the_box_where_it_meets_it() {
        let half = Vec3::new(0.4, 1.0, 0.4);

        let (into, out) = box_at(Vec3::new(0.0, 0.0, -3.0), Vec3::Z, half).expect("straight at it");
        assert!(
            (into - 2.6).abs() < 1e-4 && (out - 3.4).abs() < 1e-4,
            "a ray at the middle of it went in at {:.3} and out at {:.3}",
            into,
            out
        );

        assert!(
            box_at(Vec3::new(2.0, 0.0, -3.0), Vec3::Z, half).is_none(),
            "a ray two metres to the side of it should miss"
        );
        assert!(
            box_at(Vec3::new(0.0, 0.0, 3.0), Vec3::Z, half).is_none(),
            "a box wholly behind the eye should not be marched"
        );

        let (into, _) = box_at(Vec3::ZERO, Vec3::Y, half).expect("stood inside it");
        assert_eq!(into, 0.0, "from inside, the march starts at the eye");
    }

    /// Spec 0166: the box a fire is drawn in holds the fire.
    #[test]
    fn the_box_holds_the_flame() {
        for (across, long, power) in [
            (0.04, 0.0, 0.08),
            (0.5, 0.0, 60.0),
            (0.5, 0.0, 500.0),
            (2.25, 0.0, 3000.0),
            (0.7, 15.0, 300.0),
        ] {
            let half = box_of(across, long, power);
            let tall = tall_of(across, long, power);

            assert!(
                half.x * 2.0 >= long,
                "a fire {:.2} long is drawn in a box {:.2} long",
                long,
                half.x * 2.0
            );

            assert!(
                half.y * 2.0 >= tall,
                "a fire {:.2} tall is drawn in a box {:.2} tall",
                tall,
                half.y * 2.0
            );
            assert!(
                half.x * 2.0 - long >= wide_at(half.y * 2.0, across, tall),
                "a fire {:.2} across at the top of its box is in a box {:.2} across",
                wide_at(half.y * 2.0, across, tall),
                half.x * 2.0 - long
            );
            assert!(
                steps_for(half.length() * 2.0) >= FEWEST,
                "a fire that size is walked in too few steps"
            );
            assert!(
                (half.x * 2.0 - long).max(half.z * 2.0) <= reaches(),
                "a ray straight across this fire has {:.2} to go and the march reaches {:.2}",
                (half.x * 2.0 - long).max(half.z * 2.0),
                reaches()
            );
        }
    }
}
