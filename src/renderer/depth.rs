//! The depth buffer, and the pipeline settings that go with it.
//!
//! See `specs/0009-depth.md`. The values here are plain data so they can be
//! checked without a GPU; the texture itself needs a device.

/// Depth only, 32 bit float. No stencil, because nothing here uses one.
///
/// A float and not a norm, which is the half of spec 0117 that is usually the
/// obstacle and was already true here: the reversal only buys anything in a
/// buffer whose steps get finer as the value does.
pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// What the scene's depth is cleared to at the start of a frame.
///
/// Nought, because spec 0117 puts the far plane there. Written here beside
/// [`state`], since a clear that disagrees with the compare is a frame in
/// which nothing passes the test or everything does, and the two have to be
/// read together to see it.
pub const CLEAR: f32 = 0.0;

/// How many samples a pixel may be worked out from, best first.
///
/// Spec 0052: every edge in every game on this engine was a staircase, because
/// nothing here was ever multisampled. It shows worst on thin repeated
/// geometry seen at a glancing angle, where the arcade's bath house ceiling
/// ribs turned into a shimmering band about ten metres out, and it is paid for
/// everywhere else in jagged outlines nobody named.
///
/// **A ladder and not one number.** Four was it, on the usual reasoning that
/// four is what everything supports and is most of what there is to win. Four
/// is not most of it on a shallow edge: four samples give five levels of
/// coverage and a near horizontal edge needs more than five to stop reading as
/// a staircase, which the ribs went on doing. Eight gives nine.
///
/// The best the device will give, so a device that has eight gets eight and
/// one that has only four is not dropped to one for it.
pub const SAMPLES: [u32; 3] = [8, 4, 1];

/// The counts the WebGPU specification guarantees of every format, and so the
/// only ones a device will take until it has been asked to answer for itself.
pub const GUARANTEED: [u32; 2] = [4, 1];

/// The best of them this device will give for both formats.
///
/// Both, because the colour and the depth hang off one pass and have to agree.
///
/// `beyond_the_spec` is whether the device was built with
/// `TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES`, and without it the answer is
/// capped at [`GUARANTEED`] however much the flags offer. The flags come off
/// the adapter and say what the hardware can do; the device says what it will
/// accept, and the two are not the same question. Asked only the first, this
/// engine put eight samples on a depth buffer on a machine whose hardware has
/// eight and whose device had not been told it could use them, and died in
/// validation on startup.
pub fn samples(
    colour: wgpu::TextureFormatFeatureFlags,
    deep: wgpu::TextureFormatFeatureFlags,
    beyond_the_spec: bool,
) -> u32 {
    SAMPLES
        .iter()
        .copied()
        .filter(|count| beyond_the_spec || GUARANTEED.contains(count))
        .find(|count| colour.sample_count_supported(*count) && deep.sample_count_supported(*count))
        .unwrap_or(1)
}

/// How the depth the world was drawn into is bound for a shader to read.
///
/// **One account of it, because three pipelines read that depth and the
/// shader each of them is built from switches on the same count.** The
/// mesh pass asked `samples > 1` here and the two cloud passes said `true`
/// outright, so on a device that gives one sample every cloud pipeline was
/// built against a layout its own shader disagreed with. In a browser that
/// is a black canvas and nothing in the console; the field, the plate and
/// the help text all fail to draw, with no error anybody sees. Found by
/// hand on 2026-12-24, by capping the count to measure what multisampling
/// costs in a browser.
///
/// That is the path a visitor gets whose device will not give four, which
/// is the whole of what spec 0052's ladder is for.
pub fn bound_as(samples: u32) -> wgpu::BindingType {
    wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Depth,
        view_dimension: wgpu::TextureViewDimension::D2,
        // the depth it reads is the one the world is drawn into, so when
        // that is multisampled this is too, and the march in spec 0029
        // loads one sample of it
        multisampled: samples > 1,
    }
}

