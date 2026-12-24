// Weather with a body rather than a surface, and a place's own cloud
// beside it. Specs 0155 and 0157.
//
// **The walk itself, and nothing that says where it is bound into.** Both
// the pass of spec 0155 and the tracer of spec 0107 splice this in and
// declare `cloud`, `shape` and `how` themselves, so neither can be told a
// different cloud from the other.

// How many a frame may carry. Said once in `renderer::scene` and again
// here, because a shader cannot read a constant out of Rust.
const CLOUDS: i32 = 4;

struct CloudOne {
    // xyz the middle of the shell from the eye, w how far its floor stands
    // from that middle
    at: vec4<f32>,
    // xyz which way the sun lies, nought for a cloud that is its own
    // light, w how far its ceiling stands
    sun: vec4<f32>,
    // rgb what the cloud takes from the sun, or is in its own right, w how
    // far the shape is stretched over the world
    sunlit: vec4<f32>,
    // rgb what it takes from the sky around it, w how much of a ray a unit
    // of the field takes
    ambient: vec4<f32>,
    // xyz where the shape has been carried to, w how much of the sky is
    // cloud
    drift: vec4<f32>,
    // xyz which way its own axis runs from the shell's middle, w how far
    // from that axis it holds, nought for everywhere
    toward: vec4<f32>,
    // x how far the band's floor climbs by the edge of that reach, y how
    // much of its height it takes to come up off its floor and z how much
    // is spent thinning out under its ceiling (spec 0162), w spare
    banks: vec4<f32>,
};

struct Cloud {
    // clip space back to where the eye stands, per spec 0051, so a pixel
    // and a depth give a point and the eye itself is the origin
    back: mat4x4<f32>,
    // xyz where the eye is in the world, which only the field is read
    // with, w how many of the clouds below are to be walked
    eye: vec4<f32>,
    clouds: array<CloudOne, 4>,
};

// How far apart two samples down a ray stand for a field laid at the
// scale that number was chosen against, that scale, and the bounds on how
// many samples a ray may have. Said once in `renderer::cloud` and again
// here.
//
// Spec 0163: the stride is the old one scaled by how much wider the field
// is, because a field stretched wider holds bigger cloud and nothing
// finer. Written as a multiply rather than as samples a turn so that a
// field still laid at `CHOSEN_AT` is walked at exactly `APART` and every
// sky drawn before that spec is drawn the same after it.
const APART: f32 = 24.0;
const CHOSEN_AT: f32 = 1100.0;
const FEWEST: i32 = 24;
const MOST: i32 = 192;
// and the walk toward the sun
const TOWARD_THE_SUN: f32 = 420.0;
const SUN_STEPS: i32 = 6;
// and where in a disc's reach it starts to fade, said once in
// `renderer::cloud` as `FADES_OVER`
const FADES_OVER: f32 = 0.35;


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

// How much of cloud `n` there is at a point. Nought outside its shell, and
// the first thing asked is the cheapest, so a sample standing in one cloud
// leaves the others at a subtraction each.
fn thick_at(p: vec3<f32>, n: i32) -> f32 {
    let one = cloud.clouds[n];
    let r = length(p - one.at.xyz);

    // **A disc rather than a band round the world**, for a cloud that
    // belongs to a place. Spec 0157: the axis runs from the shell's middle
    // through `toward`, and the last of the reach fades out, since a cut
    // edge on cloud is a cut edge.
    var held = 1.0;
    var lift = 0.0;

    if one.toward.w > 0.0 {
        let out = length(cross(p - one.at.xyz, normalize(one.toward.xyz)));

        held = 1.0 - smoothstep(one.toward.w * FADES_OVER, one.toward.w, out);

        if held <= 0.0 {
            return 0.0;
        }

        // **And the band climbs away from the axis**, which is what makes
        // it a bowl rather than a slab: low over the place that owns it,
        // banked up round the lip, with sky overhead. With the square of
        // the share, so the middle stays flat and the rim turns up.
        let share = min(out / one.toward.w, 1.0);

        lift = one.banks.x * share * share;
    }

    let floor_at = one.at.w + lift;
    let ceiling = one.sun.w + lift;
    let high = (r - floor_at) / max(ceiling - floor_at, 0.001);

    if high < 0.0 || high > 1.0 {
        return 0.0;
    }

    // **The shell's own shape.** Level sheets near the floor, piled in the
    // middle, drawn out and thin near the ceiling: one band of air holding
    // every kind of cloud, which is why a game hands over one shell rather
    // than three.
    // **The two shares are the cloud's own**, per spec 0162, where they
    // were written here for every sky there is: a sheet and a thunderhead
    // stand differently in their bands. `renderer::cloud::banded` is the
    // same expression, and is the half a test can hold.
    let band = clamp(high / one.banks.y, 0.0, 1.0) * clamp((1.0 - high) / one.banks.z, 0.0, 1.0);
    let across = max(one.sunlit.w, 1.0);
    // the field is read in the world, so the eye comes back on here and
    // weather does not slide about as you walk
    let q = (p + cloud.eye.xyz + one.drift.xyz) / across;
    let mass = textureSampleLevel(shape, how, q, 0.0).r;

    // coverage is a threshold on the field, so nought is a clear sky and
    // one is a ceiling right across
    var d = mass - (1.0 - one.drift.w);

    if d <= 0.0 {
        return 0.0;
    }

    // **The band shapes what passed the threshold, not what is offered to
    // it.** Thinning the field first and then cutting it takes the whole
    // shell below the cut at once: with the band inside the threshold a
    // fair sky came out empty, because the mean of the field is about a
    // half and the band halves it again before it is asked.
    d = d * band * held;

    // and the same field again at eight times the scale, which is what
    // ravels the edge rather than leaving it a smooth blob
    let fine = textureSampleLevel(shape, how, q * 8.0, 0.0).g;

    return clamp(d - fine * 0.4 * (1.0 - high), 0.0, 1.0);
}

