//! What a game wants drawn in 3D this frame.
//!
//! See `specs/0010-meshes.md`. A game pushes a mesh and a transform for each
//! thing it wants drawn, the same shape as `Geometry::push_quad`, and the
//! renderer batches everything sharing a mesh into one instanced draw.

use crate::collision::Aabb;
use crate::lighting::{
    Light, PointLight, SpotLight, MAX_POINT_LIGHTS, MAX_SHADOWING_POINT_LIGHTS, MAX_SPOT_LIGHTS,
};
use crate::mesh::Transform;
use crate::renderer::outline::Outline;
use glam::{Vec3, Vec4};
use std::collections::HashMap;

/// A mesh that has been uploaded to the GPU. Handing out a handle rather than
/// the buffers keeps a game from holding wgpu types, per the engine's
/// conventions.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MeshId(pub(crate) usize);

/// A texture that has been uploaded to the GPU, per spec 0011.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TextureId(pub(crate) usize);

/// A field of air a cloud's shape is read out of. Spec 0155.
///
/// **Its own kind and not a `TextureId`.** Only the cloud pass and the
/// tracer read one, nothing else may be drawn wearing it, and the mistake
/// of handing one to `push_textured` should be caught where it is written
/// rather than drawn as a smear.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VolumeId(pub(crate) usize);

impl TextureId {
    /// The one white pixel every untextured mesh is drawn with.
    pub const WHITE: TextureId = TextureId(0);

    /// And the one flat pixel every unbumped surface has for a bump map, per
    /// spec 0110. Straight out of the surface, so the shader's arithmetic
    /// comes back as the vertex normal.
    pub const FLAT: TextureId = TextureId(1);
}

/// What a draw call is keyed by: a mesh, the texture on it, the bump map
/// that bends its normals and the mask that cuts it.
///
/// **The bump is part of the key and not part of the instance**, per spec
/// 0110, for the reason every other texture is: it is bound once for a batch
/// and not per copy. Two draws of one mesh with different bump maps are two
/// batches, which is one more draw call and no wrong pixels. The mask is
/// there for the same reason, per spec 0132.
pub(crate) type Keyed = (MeshId, TextureId, TextureId, TextureId);

/// One copy of a mesh: where it is, and what color it is drawn in.
#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct Instance {
    /// An affine transform's four columns, three floats each: the row that
    /// would make them four is nought, nought, nought, one for every
    /// transform this engine makes, so it is not carried. Spec 0060.
    pub model: [[f32; 3]; 4],
    pub color: [f32; 4],
    /// How tight the specular highlight is, per spec 0012.
    pub shininess: f32,
    /// And how strong it is, nought to one, per spec 0012.
    ///
    /// **Tightness alone was the whole of a surface here, and it is not
    /// enough.** The highlight is added on top of the colour at the lamp's
    /// full intensity, so a near black floor still takes a full white spot,
    /// and the only way to quieten one was to make it so small it missed the
    /// pixel. xanadu ran `aim::VOID` to a quarter of a million doing that.
    /// This is the other knob: one multiplies the lobe's width, this one its
    /// height.
    pub specular: f32,
    /// How much of its own colour this one gives off, with nothing shining
    /// on it. Spec 0105.
    ///
    /// **Because a light source could not be drawn as one.** The shader is
    /// `base * (ambient + diffuse * lit) + specular * lit`, so a colour
    /// past one glows only in so far as the ambient lifts it: xanadu's
    /// lamps read as lit glass under a bright sky and as grey boxes under
    /// a dim one, and the day it pinned its indoor fill they went out. A
    /// fitting is not a surface that happens to be bright. It is the thing
    /// the light is coming from.
    ///
    /// Nought for everything this engine drew before the term arrived, so
    /// not one pixel of any game moved when it did.
    pub glow: f32,
    /// Where in its texture's alpha this surface begins, and how far up it
    /// takes to arrive. Spec 0119.
    ///
    /// **Because a threshold baked into a picture cannot move.** A texture is
    /// often a field rather than a stencil: cloud cover, wear, rust, frost,
    /// how far a dissolve has burned. What turns a field into a surface is
    /// deciding where it is thick enough to be there, and when that decision
    /// is made at bake time the only way to change it is to bake another
    /// picture. xanadu had four skies and 64 MB of them for exactly that
    /// reason, and every weather between two of them was a weather it could
    /// not draw.
    ///
    /// `Cut::WHOLE` is the picture itself and is what every surface in every
    /// game had before this, so not one pixel moved when it arrived.
    pub cut: Cut,
    /// How much more of this surface a ray that crosses it edge-on goes
    /// through than one that crosses it square. Spec 0120.
    ///
    /// **Because a shell of air is thin in front of you and deep at its
    /// own limb.** A sphere drawn at a flat alpha reads as a bubble of
    /// tinted glass: every part of it the same, and its edge no different
    /// from its middle. What makes a planet look like it has air round it
    /// is that the edge is bright, and the edge is bright because a ray
    /// that grazes the shell is inside it for a long way.
    ///
    /// The alpha is multiplied by `1 / cos`, where cos is how square the
    /// surface is to your eye, and this is the most that may come to. One
    /// is no change at all, which is what every surface in every game had
    /// before this.
    ///
    /// **Per instance and not per mesh, where spec 0075's water is per
    /// mesh.** That one had to be: it makes alpha mean a thickness, and
    /// the arcade draws its grass see-through, so a blade edge-on from
    /// nearly everywhere turned the whole field grey. A number that
    /// defaults to one asks nothing of anybody and is read by whoever
    /// wants it.
    pub air: f32,
    /// How much of the sun's own angle a sky takes, nought to one. Spec
    /// 0123.
    ///
    /// **Because a shell on a world is not a backdrop round your eye.**
    /// Spec 0086 took the lambert off a sky and was right to: a dome drawn
    /// round the camera wears its own terminator as a hard edge across the
    /// sky, and xanadu had that edge over its garden. A cloud deck on a
    /// round world is the other thing entirely. It is a surface at a place,
    /// and the sun falls on it exactly as it falls on the ground under it.
    /// Drawn with no lambert at all it stays white from limb to limb while
    /// the ground beneath it dims toward the terminator, which read as a
    /// planet wrapped in cloud with no day and no night on it.
    ///
    /// Nought is what spec 0086 does and what every sky in every game had
    /// before this, so not one pixel moved when the term arrived. One is
    /// the sun square on, the same term `fs_main` uses, with spec 0121's
    /// test for whether the world is in the way and nothing else: no
    /// highlight, no lamps, no shadow map.
    ///
    /// **A share and not a flag**, because cloud is lit by the sky as well
    /// as by the sun and a game may want to say how much of each.
    ///
    /// Read only where a sky is drawn. `fs_main` works the sun out from the
    /// fragment either way, so this says nothing about a solid surface,
    /// which is the same bargain `air` strikes.
    pub sun: f32,
    /// How deep the height field in this surface's bump map runs, in metres.
    /// Spec 0144.
    ///
    /// **Because a bump map has no depth and a bubble needs one.** Spec
    /// 0110 bends the normal, which tells the light where a surface faces
    /// and tells the eye nothing about where it is: a painted dome is lit
    /// as a dome and sits in exactly the plane of the quad, so it slides
    /// with the surface instead of against it and reads as paint. Jake, of
    /// xanadu's foam, 2026-12-09: *bubbles still look like texture on the
    /// water without their own volume.*
    ///
    /// What this does is move where the surface is read. A ray that comes
    /// in at a slant enters the height field at one place and meets its
    /// surface at another, so the texel you see is not the texel under
    /// your pixel, and the two part further the more edge-on you are.
    /// That parting is the whole of what reads as depth, and it is the one
    /// thing a normal map cannot do.
    ///
    /// The height is the bump map's alpha, which spec 0110 does not read,
    /// so a surface gets depth by writing one more channel of a texture it
    /// already has rather than by binding another.
    ///
    /// **In metres and not in texture units**, so a game says how deep its
    /// relief is in the world it built, and the same picture on a wall and
    /// on a pebble says the same thing about both.
    ///
    /// Nought is no relief at all, which is what every surface in every
    /// game had before this, so not one pixel moved when the term arrived.
    pub relief: f32,
    /// Whether the room's light reaches this one at all. Spec 0147.
    ///
    /// **Because fog pays for light it cannot use.** Everything in the mesh
    /// pass runs the same fragment: two ray marches for the shadow, the
    /// lamp loop, the spots. A surface that is its own light throws all of
    /// it away, and a soft see-through thing is the one that can least
    /// afford to, being drawn over half the frame and blended rather than
    /// tested. xanadu's steam measured 7.2 ms of GPU a frame on 2026-12-10
    /// and about 1 ms with this, for eight draws and 448 triangles: all of
    /// it was lighting work thrown away.
    ///
    /// Nought is the room lighting it, which is every surface every game on
    /// this engine has drawn, so not one pixel moved when the term arrived.
    pub unlit: f32,
    /// How far this surface's picture is slid along its own u and v, in
    /// units of the picture. Spec 0150.
    ///
    /// **Because a picture that moves is a picture, not a new picture.**
    /// A surface whose texture has to change every frame is a bake and an
    /// upload every frame, and what it is doing with them is moving a
    /// pattern it already had. xanadu's rainbow is the case this was
    /// written for: the bridge is light, and light that sits perfectly
    /// still reads as painted plastic.
    ///
    /// Added in the vertex stage, so it costs one add a vertex and nothing
    /// a fragment, and so everything downstream of `uv` sees the slid one:
    /// spec 0144's relief marches from there, and a constant offset leaves
    /// `dpdx` and `dpdy` alone, so the frame a bump map is read in does not
    /// move with it.
    ///
    /// The sampler repeats, so a picture meant to slide has to meet itself
    /// at its own edges. One that does not will show its seam going past.
    ///
    /// Nought and nought is where every picture in every game on this
    /// engine already lay, so not one pixel moved when the term arrived.
    pub drift: [f32; 2],
    /// How steep the painted ripples on this water are, and what its own
    /// clock reads. Spec 0160.
    ///
    /// **Because the ripples are worked out where they are looked at and
    /// not where the nodes are.** The six waves of spec 0043's chop are a
    /// tenth of a metre to a metre long; a pool's grid holds them and a
    /// crossing 150 metres across does not, so summed per vertex the same
    /// water is chop in one place and a smooth sheet in the other. The
    /// shader needs both numbers to draw them: how steep the body was
    /// told to be, and how long it has been running.
    ///
    /// **Filled by the renderer and not by a push**, from what
    /// [`add_water_mesh`] and [`update_water_mesh`] were told about the
    /// body. The ripple belongs to the water and not to the draw, so a
    /// game that draws its pool as plain material, as glowing glass and
    /// as a pane of a mirror does not have to say so three times, and
    /// cannot say it three different ways.
    ///
    /// Nought is no painted ripple, which is what every surface in this
    /// engine that is not water has and what water had before the term
    /// arrived.
    ///
    /// [`add_water_mesh`]: crate::renderer::Renderer::add_water_mesh
    /// [`update_water_mesh`]: crate::renderer::Renderer::update_water_mesh
    pub chop: [f32; 2],
}

unsafe impl bytemuck::Pod for Instance {}

/// And how many lamps a traced surface takes a highlight from, per spec
/// 0098.
///
/// **Half the mesh pass's sixty four.** Sixteen was the first go and the
/// glass room has eighteen of its own, so the cap was what the reflection
/// was lit by rather than the room. Each one is still another loop over
/// every fragment of the ball, which is why this is not simply sixty four.
pub const MAX_TRACED_LAMPS: usize = 32;
/// One instance a traced ray can meet, and where the mesh under it keeps
/// itself. Spec 0107's top level.
///
/// **The inverse and not the transform.** A ray is taken into each
/// instance's own space and the mesh's hierarchy answers there, which is
/// what makes 9,509 instances of 163 meshes cost 163 hierarchies rather
/// than 9,509.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// That inverse, as three rows of four.
    ///
    /// **Rows where `Instance::model` holds columns.** An affine inverse's
    /// last row is nought, nought, nought, one and is not carried either
    /// way; rows are what leaves the three that remain sixteen bytes each,
    /// which is what a storage buffer wants and what spares the shader a
    /// transpose.
    pub into_it: [[f32; 4]; 3],
    pub color: [f32; 4],
    /// The root of this mesh's own hierarchy, in the node pool.
    pub first_node: u32,
    /// Where the triangle order its leaves name starts.
    pub first_tri: u32,
    /// And where its triangles start, so a triangle number means something.
    pub first_index: u32,
    pub first_vertex: u32,
}

unsafe impl bytemuck::Zeroable for Placed {}
unsafe impl bytemuck::Pod for Placed {}

impl Placed {
    pub const SIZE: wgpu::BufferAddress = std::mem::size_of::<Self>() as wgpu::BufferAddress;
}

/// Where a surface begins in its texture's alpha, and how far up it takes to
/// arrive in full. Spec 0119.
///
/// **One type rather than two floats**, because they are one idea and
/// because a push that takes them apart runs out of arguments: the two
/// together are what turns a field into a surface, and neither says anything
/// on its own.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    /// Below this, in the texture's own alpha, there is nothing here.
    pub at: f32,
    /// And this much further up is all of it. A width and not a slope,
    /// because a width is the thing you can see: it is how soft the edge is,
    /// in the units the picture is written in.
    pub over: f32,
}

unsafe impl bytemuck::Zeroable for Cut {}
unsafe impl bytemuck::Pod for Cut {}

impl Cut {
    /// The whole picture, which is the alpha exactly as the texture wrote it
    /// and what every surface in every game on this engine carries.
    pub const WHOLE: Self = Self { at: 0.0, over: 1.0 };
}

unsafe impl bytemuck::Zeroable for Instance {}

impl Instance {
    pub const SIZE: wgpu::BufferAddress = std::mem::size_of::<Self>() as wgpu::BufferAddress;
    pub const DESC: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
        array_stride: Self::SIZE,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &wgpu::vertex_attr_array![
            3 => Float32x3,
            4 => Float32x3,
            5 => Float32x3,
            6 => Float32x3,
            7 => Float32x4,
            8 => Float32,
            9 => Float32,
            10 => Float32,
            11 => Float32x2,
            12 => Float32,
            13 => Float32,
            14 => Float32,
            15 => Float32,
            16 => Float32x2,
            17 => Float32x2
        ],
    };

    /// A surface with no painted ripple on it, which is everything that
    /// is not water. Spec 0160.
    pub const STILL: [f32; 2] = [0.0, 0.0];

    /// A surface that is neither mirror nor chalk.
    pub const DEFAULT_SHININESS: f32 = 32.0;

    /// A highlight at the lamp's full strength, which is what this engine did
    /// before it could be told otherwise.
    ///
    /// Every push but `push_surface` hands this out, so nothing drawn by any
    /// game moved when the term arrived.
    pub const DEFAULT_SPECULAR: f32 = 1.0;

    /// A surface with no light of its own, which is all of them unless a
    /// game says otherwise. Spec 0105.
    pub const DEFAULT_GLOW: f32 = 0.0;

    /// A picture lying where its quad put it, which is every picture in
    /// every game on this engine unless one says otherwise. Spec 0150.
    pub const NO_DRIFT: [f32; 2] = [0.0, 0.0];

    /// A surface the room lights, which is all of them unless a game says
    /// otherwise. Spec 0147.
    pub const ROOM_LIT: f32 = 0.0;
    /// And one that is its own light and takes none of the room's.
    pub const ITS_OWN_LIGHT: f32 = 1.0;

    /// A surface that is the whole of its picture. Spec 0119.
    pub const DEFAULT_CUT: Cut = Cut::WHOLE;
    /// And not the ball of air, which is all of them but one. Spec 0122.
    ///
    /// **This field was spec 0120's `slant`**, which thickened a surface
    /// the more edge-on it was and existed so that a stack of shells could
    /// stand in for an atmosphere. 0122 draws the atmosphere as one surface
    /// and works the depth out from the ray, so the stack is gone and the
    /// field is the flag that says which surface is the air.
    ///
    /// **It carries one past the shell's own floor**, so a game can stack
    /// two of them round a cloud deck: nought is not air at all, one is a
    /// shell whose column runs to the ground, and one and a bit is one
    /// whose column stops that share of the way up.
    pub const NOT_AIR: f32 = 0.0;
    /// A sky the sun is in rather than on, which is spec 0086 and is every
    /// sky this engine drew before spec 0123.
    pub const NO_SUN: f32 = 0.0;

    /// A surface whose picture lies in its own plane, which is all of them
    /// unless a game says otherwise. Spec 0144.
    pub const NO_RELIEF: f32 = 0.0;

    /// Whether this one is drawn see-through. Any alpha short of full is, so a
    /// game asks for translucency by dimming the alpha of its color and nothing
    /// else. See spec 0018.
    pub fn is_translucent(&self) -> bool {
        self.color[3] < 1.0
    }

    /// Whether this one is drawn brighter than white, which in this engine is
    /// how a thing is made to glow: colour is an unclamped multiplier, so a
    /// channel past one is a surface giving off more than it is given.
    ///
    /// Such a thing is a light's own body, a flame or a bulb or a neon tube,
    /// and a light does not cast its own shadow. See spec 0039.
    pub fn glows(&self) -> bool {
        self.color[0] > 1.0 || self.color[1] > 1.0 || self.color[2] > 1.0
    }

    /// The same instance with the world moved so that the eye is at the
    /// origin, per spec 0051.
    ///
    /// Only the translation column moves. The rotation and scale of a model
    /// are about its own origin and do not care where the camera is, and the
    /// normal matrix is built from those, so it is left alone.
    /// The same instance, with the eye taken off where it stands.
    ///
    /// **The mirror of what the vertex stage does**, since spec 0059: an
    /// instance reaches the GPU where it stands in the world and
    /// `taken_off` in `mesh.wgsl` and `shadow.wgsl` does this to it there.
    /// Kept here because it is the arithmetic spec 0051 is about and the
    /// tests below are the record of why, and held to the shader's own
    /// formula by `taking_the_eye_off_lands_where_it_did`.
    pub fn from_the_eye(&self, eye: Vec3) -> Self {
        self.shifted(-eye)
    }

    /// The same instance stood somewhere else.
    ///
    /// A kept run is stored relative to its own middle, per spec 0063, and
    /// this is both halves of that: subtracting the middle when the run is
    /// kept, and adding it back when one of its instances has to be measured
    /// or copied in the world's own terms.
    /// Moved to where it stands and told what its water is doing. Spec
    /// 0160.
    ///
    /// **One call and not two**, because every place a run is laid down
    /// does both and a place that did one of them would be a run whose
    /// water is still while the water beside it moves.
    pub(crate) fn laid(&self, by: Vec3, chop: [f32; 2]) -> Self {
        let mut moved = self.shifted(by);
        moved.chop = chop;

        moved
    }

    pub(crate) fn shifted(&self, by: Vec3) -> Self {
        let mut moved = *self;
        moved.shift(by);

        moved
    }

    pub(crate) fn shift(&mut self, by: Vec3) {
        self.model[3][0] += by.x;
        self.model[3][1] += by.y;
        self.model[3][2] += by.z;
    }

    /// **The normal matrix is not here.** It is the inverse transpose of the
    /// upper three by three of the model matrix, which is, and the vertex
    /// stage builds it: thirty six bytes an instance against an adjugate a
    /// vertex, which on this hardware is bandwidth against arithmetic and
    /// bandwidth is what a frame of a million instances runs out of first.
    /// Spec 0060, and `a_rebuilt_normal_is_the_normal` for the two agreeing.
    pub fn new(transform: &Transform, color: Vec4, shininess: f32) -> Self {
        let model = transform.matrix();

        Self {
            model: [
                model.x_axis.truncate().to_array(),
                model.y_axis.truncate().to_array(),
                model.z_axis.truncate().to_array(),
                model.w_axis.truncate().to_array(),
            ],
            color: color.to_array(),
            shininess,
            specular: Self::DEFAULT_SPECULAR,
            glow: Self::DEFAULT_GLOW,
            cut: Self::DEFAULT_CUT,
            air: Self::NOT_AIR,
            sun: Self::NO_SUN,
            relief: Self::NO_RELIEF,
            unlit: Self::ROOM_LIT,
            drift: Self::NO_DRIFT,
            chop: Self::STILL,
        }
    }

    /// Where on its picture a slanted ray actually meets this surface, as a
    /// texture coordinate. Spec 0144.
    ///
    /// **The other copy is `relieved` in `mesh.wgsl`**, which is where it
    /// runs; this is here so the arithmetic can be asked questions without
    /// a GPU, the way [`Instance::cut_alpha`] is for spec 0119. The two are
    /// held together by `the_shader_shifts_a_uv_the_way_the_engine_says`.
    ///
    /// `towards` is the way to the eye in the surface's own frame: x and y
    /// along u and v, z along the normal, and the lengths of `along` are
    /// how many metres one unit of u and of v are worth. A ray square on
    /// has nothing along the surface and shifts nothing, which is why a
    /// relief map goes flat as you stand over it.
    ///
    /// `high` is the height the ray met, nought at the bottom of the field
    /// and one at its top, so what is left to travel is `1 - high` of the
    /// depth.
    pub fn relief_shift(&self, towards: Vec3, along: glam::Vec2, high: f32) -> glam::Vec2 {
        if self.relief <= 0.0 || towards.z.abs() < 1e-4 || along.min_element() <= 0.0 {
            return glam::Vec2::ZERO;
        }

        let deep = (1.0 - high.clamp(0.0, 1.0)) * self.relief;
        let across = glam::vec2(towards.x, towards.y) * (deep / towards.z.abs());

        -across / along
    }

    /// What this instance makes of a texel's alpha, per spec 0119.
    ///
    /// **The other copy is `cut_alpha` in `mesh.wgsl`**, which is where it
    /// actually runs; this is here so the arithmetic can be asked questions
    /// without a GPU, the way `a_rebuilt_normal_is_the_normal` holds the
    /// normal matrix. The two are held together by
    /// `the_cut_is_the_same_formula_in_the_shader`.
    pub fn cuts(&self, sampled: f32) -> f32 {
        ((sampled - self.cut.at) / self.cut.over.max(1e-6)).clamp(0.0, 1.0)
    }

    /// The upper three by three of this instance's transform.
    pub fn basis(&self) -> glam::Mat3 {
        glam::Mat3::from_cols_array_2d(&[self.model[0], self.model[1], self.model[2]])
    }

    /// The whole of it, as the shader builds it.
    pub fn matrix(&self) -> glam::Mat4 {
        glam::Mat4::from_cols(
            Vec3::from(self.model[0]).extend(0.0),
            Vec3::from(self.model[1]).extend(0.0),
            Vec3::from(self.model[2]).extend(0.0),
            Vec3::from(self.model[3]).extend(1.0),
        )
    }
}

/// What stands behind everything, round the eye. Spec 0086.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Backdrop {
    pub(crate) mesh: MeshId,
    pub(crate) texture: TextureId,
    pub(crate) color: Vec4,
    pub(crate) shininess: f32,
}

/// How much of the way out to the far plane a backdrop sits.
///
/// Inside it rather than on it, because a vertex exactly on the far plane
/// is one the clipper is entitled to drop.
pub const BEHIND_IT_ALL: f32 = 0.9;

/// How far off a backdrop will be drawn, for a view that reaches `far`.
///
/// **Public because a game cannot otherwise check its own sky.** The
/// arcade has two tests that matter, one that the sky never ends inside
/// the ground and one that it clears every wall round the garden, and both
/// measured the scale that file used to choose. Once the renderer chose it
/// instead, both went on passing and neither was testing the sky any more.
pub fn backdrop_reach(far: f32) -> f32 {
    far * BEHIND_IT_ALL
}