/// The depth buffer is the size of the surface, and is rebuilt whenever that
/// changes. A stale one would test this frame's fragments against last size's
/// depths.
///
/// Multisampled to match the colour it is attached beside, because a pass's
/// attachments must agree on how many samples they hold.
pub fn descriptor(width: u32, height: u32, samples: u32) -> wgpu::TextureDescriptor<'static> {
    wgpu::TextureDescriptor {
        label: Some("Depth Texture"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: samples.max(1),
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        // sampled as well as attached, because spec 0029 marches through it
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT.union(wgpu::TextureUsages::TEXTURE_BINDING),
        view_formats: &[],
    }
}

/// What the mesh pipeline declares once spec 0029's prepass has settled depth
/// for it: nearer fragments still win, but nothing writes, because the buffer
/// is being read at the same time and a pass cannot do both.
pub fn read_only_state() -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        depth_write_enabled: Some(false),
        ..state()
    }
}

/// What the 3D pipeline declares: nearer fragments win, and they write their
/// depth so later ones are tested against them.
pub fn state() -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: FORMAT,
        depth_write_enabled: Some(true),
        depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    }
}

/// What an outline declares, per spec 0046: tested, and not written.
///
/// Not written, because a wireframe that occludes the wireframe behind it
/// hides the comparison, and because this pass shares the mesh pass's
/// read-only depth attachment.
///
/// No depth bias here, though an outline badly wants one: its job is to trace
/// a collider that usually agrees with the wall it is drawn over, and two
/// surfaces at one depth fight. wgpu refuses a bias on anything that is not
/// triangles, and this is lines, so the nudge toward the camera is done in
/// `outline.wgsl` instead. Written down because a bias was tried here first
/// and the validation error names the reason.
pub fn outline_state() -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        depth_write_enabled: Some(false),
        ..state()
    }
}

/// 3D geometry culls its back faces, counter-clockwise winding facing the
/// camera. Quads do not, per spec 0001, so they keep the default.
pub fn mesh_primitive_state() -> wgpu::PrimitiveState {
    wgpu::PrimitiveState {
        topology: wgpu::PrimitiveTopology::TriangleList,
        front_face: wgpu::FrontFace::Ccw,
        cull_mode: Some(wgpu::Face::Back),
        ..Default::default()
    }
}

/// Translucent geometry tests against the depth buffer but does not write to
/// it. Writing would let the near wall of a shape hide its far wall, which is
/// the thing you are meant to be able to see through it. Opaque geometry drawn
/// earlier still hides what is behind it, because the test stays on.
pub fn translucent_state() -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        depth_write_enabled: Some(false),
        ..state()
    }
}

/// Translucent geometry is drawn twice over, because blending takes the far
/// side before the near one and nothing sorts the triangles. Culling the front
/// faces leaves the inside of a shape, culling the back ones leaves the
/// outside, and drawing those in that order is back to front for anything that
/// is roughly convex.
pub fn translucent_primitive_state(cull: wgpu::Face) -> wgpu::PrimitiveState {
    wgpu::PrimitiveState {
        cull_mode: Some(cull),
        ..mesh_primitive_state()
    }
}

/// The depth buffer and its view, kept together so a resize replaces both.
pub struct DepthTexture {
    pub view: wgpu::TextureView,
    pub size: (u32, u32),
    /// How many samples it holds, which everything attached beside it and
    /// every pipeline drawing into it has to agree with.
    pub samples: u32,
}

