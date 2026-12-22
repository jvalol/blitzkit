// Every mesh in the frame traced in one colour, per spec 0153.
//
// The mesh pass's vertex and instance buffers, read again as lines: the same
// pool, the same instances, the same per-run standing, and only the index
// buffer and this shader changed. So a wireframe of a wall of cubes is one
// more draw rather than one a cube.
//
// Unlit, and in one colour for the whole frame rather than the instance's
// own. A debug view that takes the room's lighting goes dark in a dark room,
// which is where it is most wanted, and one that takes each thing's colour is
// each thing's colour drawn over itself.

struct Uniforms {
    view_projection: mat4x4<f32>,
};

@group(0) @binding(0) var<uniform> uniforms: Uniforms;

// Spec 0063's per-run standing, read at a dynamic offset. The same binding
// the mesh pass reads, because these are the same instances.
struct Standing {
    at: vec4<f32>,
};

@group(0) @binding(1) var<uniform> standing: Standing;

struct Ink {
    color: vec4<f32>,
};

@group(1) @binding(0) var<uniform> ink: Ink;

// How far toward the camera an edge is pulled, in clip space.
//
// `outline.wgsl`'s reasoning and its number. An edge traces a surface it
// agrees with exactly rather than approximately, so without this every line
// in the frame comes back as speckle. wgpu refuses a pipeline depth bias on
// anything that is not triangles, and these are lines.
//
// Added and not taken off: spec 0117 puts the near plane at one.
const TOWARD: f32 = 0.0002;

@vertex
fn vs_main(
    @location(0) position: vec3<f32>,
    @location(3) model_0: vec3<f32>,
    @location(4) model_1: vec3<f32>,
    @location(5) model_2: vec3<f32>,
    @location(6) model_3: vec3<f32>,
) -> @builtin(position) vec4<f32> {
    // mesh.wgsl's `taken_off`, which is the fourth column plus the run's
    // standing. Written out rather than shared because this stage needs the
    // one column and not the matrix.
    let world = model_0 * position.x
        + model_1 * position.y
        + model_2 * position.z
        + model_3
        + standing.at.xyz;

    var clip = uniforms.view_projection * vec4<f32>(world, 1.0);
    clip.z += TOWARD * clip.w;

    return clip;
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return ink.color;
}
