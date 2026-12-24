// How many lamps and spots fit. Matches lighting::MAX_POINT_LIGHTS and
// MAX_SPOT_LIGHTS, and lighting::tests::the_shaders_hold_the_same_caps reads
// these two lines and fails if they stop matching.
const MAX_POINT_LIGHTS: u32 = 128u;
const MAX_SPOT_LIGHTS: u32 = 4u;

// One lamp: two vec4s exactly, because a uniform block aligns every array
// element to sixteen bytes. Matches GpuPointLight in renderer/mod.rs.
struct PointLight {
    // xyz is where it is, w is how far it reaches
    position_range: vec4<f32>,
    // rgb is the color, a is the intensity
    color_intensity: vec4<f32>,
};

// One spot: three vec4s of parameters and the matrix onto its shadow layer.
// Matches GpuSpotLight in renderer/mod.rs.
struct SpotLight {
    // xyz is where it is, w is how far it reaches
    position_range: vec4<f32>,
    // xyz is the way it points, w is the cosine of the outer angle
    direction_cos_outer: vec4<f32>,
    // rgb is the color, a is the intensity
    color_intensity: vec4<f32>,
    // x is the cosine of the inner angle, the rest is padding
    cos_inner: vec4<f32>,
    view_projection: mat4x4<f32>,
};

// The camera, the sun, the lamps and the spots, written once per frame.
// A model matrix, built from four columns of three: the row that would make
// them four is nought, nought, nought, one for every transform this engine
// makes and is not carried. Spec 0060.
//
// **What the eye is off, and what it is not.** An instance written this
// frame has the eye off it already, per spec 0051, and stands with a
// standing of nought. A kept instance holds its place relative to its run's
// middle, per spec 0063, and the standing is that middle with the eye off:
// one subtraction a run instead of one an instance.
//
// Spec 0059 took the eye off here instead, from every instance, and the
// sun's shadows went with it. This adds rather than subtracts and the
// number it adds is the same for every instance of the draw.
fn taken_off(
    model_0: vec3<f32>,
    model_1: vec3<f32>,
    model_2: vec3<f32>,
    model_3: vec3<f32>,
) -> mat4x4<f32> {
    return mat4x4<f32>(
        vec4<f32>(model_0, 0.0),
        vec4<f32>(model_1, 0.0),
        vec4<f32>(model_2, 0.0),
        vec4<f32>(model_3 + standing.at.xyz, 1.0),
    );
}

// The matrix a normal is turned by: the adjugate of the model's upper three
// by three, transposed.
//
// **The inverse transpose without the division**, which is the same thing
// for a normal because a normal is normalised afterwards and a scale on all
// of it changes nothing. The instance carried this as nine more floats
// until spec 0060, which is thirty six bytes a thing to save an adjugate a
// vertex: on this hardware a frame of a million things runs out of
// bandwidth long before it runs out of arithmetic.
//
// `a_rebuilt_normal_is_the_normal` in scene.rs is the other copy of this.
fn normals(model_0: vec3<f32>, model_1: vec3<f32>, model_2: vec3<f32>) -> mat3x3<f32> {
    return mat3x3<f32>(
        cross(model_1, model_2),
        cross(model_2, model_0),
        cross(model_0, model_1),
    );
}

struct Uniforms {
    view_projection: mat4x4<f32>,
    // xyz is the camera, w is unused padding
    camera_position: vec4<f32>,
    // xyz is the direction the light travels, w is unused padding
    light_direction: vec4<f32>,
    // rgb is the light's color, a is its intensity
    light_color: vec4<f32>,
    // rgb fills the side facing away, a is unused padding
    ambient: vec4<f32>,
    // a ball the light does not reach through, per spec 0121: xyz is its
    // middle and w its radius, and a radius at or under nought is none
    light_blocked_by: vec4<f32>,
    // spec 0122's ball of air: xyz is the world's middle with the eye taken
    // off, w is how far the ground reaches
    air_ball: vec4<f32>,
    // x is how far the air reaches past the ground, the rest is spare
    air_top: vec4<f32>,
    // spec 0140's air between the eye and every surface: rgb is what a
    // metre of it lends and a is how much of it there is per metre
    air_near: vec4<f32>,
    // world to the light's clip space, for the shadow map
    light_view_projection: mat4x4<f32>,
    // x is how many of the lamps below are real, the rest is padding
    point_light_count: vec4<u32>,
    point_lights: array<PointLight, MAX_POINT_LIGHTS>,
    // x is how many of the spots below are real
    spot_light_count: vec4<u32>,
    spot_lights: array<SpotLight, MAX_SPOT_LIGHTS>,
    // x is how many lamps cast, y and z are which lamps those are. A table of
    // indices rather than a flag on each lamp, because the slot in this table is
    // what says which six layers a lamp owns. See spec 0022.
    point_shadow: vec4<u32>,
    // x is one when the contact march runs, y and z are the camera's near and
    // far planes, w is how far the march goes. The planes are here because the
    // depth buffer holds clip depth and nothing can be compared in world units
    // until that is undone. See spec 0029.
    contact: vec4<f32>,
};

@group(0) @binding(0) var<uniform> uniforms: Uniforms;

// Where the run this draw belongs to stands: its middle with the eye taken
// off, or nought for a run written this frame. Spec 0063.
//
// Read at a dynamic offset, which is how one value differs from draw to draw
// without being in every instance. A kept instance holds its place relative
// to its run's middle, which is a small number however far out the run
// stands, and this is what puts it back.
struct Standing {
    at: vec4<f32>,
};

@group(0) @binding(1) var<uniform> standing: Standing;

// White by default, so an untextured mesh multiplies by one, per spec 0011.
@group(1) @binding(0) var surface_texture: texture_2d<f32>;
@group(1) @binding(1) var surface_sampler: sampler;
// the bump map, per spec 0110: a direction in the surface's own frame, x and
// y about a half in red and green and z in blue. Every draw binds one, and
// all but a handful bind the flat pixel that means no bend at all.
@group(1) @binding(2) var bump_texture: texture_2d<f32>;

// And the mask that cuts a surface, per spec 0132, read by direction rather
// than by `uv`. `TextureId::FLAT` is bound where nothing asked for one, and
// it is opaque, so the cut falls back to the surface's own alpha.
@group(1) @binding(3) var mask_texture: texture_2d<f32>;

// What the light can see, per spec 0015.
@group(2) @binding(0) var shadow_map: texture_depth_2d;
@group(2) @binding(1) var shadow_sampler: sampler_comparison;
// one layer per spot, per spec 0021
@group(2) @binding(2) var spot_shadow_maps: texture_depth_2d_array;
// six layers per casting lamp, per spec 0022
@group(2) @binding(3) var point_shadow_maps: texture_depth_2d_array;

// The whole scene's depth, written by spec 0029's prepass. Read, never sampled
// with a comparison: the march wants the number, not a verdict.
// Multisampled, because the world is drawn into a multisampled attachment and
// this is that attachment's depth. The march below loads one sample of it: the
// march is a coarse walk along a ray looking for anything standing between a
// surface and its light, and four readings of the same wall answer the same
// way. Spec 0052.
@group(3) @binding(0) var scene_depth: texture_depth_multisampled_2d;

// Matches contact::CONTACT_STEPS, ::CONTACT_THICKNESS and ::CONTACT_START in
// Rust. All eight are checked against it by
// contact::tests::the_shader_marches_on_these_numbers.
const CONTACT_STEPS: i32 = 20;
const CONTACT_THICKNESS: f32 = 0.35;
const CONTACT_THICKNESS_PER_UNIT: f32 = 0.06;
const CONTACT_THICKEST: f32 = 0.6;
const CONTACT_START: f32 = 0.01;
const CONTACT_START_PER_UNIT: f32 = 0.004;
const CONTACT_START_MOST: f32 = 0.4;
const CONTACT_PHASE: f32 = 0.5;

// What the depth buffer holds, as a distance from the camera. Spec 0117 has
// the near plane at one and the far at nought, so the sum adds the near plane
// where it used to take the depth off the far. Matches contact::linear_depth
// in Rust.
fn linear_depth(clip_depth: f32, near: f32, far: f32) -> f32 {
    let span = far - near;
    if abs(span) < 1e-9 {
        return near;
    }

    return near * far / (near + clip_depth * span);
}

// A short march towards the light through the depth buffer, for the range the
// shadow maps cannot resolve. One lit, zero shadowed. See spec 0029.
fn contact_shadow(
    world_position: vec3<f32>,
    normal: vec3<f32>,
    to_light: vec3<f32>,
) -> f32 {
    if uniforms.contact.x < 0.5 {
        return 1.0;
    }

    let near = uniforms.contact.y;
    let far = uniforms.contact.z;
    let reach = uniforms.contact.w;
    let size = vec2<f32>(textureDimensions(scene_depth));

    // off the surface, or it finds itself: the buffer holds this very fragment,
    // and by more the further off it is, because what one step of the depth
    // buffer is worth in world units grows with distance. Matches
    // contact::start_at.
    let away = length(world_position - uniforms.camera_position.xyz);
    let off = min(
        max(CONTACT_START, away * CONTACT_START_PER_UNIT),
        reach * CONTACT_START_MOST,
    );
    let start = world_position + normal * off;
    let nudge = CONTACT_PHASE;

    // how far off the camera this surface itself is, to measure what the march
    // finds against
    let from_here = uniforms.view_projection * vec4<f32>(start, 1.0);
    let here = linear_depth(from_here.z / max(from_here.w, 1e-6), near, far);

    for (var n = 1; n <= CONTACT_STEPS; n++) {
        let along = reach * (f32(n) - 1.0 + nudge) / f32(CONTACT_STEPS);
        let clip = uniforms.view_projection * vec4<f32>(start + to_light * along, 1.0);
        if clip.w <= 0.0 {
            continue;
        }

        let ndc = clip.xyz / clip.w;
        // off the buffer is lit, the same forgiving direction spec 0015 takes
        if abs(ndc.x) > 1.0 || abs(ndc.y) > 1.0 || ndc.z < 0.0 || ndc.z > 1.0 {
            continue;
        }

        let uv = vec2<f32>(ndc.x * 0.5 + 0.5, ndc.y * -0.5 + 0.5);
        let at = vec2<i32>(clamp(uv * size, vec2<f32>(0.0), size - 1.0));

        let recorded = linear_depth(textureLoad(scene_depth, at, 0), near, far);
        let marched = linear_depth(ndc.z, near, far);
        let behind = marched - recorded;

        // behind what is there, but not so far behind that it has come out the
        // back of it and is looking at something else entirely. How thick a
        // thing is reckoned grows with distance: at a silhouette the march
        // lands on the near face, and the gap to what is behind it grows with
        // how far off and how oblique that pair is.
        let thickness = min(
            max(CONTACT_THICKNESS, marched * CONTACT_THICKNESS_PER_UNIT),
            CONTACT_THICKEST,
        );
        // and near enough this surface to be touching it. A thing in contact
        // is within a march of it; anything further towards the camera than
        // that is in the foreground, and shadowing for it is how marble's
        // floating gems each grew a second shadow.
        let in_front = here - recorded;
        if in_front > reach + CONTACT_THICKNESS {
            continue;
        }

        if behind > 0.0 && behind < thickness {
            return 0.0;
        }
    }

    return 1.0;
}