/// One instanced draw: a mesh, its texture, the run of instances that
/// belongs to it, and which buffer that run lies in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Batch {
    pub(crate) mesh: MeshId,
    pub(crate) texture: TextureId,
    /// The bump map on it, per spec 0110. `TextureId::FLAT` for everything
    /// that does not ask for one, which is almost everything.
    pub(crate) bump: TextureId,
    /// The mask that cuts it, per spec 0132, and `TextureId::FLAT` for
    /// everything that does not ask for one.
    pub(crate) mask: TextureId,
    pub(crate) first: u32,
    pub(crate) count: u32,
    /// Which of the two instance buffers this run lies in. Spec 0063: a
    /// kept run that a view can see the whole of is drawn where it was
    /// written, and everything else is written again this frame.
    pub(crate) from: Where,
    /// Which entry of the standing table the vertex stage adds to each of
    /// these instances. Nought is the entry that adds nothing, which is
    /// what a run written this frame uses, since the eye is already off it.
    pub(crate) standing: u32,
}

/// Which buffer a batch's instances lie in. Spec 0063.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Where {
    /// Written this frame, with the eye already taken off.
    Frame,
    /// Written when the run was kept, relative to the run's own middle, and
    /// left there.
    Kept,
}

/// The 3D half of a frame, emptied and refilled like `Geometry`.
#[derive(Debug, Default)]
pub struct Scene {
    /// Batched by mesh and texture together, since a draw call can only have
    /// one of each.
    instances: HashMap<Keyed, Vec<Instance>>,
    /// The ones that belong in a reflection and not on the screen, per spec
    /// 0091. Kept apart rather than flagged, because `draw_into` uploads
    /// per pass anyway, so two sets are two uploads and not two scenes.
    reflected: HashMap<Keyed, Vec<Instance>>,
    /// Which of those two the next push goes in. Spec 0091.
    into_reflections: bool,
    /// The mirrors this frame has. Spec 0091.
    mirrors: Vec<Mirror>,
    /// The glass this frame has, per spec 0092: surfaces that wear a target
    /// sampled where the fragment is rather than where the mesh says.
    glass: Vec<Glass>,
    /// And the surfaces that look at them. Spec 0098.
    lenses: Vec<Lens>,
    /// at most one, per spec 0155
    clouds: Vec<Cloud>,
    flames: Vec<Flame>,
    /// The ball of air this frame has, as its middle, its ground's reach
    /// and how far the air goes past that. Spec 0122.
    air_ball: Option<(Vec3, f32, f32)>,
    /// The air the eye is standing in, as what a metre of it lends and how
    /// much of it there is per metre. Spec 0140.
    air_about: Option<(Vec3, f32)>,
    /// The sky, or whatever stands behind everything. Spec 0086.
    backdrop: Option<Backdrop>,
    /// What a game handed over once rather than every frame, per spec 0058.
    ///
    /// A slot that was dropped is left as `None` rather than taken out, so
    /// the handles to everything after it go on meaning what they meant.
    kept: Vec<Option<Keeping>>,
    /// Whether the game has been told what pushing a large scene costs
    /// it. Spec 0068: once, and not every frame.
    said_so: bool,
    /// How many instances this scene is holding, for the budget spec 0071
    /// keeps a browser inside.
    held: usize,
    /// What a game is standing by name, per spec 0064: the slots each name
    /// holds, the version they were built at, and the frame each was last
    /// mentioned.
    standing: HashMap<Name, Stood>,
    /// A `Vec` the closures of `standing` fill, held so that a run built
    /// again does not allocate again.
    building: Vec<Instance>,
    /// Which frame this is, counted by `reset`, which is what lets a name
    /// nobody mentions be forgotten.
    frames: u64,
    /// What the next kept run will be called, which is a number nobody
    /// reuses: a slot can be dropped and filled again, and the renderer
    /// holds a range of its buffer against the run that was in it. Spec
    /// 0059.
    next_kept: u64,
    /// The sun. A game changes it like anything else, and it persists, because
    /// a sun does.
    pub light: Light,
    /// The lamps, refilled each frame like the instances. See spec 0020.
    point_lights: Vec<PointLight>,
    /// The spots, likewise. Far fewer, because each one costs a pass over the
    /// scene to fill its shadow map. See spec 0021.
    spot_lights: Vec<SpotLight>,
    /// Collision boxes to draw over the finished scene, refilled each frame
    /// like the rest of this. See spec 0046.
    outlines: Vec<Outline>,
    /// What colour every mesh in this frame is traced in, if it is. Spec
    /// 0153. `None` is off, and off costs nothing: no pass, no buffer
    /// written, no draw.
    wireframe: Option<Vec4>,
    /// What the caps turned away this frame, what was last said about it,
    /// and how many times anything has been said at all.
    ///
    /// The count is there so a test can see the thing this is for. Watching
    /// `said` across two frames cannot: it lands on the same value whether a
    /// line went out or not, which a first draft of
    /// `tests::a_cap_says_what_it_turned_away_once_a_frame` asserted on and
    /// which passed with the change check taken out.
    turned: Turned,
    said: Option<Turned>,
    /// The worst any cap has turned away since this scene was made.
    worst: Turned,
    spoke: usize,
    /// Where the first lamp refused a shadow this frame stood, so the
    /// warning can name it. Spec 0111.
    ///
    /// Beside `Turned` rather than in it, because `Turned` is compared with
    /// `==` to decide whether anything was turned away at all, and a float
    /// in there would take `Eq` off it and make that comparison a different
    /// question.
    lost_its_cast: Option<Vec3>,
}

/// How much of a frame each cap refused.
///
/// Counted rather than said on the spot, because a cap is hit once per thing
/// and the thing is a per-frame thing. The arcade grew a room with a hundred
/// ceiling lamps in it and started pushing a hundred and thirty three lights
/// against a cap of sixty four: sixty nine refusals a frame, at a hundred and
/// twenty five frames a second, is eight and a half thousand identical lines
/// a second. The formatting is work done every frame and the log is
/// unreadable, which is the worse half: a warning nobody can read is a
/// warning nobody gets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Turned {
    lamps: usize,
    casting: usize,
    spots: usize,
    outlines: usize,
    /// Instances a run wanted to keep that would not fit in what this
    /// build may hold. Spec 0071, and nought on anything but wasm32.
    kept: usize,
    /// Mirrors past the cap, per spec 0091.
    mirrors: usize,
    /// Levels of one mirror's chain past the cap, per spec 0154.
    bounces: usize,
}

impl Turned {
    fn any(&self) -> bool {
        *self != Self::default()
    }

    /// Whether any cap turned away more this time than it ever had.
    fn past(&self, worst: &Self) -> bool {
        self.lamps > worst.lamps
            || self.casting > worst.casting
            || self.spots > worst.spots
            || self.outlines > worst.outlines
            || self.kept > worst.kept
            || self.mirrors > worst.mirrors
            || self.bounces > worst.bounces
    }

    /// The worse of the two, cap by cap.
    fn worse_of(&self, other: &Self) -> Self {
        Self {
            lamps: self.lamps.max(other.lamps),
            casting: self.casting.max(other.casting),
            spots: self.spots.max(other.spots),
            outlines: self.outlines.max(other.outlines),
            kept: self.kept.max(other.kept),
            mirrors: self.mirrors.max(other.mirrors),
            bounces: self.bounces.max(other.bounces),
        }
    }
}

/// A ball of air round a ball of ground. Spec 0122.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Air {
    /// Where the world's middle is.
    pub middle: Vec3,
    /// How far its ground reaches.
    pub ground: f32,
    /// And how far the air reaches past that.
    pub top: f32,
    /// Where this shell's own column stops, as a share of `top` over the
    /// ground. Nought is the ground itself.
    ///
    /// **A game stacks shells with this.** A world with a cloud deck
    /// inside its air wants the air over the deck drawn as a shell whose
    /// column stops at the deck, since one shell drawn in front of
    /// everything lays its whole column over the deck when only the part
    /// above the deck is in front of it. Where the shell's own surface
    /// stands is the mesh's business and the shader reads it off the
    /// fragment.
    pub floor: f32,
}

/// How many boxes a scene may outline in one frame, per spec 0046.
///
/// A whole building's worth and then some. The arcade's is a few hundred, and
/// this is the list a game reaches for when it wants to see all of something
/// rather than a part.
pub const MAX_OUTLINES: usize = 4096;

impl Scene {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.say_what_a_push_costs();
        self.say_what_was_turned_away();
        self.frames += 1;
        self.forget_what_nobody_mentions();

