// Fire with a body rather than a surface. Spec 0166.
//
// A box is drawn round each fire and a ray walked through it. What each
// step of that walk gives off is Planck's law at the temperature there,
// read out of a table `renderer::flame` works out on the way up, so the
// colour on the screen is the function the tests hold rather than a
// second copy of it written in WGSL.
//
// The field itself is the half that cannot be tested without a window:
// where the gas is, how fast it is going and how broken up it is. All
// of it is laid on the same correlations, which are named where they
// are used.

struct Uniforms {
    view_projection: mat4x4<f32>,
    camera_position: vec4<f32>,
};

@group(0) @binding(0) var<uniform> uniforms: Uniforms;

// How many shades the fire's own colours are tabulated at, and the two
// temperatures that table runs between. Said once in `renderer::flame`
// and again here, because a shader cannot read a constant out of Rust.
const SHADES: i32 = 64;

struct Fire {
    // x the air's temperature, y the hottest a fire runs, z how bright a
    // metre of that hottest gas is on the screen, w spare
    how: vec4<f32>,
    shades: array<vec4<f32>, 64>,
};

@group(1) @binding(0) var<uniform> fire: Fire;

// Where McCaffrey's three regions meet, what the middle of the fire
// stands over the air in the first of them, and how much hotter than
// its own mean the hot part of a turbulent flame runs. `renderer::flame`
// again.
const BURNS_TO: f32 = 0.08;
const FLICKERS_TO: f32 = 0.20;
const HOTTEST: f32 = 787.5;
const PEAKS_AT: f32 = 1.9;

// and the march
const APART: f32 = 0.018;
const FEWEST: i32 = 16;
const MOST: i32 = 192;
// and how little may still get through before the rest of the march is
// a waste of a ray: `renderer::flame::reaches` is the other half of
// this, and says why a long fire is cut short rather than stretched
const SPENT: f32 = 0.003;
// how much of a ray a metre of fully sooty flame takes out
const SOOTY: f32 = 9.0;
// How many of its own widths apart the billows stand down a fire with a
// length, so a trench rolls over in cells rather than breathing all at
// once along sixteen metres. Cetegen and Ahmed give the frequency of
// that billow and say nothing about the spacing of it: this one is
// picked by eye.
const PUFF_CELL: f32 = 3.0;
// and how far down a fire with a length may fall where it is fed
// least, as a share of what it stands where it is fed most
const FED_LOW: f32 = 0.45;
// How far out to the wall of the box the field burns at its own
// strength before it is faded off, as a share of the way there
const FADES_AT: f32 = 0.84;
const TAU: f32 = 6.2831855;

struct Out {
    @builtin(position) clip: vec4<f32>,
    // where this corner of the box is, with the eye taken off
    @location(0) at: vec3<f32>,
    @location(1) @interpolate(flat) at_w: vec4<f32>,
    @location(2) @interpolate(flat) half: vec4<f32>,
    @location(3) @interpolate(flat) burn: vec4<f32>,
    @location(4) @interpolate(flat) wind: vec4<f32>,
    @location(5) @interpolate(flat) fuel: vec4<f32>,
    // the three the fire is drawn against: across, up, and ahead,
    // which is the cross of the two
    @location(6) @interpolate(flat) across: vec4<f32>,
    @location(7) @interpolate(flat) up: vec4<f32>,
};

// A corner of the box, as the twelve triangles of it rather than as a
// mesh, so a fire needs no vertex buffer and no mesh of the game's.
//
// Wound anticlockwise seen from outside, so the pass culls the back of
// the box and a fragment is its near face.
fn corner_of(n: u32) -> vec3<f32> {
    var out: vec3<f32>;
    var u: vec3<f32>;
    var v: vec3<f32>;

    switch n / 6u {
        case 0u: { out = vec3<f32>(1.0, 0.0, 0.0); u = vec3<f32>(0.0, 0.0, -1.0); v = vec3<f32>(0.0, 1.0, 0.0); }
        case 1u: { out = vec3<f32>(-1.0, 0.0, 0.0); u = vec3<f32>(0.0, 0.0, 1.0); v = vec3<f32>(0.0, 1.0, 0.0); }
        case 2u: { out = vec3<f32>(0.0, 1.0, 0.0); u = vec3<f32>(0.0, 0.0, 1.0); v = vec3<f32>(1.0, 0.0, 0.0); }
        case 3u: { out = vec3<f32>(0.0, -1.0, 0.0); u = vec3<f32>(1.0, 0.0, 0.0); v = vec3<f32>(0.0, 0.0, 1.0); }
        case 4u: { out = vec3<f32>(0.0, 0.0, 1.0); u = vec3<f32>(1.0, 0.0, 0.0); v = vec3<f32>(0.0, 1.0, 0.0); }
        default: { out = vec3<f32>(0.0, 0.0, -1.0); u = vec3<f32>(-1.0, 0.0, 0.0); v = vec3<f32>(0.0, 1.0, 0.0); }
    }

    switch n % 6u {
        case 0u: { return out - u - v; }
        case 1u: { return out + u - v; }
        case 2u: { return out + u + v; }
        case 3u: { return out - u - v; }
        case 4u: { return out + u + v; }
        default: { return out - u + v; }
    }
}