// Matches shadow::MIN_BIAS, ::MAX_BIAS and ::NORMAL_STEP in Rust, checked by
// shadow::tests::the_shader_forgives_by_the_same_numbers.
const MIN_BIAS: f32 = 0.00005;
const MAX_BIAS: f32 = 0.0002;
const NORMAL_STEP: f32 = 2.0;

// The spots keep the numbers the sun used to have. The sun can afford small
// ones because it steps along the surface instead; a spot does not do that yet,
// so it still needs the slack. Matches shadow::SPOT_MIN_BIAS and
// ::SPOT_MAX_BIAS, checked by the same test as the three above.
const SPOT_MIN_BIAS: f32 = 0.0005;
const SPOT_MAX_BIAS: f32 = 0.004;

// How much of a letter has to cover a texel for it to be drawn at all.
// Matches text::CUTOUT in Rust, checked by
// text::tests::the_shader_cuts_out_at_the_same_number. See spec 0047.
const CUTOUT: f32 = 0.35;

// Matches shadow::is_lit, shadow::bias and shadow::sample_at in Rust. Keep the
// two in step.
// How wide the edge of that ball's silhouette is, as a share of its radius.
// `lighting::BLOCKED_SOFT` is the other copy.
const BLOCKED_SOFT: f32 = 0.012;

// How much of the sun reaches a point with the world in the way. Spec 0121.
//
// The ray from the point toward the light against the ball named in the
// uniform. `lighting::Light::reaches` in Rust is the other copy, and
// `renderer::tests::the_shader_and_the_blocking_ball_agree` holds them
// together.
//
// **One test that answers four questions.** On the ball's own surface it
// comes to the sign of `normal . to_light`, which is night; over it, the
// light under that point's own horizon, dip and all; on a wall facing a sun
// that is under the horizon, the planet; and out past it, an eclipse.
fn the_world_in_the_way(world_position: vec3<f32>, to_light: vec3<f32>, band: f32) -> f32 {
    let radius = uniforms.light_blocked_by.w;
    if radius <= 0.0 {
        return 1.0;
    }

    let toward = uniforms.light_blocked_by.xyz - world_position;
    // how far along the ray the ball's middle lies. Behind the point is a
    // ball that is not in the way, whatever its size.
    let along = dot(toward, to_light);
    if along <= 0.0 {
        return 1.0;
    }

    // and how far off the ray that middle stands
    let off = sqrt(max(dot(toward, toward) - along * along, 0.0));
    let soft = radius * band;

    return clamp((off - (radius - soft)) / (2.0 * soft), 0.0, 1.0);
}

fn shadow_factor(world_position: vec3<f32>, normal: vec3<f32>, to_light: vec3<f32>) -> f32 {
    let facing = clamp(dot(normal, to_light), 0.0, 1.0);
    let grazing = 1.0 - facing;

    // a texel of the sun's map in world units, read off the matrix because a
    // game can set its own bounds and this is all the shader ever sees. The
    // first row says how much clip space an axis of world space covers, clip
    // space is two across, and the map divides that into its own width.
    let m = uniforms.light_view_projection;
    let across = length(vec3<f32>(m[0][0], m[1][0], m[2][0]));
    let texel_width = select(0.0, 2.0 / (across * f32(textureDimensions(shadow_map).x)), across > 0.0);

    // step along the surface rather than pushing depth, which is what lifts a
    // shadow off the thing casting it
    let stepped = world_position + normal * texel_width * NORMAL_STEP * grazing;

    let clip = m * vec4<f32>(stepped, 1.0);
    if clip.w <= 0.0 {
        return 1.0;
    }

    let ndc = clip.xyz / clip.w;
    // outside the map is lit, not dark: wrong in the forgiving direction
    if abs(ndc.x) > 1.0 || abs(ndc.y) > 1.0 || ndc.z < 0.0 || ndc.z > 1.0 {
        return 1.0;
    }

    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, ndc.y * -0.5 + 0.5);
    let bias = MIN_BIAS + MAX_BIAS * grazing;

    // nine samples in a small square, so edges are soft rather than stepped.
    //
    // `textureSampleCompareLevel` and not `textureSampleCompare`, which is
    // the same sample with the mip level pinned rather than worked out from
    // the derivatives. A sample that works its own level out has to be
    // reached by every lane in the group together, and none of these three
    // are: a shadow is looked up inside `if lambert <= 0.0`, and whether a
    // surface faces a light is as non-uniform as a value gets.
    //
    // Nothing on a machine ever said so, because naga lets it through. The
    // browser does not, and all three came back as validation errors the
    // first time this ran in one: no mesh pipeline, no depth prepass, no
    // cutout prepass, so nothing drew at all. A shadow map has one level
    // anyway, so pinning it changes no picture.
    let texel = 1.0 / f32(textureDimensions(shadow_map).x);
    var lit = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let offset = vec2<f32>(f32(x), f32(y)) * texel;
            lit += textureSampleCompareLevel(shadow_map, shadow_sampler, uv + offset, ndc.z - bias);
        }
    }

    return lit / 9.0;
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) world_position: vec3<f32>,
    @location(4) shininess: f32,
    @location(6) specular: f32,
    /// How much of its own colour this one gives off. Spec 0105.
    @location(7) glow: f32,
    /// Where in the texture's alpha this surface begins, and how much
    /// further it takes to arrive. Spec 0119.
    @location(8) cut: vec2<f32>,
    /// The most this surface's alpha may be multiplied by where a ray
    /// crosses it edge-on. Spec 0120.
    @location(9) air: f32,
    /// How much of the sun's own angle this sky takes. Spec 0123.
    @location(10) sun: f32,
    /// Where this fragment is on the model itself, before anything stood it
    /// anywhere. Spec 0132 reads a mask wrapped round the model's middle,
    /// and the middle in model space is the origin, so this is the direction
    /// the mask is asked about.
    ///
    /// **The position and not the uv it comes to.** Wrapping is an `atan2`
    /// and `atan2` jumps by a whole turn where the seam is; interpolated as
    /// a uv that jump is smeared across the triangles either side of it,
    /// which is a stripe of the whole picture squeezed into one column.
    /// Carried as a position and answered per fragment there is no seam to
    /// smear.
    @location(11) model_position: vec3<f32>,
    /// The same clip position again, as a varying, for spec 0092.
    ///
    /// `@builtin(position)` arrives at a fragment already divided through and
    /// in framebuffer pixels, which would need the screen's size passing in
    /// to turn back into a fraction. This is the undivided one, so glass
    /// samples by `xy / w` and does not care how big anything is.
    @location(5) clip: vec4<f32>,
    /// How deep this surface's height field runs, in metres. Spec 0144.
    @location(12) relief: f32,
    /// Whether the room's light reaches this surface at all. Spec 0147.
    @location(13) unlit: f32,
    /// How steep this water's painted ripples are, and its own clock.
    /// Spec 0160.
    @location(14) chop: vec2<f32>,
};

// Per vertex: the mesh. Per instance: where it goes, what color it is, and how
// tight its highlight is.
@vertex
fn vs_main(
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) model_0: vec3<f32>,
    @location(4) model_1: vec3<f32>,
    @location(5) model_2: vec3<f32>,
    @location(6) model_3: vec3<f32>,
    @location(7) color: vec4<f32>,
    @location(8) shininess: f32,
    @location(9) specular: f32,
    @location(10) glow: f32,
    @location(11) cut: vec2<f32>,
    @location(12) air: f32,
    @location(13) sun: f32,
    @location(14) relief: f32,
    @location(15) unlit: f32,
    /// How far this surface's picture is slid along its own u and v. Spec
    /// 0150, and `Instance::drift` for why it is added here rather than in
    /// the fragment stage.
    @location(16) drift: vec2<f32>,
    /// How steep this water's painted ripples are and what its clock
    /// reads, per spec 0160. Nought for everything that is not water.
    @location(17) chop: vec2<f32>,
) -> VertexOutput {
    // **The eye comes off here and not on the CPU.** An instance is written
    // where it stands, so a kept run can be written once and drawn for as
    // long as it lives, per spec 0059. The subtraction is the one spec 0051
    // has always done: it is what keeps the product below small, which is
    // where the precision would otherwise go at thirty kilometres.
    let model = taken_off(model_0, model_1, model_2, model_3);
    let normal_matrix = normals(model_0, model_1, model_2);
    let world = model * vec4<f32>(position, 1.0);

    var out: VertexOutput;
    out.clip_position = uniforms.view_projection * world;
    out.color = color;
    out.normal = normalize(normal_matrix * normal);
    out.uv = uv + drift;
    out.world_position = world.xyz;
    out.model_position = position;
    out.shininess = shininess;
    out.specular = specular;
    out.glow = glow;
    out.cut = cut;
    out.air = air;
    out.sun = sun;
    out.relief = relief;
    out.unlit = unlit;
    out.chop = chop;
    out.clip = out.clip_position;
    return out;
}

