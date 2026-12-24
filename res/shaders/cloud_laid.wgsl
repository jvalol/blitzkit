// The cloud, marched into a picture smaller than the frame, laid back over
// it. Spec 0164.
//
// The march is the dearest thing the engine draws and the softest thing it
// draws, so it runs at a fraction of the frame. What makes this more than a
// blow-up is the edges: a pixel takes the four samples around it, and where
// those four did not all stop at the same distance it takes the one that
// stopped where it did, rather than an average of a cloud and the hill in
// front of it.

@group(0) @binding(0) var marched: texture_2d<f32>;
@group(0) @binding(1) var scene_depth: texture_depth_multisampled_2d;
@group(0) @binding(2) var<uniform> eye: Eye;

// The front of the cloud's own uniform, which is all this needs: clip space
// back to where the eye stands, so a pixel and a depth give a distance.
struct Eye {
    back: mat4x4<f32>,
};

struct Pixel {
    @builtin(position) at: vec4<f32>,
};

// One triangle covering the screen, the same one the march draws over.
@vertex
fn vertex_main(@builtin(vertex_index) which: u32) -> Pixel {
    let x = f32((which << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(which & 2u) * 2.0 - 1.0;
    var out: Pixel;
    out.at = vec4<f32>(x, y, 0.0, 1.0);

    return out;
}

// How many of the frame's pixels one marched pixel stands for. Substituted
// by the renderer, as in the march itself.
const MARCH_BY: i32 = 2;
// How near two distances have to stand to be the same surface: a ratio, and
// at least this much. A metre apart at three kilometres is one hillside and
// a metre apart at three metres is two things.
const TOGETHER: f32 = 0.02;
const A_METRE: f32 = 1.0;

// Where a pixel's ray stopped, in metres from the eye, with nothing drawn
// standing at infinity. The march's own convention: see `cloud.wgsl`.
fn far_at(at: vec2<i32>, frame: vec2<i32>) -> f32 {
    let wrote = textureLoad(scene_depth, min(at, frame - vec2<i32>(1, 1)), 0);

    if wrote <= 0.0 {
        return 1.0e9;
    }

    let ndc = (vec2<f32>(at) + vec2<f32>(0.5)) / vec2<f32>(frame) * 2.0 - vec2<f32>(1.0);
    let hit = eye.back * vec4<f32>(ndc.x, -ndc.y, wrote, 1.0);

    return length(hit.xyz / hit.w);
}

@fragment
fn fragment_main(pixel: Pixel) -> @location(0) vec4<f32> {
    let frame = vec2<i32>(textureDimensions(scene_depth));
    let small = vec2<i32>(textureDimensions(marched));
    let me = vec2<i32>(floor(pixel.at.xy));
    let mine = far_at(me, frame);

    // the four marched samples around this pixel, and where each of them
    // stopped
    let corner = vec2<i32>(floor((vec2<f32>(me) + vec2<f32>(0.5)) / f32(MARCH_BY) - vec2<f32>(0.5)));
    var colour: array<vec4<f32>, 4>;
    var apart: array<f32, 4>;
    var furthest = 0.0;

    for (var n = 0; n < 4; n++) {
        let step = vec2<i32>(n & 1, n >> 1);
        let at = clamp(corner + step, vec2<i32>(0, 0), small - vec2<i32>(1, 1));

        colour[n] = textureLoad(marched, at, 0);
        apart[n] = abs(far_at(at * MARCH_BY, frame) - mine);
        furthest = max(furthest, apart[n]);
    }

    // **Together, so all four say the same thing**, which is the ordinary
    // case and the one that has to stay smooth.
    if furthest <= max(mine * TOGETHER, A_METRE) {
        let f = (vec2<f32>(me) + vec2<f32>(0.5)) / f32(MARCH_BY) - vec2<f32>(0.5) - vec2<f32>(corner);
        let across = mix(colour[0], colour[1], f.x);
        let under = mix(colour[2], colour[3], f.x);

        return mix(across, under, f.y);
    }

    // **Or they do not, and this pixel is at an edge.** The nearest one
    // outright: an average here is a cloud laid over the thing in front of
    // it.
    var best = 0;

    for (var n = 1; n < 4; n++) {
        if apart[n] < apart[best] {
            best = n;
        }
    }

    return colour[best];
}