        // keeps the allocations, drops the contents
        for instances in self.instances.values_mut() {
            instances.clear();
        }
        for instances in self.reflected.values_mut() {
            instances.clear();
        }
        self.point_lights.clear();
        self.spot_lights.clear();
        self.outlines.clear();
        // and the wireframe, which a game asks for each frame the way it
        // pushes everything else
        self.wireframe = None;
        self.mirrors.clear();
        self.glass.clear();
        self.lenses.clear();
        self.clouds.clear();
        self.flames.clear();
        self.air_ball = None;
        self.air_about = None;
        self.backdrop = None;
        self.turned = Turned::default();
        self.lost_its_cast = None;
        // **Put back whatever the last frame left it as.** Spec 0091: a
        // frame that forgets `and_everywhere` draws its room into mirrors
        // and nowhere else, which is a frame of black walls. Forgetting it
        // costs that one frame, and the next one starts level.
        self.into_reflections = false;
    }

    /// Says what the caps refused in the frame just finished, once, and only
    /// when it is not what was said last time.
    ///
    /// Only when it changes, because a building that is over a cap is over it
    /// on every frame and saying so on every frame is the same line forever.
    /// Said once, you learn the fact; said again, you learn that it moved,
    /// which is the thing worth a line.
    ///
    /// Nothing is said when the count falls to nought. An all clear is not
    /// news, and it is still remembered, so a fault that comes back says so
    /// again.
    fn say_what_was_turned_away(&mut self) {
        // **Worse than it has ever been, not merely different.** This said
        // something whenever the count changed, which for a cap you walk
        // into and out of is every frame: one turn on the spot at
        // xanadu's way in bought two hundred lines in fourteen seconds
        // and buried everything else in the log. Jake, 2026-11-09, twice in
        // one morning, by pasting the log and saying nothing.
        //
        // A high-water mark says the same thing in a handful of lines. It
        // climbs to the worst and goes quiet, and the worst is the number
        // you wanted anyway.
        if !self.turned.past(&self.worst) || !self.turned.any() {
            self.said = Some(self.turned);
            return;
        }

        self.worst = self.turned.worse_of(&self.worst);

        let Turned {
            lamps,
            casting,
            spots,
            outlines,
            kept,
            mirrors,
            bounces,
        } = self.turned;

        self.spoke += 1;

        if kept > 0 {
            log::warn!(
                "a game tried to keep {} more instances than this build holds, which is {} of \
                 them. They are not being drawn. A browser addresses four gigabytes and an \
                 allocation past that stops the drawing without a word, so this engine refuses \
                 first; see spec 0071",
                kept,
                BUDGET
            );
        }

        if mirrors > 0 {
            log::warn!(
                "a scene hung {} more mirrors than the {} a frame draws. Each one is a pass \
                 over the whole scene, so this is a frame budget rather than a limit of the \
                 maths; see spec 0091",
                mirrors,
                MAX_MIRRORS
            );
        }

        if bounces > 0 {
            log::warn!(
                "a scene hung a mirror {} pictures deeper than the {} a chain may hold. Each \
                 level is a pass over the whole scene; see spec 0154",
                bounces,
                MAX_BOUNCES
            );
        }

        if lamps > 0 {
            log::warn!(
                "a scene asked for {} more point lights than the {} it carries",
                lamps,
                MAX_POINT_LIGHTS
            );
        }
        if casting > 0 {
            log::warn!(
                "a scene asked {} more point lights to cast than the {} it carries. {}. They are \
                 given out in the order they are asked for, so a lamp with none of what it lights \
                 on screen can take one from the room you are standing in; see spec 0022",
                casting,
                MAX_SHADOWING_POINT_LIGHTS,
                self.what_lost_its_cast()
            );
        }
        if spots > 0 {
            log::warn!(
                "a scene asked for {} more spot lights than the {} it carries",
                spots,
                MAX_SPOT_LIGHTS
            );
        }
        if outlines > 0 {
            log::warn!(
                "a scene outlined {} more boxes than the {} it carries",
                outlines,
                MAX_OUTLINES
            );
        }

        self.said = Some(self.turned);
    }

    /// Draws a collision box over the finished scene this frame, per spec 0046.
    ///
    /// What a game draws and what it lets you walk into are two different
    /// lists, and when they come apart neither looks wrong on its own. Two
    /// calls in two colours put both lists up at once: where they agree you
    /// see one outline, and where they disagree the gap between them is the
    /// bug.
    ///
    /// Past [`MAX_OUTLINES`] the extra are dropped and counted, and the
    /// count is said once a frame by `reset`, the way a scene with too many
    /// lamps is told.
    pub fn outline(&mut self, box_: Aabb, color: Vec4) {
        if self.outlines.len() >= MAX_OUTLINES {
            self.turned.outlines += 1;
            return;
        }

        self.outlines.push(Outline { box_, color });
    }

    pub fn outlines(&self) -> &[Outline] {
        &self.outlines
    }

    /// Traces every mesh this frame draws in one colour, over the finished
    /// scene, per spec 0153.
    ///
    /// `None` turns it off. A game holds a key for this and shows the
    /// geometry it is actually drawing, rather than the surface it wears or
    /// the boxes it lets you walk into, which is what [`Scene::outline`]
    /// shows.
    pub fn wireframe(&mut self, color: Option<Vec4>) {
        self.wireframe = color;
    }

    /// And what that colour is, or `None`.
    pub fn wireframing(&self) -> Option<Vec4> {
        self.wireframe
    }

    /// Adds a lamp for this frame, per spec 0020.
    ///
    /// Past [`MAX_POINT_LIGHTS`] the extra ones are dropped and counted,
    /// rather than quietly going missing or costing the frame. The count is
    /// said once a frame by `reset` and not once per lamp: see `Turned`.
    ///
    /// A lamp asking to cast past [`MAX_SHADOWING_POINT_LIGHTS`] keeps its
    /// light and loses its shadow, per spec 0022. Dropping the whole lamp over
    /// it would take away more than was asked for.
    pub fn push_light(&mut self, mut light: PointLight) {
        if self.point_lights.len() >= MAX_POINT_LIGHTS {
            self.turned.lamps += 1;
            return;
        }

        if light.casts && self.casting_lamps().len() >= MAX_SHADOWING_POINT_LIGHTS {
            self.turned.casting += 1;

            if self.lost_its_cast.is_none() {
                self.lost_its_cast = Some(light.position);
            }

            light.casts = false;
        }

        self.point_lights.push(light);
    }

    /// Which lamp lost its shadow and which ones have the slots, in a
    /// sentence the warning can carry.
    ///
    /// **A count sends a reader to the wrong room.** xanadu printed
    /// `asked 1 more point lights to cast than the 2 it carries` under
    /// every staged picture of its arcade for as long as its trail could be
    /// finished, and nothing in that line says the lamp holding a slot is a
    /// hearth a hundred and sixty four metres away in a building you cannot
    /// see from there. Finding that took a print put into this function's
    /// own neighbour by hand. The engine knew it the whole time.
    ///
    /// Both halves, because which lamp was refused is the smaller half of
    /// the answer: a lamp loses a slot to another lamp, and the one worth
    /// naming is the one that has no business holding it.
    fn what_lost_its_cast(&self) -> String {
        let lamps = self.point_lights();
        let held = self
            .casting_lamps()
            .iter()
            .map(|n| lamps[*n].position.to_string())
            .collect::<Vec<_>>()
            .join(" and ");

        match self.lost_its_cast {
            Some(at) => format!(
                "The first turned away stood at {}, and {} kept theirs",
                at, held
            ),
            // Written in the same breath as the count this is said about,
            // so reaching here is the compiler's arm rather than a case.
            None => String::from("Which lamp it was went unrecorded"),
        }
    }

    pub fn point_lights(&self) -> &[PointLight] {
        &self.point_lights
    }

    /// Which of the lamps cast, by their place in [`Scene::point_lights`].
    ///
    /// The shader is given these indices rather than a flag on each lamp, so
    /// the six layers a casting lamp owns can be found from its place in this
    /// list. See spec 0022.
    pub fn casting_lamps(&self) -> Vec<usize> {
        crate::lighting::casting_lamps(&self.point_lights)
    }

    /// Adds a spot for this frame, per spec 0021.
    ///
    /// Past [`MAX_SPOT_LIGHTS`] the extra ones are dropped and counted, and
    /// the count is said once a frame by `reset`. The cap is low because
    /// every spot is another pass over the whole scene.
    pub fn push_spot(&mut self, light: SpotLight) {
        if self.spot_lights.len() >= MAX_SPOT_LIGHTS {
            self.turned.spots += 1;
            return;
        }

        self.spot_lights.push(light);
    }

    pub fn spot_lights(&self) -> &[SpotLight] {
        &self.spot_lights
    }

    /// Draws `mesh` at `transform`, in white.
    pub fn push(&mut self, mesh: MeshId, transform: &Transform) {
        self.push_colored(mesh, transform, crate::geometry::quad::WHITE);
    }

    pub fn push_colored(&mut self, mesh: MeshId, transform: &Transform, color: Vec4) {
        self.push_material(mesh, transform, color, Instance::DEFAULT_SHININESS);
    }

    /// Draws `mesh` with a color and a shininess, per spec 0012.
    pub fn push_material(
        &mut self,
        mesh: MeshId,
        transform: &Transform,
        color: Vec4,
        shininess: f32,
    ) {
        self.push_textured(mesh, TextureId::WHITE, transform, color, shininess);
    }

    /// Draws `mesh` as the ball of air round a world. Spec 0122.
    ///
    /// **One surface and not a stack of them.** What is drawn is the air's
    /// own outer sphere, two sided so it is there whether you stand inside
    /// the air or outside it, and what each fragment returns is the column
    /// along its own ray: where the ray enters the air, where it leaves,
    /// and the ground if the ground is in the way.
    ///
    /// `texture` is the air by height, one row, read at the height of each
    /// sample: rgb is what that air lends and alpha is how much of it there
    /// is per metre. `tint` multiplies both.
    ///
    /// [`Air`] says where the world is and how far up its air goes.
    pub fn air(
        &mut self,
        mesh: MeshId,
        texture: TextureId,
        transform: &Transform,
        tint: Vec4,
        air: Air,
    ) {
        let into = if self.into_reflections {
            &mut self.reflected
        } else {
            &mut self.instances
        };

        let mut instance = Instance::new(transform, tint, 0.0);
        // **One past the floor**, so that `NOT_AIR` stays nought and the
        // flag is still "is this more than nothing".
        instance.air = 1.0 + air.floor.clamp(0.0, 1.0);

        into.entry((mesh, texture, TextureId::FLAT, TextureId::FLAT))
            .or_default()
            .push(instance);

        self.air_ball = Some((air.middle, air.ground, air.top));
    }

    /// The ball of air this frame has, if it has one. Spec 0122.
    pub fn ball_of_air(&self) -> Option<(Vec3, f32, f32)> {
        self.air_ball
    }

    /// The air between the eye and everything it is looking at. Spec 0140.
    ///
    /// `lends` is the colour a metre of this air gives, and `a_metre` is how
    /// much of it there is per metre, so a surface `d` away is covered by
    /// `1 - exp(-d * a_metre)` of `lends`. [`crate::lighting::air_covers`] is
    /// that sum in Rust and the shader does the same arithmetic.
    ///
    /// **Not [`Scene::air`], which answers a different question.** That one
    /// draws the air as a shell and integrates the column standing in front
    /// of it, from the shell's own radius outward. Asked about an ordinary
    /// surface it marches from that surface away through the world, which is
    /// the air behind what you are looking at rather than the air in front.
    ///
    /// **And it keeps no ball**, so where the air stops is the game's to
    /// say. A game that flies out of its own atmosphere takes `a_metre` down
    /// to nought on the way, which is one curve it already owns, rather than
    /// handing over a height here for the engine to own a second copy of.
    ///
    /// A game that never calls this is drawn exactly as it was.
    pub fn air_about_you(&mut self, lends: Vec3, a_metre: f32) {
        self.air_about = (a_metre > 0.0).then_some((lends, a_metre));
    }

    /// The air the eye is standing in, if this frame named any. Spec 0140.
    pub fn the_air_about_you(&self) -> Option<(Vec3, f32)> {
        self.air_about
    }

    /// Puts `mesh` behind everything else, round the eye, at whatever size
    /// fits the view. Spec 0086.
    ///
    /// **The game does not say how big.** A sky is only ever as far away as
    /// the furthest thing you can see, and what knows that is the renderer:
    /// the far plane lives there. The arcade sized its own dome at 22,
    /// which with the mesh's own 9.5 made a sphere 209 metres across
    /// against a far plane of 100, so every vertex of it was clipped and
    /// the sky over the garden was black from indoors. Nobody could have
    /// read that off either file.
    ///
    /// There is one. Pushing a second replaces the first, because two
    /// things behind everything is two skies, which the arcade's spec 0040
    /// already had once and spent a day on.
    pub fn backdrop(&mut self, mesh: MeshId, texture: TextureId, color: Vec4, shininess: f32) {
        self.backdrop = Some(Backdrop {
            mesh,
            texture,
            color,
            shininess,
        });
    }

    /// What stands behind everything this frame, if anything does.
    pub(crate) fn behind_it_all(&self) -> Option<Backdrop> {
        self.backdrop
    }

    /// Draws `mesh` wearing `texture`. The color multiplies what is sampled, so
    /// it tints the image rather than replacing it, per spec 0011.
    pub fn push_textured(
        &mut self,
        mesh: MeshId,
        texture: TextureId,
        transform: &Transform,
        color: Vec4,
        shininess: f32,
    ) {
        self.push_surface(
            mesh,
            texture,
            transform,
            color,
            shininess,
            Instance::DEFAULT_SPECULAR,
        );
    }

    /// The same, saying how strong the highlight is as well as how tight.
    /// Spec 0012.
    ///
    /// `specular` is nought to one and multiplies the lobe. Nought is the
    /// same surface a shininess of nought gives, and one is what every other
    /// push hands out, which is why none of them moved when this arrived.
    ///
    /// **This is the one that knows the bracket.** Every other push funnels
    /// through here, so there is one place that decides, per spec 0091.
    pub fn push_surface(
        &mut self,
        mesh: MeshId,
        texture: TextureId,
        transform: &Transform,
        color: Vec4,
        shininess: f32,
        specular: f32,
    ) {
        let into = if self.into_reflections {
            &mut self.reflected
        } else {
            &mut self.instances
        };

        let mut instance = Instance::new(transform, color, shininess);
        instance.specular = specular;

        into.entry((mesh, texture, TextureId::FLAT, TextureId::FLAT))
            .or_default()
            .push(instance);
    }

    /// Draws `mesh` wearing `texture` read as a field rather than a picture,
    /// per spec 0119.
    ///
    /// The alpha a fragment ends up with is
    /// `saturate((sampled - cut.at) / cut.over)` before the instance's own
    /// alpha tints it, so a game can still dim a cut surface the way it dims
    /// any other. [`Cut::WHOLE`] leaves the picture alone.
    ///
    /// **Its own push rather than two parameters on [`push_surface`]**, for
    /// the reason [`push_bumped`] gives: that one is the funnel sixteen
    /// games call by name, and two more arguments there is two numbers typed
    /// out at every call site for a thing a handful of surfaces use.
    ///
    /// [`push_surface`]: Scene::push_surface
    /// [`push_bumped`]: Scene::push_bumped
    pub fn push_cut(
        &mut self,
        mesh: MeshId,
        texture: TextureId,
        transform: &Transform,
        color: Vec4,
        shininess: f32,
        cut: Cut,
    ) {
        let into = if self.into_reflections {
            &mut self.reflected
        } else {
            &mut self.instances
        };

        let mut instance = Instance::new(transform, color, shininess);
        instance.cut = cut;

        into.entry((mesh, texture, TextureId::FLAT, TextureId::FLAT))
            .or_default()
            .push(instance);
    }

    /// Draws `mesh` wearing `texture`, cut by `mask` wrapped round the
    /// model's own middle. Spec 0132.
    ///
    /// The cut is [`push_cut`]'s, over the mask's alpha rather than the
    /// texture's: `saturate((sampled - cut.at) / cut.over)`, and the lower
    /// of the two wins, so a texture with holes of its own keeps them.
    ///
    /// **Where the mask is read is the whole of what this adds.** A ball
    /// wearing a tiled picture has no coordinates left for a second one:
    /// `uv` has been multiplied up into tiles, and the number of tiles is
    /// per ring. So the mask is read by direction instead, as the inverse of
    /// [`MeshData::sphere`]'s own uv, which is a question any point in model
    /// space can answer and a seam cannot spoil.
    ///
    /// **Read at level nought**, which is deliberate twice over. A mip of a
    /// cut-out is an average of a field and an average sits near the
    /// threshold, so a coast three levels down dissolves into a band of
    /// half-land; and an explicit level needs no screen derivatives, which
    /// is what lets this sit under a branch at all, per spec 0129.
    ///
    /// A model whose middle is not where it is wrapped from gets a picture
    /// smeared along its own axis. Nothing stops that: this is a ball's
    /// question and the ball is the thing that asks it.
    ///
    /// [`push_cut`]: Scene::push_cut
    /// [`MeshData::sphere`]: crate::mesh::MeshData::sphere
    #[allow(clippy::too_many_arguments)]
    pub fn push_cut_wrapped(
        &mut self,
        mesh: MeshId,
        texture: TextureId,
        mask: TextureId,
        transform: &Transform,
        color: Vec4,
        shininess: f32,
        cut: Cut,
    ) {
        let into = if self.into_reflections {
            &mut self.reflected
        } else {
            &mut self.instances
        };

        let mut instance = Instance::new(transform, color, shininess);
        instance.cut = cut;

        into.entry((mesh, texture, TextureId::FLAT, mask))
            .or_default()
            .push(instance);
    }

    /// Draws `mesh` as a sky the sun falls on, per spec 0123.
    ///
    /// For a shell on a world: a cloud deck, a haze, anything hanging at a
    /// place rather than round the eye. It is drawn as a sky, so none of
    /// spec 0086's terms come back with it, and then the sun's own angle is
    /// put on it. `sun` is how much of the sun it takes, nought to one;
    /// nought is a plain sky and is what [`push_cut`] gives.
    ///
    /// `cut` reads the texture as a field, exactly as [`push_cut`] does.
    /// There is no shininess, because a sky takes no highlight whatever one
    /// is handed.
    ///
    /// `bump` bends the normal the sun is measured against, per spec 0110 and
    /// spec 0124. `TextureId::FLAT` is no bump at all and the shader returns
    /// the normal untouched, which is what every sky had before. What it buys
    /// a cloud is relief: a deck cut out of a field is flat however deep the
    /// field runs under it, and the field's own gradient is a surface.
    ///
    /// **Its own push and not a parameter on [`push_cut`]**, for the reason
    /// that one gives about [`push_surface`]: it is called by name all over
    /// sixteen games, and the share of the sun they want is nought.
    ///
    /// [`push_cut`]: Scene::push_cut
    /// [`push_surface`]: Scene::push_surface
    #[allow(clippy::too_many_arguments)]
    pub fn push_sunlit(
        &mut self,
        mesh: MeshId,
        texture: TextureId,
        bump: TextureId,
        transform: &Transform,
        color: Vec4,
        cut: Cut,
        sun: f32,
    ) {
        let into = if self.into_reflections {
            &mut self.reflected
        } else {
            &mut self.instances
        };

        let mut instance = Instance::new(transform, color, Instance::DEFAULT_SHININESS);
        instance.cut = cut;
        instance.sun = sun.clamp(0.0, 1.0);

        into.entry((mesh, texture, bump, TextureId::FLAT))
            .or_default()
            .push(instance);
    }

    /// The same again with a bump map on it, per spec 0110.
    ///
    /// `bump` is a texture read as a direction in the surface's own frame:
    /// x and y about a half in red and green, z in blue. What it does is bend
    /// the normal the fragment shades with, so the shadow offset, the
    /// specular and spec 0098's tracer all get the bent one without being
    /// told.
    ///
    /// **Its own push rather than a parameter on [`push_surface`].** That one
    /// is the funnel every other push goes through and sixteen games call it
    /// and its four neighbours by name; a parameter there would be a
    /// `TextureId::FLAT` typed out at every one of those call sites for a
    /// thing a handful of surfaces use.
    ///
    /// [`push_surface`]: Scene::push_surface
    pub fn push_bumped(
        &mut self,
        mesh: MeshId,
        texture: TextureId,
        bump: TextureId,
        transform: &Transform,
        color: Vec4,
        shininess: f32,
    ) {
        self.push_bumped_surface(
            mesh,
            texture,
            bump,
            transform,
            color,
            shininess,
            Instance::DEFAULT_SPECULAR,
        );
    }

    /// The same, saying how strong the highlight is as well as how tight.
    /// Spec 0012.
    ///
    /// `specular` is nought to one and multiplies the lobe. One is what
    /// [`push_bumped`] hands out, which is why nothing moved when this
    /// arrived.
    ///
    /// **A bumped surface is the one that needs it.** Tightening the lobe is
    /// what a smooth surface has instead of dimming it, and on a smooth
    /// surface the two look alike: a tighter lobe is a smaller bright patch.
    /// Bend the normal a few degrees a centimetre and they part. Every bump
    /// that faces the sun now catches, so the surface wears a sheet of
    /// highlight whose tightness only decides how the sheet is speckled, and
    /// nothing short of the strength turns it down. Xanadu's street was a
    /// field of wet plastic cobbles at every shininess this engine has.
    ///
    /// [`push_bumped`]: Scene::push_bumped
    #[allow(clippy::too_many_arguments)]
    pub fn push_bumped_surface(
        &mut self,
        mesh: MeshId,
        texture: TextureId,
        bump: TextureId,
        transform: &Transform,
        color: Vec4,
        shininess: f32,
        specular: f32,
    ) {
        let into = if self.into_reflections {
            &mut self.reflected
        } else {
            &mut self.instances
        };

        let mut instance = Instance::new(transform, color, shininess);
        instance.specular = specular;

        into.entry((mesh, texture, bump, TextureId::FLAT))
            .or_default()
            .push(instance);
    }

    /// The same with depth in its bump map, so the picture does not lie in
    /// the quad's own plane. Spec 0144.
    ///
    /// `relief` is how deep the height field runs, in metres, read out of
    /// the bump map's alpha. Nought is [`push_bumped`](Self::push_bumped)
    /// exactly.
    ///
    /// **And the strength of the highlight, like its bumped neighbour.** A
    /// surface with depth has walls in it, and a wall sweeps the whole of
    /// its angle in a texel or two, so a lobe that is tighter than a texel
    /// lands on scattered ones and stipples. Nothing but the strength turns
    /// that down, which xanadu's street found the hard way.
    ///
    /// **And a glow, which no other bumped push carries.** The surface
    /// this was written for is xanadu's foam, in a room far too dark to
    /// light a crust at all: xanadu's spec 0205 bakes the bubbles' own light into
    /// the picture and gives the sheet a glow to carry it. A relief map
    /// that cost it that would be a dark sheet with depth in it, which is
    /// nobody's idea of foam.
    ///
    /// **A push of its own rather than a setter on the last one**, because
    /// every other term here arrives the same way and a surface that is
    /// bumped and a surface that has depth are two different things to ask
    /// for.
    #[allow(clippy::too_many_arguments)]
    pub fn push_in_relief(
        &mut self,
        mesh: MeshId,
        texture: TextureId,
        bump: TextureId,
        transform: &Transform,
        color: Vec4,
        shininess: f32,
        specular: f32,
        relief: f32,
        glow: f32,
    ) {
        let into = if self.into_reflections {
            &mut self.reflected
        } else {
            &mut self.instances
        };
        let mut one = Instance::new(transform, color, shininess);
        one.specular = specular;
        one.relief = relief;
        one.glow = glow;

        into.entry((mesh, texture, bump, TextureId::FLAT))
            .or_default()
            .push(one);
    }

    /// The same with its picture slid along its own u and v. Spec 0150.
    ///
    /// `drift` is in units of the picture, so a half is half the picture
    /// however many metres of surface that is, and the sampler repeats:
    /// a picture that is to slide has to meet itself at its own edges.
    ///
    /// **A push and not a setter**, like every other term here. What asks
    /// for this is a surface that is moving rather than a surface that
    /// happens to be textured, and the two read differently at the call.
    pub fn push_drifting(
        &mut self,
        mesh: MeshId,
        texture: TextureId,
        transform: &Transform,
        color: Vec4,
        shininess: f32,
        drift: glam::Vec2,
    ) {
        let into = if self.into_reflections {
            &mut self.reflected
        } else {
            &mut self.instances
        };
        let mut one = Instance::new(transform, color, shininess);
        one.drift = drift.to_array();

        into.entry((mesh, texture, TextureId::FLAT, TextureId::FLAT))
            .or_default()
            .push(one);
    }

    /// Draws `mesh` as a thing with light of its own: a lamp's glass, a
    /// sconce, a window with something burning behind it. Spec 0105.
    ///
    /// `glow` is how much of `color` it gives off before anything shines on
    /// it, so one is the colour itself and past one is a colour that clips,
    /// which on an eight bit canvas is the whole of what a glow is.
    pub fn push_glowing(
        &mut self,
        mesh: MeshId,
        transform: &Transform,
        color: Vec4,
        shininess: f32,
        glow: f32,
    ) {
        self.push_giving_off(
            mesh,
            TextureId::WHITE,
            transform,
            color,
            shininess,
            glow,
            Cut::WHOLE,
        );
    }

    /// The same with a picture on it, for a light whose shape is in a
    /// texture rather than in its mesh.
    ///
    /// **Why this exists.** Spec 0105 gave a surface light of its own and
    /// gave it only to plain colour, which is right for a lamp's glass or a
    /// lit panel: those are a shape and one colour. A star burst, a gauge
    /// face, anything whose shape is drawn rather than built, has to carry
    /// that shape in a picture's alpha, and until this it had to choose
    /// between the picture and the light. xanadu's pool rays asked on
    /// 2026-11-28: lit rather than glowing, the side of each one facing you
    /// is the side its own lamp is behind, so half of them drew black.
    pub fn push_glowing_textured(
        &mut self,
        mesh: MeshId,
        texture: TextureId,
        transform: &Transform,
        color: Vec4,
        shininess: f32,
        glow: f32,
    ) {
        self.push_giving_off(mesh, texture, transform, color, shininess, glow, Cut::WHOLE);
    }

    /// A surface that is its own light and takes none of the room's, with a
    /// picture on it. Spec 0147.
    ///
    /// **For fog, and for the reason fog is dear.** Steam, smoke, a shaft of
    /// dust: the thing you draw a hundred of, over half a frame, blended.
    /// Every one of those fragments runs the whole of `lit_surface`, which
    /// is two ray marches for the shadow, the lamp loop and the spots, and a
    /// surface whose colour is its own uses none of the answer. xanadu's
    /// steam was 7.2 ms of GPU a frame and is about 1 ms through this.
    ///
    /// No shininess, which is the signature saying what this is: a highlight
    /// is the sun reflected and nothing here reflects. `glow` is the whole
    /// of its colour, so one is the colour as written.
    ///
    /// It is not [`push_glowing_textured`] with a flag. That one is a lit
    /// surface with light added, which is a lamp's glass; this one is not a
    /// surface at all in the way the shading means it.
    pub fn push_its_own_light(
        &mut self,
        mesh: MeshId,
        texture: TextureId,
        transform: &Transform,
        color: Vec4,
        glow: f32,
    ) {
        let into = if self.into_reflections {
            &mut self.reflected
        } else {
            &mut self.instances
        };

        let mut instance = Instance::new(transform, color, Instance::DEFAULT_SHININESS);

        instance.glow = glow;
        instance.unlit = Instance::ITS_OWN_LIGHT;

        into.entry((mesh, texture, TextureId::FLAT, TextureId::FLAT))
            .or_default()
            .push(instance);
    }

    /// A surface with light of its own that is also cut by its own alpha.
    ///
    /// **Because the two were not available together.** Spec 0145. A thing
    /// lit from inside takes [`push_glowing_textured`] and a thing eaten
    /// away by its picture takes [`push_cut`], and anything wanting both
    /// had to pick. What asked is xanadu's foam: a sheet whose brightness
    /// is each bubble's own light baked into the paint, which has to
    /// dissolve into the water at its edge rather than stop on a line, and
    /// the only per-fragment handle on how far through that dissolve a
    /// place is, is which draw it came in.
    #[allow(clippy::too_many_arguments)]
    pub fn push_glowing_cut(
        &mut self,
        mesh: MeshId,
        texture: TextureId,
        transform: &Transform,
        color: Vec4,
        shininess: f32,
        glow: f32,
        cut: Cut,
    ) {
        self.push_giving_off(mesh, texture, transform, color, shininess, glow, cut);
    }

    /// What all of the above are, so that one place decides which bracket
    /// a thing with light of its own goes in.
    #[allow(clippy::too_many_arguments)]
    fn push_giving_off(
        &mut self,
        mesh: MeshId,
        texture: TextureId,
        transform: &Transform,
        color: Vec4,
        shininess: f32,
        glow: f32,
        cut: Cut,
    ) {
        let into = if self.into_reflections {
            &mut self.reflected
        } else {
            &mut self.instances
        };

        let mut instance = Instance::new(transform, color, shininess);
        instance.glow = glow;
        instance.cut = cut;

        into.entry((mesh, texture, TextureId::FLAT, TextureId::FLAT))
            .or_default()
            .push(instance);
    }

    /// Everything pushed from here until [`and_everywhere`] goes in
    /// reflections and not on the screen. Spec 0091.
    ///
    /// **What this is for is the person looking into the mirror.** The
    /// camera is at eye height, so a figure standing where the player
    /// stands has its head around the camera, and the pipelines cull by
    /// face, so the screen would show the inside of their own skull. The
    /// head is 0.26 m tall against a near plane of 0.1, so it clips
    /// raggedly rather than disappearing.
    ///
    /// Put back by `reset`, so a frame that forgets to close the bracket
    /// costs that frame and not the next.
    ///
    /// [`and_everywhere`]: Scene::and_everywhere
    pub fn only_in_reflections(&mut self) {
        self.into_reflections = true;
    }

    /// Closes [`only_in_reflections`].
    ///
    /// [`only_in_reflections`]: Scene::only_in_reflections
    pub fn and_everywhere(&mut self) {
        self.into_reflections = false;
    }

    /// Says there is a mirror in that plane wearing that target, the way
    /// [`push_light`] says there is a lamp. Spec 0091.
    ///
    /// `on_plane` is any point on the glass and `normal` is which way it
    /// faces. The engine draws each one before the screen pass, from
    /// [`Camera::behind`], and lays nothing on the glass: hanging the
    /// target on it with `u` backwards is the game's, per spec 0090.
    ///
    /// **Capped at two, because each one is a whole pass over the scene.**
    /// Two is what a hall of mirrors needs to read as one. A third is
    /// turned away and counted, the way a lamp over the cap is.
    ///
    /// **`chain` is what it wears, nearest first.** Spec 0154: the first is
    /// the picture on the screen and each one after it is what the glass
    /// wears inside the picture before it, so the length of the chain is
    /// how far the recession goes. Two is what spec 0091 did. An empty
    /// chain hangs no mirror, and one past [`MAX_BOUNCES`] is cut to it and
    /// the rest counted.
    ///
    /// [`push_light`]: Scene::push_light
    /// [`Camera::behind`]: crate::camera::Camera::behind
    pub fn mirror(&mut self, chain: &[TextureId], on_plane: Vec3, normal: Vec3) {
        if chain.is_empty() {
            return;
        }
        if self.mirrors.len() >= MAX_MIRRORS {
            self.turned.mirrors += 1;
            return;
        }

        self.turned.bounces += chain.len().saturating_sub(MAX_BOUNCES);
        self.mirrors.push(Mirror::hung(chain, on_plane, normal));
    }

    pub fn mirrors(&self) -> &[Mirror] {
        &self.mirrors
    }

    /// Says that mesh, placed there, wears that target, sampled where the
    /// fragment is rather than where the mesh says. Spec 0092.
    ///
    /// **This is what makes a mirror a mirror.** The map from a point on the
    /// glass to the point of the reflection that belongs there is projective
    /// and depends on where the eye is, so no texture coordinate on the mesh
    /// can carry it. Spec 0090 said it could and was wrong.
    ///
    /// `tint` multiplies what comes out, so white is a mirror and anything
    /// past one glows, which is how every colour in this engine behaves.
    ///
    /// It is also what lets one target serve a whole wall of panels: the
    /// sample is by position, so every panel in one plane reads the part of
    /// that plane's reflection standing behind it.
    pub fn glass(&mut self, mesh: MeshId, target: TextureId, transform: &Transform, tint: Vec4) {
        self.glass.push(Glass {
            mesh,
            target,
            instance: Instance::new(transform, tint, 0.0),
        });
    }

    /// The same for a body of water, which gives the picture back by the
    /// angle you look at it rather than whole. Spec 0159.
    ///
    /// **Which shader a pane wears is the mesh's business and not this
    /// call's**: a mesh made by [`add_water_mesh`] is drawn by the water
    /// shader wherever it is drawn, the way it already is in the mesh
    /// pass. What this adds over [`glass`] is the shininess, since water
    /// carries the sun's own highlight and a mirror does not.
    ///
    /// `tint` is the water's own colour and how much of it a metre of the
    /// stuff stops, per spec 0102, and nothing in it tints the reflection:
    /// how much of the picture survives is the angle.
    ///
    /// [`add_water_mesh`]: crate::renderer::Renderer::add_water_mesh
    /// [`glass`]: Scene::glass
    pub fn water_glass(
        &mut self,
        mesh: MeshId,
        target: TextureId,
        transform: &Transform,
        tint: Vec4,
        shininess: f32,
    ) {
        self.glass.push(Glass {
            mesh,
            target,
            instance: Instance::new(transform, tint, shininess),
        });
    }

    pub fn glass_surfaces(&self) -> &[Glass] {
        &self.glass
    }

    /// Says that mesh, placed there, bends what is behind it. Spec 0098.
    ///
    /// **A sphere, and the shader works that out from the transform.** A unit
    /// sphere scaled and placed carries its own middle in the transform's
    /// fourth column and its own radius in the length of the first, so the
    /// fragment knows where the far side of the glass is without being told
    /// twice.
    /// **An index at or under nought is a mirror and not a lens.** It is
    /// not a refractive index, every real one being over one, so it is a
    /// free sentinel in the field the index already rides in. A solid glass
    /// sphere bends the world twice and turns it over; a mirror shows it the
    /// right way up and in its own colours, and which of the two a game
    /// wants is a question about the room and not about physics.
    pub fn lens(&mut self, mesh: MeshId, transform: &Transform, tint: Vec4, index: f32) {
        // **The index rides in the instance's shininess.** A lens has no
        // highlight, so that field and `specular` are both spare on one, and
        // the alternative is a uniform the pass would have to rewrite between
        // draws. Spec 0060 already refused a second field on every instance
        // in a scene of sixty four thousand for a thing a handful use.
        self.lenses.push(Lens {
            mesh,
            instance: Instance::new(transform, tint, index),
            index,
        });
    }

    /// Every instance this scene is holding, in no order worth relying on.
    ///
    /// **A read-back, like the six beside it.** `outlines`, `point_lights`,
    /// `spot_lights`, `mirrors`, `glass_surfaces` and `lenses` all let a
    /// game ask what it pushed; this is the same for the ordinary ones, and
    /// it exists because xanadu's spec 0134 has two worlds standing on one
    /// set of three coordinates and wanted to hold that neither draws the
    /// other. There was no way to ask.
    ///
    /// **Both halves, or it answers with part of the scene.** What a game
    /// pushes this frame and what it handed over once under spec 0058 are
    /// two stores, and `is_empty` beside this reads both for the same
    /// reason.
    ///
    /// **In one set of coordinates, which took finding.** A kept run is
    /// stored relative to the middle of itself, per spec 0063, so what
    /// reaches the GPU is a small number however far out the run stands.
    /// Chained raw, this handed back world positions and run-local ones in
    /// the same iterator: a single kept instance came out at the origin,
    /// and a test asking where things were would have believed it. Each
    /// run's own middle is added back.
    ///
    /// Yields values rather than references for that reason. Nothing in
    /// the engine reads it; it is for whoever wants to know what they
    /// asked for.
    pub fn instances(&self) -> impl Iterator<Item = Instance> + '_ {
        self.instances
            .values()
            .flatten()
            .copied()
            .chain(self.kept.iter().flatten().flat_map(|one| {
                one.instances.iter().map(move |instance| {
                    let mut moved = *instance;

                    moved.shift(one.round.at);
                    moved
                })
            }))
    }

    pub fn lenses(&self) -> &[Lens] {
        &self.lenses
    }

    /// Puts weather in the sky, or a cloud a place of its own has.
    /// Specs 0155 and 0157.
    ///
    /// **Up to [`MOST_CLOUDS`] a frame, and they are walked together.**
    /// Spec 0155 took one, because a second march is a second pass over
    /// every pixel of sky. What it buys here is not a second march: the
    /// clouds of a frame share one walk, and a cloud the sample is outside
    /// answers nought before any of the field is read, so a second one
    /// costs the pixels it is actually in.
    ///
    /// A fifth is dropped. A frame that quietly grew a pass would be worse
    /// than one that quietly lost a cloud.
    ///
    /// A cloud with no shape to read, or with its floor at or above its
    /// ceiling, is held like any other and drawn as nothing.
    pub fn push_cloud(&mut self, cloud: Cloud) {
        if self.clouds.len() < MOST_CLOUDS {
            self.clouds.push(cloud);
        }
    }

    /// Puts a fire in the world. Spec 0166.
    ///
    /// **Up to [`crate::renderer::flame::MOST_FLAMES`] a frame.** Each
    /// one is a box with a ray walked through it, so what this bounds
    /// is the frame rather than the game's ambition.
    ///
    /// A fire with no power is held like any other and drawn as
    /// nothing, there being no flame to draw.
    pub fn push_flame(&mut self, flame: Flame) {
        if self.flames.len() < crate::renderer::flame::MOST_FLAMES {
            self.flames.push(flame);
        }
    }

    /// The fires this frame is to be drawn with, those worth drawing.
    pub fn flames(&self) -> impl Iterator<Item = &Flame> {
        self.flames
            .iter()
            .filter(|one| one.kilowatts > 0.0 && one.across > 0.0)
    }

    /// The clouds this frame is to be drawn with, those worth drawing.
    ///
    /// **Every one reads the field the first named.** A shader binds the
    /// textures it was built with, so a volume per cloud is a bind group
    /// per cloud; one naming another is dropped, which is the answer spec
    /// 0155 gives one naming none.
    pub fn clouds(&self) -> impl Iterator<Item = &Cloud> {
        let field = self.clouds.iter().find_map(|one| one.shape);

        self.clouds
            .iter()
            .filter(move |one| one.shape.is_some() && one.shape == field)
            .filter(|one| one.floor < one.ceiling)
    }

    /// The field every cloud of this frame is read out of, if any of them
    /// is drawn at all.
    pub fn cloud_field(&self) -> Option<VolumeId> {
        self.clouds().find_map(|one| one.shape)
    }

    /// Says once what pushing a large scene every frame is costing, and
    /// that there is another way. Spec 0068.
    ///
    /// **Because the engine knew and did not say.** Four million instances
    /// pushed take about 191 ms a frame where the same scene handed over
    /// through [`Scene::standing`] takes 8.3, and until this line nothing
    /// told anybody. That is twenty times, and it is the whole of what
    /// Bevy has that this does not: its retention is the default and here
    /// it is a second call.
    ///
    /// Once, with the number, in the way [`Self::say_what_was_turned_away`]
    /// says what the caps refused. A line every frame is a line nobody
    /// reads.
    ///
    /// **This is all that is left of a larger spec.** The engine can be
    /// made to notice a batch that stopped changing and hand it over on
    /// its own, and that was built and measured: it took four million
    /// pushed instances from 191 ms to 170, because folding every
    /// instance to find out costs 70 ms of the 95 it saves. The arcade,
    /// which is the only real scene in this project, pushes 7,421
    /// instances a frame in a few hundred small batches and not one of
    /// them was ever large enough to hand over. Eleven per cent for a
    /// game nobody has written, against a stale frame if two batches ever
    /// fold alike. What survived is the sentence.
    fn say_what_a_push_costs(&mut self) {
        if self.said_so {
            return;
        }

        let pushed: usize = self.instances.values().map(|batch| batch.len()).sum();

        if pushed < LOUD {
            return;
        }

        self.said_so = true;

        log::warn!(
            "this scene pushes {} instances every frame, so every one of them is measured, \
             copied and sent again each time. If they are not all moving, Scene::standing hands \
             a run over once and draws it where it lies; see spec 0064",
            pushed
        );
    }

    /// Hands the engine a run of instances to hold on to, per spec 0058.
    ///
    /// **What is kept is not pushed again.** It survives `reset`, which is
    /// what clears a frame's pushes, and is drawn every frame until it is
    /// dropped. A game keeps what does not move and pushes what does: the
    /// saving is the pushing, the hashing into batches, and the measuring
    /// and copying of everything no view can see.
    ///
    /// The instances are the game's own, in the world's coordinates. What
    /// reaches the GPU has the eye taken out of it, per spec 0051, which is
    /// why these are held here rather than written into the instance buffer
    /// and left: the eye moves and the world does not.
    pub fn keep(&mut self, mesh: MeshId, texture: TextureId, instances: Vec<Instance>) -> Kept {
        // **In a tab, what is held is what there is.** Spec 0071: a wasm32
        // module addresses four gigabytes and an allocation past them is an
        // abort rather than a panic, so nothing in this engine gets to say
        // anything and the canvas goes black. Refused here instead, which
        // is what every other cap in this engine does.
        if !fits_the_budget(self.held, instances.len(), BUDGET) {
            self.turned.kept += instances.len();

            return Kept(usize::MAX);
        }

        self.held += instances.len();
        // **Taken rather than borrowed.** Spec 0070: this copied the
        // instances to shift them, and that copy was one of four a run
        // lived in at once while it was being handed over, which is what
        // stopped a browser at eight million of them. Shifted in place
        // now, in the `Vec` the caller built.
        //
        // Stored relative to the middle of what holds it, per spec 0063,
        // so that what reaches the GPU is a small number however far out
        // the run stands and the eye comes off the middle rather than off
        // every instance in it.
        let mut instances = instances;
        let round = Round::of(&instances);

        for instance in &mut instances {
            instance.shift(-round.at);
        }

        let holding = Keeping {
            id: self.next_kept,
            version: 0,
            mesh,
            texture,
            bump: TextureId::FLAT,
            mask: TextureId::FLAT,
            round,
            quarters: quarters_of(&instances),
            instances,
        };

        self.next_kept += 1;

        // the first free slot, so a dropped run's room comes back without
        // moving anybody else's handle
        match self.kept.iter().position(|slot| slot.is_none()) {
            Some(n) => {
                self.kept[n] = Some(holding);

                Kept(n)
            }
            None => {
                self.kept.push(Some(holding));

                Kept(self.kept.len() - 1)
            }
        }
    }

    /// Draws a run the engine holds on to, built only when it changes.
    /// Spec 0064.
    ///
    /// **This is the front door.** A game calls it every frame, where it
    /// would call [`Scene::push_material`], and gets back nothing: there is
    /// no handle to hold and nothing to drop. A name standing at the
    /// version it already stands at costs a lookup and a comparison, which
    /// is what a frame of a world that is not moving should cost.
    ///
    /// `build` is called only when the version differs from the one in
    /// hand, or the name is new. That is why the version is worth stating
    /// rather than worked out: the engine cannot tell whether a `Vec` a
    /// game is about to build would come out the same, and hashing one to
    /// find out walks the same memory that copying it does.
    ///
    /// A run too big to be rejected usefully as one piece is cut into
    /// cells, per [`cells`]. A game does not have to divide its own world
    /// and neither of the ones in this project should have had to.
    pub fn standing(
        &mut self,
        name: Name,
        version: u64,
        mesh: MeshId,
        texture: TextureId,
        build: impl FnOnce(&mut Vec<Instance>),
    ) {
        let frames = self.frames;

        if let Some(stood) = self.standing.get_mut(&name) {
            if stood.version == version {
                stood.mentioned = frames;

                // a small run is drawn by being pushed, so its copy is the
                // one thing that does happen every frame
                if let As::Pushed {
                    mesh,
                    texture,
                    instances,
                } = &stood.as_
                {
                    let instances = instances.clone();

                    self.instances
                        .entry((*mesh, *texture, TextureId::FLAT, TextureId::FLAT))
                        .or_default()
                        .extend_from_slice(&instances);
                }

                return;
            }

            let was = std::mem::replace(&mut stood.as_, As::Runs(Vec::new()));

            self.let_go(was);
        }

        let mut building = std::mem::take(&mut self.building);

        building.clear();
        build(&mut building);

        let as_ = if building.len() < WORTH_A_DRAW {
            self.instances
                .entry((mesh, texture, TextureId::FLAT, TextureId::FLAT))
                .or_default()
                .extend_from_slice(&building);

            As::Pushed {
                mesh,
                texture,
                instances: building.clone(),
            }
        } else {
            As::Runs(
                cells(&building)
                    .into_iter()
                    .map(|cell| self.keep(mesh, texture, cell))
                    .collect(),
            )
        };

        self.building = building;
        self.standing.insert(
            name,
            Stood {
                as_,
                version,
                mentioned: frames,
            },
        );
    }

    /// Lets go of whatever a name was standing as.
    fn let_go(&mut self, as_: As) {
        if let As::Runs(slots) = as_ {
            for slot in slots {
                self.drop(slot);
            }
        }
    }

    /// Lets go of every name nobody has mentioned for [`REMEMBERED`]
    /// frames. Spec 0064.
    fn forget_what_nobody_mentions(&mut self) {
        let frames = self.frames;
        let mut forgotten: Vec<Name> = Vec::new();

        for (name, stood) in self.standing.iter() {
            if frames.saturating_sub(stood.mentioned) >= REMEMBERED {
                forgotten.push(*name);
            }
        }

        for name in forgotten {
            if let Some(stood) = self.standing.remove(&name) {
                self.let_go(stood.as_);
            }
        }
    }

    /// Lets go of a name now rather than waiting out [`REMEMBERED`].
    /// Spec 0064.
    ///
    /// **The one escape hatch, and it is for mode switches.** A game that
    /// stops drawing something and starts drawing the same thing another
    /// way would otherwise draw it both ways until the name is forgotten,
    /// and the engine cannot tell that from a room the game skipped for a
    /// frame. Nothing else needs this: a name that simply stops being
    /// mentioned goes on its own.
    pub fn gone(&mut self, name: Name) {
        if let Some(stood) = self.standing.remove(&name) {
            self.let_go(stood.as_);
        }
    }

    /// How many runs of its own a name is standing as, and nothing if it
    /// stands as none. A run too small to be worth a draw is pushed rather
    /// than kept, so it stands as nought of them.
    pub fn standing_as(&self, name: Name) -> Option<usize> {
        self.standing.get(&name).map(|stood| match &stood.as_ {
            As::Runs(slots) => slots.len(),
            As::Pushed { .. } => 0,
        })
    }

    /// Moves one instance of a kept run.
    ///
    /// The run it belongs to is measured again, because what holds all of it
    /// is what the culling asks about first. A handle to a run that has been
    /// dropped, or a number past the end of one, does nothing: losing a
    /// shape is better than losing the frame, which is how the rest of this
    /// renderer treats a handle it does not know.
    pub fn moved(
        &mut self,
        kept: Kept,
        n: usize,
        transform: &Transform,
        color: Vec4,
        shininess: f32,
    ) {
        let Some(Some(holding)) = self.kept.get_mut(kept.0) else {
            return;
        };

        if n >= holding.instances.len() {
            return;
        }

        // out into the world, moved, measured, and back again. Spec 0063
        // stores a run relative to its middle, and a move is what changes
        // where that middle is, so the whole run is walked twice more than
        // it used to be. Both walks are the length of the two this already
        // did to measure the run again, which is what a move has always
        // cost.
        let at = holding.round.at;

        for instance in &mut holding.instances {
            instance.shift(at);
        }

        holding.instances[n] = Instance::new(transform, color, shininess);
        holding.round = Round::of(&holding.instances);
        holding.quarters = quarters_of(&holding.instances);

        let at = holding.round.at;

        for instance in &mut holding.instances {
            instance.shift(-at);
        }

        holding.version += 1;
    }

    /// Lets go of a kept run. Its handle stops answering.
    pub fn drop(&mut self, kept: Kept) {
        if let Some(slot) = self.kept.get_mut(kept.0) {
            if let Some(holding) = slot.as_ref() {
                self.held = self.held.saturating_sub(holding.instances.len());
            }

            *slot = None;
        }
    }

    /// How many instances a kept run holds, and nothing if it was dropped.
    pub fn kept_len(&self, kept: Kept) -> Option<usize> {
        self.kept
            .get(kept.0)
            .and_then(|slot| slot.as_ref())
            .map(|holding| holding.instances.len())
    }

    /// Every kept run, in the order they were kept.
    pub(crate) fn keepings(&self) -> impl Iterator<Item = &Keeping> {
        self.kept.iter().filter_map(|slot| slot.as_ref())
    }

    /// Every mesh with something to draw, and its instances. Sorted, so a frame
    /// draws in the same order each time.
    /// `reflections` adds the ones spec 0091 keeps for a target frame. A
    /// key in both sets comes back as two batches rather than one, which is
    /// one more draw call and no wrong pixels.
    pub(crate) fn batches(
        &self,
        reflections: bool,
    ) -> Vec<(MeshId, TextureId, TextureId, TextureId, &[Instance])> {
        let also = if reflections {
            Some(self.reflected.iter())
        } else {
            None
        };

        let mut batches: Vec<(MeshId, TextureId, TextureId, TextureId, &[Instance])> = self
            .instances
            .iter()
            .chain(also.into_iter().flatten())
            .filter(|(_, instances)| !instances.is_empty())
            .map(|((mesh, texture, bump, mask), instances)| {
                (*mesh, *texture, *bump, *mask, instances.as_slice())
            })
            .collect();
        batches.sort_by_key(|(mesh, texture, bump, mask, _)| (*mesh, *texture, *bump, *mask));
        batches
    }

    pub fn is_empty(&self) -> bool {
        self.instances
            .values()
            .all(|instances| instances.is_empty())
            && self.kept.iter().all(|slot| slot.is_none())
    }
}