// How much of a spot reaches a point, from its own shadow layer. The same
// comparison the sun gets, against a different map. Outside the map is lit, not
// dark: wrong in the forgiving direction, per spec 0021.
fn spot_shadow(
    spot: SpotLight,
    layer: u32,
    world_position: vec3<f32>,
    normal: vec3<f32>,
    to_light: vec3<f32>,
) -> f32 {
    let clip = spot.view_projection * vec4<f32>(world_position, 1.0);
    if clip.w <= 0.0 {
        return 1.0;
    }

    let ndc = clip.xyz / clip.w;
    if abs(ndc.x) > 1.0 || abs(ndc.y) > 1.0 || ndc.z < 0.0 || ndc.z > 1.0 {
        return 1.0;
    }

    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, ndc.y * -0.5 + 0.5);
    let facing = clamp(dot(normal, to_light), 0.0, 1.0);
    let bias = SPOT_MIN_BIAS + SPOT_MAX_BIAS * (1.0 - facing);

    let texel = 1.0 / f32(textureDimensions(spot_shadow_maps).x);
    var lit = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let offset = vec2<f32>(f32(x), f32(y)) * texel;
            lit += textureSampleCompareLevel(
                spot_shadow_maps,
                shadow_sampler,
                uv + offset,
                layer,
                ndc.z - bias,
            );
        }
    }

    return lit / 9.0;
}

// What one spot adds, matching SpotLight::shade in src/lighting.rs. Keep the
// two in step. Unlike a lamp, a spot casts, so its own shadow dims it.
fn spot_light(
    spot: SpotLight,
    layer: u32,
    world_position: vec3<f32>,
    normal: vec3<f32>,
    to_viewer: vec3<f32>,
    base: vec3<f32>,
    shininess: f32,
    specular_strength: f32,
) -> vec3<f32> {
    let range = spot.position_range.w;
    if range <= 0.0 {
        return vec3<f32>(0.0);
    }

    let offset = spot.position_range.xyz - world_position;
    let distance = length(offset);
    let left = 1.0 - clamp(distance / range, 0.0, 1.0);
    let faded = left * left;
    if faded <= 0.0 {
        return vec3<f32>(0.0);
    }

    // the cone, smooth between the inner and outer angles
    let facing = normalize(spot.direction_cos_outer.xyz);
    let toward = normalize(-offset);
    let cos_outer = spot.direction_cos_outer.w;
    let cos_inner = spot.cos_inner.x;
    let width = cos_inner - cos_outer;
    let cosine = dot(facing, toward);

    var cone = 0.0;
    if width <= 0.0 {
        cone = select(0.0, 1.0, cosine >= cos_inner);
    } else {
        let along = clamp((cosine - cos_outer) / width, 0.0, 1.0);
        cone = along * along * (3.0 - 2.0 * along);
    }
    if cone <= 0.0 {
        return vec3<f32>(0.0);
    }

    let to_light = normalize(offset);
    let lambert = max(dot(normal, to_light), 0.0);
    if lambert <= 0.0 {
        return vec3<f32>(0.0);
    }

    let reaching = spot_shadow(spot, layer, world_position, normal, to_light);
    if reaching <= 0.0 {
        return vec3<f32>(0.0);
    }

    let light = spot.color_intensity.rgb * spot.color_intensity.a * faded * cone * reaching;
    let half_vector = normalize(to_light + to_viewer);
    // A shininess of nought or less is a surface with no highlight at all.
    // Spec 0020: the power only makes the spot smaller, and a small spot at
    // full strength on anything curved is a bead of plastic. Cloth and skin
    // have no spot.
    let specular = select(
        light
            * specular_strength
            * pow(max(dot(normal, half_vector), 0.0), max(shininess, 1.0)),
        vec3<f32>(0.0),
        shininess <= 0.0,
    );

    return base * light * lambert + specular;
}

// How many lamps may cast, and how much a lamp's distance comparison forgives.
// Matches lighting::MAX_SHADOWING_POINT_LIGHTS, checked by
// lighting::tests::the_shaders_hold_the_same_caps, and shadow::POINT_MIN_BIAS,
// ::POINT_BIAS_PER_UNIT and ::POINT_NORMAL_STEP, checked by
// shadow::tests::the_shader_forgives_by_the_same_numbers.
const MAX_SHADOWING_POINT_LIGHTS: u32 = 2u;
const POINT_MIN_BIAS: f32 = 0.006;
const POINT_BIAS_PER_UNIT: f32 = 0.002;
const POINT_NORMAL_STEP: f32 = 2.5;

// A face's three directions, written out rather than derived, because a shader
// has no business doing cross products for a constant. Across, up, and the way
// it looks, in the layer order +x, -x, +y, -y, +z, -z.
//
// Matches shadow::face_basis in Rust, which derives these the way `look_at`
// does and has a test that the two agree. Keep them in step.
fn point_face_right(face: u32) -> vec3<f32> {
    switch face {
        case 0u: { return vec3<f32>(0.0, 0.0, 1.0); }
        case 1u: { return vec3<f32>(0.0, 0.0, -1.0); }
        case 2u: { return vec3<f32>(1.0, 0.0, 0.0); }
        case 3u: { return vec3<f32>(1.0, 0.0, 0.0); }
        case 4u: { return vec3<f32>(-1.0, 0.0, 0.0); }
        default: { return vec3<f32>(1.0, 0.0, 0.0); }
    }
}

fn point_face_up(face: u32) -> vec3<f32> {
    switch face {
        case 2u: { return vec3<f32>(0.0, 0.0, 1.0); }
        case 3u: { return vec3<f32>(0.0, 0.0, -1.0); }
        default: { return vec3<f32>(0.0, 1.0, 0.0); }
    }
}

fn point_face_forward(face: u32) -> vec3<f32> {
    switch face {
        case 0u: { return vec3<f32>(1.0, 0.0, 0.0); }
        case 1u: { return vec3<f32>(-1.0, 0.0, 0.0); }
        case 2u: { return vec3<f32>(0.0, 1.0, 0.0); }
        case 3u: { return vec3<f32>(0.0, -1.0, 0.0); }
        case 4u: { return vec3<f32>(0.0, 0.0, 1.0); }
        default: { return vec3<f32>(0.0, 0.0, -1.0); }
    }
}

// Which face a direction leaves through, and where on it. The largest component
// picks the side of the box it reaches first; dividing the other two by it is
// the same division the projection would have done.
//
// Matches shadow::face_and_uv in Rust. Keep the two in step.
fn point_face_and_uv(direction: vec3<f32>) -> vec3<f32> {
    let size = abs(direction);

    var axis = 2u;
    var along = direction.z;
    if size.x >= size.y && size.x >= size.z {
        axis = 0u;
        along = direction.x;
    } else if size.y >= size.z {
        axis = 1u;
        along = direction.y;
    }

    let face = axis * 2u + select(0u, 1u, along < 0.0);
    let ahead = dot(point_face_forward(face), direction);

    let u = 0.5 + 0.5 * dot(point_face_right(face), direction) / ahead;
    let v = 0.5 - 0.5 * dot(point_face_up(face), direction) / ahead;

    return vec3<f32>(f32(face), u, v);
}

// How much of a lamp reaches a point, out of its six layers. Distance against
// distance, both as a fraction of the lamp's range.
//
// Matches shadow::point_is_lit and shadow::point_bias in Rust. Keep them in
// step.
fn point_shadow(
    lamp: PointLight,
    slot: u32,
    world_position: vec3<f32>,
    normal: vec3<f32>,
) -> f32 {
    let range = lamp.position_range.w;
    let straight = world_position - lamp.position_range.xyz;
    let distance = length(straight);
    // a lamp that does not reach this far is not shadowing it either
    if range <= 0.0 || distance > range || distance <= 0.0 {
        return 1.0;
    }

    // how square the surface is to the lamp. Grazing is the hard case and it
    // used to be charged to every surface, which pushed every shadow off the
    // foot of whatever cast it.
    let to_light = -straight / distance;
    let facing = clamp(dot(normal, to_light), 0.0, 1.0);
    let grazing = 1.0 - facing;

    // a texel of this lamp's map where the surface is, in world units: a face
    // is a right angle across, so it spans twice its own distance
    let texel_width = 2.0 * distance / f32(textureDimensions(point_shadow_maps).x);

    // step along the surface rather than along the ray. Slack in depth says a
    // surface is nearer the lamp than it is, and a shadow lifts off its own
    // wall; stepping sideways moves where the question is asked without moving
    // the answer.
    let stepped = world_position + normal * texel_width * POINT_NORMAL_STEP * grazing;
    let away = stepped - lamp.position_range.xyz;

    let found = point_face_and_uv(away);
    let layer = slot * 6u + u32(found.x);
    let uv = found.yz;

    let bias = (POINT_MIN_BIAS + POINT_BIAS_PER_UNIT * range * grazing) / range;
    let fraction = length(away) / range;

    // nine samples, the same soft edge the sun and the spots get. Across a face
    // edge the sampler clamps rather than carrying on into the next face, which
    // is the one place the six faces show.
    let texel = 1.0 / f32(textureDimensions(point_shadow_maps).x);
    var lit = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let offset = vec2<f32>(f32(x), f32(y)) * texel;
            lit += textureSampleCompareLevel(
                point_shadow_maps,
                shadow_sampler,
                uv + offset,
                layer,
                fraction - bias,
            );
        }
    }

    return lit / 9.0;
}

// Which of a lamp's six layers to look in, or none at all. A search of two,
// because at most two lamps cast. See spec 0022.
fn point_shadow_slot(index: u32) -> i32 {
    let casting = min(uniforms.point_shadow.x, MAX_SHADOWING_POINT_LIGHTS);
    if casting > 0u && index == uniforms.point_shadow.y {
        return 0;
    }
    if casting > 1u && index == uniforms.point_shadow.z {
        return 1;
    }

    return -1;
}

