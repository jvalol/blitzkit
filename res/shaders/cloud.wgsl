// Weather with a body rather than a surface. Spec 0155.
//
// A triangle over the whole screen, a ray out of every pixel of it, and
// that ray walked through a shell of air between two radii. What makes a
// cloud flat or heaped or wispy is where in the shell it stands, so one
// shell holds every kind and the ray is walked once.

@group(0) @binding(0) var<uniform> cloud: Cloud;
@group(0) @binding(1) var shape: texture_3d<f32>;
@group(0) @binding(2) var how: sampler;
@group(0) @binding(3) var scene_depth: texture_depth_multisampled_2d;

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

// How many of the frame's pixels one of this pass's pixels stands for, per
// spec 0164. One where the march runs at the frame's own size, two where
// it runs into a picture half the frame each way. Written as a constant
// the renderer substitutes, the way the depth texture's type is.
const MARCH_BY: i32 = 1;

@fragment
fn fragment_main(pixel: Pixel) -> @location(0) vec4<f32> {
    // the far plane in clip space, carried back to where the eye stands,
    // which gives the ray without the camera's matrices being unpicked
    let far = cloud.back * vec4<f32>(pixel.ndc, 0.0, 1.0);
    let way = normalize(far.xyz / far.w);

    // what the scene drew here, if anything, so the walk stops at it
    let last = vec2<i32>(textureDimensions(scene_depth)) - vec2<i32>(1, 1);
    let where_on_screen = min(vec2<i32>(floor(pixel.at.xy)) * MARCH_BY, last);
    let wrote = textureLoad(scene_depth, where_on_screen, 0);
    var reaches = 1.0e9;

    if wrote > 0.0 {
        let hit = cloud.back * vec4<f32>(pixel.ndc, wrote, 1.0);
        reaches = length(hit.xyz / hit.w);
    }

    let got = cloud_along(vec3<f32>(0.0), way, reaches);

    if got.a <= 0.0 {
        discard;
    }

    return got;
}
