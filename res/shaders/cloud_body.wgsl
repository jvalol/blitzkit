// Weather with a body rather than a surface. Spec 0155.
//
// **The walk itself, and nothing that says where it is bound into.** Both
// the pass of spec 0155 and the tracer of spec 0107 splice this in and
// declare `cloud`, `shape` and `how` themselves, so neither can be told a
// different cloud from the other.

struct Cloud {
    // clip space back to where the eye stands, per spec 0051, so a pixel
    // and a depth give a point and the eye itself is the origin
    back: mat4x4<f32>,
    // xyz where the eye is in the world, which only the field is read with,
    // w how much of the sky is cloud
    eye: vec4<f32>,
    // xyz the middle of the shell from the eye, w how far its floor stands
    // from that middle
    at: vec4<f32>,
    // xyz which way the sun lies, w how far its ceiling stands
    sun: vec4<f32>,
    // rgb what the cloud takes from the sun, w how far the shape is
    // stretched over the world
    sunlit: vec4<f32>,
    // rgb what it takes from the sky around it, w how much of a ray a
    // unit of the field takes
    ambient: vec4<f32>,
    // xyz where the shape has been carried to, w unused
    drift: vec4<f32>,
};

// How far apart two samples down a ray stand, and the bounds on how many
// of them there are. Said once in `renderer::cloud` and again here,
// because a shader cannot read a constant out of Rust.
const APART: f32 = 24.0;
const FEWEST: i32 = 24;
const MOST: i32 = 192;
// and the walk toward the sun
const TOWARD_THE_SUN: f32 = 420.0;
const SUN_STEPS: i32 = 6;


// Where a ray meets a sphere, nearest first. Both may be behind the eye.
// `found` is false when it meets it nowhere.
struct Meeting {
    found: bool,
    near: f32,
    far: f32,
};

fn shell_at(start: vec3<f32>, way: vec3<f32>, at: vec3<f32>, radius: f32) -> Meeting {
    var out: Meeting;
    out.found = false;
    out.near = 0.0;
    out.far = 0.0;

    if radius <= 0.0 {
        return out;
    }

    let toward = start - at;
    let half_way = dot(toward, way);
    let under = half_way * half_way - (dot(toward, toward) - radius * radius);

    if under < 0.0 {
        return out;
    }

    let root = sqrt(under);
    out.found = true;
    out.near = -half_way - root;
    out.far = -half_way + root;

    return out;
}

// How much cloud there is at a point. Nought outside the shell.
fn thick_at(p: vec3<f32>) -> f32 {
    let floor_at = cloud.at.w;
    let ceiling = cloud.sun.w;
    let r = length(p - cloud.at.xyz);
    let high = (r - floor_at) / max(ceiling - floor_at, 0.001);

    if high < 0.0 || high > 1.0 {
        return 0.0;
    }

    // **The shell's own shape.** Level sheets near the floor, piled in the
    // middle, drawn out and thin near the ceiling: one band of air holding
    // every kind of cloud, which is why a game hands over one shell rather
    // than three.
    let band = clamp(high / 0.18, 0.0, 1.0) * clamp((1.0 - high) / 0.42, 0.0, 1.0);
    let across = max(cloud.sunlit.w, 1.0);
    // the field is read in the world, so the eye comes back on here and
    // weather does not slide about as you walk
    let q = (p + cloud.eye.xyz + cloud.drift.xyz) / across;
    let mass = textureSampleLevel(shape, how, q, 0.0).r;

    // coverage is a threshold on the field, so nought is a clear sky and
    // one is a ceiling right across
    var d = mass - (1.0 - cloud.eye.w);

    if d <= 0.0 {
        return 0.0;
    }

    // **The band shapes what passed the threshold, not what is offered to
    // it.** Thinning the field first and then cutting it takes the whole
    // shell below the cut at once: with the band inside the threshold a
    // fair sky came out empty, because the mean of the field is about a
    // half and the band halves it again before it is asked.
    d = d * band;

    // and the same field again at eight times the scale, which is what
    // ravels the edge rather than leaving it a smooth blob
    let fine = textureSampleLevel(shape, how, q * 8.0, 0.0).g;

    return clamp(d - fine * 0.4 * (1.0 - high), 0.0, 1.0);
}

// How much cloud stands between a point and the sun.
fn toward_the_sun(p: vec3<f32>) -> f32 {
    let step = TOWARD_THE_SUN / f32(SUN_STEPS);
    var piled = 0.0;
    var walk = p + cloud.sun.xyz * step * 0.5;

    for (var i = 0; i < SUN_STEPS; i = i + 1) {
        piled = piled + thick_at(walk) * step;
        walk = walk + cloud.sun.xyz * step;
    }

    return piled;
}

// A number between nought and one, the same every frame for a given way
// and different for every neighbouring one.
fn scattered(way: vec3<f32>) -> f32 {
    let n = dot(way, vec3<f32>(127.1, 311.7, 74.7));

    return fract(sin(n) * 43758.5453);
}

// The whole walk: what a ray picks up crossing the shell, premultiplied,
// with `through` left in the alpha's place as one minus it.
//
// `start` is where the ray begins and `reaches` how far it may go before
// something solid stops it, both from the eye, which is the origin of
// everything a shader here is handed (spec 0051).
fn cloud_along(start: vec3<f32>, way: vec3<f32>, reaches: f32) -> vec4<f32> {
    let floor_at = cloud.at.w;
    let ceiling = cloud.sun.w;

    if floor_at >= ceiling || ceiling <= 0.0 {
        return vec4<f32>(0.0);
    }

    let outer = shell_at(start, way, cloud.at.xyz, ceiling);

    if !outer.found || outer.far <= 0.0 {
        return vec4<f32>(0.0);
    }

    var began = outer.near;
    var ends = outer.far;
    let inner = shell_at(start, way, cloud.at.xyz, max(floor_at, 0.0));

    if inner.found && inner.far > 0.0 {
        if inner.near > 0.0 {
            // the ray passes through the hole in the middle. Only the near
            // piece is walked: by the far side the cloud between has taken
            // everything, and a second walk is a second cost for nothing.
            ends = inner.near;
        } else {
            // standing in the hole, under the floor, looking up
            began = inner.far;
        }
    }

    began = max(began, 0.0);
    ends = min(ends, reaches);

    if ends <= began {
        return vec4<f32>(0.0);
    }

    let steps = clamp(i32(ceil((ends - began) / APART)), FEWEST, MOST);
    let step = (ends - began) / f32(steps);
    // **Each ray starts a different fraction of a step in.** Every ray
    // starting at the same place puts all their samples on the same
    // shells of air, and those shells read as pale diagonal streaks
    // across the sky wherever the cloud is thin. Scattering the starts
    // turns the banding into grain, which the eye does not find.
    var walk = start + way * (began + step * scattered(way));
    var colour = vec3<f32>(0.0);
    var through = 1.0;

    for (var i = 0; i < steps; i = i + 1) {
        let d = thick_at(walk);

        if d > 0.0 {
            let shut = toward_the_sun(walk) * cloud.ambient.w;
            let lit = cloud.sunlit.rgb * exp(-shut) + cloud.ambient.rgb;
            // Beer's law over the step, so a long step takes as much as
            // the short ones it stands for
            let took = 1.0 - exp(-d * cloud.ambient.w * step);
            colour = colour + lit * took * through;
            through = through * (1.0 - took);

            if through < 0.01 {
                break;
            }
        }

        walk = walk + way * step;
    }

    // premultiplied, so the blend is One over OneMinusSrcAlpha
    return vec4<f32>(colour, 1.0 - through);
}