// How much of cloud `n` stands between a point and the sun.
fn toward_the_sun(p: vec3<f32>, n: i32) -> f32 {
    let way = cloud.clouds[n].sun.xyz;
    let step = TOWARD_THE_SUN / f32(SUN_STEPS);
    var piled = 0.0;
    var walk = p + way * step * 0.5;

    for (var i = 0; i < SUN_STEPS; i = i + 1) {
        piled = piled + thick_at(walk, n) * step;
        walk = walk + way * step;
    }

    return piled;
}

// What cloud `n` sends back from a point it holds.
//
// **A cloud with no sun in it is its own light.** Spec 0157: the march
// toward the sun is six samples of the field a step and a gold cloud that
// glows has no use for any of them, so nought in `sun` skips the walk and
// takes `sunlit` whole. Valhalla's is that, and it looks the same at every
// hour, which is the point of it.
fn light_of(p: vec3<f32>, n: i32) -> vec3<f32> {
    let one = cloud.clouds[n];

    if dot(one.sun.xyz, one.sun.xyz) < 1.0e-6 {
        return one.sunlit.rgb;
    }

    let shut = toward_the_sun(p, n) * one.ambient.w;

    return one.sunlit.rgb * exp(-shut) + one.ambient.rgb;
}

// A number between nought and one, the same every frame for a given way
// and different for every neighbouring one.
fn scattered(way: vec3<f32>) -> f32 {
    let n = dot(way, vec3<f32>(127.1, 311.7, 74.7));

    return fract(sin(n) * 43758.5453);
}

// Where one cloud's shell stands along a ray. `found` false when the ray
// misses it or it is turned inside out.
fn walk_of(start: vec3<f32>, way: vec3<f32>, n: i32) -> Meeting {
    var out: Meeting;
    out.found = false;
    out.near = 0.0;
    out.far = 0.0;

    let one = cloud.clouds[n];
    let floor_at = one.at.w;
    // **The walk is told the banked ceiling, not the level one.** What
    // `thick_at` holds is a band lifted by up to `banks` out at the rim,
    // and a ray that stopped at the unlifted ceiling would walk under the
    // bank and find nothing there.
    let ceiling = one.sun.w + max(one.banks.x, 0.0);

    if floor_at >= ceiling || ceiling <= 0.0 {
        return out;
    }

    let outer = shell_at(start, way, one.at.xyz, ceiling);

    if !outer.found || outer.far <= 0.0 {
        return out;
    }

    var began = outer.near;
    var ends = outer.far;
    let inner = shell_at(start, way, one.at.xyz, max(floor_at, 0.0));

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

    out.found = true;
    out.near = began;
    out.far = ends;

    return out;
}

// The whole walk: what a ray picks up crossing every cloud of the frame,
// premultiplied, with `through` left in the alpha's place as one minus it.
//
// `start` is where the ray begins and `reaches` how far it may go before
// something solid stops it, both from the eye, which is the origin of
// everything a shader here is handed (spec 0051).
//
// **One walk and not one each.** Spec 0157: two marches are two sets of
// samples down the same ray, and two clouds that overlap composited apart
// are two sheets rather than air sharing a space. So the ray runs from the
// nearest shell any of them offers to the farthest, and each sample asks
// all of them.
fn cloud_along(start: vec3<f32>, way: vec3<f32>, reaches: f32) -> vec4<f32> {
    let many = min(i32(cloud.eye.w), CLOUDS);

    if many <= 0 {
        return vec4<f32>(0.0);
    }

    var began = 1.0e30;
    var ends = -1.0e30;
    // **The finest weather among the clouds this ray meets**, per spec
    // 0163. A cloud with a reach is a local thing standing in somebody
    // else's sky, and it does not set the pace of the whole march:
    // Valhalla's gold is laid at 520 metres a turn against the weather's
    // 1,100, and letting it in had the entire sky walked at half the
    // stride it wanted from anywhere that cloud was in frame.
    var across = 0.0;

    for (var n = 0; n < many; n = n + 1) {
        let met = walk_of(start, way, n);

        if met.found {
            began = min(began, met.near);
            ends = max(ends, met.far);
            if cloud.clouds[n].toward.w <= 0.0 {
                across = min(across, max(cloud.clouds[n].sunlit.w, 1.0));
            }
        }
    }

    began = max(began, 0.0);
    ends = min(ends, reaches);

    if ends <= began {
        return vec4<f32>(0.0);
    }

    // and the old stride where a frame holds no weather at all
    if across <= 0.0 {
        across = CHOSEN_AT;
    }

    let apart = max(APART * (across / CHOSEN_AT), 1.0);
    let steps = clamp(i32(ceil((ends - began) / apart)), FEWEST, MOST);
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
        // **Their densities together, and their lights weighted by it.**
        // Air sharing a place is one lot of air, so what the step takes is
        // the sum, and what colour it takes is each cloud's own light in
        // the share of that sum it brought.
        var piled = 0.0;
        var lit = vec3<f32>(0.0);

        for (var n = 0; n < many; n = n + 1) {
            let d = thick_at(walk, n) * cloud.clouds[n].ambient.w;

            if d > 0.0 {
                piled = piled + d;
                lit = lit + light_of(walk, n) * d;
            }
        }

        if piled > 0.0 {
            // Beer's law over the step, so a long step takes as much as
            // the short ones it stands for
            let took = 1.0 - exp(-piled * step);
            colour = colour + (lit / piled) * took * through;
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