impl DepthTexture {
    pub fn new(device: &wgpu::Device, width: u32, height: u32, samples: u32) -> Self {
        let descriptor = descriptor(width, height, samples);
        let texture = device.create_texture(&descriptor);

        Self {
            view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
            size: (descriptor.size.width, descriptor.size.height),
            samples: descriptor.sample_count,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hall this was written for is 16.6 metres long.
    const CAMERA: Depth = Depth {
        near: 0.1,
        far: 100.0,
    };

    /// Spec 0117: four times as far is four times as coarse, where it used
    /// to be sixteen times. That is the whole of what the reversal bought.
    ///
    /// Measured against a far plane distant enough that the other half of
    /// `resolves_at` is not pulling on it, since the second assertion is
    /// about that half and the first would be reading both at once.
    #[test]
    fn what_the_buffer_resolves_grows_with_the_distance_and_not_its_square() {
        let long = Depth {
            near: 0.1,
            far: 10_000.0,
        };
        let near = long.resolves_at(5.0);
        let far = long.resolves_at(20.0);

        assert!(
            (far / near - 4.0).abs() < 0.01,
            "five metres resolves {:.9} and twenty resolves {:.9}, a ratio of {:.2}",
            near,
            far,
            far / near
        );

        // and it comes back in again on the way to the far plane, because the
        // depth being stored is heading for nought
        assert!(
            CAMERA.resolves_at(90.0) < CAMERA.resolves_at(50.0),
            "ninety metres out of a hundred resolved {:.9}, which is no finer \
             than the fifty it peaks at",
            CAMERA.resolves_at(90.0)
        );
    }

    /// And the number itself, because a law with the wrong constant in it
    /// still obeys the law.
    ///
    /// A seventh of a millimetre before spec 0117 and a sixth of a thousandth
    /// of one after it, which is the hundredfold this was done for.
    #[test]
    fn the_buffer_resolves_under_two_microns_across_the_hall() {
        let across = CAMERA.resolves_at(16.6);

        assert!(
            (across - 1.65e-6).abs() < 1e-7,
            "across the hall it resolves {:.9} metres, not about 0.00000165",
            across
        );
    }

    /// A gap and the distance it starts fighting at are each other backwards.
    #[test]
    fn a_gap_and_the_distance_it_fights_past_undo_each_other() {
        for z in [1.0f32, 5.0, 16.6, 50.0].iter().copied() {
            let back = CAMERA.fights_past(CAMERA.resolves_at(z));

            assert!(
                (back - z).abs() < 0.01,
                "a gap resolved at {:.2} metres came back as fighting past {:.2}",
                z,
                back
            );
        }
    }

    /// Faces in one plane fight wherever you stand.
    #[test]
    fn faces_in_one_plane_fight_from_no_distance_at_all() {
        assert_eq!(
            CAMERA.fights_past(0.0),
            0.0,
            "two faces in one plane were given a distance to fight past"
        );
    }

    /// Past the widest gap there is nothing to compare, and the widest gap is
    /// the one that only fights half way to the far plane.
    ///
    /// Half way and not at the far plane, per spec 0117: that is where
    /// `resolves_at` peaks now, and a gap that only just fights fights there
    /// and nowhere else.
    #[test]
    fn the_widest_gap_that_fights_is_the_one_half_way_out() {
        let widest = CAMERA.widest();

        assert!(
            (CAMERA.fights_past(widest) - CAMERA.far * 0.5).abs() < 0.5,
            "the widest gap of {:.9} fights past {:.1}, not {:.1}",
            widest,
            CAMERA.fights_past(widest),
            CAMERA.far * 0.5
        );

        // and a hair wider than that never fights anywhere
        assert!(
            CAMERA.fights_past(widest * 1.5).is_infinite(),
            "a gap half again as wide still fights somewhere, at {:.1}",
            CAMERA.fights_past(widest * 1.5)
        );
    }

    /// A camera with nothing between its planes answers rather than giving a
    /// NaN, because a game is allowed to set a silly one.
    ///
    /// It used to have to answer finitely. Since spec 0117 an infinity is an
    /// answer and not a failure: it is what `fights_past` says of a gap that
    /// never fights anywhere, and a camera with no range in it resolves
    /// nothing, so every gap is one of those.
    #[test]
    fn a_camera_with_no_depth_at_all_still_answers() {
        let flat = Depth {
            near: 0.0,
            far: 0.0,
        };

        assert!(
            flat.resolves_at(10.0).is_finite(),
            "a camera with no range resolved {:?}",
            flat.resolves_at(10.0)
        );
        assert!(
            !flat.fights_past(1e-4).is_nan(),
            "a camera with no range gave {:?}",
            flat.fights_past(1e-4)
        );
    }

    #[test]
    fn the_prepass_writes_what_the_mesh_pass_tests() {
        // the prepass settles depth and the mesh pass reads it, so they have to
        // agree on the format and on which fragment wins. See spec 0029.
        assert_eq!(state().depth_write_enabled, Some(true));
        assert_eq!(state().format, read_only_state().format);
        assert_eq!(state().depth_compare, read_only_state().depth_compare);
    }

    #[test]
    fn the_mesh_pass_does_not_write_depth() {
        // a pass cannot write the buffer it is sampling, and spec 0029 has it
        // sampling this one
        assert_eq!(read_only_state().depth_write_enabled, Some(false));
        assert_eq!(translucent_state().depth_write_enabled, Some(false));
    }

    #[test]
    fn translucent_geometry_tests_depth_without_writing_it() {
        let solid = state();
        let clear = translucent_state();

        assert_eq!(solid.depth_write_enabled, Some(true));
        assert_eq!(clear.depth_write_enabled, Some(false));
        // still tested, so solid things in front of it still hide it
        assert_eq!(clear.depth_compare, solid.depth_compare);
        assert_eq!(clear.format, solid.format);
    }

    #[test]
    fn translucent_geometry_is_drawn_from_both_sides() {
        let far = translucent_primitive_state(wgpu::Face::Front);
        let near = translucent_primitive_state(wgpu::Face::Back);

        assert_eq!(far.cull_mode, Some(wgpu::Face::Front));
        assert_eq!(near.cull_mode, Some(wgpu::Face::Back));
        // the near pass matches what solid geometry does, so the outside of a
        // see-through shape is lit the same way as the outside of a solid one
        assert_eq!(near.cull_mode, mesh_primitive_state().cull_mode);
        assert_eq!(far.front_face, mesh_primitive_state().front_face);
    }

    #[test]
    fn depth_texture_matches_the_surface() {
        let descriptor = descriptor(1280, 720, SAMPLES[0]);

        assert_eq!(descriptor.size.width, 1280);
        assert_eq!(descriptor.size.height, 720);
        assert_eq!(descriptor.format, FORMAT);
        assert!(descriptor
            .usage
            .contains(wgpu::TextureUsages::RENDER_ATTACHMENT));
    }

    #[test]
    fn resizing_recreates_the_depth_texture() {
        let before = descriptor(800, 600, SAMPLES[0]);
        let after = descriptor(1024, 768, SAMPLES[0]);

        assert_ne!(before.size, after.size);
        // a minimized window reports zero, which is not a legal texture size
        assert_eq!(descriptor(0, 0, SAMPLES[0]).size.width, 1);
        assert_eq!(descriptor(0, 0, SAMPLES[0]).size.height, 1);
    }

    /// Spec 0052: the depth buffer holds as many samples as the colour beside
    /// it, because a pass's attachments must agree on that.
    ///
    /// And a device that will not multisample gets one rather than nothing:
    /// `sample_count` of nought is not a texture at all, and a window that has
    /// been minimized already proved this function is asked for sizes nobody
    /// meant.
    #[test]
    fn the_depth_buffer_holds_as_many_samples_as_it_is_asked_for() {
        assert_eq!(descriptor(800, 600, SAMPLES[0]).sample_count, SAMPLES[0]);
        // and the ladder is a ladder: best first, ending at one, which is the
        // answer for a device that will give nothing. A ladder out of order
        // would hand back the worst count the device happens to support.
        assert!(
            SAMPLES.windows(2).all(|two| two[0] > two[1]),
            "the sample counts are not in order, best first: {:?}",
            SAMPLES
        );
        assert_eq!(SAMPLES.last().copied(), Some(1), "the ladder has no bottom");
        assert_eq!(descriptor(800, 600, 1).sample_count, 1);
        assert_eq!(descriptor(800, 600, 0).sample_count, 1);
        // and nothing here asserts that SAMPLES[0] itself is over one. That is a
        // constant, so an assertion about it cannot fail and proves nothing,
        // which clippy says and this repo has learned the hard way five times.
    }

    #[test]
    fn the_3d_pipeline_tests_depth() {
        let state = state();

        assert_eq!(state.format, FORMAT);
        assert_eq!(state.depth_write_enabled, Some(true));
        assert_eq!(
            state.depth_compare,
            Some(wgpu::CompareFunction::GreaterEqual)
        );
    }

    /// Spec 0117: the clear and the compare are one decision, and a pair that
    /// disagrees is a frame where nothing passes the test or everything does.
    #[test]
    fn what_the_buffer_is_cleared_to_is_the_far_plane() {
        assert_eq!(CLEAR, 0.0);
        assert_eq!(
            state().depth_compare,
            Some(wgpu::CompareFunction::GreaterEqual),
            "cleared to the far plane and keeping the nearer of two is \
             keeping the greater, so these two have to be read together"
        );
    }

    #[test]
    fn the_3d_pipeline_culls_back_faces() {
        let primitive = mesh_primitive_state();

        assert_eq!(primitive.cull_mode, Some(wgpu::Face::Back));
        assert_eq!(primitive.front_face, wgpu::FrontFace::Ccw);
    }

    /// Spec 0052: the best count the device will give, and both formats have
    /// to give it.
    ///
    /// The ladder exists because the fallback used to be a cliff: anything
    /// that would not give the one count this engine asked for got one sample
    /// and a staircase, where most of those devices would have given four.
    #[test]
    fn the_best_count_both_formats_will_give() {
        use wgpu::TextureFormatFeatureFlags as Flags;

        let all = Flags::MULTISAMPLE_X2 | Flags::MULTISAMPLE_X4 | Flags::MULTISAMPLE_X8;
        let four = Flags::MULTISAMPLE_X2 | Flags::MULTISAMPLE_X4;
        let none = Flags::empty();

        assert_eq!(super::samples(all, all, true), 8);
        assert_eq!(super::samples(four, four, true), 4);
        assert_eq!(super::samples(none, none, true), 1);
        // and the lower of the two wins, because they hang off one pass
        assert_eq!(
            super::samples(all, four, true),
            4,
            "the depth was asked for more than it has"
        );
        assert_eq!(
            super::samples(four, all, true),
            4,
            "the colour was asked for more than it has"
        );
    }

    /// Spec 0052: a device that answers only for the specification is not
    /// asked past it.
    ///
    /// This is the crash. The adapter on this machine reports eight samples on
    /// both formats, because the hardware has eight. A device built without
    /// `TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES` holds every format to what
    /// the WebGPU specification guarantees, which is one sample or four, and
    /// refuses the eight its own adapter just offered. The first build of the
    /// ladder asked the adapter, believed it, and aborted in
    /// `Device::create_texture` before a window ever opened.
    #[test]
    fn a_device_answering_only_for_the_spec_is_not_asked_past_it() {
        use wgpu::TextureFormatFeatureFlags as Flags;

        let all = Flags::MULTISAMPLE_X2 | Flags::MULTISAMPLE_X4 | Flags::MULTISAMPLE_X8;

        assert_eq!(super::samples(all, all, true), 8);
        assert_eq!(
            super::samples(all, all, false),
            4,
            "the hardware has eight and the device will not take eight"
        );

        // every rung of the ladder is either past the spec or guaranteed by
        // it, so nothing can be dropped to one by the cap alone
        for count in super::SAMPLES {
            assert!(
                count > 4 || super::GUARANTEED.contains(&count),
                "{} is neither guaranteed nor past the guarantee",
                count
            );
        }
    }
}

/// The step between two neighbouring values in the depth buffer, as a share
/// of the value held.
///
/// [`FORMAT`] holds a float in nought to one, and spec 0117 puts the near
/// plane at one and the far plane at nought. That is the whole of why this is
/// a share rather than an amount. Under the old way round, a long view spent
/// nearly all of itself crowded against one, where float32 steps by two to
/// the minus twenty fourth and nowhere else, so one constant in depth covered
/// everything. Reversed, the crowd sits against nought instead, where a float
/// has an exponent to spend and the step shrinks with the value.
///
/// Two to the minus twenty third, which is the step for a value just over a
/// power of two, and not the minus twenty fourth, which is the step just
/// under one. Taking the coarser of the two is the right way round: it says a
/// gap fights sooner than it really does rather than later.
pub const ULP: f32 = 1.0 / (1u32 << 23) as f32;

/// What the depth buffer can and cannot tell apart, which is a question about
/// how far away the surfaces are. See spec 0048.
///
/// Two surfaces that do not share a plane still fight once the gap between them
/// is finer than the buffer's step at that distance, and that step grows with
/// the square of the distance. A tolerance written as one number in metres is
/// therefore a tolerance that is right at one distance: a tenth of a millimetre
/// is what this buffer resolves at thirteen metres, which was a reasonable
/// number for the arcade's hall by accident and nothing anywhere else.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Depth {
    pub near: f32,
    pub far: f32,
}

impl Depth {
    /// Taken from the camera that will be looking, so the two numbers are not
    /// written down twice.
    pub fn of(camera: &crate::camera::Camera) -> Self {
        Self {
            near: camera.near,
            far: camera.far,
        }
    }