// What one lamp adds, matching PointLight::shade in src/lighting.rs. Keep the
// two in step.
//
// The falloff is (1 - d/range) squared rather than inverse square: it reaches
// exactly nothing at the range, and it does not go to infinity at the lamp. See
// spec 0020. No ambient here, because the sun owns that.
/// Every lamp reaching a point, added up, for one normal. Spec 0102.
///
/// **Taken out of `lit_surface` so that it can be asked twice.** Water is
/// lit on the side you are looking at and lit again on the side you are
/// not, because what comes through a surface is light that fell on its far
/// face. Nothing else in this engine asks twice, and nothing else pays for
/// it: `lit_surface` calls this exactly where the loop used to be.
fn lamps_on(
    world_position: vec3<f32>,
    normal: vec3<f32>,
    to_viewer: vec3<f32>,
    base: vec3<f32>,
    shininess: f32,
    specular_strength: f32,
) -> vec3<f32> {
    var out = vec3<f32>(0.0);
    let lamps = min(uniforms.point_light_count.x, MAX_POINT_LIGHTS);

    for (var index = 0u; index < lamps; index++) {
        let lamp = uniforms.point_lights[index];

        // a lamp whose range does not reach here contributes exactly nothing,
        // because the falloff is zero at the range rather than merely small.
        // Skipped before any work rather than inside `point_light` after the
        // shadow lookups, so a building's worth of lamps costs what the few
        // reaching this pixel cost. Compared squared, to save the root.
        let offset = lamp.position_range.xyz - world_position;
        let range = lamp.position_range.w;
        if range <= 0.0 || dot(offset, offset) >= range * range {
            continue;
        }

        let slot = point_shadow_slot(index);
        var reaching = 1.0;
        if slot >= 0 {
            let towards = normalize(lamp.position_range.xyz - world_position);
            reaching = min(
                point_shadow(lamp, u32(slot), world_position, normal),
                contact_shadow(world_position, normal, towards),
            );
        }

        out += point_light(
            lamp,
            reaching,
            world_position,
            normal,
            to_viewer,
            base,
            shininess,
            specular_strength,
        );
    }

    return out;
}

fn point_light(
    lamp: PointLight,
    reaching: f32,
    world_position: vec3<f32>,
    normal: vec3<f32>,
    to_viewer: vec3<f32>,
    base: vec3<f32>,
    shininess: f32,
    specular_strength: f32,
) -> vec3<f32> {
    let range = lamp.position_range.w;
    if range <= 0.0 {
        return vec3<f32>(0.0);
    }

    let offset = lamp.position_range.xyz - world_position;
    let distance = length(offset);
    let left = 1.0 - clamp(distance / range, 0.0, 1.0);
    let faded = left * left;
    if faded <= 0.0 {
        return vec3<f32>(0.0);
    }

    let to_light = normalize(offset);
    let lambert = max(dot(normal, to_light), 0.0);
    if lambert <= 0.0 {
        return vec3<f32>(0.0);
    }

    if reaching <= 0.0 {
        return vec3<f32>(0.0);
    }

    let light = lamp.color_intensity.rgb * lamp.color_intensity.a * faded * reaching;
    let half_vector = normalize(to_light + to_viewer);
    // A shininess of nought or less is a surface with no highlight at all.
    // Spec 0020: the power only makes the spot smaller, and a small spot at
    // full strength on anything curved is a bead of plastic. Cloth and skin
    // have no spot.
    let specular = select(
        light
            * specular_strength
            * pow(max(dot(normal, half_vector), 0.0), max(shininess, 1.0)),
        vec3<f32>(0.0),
        shininess <= 0.0,
    );

    return base * light * lambert + specular;
}

// Blinn-Phong, matching Light::shade in src/lighting.rs. Keep the two in step.
// The cut-out prepass, per spec 0047. No colour: this exists only so that a
// surface with holes in it can put its depth in the buffer, which the plain
// prepass cannot do because it has no texture bound and would fill the holes
// in. Everything the fragment survives here, it survives in `fs_main` too,
// because both ask the same question of the same texel.
// Spec 0075: how far a view ray may be said to travel through a see-through
// thing. Past this the medium has closed up anyway and the number is only a
// way of asking the depth buffer a question it cannot answer.
const FURTHEST_THROUGH: f32 = 100.0;

// Spec 0075: how much of the light falling into a room the room gives back,
// which is what a surface turned away from you reflects while nothing in this
// engine knows what is above it.
const ROOM: f32 = 0.3;

// Spec 0075: how much of a surface reflects rather than lets through, by the
// angle you meet it at.
//
// Schlick, with the dielectric 0.04. Water's own is 0.02 and glass's is 0.04,
// and one number for both of them is nearer either than no number at all.
fn fresnel(cos_theta: f32) -> f32 {
    let f0 = 0.04;

    return f0 + (1.0 - f0) * pow(1.0 - clamp(cos_theta, 0.0, 1.0), 5.0);
}

// Spec 0075: how far the ray travels through this thing before it meets what
// is behind it, in world units, or nought when there is nothing behind it to
// measure to.
//
// The depth here holds the solid things, which were drawn and written before
// this pass ran. Where it holds nothing, this knows nothing: the medium ends
// at its own back face, which is not in any buffer, because a see-through
// thing writes no depth. A pane of glass with the sky behind it is that case
// and so is a pool with the sky past its rim, and both get the alpha the game
// wrote rather than a frustum's worth of absorption.
//
// Sample zero of the multisampled buffer, the same one the march reads. Which
// sample it is matters to an edge and not to a surface spread over thousands
// of pixels.
fn depth_through(at: vec4<f32>) -> f32 {
    let recorded = textureLoad(scene_depth, vec2<i32>(at.xy), 0);
    if recorded >= 1.0 {
        return 0.0;
    }

    let near = uniforms.contact.y;
    let far = uniforms.contact.z;

    let behind = linear_depth(recorded, near, far);
    let here = linear_depth(at.z, near, far);

    return clamp(behind - here, 0.0, FURTHEST_THROUGH);
}

// **Where in a texture's alpha a surface begins, per spec 0119.** A texture
// is often a field rather than a stencil: cloud cover, wear, rust, frost, how
// far a dissolve has burned. What turns a field into a surface is deciding
// how thick it has to be to be there, and baked into the picture that
// decision cannot move. Here it is two numbers an instance carries, so one
// picture serves every setting of it.
//
// Nought over one is the alpha exactly as sampled, which is what every
// surface in every game on this engine carried before the term arrived.
fn cut_alpha(sampled: f32, at: f32, over: f32) -> f32 {
    return saturate((sampled - at) / max(over, 1e-6));
}

// Half a turn and a whole one, which nothing else in this file had wanted.
const PI: f32 = 3.14159265;
const TAU: f32 = 6.28318531;

// Where a picture wrapped round the model's own middle is read, for a point
// in model space. Spec 0132.
//
// The inverse of `MeshData::sphere`'s own uv, which lays longitude down as
// `1 - u` so that a picture reads the right way round from outside. One
// account of which way round it is: xanadu's `world::maps_at` is the same
// mapping forwards, and a map built the other way is a world mirrored.
fn wrapped_at(at: vec3<f32>) -> vec2<f32> {
    let way = normalize(at);
    let down = acos(clamp(way.y, -1.0, 1.0));
    let round = atan2(way.z, way.x);

    return vec2<f32>(fract(1.0 - round / TAU), down / PI);
}

// What the mask says about a fragment, per spec 0132: one where nothing
// asked for a mask, since `TextureId::FLAT` is opaque.
//
// **At level nought, and not because of the derivatives.** A mip of a
// cut-out is an average of a field, and an average of a field sits near the
// threshold, so a coast three levels down dissolves into a band of
// half-land. That it also needs no derivatives, and so may be read after a
// branch where spec 0129 forbids the implicit kind, is the second reason
// rather than the first.
fn masked(in: VertexOutput) -> vec4<f32> {
    return textureSampleLevel(
        mask_texture,
        surface_sampler,
        wrapped_at(in.model_position),
        0.0
    );
}

// How many steps the ball of air is cut into along a ray. Spec 0122.
//
// Sixteen. A density that falls as a power of the height left has no closed
// form worth having, so the ray is sampled; at this thinness sixteen is
// under a thousandth of the column against a hundred and twenty-eight, and
// it is one pass rather than the seventy-two layers of blending a stack of
// shells was.
const AIR_STEPS: i32 = 16;

// How wide the air's own terminator is, as a share of the world's radius.
//
// **Twilight, where a shadow on a wall is an edge.** Spec 0121's
// `BLOCKED_SOFT` stands in for the sun being half a degree wide, which on a
// wall is a band a few centimetres across. Air is not a wall: the sun goes
// on lighting the sky for a long while after it has left the ground, and on
// Earth civil twilight reaches about six degrees past the terminator, which
// is a tenth of the radius.
//
// It also buys the sampling. Sixteen steps crossing a hard edge flip one
// whole sample's worth at a time, which drew the terminator as sixteen
// concentric arcs: the first thing anybody would call banding, in the one
// place this spec exists to take banding out. A band wider than the step
// spreads each flip over several of them.
const AIR_TWILIGHT: f32 = 0.10;

// Where a ray from the eye meets a ball, as the two distances along it.
//
// `x` is where it goes in and `y` where it comes out, and `y` under `x` is a
// ray that misses. The eye is the origin, per spec 0051.
fn through_a_ball(way: vec3<f32>, middle: vec3<f32>, radius: f32) -> vec2<f32> {
    let along = dot(middle, way);
    let off = dot(middle, middle) - along * along;
    let half = radius * radius - off;

    if half <= 0.0 {
        return vec2<f32>(1.0, -1.0);
    }

    let reach = sqrt(half);

    return vec2<f32>(along - reach, along + reach);
}

// Where in the air's own row to read a height, as a texture coordinate.
//
// **Inside the first and last texel's own middles, because the one sampler
// this engine has repeats.** The row is a ramp from the ground to the top
// of the air, and the sampler filters linearly across the seam: at the top
// of the column it blends the thinnest air in the table with the thickest,
// which is the first texel. Seen from orbit that drew a bright arc round
// the planet, detached from its limb by a band of nothing, with the densest
// air in the table painted on the outside of the sky. Jake, of the whole
// of it: *go after the air.*
//
// The width comes from the texture rather than from a number here, so a
// row of any length is read at its texel centres and nothing has to be
// told how long it is.
fn a_texel_of_its_own(up: f32) -> f32 {
    let wide = f32(textureDimensions(surface_texture, 0).x);
    let half = 0.5 / max(wide, 1.0);

    return clamp(up, half, 1.0 - half);
}