/// How many mirrors one frame may have. Spec 0091.
///
/// Each is a pass over the whole scene, so this is a frame budget rather
/// than a limit of the maths. Two read as a hall; a third is a frame nobody
/// wants.
pub const MAX_MIRRORS: usize = 2;

/// How deep a mirror's chain of pictures may go. Spec 0154.
///
/// Each level of each mirror is a pass over the whole scene, so two mirrors
/// at this depth is sixteen passes and a screen. Not a measurement: it is
/// the point past which the next copy of a room is under a pixel across in
/// anything this engine has drawn.
pub const MAX_BOUNCES: usize = 8;

/// A mirror a game has hung. Spec 0091, deepened by spec 0154.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mirror {
    /// Any point on the glass.
    pub on_plane: Vec3,
    /// Which way the glass faces. Its length does not matter.
    pub normal: Vec3,
    /// The pictures it wears, nearest first. Read it with [`Mirror::chain`].
    ///
    /// **A chain because a target is right for one camera.** Spec 0094:
    /// spec 0092's glass samples by screen position, so the picture in it
    /// belongs to the pass it was drawn from. On the screen this mirror
    /// wants the eye reflected in it; inside the mirror facing it, the same
    /// panes want that mirror's own camera reflected in it; inside *that*,
    /// another. Different cameras, so different pictures, and one texture
    /// can hold one of them.
    ///
    /// It was two fields until 2026-12-22, which made the second bounce the
    /// last one: the recession ended on whatever was behind each wall, so a
    /// symmetric corridor came out brown down one side and grey down the
    /// other. Spec 0154.
    pictures: [TextureId; MAX_BOUNCES],
    deep: usize,
}

impl Mirror {
    /// One hung directly, which is what [`Scene::mirror`] does after its
    /// caps. `chain` must not be empty and is cut at [`MAX_BOUNCES`].
    pub(crate) fn hung(chain: &[TextureId], on_plane: Vec3, normal: Vec3) -> Self {
        let deep = chain.len().clamp(1, MAX_BOUNCES);
        let mut pictures = [chain[0]; MAX_BOUNCES];

        pictures[..deep].copy_from_slice(&chain[..deep]);

        Self {
            on_plane,
            normal,
            pictures,
            deep,
        }
    }

    /// Its pictures, nearest first. Never empty.
    pub fn chain(&self) -> &[TextureId] {
        &self.pictures[..self.deep]
    }

    /// The one the glass wears on the screen.
    pub fn target(&self) -> TextureId {
        self.pictures[0]
    }

    /// Which level of this mirror that picture is, if it is one of them.
    pub fn level_of(&self, picture: TextureId) -> Option<usize> {
        self.chain().iter().position(|held| *held == picture)
    }
}

/// A shell of air with weather in it. Spec 0155.
///
/// How many clouds one frame may carry. Spec 0157.
///
/// **As many as the uniform holds**, and the uniform holds few because
/// every cloud a sample stands in is a read of the field at that sample
/// and a game with a dozen of them has built a second renderer by
/// accident.
///
/// **Five since 2027-01-01, for the fifth that was being dropped.**
/// [`Scene::push_cloud`] takes the first this many and says nothing
/// about the rest, which is right for a game that asks for too much and
/// wrong as a way of finding out you are over: xanadu's sky hangs three
/// decks and a body, and the glitter over its bridge's growing edge was
/// the fifth, so for the six seconds a span winds out a sky deck
/// silently went missing. Nobody saw it while it was six seconds.
///
/// It is not free and it is not dear either. The walk runs
/// `min(how many the frame carries, CLOUDS)` times a sample, so a frame
/// with four in it costs exactly what it did; only a frame that
/// actually carries five pays for five.
pub const MOST_CLOUDS: usize = 5;

/// A fire with a body, per spec 0166.
///
/// **Two numbers say how big it is**, and everything the eye can
/// measure follows from them by correlations measured on real fires:
/// how tall it stands, how fast it puffs, how hot it is at a height
/// and what colour that is. See `renderer::flame`.
#[derive(Debug, Clone, Copy)]
pub struct Flame {
    /// The middle of the burning base, in the world.
    pub at: Vec3,
    /// How wide that base is, in metres. A candle is 0.01 and a hearth
    /// fire about half a metre.
    pub across: f32,
    /// How much heat it gives, in kilowatts. A candle is 0.08, a waste
    /// bin 60, a hearth fire 500 and a room fully alight 3000.
    pub kilowatts: f32,
    /// What the game's clock reads, in seconds, so the engine keeps no
    /// clock of its own.
    pub since: f32,
    /// How much of its own light a metre of it takes out again: nought
    /// is a clean gas flame and one is a sooty wood fire.
    pub soot: f32,
    /// Which way the air is moving past it and how fast, in metres a
    /// second, which leans it and tears at the top of it.
    pub wind: Vec3,
    /// Which way is up for it, which on a flat world is `Vec3::Y` and on
    /// a world that is a ball is the way out of the ground under it.
    ///
    /// **Because hot gas goes away from the ground, not north.** A fire
    /// in a village a kilometre round the curve of a globe has its own
    /// up, and drawn against the world's it burns sideways out of the
    /// hearth. It need not be a unit: the engine squares it up.
    pub up: Vec3,
    /// How far the burning base runs and which way, in metres. Zero is
    /// a round fire, which is what a hearth and a candle are.
    ///
    /// **Because a longhouse's fire is a trench and not a pan.** A
    /// sixteen metre fire built as a row of round ones is a row of
    /// round ones, and it is sixty-six of them. Given a length, a fire
    /// is drawn round that line rather than round a point: the plume
    /// opens off the whole of it and the billow travels down it.
    ///
    /// Taken with the up removed, so a length runs along the ground: a
    /// leaning one runs as far as its level part, and one standing
    /// straight up the flame is no length at all.
    pub long: Vec3,
}

/// **One shell and every kind of cloud.** What makes a cloud flat or heaped
/// or wispy is where in the shell it stands, so a game wanting sheets low
/// down, cauliflower in the middle and wisps high up hands over one tall
/// shell rather than three, and the ray is walked once.
#[derive(Debug, Clone, Copy)]
pub struct Cloud {
    /// Where the shell is centred, which on a world that is a ball is the
    /// middle of it.
    pub at: Vec3,
    /// How far from `at` the cloud's floor and ceiling stand.
    pub floor: f32,
    pub ceiling: f32,
    /// What carries its shape, read with repeat on all three axes.
    pub shape: Option<VolumeId>,
    /// How far the shape is stretched over the world, in metres a turn of
    /// the volume.
    pub across: f32,
    /// How much of the sky is cloud: nought is clear and one is shut.
    pub cover: f32,
    /// How much of a ray a unit of the field takes, per metre.
    ///
    /// **The game's and not the engine's**, because how dense weather is
    /// belongs to the weather. A thin high sheet and a summer thunderhead
    /// are the same march at two of these.
    pub dense: f32,
    /// Where the shape has been carried to, so the game moves its own
    /// weather.
    pub drift: Vec3,
    /// How far from its own axis it holds, in metres, with the last fifth
    /// fading out. Nought reaches everywhere, which is the weather. Spec
    /// 0157.
    pub reach: f32,
    /// How far the band's floor climbs by the edge of its `reach`, with
    /// the square of the distance out. Spec 0157.
    ///
    /// **A bowl, which a shell cannot be on its own.** A sphere's surface
    /// curves away from its own middle whichever side you stand, so no
    /// placing of `at` gives a cloud that is low over a place and banked
    /// up round it. Valhalla stands on its cloud and wants sky overhead,
    /// which is a floor that climbs and nothing else is.
    ///
    /// Nought is level, which is the weather. It means nothing without a
    /// `reach`, since what it climbs with is the share of one.
    pub banks: f32,
    /// Which way that axis runs from `at`, for a cloud that has a `reach`.
    pub toward: Vec3,
    /// Which way the sun lies from here.
    ///
    /// **Nought means the cloud is its own light**, per spec 0157: the
    /// march toward the sun is not walked and `sunlit` is the whole of its
    /// colour, so it looks the same at every hour. Valhalla's gold is that,
    /// and xanadu's spec 0298 is the argument for it.
    pub sunward: Vec3,
    /// What the cloud takes from the sun, or is in its own right, and what
    /// it takes from the sky around it.
    pub sunlit: Vec3,
    pub ambient: Vec3,
    /// How much of its height it takes to come up off its floor, and how
    /// much of it is spent thinning out under its ceiling. Spec 0162.
    ///
    /// A sheet is `cloud::SHEET_RISES` and `cloud::SHEET_THINS`, which is
    /// what every cloud drawn before that spec stood in. A thunderhead is
    /// nearer 0.05 and 0.18: up off a flat base almost at once and still
    /// standing most of the way to the top.
    pub rises: f32,
    pub thins: f32,
}

/// A surface that bends what is behind it, traced against the boxes the
/// scene was given. Spec 0098.
#[derive(Debug, Clone, Copy)]
pub struct Lens {
    pub mesh: MeshId,
    /// Where it stands, and its tint in the colour.
    pub instance: Instance,
    /// How hard it bends. One is air and nothing happens; glass is about 1.5.
    pub index: f32,
}

/// A surface wearing a target, sampled in screen space. Spec 0092.
#[derive(Debug, Clone, Copy)]
pub struct Glass {
    pub mesh: MeshId,
    /// What it wears, from `Renderer::add_target`.
    pub target: TextureId,
    /// Where it stands, and its tint in the colour.
    pub instance: Instance,
}

/// What a game calls one of its runs. Spec 0064.
///
/// A number the game already has: a room, an index, a hash of a name it
/// made up. The engine never looks inside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Name(pub u64);

/// How many frames a name nobody mentions is held before it is let go.
///
/// Not one, because a game that skips a room for a frame should not pay to
/// build it again, and the frame it skipped is exactly the frame that was
/// already busy. The same reasoning gives spec 0061 its belief window and
/// the same number serves.
pub const REMEMBERED: u64 = 10;

/// What one name is standing as. Spec 0064.
#[derive(Debug)]
struct Stood {
    /// What it was built into: runs the engine holds, or instances it
    /// pushes with the rest of the frame's.
    as_: As,
    /// What the game said about it when it was built.
    version: u64,
    /// The last frame anybody asked for it.
    mentioned: u64,
}

/// The two things a name can be standing as. Spec 0064.
#[derive(Debug)]
enum As {
    /// Runs of its own, cut into cells, drawn where they lie per spec 0063.
    Runs(Vec<Kept>),
    /// Instances pushed into this frame's batches, for a run too small to
    /// be worth a draw call of its own. The game still only builds it when
    /// the version changes; what happens every frame is the copy, which is
    /// what pushing has always been.
    Pushed {
        mesh: MeshId,
        texture: TextureId,
        instances: Vec<Instance>,
    },
}

/// How many instances are worth a draw call of their own. Spec 0064.
///
/// Under this a run is pushed instead, so that it joins whatever else
/// wears the same mesh and texture and the three of them are one draw
/// rather than three. **This is the decision both games here were making
/// for themselves**, the arcade with a `KEPT_AT` of 32 and a comment about
/// the lists in its building being one, three, four, six, thirteen and
/// three hundred and fifty one.
///
/// Two hundred and fifty six because the copy it costs is seventeen
/// kilobytes, which is nothing a frame, and a draw call that draws fewer
/// cubes than that is a draw call that wanted to be part of another one.
/// The number is a judgement and it is here so there is one of it.
pub const WORTH_A_DRAW: usize = 256;

/// How many instances are worth a cell of their own. Spec 0064.
///
/// A cell is a draw call, so too small is a frame of draw calls that each
/// draw nothing much. A cell is also the unit the frustum rejects, and
/// spec 0063 draws a kept run whole once any of it is seen, so too large is
/// a world drawn whenever a corner of it is in view. Sixteen thousand puts
/// four million instances in about two hundred and fifty cells, which is a
/// few hundred draws in the worst case of looking at all of them and a
/// useful rejection in the usual case of not.
pub const CELL: usize = 16_384;

/// The most cells a run is cut along one axis.
///
/// A cube of this is 32,768 cells, which is past anything the count above
/// asks for, and it is here so that a run of instances all in one place
/// cannot ask for a grid with more cells than it has instances.
const ACROSS: usize = 32;

/// Cuts a run into cells on a grid of its own spread. Spec 0064.
///
/// A run small enough to be worth rejecting as one piece comes back as one
/// piece. A larger one is divided by where its instances are, because that
/// is the only thing the engine knows about them, and the empty cells are
/// dropped rather than kept as runs that draw nothing.
///
/// Every instance comes out exactly once. `cutting_a_run_up_loses_nothing`
/// is what holds that, and it is the property the rest of this depends on:
/// a cell that quietly lost a cube is a hole in the world that nothing else
/// here would notice.
pub(crate) fn cells(instances: &[Instance]) -> Vec<Vec<Instance>> {
    if instances.len() <= CELL {
        return vec![instances.to_vec()];
    }

    let wanted = instances.len().div_ceil(CELL);
    let across = (wanted as f32).cbrt().ceil() as usize;
    let across = across.clamp(2, ACROSS);
    let round = Round::of(instances);
    // the box the run fills, from its own middle and reach, so a run that
    // is flat in one axis is still divided in the other two
    let (least, most) = (round.at - round.reach, round.at + round.reach);
    let size = (most - least).max(Vec3::splat(f32::MIN_POSITIVE));
    let which = |instance: &Instance| {
        let at = Vec3::new(
            instance.model[3][0],
            instance.model[3][1],
            instance.model[3][2],
        );
        let cell = |along: f32| ((along * across as f32) as usize).min(across - 1);
        let along = (at - least) / size;

        cell(along.x) * across * across + cell(along.y) * across + cell(along.z)
    };

    // **Counted before anything is put anywhere.** Spec 0072: these used
    // to start empty and double as instances landed in them, which at
    // twelve million instances is eight thousand vectors each growing a
    // dozen times, and a bucket part way through growing holds itself
    // twice. Counting first is one more pass over numbers already in cache
    // and makes every allocation exact and final.
    let mut counts = vec![0usize; across * across * across];

    for instance in instances {
        counts[which(instance)] += 1;
    }

    let mut out: Vec<Vec<Instance>> = counts
        .iter()
        .map(|count| Vec::with_capacity(*count))
        .collect();

    for instance in instances {
        out[which(instance)].push(*instance);
    }

    out.retain(|cell| !cell.is_empty());
    out
}