@vertex
fn vs_main(
    @builtin(vertex_index) corner: u32,
    @location(0) at: vec4<f32>,
    @location(1) half: vec4<f32>,
    @location(2) burn: vec4<f32>,
    @location(3) wind: vec4<f32>,
    @location(4) fuel: vec4<f32>,
    @location(5) across: vec4<f32>,
    @location(6) up: vec4<f32>,
) -> Out {
    let box = corner_of(corner);
    let ahead = cross(across.xyz, up.xyz);
    // the box stands on the fire's base rather than being centred on
    // it, and it stands along the fire's own up rather than the
    // world's, so a hearth round the curve of a globe burns out of its
    // own floor
    let stood = at.xyz
        + across.xyz * (box.x * half.x)
        + up.xyz * ((box.y + 1.0) * half.y)
        + ahead * (box.z * half.z);

    var out: Out;
    out.clip = uniforms.view_projection * vec4<f32>(stood, 1.0);
    out.at = stood;
    out.at_w = at;
    out.half = half;
    out.burn = burn;
    out.wind = wind;
    out.fuel = fuel;
    out.across = across;
    out.up = up;

    return out;
}

// Where a ray meets a box, nearest first. `renderer::flame::box_at`,
// which is where the test for it is.
fn box_at(eye: vec3<f32>, way: vec3<f32>, middle: vec3<f32>, half: vec3<f32>) -> vec2<f32> {
    let near = (middle - half - eye) / way;
    let far = (middle + half - eye) / way;
    let low = min(near, far);
    let high = max(near, far);

    return vec2<f32>(
        max(max(low.x, low.y), max(low.z, 0.0)),
        min(high.x, min(high.y, high.z)),
    );
}

// How far up the fire a height stands, in McCaffrey's own measure.
fn along(high: f32, two_fifths: f32) -> f32 {
    return max(high, 0.0) / two_fifths;
}

// How much hotter than the air the middle of the fire is at a height.
fn hot_at(high: f32, two_fifths: f32) -> f32 {
    let z = along(high, two_fifths);

    if z <= BURNS_TO {
        return HOTTEST;
    }
    if z <= FLICKERS_TO {
        return 63.0 / z;
    }

    return 21.6 * pow(z, -5.0 / 3.0);
}

// How long the gas takes to get to a height, in seconds:
// `renderer::flame::carried_to`, which is `rises_at` integrated and
// where the test for it is.
fn carried_to(high: f32, two_fifths: f32, a_fifth: f32) -> f32 {
    let q = a_fifth;
    let burns = BURNS_TO * two_fifths;
    let flickers = FLICKERS_TO * two_fifths;
    let z = max(high, 0.0);
    let to_burns = 2.0 * sqrt(burns) / 6.8;

    if z <= burns {
        return 2.0 * sqrt(z) / 6.8;
    }

    let to_flickers = to_burns + (flickers - burns) / (1.9 * q);

    if z <= flickers {
        return to_burns + (z - burns) / (1.9 * q);
    }

    let over = 0.75 * two_fifths / (1.1 * q);

    return to_flickers
        + over * (pow(z / two_fifths, 4.0 / 3.0) - pow(FLICKERS_TO, 4.0 / 3.0));
}

// How wide the fire is at a height: what is burning is about as wide
// as its own base and the plume over it opens at one in five.
// `renderer::flame::wide_at`.
fn wide_at(high: f32, across: f32, tall: f32) -> f32 {
    let z = max(high, 0.0);

    if z <= tall {
        return across * (1.0 - 0.15 * z / tall);
    }

    return across * 0.85 + 0.4 * (z - tall);
}

