// Weather with a body rather than a surface. Spec 0155.
//
// A triangle over the whole screen, a ray out of every pixel of it, and
// that ray walked through a shell of air between two radii. What makes a
// cloud flat or heaped or wispy is where in the shell it stands, so one
// shell holds every kind and the ray is walked once.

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
    // rgb what it takes from the sky around it, w unused
    ambient: vec4<f32>,
    // xyz where the shape has been carried to, w unused
    drift: vec4<f32>,
};

@group(0) @binding(0) var<uniform> cloud: Cloud;
@group(0) @binding(1) var shape: texture_3d<f32>;
@group(0) @binding(2) var how: sampler;
@group(0) @binding(3) var scene_depth: texture_depth_multisampled_2d;

// How much of a ray a unit of the field takes.
const THICK: f32 = 0.055;
// How far apart two samples down a ray stand, and the bounds on how many
// of them there are. Said once in `renderer::cloud` and again here,
// because a shader cannot read a constant out of Rust.
const APART: f32 = 24.0;
const FEWEST: i32 = 24;
const MOST: i32 = 192;
// and the walk toward the sun
const TOWARD_THE_SUN: f32 = 420.0;
const SUN_STEPS: i32 = 6;

struct Pixel {
    @builtin(position) at: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

// One triangle covering the screen, out of nothing but the vertex index.
@vertex
fn vertex_main(@builtin(vertex_index) which: u32) -> Pixel {
    let x = f32((which << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(which & 2u) * 2.0 - 1.0;
    var out: Pixel;
    out.ndc = vec2<f32>(x, y);
    // the far plane, which this engine puts at nought
    out.at = vec4<f32>(x, y, 0.0, 1.0);

    return out;
}

// Where a ray meets a sphere, nearest first. Both may be behind the eye.
// `found` is false when it meets it nowhere.
struct Meeting {
    found: bool,
    near: f32,
    far: f32,
};

fn meets(start: vec3<f32>, way: vec3<f32>, at: vec3<f32>, radius: f32) -> Meeting {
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
    var d = mass * band - (1.0 - cloud.eye.w);

    if d <= 0.0 {
        return 0.0;
    }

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

@fragment
fn fragment_main(pixel: Pixel) -> @location(0) vec4<f32> {
    // the far plane in clip space, carried back to where the eye stands,
    // which gives the ray without the camera's matrices being unpicked
    let far = cloud.back * vec4<f32>(pixel.ndc, 0.0, 1.0);
    let way = normalize(far.xyz / far.w);

    // what the scene drew here, if anything, so the walk stops at it
    let where_on_screen = vec2<i32>(floor(pixel.at.xy));
    let wrote = textureLoad(scene_depth, where_on_screen, 0);
    var reaches = 1.0e9;

    if wrote > 0.0 {
        let hit = cloud.back * vec4<f32>(pixel.ndc, wrote, 1.0);
        reaches = length(hit.xyz / hit.w);
    }

    let floor_at = cloud.at.w;
    let ceiling = cloud.sun.w;
    let outer = meets(vec3<f32>(0.0), way, cloud.at.xyz, ceiling);

    if !outer.found || outer.far <= 0.0 {
        discard;
    }

    var start = outer.near;
    var stop = outer.far;
    let inner = meets(vec3<f32>(0.0), way, cloud.at.xyz, max(floor_at, 0.0));

    if inner.found && inner.far > 0.0 {
        if inner.near > 0.0 {
            // the ray passes through the hole in the middle. Only the near
            // piece is walked: by the far side the cloud between has taken
            // everything, and a second walk is a second cost for nothing.
            stop = inner.near;
        } else {
            // standing in the hole, under the floor, looking up
            start = inner.far;
        }
    }

    start = max(start, 0.0);
    stop = min(stop, reaches);

    if stop <= start {
        discard;
    }

    let steps = clamp(i32(ceil((stop - start) / APART)), FEWEST, MOST);
    let step = (stop - start) / f32(steps);
    // a half step in, so the first sample is not on the shell's own skin
    var walk = way * (start + step * 0.5);
    var colour = vec3<f32>(0.0);
    var through = 1.0;

    for (var i = 0; i < steps; i = i + 1) {
        let d = thick_at(walk);

        if d > 0.0 {
            let shut = toward_the_sun(walk) * THICK;
            let lit = cloud.sunlit.rgb * exp(-shut) + cloud.ambient.rgb;
            // Beer's law over the step, so a long step takes as much as
            // the short ones it stands for
            let took = 1.0 - exp(-d * THICK * step);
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