    /// How fine a gap the buffer still separates at `z` metres from the eye.
    ///
    /// The reversed projection maps a view depth to `near * (far - z) / (z *
    /// (far - near))`, whose slope is `near * far / ((far - near) * z * z)`.
    /// The stored float's own step is [`ULP`] of the value it holds, and that
    /// divided by the slope comes out as `ULP * z * (1 - z / far)`: the near
    /// plane cancels away entirely, and the distance enters once where it
    /// used to enter twice.
    ///
    /// **It does not only rise.** The buffer is at its coarsest half way to
    /// the far plane and gets finer again past that, because the depth it is
    /// storing is on its way to nought. Nothing beyond the far plane is
    /// drawn, so that end is clamped rather than allowed to go negative.
    pub fn resolves_at(&self, z: f32) -> f32 {
        let far = self.far.max(f32::EPSILON);

        (ULP * z * (1.0 - z / far)).max(0.0)
    }

    /// How far from the eye two surfaces `gap` apart stop being separable.
    ///
    /// The nearer of the two distances where [`resolves_at`] meets the gap,
    /// because what a caller wants to know is where it first goes wrong. They
    /// come apart again past the far side of that band, which is something
    /// this could not say before the reversal, since there was no far side.
    ///
    /// Nought for a gap of nought: faces in one plane fight wherever you stand,
    /// which is why that is the one case needing no distance at all. Infinite
    /// for a gap wider than [`widest`], which never fights at any distance.
    ///
    /// [`resolves_at`]: Depth::resolves_at
    /// [`widest`]: Depth::widest
    pub fn fights_past(&self, gap: f32) -> f32 {
        let gap = gap.max(0.0);

        if gap <= 0.0 {
            return 0.0;
        }

        let under = 1.0 - gap / self.widest().max(f32::EPSILON);

        if under < 0.0 {
            return f32::INFINITY;
        }

        self.far * 0.5 * (1.0 - under.sqrt())
    }