// The air along a ray, as the colour it lends and the depth of it. Spec
// 0122.
//
// **The whole of the column on this pixel and not this surface's share of
// it.** The air is drawn as one sphere at its own top and what the fragment
// returns is worked out from the ray: where it enters the air, where it
// leaves, and the ground if the ground is in the way. `lighting::through_air`
// in Rust is the other copy.
fn the_air_along(way: vec3<f32>, tint: vec4<f32>, on: vec3<f32>, floor: f32) -> vec4<f32> {
    let middle = uniforms.air_ball.xyz;
    let ground = uniforms.air_ball.w;
    let top = uniforms.air_top.x;

    if top <= 0.0 {
        return vec4<f32>(0.0);
    }

    // **The column runs from this surface's own radius down to its own
    // floor**, which is what lets a game stack more than one of them: the
    // air over a cloud deck is one shell and the air under it is another,
    // so the deck gets the share of the column that is actually in front
    // of it rather than all of it. `on` is the fragment, which stands on
    // the shell, so the shell's radius needs no uniform of its own.
    let over = length(on - middle);
    let under = ground + clamp(floor, 0.0, 1.0) * top;

    let sky = through_a_ball(way, middle, over);
    if sky.y <= sky.x {
        return vec4<f32>(0.0);
    }

    // from the eye or from where the air begins, whichever is further along,
    // so that standing inside it the column starts at your own feet
    // (`from` is a reserved word in WGSL and the error it gives names the
    // line rather than the word)
    var starts = max(sky.x, 0.0);
    var ends = sky.y;
    // and cut at the floor, which the air cannot be seen through
    let land = through_a_ball(way, middle, under);
    if land.y > land.x && land.x > starts {
        ends = min(ends, land.x);
    }

    if ends <= starts {
        return vec4<f32>(0.0);
    }

    let step = (ends - starts) / f32(AIR_STEPS);
    var deep = 0.0;
    var lent = vec3<f32>(0.0);

    for (var n = 0; n < AIR_STEPS; n = n + 1) {
        let at = way * (starts + step * (f32(n) + 0.5));
        let up = clamp((length(at - middle) - ground) / top, 0.0, 1.0);
        let air = textureSampleLevel(
            surface_texture,
            surface_sampler,
            vec2<f32>(a_texel_of_its_own(up), 0.5),
            0.0
        );
        let here = air.a * step;
        // **And the sun at this sample, not at the surface.** Spec 0122
        // asked once for the fragment, on the grounds that the air is thin
        // against the distances spec 0121's test is about. It is not: this
        // air is half as deep as its world is round, so the one point the
        // question was asked at was the sphere's own near face, 168 metres
        // in front of the ground, and its terminator cut a clean arc across
        // the planet's lit face. Jake saw it as a shadow opposite the sun.
        let lit = the_world_in_the_way(at, -uniforms.light_direction.xyz, AIR_TWILIGHT);

        deep = deep + here;
        lent = lent + air.rgb * here * lit;
    }

    if deep <= 0.0 {
        return vec4<f32>(0.0);
    }

    // **A cover and not a sum of alphas.** What a depth of air means is
    // `1 - exp(-depth)`, which is what a stack of them was approaching one
    // layer at a time.
    return vec4<f32>(lent / deep * tint.rgb, 1.0 - exp(-deep * tint.a));
}


// What the air between the eye and a surface does to it. Spec 0140.
//
// **One term, where `the_air_along` above walks sixteen.** That one answers
// for a shell: the column standing in front of a surface at its own radius,
// out to wherever the air ends, which crosses a lot of heights and has to be
// marched. This one answers for the eye: the column from here to there,
// which on any world whose air is deep against what you can see of its
// ground is at one thickness the whole way. `lighting::air_covers` is the
// same sum in Rust.
//
// **The eye is the origin**, per spec 0051, so how far off a fragment is, is
// the length of its own position and nothing is subtracted.
//
// A game that never calls `Scene::air_about_you` leaves `a` at nought here
// and this returns what it was given.
fn through_the_air_about_you(shaded: vec3<f32>, at: vec3<f32>) -> vec3<f32> {
    let a_metre = uniforms.air_near.a;

    if a_metre <= 0.0 {
        return shaded;
    }

    let covers = 1.0 - exp(-length(at) * a_metre);

    return mix(shaded, uniforms.air_near.rgb, covers);
}

@fragment
fn fs_cutout(in: VertexOutput) {
    // cut first, so a surface that casts a shadow casts the shape it is
    // actually drawn in, and read the same way `fs_main` reads it so the
    // two halves of a cut-out cannot say different things
    //
    let read = textureSample(surface_texture, surface_sampler, in.uv);
    // the alpha alone here: a shadow is a shape and has no colour, and the
    // mask's rgb is spec 0134's business in `fs_main`
    let sampled = vec4<f32>(
        read.rgb,
        cut_alpha(min(read.a, masked(in).a), in.cut.x, in.cut.y)
    );

    if sampled.a < CUTOUT {
        discard;
    }
}

// Spec 0075: what the lighting came to, kept apart so that water can be shaded
// out of the same arithmetic rather than a copy of it.
struct Lit {
    shaded: vec3<f32>,
    highlight: vec3<f32>,
    base: vec4<f32>,
    normal: vec3<f32>,
    to_viewer: vec3<f32>,
    light: vec3<f32>,
}

// The normal a bump map leaves, per spec 0110.
//
// **The frame comes off the derivatives and not off a tangent attribute.**
// A tangent on every vertex would change the vertex format sixteen games
// build against, every mesh builder and the OBJ loader, for a thing a
// handful of surfaces use. Taken from how the world position and the texture
// coordinate change across the screen, it costs nothing outside this file.
//
// What it gives up is that the frame is the plane's and not the mesh's: it
// is right for a floor, a wall and a road, and wrong where the uv is
// stretched hard or the surface folds inside a triangle.
//
// **The derivatives are taken before anything branches.** They are only
// defined in uniform control flow, so reading them after a return on a
// per-fragment test is a frame built out of whatever the neighbouring
// fragment happened to be doing.
// The surface's own frame at this fragment, which spec 0110's `bent` built
// inline and spec 0144 also needs.
//
// `tangent` and `bitangent` are along u and along v, in metres, so their
// lengths say what one unit of each is worth in the world. `ok` is false
// where the uv does not change across the screen, which leaves a frame of
// nothing and a normal built from it would be noise.
struct Frame {
    tangent: vec3<f32>,
    bitangent: vec3<f32>,
    along: vec2<f32>,
    /// What divides `tangent` to leave the gradient of u in the world: the
    /// volume the three derivatives span. Spec 0144.
    ///
    /// **Because this frame's axes are not metres per unit of uv.** The
    /// cotangent construction below is the dual basis times that volume,
    /// which spec 0110 never had to care about: it normalises both axes
    /// and uses their directions alone. Relief needs the size as well, and
    /// taking the length for the size is wrong by a factor that changes
    /// with the screen derivatives, which is a per pixel error and draws
    /// as salt and pepper. It did, for an hour, 2026-12-09.
    volume: f32,
    ok: bool,
};

// **Along a y that runs up the picture, which is not the y the derivative is
// taken along.** The usual snippet for this frame is written for OpenGL,
// whose window y points up, and this engine's points down. Taken straight
// across, both axes come out negated, which is the map turned half a turn
// about the normal. Wrong since 277a12a and found 2026-11-22 by
// `bumps::tests::a_bump_leans_the_normal_the_way_its_channels_say`.
//
// **The derivatives are taken here and nowhere under a branch.** They are
// only defined in uniform control flow, so a caller has to reach this while
// all its lanes are still together.
fn frame_of(normal: vec3<f32>, world: vec3<f32>, uv: vec2<f32>) -> Frame {
    let along_x = dpdx(world);
    let along_y = -dpdy(world);
    let uv_x = dpdx(uv);
    let uv_y = -dpdy(uv);

    let across_y = cross(along_y, normal);
    let across_x = cross(normal, along_x);
    let tangent = across_y * uv_x.x + across_x * uv_y.x;
    let bitangent = across_y * uv_x.y + across_x * uv_y.y;
    let along = vec2<f32>(dot(tangent, tangent), dot(bitangent, bitangent));
    let volume = dot(along_x, across_y);

    var out: Frame;
    out.tangent = tangent;
    out.bitangent = bitangent;
    out.along = along;
    out.volume = volume;
    out.ok = along.x > 0.0 && along.y > 0.0;
    return out;
}

// How many steps the ray takes through the height field. Spec 0144.
//
// **Fixed, and walked whether or not it needs them all.** A loop that stops
// when it has crossed the surface is the same picture for a third of the
// cost, and it is a loop whose length is per fragment: every texture read
// after it would be in non-uniform control flow, which is why every sample
// below names its own gradients.
const RELIEF_STEPS: i32 = 24;

// Where a slanted ray actually meets a surface with depth, as a texture
// coordinate. Spec 0144.
//
// **The other copy is `Instance::relief_shift` in `scene.rs`**, which is the
// arithmetic alone so that it can be asked questions without a GPU.
//
// The ray enters the height field at the top and walks down it. At each step
// it has gone a little further along the surface and a little deeper, and the
// field has a height at the place it has reached: the first step where the
// ray is lower than the field is the step that has crossed it, and the
// crossing is between that step and the one before. Reading the two and
// walking between them is what keeps the shift smooth, since sixteen steps
// over a bubble is four texels and a stair of four texels is a stair you can
// see.
//
// `grads` are the gradients of the unshifted uv, taken by the caller while
// its lanes were together, because every read in here is under a loop.
fn relieved(in: VertexOutput, normal: vec3<f32>, frame: Frame, grads: vec4<f32>) -> vec2<f32> {
    if in.relief <= 0.0 || !frame.ok {
        return in.uv;
    }

    let towards = normalize(-in.world_position);
    let up = dot(towards, normal);

    // **And the slant stops counting past a point.** The shift is the
    // depth over the cosine, so a pool seen from eye level asks for a
    // march six bubbles long and gets twenty four steps to do it in: four
    // texels a step across a feature sixteen texels wide, which samples
    // the field at random and draws salt and pepper. Held at a quarter,
    // the furthest a ray travels is four times the depth, which over this
    // many steps is finer than a texel.
    //
    // What it gives up is that relief stops deepening past that slant.
    // A surface at grazing is most of a screen's foreshortening anyway:
    // what the eye reads there is the parting, and the parting is still
    // the largest it ever gets.
    if up <= 0.0 {
        return in.uv;
    }

    let slant = max(up, 0.25);

    if abs(frame.volume) < 1e-12 {
        return in.uv;
    }

    // how much of u and of v a step of one metre through the world is
    let grad_u = frame.tangent / frame.volume;
    let grad_v = frame.bitangent / frame.volume;
    // the way along the surface the ray came from, in metres
    let flat = towards - normal * up;
    // and the whole of it, if the ray went all the way to the bottom: down
    // by the depth is along the surface by the depth over the cosine, and
    // away from the eye rather than towards it
    let furthest_world = -flat * (in.relief / slant);
    let furthest = vec2<f32>(
        dot(furthest_world, grad_u),
        dot(furthest_world, grad_v)
    );
    let step = furthest / f32(RELIEF_STEPS);

    var walked = vec2<f32>(0.0);
    var ray = 1.0;
    var field = textureSampleGrad(bump_texture, surface_sampler, in.uv, grads.xy, grads.zw).a;
    var was_ray = ray;
    var was_field = field;

    for (var n = 0; n < RELIEF_STEPS; n = n + 1) {
        if ray <= field {
            break;
        }

        was_ray = ray;
        was_field = field;
        walked = walked + step;
        ray = ray - 1.0 / f32(RELIEF_STEPS);
        field = textureSampleGrad(
            bump_texture, surface_sampler, in.uv + walked, grads.xy, grads.zw
        ).a;
    }

    // between the step that crossed and the one before it
    let now = field - ray;
    let before = was_field - was_ray;
    let how = clamp(now / max(now - before, 1e-5), 0.0, 1.0);

    return in.uv + walked - step * how;
}