// How far the field goes before it comes round again, in its own
// units.
//
// **Because the clock a fire is read against is not small.** The field
// is sampled where the gas that is here now started from, which is the
// clock less how long it took to get here, and a game that has been
// running twenty minutes hands this a number in the thousands. Wrapped
// into this, and with the hash periodic over it, the numbers stay
// small and nothing jumps where it comes round. See
// `renderer::flame::turns_in`, which picks the period so that a whole
// number of puffs and a whole turn of the field end together.
//
// The first build of this read the field at `height - speed * clock`
// instead, and drew a stack of horizontal bands: that term runs
// through hundreds of the field's own cells over half a metre of
// flame, so what was sampled was noise and not a pattern. Carrying it
// by the travel time instead puts four or five cells over a flame,
// which is a thing with a shape.
const ROUND: f32 = 512.0;

fn wrapped(p: vec3<f32>) -> vec3<f32> {
    return p - ROUND * floor(p / ROUND);
}

// **Bits rather than a sine.** The usual `fract(sin(dot(p, k)) * big)`
// costs a transcendental a corner, and a fire is three octaves of
// eight corners at every step of every ray.
//
// It did not move the pass: xanadu's chess room fire measures 0.80 ms
// either way, on an M5, in a frame of 4.8 ms of work. What is costing
// that is somewhere else in the march, and the number is written down
// here rather than a guess at where.
fn hash(p: vec3<f32>) -> f32 {
    let cell = vec3<u32>(vec3<i32>(wrapped(floor(p))));
    var h = cell.x * 73856093u ^ cell.y * 19349663u ^ cell.z * 83492791u;
    h = h ^ (h >> 13u);
    h = h * 1274126177u;
    h = h ^ (h >> 16u);

    return f32(h) * (1.0 / 4294967296.0);
}

// Value noise, which is what this wants: a fire has no straight edges
// in it and nothing here is close enough to see a lattice.
fn noise(p: vec3<f32>) -> f32 {
    let cell = floor(p);
    let into = fract(p);
    let s = into * into * (3.0 - 2.0 * into);

    let a = mix(hash(cell + vec3<f32>(0.0, 0.0, 0.0)), hash(cell + vec3<f32>(1.0, 0.0, 0.0)), s.x);
    let b = mix(hash(cell + vec3<f32>(0.0, 1.0, 0.0)), hash(cell + vec3<f32>(1.0, 1.0, 0.0)), s.x);
    let c = mix(hash(cell + vec3<f32>(0.0, 0.0, 1.0)), hash(cell + vec3<f32>(1.0, 0.0, 1.0)), s.x);
    let d = mix(hash(cell + vec3<f32>(0.0, 1.0, 1.0)), hash(cell + vec3<f32>(1.0, 1.0, 1.0)), s.x);

    return mix(mix(a, b, s.y), mix(c, d, s.y), s.z);
}

// Three octaves, which is as many as a thing this small shows.
fn broken(p: vec3<f32>) -> f32 {
    return 0.58 * noise(p)
        + 0.28 * noise(wrapped(p * 2.03 + 11.3))
        + 0.14 * noise(wrapped(p * 4.11 + 27.7));
}

// The colour of a temperature, out of the table `renderer::flame` laid.
fn shade_of(kelvin: f32) -> vec3<f32> {
    let share = clamp((kelvin - fire.how.x) / (fire.how.y - fire.how.x), 0.0, 1.0);
    let place = share * f32(SHADES - 1);
    let under = i32(floor(place));
    let over = min(under + 1, SHADES - 1);

    return mix(fire.shades[under].rgb, fire.shades[over].rgb, fract(place));
}