    /// The widest gap that can fight at any distance at all.
    ///
    /// Read off [`resolves_at`] at its peak rather than written out, so the
    /// two cannot come apart: half way to the far plane is where the buffer
    /// is coarsest. Anything wider than this is two surfaces wherever you
    /// stand and is not worth comparing.
    ///
    /// [`resolves_at`]: Depth::resolves_at
    pub fn widest(&self) -> f32 {
        self.resolves_at(self.far * 0.5)
    }
}

#[cfg(test)]
mod shader {
    /// Spec 0052: the mesh shader's depth type matches the samples it is built
    /// for.
    ///
    /// The bind group layout says whether the scene depth is multisampled and
    /// the shader says it again in its own type, and a pipeline whose two
    /// disagree does not build. Written multisampled and nothing else, as it
    /// was first, this engine could not open a window on any device that would
    /// not give four samples: the fallback spec 0052 promised drew as it
    /// always did crashed on startup instead.
    ///
    /// It went unnoticed because the one run that exercised it was read wrong.
    /// No window appeared, and that was taken for a screenshot that missed
    /// rather than a game that had died.
    #[test]
    fn the_shader_asks_for_the_depth_it_is_given() {
        let many = crate::renderer::mesh_source(super::SAMPLES[0]);
        let one = crate::renderer::mesh_source(1);

        assert!(
            many.contains("texture_depth_multisampled_2d"),
            "the multisampled shader asks for a plain depth texture"
        );
        assert!(
            one.contains("texture_depth_2d") && !one.contains("texture_depth_multisampled_2d"),
            "the fallback shader asks for a multisampled depth texture, so it will not build"
        );
        // and nothing else about the shader moved
        assert_eq!(
            many.len() - one.len(),
            "_multisampled".len(),
            "the two shaders differ by more than the depth type"
        );
    }