fn bent(normal: vec3<f32>, world: vec3<f32>, uv: vec2<f32>) -> vec3<f32> {
    return bent_at(
        normal,
        frame_of(normal, world, uv),
        uv,
        vec4<f32>(dpdx(uv), dpdy(uv))
    );
}

// The same, with the frame already built and the picture read somewhere other
// than under the pixel. Spec 0144.
//
// **Bent at where the ray met the surface and not at where the pixel is.**
// A relief map that moves the colour and leaves the light where it was is
// two surfaces in one: the shading says the bump is here and the picture
// says it is there, and at a slant they part by more than a bubble.
fn bent_at(normal: vec3<f32>, frame: Frame, uv: vec2<f32>, grads: vec4<f32>) -> vec3<f32> {
    let bump = textureSampleGrad(
        bump_texture, surface_sampler, uv, grads.xy, grads.zw
    ).xyz * 2.0 - 1.0;

    // the flat pixel, which is what all but a handful of draws bind
    if abs(bump.x) < 0.01 && abs(bump.y) < 0.01 {
        return normal;
    }
    if !frame.ok {
        return normal;
    }

    // **Each of the two to its own length, and not both to the longer.** A
    // bump map is written in tangent space, where a half in red means half
    // a unit along u whatever u is worth in metres. Scaled by the longer of
    // the two, the shorter axis keeps the ratio between them, so on the
    // arcade's village street, 72 metres of u against 10 of v, the green
    // channel came through at a seventh of what it asked for and the street
    // read flat.
    return normalize(
        frame.tangent * (bump.x * inverseSqrt(frame.along.x))
            + frame.bitangent * (bump.y * inverseSqrt(frame.along.y))
            + normal * bump.z
    );
}

// **The normal and the texel both come in rather than being read here**, per
// spec 0124 and spec 0129. A bent normal takes screen derivatives and a
// `textureSample` with no level picks its own mip from them, so both have to
// be reached by every lane of a group together. Every caller of this has a
// per-fragment branch above it: `fs_main` returns early on `in.air`. So the
// caller does both while all its lanes are still together and hands the
// results over.
//
// The derivative was the half of it that Dawn named first. Hoisting it alone
// moved the refusal to the sample and left every browser build black, which
// is why this takes two things and not one.
fn lit_surface(in: VertexOutput, normal: vec3<f32>, read: vec4<f32>) -> Lit {
    let to_light = normalize(-uniforms.light_direction.xyz);
    let to_viewer = normalize(uniforms.camera_position.xyz - in.world_position);

    let lambert = max(dot(normal, to_light), 0.0);
    let light = uniforms.light_color.rgb * uniforms.light_color.a;
    let diffuse = light * lambert;

    var specular = vec3<f32>(0.0);
    if lambert > 0.0 && in.shininess > 0.0 {
        let half_vector = normalize(to_light + to_viewer);
        specular = light
            * in.specular
            * pow(max(dot(normal, half_vector), 0.0), max(in.shininess, 1.0));
    }

    // **And where in that alpha the surface begins, per spec 0119.** A
    // texture is often a field rather than a stencil, and what turns a field
    // into a surface is deciding how thick it has to be to be there. Baked
    // into the picture that decision cannot move; here it is two numbers an
    // instance carries, so one picture serves every setting of it.
    //
    // Before the discard and before the tint, so a texel cut away costs the
    // sample and no more and the instance's own alpha still means a share of
    // whatever survives. Nought over one is the alpha exactly as sampled,
    // which is every surface this engine drew before the term arrived.
    // **The lower of its own alpha and the mask's**, per spec 0132. A
    // surface cut by a picture laid over the whole of it keeps the holes its
    // own picture has, and a draw that asked for no mask reads the plain
    // one, which is white and opaque, so this line is `read` for
    // everything that came before the mask existed.
    //
    // **And its colour as well as its alpha**, per spec 0134. A mask is a
    // picture laid over the whole of a surface and read by direction, so
    // where it says what colour the ground under it is, that answer is per
    // fragment where the instance's own tint is per draw. The world's
    // kinds are one mesh each and a mesh's edge is a triangle's edge, so
    // grass met sand along a sawtooth of slivers 42 metres long. The grain
    // still changes at that edge. The colour no longer does.
    let over = masked(in);
    let sampled = vec4<f32>(
        read.rgb * over.rgb,
        cut_alpha(min(read.a, over.a), in.cut.x, in.cut.y)
    );

    // and a texel the texture says is not there is not drawn, per spec 0047.
    // Before anything is lit, so what is dropped costs the sample and no
    // more. A dropped fragment writes no depth either, which is what lets
    // this sit in the opaque pass with nothing sorted: it is a cutout and
    // not blending, which is the thing spec 0037 ruled out.
    //
    // Every texture this engine is given writes full alpha unless it was
    // built by `text::stencilled`, so nothing that did not ask for a cutout
    // comes near this.
    //
    // **Asked of an opaque draw and no other.** The cutout is the answer to
    // one objection, that blending has to be sorted, and a translucent draw
    // has already answered it: spec 0018 draws it in its own pass, far side
    // then near, with the depth write off. There is nothing left for a
    // discard to save there, and what it costs is every value between
    // nothing and `CUTOUT`. The arcade's carved runes are the case that
    // found it. Their texture carries how much of each texel the chisel
    // covered, and under the old rule every edge in it was cut at 0.35:
    // the strokes came out a staircase and the soft skirt round them a
    // hard collar. Nought is still nought, because a texel at nought
    // blends nothing.
    if in.color.a >= 1.0 && sampled.a < CUTOUT {
        discard;
    }

    let base = in.color * sampled;

    // **And a surface that is its own light asks the room for none.** Spec
    // 0147. Everything below this line is the room: two ray marches for the
    // shadow, the sun's own term, the lamps and the spots. Fog takes none of
    // it and pays for all of it, and fog is the thing drawn over half a
    // frame, so this is where the cost of it was.
    //
    // It gives the sun's colour back all the same, which costs two
    // multiplies and is what spec 0102's water reads to work out what a
    // surface hands back. No highlight: a highlight is the sun reflected,
    // and nothing is reflecting here.
    if in.unlit > 0.5 {
        return Lit(base.rgb * in.glow, vec3<f32>(0.0), base, normal, to_viewer, light);
    }

    // shadow dims what the light contributes, never the ambient fill. The map
    // knows about distance and is wrong about contact; the march is the other
    // way round, so the darker of the two is the answer. See spec 0029.
    let lit = min(
        min(
            shadow_factor(in.world_position, normal, to_light),
            contact_shadow(in.world_position, normal, to_light),
        ),
        // and the world itself, per spec 0121, which is what makes night on
        // a ball. It dims what the light gives and never the ambient fill,
        // the fill being the sky and not the sun: the same line spec 0029
        // draws for a shadow.
        the_world_in_the_way(in.world_position, to_light, BLOCKED_SOFT),
    );


    // **And whatever light it has of its own, which owes nothing to the
    // room.** Spec 0105. Before this, a lamp's glass was a surface with a
    // colour past one and it glowed only in so far as the ambient lifted
    // it, so the same fitting read as lit glass under a bright sky and as
    // a grey box under a dim one. `glow` is nought for everything that
    // does not ask, so nothing drawn before the term moved.
    var shaded = base.rgb * (in.glow + uniforms.ambient.rgb + diffuse * lit) + specular * lit;

    // the lamps on top of the sun. The sun's own `lit` does not touch them: a
    // lamp inside a shadow still lights what is next to it. A lamp that asked
    // to cast carries its own shadow instead, per spec 0022.
    shaded += lamps_on(
        in.world_position,
        normal,
        to_viewer,
        base.rgb,
        in.shininess,
        in.specular,
    );

    // and the spots, which do cast, so each carries its own shadow
    let spots = min(uniforms.spot_light_count.x, MAX_SPOT_LIGHTS);
    for (var index = 0u; index < spots; index++) {
        shaded += spot_light(
            uniforms.spot_lights[index],
            index,
            in.world_position,
            normal,
            to_viewer,
            base.rgb,
            in.shininess,
            in.specular,
        );
    }

    return Lit(shaded, specular * lit, base, normal, to_viewer, light);
}

// The ball of air, lit. Spec 0122.
//
// **Not a surface, which is why neither entry point shades it.** It is
// drawn as one sphere at its own top and what comes back is the column
// along this pixel's ray, so what it lends is the game's own picture of
// the air by height rather than anything about the sphere's own normal.
//
// Both `fs_main` and `fs_sky` ask, since whether the air writes depth is
// the game's business and not this function's.
fn the_air_here(in: VertexOutput) -> vec4<f32> {
    let way = normalize(in.world_position - uniforms.camera_position.xyz);

    // **And the only light on it is whether the world is in the way**, per
    // spec 0121, asked inside the integral at each sample. What colour
    // daylight makes the air is the game's, the same as it is for every
    // other thing hung in its sky: shading it again here is the scene's
    // whole sun on top of a colour that already had it, which the first
    // build did and which read as a blue shroud over the planet.
    // spec 0122: one past the flag is this shell's own floor, as a share
    // of how far the air goes over the ground
    return the_air_along(way, in.color, in.world_position, in.air - 1.0);
}