/// Whether a run of `wants` instances fits when `held` are already held.
/// Spec 0071.
///
/// Its own function so that it can be asked on any machine. The budget
/// itself is `usize::MAX` on a desktop, so a test that called `keep` here
/// would be a test of nothing, and the one case worth holding is the one
/// this build cannot reach.
pub(crate) fn fits_the_budget(held: usize, wants: usize, budget: usize) -> bool {
    held.saturating_add(wants) <= budget
}

/// How many instances this build may keep at once. Spec 0071.
///
/// **A browser is four gigabytes and an abort.** A wasm32 module addresses
/// 4 GB, a run of instances lives in two copies while it is being kept per
/// spec 0070, and Rust answers an allocation it cannot make by aborting,
/// which is not a panic and so prints nothing: the canvas goes black and
/// the console says nothing at all. Twelve million draws in a tab and
/// sixteen million does that.
///
/// Sixteen million, which is what a tab draws. Spec 0071 set it at
/// fourteen when twelve was the most that worked and sixteen died; spec
/// 0072 sized the cells a run is cut into exactly rather than letting them
/// double, which moved that to sixteen working and twenty panicking, so
/// this moved with it. The number is a judgement; that there is one is
/// not.
///
/// **There is no budget on a desktop.** Nothing there has a number worth
/// inventing: the ceiling is the GPU buffer, which spec 0069 already
/// refuses out loud.
#[cfg(target_arch = "wasm32")]
pub const BUDGET: usize = 16_000_000;
#[cfg(not(target_arch = "wasm32"))]
pub const BUDGET: usize = usize::MAX;

/// How many instances a frame has to push before the engine says
/// something about it. Spec 0068.
///
/// A hundred thousand, because pushing one measured about twenty eight
/// nanoseconds on the machine this was written on, so that is about three
/// milliseconds a frame spent handing over instances before anything is
/// drawn, or a third of a frame at 120 Hz. Below it the advice is not
/// worth the line. The arcade, which is the busiest real scene here,
/// pushes 7,421.
const LOUD: usize = 100_000;

/// A handle to what a game asked the engine to keep. Spec 0058.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Kept(usize);

/// One kept run: what it is, where it is, and what holds all of it.
#[derive(Debug)]
pub(crate) struct Keeping {
    /// What this run is called for as long as it lives, and what the
    /// renderer holds a range of its buffer against. Spec 0059.
    pub(crate) id: u64,
    /// Bumped whenever the instances change, so the renderer knows to write
    /// the range again and knows when not to.
    pub(crate) version: u64,
    pub(crate) mesh: MeshId,
    pub(crate) texture: TextureId,
    /// And its bump map, which a kept run does not carry its own of yet, per
    /// spec 0110: spec 0059's standing runs are the one path that does not
    /// take one, so this is always `TextureId::FLAT` until something needs
    /// otherwise.
    pub(crate) bump: TextureId,
    /// And its mask, which a kept run does not carry its own of either, for
    /// the reason above: `TextureId::FLAT`, per spec 0132, which is opaque
    /// and cuts nothing.
    pub(crate) mask: TextureId,
    pub(crate) instances: Vec<Instance>,
    pub(crate) round: Round,
    /// Where each kind of instance lies inside the run, when each kind lies
    /// together. Spec 0059.
    pub(crate) quarters: Option<Quarters>,
}

/// Where the four kinds of instance lie in a run: solid, glowing,
/// see-through, and see-through and glowing, each as a first and a count.
///
/// **Worked out when the run is kept and never per frame.** A frame that
/// draws a kept run otherwise has to walk every instance of it four times to
/// find out which kind each one is, which at a million instances is most of
/// what the frame costs. A run whose kinds are mixed up through it gets
/// nothing here and is walked, because a draw call takes a span and not a
/// list.
pub(crate) type Quarters = [(u32, u32); 4];

/// Where each kind of instance lies in a run, when each kind lies together.
///
/// Public to the crate so the picking and its tests ask the same thing.
pub(crate) fn quarters_of(instances: &[Instance]) -> Option<Quarters> {
    <Quarters as TellsItsKinds>::of(instances)
}

pub(crate) struct Sorting;

impl Sorting {
    /// Which of the four an instance is: the order matches the one the
    /// picking walks, per spec 0018 and spec 0039.
    pub(crate) fn of(instance: &Instance) -> usize {
        match (instance.is_translucent(), instance.glows()) {
            (false, false) => 0,
            (false, true) => 1,
            (true, false) => 2,
            (true, true) => 3,
        }
    }
}

trait TellsItsKinds {
    fn of(instances: &[Instance]) -> Option<Quarters>;
}

impl TellsItsKinds for Quarters {
    fn of(instances: &[Instance]) -> Option<Quarters> {
        let mut spans: Quarters = [(0, 0); 4];
        let mut seen = [false; 4];
        let mut last: Option<usize> = None;

        for (n, instance) in instances.iter().enumerate() {
            let kind = Sorting::of(instance);

            if Some(kind) != last {
                // a kind that has been left and come back to is a run whose
                // kinds are mixed up through it, which no span can describe
                if seen[kind] {
                    return None;
                }

                seen[kind] = true;
                spans[kind].0 = n as u32;
                last = Some(kind);
            }

            spans[kind].1 += 1;
        }

        Some(spans)
    }
}

/// The sphere that holds a run, which is what a view is asked about before
/// any of its instances are. Spec 0058.
///
/// Worked out when the run is kept and when it changes, and never per frame:
/// that is the whole of what makes a kept run cheap to leave out.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Round {
    pub(crate) at: Vec3,
    pub(crate) reach: f32,
}

impl Round {
    /// The sphere round every instance's own place, each one grown by how
    /// far that instance's matrix can carry a unit box.
    ///
    /// The mesh's own bounds are not asked for here, because a run is kept
    /// before a frame and the renderer is what knows what a mesh is. A unit
    /// box is the honest stand-in: every mesh in this engine is built round
    /// its own origin, and a mesh bigger than its unit box makes this reach
    /// short, which is why the culling measures the mesh as well when it
    /// comes to the instances themselves.
    pub(crate) fn of(instances: &[Instance]) -> Self {
        let mut at = Vec3::ZERO;

        for instance in instances {
            at += Vec3::new(
                instance.model[3][0],
                instance.model[3][1],
                instance.model[3][2],
            );
        }

        if !instances.is_empty() {
            at /= instances.len() as f32;
        }

        let mut reach: f32 = 0.0;

        for instance in instances {
            let middle = Vec3::new(
                instance.model[3][0],
                instance.model[3][1],
                instance.model[3][2],
            );
            let stretch = [0usize, 1, 2].iter().fold(0.0f32, |most, axis| {
                most.max(
                    Vec3::new(
                        instance.model[*axis][0],
                        instance.model[*axis][1],
                        instance.model[*axis][2],
                    )
                    .length(),
                )
            });

            reach = reach.max(at.distance(middle) + stretch * 3f32.sqrt() * 0.5);
        }

        Self { at, reach }
    }
}

#[cfg(test)]
mod tests {

    /// Spec 0166: a frame takes only so many fires, and only the ones
    /// worth drawing.
    #[test]
    fn a_frame_takes_only_so_many_flames() {
        let mut scene = Scene::new();
        let one = Flame {
            at: Vec3::ZERO,
            across: 0.3,
            kilowatts: 120.0,
            since: 0.0,
            soot: 0.4,
            wind: Vec3::ZERO,
            up: Vec3::Y,
            long: Vec3::ZERO,
        };

        for _ in 0..crate::renderer::flame::MOST_FLAMES * 3 {
            scene.push_flame(one);
        }

        assert_eq!(
            scene.flames().count(),
            crate::renderer::flame::MOST_FLAMES,
            "a frame took more fires than it has room for"
        );

        let mut scene = Scene::new();
        scene.push_flame(Flame {
            kilowatts: 0.0,
            ..one
        });
        scene.push_flame(Flame { across: 0.0, ..one });
        scene.push_flame(one);

        assert_eq!(
            scene.flames().count(),
            1,
            "a fire with no power or no width is being drawn"
        );
    }
    /// Spec 0153. A game asks for the wireframe each frame the way it pushes
    /// everything else, so a frame that stops asking stops tracing.
    #[test]
    fn a_scene_is_not_wireframed_until_it_is_asked() {
        let mut scene = super::Scene::new();

        assert_eq!(
            scene.wireframing(),
            None,
            "a new scene was already tracing its meshes"
        );

        let green = glam::vec4(0.2, 1.4, 0.3, 1.0);
        scene.wireframe(Some(green));

        assert_eq!(
            scene.wireframing(),
            Some(green),
            "a scene asked for a wireframe and did not hold the colour"
        );

        scene.reset();

        assert_eq!(
            scene.wireframing(),
            None,
            "a reset scene was still tracing last frame's meshes"
        );
    }

    use super::{Placed, MAX_TRACED_LAMPS};

    /// A scene says what it is holding, both halves of it.
    ///
    /// **Because the kept runs are the half that gets forgotten.** What a
    /// game pushes this frame and what it handed over once under spec 0058
    /// live in two stores, and an accessor that read only the first would
    /// answer with part of the scene and look right in every test that
    /// never used `keep`.
    #[test]
    fn a_scene_says_every_instance_it_holds() {
        use super::{Instance, MeshId, Scene, TextureId};
        use crate::mesh::Transform;

        let mut scene = Scene::new();
        let mesh = MeshId(0);
        let here = glam::vec3(1.0, 2.0, 3.0);
        let there = glam::vec3(-4.0, 5.0, -6.0);

        assert_eq!(scene.instances().count(), 0, "a new scene holds something");

        scene.push(mesh, &Transform::at(here));

        let pushed: Vec<_> = scene.instances().collect();

        assert_eq!(pushed.len(), 1, "one push, {} instances", pushed.len());
        assert_eq!(
            pushed[0].model[3],
            [here.x, here.y, here.z],
            "and it is not where it was put"
        );

        scene.keep(
            mesh,
            TextureId::WHITE,
            vec![Instance::new(&Transform::at(there), glam::Vec4::ONE, 0.0)],
        );

        let both: Vec<[f32; 3]> = scene.instances().map(|one| one.model[3]).collect();

        assert_eq!(both.len(), 2, "the kept run is not in the list");
        assert!(
            both.contains(&[there.x, there.y, there.z]),
            "what was kept is not where it was kept: {:?}",
            both
        );
    }

    /// Spec 0098: the cap in Rust and the cap in the shader are one number.
    /// Spec 0105: a thing with light of its own may wear a picture.
    ///
    /// **Both halves, because either alone is useless.** A glow that loses
    /// the texture draws the mesh's whole shape flat white, which for a
    /// star burst is a white square. A texture that loses the glow leaves
    /// the surface lit by whatever is around it, which for a lamp's own
    /// flare is nothing: xanadu's pool rays drew black on the side facing
    /// the room, since the lamp making them is inside them.
    #[test]
    fn a_glowing_thing_may_wear_a_picture() {
        let mut scene = Scene::new();
        let picture = TextureId(7);

        scene.push_glowing_textured(
            MeshId(0),
            picture,
            &Transform::at(glam::Vec3::ZERO),
            glam::vec4(2.0, 3.0, 4.0, 0.9),
            0.0,
            1.0,
        );

        let kept: Vec<_> = scene.instances().collect();

        assert_eq!(kept.len(), 1, "one push, {} instances", kept.len());
        assert_eq!(kept[0].glow, 1.0, "the glow was dropped");

        let wearing: Vec<TextureId> = scene.instances.keys().map(|key| key.1).collect();

        assert_eq!(
            wearing,
            vec![picture],
            "a glowing thing came out wearing {:?} rather than its picture",
            wearing
        );

        // and the plain one still goes where it always did, so that this
        // did not move the push sixteen games call
        let mut plain = Scene::new();
        plain.push_glowing(
            MeshId(0),
            &Transform::at(glam::Vec3::ZERO),
            glam::vec4(2.0, 3.0, 4.0, 1.0),
            0.0,
            1.0,
        );

        let white: Vec<TextureId> = plain.instances.keys().map(|key| key.1).collect();

        assert_eq!(white, vec![TextureId::WHITE], "the plain glow moved");
    }

    /// Spec 0150: a drifting surface carries its slide, and every other
    /// push leaves the picture where its quad put it.
    ///
    /// **The second half is the whole of why nothing moved.** The term is
    /// added to every uv in the vertex stage, so a push that left it
    /// uninitialised would slide a surface in one of sixteen games by
    /// whatever was in that memory.
    #[test]
    fn only_a_drifting_surface_slides_its_picture() {
        let mut scene = Scene::new();

        scene.push_drifting(
            MeshId(0),
            TextureId(7),
            &Transform::at(glam::Vec3::ZERO),
            glam::Vec4::ONE,
            0.0,
            glam::vec2(0.25, -0.5),
        );

        let slid: Vec<[f32; 2]> = scene
            .instances
            .values()
            .flatten()
            .map(|one| one.drift)
            .collect();

        assert_eq!(slid, vec![[0.25, -0.5]], "the slide did not arrive");

        // and the push every game calls leaves it alone
        let mut plain = Scene::new();

        plain.push_textured(
            MeshId(0),
            TextureId(7),
            &Transform::at(glam::Vec3::ZERO),
            glam::Vec4::ONE,
            0.0,
        );

        let still: Vec<[f32; 2]> = plain
            .instances
            .values()
            .flatten()
            .map(|one| one.drift)
            .collect();

        assert_eq!(
            still,
            vec![Instance::NO_DRIFT],
            "a plain picture came out sliding"
        );
    }

    #[test]
    fn the_tracer_holds_the_same_cap() {
        use crate::shaders::{says, TRACE};

        assert_eq!(
            says::<usize>(TRACE, "MAX_TRACED_LAMPS"),
            MAX_TRACED_LAMPS,
            "the tracer's lamp cap is two numbers"
        );
    }

    /// Spec 0107: an instance goes to the GPU as three rows of an inverse,
    /// a colour and four offsets, packed the way the shader reads them.
    ///
    /// **Asked of the bytes and not of the fields.** This was spec 0098's
    /// box, which carried a float nobody read in each corner's padding
    /// because a `vec3<f32>` aligns to sixteen. Rows of four spend nothing
    /// on padding, and the reason to hold it is unchanged: a struct that
    /// packs differently from what the shader expects is a room traced out
    /// of the wrong memory rather than a compile error.
    #[test]
    fn an_instance_packs_the_way_the_shader_reads_it() {
        let one = Placed {
            into_it: [
                [1.0, 2.0, 3.0, 4.0],
                [5.0, 6.0, 7.0, 8.0],
                [9.0, 10.0, 11.0, 12.0],
            ],
            color: [0.1, 0.2, 0.3, 1.0],
            first_node: 13,
            first_tri: 14,
            first_index: 15,
            first_vertex: 16,
        };
        let bytes: &[u8] = bytemuck::bytes_of(&one);
        let floats: &[f32] = bytemuck::cast_slice(bytes);
        let whole: &[u32] = bytemuck::cast_slice(bytes);

        assert_eq!(Placed::SIZE, 80, "an instance is not five sixteens");
        assert_eq!(
            floats[0..12],
            (1..=12).map(|n| n as f32).collect::<Vec<f32>>()[..]
        );
        assert_eq!(floats[12..16], [0.1, 0.2, 0.3, 1.0], "the colour moved");
        assert_eq!(whole[16..20], [13, 14, 15, 16], "the offsets moved");
    }

    /// Spec 0058: what is kept outlives the frame it was kept in.
    #[test]
    fn what_is_kept_outlives_a_frame() {
        let mut scene = Scene::new();
        let instances = vec![one_at(glam::Vec3::ZERO), one_at(glam::Vec3::X)];
        let kept = scene.keep(MeshId(0), TextureId::WHITE, instances.clone());

        scene.push(MeshId(0), &Transform::at(glam::Vec3::Y));
        assert_eq!(scene.batches(false).len(), 1, "the push is not there");

        scene.reset();

        assert!(scene.batches(false).is_empty(), "a push outlived its frame");
        assert_eq!(scene.kept_len(kept), Some(2), "the kept run did not");
        assert_eq!(scene.keepings().count(), 1);
        assert!(!scene.is_empty(), "a scene with a kept run is not empty");
    }

    /// Spec 0058: moving one instance leaves the others where they are, and
    /// measures the run again.
    #[test]
    fn moving_one_leaves_the_others_alone() {
        let mut scene = Scene::new();
        let instances = vec![one_at(glam::Vec3::ZERO), one_at(glam::Vec3::X * 2.0)];
        let kept = scene.keep(MeshId(0), TextureId::WHITE, instances.clone());
        let was = scene.keepings().next().expect("the run").round;

        scene.moved(
            kept,
            1,
            &Transform::at(glam::Vec3::X * 40.0),
            Vec4::ONE,
            Instance::DEFAULT_SHININESS,
        );

        let now = scene.keepings().next().expect("the run");
        // read in the world, which is not where a kept instance is stored:
        // spec 0063 holds a run relative to its own middle, and that middle
        // moves when one of its instances does
        let at = |n: usize| now.instances[n].model[3][0] + now.round.at.x;

        assert_eq!(at(0), 0.0, "the one that did not move, moved");
        assert_eq!(at(1), 40.0, "the one that moved, did not");
        assert!(
            now.round.reach > was.reach,
            "the sphere round the run was not measured again"
        );
    }

    /// Spec 0063: a kept instance plus the middle of what holds it is the
    /// instance that was handed over, out at the far wall as well as near
    /// the origin.
    ///
    /// Thirty three kilometres is where spec 0051 put the marble, and the
    /// reason it had to: a world position that far out has about four
    /// millimetres of precision left in an `f32`, so a sphere drawn there
    /// comes out in steps. A place relative to the middle of its own run has
    /// all of it back.
    #[test]
    fn a_run_relative_instance_lands_where_it_did() {
        let far = 33_280.0;
        let places = [
            glam::Vec3::new(far, 0.0, 0.0),
            glam::Vec3::new(far + 0.25, 0.0, 0.0),
            glam::Vec3::new(far, 0.125, -0.5),
        ];
        let mut scene = Scene::new();
        let instances: Vec<Instance> = places.iter().map(|at| one_at(*at)).collect();

        scene.keep(MeshId(0), TextureId::WHITE, instances.clone());

        let run = scene.keepings().next().expect("the run");

        for (n, at) in places.iter().enumerate() {
            let back = run.instances[n].shifted(run.round.at);

            assert_eq!(
                [back.model[3][0], back.model[3][1], back.model[3][2]],
                [at.x, at.y, at.z],
                "instance {} did not land where it was put",
                n
            );
        }

        // and the thing that makes it exact: what is stored is small
        for instance in &run.instances {
            assert!(
                instance.model[3][0].abs() < 1.0,
                "a kept instance is still holding a world position"
            );
        }
    }

    /// Spec 0058: a dropped run is gone, and its handle stops answering.
    #[test]
    fn a_dropped_run_is_gone() {
        let mut scene = Scene::new();
        let first = scene.keep(MeshId(0), TextureId::WHITE, vec![one_at(glam::Vec3::ZERO)]);
        let second = scene.keep(MeshId(1), TextureId::WHITE, vec![one_at(glam::Vec3::X)]);

        scene.drop(first);

        assert_eq!(scene.kept_len(first), None, "the handle still answers");
        assert_eq!(
            scene.kept_len(second),
            Some(1),
            "the other run went with it"
        );
        assert_eq!(scene.keepings().count(), 1);

        // and the room comes back: the next run takes the empty slot rather
        // than growing the list
        let third = scene.keep(MeshId(2), TextureId::WHITE, vec![one_at(glam::Vec3::Y)]);

        assert_eq!(third, first, "the empty slot was not reused");
        assert_eq!(scene.keepings().count(), 2);
    }

    /// Spec 0058: a handle to nothing does nothing, rather than taking the
    /// frame down.
    #[test]
    fn a_handle_to_nothing_does_nothing() {
        let mut scene = Scene::new();
        let kept = scene.keep(MeshId(0), TextureId::WHITE, vec![one_at(glam::Vec3::ZERO)]);

        scene.drop(kept);
        scene.moved(
            kept,
            0,
            &Transform::at(glam::Vec3::Y),
            Vec4::ONE,
            Instance::DEFAULT_SHININESS,
        );
        scene.drop(kept);

        assert_eq!(scene.keepings().count(), 0);
    }

    /// One instance, standing somewhere.
    fn one_at(at: glam::Vec3) -> Instance {
        Instance::new(&Transform::at(at), Vec4::ONE, Instance::DEFAULT_SHININESS)
    }

    /// A run of `n` instances spread through a box, which is what a game's
    /// world looks like to the thing that cuts it up.
    fn spread(n: usize) -> Vec<Instance> {
        (0..n)
            .map(|i| {
                let i = i as f32;

                one_at(glam::Vec3::new(
                    (i * 0.37).sin() * 100.0,
                    (i * 0.11).cos() * 40.0,
                    (i * 0.53).sin() * 100.0,
                ))
            })
            .collect()
    }

    /// Spec 0064: a name standing at the version it already stands at does
    /// not build anything.
    ///
    /// This is the frame a world that is not moving should cost, and the
    /// closure counting its own calls is the only way to see it from here.
    #[test]
    fn standing_still_builds_nothing() {
        let mut scene = Scene::new();
        let mut built = 0;

        for _ in 0..5 {
            scene.standing(Name(1), 7, MeshId(0), TextureId::WHITE, |into| {
                built += 1;
                into.extend(spread(WORTH_A_DRAW));
            });
            scene.reset();
        }

        assert_eq!(built, 1, "a run that did not change was built again");
        assert_eq!(scene.standing_as(Name(1)), Some(1));
        assert_eq!(scene.keepings().count(), 1);
    }

    /// Spec 0064: and one at a new version is built again, with the old
    /// one let go rather than left beside it.
    #[test]
    fn a_new_version_is_built_again() {
        let mut scene = Scene::new();
        let mut built = 0;

        for version in [1, 1, 2] {
            scene.standing(Name(1), version, MeshId(0), TextureId::WHITE, |into| {
                built += 1;
                into.extend(
                    spread(WORTH_A_DRAW)
                        .iter()
                        .map(|one| one.shifted(glam::Vec3::X * 1000.0 * version as f32)),
                );
            });
            scene.reset();
        }

        assert_eq!(built, 2, "a new version was not built");
        assert_eq!(
            scene.keepings().count(),
            1,
            "the run it replaced is still being drawn"
        );

        let run = scene.keepings().next().expect("the run");

        assert!(run.round.at.x > 1500.0, "the old version is what is drawn");
    }

    /// Spec 0064: a name nobody mentions is let go, and one mentioned
    /// inside the window is not.
    #[test]
    fn a_run_nobody_mentions_goes_away() {
        let mut scene = Scene::new();

        scene.standing(Name(1), 0, MeshId(0), TextureId::WHITE, |into| {
            into.extend(spread(WORTH_A_DRAW))
        });

        for _ in 0..REMEMBERED - 1 {
            scene.reset();
        }

        assert_eq!(
            scene.keepings().count(),
            1,
            "a run was let go inside the window"
        );

        scene.reset();

        assert_eq!(
            scene.keepings().count(),
            0,
            "a run nobody mentioned is still held"
        );
        assert_eq!(scene.standing_as(Name(1)), None);
    }