    /// Spec 0052: and every shader that reads that depth agrees with the
    /// way it is bound, at every count on the ladder.
    ///
    /// **The guard the two above could not give.** Both of them hold a
    /// shader against itself, and a shader is only half of a pipeline: the
    /// cloud passes bound the depth as multisampled whatever the count
    /// was, so at one sample each of them was built from a shader asking
    /// for a plain depth texture against a layout promising a multisampled
    /// one. Nothing here knew, because nothing here compared the two.
    #[test]
    fn every_shader_that_reads_the_depth_agrees_with_how_it_is_bound() {
        for count in super::SAMPLES {
            let bound = matches!(
                super::bound_as(count),
                wgpu::BindingType::Texture {
                    multisampled: true,
                    ..
                }
            );

            assert_eq!(
                bound,
                count > 1,
                "{} samples a pixel is bound as multisampled: {}",
                count,
                bound
            );

            for (what, source) in [
                ("mesh", crate::renderer::mesh_source(count)),
                (
                    "cloud",
                    crate::renderer::cloud_source(count, crate::renderer::cloud::MARCH_BY),
                ),
                (
                    "laid",
                    crate::renderer::laid_source(count, crate::renderer::cloud::MARCH_BY),
                ),
            ] {
                assert_eq!(
                    source.contains("texture_depth_multisampled_2d"),
                    bound,
                    "at {} samples the {} shader and the layout it is built \
                     against disagree about the depth, so the pipeline will \
                     not build and nothing is drawn",
                    count,
                    what
                );
            }
        }
    }

    /// Spec 0155's pass reads the same depth and had to make the same
    /// substitution, so it gets the same guard: a cloud pass that will not
    /// build on a device without multisampling takes the whole engine down
    /// at startup, exactly as the mesh one did.
    #[test]
    fn the_cloud_shader_asks_for_the_depth_it_is_given() {
        let many =
            crate::renderer::cloud_source(super::SAMPLES[0], crate::renderer::cloud::MARCH_BY);
        let one = crate::renderer::cloud_source(1, crate::renderer::cloud::MARCH_BY);

        assert!(
            many.contains("texture_depth_multisampled_2d"),
            "the multisampled cloud shader asks for a plain depth texture"
        );
        assert!(
            one.contains("texture_depth_2d") && !one.contains("texture_depth_multisampled_2d"),
            "the fallback cloud shader asks for a multisampled depth texture"
        );
        assert_eq!(
            many.len() - one.len(),
            "_multisampled".len(),
            "the two cloud shaders differ by more than the depth type"
        );
    }
}