// What a solid surface comes to, for the two entry points that differ only
// in whether spec 0140's air is drawn over it. Spec 0141.
fn a_solid_here(in: VertexOutput, through_air: bool) -> vec4<f32> {
    // **Bent and sampled before the air is tested**, per spec 0129. Both take
    // screen derivatives, and this returns early on `in.air`, which is as
    // per-fragment as a value gets: taken after the branch, Dawn refuses the
    // whole module and every browser build draws black.
    //
    // So an air fragment pays for one texture fetch it throws away. The
    // alternative is an entry point of its own, which is what this file does
    // for water and for glass; the air is not worth a pipeline yet.
    //
    // **And the gradients with them**, per spec 0144: every read inside the
    // relief march is under a loop whose length is per fragment, so each
    // names the gradients of the uv this fragment came in with.
    let facing_normal = normalize(in.normal);
    let grads = vec4<f32>(dpdx(in.uv), dpdy(in.uv));
    let frame = frame_of(facing_normal, in.world_position, in.uv);
    let uv = relieved(in, facing_normal, frame, grads);
    let facing = bent_at(facing_normal, frame, uv, grads);
    // the instance color tints what is sampled rather than replacing it
    let read = textureSampleGrad(surface_texture, surface_sampler, uv, grads.xy, grads.zw);

    if in.air > 0.0 {
        return the_air_here(in);
    }

    let surface = lit_surface(in, facing, read);

    // **Spec 0141: and whether the air between the eye and this is drawn
    // over it.** A pipeline answers this and not an instance, so the branch
    // is one way for every fragment of a draw.
    if !through_air {
        return vec4<f32>(surface.shaded, surface.base.a);
    }

    return vec4<f32>(
        through_the_air_about_you(surface.shaded, in.world_position),
        surface.base.a
    );
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return a_solid_here(in, true);
}

// The same surface with spec 0140's air left off it, per spec 0141.
@fragment
fn fs_airless(in: VertexOutput) -> @location(0) vec4<f32> {
    return a_solid_here(in, false);
}

// What the sun lends a sky that takes it, per spec 0123. Nothing at all for a
// backdrop, which is spec 0086 and every sky that came before.
//
// **The sun's own term and none of the rest of a surface's.** The same
// lambert `fs_main` works out, the same colour and strength, and spec 0121's
// test for whether the world itself is in the way, which is what gives a
// shell its night. Not the shadow map, not the lamps, not the highlight: each
// of those was one of spec 0086's ways for a sky to come out in patches, and
// a cloud deck is a hundred metres of nothing away from all three.
//
// `BLOCKED_SOFT` rather than `AIR_TWILIGHT`, because a deck is a surface and
// not a column of air: where it goes into the planet's shadow it goes out the
// way the ground does.
//
// **The normal comes in rather than being read here**, per the engine's spec 0124. It is
// `bent` by the bump map, and `bent` takes screen derivatives, which have to
// be reached by every lane in the group together: this function returns early
// on `in.sun`, which is as non-uniform as a value gets. The caller bends it
// before any of that.
//
// **The angle without its sign, because a shell has two sides in one place.**
// A deck you can fly over and stand under is `two_sided`, which is the same
// surface twice with the normals reversed, and until there was a lambert on
// it the two copies drew the same colour. With one they disagree: the lit
// copy and the dark copy blend over each other and the deck comes out at
// about half the light everywhere, with the terminator washed nearly flat.
//
// Which side of the world a point is on is not this term's question and never
// was. Spec 0121's ball answers it, and answers it the same for both copies,
// so where the sign would have mattered the world is already in the way.
fn sun_on_a_sky(in: VertexOutput, facing: vec3<f32>, reaches: f32) -> vec3<f32> {
    if in.sun <= 0.0 {
        return vec3<f32>(0.0);
    }

    let to_light = normalize(-uniforms.light_direction.xyz);
    let lambert = abs(dot(facing, to_light));

    return uniforms.light_color.rgb * uniforms.light_color.a * lambert * reaches * in.sun;
}

// How much of the fill a sky has where the world stands between it and the
// sun. Spec 0138.
//
// **Not nothing, which is where spec 0135 left it.** Taking the fill out
// along with the sun is right in direction and wrong at the end of it: the
// night half of a cloud deck came out pure black, under a sky the game has
// given a night colour of its own and over ground that keeps its fill and
// reads as night. From 190 km over xanadu the clouds the other side of the
// terminator were ink shards on a lit planet, which is what sent this
// looking.
//
// What is left is `ambient.w`, which the game sets and which is nought
// unless it does, so nothing drawn before this is drawn differently.
fn the_fill_reaches_a_sky(reaches: f32) -> f32 {
    return mix(uniforms.ambient.w, 1.0, reaches);
}

// How much of the day reaches a sky that stands somewhere. Spec 0135.
//
// **The fill as well as the sun, which is the half that was missing.** A
// deck's own colour is daylight, handed over by the game, and the fill
// multiplies it on every fragment the shell has. So the night side of a
// world wore a full day's cloud: from 58 km out over xanadu the decks put
// twenty to thirty levels on the dark half of the planet, flat, with no
// lean toward the sun at all, and that is most of what washed the
// terminator away. Jake: *the shadow of the earth doesn't seem to match
// where the sun is.*
//
// Only a sky that takes the sun's angle. A backdrop at the far plane has
// `in.sun` at nought, per spec 0086, and the stars behind a world are not
// lit by its sun and must not be dimmed by its shadow.
fn the_day_reaches_a_sky(in: VertexOutput) -> f32 {
    if in.sun <= 0.0 {
        return 1.0;
    }

    return the_world_in_the_way(
        in.world_position,
        normalize(-uniforms.light_direction.xyz),
        BLOCKED_SOFT
    );
}

// Spec 0086: what stands behind everything is not a surface the sun falls on.
//
// A backdrop is the sky, and the sun is in it rather than on it. Drawn
// through `fs_main` a dome takes the directional light like a solid, so the
// half of it turned toward the sun is brighter, and where `max(dot(N, L), 0)`
// clips at nought there is a hard edge across the sky in the shape of the
// dome's own terminator. xanadu had that edge over its garden and it was
// read as a fault in the storm's picture four times before anybody turned the
// sun off and watched it go.
//
// So: the colour, what the picture says, and the fill. No lambert, no
// highlight, no shadow, no lamps. A thing at the far plane is out of range of
// every lamp and behind every shadow, and each of those terms was another way
// for a sky to come out in patches.
//
// Which mesh this is, is not the game's to say twice: it is whichever one was
// handed to `Scene::backdrop`, and the renderer marks it there.
//
// **Spec 0123: unless the sky is a surface at a place.** A shell on a round
// world is the thing spec 0086 is not about. A cloud deck over a globe stands
// somewhere, and the sun reaches one side of it and not the other, so drawn
// with no lambert at all it is white from limb to limb while the ground under
// it dims into the terminator. What that read as was a planet wrapped in
// cloud with no day on it. `Instance::sun` is how much of the sun's angle
// this one takes and it is nought unless a game says otherwise, which is
// every sky but xanadu's decks.
@fragment
fn fs_sky(in: VertexOutput) -> @location(0) vec4<f32> {
    // **Bent and sampled before anything branches**, per spec 0124 and spec
    // 0129: a bent normal takes screen derivatives and a `textureSample` with
    // no level picks its mip from them, and both `sun_on_a_sky` and the air
    // test below return early. Both sat under the air test until spec 0129,
    // which is what the comment had always said they must not do.
    let facing = bent(normalize(in.normal), in.world_position, in.uv);
    let read = textureSample(surface_texture, surface_sampler, in.uv);

    if in.air > 0.0 {
        return the_air_here(in);
    }
    let sampled = vec4<f32>(read.rgb, cut_alpha(read.a, in.cut.x, in.cut.y));
    let base = in.color * sampled;
    // **And the fill goes out with the sun on a shell that stands
    // somewhere**, per spec 0135. One answer, read once and handed to both
    // terms, since a deck lit on one side and filled on both is a deck with
    // no night on it.
    let reaches = the_day_reaches_a_sky(in);

    return vec4<f32>(
        base.rgb * (uniforms.ambient.rgb * the_fill_reaches_a_sky(reaches)
            + sun_on_a_sky(in, facing, reaches)),
        base.a
    );
}


// Spec 0075: water, which answers the angle you look at it and how much of it
// the ray goes through.
//
// Its own entry point rather than a branch in `fs_main` on the alpha, because
// alpha in this engine is not only a medium with a thickness. The arcade draws
// its grass see-through, and a blade of grass is edge on from nearly
// everywhere: shaded this way the whole field went grey. What is water is
// something a game says when it hands the mesh over, per `add_water_mesh`.
// **Glass: a target sampled where the fragment is, not where the mesh says.**
// Spec 0092.
//
// This is what makes a mirror a mirror. The map from a point on the glass to
// the point of the reflection that belongs there is projective and depends on
// where the eye is, so no texture coordinate on the mesh can carry it. Spec
// 0090 said it could and was wrong.
//
// The same turn from a clip position to a texture coordinate that
// `contact_shadow` and `shadow_factor` already make, with one difference: x
// is negated. Spec 0090's equivalence is that the view from behind the glass
// plus one flip in x is the true reflection, and
// `a_camera_behind_the_glass_and_a_flip_is_a_true_mirror` is what holds the
// axis. Flipping y as well is the mistake that looks almost right.
//
// No lighting. What a mirror shows is a scene that was lit when it was drawn,
// and lighting it again would light it twice.
@fragment
fn fs_glass(in: VertexOutput) -> @location(0) vec4<f32> {
    let ndc = in.clip.xyz / in.clip.w;
    let uv = vec2<f32>(ndc.x * -0.5 + 0.5, ndc.y * -0.5 + 0.5);

    let reflected = textureSample(surface_texture, surface_sampler, uv);

    // the tint multiplies, so white is a mirror and anything past one glows,
    // which is how every other colour in this engine behaves
    return vec4<f32>(reflected.rgb * in.color.rgb, in.color.a);
}