    /// Spec 0064: and mentioning it again inside the window keeps it, with
    /// nothing built.
    #[test]
    fn mentioning_a_run_again_keeps_it() {
        let mut scene = Scene::new();
        let mut built = 0;

        for _ in 0..REMEMBERED * 3 {
            scene.standing(Name(1), 0, MeshId(0), TextureId::WHITE, |into| {
                built += 1;
                into.extend(spread(WORTH_A_DRAW));
            });
            scene.reset();
        }

        assert_eq!(built, 1);
        assert_eq!(
            scene.keepings().count(),
            1,
            "a run mentioned every frame was let go"
        );
    }

    /// Spec 0071: a run past what this build may hold does not fit, and
    /// the room already taken counts against it.
    ///
    /// Asked of the arithmetic rather than of `keep`, because the budget
    /// is `usize::MAX` on the machine these tests run on and the case
    /// worth holding is the one this build cannot reach.
    #[test]
    fn what_will_not_fit_in_a_tab_is_left_out() {
        assert!(
            fits_the_budget(0, 100, 100),
            "a run that exactly fits did not"
        );
        assert!(
            !fits_the_budget(0, 101, 100),
            "a run past the budget fitted"
        );
        assert!(
            !fits_the_budget(60, 50, 100),
            "a run fitted on its own when the room was already taken"
        );
        assert!(fits_the_budget(60, 40, 100));
        assert!(
            !fits_the_budget(usize::MAX - 1, 2, usize::MAX - 1),
            "the arithmetic wrapped rather than refusing"
        );
    }

    /// Spec 0071: and a desktop has no budget at all.
    #[test]
    fn a_desktop_has_no_budget() {
        #[cfg(not(target_arch = "wasm32"))]
        {
            assert_eq!(
                BUDGET,
                usize::MAX,
                "a desktop grew a ceiling it does not need"
            );

            let mut scene = Scene::new();

            scene.keep(MeshId(0), TextureId::WHITE, spread(WORTH_A_DRAW));

            assert_eq!(scene.keepings().count(), 1);
            assert_eq!(scene.turned.kept, 0, "a desktop turned something away");
        }
    }

    /// Spec 0071: letting a run go gives its room back.
    #[test]
    fn letting_a_run_go_gives_its_room_back() {
        let mut scene = Scene::new();
        let kept = scene.keep(MeshId(0), TextureId::WHITE, spread(WORTH_A_DRAW));

        assert_eq!(scene.held, WORTH_A_DRAW);

        scene.drop(kept);

        assert_eq!(
            scene.held, 0,
            "a run that was let go is still counted against the budget"
        );
    }

    /// Spec 0068: a scene that pushes a great many instances is told once,
    /// and not again.
    #[test]
    fn the_slow_path_says_so_once() {
        let mut scene = Scene::new();
        let push = |scene: &mut Scene, how_many: usize| {
            for n in 0..how_many {
                scene.push_textured(
                    MeshId(0),
                    TextureId::WHITE,
                    &Transform::at(glam::Vec3::X * n as f32),
                    Vec4::ONE,
                    Instance::DEFAULT_SHININESS,
                );
            }
        };

        push(&mut scene, LOUD - 1);
        scene.reset();

        assert!(!scene.said_so, "a scene under the line was told anyway");

        push(&mut scene, LOUD);
        scene.reset();

        assert!(scene.said_so, "a scene over the line was not told");

        // and the flag is what stops it saying so again, which is the
        // whole of what "once" means here
        let said = scene.said_so;

        push(&mut scene, LOUD);
        scene.reset();

        assert!(said && scene.said_so);
    }

    /// Spec 0064: a run too small to be worth a draw call of its own is
    /// pushed with the rest of the frame, so it joins whatever else wears
    /// the same mesh and texture.
    ///
    /// This is the decision the arcade was making for itself with a
    /// `KEPT_AT` of 32. Three runs of four boxes each should be one draw,
    /// not three.
    #[test]
    fn a_run_too_small_for_a_draw_is_pushed() {
        let mut scene = Scene::new();

        for name in 0..3 {
            scene.standing(Name(name), 0, MeshId(0), TextureId::WHITE, |into| {
                into.extend(spread(4))
            });
        }

        assert_eq!(
            scene.keepings().count(),
            0,
            "a run of four was given a draw call of its own"
        );
        assert_eq!(scene.standing_as(Name(0)), Some(0));

        let batches = scene.batches(false);

        assert_eq!(batches.len(), 1, "three small runs were not one batch");
        assert_eq!(batches[0].4.len(), 12);
    }

    /// Spec 0064: and it is pushed again every frame, without being built
    /// again.
    ///
    /// The copy is what pushing has always cost. What the version saves
    /// here is the building, which for the arcade is walking its collision
    /// boxes and making an instance out of each one.
    #[test]
    fn a_small_run_is_pushed_every_frame_and_built_once() {
        let mut scene = Scene::new();
        let mut built = 0;

        for _ in 0..4 {
            scene.reset();
            scene.standing(Name(1), 0, MeshId(0), TextureId::WHITE, |into| {
                built += 1;
                into.extend(spread(4));
            });

            assert_eq!(
                scene.batches(false).first().map(|batch| batch.4.len()),
                Some(4),
                "a small run stopped being drawn"
            );
        }

        assert_eq!(built, 1, "a run that did not change was built again");
    }

    /// Spec 0064: a run past the size worth rejecting as one piece is cut
    /// into cells, and the instances of a cell are near each other.
    #[test]
    fn a_big_run_is_cut_into_cells() {
        let instances = spread(CELL * 3);
        let cut = cells(&instances);

        assert!(
            cut.len() > 1,
            "a run of {} was left as one piece",
            instances.len()
        );

        // and each cell holds a part of the world rather than a slice of
        // the list: a cell's own reach is smaller than the whole run's
        let whole = Round::of(&instances);

        for cell in &cut {
            assert!(
                Round::of(cell).reach < whole.reach,
                "a cell is as big as the run it came out of"
            );
        }
    }

    /// Spec 0064: and one under it is left alone, because a run that is
    /// worth rejecting whole costs nothing to reject.
    #[test]
    fn a_small_run_is_left_alone() {
        assert_eq!(cells(&spread(CELL)).len(), 1);
        assert_eq!(cells(&spread(7)).len(), 1);
        assert_eq!(cells(&[]).len(), 1);
    }

    /// Spec 0072: a cell is allocated once, at the size it ends up.
    ///
    /// The capacity is the test because the capacity is the point. A cell
    /// that grew holds more room than it uses and held itself twice on the
    /// way there, and at twelve million instances in eight thousand cells
    /// that churn is what stopped a browser.
    #[test]
    fn a_cell_is_allocated_once_and_exactly() {
        let cut = cells(&spread(CELL * 3));

        assert!(
            cut.len() > 1,
            "this run was not cut up, so nothing is tested"
        );

        for cell in &cut {
            assert_eq!(
                cell.len(),
                cell.capacity(),
                "a cell was grown into rather than counted first"
            );
        }
    }

    /// Spec 0064: cutting a run up loses nothing and copies nothing twice.
    ///
    /// The property everything else here stands on. A cell that quietly
    /// lost a cube is a hole in the world, and nothing else in this engine
    /// would notice one.
    #[test]
    fn cutting_a_run_up_loses_nothing() {
        let instances = spread(CELL * 4 + 11);
        let cut = cells(&instances);
        let out: usize = cut.iter().map(|cell| cell.len()).sum();

        assert_eq!(out, instances.len(), "a cell lost or gained instances");

        let places = |runs: &[Instance]| {
            let mut all: Vec<[i64; 3]> = runs
                .iter()
                .map(|one| {
                    [
                        (one.model[3][0] * 4096.0) as i64,
                        (one.model[3][1] * 4096.0) as i64,
                        (one.model[3][2] * 4096.0) as i64,
                    ]
                })
                .collect();
            all.sort_unstable();
            all
        };
        let mine: Vec<Instance> = cut.into_iter().flatten().collect();

        assert_eq!(
            places(&mine),
            places(&instances),
            "what came out is not what went in"
        );
    }

    /// Spec 0046: past the cap the extra are dropped and said so.
    #[test]
    fn too_many_outlines_are_dropped_and_said_so() {
        let mut scene = Scene::new();

        for n in 0..(MAX_OUTLINES + 10) {
            let at = glam::Vec3::splat(n as f32);
            scene.outline(Aabb::new(at, at + glam::Vec3::ONE), Vec4::ONE);
        }

        assert_eq!(scene.outlines().len(), MAX_OUTLINES);
    }

    /// Spec 0046: they are this frame's, like everything else here.
    #[test]
    fn reset_drops_the_outlines() {
        let mut scene = Scene::new();
        scene.outline(Aabb::new(glam::Vec3::ZERO, glam::Vec3::ONE), Vec4::ONE);
        assert_eq!(scene.outlines().len(), 1);

        scene.reset();
        assert!(scene.outlines().is_empty(), "an outline outlived its frame");
    }
    use super::*;

    fn spot(at: f32) -> SpotLight {
        SpotLight::new(
            glam::Vec3::splat(at),
            -glam::Vec3::Y,
            glam::Vec3::ONE,
            1.0,
            8.0,
            0.3,
            0.6,
        )
    }

    #[test]
    fn spot_lights_are_cleared_with_the_scene() {
        let mut scene = Scene::new();
        scene.push_spot(spot(1.0));
        assert_eq!(scene.spot_lights().len(), 1);

        scene.reset();

        assert!(scene.spot_lights().is_empty(), "a spot outlived its frame");
    }

    #[test]
    fn only_the_first_four_spots_are_kept() {
        let mut scene = Scene::new();
        for index in 0..MAX_SPOT_LIGHTS + 3 {
            scene.push_spot(spot(index as f32));
        }

        assert_eq!(scene.spot_lights().len(), MAX_SPOT_LIGHTS);
        assert_eq!(scene.spot_lights()[0].position.x, 0.0);
    }

    #[test]
    fn lamps_and_spots_are_counted_apart() {
        let mut scene = Scene::new();
        scene.push_light(lamp(1.0));
        scene.push_spot(spot(2.0));

        assert_eq!(scene.point_lights().len(), 1);
        assert_eq!(scene.spot_lights().len(), 1);
    }

    fn lamp(at: f32) -> PointLight {
        PointLight::new(glam::Vec3::splat(at), glam::Vec3::ONE, 1.0, 5.0)
    }

    #[test]
    fn point_lights_are_cleared_with_the_scene() {
        let mut scene = Scene::new();
        scene.push_light(lamp(1.0));
        scene.push_light(lamp(2.0));
        assert_eq!(scene.point_lights().len(), 2);

        scene.reset();

        assert!(scene.point_lights().is_empty(), "a lamp outlived its frame");
    }

    #[test]
    fn only_the_lamps_that_fit_are_kept() {
        let mut scene = Scene::new();
        for index in 0..MAX_POINT_LIGHTS + 4 {
            scene.push_light(lamp(index as f32));
        }

        assert_eq!(scene.point_lights().len(), MAX_POINT_LIGHTS);
        // the first pushed survive, not the last: dropping the ones a game
        // already placed to make room for later ones would be worse
        assert_eq!(scene.point_lights()[0].position.x, 0.0);
        assert_eq!(
            scene.point_lights()[MAX_POINT_LIGHTS - 1].position.x,
            (MAX_POINT_LIGHTS - 1) as f32
        );
    }

    #[test]
    fn a_fresh_scene_has_no_lamps() {
        assert!(Scene::new().point_lights().is_empty());
    }

    #[test]
    fn an_instance_is_translucent_when_its_alpha_is_short() {
        let solid = Instance::new(&Transform::new(), glam::vec4(1.0, 1.0, 1.0, 1.0), 32.0);
        let clear = Instance::new(&Transform::new(), glam::vec4(1.0, 1.0, 1.0, 0.4), 32.0);

        assert!(!solid.is_translucent());
        assert!(clear.is_translucent());
    }
    use glam::Vec3;

    #[test]
    fn repeated_meshes_are_instanced() {
        let cube = MeshId(0);
        let plane = MeshId(1);
        let mut scene = Scene::new();

        scene.push(cube, &Transform::at(Vec3::ZERO));
        scene.push(cube, &Transform::at(Vec3::X));
        scene.push(plane, &Transform::new());

        let batches = scene.batches(false);

        // one draw per mesh, not one per thing drawn
        assert_eq!(batches.len(), 2);
        assert_eq!(batches[0].0, cube);
        assert_eq!(batches[0].4.len(), 2);
        assert_eq!(batches[1].4.len(), 1);
    }

    /// Spec 0132: the mask is bound for a batch, so it keys one.
    #[test]
    fn one_mesh_under_two_masks_is_two_batches() {
        let ball = MeshId(0);
        let grass = TextureId(2);
        let coast = TextureId(3);
        let ice = TextureId(4);
        let whole = Cut { at: 0.5, over: 0.1 };
        let mut scene = Scene::new();

        scene.push_cut_wrapped(
            ball,
            grass,
            coast,
            &Transform::new(),
            glam::Vec4::ONE,
            0.0,
            whole,
        );
        scene.push_cut_wrapped(
            ball,
            grass,
            coast,
            &Transform::at(Vec3::X),
            glam::Vec4::ONE,
            0.0,
            whole,
        );

        // the control: one mask, one batch, however many copies
        assert_eq!(scene.batches(false).len(), 1, "one mask drew twice");
        assert_eq!(scene.batches(false)[0].4.len(), 2);

        scene.push_cut_wrapped(
            ball,
            grass,
            ice,
            &Transform::new(),
            glam::Vec4::ONE,
            0.0,
            whole,
        );

        assert_eq!(
            scene.batches(false).len(),
            2,
            "two masks on one mesh and one texture came back as one batch, so \
             whichever was bound drew both"
        );
    }

    /// Spec 0132: and everything that asked for no mask reads the flat one,
    /// which is opaque and cuts nothing.
    #[test]
    fn a_push_that_says_nothing_about_a_mask_is_keyed_flat() {
        let cube = MeshId(0);
        let bricks = TextureId(2);
        let mut scene = Scene::new();

        scene.push(cube, &Transform::new());
        scene.push_textured(cube, bricks, &Transform::new(), glam::Vec4::ONE, 0.0);
        scene.push_cut(
            cube,
            bricks,
            &Transform::new(),
            glam::Vec4::ONE,
            0.0,
            Cut { at: 0.5, over: 0.1 },
        );

        for (_, _, _, mask, _) in scene.batches(false) {
            assert_eq!(
                mask,
                TextureId::FLAT,
                "a push that asked for no mask was keyed to one"
            );
        }
    }

    #[test]
    fn one_mesh_in_two_textures_is_two_batches() {
        let cube = MeshId(0);
        let bricks = TextureId(1);
        let mut scene = Scene::new();

        scene.push(cube, &Transform::new());
        scene.push_textured(cube, bricks, &Transform::new(), Vec4::ONE, 32.0);

        // a draw call wears one texture, so the same mesh splits
        assert_eq!(scene.batches(false).len(), 2);
    }