// How much fire there is at a place in it, from nought outside to one
// in the thick of it, and how hot that makes it.
fn burning(q: vec3<f32>, at: vec4<f32>, half: vec4<f32>, burn: vec4<f32>, wind: vec4<f32>, fuel: vec4<f32>, long: f32) -> f32 {
    let since = at.w;
    let scale = wind.w;
    // **How far out of the fire this is, measured from its line.** A
    // fire with no length has a line of no length, which is a point,
    // and this is the distance from its axis as it always was.
    let r = length(vec2<f32>(max(abs(q.x) - long, 0.0), q.z));
    // and how far along that line, for the things that travel down it
    let down = clamp(q.x, -long, long);
    let high = max(q.y, 0.0);

    // **A trench is not fed evenly down its length.** The root of a
    // flame is steady, which is what the small `torn` below says, and
    // over half a metre of hearth that is true. Over fifteen metres it
    // draws a bar of light: what is down there is fifteen hearths'
    // worth of root and they do not burn as one. This is where the
    // wood is, and it stands still, because it is the wood and not the
    // flame. What moves is everything else.
    //
    // One octave and read along the length alone, so it costs a fire
    // without a length nothing and a fire with one almost nothing.
    let fed = select(
        1.0,
        1.0 - FED_LOW * (1.0 - noise(vec3<f32>(down / (PUFF_CELL * max(half.w, 0.02)), 0.0, 0.0))),
        long > 0.0,
    );
    let tall = max(burn.w, 0.001) * fed;
    // **And narrower there as well as lower.** Scaling the height
    // alone left the bed of it one unbroken slab, because a fire is
    // its own width at the bottom whatever it stands: fifteen metres
    // of that is the amorphous thing that glows. Narrowed with it,
    // the poorly fed stretches are a low flame in the middle of the
    // trench with the coals showing either side, which is what the
    // gaps between the logs look like.
    let across = max(half.w, 0.001) * fed;

    // **When this gas left the base**, which is the clock less how long
    // it takes to get up here. Everything else is read against it.
    let took = carried_to(high, fuel.x, fuel.y);
    let left = since - took;

    // **The puff**, the ring of gas a fire sheds at its rim at Cetegen
    // and Ahmed's frequency. A height sees the ring that was shed when
    // the gas there left the base, so the billow travels up the flame
    // rather than the whole of it breathing at once.
    //
    // **Travelling down the length rather than standing on it.** The
    // whole of a sixteen metre trench breathing on one clock is a bar
    // that pulses, which is the fault the cones it replaced had in
    // another form.
    let puff = sin(TAU * (burn.z * left - down / (PUFF_CELL * max(half.w, 0.02))));

    // **The field, read where that parcel was.** Carried along by the
    // time it left rather than by a speed, so what is stretched by the
    // gas getting faster as it climbs is the pattern itself, and the
    // whole of it comes round cleanly when the clock does.
    //
    // Across, it opens out with the plume, because the gas spreads as
    // it rises and so does what is drawn on it.
    //
    // **Off the width and not the footprint.** The box of a fire with a
    // length is as long as the fire, and the field scaled to that is
    // stretched twenty times along a trench: one smear of flame from
    // end to end. Taking the length back off leaves the round part of
    // the box, which is what every fire's field was read against
    // before there were any long ones.
    //
    // **And opened out across the fire, not along it.** A plume
    // spreads as it rises, and dividing the place it is read at by
    // how far it has spread is what draws that. Along a fire with a
    // length there is nothing to spread: the trench is as long at the
    // top of the flame as at the bottom. Dividing there instead rakes
    // the whole pattern out from the middle as it climbs, by more the
    // further out it is, which at seven metres from the middle is a
    // flame whose tongues lie over almost flat. Jake, on the second
    // clip: the tops of the flames veer sharp right. So the along
    // part is carried straight up and only what is out past the end
    // of the line opens, which is the round cap and behaves as a
    // round fire's whole width does.
    let turn = 3.6 / max(half.x - long, 0.05);
    let opens = wide_at(high, across, tall) / max(across, 0.01);
    let out_along = sign(q.x) * max(abs(q.x) - long, 0.0);
    let carried = vec3<f32>(
        (down + out_along / opens) * turn,
        // half, so a tongue of flame is twice as long as it is wide.
        // A half of a whole turn is still a whole number of the
        // field's own cells, so this costs nothing at the wrap.
        left * scale * 0.5,
        q.z * turn / opens,
    ) - wind.xyz * since * turn;
    let broke = broken(carried) - 0.5;

    // **How broken up it is grows with height**, because the root of a
    // flame is steady and the top of it is torn off.
    let torn = 0.55 + 1.5 * clamp(high / tall, 0.0, 1.4);

    // the plume's own width, breathing with the puff
    let wide = wide_at(high, across, tall) * 0.5 * (1.0 + 0.3 * puff);
    let edge = 1.0 - smoothstep(wide * 0.7, wide * 1.15, r);

    // and the tip, where the flame is there and gone: Heskestad's
    // height is where it is half the time, so it thins out through it
    // rather than stopping at it
    let tip = 1.0 - smoothstep(0.4, 1.3, (high / tall) - broke * torn * 0.7);

    // **Nothing may touch the wall of the box.** A box is how a fire
    // is drawn and not a thing anybody should see, and where the
    // field is still burning when it gets to the wall, the wall is
    // exactly what you see: a straight edge across the top of a
    // flame, and a wedge sliced off the corner of one. So it is faded
    // out over the last part of the way to each wall. A tongue that
    // wanted to go further is cut short, which nobody can tell, where
    // a straight line in a fire is the first thing anybody sees.
    //
    // The floor is not one of the walls: a fire stands on its base.
    // **A share of the round part of the box and not of the whole of
    // it.** Along a fire with a length the box is as long as the fire,
    // and a sixth of that is a metre and a quarter of dead trench at
    // each end: from the door of the hall the near three metres of it
    // were bare coals. The margin is the one a round fire gets, in
    // metres, wherever the wall happens to be.
    let margin = max(half.x - long, 0.05) * (1.0 - FADES_AT);
    let wall = min(
        1.0 - smoothstep(half.x - margin, half.x, abs(q.x)),
        min(
            1.0 - smoothstep(FADES_AT, 1.0, abs(q.z) / max(half.z, 1e-3)),
            1.0 - smoothstep(FADES_AT, 1.0, high / max(2.0 * half.y, 1e-3)),
        ),
    );

    return clamp(wall * edge * tip * (1.0 + broke * torn * 1.5) - 0.1, 0.0, 1.0);
}