/// What share of the light falling on the far side of a water surface comes
/// out of the near side. Spec 0102.
///
/// **Past one, and it is not a share.** The light that comes through is
/// multiplied by the water's own colour on the way, which for the arcade's
/// pool is a fifth of the red and half the green, so a number under one
/// leaves a lamp a hand's breadth under the surface making no mark on it at
/// all. At 0.55 the term was there and nobody could see it. What keeps the
/// far end of a pool from washing out is the falloff, which is already in
/// `point_light`: a lens at the bottom lights the surface barely at all.
const COMES_THROUGH: f32 = 2.2;
// Spec 0043's six ripples, worked out where they are looked at rather
// than where a node happens to be. Spec 0160.
//
// **The other copy is `water::ripples` in Rust**, which carries the
// reasoning and the table both of them read: six waves, each going its
// own way at its own speed, each crest bent along its own length so the
// sum is chop rather than corduroy.
//
// Summed per vertex, every one of these waves fell through Elysium's
// crossing, whose nodes are 2.3 metres apart where the longest of them
// is 86 centimetres. What comes back is horizontal: add it to a normal,
// times how steep the body was told to be, and normalize.
const CHOPS: array<vec4<f32>, 6> = array<vec4<f32>, 6>(
    vec4<f32>(0.36, 7.3, 2.1, 0.55),
    vec4<f32>(0.73, 11.1, 2.6, 0.40),
    vec4<f32>(1.10, 16.9, 3.2, 0.29),
    vec4<f32>(1.93, 25.7, 3.9, 0.21),
    vec4<f32>(2.30, 39.1, 4.7, 0.15),
    vec4<f32>(2.67, 59.4, 5.6, 0.11),
);

// How far a crest bends along its own length, and how quickly.
const BENDS: f32 = 1.7;
const WANDERS: f32 = 0.37;

fn ripples(at: vec3<f32>, since: f32, across: f32) -> vec3<f32> {
    var fine = vec3<f32>(0.0);

    for (var n = 0; n < 6; n++) {
        let wave = CHOPS[n];

        // a wave smaller than the pixel looking at it is dropped rather
        // than drawn: see `water::ripples`, which says what it costs
        let held = 1.0 - smoothstep(0.5, 1.0, across * wave.y / PI);

        if held <= 0.0 {
            continue;
        }

        let sin_ = sin(wave.x);
        let cos_ = cos(wave.x);
        let across = at.x * cos_ + at.z * sin_;
        let along = at.z * cos_ - at.x * sin_;

        let wander = along * wave.y * WANDERS;
        let phase = across * wave.y + since * wave.z + BENDS * sin(wander);

        let lean = wave.w * cos(phase);
        let sideways = lean * BENDS * WANDERS * cos(wander);

        fine += vec3<f32>(
            -(cos_ * lean - sin_ * sideways),
            0.0,
            -(sin_ * lean + cos_ * sideways),
        ) * held;
    }

    return fine;
}

// The normal a body of water meets the eye with: the grid's own slope
// with spec 0160's ripples laid over it. A draw that asked for no chop
// gets the normal it came with, which is every water this engine drew
// before the term arrived.
//
// **Horizontal and in the world's axes**, which is how `water::ripples`
// writes it and is right to within the curve of a world: Elysium's
// crossing leans by nine tenths of a degree end to end, and a ripple a
// tenth of a metre long does not care.
fn chopped(in: VertexOutput) -> vec3<f32> {
    let normal = normalize(in.normal);

    // how much water one pixel of this one covers, which is what says
    // which of the six waves can be drawn at all.
    //
    // **Taken before the water is asked whether it has a chop**, and
    // not after. A derivative is the difference across a quad of
    // fragments and it may only be asked where every fragment of that
    // quad asks it, so a `dpdx` inside the branch below is a shader
    // Tint refuses outright: `'dpdy' must only be called from uniform
    // control flow`. Naga on this machine compiles it and the window
    // looks right, which is how it shipped and left the browser build
    // a black screen, every mesh pipeline in it invalid.
    let across = max(
        length(dpdx(in.world_position)),
        length(dpdy(in.world_position)),
    );

    if in.chop.x <= 0.0 {
        return normal;
    }

    return normalize(
        normal + ripples(in.world_position, in.chop.y, across) * in.chop.x
    );
}


@fragment
fn fs_water(in: VertexOutput) -> @location(0) vec4<f32> {
    let surface = lit_surface(
        in,
        bent(chopped(in), in.world_position, in.uv),
        textureSample(surface_texture, surface_sampler, in.uv),
    );

    // Both faces, so the far side of a skirt reads the same as the near side.
    // A normal pointing away is a surface seen from behind rather than a
    // surface edge on.
    let glance = fresnel(abs(dot(surface.normal, surface.to_viewer)));

    // Beer's law. The alpha a game writes is what one world unit of the stuff
    // stops rather than what the whole of it stops, so one number does the
    // shallow end and the deep end and the far wall closes up by itself. With
    // nothing behind it to measure to, the number a game wrote is all there is
    // and it stands.
    let path = depth_through(in.clip_position);
    var through = surface.base.a;
    if path > 0.0 {
        through = 1.0 - pow(1.0 - surface.base.a, path);
    }

    // What it gives back is the fill, a share of the sun, and the sun's own
    // highlight, and all of it is a stand-in until something draws what is
    // actually above the water.
    //
    // The fill alone was tried first and is too dark: water turned away from
    // you reflects the room, and a room is brighter than the fill that lights
    // its shadows. The whole of the sun is too bright, and made a pool read as
    // milk. ROOM is the share between them, which is what a room of ordinary
    // surfaces gives back of the light falling into it, since the things in a
    // room are not mirrors.
    //
    // The highlight is on this side of the mix because a highlight is the light
    // source reflected, and everything reflected belongs with everything else
    // reflected.
    let given_back = uniforms.ambient.rgb + surface.light * ROOM + surface.highlight;

    return water_over(in, surface, glance, through, given_back);
}

// What a water surface comes to once its reflection is worked out, which is
// the half of it [`fs_water`] and [`fs_water_glass`] share.
fn water_over(
    in: VertexOutput,
    surface: Lit,
    glance: f32,
    through: f32,
    given_back: vec3<f32>,
) -> vec4<f32> {
    // **And what fell on the other side comes through.** Spec 0102. A lamp
    // under the surface is behind it from the room, so none of the above
    // reaches it: the lambert on the face you can see is negative and a
    // light behind a surface lights nothing. What a pool light actually
    // does is send light up through the water, and that is this term, taken
    // with the normal turned round and no highlight, because a highlight is
    // the source reflected and this one is not reflected at all.
    //
    // The lamps only, not the sun. The sun is on the same side as the eye
    // for every body of water in this building, and asking for it would be
    // a second shadow lookup for a number that is nought.
    let through_it = lamps_on(
        in.world_position,
        -normalize(in.normal),
        surface.to_viewer,
        in.color.rgb,
        0.0,
        0.0,
    ) * COMES_THROUGH;

    // **And the air over it, the same as the ground round it.** A lake a
    // kilometre off that stays sharp while its own shore goes soft reads as
    // a hole in the haze rather than as water.
    return vec4<f32>(
        through_the_air_about_you(
            mix(surface.shaded, given_back, glance) + through_it,
            in.world_position
        ),
        mix(through, 1.0, glance),
    );
}

// How far a ripple moves the picture the water gives back. Spec 0159.
//
// **In clip space, so a wave a metre across moves the reflection by about
// what a wave a metre across should.** The tilt is a direction in the
// world and the picture is read on the screen, so the same turn of the
// view projection that puts a vertex on the screen puts the tilt there
// too, and the division by `w` is what makes a ripple a hundred metres
// off move the picture a hundredth of what the same ripple moves at your
// feet.
//
// A half. At one the far bank came apart into stripes, a surface at
// grazing having most of a screen's worth of water behind every pixel;
// under a quarter the reflection is a mirror with a sheen on it.
const RIPPLES: f32 = 0.5;

// Spec 0159: water that gives back a mirror's picture rather than a guess
// at the room.
//
// **[`fs_water`] with its reflection drawn instead of invented.** The one
// term that shader could not know is what is above the surface, and its
// own note says so: what it does with the fill, a share of the sun and
// the highlight is a stand-in. Where the game hangs a mirror in the
// water's plane and hands the water that picture, the stand-in is a
// picture of the sky, the far bank and whatever is standing on it.
//
// **Read at the fragment and not at a texture coordinate**, per spec
// 0092, which is what makes a mirror a mirror: the map from a point on
// the surface to the point of the reflection belonging there is
// projective. Moved by [`RIPPLES`], which is the whole of the difference
// between water and a sheet of glass lying in a field.
//
// The picture comes back whole rather than tinted. Everything about how
// much of it survives is in the angle: `fresnel` hands back a few per
// cent looking straight down and nearly all of it at grazing, which is
// what water does, and the water's own colour is what the other side of
// that mix is made of.
@fragment
fn fs_water_glass(in: VertexOutput) -> @location(0) vec4<f32> {
    // **Its own colour and no picture.** The texture bound to a pane is
    // the mirror's target, so reading it by `uv` would wrap a picture of
    // the world round the surface. The tint is the whole of the base.
    let surface = lit_surface(
        in,
        bent(chopped(in), in.world_position, in.uv),
        vec4<f32>(1.0),
    );
    let glance = fresnel(abs(dot(surface.normal, surface.to_viewer)));

    // **How far this patch tilts, against the surface it is part of.** The
    // chop and the bump are both in the shaded normal and neither is in
    // the geometry, so the difference between the two is the ripple. The
    // lie of the surface comes off the derivatives rather than a uniform,
    // which is what lets this work on water bent round a world.
    let lying = normalize(cross(dpdx(in.world_position), dpdy(in.world_position)));
    let tilt = surface.normal - lying * dot(surface.normal, lying);
    let moved = uniforms.view_projection * vec4<f32>(tilt * RIPPLES, 0.0);
    let ndc = in.clip.xyz / in.clip.w;
    let uv = clamp(
        vec2<f32>(ndc.x * -0.5 + 0.5, ndc.y * -0.5 + 0.5) - moved.xy / in.clip.w * 0.5,
        vec2<f32>(0.0),
        vec2<f32>(1.0),
    );
    let reflected = textureSample(surface_texture, surface_sampler, uv).rgb;

    let path = depth_through(in.clip_position);
    var through = surface.base.a;
    if path > 0.0 {
        through = 1.0 - pow(1.0 - surface.base.a, path);
    }

    return water_over(in, surface, glance, through, reflected + surface.highlight);
}