    #[test]
    fn an_instance_carries_its_transform_and_color() {
        let transform = Transform::at(Vec3::new(1.0, 2.0, 3.0));
        let instance = Instance::new(&transform, Vec4::new(1.0, 0.0, 0.0, 1.0), 8.0);

        // translation lives in the last column
        assert_eq!(instance.model[3][0], 1.0);
        assert_eq!(instance.model[3][1], 2.0);
        assert_eq!(instance.model[3][2], 3.0);
        assert_eq!(instance.color, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(instance.shininess, 8.0);
    }

    /// Spec 0060: an instance is small, and its layout is what the pipeline
    /// is built from.
    ///
    /// It was 120 bytes: a whole 4x4 matrix with a row of nought, nought,
    /// nought, one in it, and a normal matrix the model matrix already
    /// contained. Both are gone, which is a frame of a million instances
    /// carrying seventy two megabytes rather than a hundred and twenty.
    ///
    /// **72 and not 68.** Spec 0012's specular strength is a fifth float and
    /// there is no spare slot: the four columns, the colour and the
    /// shininess pack exactly, and this struct is four byte aligned, so a
    /// byte would cost as much as a float. A million instances carry four
    /// megabytes more than they did.
    ///
    /// **And 84 and not 76, since spec 0119.** The cut is two numbers and
    /// not one, and the second is the one worth defending: a threshold on
    /// its own cannot say how soft the edge is, and baking the softness into
    /// the picture does not work, because a field scaled steep enough to
    /// ramp over a third of its range saturates at both ends and the
    /// threshold then has nothing left to move through. Two floats is eight
    /// bytes on every instance in the engine for a thing a handful of
    /// surfaces use, which is the same bargain spec 0105 struck for `glow`
    /// and twice the price. It buys xanadu four sky textures down to one, 48
    /// MB, which is six times what the field costs back at any instance
    /// count this engine has ever drawn.
    ///
    /// **And 96 and not 92, since spec 0144.** Depth in a bump map is one
    /// float and the alternative was a second texture binding on every
    /// pipeline, which is a far worse trade than four bytes an instance.
    /// Spec 0145: a surface can give off light and be cut by its own
    /// alpha in the one draw.
    ///
    /// **And 100 and not 96, since spec 0147.** Whether the room lights a
    /// surface is one bit, and four bytes is the cheapest this struct can
    /// carry one: it is four byte aligned, so a bool would cost the same as
    /// a float. The alternative is an entry point of its own, the way water
    /// and the sky have one, which is a pipeline in every variant the mesh
    /// pass already keeps. Against that, four bytes an instance bought
    /// xanadu's baths six milliseconds of GPU a frame.
    ///
    /// **Against the plain glowing push and not against nothing.** That
    /// one carries `Cut::WHOLE`, which passes the picture's alpha through
    /// untouched, so a test that only read the glow would pass whether or
    /// not the cut had arrived.
    #[test]
    fn a_surface_can_give_off_light_and_be_cut_at_once() {
        let mut scene = Scene::new();
        let at = Transform::at(Vec3::ZERO);
        let eaten = Cut { at: 0.4, over: 0.1 };

        scene.push_glowing_cut(MeshId(0), TextureId(1), &at, Vec4::ONE, 60.0, 0.7, eaten);
        scene.push_glowing_textured(MeshId(0), TextureId(1), &at, Vec4::ONE, 60.0, 0.7);

        let drawn = &scene.instances[&(MeshId(0), TextureId(1), TextureId::FLAT, TextureId::FLAT)];

        assert_eq!(drawn.len(), 2, "both pushes should land in the one bracket");
        assert_eq!(drawn[0].glow, 0.7, "the cut one lost its glow");
        assert_eq!(drawn[0].cut.at, eaten.at, "the cut did not arrive");
        assert_eq!(
            drawn[0].cut.over, eaten.over,
            "the cut's width did not arrive"
        );

        // and the plain one is untouched, so this is the cut and not the push
        assert_eq!(drawn[1].glow, 0.7);
        assert_eq!(drawn[1].cut.at, Cut::WHOLE.at, "the plain push grew a cut");
        assert_eq!(
            drawn[1].cut.over,
            Cut::WHOLE.over,
            "the plain push grew a cut"
        );

        // half of a picture's alpha is gone at the middle of that cut
        let one = &drawn[0];
        assert!(one.cuts(0.35) <= 0.0, "something below the cut survived it");
        assert!(one.cuts(0.55) >= 1.0, "something above the cut was eaten");
        assert!(
            (one.cuts(0.45) - 0.5).abs() < 0.01,
            "the middle of the cut reads {}, not a half",
            one.cuts(0.45)
        );
    }

    #[test]
    fn an_instance_is_small() {
        // four tightly packed columns, a color, a shininess, a strength, a
        // glow, spec 0119's two, spec 0120's one, spec 0123's one, spec
        // 0144's one, spec 0147's one, spec 0150's two and spec 0160's two.
        assert_eq!(
            std::mem::size_of::<Instance>(),
            48 + 16 + 4 + 4 + 4 + 4 + 4 + 4 + 4 + 4 + 4 + 8 + 8
        );

        // **A ceiling and not a measurement**, which is why it is round and
        // why it moves when a term is added rather than tracking the sum
        // above it. Every instance in every frame carries all of this, and
        // the arcade's heaviest frame writes tens of thousands of them, so
        // the thing worth noticing is a term that doubles the struct rather
        // than a term that costs eight bytes.
        assert!(std::mem::size_of::<Instance>() <= 120);
        assert_eq!(std::mem::offset_of!(Instance, color), 48);
        assert_eq!(std::mem::offset_of!(Instance, shininess), 64);
        assert_eq!(std::mem::offset_of!(Instance, specular), 68);
        assert_eq!(std::mem::offset_of!(Instance, glow), 72);
        assert_eq!(std::mem::offset_of!(Instance, cut), 76);
        assert_eq!(std::mem::offset_of!(Instance, air), 84);
        assert_eq!(std::mem::offset_of!(Instance, sun), 88);
        assert_eq!(std::mem::offset_of!(Instance, relief), 92);
        assert_eq!(std::mem::offset_of!(Instance, unlit), 96);
        assert_eq!(std::mem::offset_of!(Instance, drift), 100);
        assert_eq!(std::mem::offset_of!(Instance, chop), 108);

        let attributes = Instance::DESC.attributes;
        assert_eq!(attributes[3].offset, 36);
        assert_eq!(attributes[4].offset, 48);
        assert_eq!(attributes[5].offset, 64);
        assert_eq!(attributes[6].offset, 68);
        assert_eq!(attributes[7].offset, 72);
        assert_eq!(attributes[8].offset, 76);
        assert_eq!(attributes[9].offset, 84);
        assert_eq!(attributes[10].offset, 88);
        assert_eq!(attributes[11].offset, 92);
        assert_eq!(attributes[12].offset, 96);
        assert_eq!(attributes[13].offset, 100);
        assert_eq!(attributes[14].offset, 108);
        assert_eq!(Instance::DESC.array_stride, Instance::SIZE);
    }

    /// Spec 0012: a bumped surface can say how strong its highlight is, and
    /// the plain bumped push still hands out the default.
    ///
    /// **Both halves, because the point of the pair is that one moved and
    /// one did not.** A strength that does not reach the instance is a knob
    /// wired to nothing, and a `push_bumped` that quietly stopped handing
    /// out `DEFAULT_SPECULAR` would change every bumped surface in sixteen
    /// games without a line of theirs being touched.
    #[test]
    fn a_bumped_surface_says_how_strong_its_highlight_is() {
        let mut scene = Scene::new();
        let put = Transform::at(glam::Vec3::ZERO);

        scene.push_bumped(
            MeshId(0),
            TextureId::WHITE,
            TextureId::FLAT,
            &put,
            Vec4::ONE,
            8.0,
        );
        scene.push_bumped_surface(
            MeshId(1),
            TextureId::WHITE,
            TextureId::FLAT,
            &put,
            Vec4::ONE,
            8.0,
            0.11,
        );

        let strength = |mesh: usize| {
            scene
                .instances
                .iter()
                .find(|(&(id, _, _, _), _)| id == MeshId(mesh))
                .map(|(_, run)| run.first().expect("a pushed instance").specular)
                .expect("the mesh that was pushed")
        };

        assert_eq!(
            strength(0),
            Instance::DEFAULT_SPECULAR,
            "a plain bumped push no longer hands out the default strength, so every \
             bumped surface in every game has moved"
        );
        assert_eq!(
            strength(1),
            0.11,
            "the strength a bumped push was given did not reach its instance"
        );
    }

    /// Spec 0123: a sky takes none of the sun unless it asks for some.
    ///
    /// **This is the whole of why spec 0086 still holds.** A backdrop, a dome
    /// round the eye, a moon, a field of stars: each is pushed the way it
    /// always was and each comes out with `NO_SUN`, so `fs_sky` adds nothing
    /// to it and the hard terminator spec 0086 exists to prevent cannot come
    /// back.
    #[test]
    fn a_sky_takes_none_of_the_sun_unless_it_asks() {
        let mut scene = Scene::new();
        let put = Transform::at(glam::Vec3::ZERO);

        scene.push(MeshId(0), &put);
        scene.push_colored(MeshId(1), &put, Vec4::ONE);
        scene.push_textured(MeshId(2), TextureId::WHITE, &put, Vec4::ONE, 8.0);
        scene.push_surface(MeshId(3), TextureId::WHITE, &put, Vec4::ONE, 8.0, 1.0);
        scene.push_cut(
            MeshId(4),
            TextureId::WHITE,
            &put,
            Vec4::ONE,
            8.0,
            Cut::WHOLE,
        );
        scene.push_glowing(MeshId(5), &put, Vec4::ONE, 8.0, 1.0);

        for (&(mesh, _, _, _), run) in &scene.instances {
            for one in run {
                assert_eq!(
                    one.sun,
                    Instance::NO_SUN,
                    "mesh {} takes {} of the sun without asking",
                    mesh.0,
                    one.sun
                );
            }
        }

        // and one that asks carries what it asked for, clamped
        for (asked, want) in [(0.0, 0.0), (0.4, 0.4), (1.0, 1.0), (3.0, 1.0), (-1.0, 0.0)] {
            let mut scene = Scene::new();

            scene.push_sunlit(
                MeshId(9),
                TextureId::WHITE,
                TextureId::FLAT,
                &put,
                Vec4::ONE,
                Cut::WHOLE,
                asked,
            );

            let took = scene.instances.values().flatten().next().unwrap().sun;

            assert_eq!(took, want, "a sky asked for {} and took {}", asked, took);
        }
    }

    /// Spec 0123: and the sun is put on a sky in one place, which is the one
    /// entry point that draws one.
    #[test]
    fn the_sun_is_put_on_a_sky_in_one_place() {
        let source = crate::shaders::MESH;

        // its definition and the one call
        assert_eq!(
            source.matches("sun_on_a_sky(").count(),
            2,
            "the sun is put on a sky in {} places and not its definition and one use",
            source.matches("sun_on_a_sky(").count()
        );

        // and that one call is inside the sky's own entry point, not the
        // solid one, which works the sun out from the fragment anyway
        let sky = source
            .split_once("fn fs_sky(")
            .expect("mesh.wgsl draws no sky")
            .1;
        let body = sky.split_once("\n}").expect("fs_sky never ends").0;

        assert!(
            body.contains("sun_on_a_sky("),
            "the sky's entry point never asks for the sun"
        );
    }

    /// Every per-instance field the shader reads is one the layout hands it.
    ///
    /// **Because the other way round is a crash with no message in it.** A
    /// shader that declares `@location(13)` against a buffer that stops at
    /// twelve fails in wgpu's validation, which happens inside the window's
    /// launch callback, which cannot unwind: the crash report names winit and
    /// says nothing about the shader at all. The one on 2026-12-01 took the
    /// real message to stderr and nowhere else.
    ///
    /// So the signature and the layout are read off each other here, by
    /// location and by width, and a field added to one and not the other
    /// fails on a machine with no GPU in it.
    #[test]
    fn every_instance_field_the_shader_reads_is_in_the_layout() {
        let source = crate::shaders::MESH;
        let signature = source
            .split_once("fn vs_main(")
            .expect("mesh.wgsl has no vertex stage")
            .1
            .split_once(") -> VertexOutput {")
            .expect("its vertex stage never ends")
            .0;

        let mut read: Vec<(u32, wgpu::VertexFormat)> = Vec::new();

        for line in signature.lines() {
            let line = line.trim();

            let Some(rest) = line.strip_prefix("@location(") else {
                continue;
            };
            let Some((at, kind)) = rest.split_once(')') else {
                continue;
            };

            let at: u32 = at.parse().expect("a location that is not a number");

            // the mesh's own vertices are a buffer of their own
            if at < 3 {
                continue;
            }

            let kind = kind.trim_end_matches(',').trim();
            let format = match kind.rsplit_once(": ").expect("a parameter with no type").1 {
                "f32" => wgpu::VertexFormat::Float32,
                "vec2<f32>" => wgpu::VertexFormat::Float32x2,
                "vec3<f32>" => wgpu::VertexFormat::Float32x3,
                "vec4<f32>" => wgpu::VertexFormat::Float32x4,
                other => panic!("an instance field of an unknown width: {}", other),
            };

            read.push((at, format));
        }

        let handed: Vec<(u32, wgpu::VertexFormat)> = Instance::DESC
            .attributes
            .iter()
            .map(|one| (one.shader_location, one.format))
            .collect();

        assert_eq!(
            read, handed,
            "the shader reads {:?} and the layout hands it {:?}",
            read, handed
        );
    }

    /// Spec 0144: a surface with no relief asked of it reads its picture
    /// under the pixel, wherever it is looked at from.
    ///
    /// **This is the whole of why nothing moved.** Every push but
    /// `push_in_relief` leaves the term at nought, so the texel a fragment
    /// reads is the texel the quad put there, for every surface in every
    /// game on this engine.
    #[test]
    fn a_surface_with_no_relief_reads_its_picture_where_it_lies() {
        let instance = Instance::new(&Transform::at(glam::Vec3::ZERO), Vec4::ONE, 8.0);

        for slant in 0..=10 {
            let towards = glam::vec3(slant as f32 / 10.0, 0.3, 1.0).normalize();

            assert_eq!(
                instance.relief_shift(towards, glam::Vec2::ONE, 0.5),
                glam::Vec2::ZERO,
                "a default instance shifted a uv at {:?}",
                towards
            );
        }
    }

    /// And relief moves it away from the eye, by more the more edge-on the
    /// ray is, and by nothing at all square on.
    ///
    /// **Away and not toward**, which is the half of this that has a sign
    /// to get wrong. A ray coming in from +u enters the field there and
    /// travels along -u as it goes down, so the texel it meets is the one
    /// behind the pixel, and the high ground appears to grow toward the
    /// eye. Backwards, the surface reads as a hole rather than a mound and
    /// the two are hard to tell apart on a picture of bubbles.
    #[test]
    fn relief_moves_the_reading_away_from_the_eye_and_more_so_at_a_slant() {
        let mut instance = Instance::new(&Transform::at(glam::Vec3::ZERO), Vec4::ONE, 8.0);
        instance.relief = 0.2;

        let square = instance.relief_shift(glam::vec3(0.0, 0.0, 1.0), glam::Vec2::ONE, 0.0);
        assert_eq!(
            square,
            glam::Vec2::ZERO,
            "a ray square on has nothing along the surface to shift by"
        );

        let near = instance.relief_shift(glam::vec3(0.5, 0.0, 1.0), glam::Vec2::ONE, 0.0);
        let far = instance.relief_shift(glam::vec3(2.0, 0.0, 1.0), glam::Vec2::ONE, 0.0);

        assert!(
            near.x < 0.0,
            "a ray from +u read further along +u: {:?}",
            near
        );
        assert!(
            far.x < near.x,
            "the more edge-on ray shifted less: {:?} against {:?}",
            far,
            near
        );

        // and a ray that met the top of the field has nothing left to travel
        assert_eq!(
            instance.relief_shift(glam::vec3(2.0, 0.0, 1.0), glam::Vec2::ONE, 1.0),
            glam::Vec2::ZERO,
            "a ray that met the top of the field still shifted"
        );
    }

    /// Spec 0144: and the shader is the copy that runs.
    #[test]
    fn the_shader_walks_a_height_field_the_way_the_engine_says() {
        let source = crate::shaders::MESH;

        assert!(
            source.contains("fn relieved("),
            "the shader has no relieved"
        );
        assert!(
            source.contains("const RELIEF_STEPS: i32 = 24;"),
            "the shader walks no fixed number of steps, so its reads are in \
             non-uniform control flow"
        );
        assert!(
            !source.contains("textureSample(bump_texture"),
            "a bump read without gradients, which is undefined after the \
             relief march"
        );
        assert!(
            !source.contains("textureSample(surface_texture, surface_sampler, in.uv)\n    ;"),
            "a surface read at the unshifted uv"
        );
    }

    /// Spec 0119: a surface with no cut asked of it is the picture itself.
    ///
    /// **This is the whole of why nothing moved.** Every push but `push_cut`
    /// hands out the defaults, so the alpha a fragment ends up with is the
    /// alpha the texture wrote, for every surface in every game on this
    /// engine.
    #[test]
    fn the_default_cut_is_the_alpha_as_sampled() {
        let instance = Instance::new(&Transform::at(glam::Vec3::ZERO), Vec4::ONE, 8.0);

        for step in 0..=20 {
            let alpha = step as f32 / 20.0;

            assert_eq!(
                instance.cuts(alpha),
                alpha,
                "a default instance moved an alpha of {}",
                alpha
            );
        }
    }

    /// And a cut moves where a field stops being nothing and starts being a
    /// surface.
    ///
    /// Asked at the three places that matter: under the cut is nothing, over
    /// the cut plus its width is all of it, and the half way point is a half.
    /// A field is a gradient, so the middle is the claim that makes this a
    /// ramp rather than a step.
    #[test]
    fn a_cut_says_where_a_field_becomes_a_surface() {
        let mut instance = Instance::new(&Transform::at(glam::Vec3::ZERO), Vec4::ONE, 8.0);
        instance.cut = Cut { at: 0.4, over: 0.2 };

        assert_eq!(instance.cuts(0.0), 0.0);
        assert_eq!(instance.cuts(0.4), 0.0);
        assert!(
            (instance.cuts(0.5) - 0.5).abs() < 1e-6,
            "{}",
            instance.cuts(0.5)
        );
        assert_eq!(instance.cuts(0.6), 1.0);
        assert_eq!(instance.cuts(1.0), 1.0);

        // and the same field reads thicker as the cut comes down, which is
        // the whole point of it being a number rather than a bake
        instance.cut.at = 0.2;
        assert!(
            instance.cuts(0.35) > 0.0,
            "a texel under the old cut did not arrive when the cut came down"
        );
    }

    /// And the shader runs the same formula, since it is the one that counts.
    ///
    /// Written out here rather than compared loosely, because the two copies
    /// drifting is the failure this guards and a near miss is the shape it
    /// takes.
    #[test]
    fn the_cut_is_the_same_formula_in_the_shader() {
        let source = crate::shaders::MESH;

        assert!(
            source.contains("fn cut_alpha(sampled: f32, at: f32, over: f32) -> f32 {"),
            "the shader has no cut_alpha"
        );
        assert!(
            source.contains("return saturate((sampled - at) / max(over, 1e-6));"),
            "the shader's cut is not the formula `cuts` runs"
        );
        assert_eq!(
            source.matches("cut_alpha(").count(),
            4,
            "the cut is written in {} places and not its definition and three uses",
            source.matches("cut_alpha(").count()
        );
    }

    /// Spec 0122: a scene given no ball of air is the scene it was.
    ///
    /// Spec 0140: the air about the eye is named for a frame and forgotten.
    ///
    /// **And it is nothing until a game says so**, which is the same rule
    /// `NOT_AIR` keeps above and for the same reason: every game that has
    /// never heard of spec 0140 is drawn exactly as it was.
    ///
    /// **Two separate facts, not one.** A frame can stand inside the air
    /// with no shell drawn, which is every frame on the ground, and can
    /// draw the shell from outside with no air about the eye, which is
    /// every frame from orbit. Holding both here says the two do not reach
    /// into each other.
    #[test]
    fn the_air_about_the_eye_is_its_own_frame() {
        let mut scene = Scene::new();

        assert_eq!(
            scene.the_air_about_you(),
            None,
            "a scene nobody asked is standing in air"
        );

        scene.air_about_you(Vec3::new(0.5, 0.6, 0.8), 0.0023);

        assert_eq!(
            scene.the_air_about_you(),
            Some((Vec3::new(0.5, 0.6, 0.8), 0.0023))
        );
        assert_eq!(
            scene.ball_of_air(),
            None,
            "standing in air drew a shell nobody asked for"
        );

        // nought is no air, so a game fading it out has one way to say so
        // rather than two
        scene.air_about_you(Vec3::ONE, 0.0);
        assert_eq!(
            scene.the_air_about_you(),
            None,
            "air at nought a metre is still air"
        );

        scene.air_about_you(Vec3::ONE, 0.001);
        scene.reset();

        assert_eq!(
            scene.the_air_about_you(),
            None,
            "the air about the eye outlived its frame"
        );
    }

    /// **The control is the whole of why `NOT_AIR` is nought.** Every
    /// surface in every game carries this field, and a flag that did
    /// anything at all at its default would have moved every picture here
    /// and every one in the games.
    #[test]
    fn a_scene_with_no_air_is_the_scene_it_was() {
        let mut scene = Scene::new();
        scene.push(MeshId(0), &Transform::new());
        scene.push_colored(MeshId(1), &Transform::new(), Vec4::ONE);

        assert_eq!(scene.ball_of_air(), None, "a scene nobody asked has air");

        for ((mesh, _, _, _), run) in scene.instances.iter() {
            for instance in run {
                assert_eq!(
                    instance.air,
                    Instance::NOT_AIR,
                    "mesh {} is drawn as air",
                    mesh.0
                );
            }
        }

        // and one that does ask names its ball and flags only its own
        scene.air(
            MeshId(2),
            TextureId::WHITE,
            &Transform::new(),
            Vec4::ONE,
            Air {
                middle: Vec3::new(0.0, -300.0, 0.0),
                ground: 300.0,
                top: 60.0,
                floor: 0.0,
            },
        );

        assert_eq!(
            scene.ball_of_air(),
            Some((Vec3::new(0.0, -300.0, 0.0), 300.0, 60.0))
        );

        let aired = scene
            .instances
            .iter()
            .filter(|(_, run)| run.iter().any(|one| one.air > 0.0))
            .count();

        assert_eq!(aired, 1, "{} runs are drawn as air and not one", aired);

        // and a shell with a floor carries it one past the flag, so that
        // nought still means no air at all
        scene.air(
            MeshId(3),
            TextureId::WHITE,
            &Transform::new(),
            Vec4::ONE,
            Air {
                middle: Vec3::new(0.0, -300.0, 0.0),
                ground: 300.0,
                top: 60.0,
                floor: 0.25,
            },
        );

        let floors: Vec<f32> = scene
            .instances
            .values()
            .flatten()
            .filter(|one| one.air > 0.0)
            .map(|one| one.air - 1.0)
            .collect();

        assert_eq!(
            floors.len(),
            2,
            "{} shells of air and not two",
            floors.len()
        );
        assert!(
            floors.contains(&0.0) && floors.contains(&0.25),
            "the shells floor at {:?} and not at nought and a quarter",
            floors
        );
    }

    /// Spec 0122: the shader works the column out the same way
    /// `lighting::through_air` does.
    ///
    /// **Two copies that cannot be run against each other.** One is on the
    /// GPU and one is not, the same gap spec 0121's ball has, so what this
    /// can say is that both cut the ray into the same number of pieces,
    /// both find a ball the same way, and both return a cover rather than a
    /// sum of alphas.
    #[test]
    fn the_shader_and_the_ball_of_air_agree() {
        let source = crate::shaders::MESH;

        assert!(
            source.contains(&format!(
                "const AIR_STEPS: i32 = {};",
                crate::lighting::AIR_STEPS
            )),
            "the shader cuts the ray into some other number of pieces than {}",
            crate::lighting::AIR_STEPS
        );
        assert!(
            source.contains("return vec2<f32>(along - reach, along + reach);"),
            "the shader finds a ball some other way than `through_a_ball` does"
        );
        assert!(
            source.contains("1.0 - exp(-deep * tint.a)"),
            "the shader returns something other than a cover"
        );
        // the column is cut at this shell's own floor, which is the half
        // that reads as haze over the planet rather than through it, and
        // is what lets two shells stand round a cloud deck
        assert!(
            source.contains("let land = through_a_ball(way, middle, under);"),
            "the shader does not cut the column at its floor"
        );
        assert!(
            source.contains("let under = ground + clamp(floor, 0.0, 1.0) * top;"),
            "the shader works a shell's floor out some other way"
        );
        // and the shell's own radius comes off the fragment rather than a
        // uniform, so a game may stack as many as it likes
        assert!(
            source.contains("let over = length(on - middle);"),
            "the shader takes a shell's radius from somewhere other than the fragment"
        );
        // one answer, asked by both entry points that draw a surface: the
        // air is a sky mesh in xanadu and need not be in the next game
        assert_eq!(
            source.matches("the_air_here(").count(),
            3,
            "the air is lit in {} places and not its definition and two uses",
            source.matches("the_air_here(").count()
        );
        // and the sun is asked inside the integral, at a sample's own place,
        // with the air's own twilight rather than a wall's edge
        assert!(
            source.contains(
                "let lit = the_world_in_the_way(at, -uniforms.light_direction.xyz, AIR_TWILIGHT);"
            ),
            "the air asks the sun somewhere other than at each sample"
        );
    }

    /// Spec 0121: the shader works the blocking ball out the same way
    /// `lighting::Light::reaches` does.
    ///
    /// **Two copies that cannot be run against each other.** One is on the
    /// GPU and one is not, which is the same gap spec 0012's lighting has
    /// and the reason this file holds the shader's own lines as strings.
    /// What it can say is that both early out the same way, both take the
    /// same two numbers off the ray, and both soften by the same share.
    #[test]
    fn the_shader_and_the_blocking_ball_agree() {
        let source = crate::shaders::MESH;

        assert!(
            source.contains(
                "fn the_world_in_the_way(world_position: vec3<f32>, to_light: vec3<f32>, band: f32)"
            ),
            "the shader has no blocking ball"
        );
        // the two early outs: no ball, and a ball behind the point
        assert!(
            source.contains("if radius <= 0.0 {"),
            "the shader does not let a ball with no size through"
        );
        assert!(
            source.contains("if along <= 0.0 {"),
            "the shader does not let a ball behind the point through"
        );
        assert!(
            source.contains("return clamp((off - (radius - soft)) / (2.0 * soft), 0.0, 1.0);"),
            "the shader's ball is not the formula `reaches` runs"
        );
        // and the same band, said twice because one is WGSL
        assert!(
            source.contains(&format!(
                "const BLOCKED_SOFT: f32 = {};",
                crate::lighting::BLOCKED_SOFT
            )),
            "the shader softens by something other than {}",
            crate::lighting::BLOCKED_SOFT
        );
        // read in three places: the sun's own term on a surface, spec 0122's
        // air, which asks once a sample rather than once for the fragment,
        // and spec 0123's sky, which asks it once in `the_day_reaches_a_sky`
        // and spends the answer on both its sun and its fill, per spec 0135
        assert_eq!(
            source.matches("the_world_in_the_way(").count(),
            4,
            "the ball is read in {} places and not its definition and three uses",
            source.matches("the_world_in_the_way(").count()
        );
    }

    /// Spec 0121: every shader that declares the scene's uniform block
    /// declares the same block.
    ///
    /// **Because adding a field to one of them moved the others' idea of
    /// where everything after it is.** `shadow.wgsl` shares the block and
    /// does not read the ball, so it was left alone, and the whole shadow
    /// pass then read the matrix sixteen bytes early. Seven of xanadu's
    /// blessed pictures changed, including the clock and the readout, which
    /// have nothing to do with the sun: that is what a uniform read off by
    /// one looks like.
    ///
    /// Said here as the field each of them has to carry, because a block
    /// laid out in two files is two lists of one thing.
    #[test]
    fn every_shader_sharing_the_block_declares_it_whole() {
        for (which, source) in [
            ("mesh", crate::shaders::MESH),
            ("shadow", crate::shaders::SHADOW),
        ] {
            let block = source
                .split_once("struct Uniforms {")
                .map(|(_, rest)| rest.split_once("};").map(|(one, _)| one).unwrap_or(rest))
                .unwrap_or_else(|| panic!("{} has no scene uniform", which));

            for field in [
                "view_projection: mat4x4<f32>",
                "camera_position: vec4<f32>",
                "light_direction: vec4<f32>",
                "light_color: vec4<f32>",
                "ambient: vec4<f32>",
                "light_blocked_by: vec4<f32>",
                "air_ball: vec4<f32>",
                "air_top: vec4<f32>",
                "air_near: vec4<f32>",
                "light_view_projection: mat4x4<f32>",
            ] {
                assert!(
                    block.contains(field),
                    "{}'s scene uniform has no {}",
                    which,
                    field
                );
            }

            // and in that order, which is the half a list of names cannot say
            let mut was = 0;

            for field in [
                "camera_position",
                "light_direction",
                "light_color",
                "ambient",
                "light_blocked_by",
                "air_ball",
                "air_top",
                "air_near",
                "light_view_projection",
            ] {
                let at = block.find(field).expect("the field is there");

                assert!(at > was, "{} has {} out of order", which, field);

                was = at;
            }
        }
    }

    /// Spec 0060: the normal matrix the vertex stage builds is the one the
    /// instance used to carry.
    ///
    /// The adjugate of the upper three by three, transposed, which is the
    /// inverse transpose without the division: a normal is normalised
    /// afterwards, so a scale on all of it changes nothing. Written here in
    /// the shader's own order so the two can be compared, and `normals` in
    /// `mesh.wgsl` is the other copy.
    #[test]
    fn a_rebuilt_normal_is_the_normal() {
        let rebuilt = |model: glam::Mat3| {
            glam::Mat3::from_cols(
                model.y_axis.cross(model.z_axis),
                model.z_axis.cross(model.x_axis),
                model.x_axis.cross(model.y_axis),
            )
        };

        for transform in [
            Transform::at(glam::vec3(3.0, -2.0, 7.0)),
            Transform::at(glam::Vec3::ZERO).with_rotation(glam::Quat::from_rotation_y(0.9)),
            Transform::at(glam::Vec3::ZERO).with_scale(glam::vec3(4.0, 1.0, 1.0)),
            Transform::at(glam::vec3(1.0, 2.0, 3.0))
                .with_rotation(glam::Quat::from_euler(glam::EulerRot::YXZ, 0.6, 1.2, 0.3))
                .with_scale(glam::vec3(0.25, 3.0, 1.5)),
        ] {
            let instance = Instance::new(&transform, Vec4::ONE, 8.0);
            let theirs = transform.normal_matrix();
            let mine = rebuilt(instance.basis());

            for normal in [
                glam::Vec3::X,
                glam::Vec3::Y,
                glam::Vec3::Z,
                glam::vec3(1.0, 2.0, -3.0).normalize(),
            ] {
                let was = (theirs * normal).normalize();
                let now = (mine * normal).normalize();

                assert!(
                    was.distance(now) < 1e-5,
                    "a normal came out at {:?} rather than {:?}",
                    now,
                    was
                );
            }
        }
    }

    /// Spec 0020: a cap says what it refused once a frame, not once a lamp.
    ///
    /// The arcade grew a room with a hundred ceiling lamps in it and began
    /// pushing a hundred and thirty three lights against a cap of sixty
    /// four. At one line per refusal that was sixty nine a frame and eight
    /// and a half thousand a second: the formatting was work done every
    /// frame, and the log was unreadable, which is the worse half of it.
    ///
    /// Counted here rather than read out of the log, because capturing `log`
    /// in a test is a dependency and a global. `spoke` stands in for it, and
    /// it has to: a first draft of this watched `said` across two frames and
    /// passed with the change check taken out, because `said` lands on the
    /// same value either way. It was asserting on something it could not
    /// see, which is the fault this file keeps a lookout for.
    ///
    /// **A high-water mark and not a change.** Saying something whenever the
    /// count moved meant a line a frame for a cap you walk in and out of:
    /// one turn on the spot at xanadu's way in bought two hundred lines
    /// in fourteen seconds. It climbs to the worst now and goes quiet, which
    /// is the number anybody reading the log was after.
    ///
    /// Three controls, and all three fail. Count every push in `push_light`
    /// rather than only the refused ones, and the first assertion goes. Take
    /// `self.turned.past(&self.worst)` out of `say_what_was_turned_away` and
    /// the quiet frames start talking. Leave `self.worst` unraised and the
    /// new worst says nothing.
    #[test]
    fn a_cap_says_what_it_turned_away_once_a_frame() {
        let mut scene = Scene::new();

        for n in 0..(MAX_POINT_LIGHTS + 9) {
            scene.push_light(PointLight::new(
                Vec3::new(n as f32, 0.0, 0.0),
                Vec3::ONE,
                1.0,
                1.0,
            ));
        }

        assert_eq!(scene.point_lights().len(), MAX_POINT_LIGHTS);
        assert_eq!(
            scene.turned.lamps, 9,
            "it counted the pushes, not the refusals"
        );

        // the frame ends: the count is said and remembered, and the next
        // frame starts from nothing
        scene.reset();

        assert_eq!(
            scene.said,
            Some(Turned {
                lamps: 9,
                ..Turned::default()
            })
        );
        assert_eq!(scene.turned, Turned::default());
        assert_eq!(scene.spoke, 1, "it should have said so once");

        // the same frame again says nothing new, which is the whole point
        for n in 0..(MAX_POINT_LIGHTS + 9) {
            scene.push_light(PointLight::new(
                Vec3::new(n as f32, 0.0, 0.0),
                Vec3::ONE,
                1.0,
                1.0,
            ));
        }
        scene.reset();

        assert_eq!(scene.spoke, 1, "the same overflow was said twice");

        // and a frame that is over by less says nothing, which is what
        // keeps a cap you walk in and out of from writing a line a frame
        for n in 0..(MAX_POINT_LIGHTS + 2) {
            scene.push_light(PointLight::new(
                Vec3::new(n as f32, 0.0, 0.0),
                Vec3::ONE,
                1.0,
                1.0,
            ));
        }
        scene.reset();

        assert_eq!(
            scene.said,
            Some(Turned {
                lamps: 2,
                ..Turned::default()
            })
        );
        assert_eq!(
            scene.spoke, 1,
            "an overflow smaller than the worst was said"
        );

        // and one that is worse than it has ever been is worth a line
        for n in 0..(MAX_POINT_LIGHTS + 12) {
            scene.push_light(PointLight::new(
                Vec3::new(n as f32, 0.0, 0.0),
                Vec3::ONE,
                1.0,
                1.0,
            ));
        }
        scene.reset();

        assert_eq!(scene.spoke, 2, "a new worst went unsaid");

        // a frame that fits says nothing, and is still remembered, so the
        // fault coming back is news again
        scene.push_light(PointLight::new(Vec3::ZERO, Vec3::ONE, 1.0, 1.0));
        scene.reset();

        assert_eq!(scene.said, Some(Turned::default()));
        assert_eq!(scene.spoke, 2, "an all clear was announced");
        assert!(!Turned::default().any());
    }

    #[test]
    fn resetting_empties_the_scene() {
        let mut scene = Scene::new();
        scene.push(MeshId(0), &Transform::new());
        assert!(!scene.is_empty());

        scene.reset();

        assert!(scene.is_empty());
        assert!(scene.batches(false).is_empty());
    }

    #[test]
    fn only_two_lamps_may_cast() {
        let mut scene = Scene::new();
        for at in 0..5 {
            scene.push_light(lamp(at as f32).casting());
        }

        assert_eq!(scene.point_lights().len(), 5, "a lamp went missing");
        assert_eq!(
            scene.casting_lamps(),
            vec![0, 1],
            "the wrong lamps got the shadows"
        );

        // the three that were refused still light, which is the whole point of
        // refusing the shadow rather than the lamp
        for light in &scene.point_lights()[2..] {
            assert!(!light.casts);
            assert!(light.falloff(1.0) > 0.0, "a refused lamp stopped lighting");
        }
    }

    #[test]
    fn a_lamp_that_does_not_ask_does_not_take_a_slot() {
        let mut scene = Scene::new();
        scene.push_light(lamp(0.0));
        scene.push_light(lamp(1.0).casting());
        scene.push_light(lamp(2.0));
        scene.push_light(lamp(3.0).casting());

        assert_eq!(scene.casting_lamps(), vec![1, 3]);
    }

    /// Spec 0111: the warning names the lamp that lost its shadow and the
    /// ones that took the slots.
    #[test]
    fn a_lamp_that_loses_its_shadow_says_which_ones_took_it() {
        let mut scene = Scene::new();

        for at in [1.0f32, 2.0, 3.0] {
            scene.push_light(lamp(at).casting());
        }

        let said = scene.what_lost_its_cast();

        assert!(
            said.contains(&lamp(3.0).position.to_string()),
            "{} does not name the lamp that lost its shadow",
            said
        );

        for at in [1.0f32, 2.0] {
            assert!(
                said.contains(&lamp(at).position.to_string()),
                "{} does not name the lamp at {} that kept its slot",
                said,
                at
            );
        }

        // and the frame ends, because a lamp named for ever is the same
        // fault as a count that never clears: the next frame's warning
        // would point at the last frame's room.
        scene.reset();

        assert_eq!(scene.lost_its_cast, None);
    }

    #[test]
    fn casting_lamps_are_cleared_with_the_scene() {
        let mut scene = Scene::new();
        scene.push_light(lamp(0.0).casting());
        scene.reset();

        assert!(scene.casting_lamps().is_empty());
        // and the slots are free again, not spent for good
        scene.push_light(lamp(1.0).casting());
        scene.push_light(lamp(2.0).casting());
        assert_eq!(scene.casting_lamps().len(), 2);
    }

    #[test]
    fn a_colour_past_white_glows() {
        let flame = Instance::new(
            &Transform::default(),
            glam::vec4(170.0, 130.0, 60.0, 1.0),
            32.0,
        );
        assert!(flame.glows());

        // one channel over is enough, because one channel over is a glow
        let barely = Instance::new(&Transform::default(), glam::vec4(0.2, 1.01, 0.2, 1.0), 32.0);
        assert!(barely.glows());
    }

    #[test]
    fn an_ordinary_colour_does_not_glow() {
        let wall = Instance::new(
            &Transform::default(),
            glam::vec4(0.92, 0.88, 0.76, 1.0),
            32.0,
        );
        assert!(!wall.glows());

        // white itself is the brightest a surface gets without giving off
        let white = Instance::new(&Transform::default(), glam::vec4(1.0, 1.0, 1.0, 1.0), 32.0);
        assert!(!white.glows());
    }

    #[test]
    fn a_glow_can_be_see_through() {
        let lit_glass = Instance::new(&Transform::default(), glam::vec4(4.0, 4.0, 1.0, 0.5), 32.0);

        assert!(lit_glass.glows());
        assert!(lit_glass.is_translucent());
    }

    /// Spec 0051: the eye moves the world, and nothing else about an instance.
    #[test]
    fn being_handed_over_from_the_eye_moves_only_where_a_thing_stands() {
        let turned = Transform::at(glam::vec3(10.0, 20.0, 30.0))
            .with_rotation(glam::Quat::from_rotation_y(0.7))
            .with_scale(glam::vec3(2.0, 3.0, 4.0));
        let instance = Instance::new(&turned, Vec4::ONE, 8.0);
        let eye = glam::vec3(1.0, 2.0, 3.0);
        let moved = instance.from_the_eye(eye);

        assert_eq!(moved.model[3], [9.0, 18.0, 27.0]);
        // and the three columns that carry the turn and the size are the ones
        // the normal matrix is built from, so they may not drift
        for column in 0..3 {
            assert_eq!(
                moved.model[column], instance.model[column],
                "column {} of a turned, scaled model changed",
                column
            );
        }
        assert_eq!(moved.color, instance.color);
        assert_eq!(moved.shininess, instance.shininess);
    }

    /// Spec 0059: the shader's arithmetic lands a vertex where the CPU's
    /// used to land it.
    ///
    /// The subtraction moved to the vertex stage so that a kept run can be
    /// written once and drawn for as long as it lives, and moving it is only
    /// safe if it is the same subtraction. Measured where it matters, which
    /// is a long way from the origin: the same world matrix, taken off by
    /// `Instance::from_the_eye` and by the formula in `taken_off`, has to
    /// put every vertex in exactly the same place.
    #[test]
    fn taking_the_eye_off_lands_where_it_did() {
        // what the shader does, written the way the shader writes it
        let taken_off = |instance: &Instance, eye: Vec3| {
            let model = instance.matrix();

            glam::Mat4::from_cols(
                model.x_axis,
                model.y_axis,
                model.z_axis,
                (model.w_axis.truncate() - eye).extend(1.0),
            )
        };

        for (at, eye) in [
            (glam::vec3(3.0, 1.0, 2.0), glam::vec3(1.0, 1.6, -2.0)),
            (
                glam::vec3(0.0, 0.0, 33_280.0),
                glam::vec3(0.0, 0.0, 33_279.98),
            ),
            (
                glam::vec3(-29_000.0, 400.0, 12_000.0),
                glam::vec3(-29_001.5, 401.6, 11_998.0),
            ),
        ] {
            let turned = Transform::at(at)
                .with_rotation(glam::Quat::from_rotation_y(0.7))
                .with_scale(glam::vec3(2.0, 3.0, 4.0));
            let instance = Instance::new(&turned, Vec4::ONE, 8.0);
            let theirs = instance.from_the_eye(eye).matrix();
            let mine = taken_off(&instance, eye);

            for corner in [
                glam::vec3(0.0, 0.0, 0.0),
                glam::vec3(0.5, 0.5, 0.5),
                glam::vec3(-0.5, 0.25, -0.5),
            ] {
                assert_eq!(
                    mine * corner.extend(1.0),
                    theirs * corner.extend(1.0),
                    "a vertex of a thing at {:?} landed somewhere else",
                    at
                );
            }
        }
    }

    /// Spec 0051: and this is what it is for. A two centimetre marble thirty
    /// three kilometres from the world origin has a surface when it is handed
    /// over from the eye, and seven places to put one when it is not.
    #[test]
    fn a_marble_at_the_far_wall_keeps_its_surface() {
        const FAR: f32 = 33_280.0;
        let at = glam::vec3(0.0, 0.0, FAR);
        let instance = Instance::new(&Transform::at(at), Vec4::ONE, Instance::DEFAULT_SHININESS);

        // what the vertex stage does: model times vertex, for two hundred
        // vertices across the marble's two centimetres, measured on the axis
        // that carries the distance: that is the one that runs out of digits
        let places = |one: &Instance| {
            let model = one.matrix();
            let mut seen = std::collections::HashSet::new();
            for step in 0..=200 {
                let along = -0.01 + 0.0001 * step as f32;
                let world = model * glam::vec3(0.0, 0.0, along).extend(1.0);
                seen.insert(world.z.to_bits());
            }
            seen.len()
        };

        assert_eq!(
            places(&instance),
            7,
            "f32 at the far wall was expected to be coarse, and was not"
        );
        assert_eq!(
            places(&instance.from_the_eye(at)),
            201,
            "every vertex across the marble should land somewhere of its own"
        );
    }

    /// Spec 0091. A mirror is pushed like a lamp and lasts the frame.
    #[test]
    fn a_mirror_is_there_until_the_frame_is_reset() {
        let mut scene = Scene::new();
        let glass = glam::Vec3::new(2.0, 1.5, 0.0);

        scene.mirror(&[TextureId(7), TextureId(8)], glass, glam::Vec3::NEG_X);

        assert_eq!(scene.mirrors().len(), 1);
        assert_eq!(scene.mirrors()[0].target(), TextureId(7));
        assert_eq!(scene.mirrors()[0].on_plane, glass);

        scene.reset();

        assert!(
            scene.mirrors().is_empty(),
            "a mirror outlived its frame, so a room that stopped pushing one \
             would go on paying for it"
        );
    }

    /// Spec 0091. Two is the cap, because each one is a pass over the whole
    /// scene, and a third is turned away and counted rather than drawn.
    #[test]
    fn a_third_mirror_is_turned_away() {
        let mut scene = Scene::new();

        for which in 0..5 {
            let at = glam::Vec3::X * which as f32;

            scene.mirror(
                &[TextureId(which), TextureId(which + 10)],
                at,
                glam::Vec3::NEG_X,
            );
        }

        assert_eq!(scene.mirrors().len(), MAX_MIRRORS);
        assert_eq!(scene.turned.mirrors, 3, "the ones refused are not counted");
        // and it is the first two that stayed, not the last
        assert_eq!(scene.mirrors()[0].target(), TextureId(0));
        assert_eq!(scene.mirrors()[1].target(), TextureId(1));
    }

    /// Spec 0154. A chain longer than the cap is cut to it, and the levels
    /// refused are counted the way a mirror over its own cap is.
    ///
    /// **Cut rather than refused.** A mirror that will not hang because its
    /// chain is one too long is a wall that goes blank, which is a worse
    /// answer to a frame budget than a recession that stops one copy early.
    #[test]
    fn a_chain_past_the_cap_is_cut_and_counted() {
        let mut scene = Scene::new();
        let chain: Vec<TextureId> = (0..MAX_BOUNCES + 3).map(TextureId).collect();

        scene.mirror(&chain, glam::Vec3::ZERO, glam::Vec3::NEG_X);

        assert_eq!(scene.mirrors().len(), 1, "it is hung, not turned away");
        assert_eq!(scene.mirrors()[0].chain().len(), MAX_BOUNCES);
        assert_eq!(
            scene.mirrors()[0].target(),
            TextureId(0),
            "from the near end"
        );
        assert_eq!(scene.turned.bounces, 3);
    }

    /// Spec 0154. No chain is no mirror, rather than one wearing nothing.
    #[test]
    fn a_mirror_with_no_pictures_is_not_hung() {
        let mut scene = Scene::new();

        scene.mirror(&[], glam::Vec3::ZERO, glam::Vec3::NEG_X);

        assert!(scene.mirrors().is_empty());
        assert_eq!(scene.turned.bounces, 0, "and nothing is reported as cut");
    }

    /// Spec 0091. What the bracket holds goes in a reflection and not on
    /// the screen, which is what lets a mirror show the person looking into
    /// it without the screen showing the inside of their head.
    #[test]
    fn what_is_only_in_reflections_is_not_in_the_frame() {
        let mut scene = Scene::new();

        scene.push(MeshId(0), &Transform::at(glam::Vec3::ZERO));

        scene.only_in_reflections();
        scene.push(MeshId(1), &Transform::at(glam::Vec3::Y));
        scene.push(MeshId(1), &Transform::at(glam::Vec3::Y * 2.0));
        scene.and_everywhere();

        scene.push(MeshId(0), &Transform::at(glam::Vec3::X));

        let on_screen = scene.batches(false);
        let in_glass = scene.batches(true);

        let count = |batches: &[(MeshId, TextureId, TextureId, TextureId, &[Instance])]| -> usize {
            batches.iter().map(|(_, _, _, _, held)| held.len()).sum()
        };

        assert_eq!(count(&on_screen), 2, "the bracket leaked onto the screen");
        assert_eq!(count(&in_glass), 4, "the bracket is missing from the glass");
        assert!(
            !on_screen
                .iter()
                .any(|(mesh, _, _, _, _)| *mesh == MeshId(1)),
            "mesh 1 is on the screen and should only be in reflections"
        );
        assert!(
            in_glass.iter().any(|(mesh, _, _, _, _)| *mesh == MeshId(1)),
            "mesh 1 is not in the reflection it was pushed for"
        );
    }

    /// Spec 0091. A frame that forgets to close the bracket draws its room
    /// into mirrors and nowhere else, which is a frame of black walls. It
    /// costs that frame, and the next one starts level.
    #[test]
    fn a_forgotten_bracket_does_not_outlive_its_frame() {
        let mut scene = Scene::new();

        scene.only_in_reflections();
        scene.push(MeshId(0), &Transform::at(glam::Vec3::ZERO));
        // and no and_everywhere

        assert!(
            scene.batches(false).is_empty(),
            "the forgotten frame should be the one that pays"
        );

        scene.reset();
        scene.push(MeshId(0), &Transform::at(glam::Vec3::ZERO));

        assert_eq!(
            scene.batches(false).len(),
            1,
            "the next frame is still hiding its room, so one forgotten call \
             broke every frame after it"
        );
    }

    /// Spec 0092. Glass is pushed like anything else and lasts the frame.
    #[test]
    fn glass_is_there_until_the_frame_is_reset() {
        let mut scene = Scene::new();

        scene.glass(
            MeshId(3),
            TextureId(9),
            &Transform::at(glam::Vec3::X),
            glam::Vec4::ONE,
        );

        assert_eq!(scene.glass_surfaces().len(), 1);
        assert_eq!(scene.glass_surfaces()[0].target, TextureId(9));
        assert_eq!(scene.glass_surfaces()[0].mesh, MeshId(3));

        scene.reset();

        assert!(
            scene.glass_surfaces().is_empty(),
            "glass outlived its frame"
        );
    }

    /// Spec 0092. The tint multiplies what the glass samples, so it behaves
    /// like every other colour here: white is a mirror and past one glows.
    #[test]
    fn a_glass_tint_is_a_colour_like_any_other() {
        let mut scene = Scene::new();
        let at = Transform::at(glam::Vec3::ZERO);

        scene.glass(MeshId(0), TextureId(1), &at, glam::Vec4::ONE);
        scene.glass(MeshId(0), TextureId(1), &at, glam::vec4(3.2, 3.2, 3.2, 1.0));

        let plain = scene.glass_surfaces()[0].instance;
        let bright = scene.glass_surfaces()[1].instance;

        assert!(!plain.glows(), "a white mirror should not glow on its own");
        assert!(
            bright.glows(),
            "a tint past white should glow, like neon does"
        );
    }

    /// Spec 0159: water handed a mirror keeps the sun's own highlight.
    ///
    /// **Which is the whole of what `water_glass` adds.** A mirror shows a
    /// scene that was lit when it was drawn, so spec 0092's glass asks for
    /// no shininess and is given nought; water is a surface the sun stands
    /// on as well as a thing that gives a picture back, and a water pane
    /// with no shininess is water with the glitter taken off it.
    #[test]
    fn water_given_a_mirror_keeps_its_highlight() {
        let mut scene = Scene::new();
        let at = Transform::at(glam::Vec3::ZERO);

        scene.glass(MeshId(0), TextureId(1), &at, Vec4::ONE);
        scene.water_glass(MeshId(0), TextureId(1), &at, Vec4::ONE, 420.0);

        let [mirror, water] = [0, 1].map(|n| scene.glass_surfaces()[n].instance);

        assert_eq!(mirror.shininess, 0.0, "a mirror asks for no highlight");
        assert_eq!(
            water.shininess, 420.0,
            "the water's own tightness did not reach the pane"
        );
    }

    /// Spec 0159: and is hung the same way every other pane is.
    #[test]
    fn water_glass_hangs_a_pane_like_any_other() {
        let mut scene = Scene::new();
        let at = Transform::at(glam::vec3(1.0, 2.0, 3.0));

        scene.water_glass(MeshId(7), TextureId(9), &at, Vec4::ONE, 420.0);

        let panes = scene.glass_surfaces();

        assert_eq!(panes.len(), 1, "one call, one pane");
        assert_eq!(panes[0].mesh, MeshId(7));
        assert_eq!(panes[0].target, TextureId(9));
    }

    /// Spec 0110: two draws of one mesh with different bump maps are two
    /// batches.
    ///
    /// **Which is the whole reason the bump is in the key.** A bump map is
    /// bound once for a draw call and not per copy, like the texture beside
    /// it, so two surfaces that want different ones cannot share a run. The
    /// cost of getting this wrong is not a wrong pixel in one place, it is
    /// every instance of a batch wearing whichever map happened to be bound
    /// for it.
    #[test]
    fn a_bump_map_keys_a_batch() {
        let mut scene = Scene::new();
        let mesh = MeshId(3);
        let skin = TextureId(4);

        scene.push_bumped(mesh, skin, TextureId(5), &Transform::new(), Vec4::ONE, 32.0);
        scene.push_bumped(mesh, skin, TextureId(6), &Transform::new(), Vec4::ONE, 32.0);
        scene.push_bumped(mesh, skin, TextureId(5), &Transform::new(), Vec4::ONE, 32.0);

        let batches = scene.batches(false);

        assert_eq!(batches.len(), 2, "two bump maps should be two batches");
        assert_eq!(
            batches
                .iter()
                .map(|(_, _, _, _, held)| held.len())
                .sum::<usize>(),
            3,
            "and all three copies should still be drawn"
        );

        // and a push with no bump of its own is a third, because the flat
        // map is a map like any other
        scene.push_textured(mesh, skin, &Transform::new(), Vec4::ONE, 32.0);

        assert_eq!(
            scene.batches(false).len(),
            3,
            "an unbumped push should not land in a bumped batch"
        );
    }

    fn a_cloud() -> Cloud {
        Cloud {
            at: Vec3::ZERO,
            floor: 1000.0,
            ceiling: 1400.0,
            shape: Some(VolumeId(0)),
            across: 4000.0,
            cover: 0.5,
            dense: 0.055,
            drift: Vec3::ZERO,
            reach: 0.0,
            banks: 0.0,
            toward: Vec3::Y,
            sunward: Vec3::Y,
            sunlit: Vec3::ONE,
            ambient: Vec3::splat(0.4),
            rises: crate::renderer::cloud::SHEET_RISES,
            thins: crate::renderer::cloud::SHEET_THINS,
        }
    }

    /// Spec 0157, and spec 0172 for the number. [`MOST_CLOUDS`] are kept
    /// and walked together; the one after that is dropped, because a
    /// frame that quietly grew a pass is worse than one that quietly
    /// lost a cloud.
    ///
    /// **Written off `MOST_CLOUDS` and not off a four.** Spec 0172
    /// raised it to five and this said four in its name, its loop and
    /// its answer.
    #[test]
    fn a_frame_holds_most_clouds_and_no_more() {
        let mut scene = Scene::default();

        for n in 0..MOST_CLOUDS + 2 {
            scene.push_cloud(Cloud {
                ceiling: 1400.0 + n as f32,
                ..a_cloud()
            });
        }

        let held: Vec<f32> = scene.clouds().map(|one| one.ceiling).collect();
        let want: Vec<f32> = (0..MOST_CLOUDS).map(|n| 1400.0 + n as f32).collect();

        assert_eq!(
            held, want,
            "the frame did not keep the first {} and drop the rest",
            MOST_CLOUDS
        );
        // and the cap is a cap, rather than this having asked for
        // fewer than it allows. Spec 0172: xanadu's sky hangs three
        // decks and a body, and the glitter over its bridge is the
        // fifth. In a const block because the answer is known while
        // this compiles, and clippy is right that an assertion which
        // cannot vary at runtime does not belong at runtime.
        const {
            assert!(
                MOST_CLOUDS >= 5,
                "a frame carries fewer than five clouds, and xanadu's sky and its bridge want five"
            )
        };
    }

    /// Spec 0157. A shader binds the textures it was built with, so every
    /// cloud of a frame reads the field the first one named.
    #[test]
    fn a_cloud_reading_another_field_is_not_drawn() {
        let mut scene = Scene::default();

        scene.push_cloud(a_cloud());
        scene.push_cloud(Cloud {
            shape: Some(VolumeId(1)),
            ceiling: 2200.0,
            ..a_cloud()
        });
        scene.push_cloud(Cloud {
            ceiling: 1800.0,
            ..a_cloud()
        });

        let held: Vec<f32> = scene.clouds().map(|one| one.ceiling).collect();

        assert_eq!(
            held,
            vec![1400.0, 1800.0],
            "a cloud reading another field was drawn, or one reading the \
             right field was dropped with it"
        );

        assert_eq!(
            scene.cloud_field(),
            Some(VolumeId(0)),
            "the frame's field is not the one the first cloud named"
        );
    }

    /// Spec 0155. And nothing is drawn for one with no shape to read or
    /// with its shell turned inside out, which is not an error.
    #[test]
    fn a_cloud_without_a_volume_is_not_drawn() {
        let mut scene = Scene::default();

        scene.push_cloud(Cloud {
            shape: None,
            ..a_cloud()
        });

        assert_eq!(scene.clouds().count(), 0, "a cloud with no shape was drawn");

        scene.push_cloud(Cloud {
            floor: 1400.0,
            ceiling: 1000.0,
            ..a_cloud()
        });

        assert_eq!(
            scene.clouds().count(),
            0,
            "a shell with its floor above its ceiling was drawn"
        );

        scene.push_cloud(a_cloud());

        assert_eq!(
            scene.clouds().count(),
            1,
            "a sound cloud was refused, so this proves nothing"
        );
    }
}