@fragment
fn fs_main(in: Out) -> @location(0) vec4<f32> {
    let way = normalize(in.at);
    let ahead = cross(in.across.xyz, in.up.xyz);
    // **The whole march is in the fire's own three.** The eye and the
    // ray are turned into them once, here, and everything after this
    // reads y as up the flame whichever way the fire is standing in
    // the world. The three being square and a unit each, a length
    // along the ray is the same length in either, so the slab test and
    // the steps are unchanged by it.
    let back = -in.at_w.xyz;
    let eye = vec3<f32>(dot(back, in.across.xyz), dot(back, in.up.xyz), dot(back, ahead));
    let along = vec3<f32>(dot(way, in.across.xyz), dot(way, in.up.xyz), dot(way, ahead));
    let middle = vec3<f32>(0.0, in.half.y, 0.0);
    let half = vec3<f32>(in.half.x, in.half.y, in.half.z);
    let meet = box_at(eye, along, middle, half);

    if meet.y <= meet.x {
        discard;
    }

    // as far as the box goes or as far as the steps reach, whichever
    // comes first: see `renderer::flame::reaches`
    let deep = min(meet.y - meet.x, f32(MOST) * APART);
    let steps = clamp(i32(ceil(deep / APART)), FEWEST, MOST);
    let step = deep / f32(steps);

    var colour = vec3<f32>(0.0);
    var through = 1.0;

    for (var n = 0; n < steps; n = n + 1) {
        if through < SPENT {
            break;
        }

        let q = eye + along * (meet.x + (f32(n) + 0.5) * step);
        let fuel = burning(q, in.at_w, in.half, in.burn, in.wind, in.fuel, in.across.w);

        if fuel > 0.002 {
            // **How much gas is here and how hot it is are two
            // questions.** What the eye gets off a black body climbs
            // so steeply with temperature that scaling the one by the
            // other puts the whole fire out: a place with half the gas
            // in it is half as thick, not a thousand kelvin cooler. So
            // the flame runs at its own temperature wherever it is
            // burning at all, and only the fringe of it, where cold
            // air is being pulled in, is cooler and redder.
            let burning = smoothstep(0.0, 0.4, fuel);
            let kelvin = fire.how.x + hot_at(max(q.y, 0.0), in.fuel.x) * PEAKS_AT * burning;

            colour += through * shade_of(kelvin) * fuel * step * fire.how.z;
            through *= exp(-SOOTY * in.burn.y * fuel * step);
        }
    }

    // premultiplied, since what a fire does to what is behind it is to
    // add its own light and to take some of theirs out with its soot
    return vec4<f32>(colour, 1.0 - through);
}
