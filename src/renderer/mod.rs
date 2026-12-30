//! wgpu: the device, the pipelines, and everything drawn through them.
//!
//! Two of them do the drawing, one for quads and one for meshes, with shadow
//! passes ahead of both. What a game pushes to be drawn in 3D is `scene`, the
//! depth buffer and its settings are `depth`, and text goes through
//! `render_text`.
//!
//! A game never sees a wgpu type. Anything uploaded comes back as a handle.

pub mod cloud;
pub mod coplanar;
mod culling;
pub mod depth;
pub mod flame;
mod hidden;
pub mod outline;
pub mod render_text;
pub mod scene;

use std::sync::atomic::{AtomicBool, Ordering};

use web_time::Instant;

use crate::camera::Camera;
use crate::collision::Aabb;
use crate::geometry::vertex::*;
use crate::geometry::Geometry;
use crate::lighting::Light;
use crate::mesh::MeshData;
use crate::shadow;

/// How many layers the lamp shadow stack has: six faces for each lamp that may
/// cast. See spec 0022.
const POINT_SHADOW_LAYERS: usize = crate::lighting::MAX_SHADOWING_POINT_LIGHTS * 6;

/// How many different numbers a shadow pass might be told it is for. The sun and
/// the spots need one each; a lamp's faces need one per layer, and there are
/// more of those.
const WHICH_INDEXES: usize = if POINT_SHADOW_LAYERS > crate::lighting::MAX_SPOT_LIGHTS + 1 {
    POINT_SHADOW_LAYERS
} else {
    crate::lighting::MAX_SPOT_LIGHTS + 1
};
use crate::texture::TextureData;
use culling::{Drawn, Seen, FIRST_LAMP, FIRST_SPOT, PICTURE, SUN, VIEWS};
use render_text::*;
use scene::{Instance, MeshId, Mirror, Scene, TextureId};

use std::sync::Arc;

use wgpu::util::DeviceExt;
use wgpu_text::glyph_brush::ab_glyph::FontRef;
use wgpu_text::glyph_brush::{HorizontalAlign, Layout, Section, Text};
use wgpu_text::{BrushBuilder, TextBrush};
use winit::window::Window;

use crate::text::{Face, FONT_BYTES, PLAIN_BYTES};

/// How many fighting pairs a coplanar check writes into the log, biggest
/// first, per spec 0048. The rest are in [`Renderer::fights`] to be outlined.
const SAID: usize = 20;

pub struct Renderer {
    /// Kept so a game can lock or hide the cursor, per spec 0013. The surface
    /// owns the window too, but does not hand it back.
    ///
    /// Nothing when this renderer has no window, which is what a picture
    /// test uses: the same device, the same passes and the same pipelines,
    /// with a texture where the surface would be. Spec 0062.
    window: Option<Arc<Window>>,
    cursor_locked: bool,
    surface: Option<wgpu::Surface<'static>>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    /// What everything is drawn through, which is `config.format` with sRGB
    /// on it. See where it is worked out, in `new`.
    drawn: wgpu::TextureFormat,
    /// Where a picture is drawn and read back through, kept between
    /// frames rather than made per call. Spec 0085.
    picture_into: Option<PictureInto>,
    /// What the last frame's drawing came to. Spec 0056.
    counted: Counted,
    /// And what the GPU said it took, where the device will say. Spec 0056.
    timing: Option<Timing>,
    /// What the last frame's work came to on this side, in seconds, and how
    /// much of that was spent waiting for the display to hand back a surface.
    worked: f32,
    waited: f32,
    /// The three jobs inside that work, told apart. Spec 0161.
    updated: f32,
    described: f32,
    submitted: f32,
    /// And how long it was from the previous frame to this one, uncapped.
    took: f32,
    pipeline: wgpu::RenderPipeline,
    screen_buffer: wgpu::Buffer,
    screen_bind_group: wgpu::BindGroup,
    camera: Camera,
    camera_buffer: wgpu::Buffer,
    /// Bound by the 3D pipeline, which arrives with meshes in spec 0010.
    #[allow(dead_code)]
    camera_bind_group: wgpu::BindGroup,
    /// Every kept run's instances, written when the run was kept and left
    /// where they were put. Spec 0063.
    kept_buffer: wgpu::Buffer,
    /// Where each kept run lies in that buffer, by the run's own name.
    kept_homes: std::collections::HashMap<u64, culling::Home>,
    /// What the kept buffer holds: each run and the version of it that was
    /// written. A run that moved, or a run that came or went, is what makes
    /// this disagree with the scene and the buffer be written again.
    kept_built: Vec<(u64, u64)>,
    /// One entry a kept run, holding the run's middle with the eye taken
    /// off, which the vertex stage adds to every instance of it. Entry
    /// nought adds nothing and is what a run written this frame uses.
    standing_buffer: wgpu::Buffer,
    /// How many kept instances would not fit in a buffer on this device,
    /// and so were not drawn. Spec 0069.
    turned_away: usize,
    /// Whether that has been said. Once, like every other cap here.
    said_what_did_not_fit: bool,
    /// How far apart those entries are, which the device decides: a
    /// dynamic offset has to be a multiple of its alignment, and sixteen
    /// bytes of use costs two hundred and fifty six of room.
    standing_stride: u64,
    /// Kept so that pipeline can be built against the same layout.
    #[allow(dead_code)]
    camera_bind_group_layout: wgpu::BindGroupLayout,
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    text_brush: TextBrush<FontRef<'static>>,
    /// The second brush, for the plain face. Spec 0106.
    ///
    /// `wgpu_text` builds a brush round one font and its own atlas, so two
    /// faces on one screen is two brushes. They are queued and drawn in turn
    /// and the plain one goes last, which is the order the plate wants: a
    /// line of keys over the name of the thing, never under it.
    plain_brush: TextBrush<FontRef<'static>>,
    /// Built here and resized with the surface. The pass that attaches it
    /// arrives with meshes in spec 0010; quads and text never use it.
    depth: depth::DepthTexture,
    /// What the world is drawn into when the device multisamples, and which is
    /// resolved onto the surface at the end of the mesh pass. Spec 0052.
    ///
    /// `None` on a device that will not have it, where the world goes straight
    /// onto the surface as it always did.
    colour: Option<wgpu::TextureView>,
    mesh_pipeline: wgpu::RenderPipeline,
    /// Spec 0086: the same pass with the sun taken out of it, for whatever
    /// the game handed to `Scene::backdrop`.
    sky_pipeline: wgpu::RenderPipeline,
    /// And the same shader on the translucent states, for a cloud deck.
    /// Spec 0099.
    sky_translucent_pipelines: [wgpu::RenderPipeline; 2],
    /// Spec 0141: `fs_main` with the air left off, on the mesh pass's own
    /// states and on each of spec 0018's two see-through ones.
    airless_pipeline: wgpu::RenderPipeline,
    airless_translucent_pipelines: [wgpu::RenderPipeline; 2],
    /// The prepass again for anything whose texture has holes in it, with the
    /// texture bound so the holes can be cut before the depth is written.
    /// Spec 0047.
    cutout_prepass_pipeline: wgpu::RenderPipeline,
    /// Collision boxes drawn over the scene as lines, per spec 0046.
    outline_pipeline: wgpu::RenderPipeline,
    outline_buffer: wgpu::Buffer,
    /// Spec 0153's pass, and the one colour it draws in. The colour is a
    /// buffer rather than a push: it is written on the frames a game asks
    /// for a wireframe and never on the others.
    wireframe_pipeline: wgpu::RenderPipeline,
    ink_buffer: wgpu::Buffer,
    ink_bind_group: wgpu::BindGroup,
    /// Depth for the whole scene, settled before anything is shaded, so the
    /// mesh pass can read it while it tests against it. See spec 0029.
    prepass_pipeline: wgpu::RenderPipeline,
    /// Which textures have something cut out of them, by `TextureId`. Spec
    /// 0047.
    holed: Vec<bool>,
    /// How many times the staging has been handed back, which is the one
    /// way a test can see that it was. See [`Renderer::hand_the_staging_back`].
    staged_back: u64,
    scene_depth_layout: wgpu::BindGroupLayout,
    scene_depth_bind_group: wgpu::BindGroup,
    /// Whether the march happens at all. A cost, and a game with nothing
    /// resting on anything does not need it.
    contact_shadows: bool,
    /// What a wall hides, per spec 0061: what is known, what is being
    /// asked, and the pipeline that asks it.
    hidden: hidden::Hidden,
    asking: Option<hidden::Asking>,
    hidden_pipeline: wgpu::RenderPipeline,
    /// A unit cube, for drawing a run's box with. Added once, with the
    /// renderer's own meshes.
    box_mesh: Option<MeshId>,
    /// How many boxes this frame asked about.
    asked_count: u32,
    /// Which frame this is, so an answer can be known to be stale.
    frame: u64,
    /// Whether a frame asks what is hidden at all. Off, because it costs a
    /// pass and a read and saves nothing in a scene with nothing in front of
    /// anything. Spec 0061.
    occluding: bool,
    /// Whether each pass leaves out what it cannot see. Spec 0057.
    ///
    /// On, because a game should not have to ask not to draw the room behind
    /// it. Off is for measuring what it saves, which is what `load` does
    /// with it: a comparison made in one binary on one machine in one minute
    /// is the only kind this project has found it can trust.
    culling: bool,
    meshes: Vec<GpuMesh>,
    /// **Every mesh's triangles in one pair of buffers.** Spec 0107: a
    /// buffer a mesh is a buffer a shader cannot index, and the tracer has
    /// to be able to. Each mesh keeps where its own range starts and the
    /// passes bind these once and draw from an offset.
    ///
    /// The CPU copies are kept so a mesh can be added without reading the
    /// GPU back, and because growing the buffer means writing the whole of
    /// it again.
    pool_vertices: wgpu::Buffer,
    pool_indices: wgpu::Buffer,
    pooled_vertices: Vec<crate::mesh::Vertex>,
    pooled_indices: Vec<u32>,
    /// **Every mesh's edges in a pool of their own**, per spec 0153, rather
    /// than appended to each mesh's triangles in the one above.
    ///
    /// Appending would be one buffer fewer and it would break the tracer.
    /// A node's leaves name triangle numbers, and a triangle number is
    /// worked out from where its mesh's indices start, so a block of edges
    /// between two meshes' triangles moves every triangle after it by a
    /// count that is not a multiple of three.
    pool_edges: wgpu::Buffer,
    pooled_edges: Vec<u32>,
    /// **Every mesh's hierarchy in one array too**, for the reason the
    /// triangles are: one buffer a shader can index. A leaf names a range
    /// of `pooled_tris`, and those are triangle numbers into
    /// `pooled_indices`.
    pool_nodes: wgpu::Buffer,
    pool_tris: wgpu::Buffer,
    pooled_nodes: Vec<crate::bvh::Node>,
    pooled_tris: Vec<u32>,
    /// And the top level, which is this frame's instances. Spec 0107:
    /// rebuilt rather than refitted, with a refit left for the day a
    /// measurement asks for it. `upload_top` holds the numbers.
    top_nodes: wgpu::Buffer,
    top_placed: wgpu::Buffer,
    /// The tree itself, whose leaves name a range of `placed` rather than of
    /// an order of their own: the top level is built fresh, so the instances
    /// are written in the order the tree wants and the indirection the
    /// bottom level needs is not paid for twice.
    topped: Vec<crate::bvh::Node>,
    placed: Vec<scene::Placed>,
    /// And the same instances in the order they were gathered, which is the
    /// one thing that says whether anything moved.
    gathered: Vec<scene::Placed>,
    /// How many times the top level has been built, which is what
    /// `it_refits_only_what_moved` reads. A frame where nothing moved does
    /// not add to it.
    tops_built: u64,
    /// Whether a coplanar check is owed, and what the last one found. A game
    /// asks for one on a key press and reads the answer back the frame after.
    /// See spec 0048.
    asked_fights: bool,
    fights: coplanar::Fights,
    /// The body to fill out from the camera with, if the game said. See spec
    /// 0049.
    body: Option<crate::reach::Body>,
    /// The ones of those whose pixels the renderer draws rather than a game
    /// uploading them, by the index their `TextureId` holds. Spec 0090.
    targets: std::collections::HashMap<usize, Target>,
    textures: Vec<wgpu::BindGroup>,
    /// The texture behind each of those, kept so it can be written again.
    /// Spec 0074: the bind group alone cannot be reached through, so a
    /// picture that changed had to become a second texture that nothing
    /// ever freed.
    images: Vec<wgpu::Texture>,
    /// the fields of air clouds are read out of, per spec 0155
    volumes: Vec<wgpu::TextureView>,
    /// and how they are read: repeating on all three axes, so a field that
    /// tiles covers a sky
    volume_sampler: wgpu::Sampler,
    cloud_layout: wgpu::BindGroupLayout,
    cloud_pipeline: wgpu::RenderPipeline,
    cloud_buffer: wgpu::Buffer,
    /// Spec 0164: the picture the march runs into, a fraction of the frame,
    /// and the pass that lays it back over the frame afterwards.
    cloud_small: wgpu::TextureView,
    laid_layout: wgpu::BindGroupLayout,
    laid_pipeline: wgpu::RenderPipeline,
    /// what a tracer is handed when the scene has no cloud: one pixel of
    /// nothing, so the binding is always filled
    blank_volume: wgpu::TextureView,
    /// which field the trace group was last made with, so a frame that
    /// changed it knows to make the group again
    traced_field: Option<usize>,
    /// One bind group per set of them, built the first frame that asks and
    /// kept: in practice a scene has one or two surfaces wearing a bump or
    /// a mask, and a map of sets is what stops a draw call rebuilding a
    /// bind group. The texture, its bump, its mask, per spec 0132.
    bumped: std::collections::HashMap<(usize, usize, usize), wgpu::BindGroup>,
    /// The flat bump every other draw binds, made before the first upload
    /// because a bind group cannot wait for `TextureId::FLAT` to exist.
    ///
    /// The view and not the texture: a `TextureView` holds its own, so a
    /// field for the texture beside it is a field nothing ever reads.
    flat_view: wgpu::TextureView,
    /// And the plain white one a draw with no mask binds, since spec 0134
    /// made the mask tint as well as cut. Not [`Self::flat_view`], which is
    /// a normal and is lilac.
    plain_view: wgpu::TextureView,
    shadow_pipeline: wgpu::RenderPipeline,
    /// A second one for a lamp's six faces: it has a fragment stage, because
    /// what goes in those maps is distance rather than depth. See spec 0022.
    point_shadow_pipeline: wgpu::RenderPipeline,
    /// One per shadow pass, holding which light that pass is for.
    which_bind_groups: Vec<wgpu::BindGroup>,
    /// The far side of translucent geometry, then the near side.
    translucent_pipelines: [wgpu::RenderPipeline; 2],
    /// Glass, per spec 0092: the mesh pipeline with a fragment stage that
    /// samples its texture where the fragment is rather than where the mesh
    /// says. One cull mode, because glass is a flat panel seen from the
    /// front and a mirror you can walk behind is not a thing this builds.
    glass_pipeline: wgpu::RenderPipeline,
    /// And the one a pane of water wears, per spec 0159.
    water_glass_pipeline: wgpu::RenderPipeline,
    /// Where the glass surfaces of one frame stand, written per frame the
    /// way the outlines' buffer is.
    glass_buffer: wgpu::Buffer,
    /// Spec 0098: a surface that traces the scene rather than sampling a
    /// picture of it. Its own pipeline, its own bind group, and a storage
    /// buffer of boxes that every such surface in a frame shares.
    lens_pipeline: wgpu::RenderPipeline,
    lens_buffer: wgpu::Buffer,
    /// Spec 0166's fire: the pass, what this frame's fires are, and the
    /// colours they are drawn out of, which are worked out once.
    flame_pipeline: wgpu::RenderPipeline,
    flame_buffer: wgpu::Buffer,
    fire_bind_group: wgpu::BindGroup,
    seen_buffer: wgpu::Buffer,
    trace_bind_group: wgpu::BindGroup,
    /// Kept so the group above can be made again, which spec 0107 needs
    /// whenever a pool grows out of the buffer the group names.
    trace_layout: wgpu::BindGroupLayout,
    trace_stale: bool,
    /// Whether the frame before this one put a wireframe up, per spec 0170.
    ///
    /// A game updates its meshes before it builds the frame, so this is the
    /// only answer there is at the time one is handed over. It is the right
    /// one on every frame but the first after the key is pressed, and that
    /// one is covered by tracing what is stale before the pass draws.
    tracing: bool,
    /// What the mesh pool has cost, per spec 0149.
    pooling: Pooling,
    /// Spec 0075: the same pair, shaded as water.
    water_pipelines: [wgpu::RenderPipeline; 2],
    shadow_view: wgpu::TextureView,
    /// One view per layer of the spot shadow stack, to render into. See spec
    /// 0021.
    spot_shadow_layers: Vec<wgpu::TextureView>,
    /// One view per layer of the lamp shadow stack, six to a casting lamp. See
    /// spec 0022.
    point_shadow_layers: Vec<wgpu::TextureView>,
    /// The matrix and the lamp for each of those layers, rewritten every frame
    /// because lamps move.
    point_faces_buffer: wgpu::Buffer,
    point_faces_bind_group: wgpu::BindGroup,
    shadow_bind_group: wgpu::BindGroup,
    /// What the light's view covers. A game sets it to fit its world.
    scene_bounds: Aabb,
    texture_bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// Grown as needed, like the quad buffers.
    instance_buffer: wgpu::Buffer,
}

/// A mesh living on the GPU. Built once, drawn many times.
/// Where a mesh's triangles and its own hierarchy landed in the pools.
#[derive(Clone, Copy, Debug, Default)]
struct Put {
    first_vertex: u32,
    first_index: u32,
    first_edge: u32,
    edge_count: u32,
    first_node: u32,
    node_count: u32,
    first_tri: u32,
}

/// Where the first byte that changed lies in each of the four pools, so an
/// upload writes the tail rather than the building.
///
/// Default is nought in all four, which is everything: a first load has
/// nothing before it to keep.
#[derive(Clone, Copy, Debug, Default)]
struct Pooled {
    vertices: usize,
    indices: usize,
    edges: usize,
    nodes: usize,
    tris: usize,
}

/// What the mesh pool has cost since the renderer was made, for a test to
/// hold and a game to read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pooling {
    /// How many times one of the four buffers had to be made again, which
    /// drops the one before it and is the dear half of a growth.
    pub made: u64,
    /// How many bytes of pool have been handed to the queue, which is the
    /// other half: staging that comes back only when something is
    /// submitted.
    pub written: u64,
}

/// The layer a shell of sky sits in, per spec 0099: over everything the
/// world has in it.
///
/// **Four, because four is the deepest stack anything had asked for.**
/// xanadu's baths are water, then the crust of foam over it, then the
/// bubbles standing on the crust, then the steam coming off it, which is
/// nought to three, and a cloud deck is over the lot.
pub const OVER_THE_WORLD: u8 = 4;

/// Over a shell, for a thing that stands on one, per spec 0146.
///
/// **Five, because a cloud is two meshes and one of them is on top of the
/// other.** [`add_shell_mesh`] puts everything it makes at
/// [`OVER_THE_WORLD`], which is right for a cloud deck's painted sphere
/// and leaves the lumps that stand on that sphere in the same layer as
/// it. Inside a layer the order is mesh order, so which of the two wins
/// is which was handed over first, and in xanadu the sphere is made
/// seventeen lines after the lumps. Measured on the garden frame under
/// an overcast sky: where paint and lumps disagreed, the paint was on
/// top of 82.9% of them, and lifting the paint half a kilometre above
/// every lump did not change it, because none of this was ever about
/// where the two were. Jake: *the clouds are hidden*.
///
/// It is the same shape as the fault this layering was written for, where
/// the baths' water painted over the foam above it because the water's
/// mesh was made later in the same function.
pub const OVER_THE_SKY: u8 = 5;

/// The highest layer a see-through mesh can be drawn in, per spec 0146.
///
/// **Six, because something stands over the sky's own decks.** This was
/// [`OVER_THE_WORLD`] and said in the same breath as it until 2026-12-20,
/// when xanadu's Bifröst climbed past them: the bridge reaches 2,600
/// metres and the highest of that world's cloud decks hangs at a
/// thousand, so a rail a metre from the eye had cloud painted over it.
/// Jake: *clouds appear over it*. Over the world is the right answer for
/// everything that is in the world and the wrong one for a thing that
/// leaves it.
///
/// Raise it again when something wants an eighth rung: what that costs is
/// one more walk of a frame's batch list, and `draw_over` holds anything
/// above it at the top rather than dropping it out of the picture.
pub const OVER_ALL: u8 = 6;

struct GpuMesh {
    /// Spec 0075: drawn by the water pipelines rather than the ordinary ones.
    water: bool,
    /// Spec 0160: how steep this water's painted ripples are, and what its
    /// own clock reads, which the renderer writes into every instance of
    /// it. Nought for everything that is not water.
    chop: [f32; 2],
    /// Spec 0086: drawn by the sky pipeline, which is the ordinary one with
    /// the sun taken out.
    ///
    /// Said at the push and not at the upload, which is the one way this
    /// differs from `water`: a game says a mesh is water when it hands the
    /// vertices over, and says a mesh is the sky by handing it to
    /// `Scene::backdrop`. Asking for it twice would be a second account of
    /// one thing.
    sky: bool,
    /// How late this one is drawn among the see-through things: nought is
    /// among the world's own, and higher is over them. Spec 0146.
    ///
    /// **Because nothing else orders two see-through meshes.** Spec 0018's
    /// far-then-near is the two sides of one mesh, and a batch's place in
    /// the list is its mesh's id, which is the order the meshes happened to
    /// be made in. Two sheets a centimetre apart are drawn in whichever
    /// order that was.
    ///
    /// Spec 0099's shell was the first answer to this and is this field at
    /// [`OVER_ALL`], a cloud deck being over everything in a world.
    over: u8,
    /// Spec 0141: drawn by the airless pipelines, which are the ordinary
    /// ones with spec 0140's air left off the end.
    airless: bool,
    /// Where this mesh's own vertices start in the pool, and where its
    /// indices do. Spec 0107.
    first_vertex: u32,
    first_index: u32,
    index_count: u32,
    /// Where its edges start in their own pool, and how many indices they
    /// are: twice the number of lines. Spec 0153.
    first_edge: u32,
    edge_count: u32,
    /// And how many vertices it holds, which `update_mesh` needs to know
    /// whether a new one still fits the range.
    vertex_count: u32,
    /// Where this mesh's own hierarchy starts in the node pool, and where
    /// the triangle order its leaves name starts in the order pool. Spec
    /// 0107's bottom level, built once when the mesh is.
    first_node: u32,
    node_count: u32,
    first_tri: u32,
    /// The box the mesh fits inside, kept so the coplanar check has something
    /// to measure without reading the vertices back off the GPU. See spec
    /// 0048.
    bounds: crate::collision::Aabb,
    /// Whether that box is a statement about this mesh's faces or only about
    /// how much room it takes up. See `MeshData::is_box`.
    boxy: bool,
    /// Whether the edges in its range are the edges of the triangles it
    /// holds now, per spec 0170. False everywhere until a mesh is rebuilt
    /// with no wireframe up, which is when the trace is left undone.
    edges_stale: bool,
}

/// What asking the surface for a frame came back with, as what to do about it.
///
/// Out of `render` so the rule can be checked without a window. Whether an
/// answer draws, reconfigures or is worth a line in the log is arithmetic, and
/// the one that matters is that every answer which does not draw still hands
/// its staging back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Asked {
    /// Whether there is a frame to draw into.
    pub draws: bool,
    /// Whether the surface wants setting up again.
    pub reconfigure: bool,
    /// Whether this is worth a line in the log.
    pub complain: bool,
}

impl Asked {
    pub(crate) fn at(got: &wgpu::CurrentSurfaceTexture) -> Self {
        match got {
            wgpu::CurrentSurfaceTexture::Success(_) => Self {
                draws: true,
                reconfigure: false,
                complain: false,
            },
            wgpu::CurrentSurfaceTexture::Suboptimal(_) => Self {
                draws: true,
                reconfigure: true,
                complain: false,
            },
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => Self {
                draws: false,
                reconfigure: true,
                complain: false,
            },
            // Not faults, and not worth a line each at a thousand frames a
            // second. A window behind another window is occluded and a machine
            // under load times out, and both of them come back on their own.
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => Self {
                draws: false,
                reconfigure: false,
                complain: false,
            },
            _ => Self {
                draws: false,
                reconfigure: false,
                complain: true,
            },
        }
    }

    /// Whether this frame has to hand its staging back before it gives up.
    ///
    /// Every answer that does not draw. `write_buffer` stages into memory that
    /// only comes back on a submit, so a frame that uploads and then returns
    /// keeps what it uploaded until the process ends.
    pub(crate) fn must_flush(&self) -> bool {
        !self.draws
    }
}

/// How every texture this engine binds is read: linear and repeating, with
/// mips, per spec 0011, and sixteen samples a texel, per spec 0116.
///
/// **Sixteen because that is the cap.** wgpu applies
/// `anisotropy_clamp.min(16)` and a device that cannot filter
/// anisotropically at all has the clamp brought back to 1 for it, so there
/// is no capability to ask about here. Spec 0052's eight samples are the
/// other kind and have to ask: that one fails validation rather than
/// quietly giving less.
///
/// **One sampler, and every filter on it linear.** A clamp over one with
/// any filter at `Nearest` is a sampler wgpu refuses, which is the one way
/// this comes apart and is what `tests::sampling_more_than_once_wants_every
/// _filter_linear` holds.
///
/// Written out here rather than inline at the one place it is used, because
/// a descriptor built inside `made` needs a device to look at and this
/// needs none.
pub fn sampling() -> wgpu::SamplerDescriptor<'static> {
    wgpu::SamplerDescriptor {
        label: Some("Texture Sampler"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        address_mode_w: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        anisotropy_clamp: 16,
        ..Default::default()
    }
}

impl Renderer {
    /// How wide the thing being drawn into is, in pixels of it.
    ///
    /// The surface's own count, which on a 2x display is twice the points
    /// across the window measures. Right for anything sized to the
    /// framebuffer: a depth texture, the text atlas's view, a viewport. For
    /// laying anything out, see [`Renderer::in_points`]. Spec 0142.
    pub fn width(&self) -> f32 {
        self.config.width as f32
    }

    /// How tall it is, in pixels of it. See [`Renderer::width`].
    pub fn height(&self) -> f32 {
        self.config.height as f32
    }

    /// How many pixels of the surface one point covers, per spec 0142.
    ///
    /// The window's, which on a Mac's built-in display is 2 and on an
    /// ordinary monitor is 1. Fractional on a Windows machine set to 150%,
    /// and whatever `devicePixelRatio` says in a browser.
    ///
    /// **One, when there is no window.** A renderer drawing into a texture
    /// is the picture tests, and a picture is its own pixels: nothing about
    /// somebody's monitor should move a blessed frame. Spec 0062's
    /// `offscreen` passes no window, so this is the one place that answer
    /// is decided.
    ///
    /// Asked of the window each time rather than kept, so a window dragged
    /// from the laptop's screen to a monitor needs nothing remembered.
    pub fn scale_factor(&self) -> f32 {
        scale_of(self.window.as_deref())
    }

    /// How big the thing being drawn into is in points, which is the unit a
    /// game places text and quads in. Spec 0142.
    ///
    /// This is what `initialize` and `resized` are handed, and what the quad
    /// shader divides a position by. The one place the division is written,
    /// because seven callers wanted it.
    pub fn in_points(&self) -> (f32, f32) {
        in_points_of(self.width(), self.height(), self.scale_factor())
    }

    pub async fn new(
        window: Arc<Window>,
        instance_desc: wgpu::InstanceDescriptor,
        presenting: Presenting,
        timing: bool,
    ) -> Self {
        let size = window.inner_size();
        let instance = wgpu::Instance::new(instance_desc);
        let surface = instance.create_surface(window.clone()).unwrap();
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .unwrap();

        Self::made(
            adapter,
            Some(surface),
            Some(window),
            size,
            presenting,
            timing,
        )
        .await
    }

    /// A renderer with no window, drawing into a texture. Spec 0062.
    ///
    /// **The same engine, not a copy of it.** Every pipeline, every pass and
    /// every uniform is the one a game gets; what differs is that there is
    /// no surface to present to, so a frame is read back instead. That is
    /// what makes a picture drawn here worth comparing against one a game
    /// drew.
    ///
    /// Nothing at all on a machine with no adapter, which is what a plain
    /// container is: a picture test skips there rather than failing.
    pub async fn offscreen(width: u32, height: u32) -> Option<Self> {
        // **And nothing when a run has asked for no pictures.** Spec 0156.
        // It is here rather than beside the comparison because a third of
        // this project's GPU tests never reach the comparison: they build a
        // renderer, draw, and read the pixels themselves. Every one of them
        // already has the no-adapter arm, so the lever that is read here is
        // answered by code they all have and none of them had to be
        // touched. `PICTURES_REQUIRED` still refuses it, in `picture`.
        if std::env::var("SKIP_PICTURES").is_ok() {
            eprintln!("SKIP_PICTURES is set, so no renderer was made");

            return None;
        }

        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());

        // **Asked for once.** This used to ask here only to learn whether
        // there was an adapter at all, drop the answer, and leave `made` to
        // ask again and keep that one. Two enumerations for one renderer,
        // and the first told nobody anything the second did not.
        //
        // **Not a speed-up, and it was put in as one.** Enumerating the
        // adapters takes a lock Metal holds across the whole process, which
        // is where thirteen test threads were stuck for thirty-one minutes
        // on 2026-11-19, so halving the enumerations looked like the fix.
        // Measured warm it is worth nothing at all: 26.4s against 26.6s over
        // the engine's twenty-six picture tests. The minutes were a build
        // directory holding 2.78 million stale object files, and with it
        // cleaned those tests take 1.11s however many times this asks. See
        // spec 0062. Kept because one call is simpler than two, not because
        // it is faster.
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions::default())
            .await
            .ok()?;

        Some(
            Self::made(
                adapter,
                None,
                None,
                winit::dpi::PhysicalSize::new(width.max(1), height.max(1)),
                Presenting::AsFastAsItWill,
                // and it times its frames, so that the one thing in this
                // engine that can only be checked against a real device
                // has a test. Spec 0065.
                true,
            )
            .await,
        )
    }

    /// **Handed the adapter rather than finding one.** Both ways in know
    /// already whether there is a device to draw on: a window's renderer
    /// wants one that suits its surface, and an offscreen one skips its test
    /// when there is none. Asking a second time here answered neither
    /// question and cost a full enumeration, which is the expensive part.
    async fn made(
        adapter: wgpu::Adapter,
        surface: Option<wgpu::Surface<'static>>,
        window: Option<Arc<Window>>,
        size: winit::dpi::PhysicalSize<u32>,
        presenting: Presenting,
        timing: bool,
    ) -> Self {
        // Spec 0052: a device holds every format to what the WebGPU
        // specification guarantees unless it is asked for the rest, and eight
        // samples on a depth format is past the guarantee. The adapter saying
        // the hardware has eight is not the device agreeing to use it.
        let beyond_the_spec = adapter
            .features()
            .contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES);
        // Spec 0056: and the GPU's own clock, for the one game that measures.
        // Asked for only when it is wanted, so no other game pays two
        // timestamps and a buffer read a frame for a number it never shows.
        let clocked = timing && adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY);

        if timing && !clocked {
            log::warn!("this device will not time a frame, so only the wall clock is measured");
        }

        let wanted = if beyond_the_spec {
            wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES
        } else {
            wgpu::Features::empty()
        } | if clocked {
            wgpu::Features::TIMESTAMP_QUERY
        } else {
            wgpu::Features::empty()
        };

        // **The room the adapter has rather than the room the default asks
        // for.** `Limits::default()` holds a buffer to 256 MB, which at a
        // hundred and twenty bytes an instance is two million of them, and
        // this engine never asked for anything else: on the machine this was
        // written on the adapter gives four gigabytes, which is thirty five
        // million. Asked for and not assumed, with the default as the way
        // back, because a browser may well say no and that is the one place
        // this cannot be worked around. Spec 0060.
        let (device, queue) = match adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("Device"),
                required_features: wanted,
                required_limits: adapter.limits(),
                ..Default::default()
            })
            .await
        {
            Ok(both) => both,
            Err(why) => {
                log::warn!(
                    "this device would not give the adapter's own limits ({}), so the frame has \
                     the default room in it",
                    why
                );

                adapter
                    .request_device(&wgpu::DeviceDescriptor {
                        label: Some("Device"),
                        required_features: wanted,
                        ..Default::default()
                    })
                    .await
                    .unwrap()
            }
        };

        log::info!(
            "a buffer may hold {} instances",
            device.limits().max_buffer_size / Instance::SIZE
        );
        let timing = clocked.then(|| Timing::new(&device, &queue));

        // a surface says what it can do; a texture is told. The formats a
        // window offers are the ones a picture test asks for by hand, so
        // both go through `formats` and come out drawing the same way.
        let offered = match &surface {
            Some(surface) => surface.get_capabilities(&adapter).formats,
            None => vec![wgpu::TextureFormat::Rgba8Unorm],
        };
        let (format, drawn) = formats(&offered);
        let present_mode = match &surface {
            Some(surface) => presenting.out_of(&surface.get_capabilities(&adapter).present_modes),
            None => wgpu::PresentMode::Fifo,
        };

        if presenting != Presenting::WaitForTheDisplay {
            log::info!("presenting {:?}, asked for {:?}", present_mode, presenting);
        }

        let config = match &surface {
            Some(surface) => wgpu::SurfaceConfiguration {
                format,
                present_mode,
                view_formats: if drawn == format {
                    Vec::new()
                } else {
                    vec![drawn]
                },
                ..surface
                    .get_default_config(&adapter, size.width.max(1), size.height.max(1))
                    .unwrap()
            },
            None => wgpu::SurfaceConfiguration {
                color_space: wgpu::SurfaceColorSpace::Srgb,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format,
                width: size.width.max(1),
                height: size.height.max(1),
                present_mode,
                desired_maximum_frame_latency: 2,
                alpha_mode: wgpu::CompositeAlphaMode::Opaque,
                view_formats: if drawn == format {
                    Vec::new()
                } else {
                    vec![drawn]
                },
            },
        };

        if let Some(surface) = &surface {
            surface.configure(&device, &config);
        }

        // Not through `Renderer::scale_factor`, because `self` is not built
        // yet. Spec 0142.
        let scale = scale_of(window.as_deref());

        let screen_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Screen Uniform"),
            contents: bytemuck::cast_slice(&screen_size(&config, scale)),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let screen_bind_group_layout =
            uniform_bind_group_layout(&device, "Screen", wgpu::ShaderStages::VERTEX);
        let screen_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Screen Bind Group"),
            layout: &screen_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: screen_buffer.as_entire_binding(),
            }],
        });

        let mut camera = Camera::new();
        let (across, down) = in_points_of(config.width as f32, config.height as f32, scale);
        camera.set_viewport(across, down);
        let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Scene Uniform"),
            contents: bytemuck::cast_slice(&[SceneUniform::new(
                &camera,
                &Light::new(),
                &[],
                &[],
                &shadow::default_bounds(),
                true,
                TheAir::default(),
            )]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        // the scene's own uniform, and beside it the one entry of the
        // standing table this draw is for. Spec 0063: the second is read at
        // a dynamic offset, which is the one way a value can differ from
        // draw to draw without being in the instance itself.
        let camera_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Scene Bind Group Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: true,
                            min_binding_size: wgpu::BufferSize::new(STANDING),
                        },
                        count: None,
                    },
                ],
            });
        let standing_stride = device
            .limits()
            .min_uniform_buffer_offset_alignment
            .max(STANDING as u32) as u64;
        let standing_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Standing"),
            size: standing_stride,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let camera_bind_group = standing_bind_group(
            &device,
            &camera_bind_group_layout,
            &camera_buffer,
            &standing_buffer,
        );
        let kept_buffer = create_buffer(&device, 0, wgpu::BufferUsages::VERTEX);

        let vertex_buffer = create_buffer(&device, 0, wgpu::BufferUsages::VERTEX);
        // spec 0107's pool: one pair of buffers for every mesh in the game,
        // and the two levels of the structure over them.
        //
        // **Made with room for one of whatever they hold and not with
        // nought.** The others here start empty and grow, and these cannot:
        // a storage binding of size nought is a validation error, so an
        // empty pool would mean no bind group at all until a game pushed
        // its first mesh. A runtime-sized array over one item's worth
        // reads its own length as nought, which is what the tracer checks
        // before it walks anything.
        let pool_vertices = create_buffer(&device, Vertex::SIZE, POOL_VERTICES);
        let pool_indices = create_buffer(&device, 4, POOL_INDICES);
        let pool_edges = create_buffer(&device, 4, POOL_INDICES);
        let pool_nodes = create_buffer(&device, crate::bvh::Node::SIZE as u64, STORAGE);
        let pool_tris = create_buffer(&device, 4, STORAGE);
        let top_nodes = create_buffer(&device, crate::bvh::Node::SIZE as u64, STORAGE);
        let top_placed = create_buffer(&device, scene::Placed::SIZE, STORAGE);
        let index_buffer = create_buffer(&device, 0, wgpu::BufferUsages::INDEX);

        let text_brush = BrushBuilder::using_font_bytes(FONT_BYTES).unwrap().build(
            &device,
            config.width,
            config.height,
            drawn,
        );
        let plain_brush = BrushBuilder::using_font_bytes(PLAIN_BYTES).unwrap().build(
            &device,
            config.width,
            config.height,
            drawn,
        );

        // How many samples a pixel is worked out from, asked of the device
        // rather than assumed. Spec 0052: four is what everything this has run
        // on supports, and a device that will not have it gets one and a
        // staircase, which is what every device got before.
        //
        // Both formats have to agree, because they are attached to one pass.
        let samples = {
            let got = depth::samples(
                adapter.get_texture_format_features(drawn).flags,
                adapter.get_texture_format_features(depth::FORMAT).flags,
                beyond_the_spec,
            );

            if got <= 1 {
                log::warn!("this device will not multisample, so edges are drawn hard");
            } else {
                log::info!("drawing with {} samples a pixel", got);
            }

            // and how big a surface, which is the other thing worth knowing
            // from a machine somebody else is sitting at. A window has a size
            // because something gave it one; a canvas has whatever winit was
            // told, and a surface one pixel across is a canvas of one flat
            // colour stretched over however wide the page lays it out.
            log::info!("drawing {} by {}", config.width, config.height);

            got
        };
        let depth = depth::DepthTexture::new(&device, config.width, config.height, samples);
        let colour = multisampled(&device, config.width, config.height, drawn, samples);
        // **The flat bump, made here and not looked up by id.** Spec 0110
        // binds a bump map on every draw, so a texture's own bind group needs
        // one the moment it is built, including the first two this renderer
        // uploads to itself. `TextureId::FLAT` does not exist until those
        // uploads happen and a bind group cannot wait for it.
        let flat_bump = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Flat Bump"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: crate::texture::FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[crate::texture::DATA],
        });

        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &flat_bump,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[128, 128, 255, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );

        let flat_view = flat_bump.create_view(&wgpu::TextureViewDescriptor {
            format: Some(crate::texture::DATA),
            ..Default::default()
        });

        // **And a plain one for the mask, which is not the same picture.**
        // The two shared `flat_view` while the mask was read for its alpha
        // alone: opaque is opaque and the rgb went nowhere. The mask tints
        // now, so what a draw that asked for no mask reads has to be white,
        // and a flat bump is 128, 128, 255, which is a lilac wash over
        // every surface in every game on this engine.
        let plain_mask = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Plain Mask"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: crate::texture::FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[crate::texture::DATA],
        });

        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &plain_mask,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255, 255, 255, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );

        let plain_view = plain_mask.create_view(&wgpu::TextureViewDescriptor {
            format: Some(crate::texture::DATA),
            ..Default::default()
        });

        let texture_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Texture Bind Group Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    // the bump map, per spec 0110, on the same sampler. Bound
                    // for every draw whether or not anything asked for one,
                    // because a layout is a promise and a draw that left it
                    // empty would be a different pipeline.
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // and the mask that cuts it, per spec 0132, bound for
                    // every draw for the reason above it. The flat one is
                    // opaque, so a draw that asked for no mask is cut by its
                    // own alpha exactly as it was before this existed.
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            });
        // **After the texture layout and not before it**, because an
        // overlay quad wears an image now and binds it in the same group,
        // with the same layout, that the mesh pass does. Spec 0024.
        let pipeline = create_render_pipeline(
            &device,
            drawn,
            &screen_bind_group_layout,
            &texture_bind_group_layout,
        );

        let sampler = device.create_sampler(&sampling());
        let shadow_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Shadow Map"),
            size: wgpu::Extent3d {
                width: shadow::MAP_SIZE,
                height: shadow::MAP_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: shadow::FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_texture.create_view(&wgpu::TextureViewDescriptor::default());

        // one layer per spot, per spec 0021. A separate texture from the sun's
        // because it is a different size and a different kind of projection.
        let spot_shadow_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Spot Shadow Maps"),
            size: wgpu::Extent3d {
                width: shadow::SPOT_MAP_SIZE,
                height: shadow::SPOT_MAP_SIZE,
                depth_or_array_layers: crate::lighting::MAX_SPOT_LIGHTS as u32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: shadow::FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        // the whole stack for sampling, and one view per layer to render into
        let spot_shadow_view = spot_shadow_texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let spot_shadow_layers: Vec<wgpu::TextureView> = (0..crate::lighting::MAX_SPOT_LIGHTS)
            .map(|layer| {
                spot_shadow_texture.create_view(&wgpu::TextureViewDescriptor {
                    label: Some("Spot Shadow Layer"),
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_array_layer: layer as u32,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        // six layers per casting lamp, per spec 0022. Smaller again than the
        // spots': six of these is a lot of map for one light.
        let point_shadow_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Point Shadow Maps"),
            size: wgpu::Extent3d {
                width: shadow::POINT_MAP_SIZE,
                height: shadow::POINT_MAP_SIZE,
                depth_or_array_layers: POINT_SHADOW_LAYERS as u32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: shadow::POINT_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let point_shadow_view = point_shadow_texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let point_shadow_layers: Vec<wgpu::TextureView> = (0..POINT_SHADOW_LAYERS)
            .map(|layer| {
                point_shadow_texture.create_view(&wgpu::TextureViewDescriptor {
                    label: Some("Point Shadow Layer"),
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_array_layer: layer as u32,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        // a comparison sampler returns how much of the sample passed the depth
        // test rather than a depth, which is what makes the edges soft
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Shadow Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let shadow_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Shadow Bind Group Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Depth,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Depth,
                            view_dimension: wgpu::TextureViewDimension::D2Array,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Depth,
                            view_dimension: wgpu::TextureViewDimension::D2Array,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            });
        let shadow_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Shadow Bind Group"),
            layout: &shadow_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&spot_shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&point_shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                },
            ],
        });
        // one tiny uniform per shadow pass saying which light it belongs to,
        // per spec 0021. A bind group for one number, because the alternative
        // is immediate data and that is a capability not every backend has.
        // the fragment stage reads it too, because a lamp's pass needs to know
        // which lamp it is measuring the distance from
        let which_layout = uniform_bind_group_layout(
            &device,
            "Shadow Light Index",
            wgpu::ShaderStages::VERTEX_FRAGMENT,
        );
        let which_bind_groups: Vec<wgpu::BindGroup> = (0..WHICH_INDEXES)
            .map(|index| {
                let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Shadow Light Index"),
                    contents: bytemuck::cast_slice(&[index as u32, 0, 0, 0]),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Shadow Light Index"),
                    layout: &which_layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    }],
                })
            })
            .collect();

        // one matrix and one lamp per layer, indexed by the same number the
        // `which` uniform carries
        let point_faces_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Point Shadow Faces"),
            size: std::mem::size_of::<[GpuPointFace; POINT_SHADOW_LAYERS]>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let point_faces_layout = uniform_bind_group_layout(
            &device,
            "Point Shadow Faces",
            wgpu::ShaderStages::VERTEX_FRAGMENT,
        );
        let point_faces_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Point Shadow Faces"),
            layout: &point_faces_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: point_faces_buffer.as_entire_binding(),
            }],
        });

        let shadow_pipeline =
            create_shadow_pipeline(&device, &camera_bind_group_layout, &which_layout);
        let point_shadow_pipeline = create_point_shadow_pipeline(
            &device,
            &camera_bind_group_layout,
            &which_layout,
            &point_faces_layout,
        );
        let scene_depth_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Scene Depth Bind Group Layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: depth::bound_as(samples),
                    count: None,
                }],
            });
        let scene_depth_bind_group = scene_depth_group(&device, &scene_depth_layout, &depth);
        let prepass_pipeline = create_prepass_pipeline(&device, &camera_bind_group_layout, samples);
        let hidden_pipeline = create_hidden_pipeline(&device, &camera_bind_group_layout, samples);

        let mesh_pipeline = create_mesh_pipeline(
            &device,
            drawn,
            MeshLayouts {
                camera: &camera_bind_group_layout,
                texture: &texture_bind_group_layout,
                shadow: &shadow_bind_group_layout,
                scene_depth: &scene_depth_layout,
            },
            depth::mesh_primitive_state(),
            depth::read_only_state(),
            samples,
            "fs_main",
        );
        let cutout_prepass_pipeline = create_cutout_prepass_pipeline(
            &device,
            &camera_bind_group_layout,
            &texture_bind_group_layout,
            samples,
        );

        // the same shader twice more, for the far side of a translucent shape
        // and then its near side, per spec 0018
        let translucent_pipelines = [wgpu::Face::Front, wgpu::Face::Back].map(|cull| {
            create_mesh_pipeline(
                &device,
                drawn,
                MeshLayouts {
                    camera: &camera_bind_group_layout,
                    texture: &texture_bind_group_layout,
                    shadow: &shadow_bind_group_layout,
                    scene_depth: &scene_depth_layout,
                },
                depth::translucent_primitive_state(cull),
                depth::translucent_state(),
                samples,
                "fs_main",
            )
        });

        // and once for glass, per spec 0092. The same pipeline in every way
        // but its fragment stage, which is the water pair's arrangement: a
        // mirror is opaque and depth tested, so it takes the mesh pass's own
        // states rather than the translucent ones.
        let glass_pipeline = create_mesh_pipeline(
            &device,
            drawn,
            MeshLayouts {
                camera: &camera_bind_group_layout,
                texture: &texture_bind_group_layout,
                shadow: &shadow_bind_group_layout,
                scene_depth: &scene_depth_layout,
            },
            depth::mesh_primitive_state(),
            depth::read_only_state(),
            samples,
            "fs_glass",
        );

        // **And one beside it for water, per spec 0159.** A pane whose mesh
        // was made by `add_water_mesh` is drawn by this instead: the same
        // pass, the same bindings and the same depth, with the water
        // shader's angle, depth and colour over the picture it gives back.
        let water_glass_pipeline = create_mesh_pipeline(
            &device,
            drawn,
            MeshLayouts {
                camera: &camera_bind_group_layout,
                texture: &texture_bind_group_layout,
                shadow: &shadow_bind_group_layout,
                scene_depth: &scene_depth_layout,
            },
            depth::mesh_primitive_state(),
            depth::read_only_state(),
            samples,
            "fs_water_glass",
        );

        // and once for the sky, per spec 0086. The same pass again with
        // nothing but the colour, the picture and the fill in its fragment
        // stage: a backdrop is not a surface the sun falls on, and shaded as
        // one it carries the dome's own terminator across the sky as a hard
        // edge.
        let sky_pipeline = create_mesh_pipeline(
            &device,
            drawn,
            MeshLayouts {
                camera: &camera_bind_group_layout,
                texture: &texture_bind_group_layout,
                shadow: &shadow_bind_group_layout,
                scene_depth: &scene_depth_layout,
            },
            depth::mesh_primitive_state(),
            depth::read_only_state(),
            samples,
            "fs_sky",
        );

        // and the same for a sky that is see-through, per spec 0099. A
        // cloud deck is a sky and it is blended, and the pair above is
        // `fs_main`, so without these a deck handed to the translucent runs
        // would be shaded as a solid and wear the terminator spec 0086 took
        // off the backdrop.
        let sky_translucent_pipelines = [wgpu::Face::Front, wgpu::Face::Back].map(|cull| {
            create_mesh_pipeline(
                &device,
                drawn,
                MeshLayouts {
                    camera: &camera_bind_group_layout,
                    texture: &texture_bind_group_layout,
                    shadow: &shadow_bind_group_layout,
                    scene_depth: &scene_depth_layout,
                },
                depth::translucent_primitive_state(cull),
                depth::translucent_state(),
                samples,
                "fs_sky",
            )
        });

        // and twice more again for spec 0141's airless meshes: `fs_main`
        // with spec 0140's air left off the end, on the mesh pass's own
        // states and on each of the two see-through ones. A body outside a
        // world's air is opaque wherever anybody has wanted one so far, so
        // the pair is here for the same reason the sky's is: a flag that
        // quietly did nothing on a see-through mesh would be a trap, and
        // the states are the only thing that differs.
        let airless_pipeline = create_mesh_pipeline(
            &device,
            drawn,
            MeshLayouts {
                camera: &camera_bind_group_layout,
                texture: &texture_bind_group_layout,
                shadow: &shadow_bind_group_layout,
                scene_depth: &scene_depth_layout,
            },
            depth::mesh_primitive_state(),
            depth::read_only_state(),
            samples,
            "fs_airless",
        );
        let airless_translucent_pipelines = [wgpu::Face::Front, wgpu::Face::Back].map(|cull| {
            create_mesh_pipeline(
                &device,
                drawn,
                MeshLayouts {
                    camera: &camera_bind_group_layout,
                    texture: &texture_bind_group_layout,
                    shadow: &shadow_bind_group_layout,
                    scene_depth: &scene_depth_layout,
                },
                depth::translucent_primitive_state(cull),
                depth::translucent_state(),
                samples,
                "fs_airless",
            )
        });

        // and spec 0098's tracer, which shares none of the above: its own
        // bind group, because the camera's carries sixty four lamps and four
        // spots and a tracer reads none of them, and its own shader.
        // **Six storage arrays and a uniform**, which is the two levels of
        // spec 0107's structure and the triangles under them: the top
        // level's nodes and its instances, each mesh's nodes and the
        // triangle order its leaves name, and the pool's own indices and
        // vertices. The default a device will give is eight a stage, so
        // this is inside it with one to spare.
        let mut entries = vec![wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }];

        entries.extend((1..7).map(|binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }));

        // and spec 0155's cloud, so a ray that reaches the sky walks the
        // same shell the eye does. None of these is a storage buffer, so
        // the count above is untouched by them.
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: 7,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: 8,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D3,
                multisampled: false,
            },
            count: None,
        });
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: 9,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        });

        let trace_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Trace Bind Group Layout"),
            entries: &entries,
        });

        let seen_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Seen Buffer"),
            size: std::mem::size_of::<Tracing>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // **Repeating on all three axes**, per spec 0155, so a field of air
        // that tiles covers a whole sky from a volume a game can afford to
        // hold.
        let volume_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Volume Sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let blank = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("No Volume"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: crate::texture::DATA,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let blank_volume = blank.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D3),
            ..Default::default()
        });
        let cloud_layout = create_cloud_layout(&device, samples);
        let cloud_pipeline = create_cloud_pipeline(&device, drawn, &cloud_layout, samples);
        let cloud_small = marched_small(&device, config.width, config.height, drawn);
        let laid_layout = create_laid_layout(&device, samples);
        let laid_pipeline = create_laid_pipeline(&device, drawn, &laid_layout, samples);
        let cloud_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Cloud"),
            size: std::mem::size_of::<Clouded>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let trace_bind_group = trace_group(
            &device,
            &trace_layout,
            TraceBuffers {
                seen: &seen_buffer,
                top_nodes: &top_nodes,
                top_placed: &top_placed,
                nodes: &pool_nodes,
                tris: &pool_tris,
                indices: &pool_indices,
                vertices: &pool_vertices,
                cloud: &cloud_buffer,
                field: &blank_volume,
                how: &volume_sampler,
            },
        );

        let lens_pipeline = create_lens_pipeline(
            &device,
            drawn,
            &trace_layout,
            depth::mesh_primitive_state(),
            depth::read_only_state(),
            samples,
        );

        let lens_buffer = create_buffer(&device, 0, wgpu::BufferUsages::VERTEX);
        let fire_layout = create_fire_layout(&device);
        let fire_bind_group = fire_group(&device, &fire_layout);
        let flame_pipeline = create_flame_pipeline(
            &device,
            drawn,
            &camera_bind_group_layout,
            &fire_layout,
            depth::mesh_primitive_state(),
            depth::read_only_state(),
            samples,
        );
        let flame_buffer = create_buffer(&device, 0, wgpu::BufferUsages::VERTEX);

        // and twice more again for water, per spec 0075, which is the same
        // pass in every way but its fragment stage. A mesh handed over by
        // `add_water_mesh` is drawn by these and everything else by the pair
        // above.
        let water_pipelines = [wgpu::Face::Front, wgpu::Face::Back].map(|cull| {
            create_mesh_pipeline(
                &device,
                drawn,
                MeshLayouts {
                    camera: &camera_bind_group_layout,
                    texture: &texture_bind_group_layout,
                    shadow: &shadow_bind_group_layout,
                    scene_depth: &scene_depth_layout,
                },
                depth::translucent_primitive_state(cull),
                depth::translucent_state(),
                samples,
                "fs_water",
            )
        });
        let instance_buffer = create_buffer(&device, 0, wgpu::BufferUsages::VERTEX);
        let outline_pipeline =
            create_outline_pipeline(&device, &camera_bind_group_layout, drawn, samples);
        let outline_buffer = create_buffer(&device, 0, wgpu::BufferUsages::VERTEX);

        let ink_layout = create_ink_layout(&device);
        let ink_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Wireframe Ink"),
            size: std::mem::size_of::<[f32; 4]>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ink_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Wireframe Ink Group"),
            layout: &ink_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: ink_buffer.as_entire_binding(),
            }],
        });
        let wireframe_pipeline = create_wireframe_pipeline(
            &device,
            &camera_bind_group_layout,
            &ink_layout,
            drawn,
            samples,
        );
        let glass_buffer = create_buffer(&device, 0, wgpu::BufferUsages::VERTEX);

        let mut renderer = Self {
            window,
            cursor_locked: false,
            surface,
            device,
            queue,
            config,
            drawn,
            picture_into: None,
            counted: Counted::default(),
            timing,
            worked: 0.0,
            waited: 0.0,
            updated: 0.0,
            described: 0.0,
            submitted: 0.0,
            took: 0.0,
            pipeline,
            screen_buffer,
            screen_bind_group,
            camera,
            camera_buffer,
            camera_bind_group,
            camera_bind_group_layout,
            kept_buffer,
            kept_homes: std::collections::HashMap::new(),
            kept_built: Vec::new(),
            turned_away: 0,
            said_what_did_not_fit: false,
            standing_buffer,
            standing_stride,
            vertex_buffer,
            index_buffer,
            text_brush,
            plain_brush,
            depth,
            colour,
            mesh_pipeline,
            sky_pipeline,
            sky_translucent_pipelines,
            airless_pipeline,
            airless_translucent_pipelines,
            cutout_prepass_pipeline,
            outline_pipeline,
            outline_buffer,
            wireframe_pipeline,
            ink_buffer,
            ink_bind_group,
            prepass_pipeline,
            holed: Vec::new(),
            staged_back: 0,
            scene_depth_layout,
            scene_depth_bind_group,
            contact_shadows: true,
            hidden: hidden::Hidden::default(),
            asking: None,
            hidden_pipeline,
            box_mesh: None,
            asked_count: 0,
            frame: 0,
            occluding: false,
            culling: true,
            translucent_pipelines,
            glass_pipeline,
            water_glass_pipeline,
            glass_buffer,
            lens_pipeline,
            lens_buffer,
            flame_pipeline,
            flame_buffer,
            fire_bind_group,
            seen_buffer,
            trace_bind_group,
            trace_layout,
            trace_stale: false,
            tracing: false,
            pooling: Pooling::default(),
            water_pipelines,
            meshes: Vec::new(),
            pool_vertices,
            pool_indices,
            pool_edges,
            pooled_vertices: Vec::new(),
            pooled_indices: Vec::new(),
            pooled_edges: Vec::new(),
            pool_nodes,
            pool_tris,
            pooled_nodes: Vec::new(),
            pooled_tris: Vec::new(),
            top_nodes,
            top_placed,
            topped: Vec::new(),
            tops_built: 0,
            placed: Vec::new(),
            gathered: Vec::new(),
            asked_fights: false,
            fights: coplanar::Fights::default(),
            body: None,
            targets: std::collections::HashMap::new(),
            textures: Vec::new(),
            images: Vec::new(),
            shadow_pipeline,
            point_shadow_pipeline,
            which_bind_groups,
            shadow_view,
            spot_shadow_layers,
            point_shadow_layers,
            point_faces_buffer,
            point_faces_bind_group,
            shadow_bind_group,
            scene_bounds: shadow::default_bounds(),
            texture_bind_group_layout,
            sampler,
            volumes: Vec::new(),
            volume_sampler,
            cloud_layout,
            cloud_pipeline,
            cloud_buffer,
            cloud_small,
            laid_layout,
            laid_pipeline,
            blank_volume,
            traced_field: None,
            instance_buffer,
            bumped: std::collections::HashMap::new(),
            flat_view,
            plain_view,
        };

        // TextureId::WHITE, what an untextured mesh is drawn with, and
        // TextureId::FLAT, what a surface with no bumps in it has for a bump
        // map. In this order and before anything a game uploads, because
        // both are constants on TextureId and a renderer that took them in
        // any other order would hand a game the wrong picture for nothing.
        renderer.add_texture(&TextureData::white());
        renderer.add_texture(&TextureData::flat());
        renderer
    }

    /// Makes sure the bind group for a surface, its bump map and its mask
    /// exists, per spec 0110 and spec 0132.
    ///
    /// **Built before the pass and never inside it.** A render pass holds
    /// this renderer immutably, so a draw that wanted a bind group it had
    /// not got could not make one. Every batch of a frame is walked while
    /// the instances go up, which is where this is called from, and by the
    /// time anything is drawn the map has what it needs.
    ///
    /// A pair and not a texture, because the bump is bound in the surface's
    /// own group: one bind group per texture is what `add_texture` leaves,
    /// and asking for a second bump on the same texture is what makes a
    /// second group. In practice a scene has one or two bumped surfaces.
    fn want_surface(&mut self, texture: TextureId, bump: TextureId, mask: TextureId) {
        if (bump == TextureId::FLAT && mask == TextureId::FLAT)
            || texture.0 >= self.images.len()
            || bump.0 >= self.images.len()
            || mask.0 >= self.images.len()
            // **A target neither is a bump map nor wears one.** Its texture
            // is made for a pass to draw into and carries only the view
            // formats that needs, so asking it for a view as data is a
            // validation error rather than a wrong picture.
            || self.targets.contains_key(&texture.0)
            || self.targets.contains_key(&bump.0)
            || self.targets.contains_key(&mask.0)
            || self.bumped.contains_key(&(texture.0, bump.0, mask.0))
        {
            return;
        }

        // **Off `images` and not off a list of views kept beside it.** There
        // was one, and `add_target` pushed to `textures` and `images` and
        // not to it, so from the first target a game added every later
        // texture's view was somebody else's: the arcade's street came out
        // bound to a page of glyphs. Two lists of one thing drift, and the
        // fix is the same one it always is, which is to keep the one list
        // that cannot.
        let colour = self.images[texture.0].create_view(&Default::default());
        // and the bump read as numbers, per spec 0110. The colour above is
        // the texture's own view and so is read as a colour, which is the
        // other half of that spec: one upload, two ways of reading it.
        let data = self.images[bump.0].create_view(&wgpu::TextureViewDescriptor {
            format: Some(crate::texture::DATA),
            ..Default::default()
        });
        // and the mask as the picture it is, per spec 0132. A colour and
        // not data: spec 0134 reads its rgb as well as its alpha, and that
        // rgb is a colour somebody wrote through sRGB, so this is the one
        // of the three that wants no undoing the way the bump above does.
        //
        // **Except that `FLAT` here means no mask at all**, which is the
        // key spec 0132 gives a push that asked for none. Its picture is
        // the flat normal, 128, 128, 255, so once the mask tints, reading
        // it as one washes every bumped surface in every game lilac. The
        // plain white one stands in, the same as it does for a draw with
        // no bump either.
        let over = if mask == TextureId::FLAT {
            None
        } else {
            Some(self.images[mask.0].create_view(&Default::default()))
        };
        let over = over.as_ref().unwrap_or(&self.plain_view);
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Bumped Texture Bind Group"),
            layout: &self.texture_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&colour),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&data),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(over),
                },
            ],
        });

        self.bumped.insert((texture.0, bump.0, mask.0), group);
    }

    /// Whether a run has holes in it, which is what decides whether it can
    /// write depth with no texture bound and whether it casts a shadow in a
    /// pass that has none.
    ///
    /// **Its texture's holes or its mask's**, per spec 0132. Before the mask
    /// a cut-out was always the surface's own alpha, so `holed` on the
    /// texture answered the whole question; a mask cuts a draw whose own
    /// picture has no holes at all, and every one of these passes would
    /// otherwise treat it as solid.
    ///
    /// What that looks like is the fault spec 0099 already paid for on the
    /// sky, from the other side: there the cut-out prepass wrote a hard mask
    /// that rejected what was behind, and here the plain prepass writes a
    /// solid one over the holes, so the colour pass cuts them out and what
    /// shows through is the clear colour. On xanadu's round world that is a
    /// black band along every coast, two and a half kilometres wide and seen
    /// edge-on from the ground. Jake, from four hundred metres up:
    /// *there's something black on the horizon.*
    fn has_holes(&self, batch: &crate::renderer::scene::Batch) -> bool {
        self.holed.get(batch.texture.0).copied().unwrap_or(false) || batch.mask != TextureId::FLAT
    }

    /// And the one to bind for that set: the set's own if it was asked for,
    /// and the texture's own, which carries the flat bump and the plain
    /// mask, if not.
    /// Draw one run's batches, a layer at a time, into a pass that is
    /// already set up. Spec 0146's rungs and spec 0158's second pass.
    ///
    /// **Lifted out so that one rung can be drawn later than the rest.**
    /// A cloud used to be a mesh, so [`OVER_ALL`] put the bridge over it
    /// by being the last rung of this loop. A body of air is a pass after
    /// every mesh, and no rung of a loop that runs before it can be over
    /// it, which is the game's own fix going quietly out from under it.
    #[allow(clippy::too_many_arguments)]
    fn draw_a_run(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        batches: &[crate::renderer::scene::Batch],
        pipelines: (
            &wgpu::RenderPipeline,
            &wgpu::RenderPipeline,
            &wgpu::RenderPipeline,
            &wgpu::RenderPipeline,
        ),
        overs: std::ops::Range<u8>,
        set: &mut *const wgpu::RenderPipeline,
        counted: &mut Counted,
    ) {
        let (pipeline, for_water, for_sky, for_airless) = pipelines;

        for over in overs {
            for batch in batches.iter() {
                let (mesh_id, first, count) = (&batch.mesh, &batch.first, &batch.count);
                let mesh = &self.meshes[mesh_id.0];
                if mesh.index_count == 0 || mesh.over != over {
                    continue;
                }

                // set when it changes rather than once before the loop,
                // because which one this batch wants is the mesh's own
                // answer.
                //
                // The sky first, per spec 0086. The backdrop is opaque and
                // reaches this through the first run; a cloud deck is
                // see-through and reaches it through the other two, and
                // `for_sky` is whichever of the three states this run is
                // drawn on. Spec 0099.
                let wanted: &wgpu::RenderPipeline = if mesh.sky {
                    for_sky
                } else if mesh.water {
                    for_water
                } else if mesh.airless {
                    // spec 0141, and after the other two because a sky and
                    // a body of water are each already outside this
                    // question: one is the thing behind everything and the
                    // other is a surface you stand over.
                    for_airless
                } else {
                    pipeline
                };
                let at: *const wgpu::RenderPipeline = wanted;
                if at != *set {
                    pass.set_pipeline(wanted);
                    *set = at;
                }
                pass.set_bind_group(
                    1,
                    self.surface_group(batch.texture, batch.bump, batch.mask),
                    &[],
                );
                pass.set_bind_group(2, &self.shadow_bind_group, &[]);
                pass.set_bind_group(3, &self.scene_depth_bind_group, &[]);
                as_it_stands(
                    pass,
                    batch,
                    &self.camera_bind_group,
                    self.standing_stride,
                    &self.instance_buffer,
                    &self.kept_buffer,
                );
                pass.set_vertex_buffer(0, self.pool_vertices.slice(..));
                pass.set_index_buffer(self.pool_indices.slice(..), wgpu::IndexFormat::Uint32);
                counted.saw(mesh.index_count, *count);
                pass.draw_indexed(
                    mesh.first_index..(mesh.first_index + mesh.index_count),
                    mesh.first_vertex as i32,
                    *first..(*first + *count),
                );
            }
        }
    }

    fn surface_group(
        &self,
        texture: TextureId,
        bump: TextureId,
        mask: TextureId,
    ) -> &wgpu::BindGroup {
        self.bumped
            .get(&(texture.0, bump.0, mask.0))
            .unwrap_or(&self.textures[texture.0])
    }

    /// Uploads an image and its mip chain, and hands back the handle a game
    /// draws with.
    /// Hands wgpu's staging back, which nothing but a submit does.
    ///
    /// **Because an upload only stages its bytes.** `write_texture` and
    /// `write_buffer` copy into wgpu's staging and that staging comes back
    /// when something is submitted and at no other time. A game's `load` is
    /// hundreds of uploads with no frame between them, so every one of them
    /// is held at once.
    ///
    /// xanadu's round world is where that stopped being survivable:
    /// `tests::nobody_is_in_it` reached 130.53 GB on a 48 GB machine and
    /// took it down, twice in one evening, rather than failing. Flat, the
    /// same test passes, because a flat world stages a fraction as much.
    ///
    /// **This is the fault spec 0056 already fixed once**, in the other
    /// place an upload can happen without a submit: a frame whose surface
    /// is gone returns empty rather than keeping its staging for ever. The
    /// upload path never got the same treatment.
    ///
    /// An empty submit costs nothing and pays. With it that test runs in
    /// 9.63 seconds against 12.97 without, because staging it does not keep
    /// is work it does not do.
    fn hand_the_staging_back(&mut self) {
        self.queue.submit([]);
        self.staged_back += 1;
    }

    /// How many times the staging has been handed back.
    pub fn staged_back(&self) -> u64 {
        self.staged_back
    }

    pub fn add_texture(&mut self, data: &TextureData) -> TextureId {
        // whether anything drawn with this belongs in the passes that write
        // depth without a texture bound. See spec 0047.
        self.holed.push(data.has_holes());
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Texture"),
            size: wgpu::Extent3d {
                width: data.width(),
                height: data.height(),
                depth_or_array_layers: 1,
            },
            mip_level_count: data.mip_level_count(),
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: crate::texture::FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            // **And the same bytes read as numbers**, per spec 0110. A bump
            // map is a direction and not a colour: read through the sRGB
            // format every picture here wears, its flat pixel comes back as
            // 0.216 rather than a half and every surface in the engine
            // leans. The colour binding keeps the sRGB view and the bump
            // binding takes this one.
            view_formats: &[crate::texture::DATA],
        });

        for (level, mip) in data.levels.iter().enumerate() {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &mip.pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(mip.width * 4),
                    rows_per_image: Some(mip.height),
                },
                wgpu::Extent3d {
                    width: mip.width,
                    height: mip.height,
                    depth_or_array_layers: 1,
                },
            );
        }

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Texture Bind Group"),
            layout: &self.texture_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                // and no bumps, which is what all but a handful of surfaces
                // want. `surface_group` builds the set when one asks.
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&self.flat_view),
                },
                // nor a mask: white and opaque, so the cut reads the
                // texture's own alpha and the tint multiplies by one.
                // Spec 0132, and spec 0134 for why it is not the bump.
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&self.plain_view),
                },
            ],
        });

        self.textures.push(bind_group);
        self.images.push(texture);
        self.hand_the_staging_back();

        TextureId(self.textures.len() - 1)
    }

    /// A field of air for a cloud to be read out of. Spec 0155.
    ///
    /// Takes `width * height * depth * 4` bytes, RGBA, read as numbers
    /// rather than as colour, and sampled with repeat on all three axes.
    /// What a game puts in the four channels is its own business; xanadu's
    /// sky uses the first for a cloud's mass and the rest for the detail
    /// that ravels its edge.
    ///
    /// **Refused rather than guessed at** when the bytes do not match the
    /// size. A volume is big enough that a wrong stride draws something
    /// plausible and wrong, which is worse than nothing, so this gives back
    /// no id and the frame has no cloud in it.
    pub fn add_volume(
        &mut self,
        width: u32,
        height: u32,
        depth: u32,
        pixels: &[u8],
    ) -> Option<scene::VolumeId> {
        let wanted = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(depth as usize)?
            .checked_mul(4)?;

        if wanted == 0 || pixels.len() != wanted {
            return None;
        }

        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Volume"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: depth,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            // **Numbers and not colour.** A density read through sRGB comes
            // back bent the way spec 0110 describes a bump map coming back
            // bent, and a cloud's edge is where that bend is worst.
            format: crate::texture::DATA,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: depth,
            },
        );

        self.volumes
            .push(texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D3),
                ..Default::default()
            }));
        self.hand_the_staging_back();

        Some(scene::VolumeId(self.volumes.len() - 1))
    }

    /// A texture the renderer draws into. Spec 0090.
    ///
    /// What comes back is a `TextureId` in every respect: `push_textured`
    /// takes it, the mesh shader samples it like any other, and nothing
    /// drawing it needs to know where the pixels came from. Only
    /// [`write_texture`] tells the difference, and it refuses.
    ///
    /// The size is the game's. A mirror does not want the window's: half the
    /// width is a quarter of the fragments, and nobody reads a reflection
    /// the way they read the room.
    ///
    /// [`write_texture`]: Renderer::write_texture
    pub fn add_target(&mut self, width: u32, height: u32) -> TextureId {
        let (texture, bind_group, into) = self.made_target(width, height);

        // nothing cut out of it, so it goes in the passes that write depth
        // without a texture bound, per spec 0047
        self.holed.push(false);
        self.textures.push(bind_group);
        self.images.push(texture);

        let id = TextureId(self.textures.len() - 1);

        self.targets.insert(id.0, into);

        id
    }

    /// Makes a target the size the window is now, keeping its id. Spec 0154.
    ///
    /// **Because a target's size is a resolution and the window's changes.**
    /// Spec 0092's glass samples by screen position, so a target is the
    /// picture the screen would show and anything smaller is that picture
    /// read off fewer pixels than it is drawn on. xanadu's mirrors were
    /// 640 square against a window half as many again across, and Jake,
    /// 2026-12-22: *the reflections are blurry, I would expect to see more
    /// detail from the rubik's cube.* A game that sizes them off the frame
    /// has to be able to say so again when the frame changes.
    ///
    /// Does nothing to a texture that is not a target, or to one already
    /// that size, so a game may call it every frame.
    pub fn resize_target(&mut self, id: TextureId, width: u32, height: u32) {
        let (width, height) = (width.max(1), height.max(1));

        match self.targets.get(&id.0) {
            Some(into) if into.size == (width, height) => return,
            Some(_) => {}
            None => return,
        }

        let (texture, bind_group, into) = self.made_target(width, height);

        self.textures[id.0] = bind_group;
        self.images[id.0] = texture;
        self.targets.insert(id.0, into);
    }

    /// One target's texture, its bind group, and the `Target` that holds
    /// the views. Shared by `add_target` and `resize_target`.
    fn made_target(&self, width: u32, height: u32) -> (wgpu::Texture, wgpu::BindGroup, Target) {
        let (width, height) = (width.max(1), height.max(1));
        // the same count the window's frame uses, because the pipelines are
        // built for one number and a pass cannot disagree with them
        let samples = self.depth.samples;

        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            // one level, per spec 0090: a mirror is looked at from the room
            // it is in rather than from across a field
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            // and copied out of, so `target_picture` can hand one back.
            // Spec 0090: a target nobody can look at is a target nobody can
            // debug, which cost a night of hanging them on walls as posters
            // and reading them through the lighting of whatever they were
            // hung on.
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[self.drawn],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.drawn),
            ..Default::default()
        });

        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Target Bind Group"),
            layout: &self.texture_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                // a target wears the flat bump like anything else: it is a
                // texture a game draws with, and the layout is one layout.
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&self.flat_view),
                },
                // and the plain mask with it, for the same reason.
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&self.plain_view),
                },
            ],
        });

        (
            texture,
            bind_group,
            Target {
                size: (width, height),
                view,
                colour: multisampled(&self.device, width, height, self.drawn, samples),
                depth: depth::DepthTexture::new(&self.device, width, height, samples),
            },
        )
    }

    /// Hands back what a target holds, as pixels. Spec 0090.
    ///
    /// **A target you cannot look at is a target you cannot debug.** The
    /// only way to see one was to hang it on a wall as an ordinary quad,
    /// which puts the lighting of whatever it is hung on between you and the
    /// picture, and a second mirror too if the wall is in the room the
    /// mirrors face. Both of those were read wrong on 2026-11-09.
    ///
    /// Nothing drawn into it yet is whatever it was cleared to, the same as
    /// the screen's.
    pub fn target_picture(&mut self, target: TextureId) -> Picture {
        let Some((width, height)) = self.targets.get(&target.0).map(|into| into.size) else {
            return Picture {
                width: 0,
                height: 0,
                pixels: Vec::new(),
            };
        };
        let Some(texture) = self.images.get(target.0) else {
            return Picture {
                width: 0,
                height: 0,
                pixels: Vec::new(),
            };
        };

        let row = width * 4;
        // wgpu wants each row of a copy aligned, and the padding comes back
        // out below
        let padded =
            row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let read = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Target Readback"),
            size: (padded * height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Target Picture Encoder"),
            });

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &read,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(std::iter::once(encoder.finish()));

        let landed = Arc::new(AtomicBool::new(false));
        let told = landed.clone();

        read.slice(..).map_async(wgpu::MapMode::Read, move |got| {
            told.store(got.is_ok(), Ordering::Release);
        });

        let _ = self.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        });

        let mut pixels = Vec::with_capacity((row * height) as usize);

        // **Handed back as rgba whatever the surface is.** A target wears
        // the surface's own format, which on this machine is bgra, and a
        // picture that comes out with red and blue swapped reads as a room
        // lit cold. Which is how it read for ten minutes on 2026-11-09.
        let swizzle = matches!(
            self.config.format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        );

        if landed.load(Ordering::Acquire) {
            if let Ok(got) = read.slice(..).get_mapped_range() {
                for line in 0..height {
                    let from = (line * padded) as usize;

                    for texel in got[from..from + row as usize].as_chunks::<4>().0 {
                        if swizzle {
                            pixels.extend_from_slice(&[texel[2], texel[1], texel[0], texel[3]]);
                        } else {
                            pixels.extend_from_slice(texel);
                        }
                    }
                }
            }
        }

        read.unmap();

        Picture {
            width,
            height,
            pixels,
        }
    }

    /// Draws one frame of a scene into a target, from a camera of its own.
    /// Spec 0090.
    ///
    /// Everything between this and a frame on the screen is the same code,
    /// for the reason spec 0062 gives. What a target frame leaves out is the
    /// interface painted over it, the occlusion queries, and nothing else;
    /// the shadow maps are the light's view of the scene and moving the
    /// camera does not move the light, so whatever the last screen frame
    /// wrote is what this one lights by.
    ///
    /// For a mirror, hand it [`Camera::behind`] and lay the result on the
    /// glass with `u` running backwards. The flip is what makes it a
    /// reflection rather than the view from the other side.
    pub fn draw_to(
        &mut self,
        target: TextureId,
        camera: &Camera,
        scene: &Scene,
        geometry: &Geometry,
    ) {
        // Taken out and put back, so the target's own views can be borrowed
        // while `draw_into` has the renderer. The same trick `drew` uses for
        // the picture it draws into.
        let Some(into) = self.targets.remove(&target.0) else {
            log::warn!("texture {} is not a target to draw into", target.0);
            return;
        };

        // **The screen's aspect and not the target's.** Spec 0092's glass
        // samples by screen position, so what the target holds has to be the
        // picture the screen would show, stretched into whatever shape the
        // texture happens to be. Normalised coordinates un-stretch it
        // exactly on the way out.
        //
        // Set to the target's own size first, which is what a target drawn
        // for anything else would want, and it meant a square image read
        // with the screen's coordinates: the glass sampled mostly outside
        // the picture and came back black. Found by hanging a target on a
        // wall as an ordinary poster and seeing content in it, which is the
        // measurement four guesses had been standing in for.
        let mut looking = *camera;
        let (across, down) = self.in_points();
        looking.set_viewport(across, down);

        let colour = std::mem::replace(&mut self.colour, into.colour);
        let depth = std::mem::replace(&mut self.depth, into.depth);
        let was = std::mem::replace(&mut self.camera, looking);

        self.draw_into(&into.view, scene, geometry, Frame::Target(target));

        self.camera = was;
        let depth = std::mem::replace(&mut self.depth, depth);
        let colour = std::mem::replace(&mut self.colour, colour);

        self.targets.insert(
            target.0,
            Target {
                size: into.size,
                view: into.view,
                colour,
                depth,
            },
        );
    }

    /// Writes new pixels into a texture already uploaded, mip chain and
    /// all. Spec 0074.
    ///
    /// Nothing else changes: the same id, the same bind group, the same
    /// place in `textures`, so everything already drawing with it draws the
    /// new picture on the next frame.
    ///
    /// **The size has to match.** A game wanting a different size wants a
    /// different texture, and quietly making one here would hand back an id
    /// for something that is no longer what it says it is.
    /// Says whether it wrote, because a refusal is otherwise invisible: a
    /// texture's size does not change either way, and wgpu reports a
    /// mismatched write through its own error channel rather than here.
    /// The first test of this asserted the size was unchanged, which is
    /// true whether the guard runs or not.
    pub fn write_texture(&mut self, id: TextureId, data: &TextureData) -> bool {
        // a target's pixels are drawn, so a write to one is a write the next
        // frame throws away. Refused rather than ignored, per spec 0090.
        if self.targets.contains_key(&id.0) {
            log::warn!("texture {} is a target, and a target is drawn", id.0);
            return false;
        }

        let Some(texture) = self.images.get(id.0) else {
            log::warn!("no texture {} to write", id.0);
            return false;
        };

        if texture.width() != data.width()
            || texture.height() != data.height()
            || texture.mip_level_count() != data.mip_level_count()
        {
            log::warn!(
                "texture {} is {}x{} with {} mips and the write is {}x{} with {}",
                id.0,
                texture.width(),
                texture.height(),
                texture.mip_level_count(),
                data.width(),
                data.height(),
                data.mip_level_count()
            );

            return false;
        }

        self.holed[id.0] = data.has_holes();

        for (level, mip) in data.levels.iter().enumerate() {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &mip.pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(mip.width * 4),
                    rows_per_image: Some(mip.height),
                },
                wgpu::Extent3d {
                    width: mip.width,
                    height: mip.height,
                    depth_or_array_layers: 1,
                },
            );
        }

        true
    }

    /// Uploads a mesh once, and hands back the handle a game draws it with.
    pub fn add_mesh(&mut self, data: &MeshData) -> MeshId {
        // an empty mesh is a legal thing to build, a lattice of no lines for
        // one, and wgpu refuses to make a buffer with nothing in it. It gets
        // placeholder buffers and an index count of zero, which the passes skip.
        let put = self.pool(data);

        self.meshes.push(GpuMesh {
            first_vertex: put.first_vertex,
            first_index: put.first_index,
            index_count: data.indices.len() as u32,
            first_edge: put.first_edge,
            edge_count: put.edge_count,
            vertex_count: data.vertices.len() as u32,
            first_node: put.first_node,
            node_count: put.node_count,
            first_tri: put.first_tri,
            bounds: data.bounds(),
            boxy: data.is_box(),
            water: false,
            chop: Instance::STILL,
            sky: false,
            over: 0,
            airless: false,
            edges_stale: false,
        });

        MeshId(self.meshes.len() - 1)
    }

    /// The same, for a body of water. Spec 0075.
    ///
    /// What it buys is a surface that goes bright where it turns away from
    /// you and clear where you stand over it, instead of one flat alpha at
    /// every angle and every depth. Its alpha then means what one world unit
    /// of the stuff stops rather than what the whole of it stops, so a game
    /// moving a surface here wants a smaller number than it had.
    ///
    /// Said at the upload and not at the push, because it is a fact about the
    /// mesh rather than about one copy of it, and because the alternative was
    /// a flag on every instance in the scene, which every cube in a scene of
    /// sixty four thousand would have carried for a thing only water uses.
    ///
    /// Not inferred from the alpha. The arcade draws its grass see-through,
    /// and a blade of grass is edge on from nearly everywhere: shaded as
    /// water the whole field went grey.
    /// **And what it is doing, per spec 0160.** A body's chop and its own
    /// clock are what the shader works the fine ripples out of, and they
    /// are facts about the water rather than about one draw of it: the
    /// arcade draws its pool as plain material, its tub as glowing glass
    /// and Elysium's crossing as a pane of a mirror, and none of the
    /// three should have to say what the water is doing.
    pub fn add_water_mesh(&mut self, data: &MeshData, water: &crate::water::Water) -> MeshId {
        let id = self.add_mesh(data);
        self.meshes[id.0].water = true;
        self.meshes[id.0].chop = [water.chop, water.rolling()];

        id
    }

    /// A water mesh rebuilt from its body, which is the call a game makes
    /// every frame. Spec 0160.
    ///
    /// `data` is passed rather than taken from `water` because a game may
    /// bend the sheet before it is drawn: Elysium's crossing is laid on a
    /// ball.
    pub fn update_water_mesh(&mut self, id: MeshId, data: &MeshData, water: &crate::water::Water) {
        self.update_mesh(id, data);

        if let Some(mesh) = self.meshes.get_mut(id.0) {
            mesh.chop = [water.chop, water.rolling()];
        }
    }

    /// The same, for a body that stands outside the world's air rather than
    /// behind it. Spec 0141.
    ///
    /// **Because spec 0140's haze is a depth and a moon has no depth of air
    /// in front of it.** `fs_main` ends on `1 - exp(-d * a_metre)` of the
    /// colour a metre of air lends, which closes at about two and a half
    /// kilometres on xanadu's settings. Anything further out than that is
    /// drawn as the air and nothing else: xanadu's spec 0188 found the sun
    /// that way at 12,147 metres, and its moon stands 5,880 metres from a
    /// garden, where the sum covers 0.998 of it.
    ///
    /// **Where spec 0099's shell is the other answer and costs more.**
    /// `add_shell_mesh` leaves the haze behind as well, because `fs_sky`
    /// never had it, and that is the right trade for a sun: a disc past one
    /// in every channel wants no lambert on it. It is the wrong trade for a
    /// body, because `fs_sky` lights a surface with `abs(dot)` of a share
    /// the instance carries, which is no terminator, no highlight and no
    /// shadow. Measured on xanadu's moon at midnight, against a night sky of
    /// 15, 30, 61: hazed it draws 22, 36, 61, as a shell 35, 42, 66, and
    /// with the air simply off 96, 95, 104. The shell is a quarter of the
    /// way and it is flat.
    ///
    /// Said at the upload, like water's own mark and for water's own reason:
    /// it is a fact about the mesh rather than about one copy of it, and the
    /// alternative is a flag on every instance in a scene for a thing two
    /// meshes use.
    ///
    /// Nothing else about the mesh changes. It is depth tested and depth
    /// writing, it is in the cut-out prepass, and the hills cut it off.
    pub fn add_airless_mesh(&mut self, data: &MeshData) -> MeshId {
        let id = self.add_mesh(data);
        self.meshes[id.0].airless = true;

        id
    }

    /// The same, for a sky that is not the thing behind everything. Spec
    /// 0099.
    ///
    /// **Because a sky is more than one layer.** Spec 0086 marks the
    /// backdrop as sky where it is handed over, and that covers the one
    /// thing at the far plane. A cloud deck is nearer than that, so that
    /// the sun and the moon can stand between the two, and it is pushed
    /// with a transform like anything else: there is nowhere on that path
    /// for the renderer to take the mark, so the game says it at the
    /// upload, where water already says its own.
    ///
    /// What the mark buys is `fs_sky`: the colour, the picture and the
    /// fill, with no lambert, no highlight and no shadow. A dome shaded as
    /// a solid carries its own terminator across the sky as a hard edge,
    /// which is the whole of spec 0086's finding and is no less true of a
    /// dome at a hundred and fifty metres than of one at the far plane.
    ///
    /// A sky mesh may be see-through, and a cloud deck is: its alpha puts
    /// it in the translucent runs, which have sky pipelines of their own.
    /// Nothing else about it changes.
    pub fn add_sky_mesh(&mut self, data: &MeshData) -> MeshId {
        let id = self.add_mesh(data);
        self.meshes[id.0].sky = true;

        id
    }

    /// A sky that is a shell on a world rather than a backdrop round the
    /// eye, so that it is drawn after the world's own see-through things
    /// rather than among them. Spec 0099.
    ///
    /// **Because a shell can be below you and a backdrop cannot.** What
    /// `add_sky_mesh` buys is `fs_sky`, which keeps the sun's terminator
    /// off a dome, and no depth at all, on the grounds that the sky is the
    /// thing behind everything and occludes nothing. The first half holds
    /// for a shell and the second does not: a cloud deck on a round world
    /// is a surface at a place, and flying over one you are looking down
    /// through it at the ground.
    ///
    /// **What it buys is the order.** Nothing in this engine sorts two
    /// see-through meshes against each other: spec 0018's far-then-near is
    /// the two sides of one mesh, and which of two runs goes first is the
    /// order they happened to be batched in. A shell marked this way is
    /// drawn after every see-through thing that is not one, which is right
    /// for a cloud deck because a deck is over nearly everything in a
    /// world.
    ///
    /// Without it, xanadu's tree crowns painted themselves on top of a
    /// cloud that was between them and the eye, and what that reads as
    /// from ninety metres up is snow lying on the field with the trees in
    /// it. Jake: *it spreads like frost and then looks like a carpet of
    /// snow*.
    ///
    /// **Not depth.** A shell that wrote its own depth would reject what
    /// is behind it, and a cloud is not opaque: what that draws is the
    /// deck blended over the clear colour, which is the atlas of
    /// continents the cut-out prepass already leaves sky meshes out to
    /// avoid.
    pub fn add_shell_mesh(&mut self, data: &MeshData) -> MeshId {
        let id = self.add_sky_mesh(data);
        self.draw_over(id, OVER_THE_WORLD);

        id
    }

    /// Says how late a see-through mesh is drawn among the others, per spec
    /// 0146. Nought is among the world's own and is where every mesh starts;
    /// [`OVER_THE_WORLD`] is over all of them and is where a shell sits,
    /// and [`OVER_ALL`] is over even that, for a thing that stands higher
    /// than the sky's own decks.
    ///
    /// **Because the order it has otherwise is an accident.** Batches are
    /// walked in mesh order, and a mesh's id is the order its vertices were
    /// handed over. xanadu's baths are a sheet of water, a crust of foam a
    /// centimetre over it and bubbles standing on the crust, and with the
    /// crust see-through the water painted over it: the water's mesh is made
    /// later in the same function, which is a fact about that function and
    /// not about the baths.
    ///
    /// **Not distance, which cannot answer it.** Two sheets a centimetre
    /// apart have the same middle to within the error of measuring it, so a
    /// sort by distance picks between them by rounding. Which is over which
    /// is a thing the game knows and the engine cannot work out.
    ///
    /// Does nothing to an opaque mesh: those are sorted by the depth buffer,
    /// which is the whole of why they need no help here.
    /// Which layer a mesh is drawn in, which is what `draw_over` set.
    ///
    /// **So a game can hold its own stack in a test.** The rung a mesh
    /// lands on is the whole of which of two see-through things is on
    /// top, and a game that cares has no way to say so otherwise: xanadu
    /// found its cloud painted over its own lumps and had nothing but a
    /// picture to catch it coming back. A mesh this renderer does not
    /// have reads as nought, the layer everything starts in.
    pub fn drawn_over(&self, mesh: MeshId) -> u8 {
        self.meshes.get(mesh.0).map_or(0, |one| one.over)
    }

    pub fn draw_over(&mut self, mesh: MeshId, over: u8) {
        if mesh.0 >= self.meshes.len() {
            log::warn!(
                "a game asked to draw mesh {:?} over, and it is not a mesh of this renderer",
                mesh
            );
            return;
        }

        self.meshes[mesh.0].over = over.min(OVER_ALL);
    }

    /// Moves the vertices of a mesh already uploaded, per spec 0042.
    ///
    /// A mesh is one upload shared by every instance of it, so this changes
    /// every push of that handle. A game wanting two shapes wants two meshes.
    ///
    /// An id no mesh was ever given is ignored. It can only come from
    /// `add_mesh`, so it is a handle kept from a renderer that is gone, and
    /// losing a shape is better than losing the frame.
    pub fn update_mesh(&mut self, id: MeshId, data: &MeshData) {
        // the device and the queue are read while a mesh is held mutably, which
        // is three fields of one struct rather than the whole of it
        let tracing = self.tracing;
        let Renderer {
            device,
            queue,
            meshes,
            pooled_indices,
            ..
        } = self;
        let Some(mesh) = meshes.get_mut(id.0) else {
            return;
        };

        // **A surface that moves is the same triangles in new places**, and
        // the edges are traced from the triangles alone. Spec 0169.
        //
        // This is the one path that runs every frame, for water above all,
        // and tracing the edges of a sheet of 24,000 nodes was 4.9 ms of
        // the 6.5 that one upload cost: once here to decide the fit and
        // once again in `patch`. A mesh handed over with the list it was
        // handed last time has the edges it already has, and the compare
        // that says so is a memcmp against the pool.
        let was = mesh.first_index as usize;
        let same_triangles = data.indices.len() as u32 == mesh.index_count
            && pooled_indices[was..was + data.indices.len()] == data.indices[..];

        // **The edges are counted before the fit is decided**, because a
        // mesh with no more triangles than before can still have more
        // edges: a sheet folded into a box has the same count and shares
        // fewer sides. Spec 0153. Not asked when the triangles are the ones
        // already there, since then the count is the count it has.
        // **And the edges are not counted at all with no wireframe up**,
        // per spec 0170, since nothing is about to be written into their
        // range for the count to have to fit.
        let fits = data.indices.len() as u32 <= mesh.index_count
            && data.vertices.len() as u32 <= mesh.vertex_count
            && (same_triangles || !tracing || data.edges().len() as u32 <= mesh.edge_count);
        let put = Put {
            first_vertex: mesh.first_vertex,
            first_index: mesh.first_index,
            first_edge: mesh.first_edge,
            edge_count: mesh.edge_count,
            first_node: mesh.first_node,
            node_count: mesh.node_count,
            first_tri: mesh.first_tri,
        };

        let _ = (device, queue);

        // **A mesh that still fits is written over its own range.** Spec
        // 0107's out of scope says a mesh that grows takes a new range and
        // leaves its old one dead, and that is right for a mesh rebuilt
        // once. It is not right for one rebuilt every frame, and three
        // are: xanadu hands over the garden's pond, the baths' water and
        // the tesseract on every single frame, so appending would grow the
        // pool for as long as the game ran.
        let put = if fits {
            self.patch(put, data, same_triangles, tracing)
        } else {
            self.pool(data)
        };

        let Some(mesh) = self.meshes.get_mut(id.0) else {
            return;
        };

        mesh.first_vertex = put.first_vertex;
        mesh.first_index = put.first_index;
        mesh.first_edge = put.first_edge;
        mesh.edge_count = put.edge_count;
        mesh.first_node = put.first_node;
        mesh.node_count = put.node_count;
        mesh.first_tri = put.first_tri;
        mesh.index_count = data.indices.len() as u32;
        mesh.vertex_count = data.vertices.len() as u32;
        // **And whether its lines are older than its triangles.** Left
        // alone where the triangles did not change, since then whatever
        // was true of them still is. Spec 0170.
        if !same_triangles {
            mesh.edges_stale = !tracing;
        }
        mesh.bounds = data.bounds();
        mesh.boxy = data.is_box();
    }

    /// Appends a mesh's triangles and its own hierarchy to the pools, and
    /// says where each went.
    fn pool(&mut self, data: &MeshData) -> Put {
        let put = Put {
            first_vertex: self.pooled_vertices.len() as u32,
            first_index: self.pooled_indices.len() as u32,
            first_edge: self.pooled_edges.len() as u32,
            first_node: self.pooled_nodes.len() as u32,
            first_tri: self.pooled_tris.len() as u32,
            node_count: 0,
            edge_count: 0,
        };

        self.pooled_vertices.extend_from_slice(&data.vertices);
        self.pooled_indices.extend_from_slice(&data.indices);

        // and its edges, per spec 0153, which are a second reading of the
        // same triangles and so are built here beside them
        let edges = data.edges();
        let edge_count = edges.len() as u32;
        self.pooled_edges.extend_from_slice(&edges);

        // **The tree is built once here because a mesh does not move.**
        // What moves is the instance, and that is the top level's business.
        let (nodes, order) = Self::tree_of(data);
        let count = nodes.len() as u32;

        self.pooled_nodes.extend(std::iter::repeat_n(
            crate::bvh::Node::default(),
            nodes.len(),
        ));
        self.pooled_tris
            .extend(std::iter::repeat_n(0u32, order.len()));
        self.write_tree(
            put.first_node as usize,
            put.first_tri,
            put.first_index,
            nodes,
            order,
        );
        self.upload_pool(Pooled {
            vertices: put.first_vertex as usize * std::mem::size_of::<crate::mesh::Vertex>(),
            indices: put.first_index as usize * std::mem::size_of::<u32>(),
            edges: put.first_edge as usize * std::mem::size_of::<u32>(),
            nodes: put.first_node as usize * std::mem::size_of::<crate::bvh::Node>(),
            tris: put.first_tri as usize * std::mem::size_of::<u32>(),
        });

        Put {
            node_count: count,
            edge_count,
            ..put
        }
    }

    /// Writes a mesh's triangles over a range it already holds, and its
    /// hierarchy over its own if the new one still fits there.
    ///
    /// **A tree that no longer fits takes a new range and the old one is
    /// left dead.** That is the leak spec 0107 names, and here it is
    /// bounded rather than per frame: a mesh handed over again with the same
    /// triangle count builds a tree of about the same size, so this is the
    /// exception rather than the rule. `an_updated_mesh_does_not_grow_the_
    /// pools_for_ever` is what holds that.
    fn patch(&mut self, put: Put, data: &MeshData, same_triangles: bool, tracing: bool) -> Put {
        let (v, i) = (put.first_vertex as usize, put.first_index as usize);

        self.pooled_vertices[v..v + data.vertices.len()].copy_from_slice(&data.vertices);

        if !same_triangles {
            self.pooled_indices[i..i + data.indices.len()].copy_from_slice(&data.indices);
        }

        // **The edges are written here and asked to fit by `update_mesh`**,
        // per spec 0153, so a mesh rebuilt every frame traces what it is
        // now rather than what it was when it was made. Spec 0169 leaves
        // both out where the triangles handed over are the ones already in
        // the pool: the trace reads the index list and nothing else, so it
        // would write back what it just read.
        // **And not at all with no wireframe up**, per spec 0170: a mesh
        // whose trace is left undone is marked for it and traced when one
        // is asked for.
        let traced = !same_triangles && tracing;
        let edge_count = if traced {
            let edges = data.edges();
            let e = put.first_edge as usize;

            self.pooled_edges[e..e + edges.len()].copy_from_slice(&edges);

            edges.len() as u32
        } else {
            put.edge_count
        };

        // **The nodes are asked whether they fit and the triangle order is
        // not**, because the order is one number a triangle and `fits` has
        // already said this mesh has no more triangles than its range was
        // built for. The nodes are a different count: a tree over the same
        // number of boxes in different places can need more of them.
        let (nodes, order) = Self::tree_of(data);
        // kept before the tree is handed over, for the ranges written below
        let grew = nodes.len() as u32 > put.node_count;
        let these_nodes = nodes.len();
        let these_tris = order.len();
        let out = if !grew {
            let at = put.first_node as usize;

            self.write_tree(at, put.first_tri, put.first_index, nodes, order);

            Put {
                node_count: put.node_count,
                edge_count,
                ..put
            }
        } else {
            let first_node = self.pooled_nodes.len() as u32;
            let first_tri = self.pooled_tris.len() as u32;

            // **And a quarter more than it needs**, per spec 0169, because
            // the count wobbles with the surface and a range given back is
            // a range lost.
            //
            // A tree over the same triangles in new places can want a
            // different number of boxes, and the baths' water wanted a
            // handful more most frames: 345 regrows in eight seconds, each
            // one abandoning its range, appending another, and sending the
            // whole pool of 8.8 million nodes back to the card. That is the
            // 26 ms frame in a room that otherwise costs four.
            self.pooled_nodes.extend(std::iter::repeat_n(
                crate::bvh::Node::default(),
                room_for_a_tree(nodes.len()),
            ));
            self.pooled_tris
                .extend(std::iter::repeat_n(0u32, order.len()));
            self.write_tree(
                first_node as usize,
                first_tri,
                put.first_index,
                nodes,
                order,
            );

            Put {
                first_node,
                first_tri,
                node_count: self.pooled_nodes.len() as u32 - first_node,
                edge_count,
                ..put
            }
        };

        // **This mesh's own ranges, rather than the whole pool.**
        //
        // `upload_pool` writes every vertex, index, node and triangle in the
        // building, and this is the one path that runs per frame: xanadu
        // hands over the pond, the baths' water and the tub every frame, so
        // the whole pool went onto the card three times a frame to change
        // three surfaces. On 2026-11-17 that was 2535 of 3471 samples of the
        // arcade's main thread, which is most of what it was doing.
        //
        // The ranges are exactly what was written above: a mesh's vertices
        // and indices, and its tree where the tree fitted. Every offset is a
        // whole item and the smallest item is four bytes, so the alignment
        // `write_buffer` asks for comes out of the layout rather than being
        // arranged for.
        //
        // **A tree that outgrew its place still goes the long way.** It is
        // appended, so the pools are longer than the buffers know and one of
        // them may have to be made again. That is `upload_pool`'s job and
        // the thing it marks `trace_stale` for.
        if grew {
            self.upload_pool(Pooled {
                vertices: v * std::mem::size_of::<crate::mesh::Vertex>(),
                indices: i * std::mem::size_of::<u32>(),
                edges: put.first_edge as usize * std::mem::size_of::<u32>(),
                nodes: out.first_node as usize * std::mem::size_of::<crate::bvh::Node>(),
                tris: out.first_tri as usize * std::mem::size_of::<u32>(),
            });
        } else {
            let queue = &self.queue;

            write_range(
                queue,
                &self.pool_vertices,
                &self.pooled_vertices,
                v,
                data.vertices.len(),
            );
            // **And the two the triangles decide are left where they
            // are when the triangles have not changed**, per spec 0169.
            // Nothing above wrote to either, so a write here would carry
            // what is already on the card back onto it: for the baths'
            // water that is half a megabyte a frame of each.
            if !same_triangles {
                write_range(
                    queue,
                    &self.pool_indices,
                    &self.pooled_indices,
                    i,
                    data.indices.len(),
                );
            }

            if traced {
                write_range(
                    queue,
                    &self.pool_edges,
                    &self.pooled_edges,
                    put.first_edge as usize,
                    out.edge_count as usize,
                );
            }
            write_range(
                queue,
                &self.pool_nodes,
                &self.pooled_nodes,
                put.first_node as usize,
                these_nodes,
            );
            write_range(
                queue,
                &self.pool_tris,
                &self.pooled_tris,
                put.first_tri as usize,
                these_tris,
            );
        }

        out
    }

    /// A box round each of a mesh's triangles, and the hierarchy over them.
    fn tree_of(data: &MeshData) -> (Vec<crate::bvh::Node>, Vec<u32>) {
        let boxes: Vec<crate::collision::Aabb> = data
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|face| {
                let mut least = glam::Vec3::splat(f32::MAX);
                let mut most = glam::Vec3::splat(f32::MIN);

                for corner in face {
                    let at = glam::Vec3::from(data.vertices[*corner as usize].position);

                    least = least.min(at);
                    most = most.max(at);
                }

                crate::collision::Aabb::new(least, most)
            })
            .collect();

        crate::bvh::build(&boxes)
    }

    /// Traces every mesh whose edges are older than its triangles, per spec
    /// 0170, and puts them where the wireframe pass will look.
    ///
    /// **From the index pool and not from a `MeshData`**, because the
    /// renderer never kept one: what a mesh holds is the range it was
    /// written into, which is the same list the trace reads.
    ///
    /// A trace that still fits its range is written over it. One that does
    /// not takes a new range at the end, the way a tree that outgrew its
    /// own does, and the old one is left where it is.
    fn trace_what_was_left(&mut self) {
        let stale: Vec<usize> = self
            .meshes
            .iter()
            .enumerate()
            .filter(|(_, mesh)| mesh.edges_stale)
            .map(|(n, _)| n)
            .collect();

        for n in stale {
            let mesh = &self.meshes[n];
            let (at, count) = (mesh.first_index as usize, mesh.index_count as usize);
            let edges = crate::mesh::edges_of(&self.pooled_indices[at..at + count]);
            let fits = edges.len() as u32 <= mesh.edge_count;
            let first_edge = if fits {
                mesh.first_edge
            } else {
                self.pooled_edges.len() as u32
            };

            if fits {
                let e = first_edge as usize;

                self.pooled_edges[e..e + edges.len()].copy_from_slice(&edges);
            } else {
                self.pooled_edges.extend_from_slice(&edges);
            }

            let mesh = &mut self.meshes[n];

            mesh.first_edge = first_edge;
            mesh.edge_count = edges.len() as u32;
            mesh.edges_stale = false;

            let put = Pooled {
                vertices: self.meshes[n].first_vertex as usize
                    * std::mem::size_of::<crate::mesh::Vertex>(),
                indices: at * std::mem::size_of::<u32>(),
                edges: first_edge as usize * std::mem::size_of::<u32>(),
                nodes: self.meshes[n].first_node as usize * std::mem::size_of::<crate::bvh::Node>(),
                tris: self.meshes[n].first_tri as usize * std::mem::size_of::<u32>(),
            };

            if fits {
                let queue = &self.queue;

                write_range(
                    queue,
                    &self.pool_edges,
                    &self.pooled_edges,
                    first_edge as usize,
                    edges.len(),
                );
            } else {
                self.upload_pool(put);
            }
        }
    }

    /// Writes a tree into the pools at a place, shifting what it names.
    ///
    /// **A leaf's `first` is an index into this mesh's own order and a
    /// branch's is a node of its own tree**, so both move by where that
    /// tree landed. The left child stays the node after its parent, which
    /// it is because a subtree is written whole.
    fn write_tree(
        &mut self,
        at: usize,
        first_tri: u32,
        first_index: u32,
        nodes: Vec<crate::bvh::Node>,
        order: Vec<u32>,
    ) {
        let first_triangle = first_index / 3;

        for (n, mut node) in nodes.into_iter().enumerate() {
            node.first += if node.is_leaf() { first_tri } else { at as u32 };
            self.pooled_nodes[at + n] = node;
        }

        for (n, tri) in order.into_iter().enumerate() {
            self.pooled_tris[first_tri as usize + n] = tri + first_triangle;
        }
    }

    /// And puts the pool on the card, growing the buffers when it has to.
    ///
    /// **A pool that grew leaves the tracer's bind group naming the buffer
    /// that is gone**, so this marks it and the lens pass makes it again.
    fn upload_pool(&mut self, from: Pooled) {
        let vertices: &[u8] = bytemuck::cast_slice(&self.pooled_vertices);
        let indices: &[u8] = bytemuck::cast_slice(&self.pooled_indices);
        let mut pooling = self.pooling;

        let mut moved = refill(
            &self.device,
            &self.queue,
            &mut self.pool_vertices,
            vertices,
            Refill {
                label: "Mesh Pool Vertices",
                usage: POOL_VERTICES,
                from: from.vertices,
            },
            &mut pooling,
        );

        moved |= refill(
            &self.device,
            &self.queue,
            &mut self.pool_indices,
            indices,
            Refill {
                label: "Mesh Pool Indices",
                usage: POOL_INDICES,
                from: from.indices,
            },
            &mut pooling,
        );

        let edges: &[u8] = bytemuck::cast_slice(&self.pooled_edges);

        moved |= refill(
            &self.device,
            &self.queue,
            &mut self.pool_edges,
            edges,
            Refill {
                label: "Mesh Pool Edges",
                usage: POOL_INDICES,
                from: from.edges,
            },
            &mut pooling,
        );

        let nodes: &[u8] = bytemuck::cast_slice(&self.pooled_nodes);
        let tris: &[u8] = bytemuck::cast_slice(&self.pooled_tris);

        moved |= refill(
            &self.device,
            &self.queue,
            &mut self.pool_nodes,
            nodes,
            Refill {
                label: "Mesh Pool Nodes",
                usage: STORAGE,
                from: from.nodes,
            },
            &mut pooling,
        );
        moved |= refill(
            &self.device,
            &self.queue,
            &mut self.pool_tris,
            tris,
            Refill {
                label: "Mesh Pool Triangles",
                usage: STORAGE,
                from: from.tris,
            },
            &mut pooling,
        );

        self.pooling = pooling;
        self.trace_stale |= moved;
        self.hand_the_staging_back();
    }

    /// What the mesh pool has cost since this renderer was made. See
    /// [`Pooling`] and spec 0149.
    pub fn pooling(&self) -> Pooling {
        self.pooling
    }

    /// Every pair of drawn faces in this frame that share a plane and are both
    /// on show, per spec 0048.
    ///
    /// This is the one fault in this building that a list of colliders cannot
    /// find, because fighting is a drawing fault and the colliders are not the
    /// drawing. So it reads the frame: each instance's mesh box put through its
    /// transform, every pair compared, and the pairs some third box covers
    /// thrown away.
    ///
    /// It compares every instance with every other, which is a key press and
    /// not a frame. Instances turned off the axes are counted and left out
    /// rather than measured loose; see [`coplanar::world_box`].
    pub fn fighting_faces(&self, scene: &Scene) -> coplanar::Fights {
        let mut boxes = Vec::new();
        let mut turned = 0;

        let mut shaped = 0;

        for (mesh, _, _, _, instances) in scene.batches(false) {
            let Some(gpu) = self.meshes.get(mesh.0) else {
                continue;
            };

            // a mesh whose box is not its faces has nothing to say here, and
            // what it says instead is loud: see `MeshData::is_box`
            if !gpu.boxy {
                shaped += instances.len();
                continue;
            }

            for instance in instances {
                let model = instance.matrix();

                match coplanar::world_box(model, gpu.bounds) {
                    Some(world) => boxes.push(world),
                    None => turned += 1,
                }
            }
        }

        coplanar::Fights::of(boxes, turned, shaped, &self.looking())
    }

    /// What this camera's depth buffer can tell apart, per spec 0048.
    pub fn looking(&self) -> crate::renderer::depth::Depth {
        crate::renderer::depth::Depth::of(&self.camera)
    }

    /// Asks for one coplanar check on the next frame drawn, per spec 0048.
    ///
    /// One frame and not every frame, because it compares every drawn instance
    /// with every other. The answer goes in the log and stays in
    /// [`Renderer::fights`], so a game can outline the patches the frame after
    /// and see where the speckle is rather than read coordinates.
    ///
    /// Give it a `body` and it also fills out from the camera to find where
    /// that body could be, per spec 0049, and throws out every pair nobody can
    /// get in front of. Without one the report is every pair, which in the
    /// arcade is 221 and mostly the tops of ceilings.
    ///
    /// The fill goes over the frame's own drawn boxes and not over the game's
    /// colliders, which is worth saying because the colliders look like the
    /// better list. A ceiling you cannot walk into does not need a collider and
    /// the arcade's hall has none, so a fill over colliders climbs out through
    /// the ceiling and the filter keeps the very faces it was meant to drop.
    /// What is drawn has every ceiling in it, because a room with no ceiling
    /// drawn is a room you can see the sky through.
    pub fn check_fighting_faces(&mut self, body: Option<crate::reach::Body>) {
        self.asked_fights = true;
        self.body = body;
    }

    /// What the last check found, per spec 0048. Empty until one is asked for.
    pub fn fights(&self) -> &coplanar::Fights {
        &self.fights
    }

    /// Runs an owed check and says what it found.
    fn answer_fights(&mut self, scene: &Scene) {
        if !self.asked_fights {
            return;
        }

        self.asked_fights = false;
        let found = self.fighting_faces(scene);
        let every = found.fights.len();

        self.fights = match self.body.take() {
            Some(body) => {
                let mut world = crate::collision::Aabb::empty();

                for box_ in &found.boxes {
                    world = world.union(box_);
                }

                // pulled in around the camera until it is a fill that can be
                // built. Handed the whole drawn world it refused and came
                // back empty, and an empty reach keeps every pair rather than
                // none: the narrowing this body is for became a no-op without
                // saying so. See `reach::fillable`.
                let within = crate::reach::Reach::fillable(
                    world.expanded(glam::Vec3::splat(1.0)),
                    self.camera.position,
                    crate::reach::STEP,
                );
                let reach = crate::reach::Reach::found(
                    self.camera.position,
                    body,
                    &found.boxes,
                    within,
                    crate::reach::STEP,
                );
                let kept = found.only_seen_from(&reach);

                log::info!(
                    "a body can be in {} cells of {:.2} over {:.0} by {:.0} by {:.0}, and {} of {} fighting pairs are in front of one",
                    reach.cells(),
                    reach.step(),
                    within.size().x,
                    within.size().y,
                    within.size().z,
                    kept.fights.len(),
                    every
                );
                kept
            }
            None => found,
        };

        let report = &self.fights;

        if report.fights.is_empty() {
            log::info!(
                "no two drawn faces share a plane in the open, over {} boxes, with {} turned off the axes and {} not box shaped, neither measured",
                report.boxes.len(),
                report.turned,
                report.shaped
            );
            return;
        }

        log::warn!(
            "{} pairs of drawn faces share a plane in the open, over {} boxes, with {} turned off the axes and {} not box shaped, neither measured",
            report.fights.len(),
            report.boxes.len(),
            report.turned,
            report.shaped
        );

        // the biggest handful and not all of them. The list is sorted by how
        // much patch there is, a building gives a couple of hundred, and a
        // report nobody reads is a check nobody ran. The rest are outlined in
        // the game, where the ones you cannot get to never show.
        for fight in report.fights.iter().take(SAID) {
            log::warn!("  {}", fight);
        }

        if report.fights.len() > SAID {
            log::warn!(
                "  and {} smaller, which are outlined rather than written out",
                report.fights.len() - SAID
            );
        }
    }

    /// What the shadow map covers. A world bigger than this gets no shadows
    /// outside it, per spec 0015; smaller bounds give sharper shadows.
    pub fn set_scene_bounds(&mut self, bounds: Aabb) {
        self.scene_bounds = bounds;
    }

    /// Whether the contact march runs. On by default; a game with nothing
    /// resting on anything can save the work. See spec 0029.
    pub fn set_contact_shadows(&mut self, on: bool) {
        self.contact_shadows = on;
    }

    /// Whether each pass leaves out what it cannot see. Spec 0057.
    pub fn set_culling(&mut self, on: bool) {
        self.culling = on;
    }

    /// Whether the picture leaves out kept runs that a wall hides. Spec
    /// 0061.
    ///
    /// Off by default: it costs a pass over the boxes and a buffer read, and
    /// saves nothing at all in a scene where nothing stands in front of
    /// anything. The game knows which it has and the engine cannot.
    pub fn set_occluding(&mut self, on: bool) {
        self.occluding = on;

        if on && self.asking.is_none() {
            self.asking = Some(hidden::Asking::new(&self.device));
        }

        if on && self.box_mesh.is_none() {
            self.box_mesh = Some(self.add_mesh(&crate::mesh::MeshData::cube()));
        }
    }

    pub fn occluding(&self) -> bool {
        self.occluding
    }

    pub fn culling(&self) -> bool {
        self.culling
    }

    pub fn contact_shadows(&self) -> bool {
        self.contact_shadows
    }

    pub fn scene_bounds(&self) -> Aabb {
        self.scene_bounds
    }

    /// Hides the pointer and pins it, so turning does not stop at the screen
    /// edge. If the platform refuses, this says so and leaves the cursor
    /// visible: raw mouse motion arrives either way, so looking around still
    /// works.
    pub fn set_cursor_locked(&mut self, locked: bool) -> bool {
        let mode = if locked {
            winit::window::CursorGrabMode::Locked
        } else {
            winit::window::CursorGrabMode::None
        };

        // a renderer with no window has no cursor to lock either, per spec
        // 0062: a picture test asks for nothing of the sort, and a game
        // always has one
        let Some(window) = self.window.as_ref() else {
            return false;
        };
        let grabbed = match window.set_cursor_grab(mode) {
            Ok(()) => true,
            Err(e) if locked => {
                // some platforms only confine the cursor, which is close enough
                match window.set_cursor_grab(winit::window::CursorGrabMode::Confined) {
                    Ok(()) => true,
                    Err(_) => {
                        log::warn!("could not lock the cursor: {}", e);
                        false
                    }
                }
            }
            Err(_) => false,
        };

        window.set_cursor_visible(!locked || !grabbed);
        self.cursor_locked = locked && grabbed;
        self.cursor_locked
    }

    pub fn cursor_locked(&self) -> bool {
        self.cursor_locked
    }

    pub fn camera(&self) -> &Camera {
        &self.camera
    }

    /// Games move the camera through this. It takes effect on the next frame.
    pub fn set_camera(&mut self, camera: Camera) {
        self.camera = camera;
        let (across, down) = self.in_points();
        self.camera.set_viewport(across, down);
    }

    pub(crate) fn resize(&mut self, new_size: winit::dpi::PhysicalSize<u32>) {
        // A minimized window reports a zero size, which a surface cannot be configured with.
        if new_size.width == 0 || new_size.height == 0 {
            return;
        }
        log::info!("drawing {} by {}", new_size.width, new_size.height);
        self.config.width = new_size.width;
        self.config.height = new_size.height;
        if let Some(surface) = &self.surface {
            surface.configure(&self.device, &self.config);
        }
        self.rescaled();
        self.depth = depth::DepthTexture::new(
            &self.device,
            self.config.width,
            self.config.height,
            self.depth.samples,
        );
        self.colour = multisampled(
            &self.device,
            self.config.width,
            self.config.height,
            self.drawn,
            self.depth.samples,
        );
        self.cloud_small = marched_small(
            &self.device,
            self.config.width,
            self.config.height,
            self.drawn,
        );
        // the old view died with the old texture, and the march reads through
        // this one
        self.scene_depth_bind_group =
            scene_depth_group(&self.device, &self.scene_depth_layout, &self.depth);
        self.text_brush
            .resize_view(self.width(), self.height(), &self.queue);
        self.plain_brush
            .resize_view(self.width(), self.height(), &self.queue);
    }

    /// Everything that is measured in points rather than pixels, said again.
    /// Spec 0142.
    ///
    /// **Its own step, because the scale moves on its own.** A window dragged
    /// to a monitor with a different scale gets a new surface size and a new
    /// scale, which `resize` covers; a display whose scale the player changes
    /// under a window that stays the size it was gets only the second. Both
    /// paths end here, so neither has its own copy of what the scale touches.
    ///
    /// The brushes' views are not here: those are the target's pixels, which
    /// is a surface size and not a scale.
    pub(crate) fn rescaled(&mut self) {
        self.queue.write_buffer(
            &self.screen_buffer,
            0,
            bytemuck::cast_slice(&screen_size(&self.config, self.scale_factor())),
        );
        let (across, down) = self.in_points();
        self.camera.set_viewport(across, down);
    }

    pub fn render(&mut self, scene: &Scene, geometry: &Geometry, text_renderer: &TextRenderer) {
        // before anything is asked of the surface, so a frame that turns out
        // not to draw still answers a check that was owed
        self.answer_fights(scene);

        // **Timed, because this is where a frame waits.** Asking for the
        // next surface texture blocks until the display hands one back, so a
        // frame measured around this call reports the display's pace and not
        // the engine's: every scene this machine can draw inside a frame
        // comes out at exactly one frame, however little it cost. Spec 0056.
        let asking = Instant::now();
        // a renderer with no window draws through `picture` instead, per
        // spec 0062
        let Some(surface) = self.surface.as_ref() else {
            return;
        };
        let got = surface.get_current_texture();

        self.waited = asking.elapsed().as_secs_f32();

        let asked = Asked::at(&got);

        if asked.reconfigure {
            if let Some(surface) = &self.surface {
                surface.configure(&self.device, &self.config);
            }
        }
        if asked.complain {
            log::error!("Failed to acquire surface texture: {:?}", got);
        }

        let frame = match got {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            _ => {
                // Nothing will be drawn this frame, and the frame has already
                // staged its uploads: every `write_buffer` since the last
                // submit is sitting in wgpu's staging, and staging only comes
                // back when something is submitted. Returning without
                // submitting keeps all of it, for ever.
                //
                // Which is what a window behind another window did. Nothing
                // presents, so nothing waits on a vsync either and the loop
                // runs as fast as the machine will go: the arcade staged three
                // water surfaces a frame at some thousands of frames a second
                // and grew by the better part of half a gigabyte a second. It
                // reached a hundred and sixty-six gigabytes and took the
                // machine down with it, four times over six days, because it
                // only ever happened while the window was not being looked at.
                //
                // An empty submit is the whole of the fix. It costs nothing and
                // it hands the staging back.
                if asked.must_flush() {
                    self.queue.submit([]);
                }

                return;
            }
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.drawn),
            ..Default::default()
        });

        // **The mirrors first, which is why they are pushed rather than
        // drawn by the game.** Spec 0091: `before_frame` has the renderer
        // and no scene and `draw` has the scene and no renderer, so this is
        // the only place in the frame that holds both.
        //
        // Before the screen pass, because the glass wears what came out.
        // A mirror facing a mirror shows the other filled earlier in this
        // same call, from the camera that can actually see it: spec 0095.
        self.fill_the_mirrors(scene, geometry);

        self.draw_into(&view, scene, geometry, Frame::Screen(text_renderer));
        self.queue.present(frame);
    }

    /// Draws one frame and hands back its pixels, for a picture test. Spec
    /// 0062.
    ///
    /// Rgba8, row by row, with the padding a copy to a buffer needs taken
    /// out again, so what comes back is what a person would see.
    /// Writes every kept run into a buffer of its own, and only when the
    /// runs have changed. Spec 0063.
    ///
    /// **This is the whole point of the spec.** A world that stands still
    /// is written once and drawn out of what was written, however many
    /// frames go by and wherever the eye goes. What makes that possible is
    /// that a kept instance is stored relative to its run's middle, so
    /// nothing in this buffer depends on where anybody is standing.
    ///
    /// The whole buffer is written again when anything changes rather than
    /// the one run that did. A run is kept and dropped far less often than
    /// it is drawn, and a free list that packs runs into the gaps left by
    /// dropped ones is a thing to write when something needs it.
    fn lay_out_what_is_kept(&mut self, holding: &[&crate::renderer::scene::Keeping]) {
        let built: Vec<(u64, u64)> = holding
            .iter()
            .map(|keeping| (keeping.id, keeping.version))
            .collect();

        if built == self.kept_built {
            return;
        }

        // **Nothing is gathered up first.** Spec 0070: this used to
        // concatenate every run into one `Vec` so that one `write_buffer`
        // could send the lot, which at eight million instances is 544 MB
        // held for the length of one call and one of the four copies a run
        // lived in while it was being kept. Each run knows its own base,
        // per spec 0063, so each writes itself there: one call a run
        // rather than one a frame, and nothing in between.
        // **What a buffer on this device holds, which is where a scene
        // stops.** Spec 0069.
        let fits = (self.device.limits().max_buffer_size / Instance::SIZE) as usize;
        let lengths: Vec<usize> = holding
            .iter()
            .map(|keeping| keeping.instances.len())
            .collect();
        let (drawn, turned) = what_fits(&lengths, fits);

        let (bases, taken) = where_they_lie(&lengths[..drawn]);

        self.kept_homes.clear();

        for (n, keeping) in holding.iter().enumerate().take(drawn) {
            self.kept_homes.insert(
                keeping.id,
                culling::Home {
                    base: bases[n],
                    // nought is the entry that adds nothing, so a run's own
                    // entry is one past its place in this list
                    standing: n as u32 + 1,
                },
            );
        }

        self.turned_away = turned;

        // once, with the number, the way spec 0020 says what the lamp cap
        // refused. The renderer says it rather than `Scene`, which is
        // where every other cap's line lives, because the renderer is what
        // knows how big a buffer this device gives and it holds the scene
        // by shared reference.
        if turned > 0 && !self.said_what_did_not_fit {
            self.said_what_did_not_fit = true;

            log::warn!(
                "a scene kept {} more instances than the {} a buffer holds on this device, so \
                 that many are not being drawn. The runs are left out whole and in the order \
                 they were kept; see spec 0069",
                turned,
                fits
            );
        }

        let wanted = taken as u64 * Instance::SIZE;
        let most = self.device.limits().max_buffer_size;

        if let Some(size) = instance_room(self.kept_buffer.size(), wanted, most) {
            self.kept_buffer = create_buffer(&self.device, size, wgpu::BufferUsages::VERTEX);
        }

        // the buffer exists before anything is written into it, which is
        // why this is a second pass over the same runs rather than one
        for keeping in holding.iter().take(drawn) {
            let Some(home) = self.kept_homes.get(&keeping.id) else {
                continue;
            };

            if keeping.instances.is_empty() {
                continue;
            }

            self.queue.write_buffer(
                &self.kept_buffer,
                home.base as u64 * Instance::SIZE,
                bytemuck::cast_slice(&keeping.instances),
            );
        }

        self.kept_built = built;

        log::info!(
            "{} kept instances in {} runs, written again",
            taken,
            holding.len()
        );
    }

    /// Writes where each kept run stands this frame, which is its middle
    /// with the eye taken off. Spec 0063.
    ///
    /// This is all the CPU sends for a world that is standing still: four
    /// numbers a run rather than sixty eight bytes an instance.
    fn say_where_they_stand(
        &mut self,
        holding: &[&crate::renderer::scene::Keeping],
        eye: glam::Vec3,
    ) {
        let stride = self.standing_stride;
        let wanted = stride * (holding.len() as u64 + 1);

        if wanted > self.standing_buffer.size() {
            self.standing_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Standing"),
                size: wanted,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.camera_bind_group = standing_bind_group(
                &self.device,
                &self.camera_bind_group_layout,
                &self.camera_buffer,
                &self.standing_buffer,
            );
        }

        // one write rather than one a run, since a dynamic offset wants
        // them a stride apart and the gaps between are never read
        let mut table = vec![0u8; wanted as usize];

        for (n, keeping) in holding.iter().enumerate() {
            let at = keeping.round.at - eye;
            let entry = [at.x, at.y, at.z, 0.0];
            let at = (n as u64 + 1) * stride;

            table[at as usize..at as usize + STANDING as usize]
                .copy_from_slice(bytemuck::cast_slice(&entry));
        }

        self.queue.write_buffer(&self.standing_buffer, 0, &table);
    }

    /// Draws one frame of a run into the picture texture and leaves it
    /// there. Spec 0085.
    ///
    /// **A run has to draw every frame, not only the one it keeps.** A
    /// picture used to take all its steps and draw once at the end, which
    /// is right for the pixels and wrong for everything a frame leaves
    /// behind: the `load` example puts up what the last frame cost and
    /// every picture of it read nought draws and nought triangles, because
    /// no frame had been drawn to count.
    pub fn drew(&mut self, scene: &Scene, geometry: &Geometry, text_renderer: &TextRenderer) {
        self.ready_to_picture();

        // Taken out and put back, so the view can be borrowed while
        // `draw_into` has the renderer.
        let Some(into) = self.picture_into.take() else {
            return;
        };
        self.fill_the_mirrors(scene, geometry);
        self.draw_into(&into.view, scene, geometry, Frame::Screen(text_renderer));
        self.picture_into = Some(into);
    }

    /// Draws every mirror this scene hung into the target it wears, before
    /// the frame that will show them. Spec 0091.
    ///
    /// **Called by both `render` and `drew`, which is the whole reason it
    /// is a function.** It lived inside `render` first, so a picture drew no
    /// mirrors at all: xanadu's hall of mirrors came out as ten black
    /// rectangles in a lit room, and the film and the clip would have
    /// published that. The two paths are the same frame by spec 0062, and
    /// this is part of the frame.
    fn fill_the_mirrors(&mut self, scene: &Scene, geometry: &Geometry) {
        for (target, behind) in in_what_order(&self.camera, scene.mirrors()) {
            self.draw_to(target, &behind, scene, geometry);
        }
    }

    /// Hands back what `drew` last drew, as pixels.
    ///
    /// Nothing drawn yet is a picture with no pixels, which is what
    /// `looks_right_within` already refuses by name.
    pub fn read_back(&mut self) -> Picture {
        let Some(into) = self.picture_into.take() else {
            return Picture {
                width: self.config.width,
                height: self.config.height,
                pixels: Vec::new(),
            };
        };

        let (width, height) = into.size;
        let row = width * 4;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Picture Encoder"),
            });

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &into.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &into.read,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(into.padded),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(std::iter::once(encoder.finish()));

        let landed = Arc::new(AtomicBool::new(false));
        let told = landed.clone();

        into.read
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |got| {
                told.store(got.is_ok(), Ordering::Release);
            });

        // waited for rather than polled around: a picture test has nothing
        // else to do, and a frame that never lands is a test that hangs
        // rather than a test that passes
        let _ = self.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        });

        let mut pixels = Vec::with_capacity((row * height) as usize);

        if landed.load(Ordering::Acquire) {
            if let Ok(got) = into.read.slice(..).get_mapped_range() {
                for line in 0..height {
                    let from = (line * into.padded) as usize;

                    pixels.extend_from_slice(&got[from..from + row as usize]);
                }
            }
        }

        into.read.unmap();
        self.picture_into = Some(into);

        Picture {
            width,
            height,
            pixels,
        }
    }

    /// Draws one frame and hands it back, which is what a picture test
    /// wants and what a film wants of every frame.
    pub fn picture(
        &mut self,
        scene: &Scene,
        geometry: &Geometry,
        text_renderer: &TextRenderer,
    ) -> Picture {
        self.drew(scene, geometry, text_renderer);

        self.read_back()
    }

    /// Makes the texture and the buffer a picture goes through, when there
    /// is not already a pair the right size.
    fn ready_to_picture(&mut self) {
        let (width, height) = (self.config.width, self.config.height);

        if matches!(&self.picture_into, Some(into) if into.size == (width, height)) {
            return;
        }

        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Picture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[self.drawn],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.drawn),
            ..Default::default()
        });

        // a copy to a buffer wants its rows on 256 bytes, which is not what
        // a picture is, so the padding comes off on the way out
        let padded = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let read = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Picture Read"),
            size: (padded * height) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        self.picture_into = Some(PictureInto {
            size: (width, height),
            texture,
            view,
            read,
            padded,
        });
    }

    /// Draws one frame into a view, which is a surface's texture for a game
    /// and a texture of its own for a picture test. Spec 0062.
    ///
    /// Everything between the two is the same code, because a picture of a
    /// frame drawn some other way would be a picture of something nobody
    /// plays.
    fn draw_into(
        &mut self,
        view: &wgpu::TextureView,
        scene: &Scene,
        geometry: &Geometry,
        frame: Frame,
    ) {
        let mut counted = Counted::default();

        self.queue.write_buffer(
            &self.camera_buffer,
            0,
            bytemuck::cast_slice(&[SceneUniform::new(
                &self.camera,
                &scene.light,
                scene.point_lights(),
                scene.spot_lights(),
                &self.scene_bounds,
                self.contact_shadows,
                TheAir {
                    ball: scene.ball_of_air(),
                    about: scene.the_air_about_you(),
                },
            )]),
        );
        self.queue.write_buffer(
            &self.point_faces_buffer,
            0,
            bytemuck::cast_slice(&point_faces(scene.point_lights(), self.camera.position)),
        );
        self.upload_geometry(geometry);

        // Whether anything is set in the plain face this frame, so a game
        // that never names one does not pay a draw call for it. Spec 0106
        // claims such a game draws what it always drew, and the engine's own
        // `load` example reports its draw count on screen: it went from four
        // to five the day the second brush went in, which is that claim
        // being wrong by one.
        let mut plain_wanted = false;

        if let Frame::Screen(text_renderer) = frame {
            // Read before the brushes are borrowed, per spec 0142.
            let scale = self.scale_factor();

            // One brush a face, each given only its own lines. A brush handed
            // nothing still has to be queued, or it keeps last frame's.
            for (face, brush) in [
                (Face::Arcade, &mut self.text_brush),
                (Face::Plain, &mut self.plain_brush),
            ] {
                let sections: Vec<Section> = text_renderer
                    .render_texts
                    .iter()
                    .filter(|text| text.face == face)
                    .map(|text| text_section(text, scale))
                    .collect();

                if face == Face::Plain {
                    plain_wanted = !sections.is_empty();
                }

                // **Each line offered on its own first, so the atlas is full
                // before the frame that draws it.** `glyph_brush` gathers the
                // glyphs it has been queued by walking a map keyed by a hash
                // of each section, and that hash is seeded per process, so
                // several sections at once reach the glyph cache in an order
                // that differs from one run to the next. They are then
                // deduplicated in that order and land in different slots: the
                // same text came out as eight different atlases in eight
                // processes, 38 rows against 43, and the letters' edges moved
                // by a level or two of grey wherever two runs disagreed. It is
                // what made xanadu's clip and `load`'s refilm every time.
                //
                // One section is one entry, so there is no order to get wrong.
                // Queueing them singly settles every glyph into the atlas in a
                // fixed order, and the real queue below then inserts nothing
                // and cannot be made to differ. Eight processes, one atlas.
                //
                // **Every frame, not once at startup.** `load` draws its
                // counts as they change, so a variant nobody has seen arrives
                // mid-run and puts the order back in play.
                //
                // The knob for this is `section_hasher`, which would say it in
                // one line. It changes the builder's type and so is not in
                // `wgpu_text`'s delegating macro, and its `BrushBuilder` keeps
                // its inner builder private, so the engine cannot reach it.
                // Spec 0084.
                if sections.len() > 1 {
                    for section in &sections {
                        if let Err(e) = brush.queue(&self.device, &self.queue, [section]) {
                            log::error!("Failed to warm the text atlas: {}", e);
                        }
                    }
                }

                if let Err(e) = brush.queue(&self.device, &self.queue, &sections) {
                    log::error!("Failed to queue text: {}", e);
                }
            }
        }

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Renderer Encoder"),
            });

        // **The pair the last frame wrote, resolved in this frame's
        // encoder.** Spec 0065: resolving it in the same submission that
        // wrote it gave back an end tick the GPU had not written yet, so
        // index 1 held the frame before's and the pair came out backwards.
        // A backwards pair is thrown away, which is why the GPU column was
        // blank on every frame fast enough to matter.
        if let Some(timing) = self.timing.as_mut() {
            if timing.waiting != 0 && !timing.reading {
                encoder.resolve_query_set(&timing.set, 0..Timing::QUERIES, &timing.resolved, 0);
                encoder.copy_buffer_to_buffer(&timing.resolved, 0, &timing.read, 0, Timing::BYTES);
                timing.copied = timing.waiting;
                timing.waiting = 0;
            }
        }

        // the light sees translucent things as solid, because a shadow map
        // holds a depth and has nowhere to put an alpha. It does not see a
        // glowing thing at all, per spec 0039.
        let drawn = self.upload_instances(scene, &frame);
        let outlines = self.upload_outlines(scene);

        // and spec 0153's one colour, on the frames that ask for it. A
        // wireframe is held for a few seconds at a time, so this writes
        // sixteen bytes on those frames and nothing on the rest.
        if let Some(ink) = scene.wireframing() {
            self.queue
                .write_buffer(&self.ink_buffer, 0, bytemuck::cast_slice(&ink.to_array()));
        }

        // **And whatever was rebuilt while nobody was tracing is traced
        // now**, per spec 0170. A game hands its meshes over before it
        // builds the frame, so the answer `update_mesh` had was the frame
        // before this one: on the frame the key goes down it was no, and
        // what that leaves is a handful of surfaces carrying the lines of
        // an older shape. The scan is over the meshes and not their
        // triangles, and only what is marked is traced.
        self.tracing = scene.wireframing().is_some();

        if self.tracing {
            self.trace_what_was_left();
        }

        // what the light can see, first of all. Skipped when nothing is drawn in
        // 3D: the instance buffer is empty then, and slicing an empty buffer is
        // a panic in wgpu.
        if drawn.anything {
            // the sun first, then one pass for each spot, per spec 0021. Every
            // spot's map is cleared whether or not it is in use, so a spot that
            // was switched off this frame cannot leave last frame's shadow
            // behind on its layer.
            let spots = scene
                .spot_lights()
                .len()
                .min(crate::lighting::MAX_SPOT_LIGHTS);
            let sun = crate::lighting::MAX_SPOT_LIGHTS as u32;

            // each map with the slot of the run it draws, per spec 0057: a
            // map is filled with what that light can see and not with what
            // the camera can, because a thing behind you throws its shadow
            // into the picture.
            let mut maps: Vec<(u32, &wgpu::TextureView, usize)> =
                vec![(sun, &self.shadow_view, SUN)];
            for (index, layer) in self.spot_shadow_layers.iter().enumerate() {
                maps.push((index as u32, layer, FIRST_SPOT + index));
            }

            for (which, view, slot) in maps {
                let mut shadow_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Shadow Pass"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: timing_writes(
                        &mut self.timing,
                        if which >= sun {
                            crate::cost::SUN
                        } else {
                            crate::cost::FIRST_SPOT + which as usize
                        },
                    ),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });

                // a spot with nothing in it gets its clear and no drawing,
                // which costs an empty pass and keeps the layer honest
                if which < sun && which as usize >= spots {
                    continue;
                }

                shadow_pass.set_pipeline(&self.shadow_pipeline);
                shadow_pass.set_bind_group(0, &self.camera_bind_group, &[0]);
                shadow_pass.set_bind_group(1, &self.which_bind_groups[which as usize], &[]);

                for batch in drawn.at(slot).casting.iter() {
                    let (mesh_id, first, count) = (&batch.mesh, &batch.first, &batch.count);
                    // a texture with holes casts no shadow here, for the
                    // reason the prepass skips it: this pass has no texture
                    // bound, so a line of lettering would throw the shadow
                    // of the rectangle it is written on. Spec 0047.
                    if self.has_holes(batch) {
                        continue;
                    }
                    let mesh = &self.meshes[mesh_id.0];
                    if mesh.index_count == 0 {
                        continue;
                    }
                    as_it_stands(
                        &mut shadow_pass,
                        batch,
                        &self.camera_bind_group,
                        self.standing_stride,
                        &self.instance_buffer,
                        &self.kept_buffer,
                    );
                    shadow_pass.set_vertex_buffer(0, self.pool_vertices.slice(..));
                    shadow_pass
                        .set_index_buffer(self.pool_indices.slice(..), wgpu::IndexFormat::Uint32);
                    counted.saw(mesh.index_count, *count);
                    shadow_pass.draw_indexed(
                        mesh.first_index..(mesh.first_index + mesh.index_count),
                        mesh.first_vertex as i32,
                        *first..(*first + *count),
                    );
                }
            }

            // then six passes for each lamp that asked to cast, per spec 0022.
            // Every layer is cleared whether a lamp claimed it or not, for the
            // same reason the spots' are.
            let faces = point_faces(scene.point_lights(), self.camera.position);
            for (layer, view) in self.point_shadow_layers.iter().enumerate() {
                // six layers to a lamp, and a lamp's six faces all see what
                // the lamp reaches. Spec 0057.
                let slot = FIRST_LAMP + layer / 6;
                let mut shadow_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Point Shadow Pass"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(shadow::POINT_CLEAR),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: timing_writes(
                        &mut self.timing,
                        crate::cost::FIRST_LAMP_FACE + layer,
                    ),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });

                // no lamp claimed this layer, so it gets its clear and nothing
                // else
                if faces[layer].position_range[3] <= 0.0 {
                    continue;
                }

                shadow_pass.set_pipeline(&self.point_shadow_pipeline);
                shadow_pass.set_bind_group(0, &self.camera_bind_group, &[0]);
                shadow_pass.set_bind_group(1, &self.which_bind_groups[layer], &[]);
                shadow_pass.set_bind_group(2, &self.point_faces_bind_group, &[]);

                for batch in drawn.at(slot).casting.iter() {
                    let (mesh_id, first, count) = (&batch.mesh, &batch.first, &batch.count);
                    // a texture with holes casts no shadow here, for the
                    // reason the prepass skips it: this pass has no texture
                    // bound, so a line of lettering would throw the shadow
                    // of the rectangle it is written on. Spec 0047.
                    if self.has_holes(batch) {
                        continue;
                    }
                    let mesh = &self.meshes[mesh_id.0];
                    if mesh.index_count == 0 {
                        continue;
                    }
                    as_it_stands(
                        &mut shadow_pass,
                        batch,
                        &self.camera_bind_group,
                        self.standing_stride,
                        &self.instance_buffer,
                        &self.kept_buffer,
                    );
                    shadow_pass.set_vertex_buffer(0, self.pool_vertices.slice(..));
                    shadow_pass
                        .set_index_buffer(self.pool_indices.slice(..), wgpu::IndexFormat::Uint32);
                    counted.saw(mesh.index_count, *count);
                    shadow_pass.draw_indexed(
                        mesh.first_index..(mesh.first_index + mesh.index_count),
                        mesh.first_vertex as i32,
                        *first..(*first + *count),
                    );
                }
            }
        }

        // depth for the whole scene first. The mesh pass reads it while it is
        // testing against it, which a pass may only do when it is not also
        // writing it, so the writing happens here. See spec 0029.
        {
            let mut prepass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Depth Prepass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth.view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(depth::CLEAR),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: timing_writes(&mut self.timing, crate::cost::PREPASS),
                occlusion_query_set: None,
                multiview_mask: None,
            });

            // only the solid geometry: see-through things do not write depth in
            // the mesh pass either, per spec 0018
            if !drawn.picture().opaque.is_empty() {
                prepass.set_pipeline(&self.prepass_pipeline);
                prepass.set_bind_group(0, &self.camera_bind_group, &[0]);

                for batch in drawn.picture().opaque.iter() {
                    let (mesh_id, first, count) = (&batch.mesh, &batch.first, &batch.count);
                    let mesh = &self.meshes[mesh_id.0];
                    // a texture with holes in it cannot write depth with this
                    // pipeline: it has no texture bound and would fill in the
                    // holes. It goes in the second run below instead, which
                    // binds the surface and cuts them. Spec 0047.
                    //
                    // And a sky writes no depth at all, per spec 0099. It is
                    // the thing behind everything and it occludes nothing;
                    // what the prepass is for is a cut-out thing occluding
                    // what is behind it.
                    if mesh.index_count == 0 || mesh.sky || self.has_holes(batch) {
                        continue;
                    }
                    as_it_stands(
                        &mut prepass,
                        batch,
                        &self.camera_bind_group,
                        self.standing_stride,
                        &self.instance_buffer,
                        &self.kept_buffer,
                    );
                    prepass.set_vertex_buffer(0, self.pool_vertices.slice(..));
                    prepass
                        .set_index_buffer(self.pool_indices.slice(..), wgpu::IndexFormat::Uint32);
                    counted.saw(mesh.index_count, *count);
                    prepass.draw_indexed(
                        mesh.first_index..(mesh.first_index + mesh.index_count),
                        mesh.first_vertex as i32,
                        *first..(*first + *count),
                    );
                }

                // and the cut-out things, bound to their surfaces so the holes
                // are discarded before the depth lands. Second rather than
                // mixed in, because this changes pipeline and binds a group
                // per batch where the run above binds nothing at all.
                prepass.set_pipeline(&self.cutout_prepass_pipeline);

                for batch in drawn.picture().opaque.iter() {
                    let (mesh_id, first, count) = (&batch.mesh, &batch.first, &batch.count);
                    let mesh = &self.meshes[mesh_id.0];
                    // Spec 0099: and no sky here either, which is the run
                    // that was actually hurting. A cloud deck's picture is
                    // mostly alpha, so it lands here, and this cuts at
                    // `CUTOUT` and writes depth in a hard binary mask. That
                    // mask then rejected the backdrop behind every cloud, so
                    // the cloud blended over the clear colour instead of over
                    // the sky and wore the threshold as an outline. Jake
                    // played it and said the sky reads like an atlas of
                    // continents; the coastline was this.
                    if mesh.index_count == 0 || mesh.sky || !self.has_holes(batch) {
                        continue;
                    }
                    prepass.set_bind_group(
                        1,
                        self.surface_group(batch.texture, batch.bump, batch.mask),
                        &[],
                    );
                    as_it_stands(
                        &mut prepass,
                        batch,
                        &self.camera_bind_group,
                        self.standing_stride,
                        &self.instance_buffer,
                        &self.kept_buffer,
                    );
                    prepass.set_vertex_buffer(0, self.pool_vertices.slice(..));
                    prepass
                        .set_index_buffer(self.pool_indices.slice(..), wgpu::IndexFormat::Uint32);
                    counted.saw(mesh.index_count, *count);
                    prepass.draw_indexed(
                        mesh.first_index..(mesh.first_index + mesh.index_count),
                        mesh.first_vertex as i32,
                        *first..(*first + *count),
                    );
                }
            }
        }

        // and then, with the solid world's depth laid down, the boxes of
        // the kept runs: drawn tested and not written, each inside a query,
        // so the GPU can say which of them has nothing of itself in front
        // of what is already there. Spec 0061.
        // **A target does not ask what is hidden.** Spec 0090. The queries
        // are about what the player can see, which a mirror's view is not,
        // and the answers are filed against a frame number: asking twice in
        // one frame would hand the screen's boxes a mirror's reply.
        if self.asked_count > 0 && matches!(frame, Frame::Screen(_)) {
            let mut hiding = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("What Is Hidden"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth.view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: timing_writes(&mut self.timing, crate::cost::HIDDEN),
                occlusion_query_set: self.asking.as_ref().map(|asking| &asking.set),
                multiview_mask: None,
            });

            if let (Some(asking), Some(cube)) = (self.asking.as_ref(), self.box_mesh) {
                let mesh = &self.meshes[cube.0];

                hiding.set_pipeline(&self.hidden_pipeline);
                hiding.set_bind_group(0, &self.camera_bind_group, &[0]);
                hiding.set_vertex_buffer(0, self.pool_vertices.slice(..));
                hiding.set_vertex_buffer(1, asking.boxes.slice(..));
                hiding.set_index_buffer(self.pool_indices.slice(..), wgpu::IndexFormat::Uint32);

                for n in 0..self.asked_count {
                    hiding.begin_occlusion_query(n);
                    hiding.draw_indexed(
                        mesh.first_index..(mesh.first_index + mesh.index_count),
                        mesh.first_vertex as i32,
                        n..(n + 1),
                    );
                    hiding.end_occlusion_query();
                }
            }
        }

        // the world next, depth tested, then the interface painted on top
        {
            // into the multisampled texture and resolved onto the surface at
            // the end of this pass, per spec 0052. The interface is painted on
            // afterwards, onto what came out, because text is already smoothed
            // by its own atlas and a quad has no edge worth four samples.
            let (into, onto) = match &self.colour {
                Some(many) => (many, Some(view)),
                None => (view, None),
            };
            let mut mesh_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Mesh Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: into,
                    depth_slice: None,
                    resolve_target: onto,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                // read only: the prepass settled it, and a pass that wrote it
                // could not also be sampling it
                // read only, and it has to stay that way: this pass samples
                // the same depth texture for spec 0029, and wgpu will not
                // have a texture written as an attachment and read as a
                // resource in one pass. That is why the cut-out things write
                // their depth back in the prepass instead. Spec 0047.
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth.view,
                    depth_ops: None,
                    stencil_ops: None,
                }),
                timestamp_writes: timing_writes(&mut self.timing, frame.mesh_slot()),
                occlusion_query_set: None,
                multiview_mask: None,
            });

            // This pass clears the frame, so it runs even with nothing 3D in
            // it. Only the drawing waits on an instance buffer that exists.
            if drawn.anything {
                mesh_pass.set_bind_group(0, &self.camera_bind_group, &[0]);

                // solid first, so it is in the depth buffer before anything is
                // blended over it. Then the far side of everything see-through,
                // then the near side, per spec 0018, and inside each of those
                // the layers in order, per spec 0146.
                // Spec 0075: each see-through run carries the water pipeline
                // beside the ordinary one, and a batch takes whichever its own
                // mesh asked for. The solid run has no water in it: a body of
                // water is see-through or it is a blue floor.
                //
                // Spec 0099: and its own sky pipeline beside those, for the
                // same reason. A sky mesh in a see-through run is a cloud
                // deck, and the one at the far plane is opaque, so each run
                // carries the sky shader on its own states rather than
                // every run reaching for the opaque one.
                let runs = [
                    (
                        &self.mesh_pipeline,
                        &self.mesh_pipeline,
                        &self.sky_pipeline,
                        &self.airless_pipeline,
                        &drawn.picture().opaque,
                    ),
                    (
                        &self.translucent_pipelines[0],
                        &self.water_pipelines[0],
                        &self.sky_translucent_pipelines[0],
                        &self.airless_translucent_pipelines[0],
                        &drawn.picture().translucent,
                    ),
                    (
                        &self.translucent_pipelines[1],
                        &self.water_pipelines[1],
                        &self.sky_translucent_pipelines[1],
                        &self.airless_translucent_pipelines[1],
                        &drawn.picture().translucent,
                    ),
                ];

                for (pipeline, for_water, for_sky, for_airless, batches) in runs {
                    if batches.is_empty() {
                        continue;
                    }
                    let mut set = std::ptr::null();

                    // **In layers, lowest first**, per spec 0146. Nothing
                    // else orders two see-through meshes against each other:
                    // spec 0018's far-then-near is the two sides of one mesh,
                    // and which of two runs goes first is their meshes' ids,
                    // which is the order the two were made in. A cloud deck
                    // you are above is nearer the eye than everything under
                    // it, so drawn in that arbitrary order the field's tree
                    // crowns painted themselves on top of a cloud between
                    // them and the eye, and ninety metres up that reads as
                    // snow lying on the field. Spec 0099 answered that one
                    // case with the top layer; this is the same lever with
                    // the rungs between filled in.
                    //
                    // **Inside the two sides and not outside them.** Each
                    // pass is already a rough sort, the far side of a thing
                    // being behind its near side, and the layers order what
                    // that cannot. Swapped round so that a layer is drawn
                    // whole, a deck overhead goes in after the trees under
                    // it rather than before them, since from below a deck is
                    // drawn by its far side: measured 2026-12-10, the
                    // garden's crowns came out washed over with cloud.
                    //
                    // Run over the solid batches as well, which do not need
                    // it: the depth buffer orders that pass whatever order it
                    // is drawn in, and what it costs there is three more
                    // walks of the list that match nothing.
                    self.draw_a_run(
                        &mut mesh_pass,
                        batches,
                        (pipeline, for_water, for_sky, for_airless),
                        0..OVER_ALL,
                        &mut set,
                        &mut counted,
                    );
                }
            }

            // and every mesh traced over it, per spec 0153, before the
            // colliders: a collider is being compared against the geometry,
            // so it goes over the geometry's own lines as well.
            //
            // The same batches the mesh pass just walked, in whatever order
            // they come: lines over lines need no sorting, and the layers
            // and the two sides are about blending a surface, which this
            // does not do.
            if let (true, Some(_)) = (drawn.anything, scene.wireframing()) {
                mesh_pass.set_pipeline(&self.wireframe_pipeline);
                mesh_pass.set_bind_group(1, &self.ink_bind_group, &[]);
                mesh_pass.set_vertex_buffer(0, self.pool_vertices.slice(..));
                mesh_pass.set_index_buffer(self.pool_edges.slice(..), wgpu::IndexFormat::Uint32);

                let picture = drawn.picture();

                for batches in [&picture.opaque, &picture.translucent] {
                    for batch in batches.iter() {
                        let mesh = &self.meshes[batch.mesh.0];

                        // a mesh with no edges is the empty one `add_mesh`
                        // allows, and a run of no instances draws nothing
                        if mesh.edge_count == 0 {
                            continue;
                        }

                        as_it_stands(
                            &mut mesh_pass,
                            batch,
                            &self.camera_bind_group,
                            self.standing_stride,
                            &self.instance_buffer,
                            &self.kept_buffer,
                        );
                        counted.draws += 1;
                        mesh_pass.draw_indexed(
                            mesh.first_edge..(mesh.first_edge + mesh.edge_count),
                            mesh.first_vertex as i32,
                            batch.first..(batch.first + batch.count),
                        );
                    }
                }
            }

            // and the colliders over the top of it, per spec 0046. Last, so
            // they are over everything they are being compared against, and
            // tested, so one behind a wall is hidden.
            if outlines > 0 {
                mesh_pass.set_pipeline(&self.outline_pipeline);
                mesh_pass.set_bind_group(0, &self.camera_bind_group, &[0]);
                mesh_pass.set_vertex_buffer(0, self.outline_buffer.slice(..));
                counted.draws += 1;
                mesh_pass.draw(0..outlines, 0..1);
            }
        }

        // **The glass, after the world and before the interface.** Spec
        // 0092. After, because glass samples a scene that has to already be
        // drawn and lit; before, because the interface sits on top of
        // everything.
        //
        // **A target frame draws glass too, which is what makes a mirror
        // facing a mirror recede.** It did not, and what that looked like
        // was two walls of mirrors showing each other as nothing: Jake,
        // 2026-11-08, the mirrors don't reflect each other. Skipping the
        // pass gave no recession at all.
        //
        // The hazard is one pane, not all of them: a mirror sampling the
        // target it is being rendered into, which is a usage conflict and
        // panics rather than going black. That one is left out below, and
        // every other mirror's glass reads a target `fill_the_mirrors`
        // filled before this pass, per spec 0095's order.
        let filling = match frame {
            Frame::Screen(_) => None,
            Frame::Target(id) => Some(id),
        };
        let glass = self.upload_glass(scene, filling);

        if glass > 0 {
            let (into, onto) = match &self.colour {
                Some(many) => (many, Some(view)),
                None => (view, None),
            };
            let mut glass_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Glass Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: into,
                    depth_slice: None,
                    resolve_target: onto,
                    ops: wgpu::Operations {
                        // what the mesh pass left, because glass stands in
                        // the room rather than replacing it
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                // read only, for the mesh pass's own reason: the prepass
                // settled it and a pass that wrote it could not sample it
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth.view,
                    depth_ops: None,
                    stencil_ops: None,
                }),
                timestamp_writes: timing_writes(&mut self.timing, crate::cost::GLASS),
                occlusion_query_set: None,
                multiview_mask: None,
            });

            glass_pass.set_bind_group(0, &self.camera_bind_group, &[0]);
            glass_pass.set_bind_group(2, &self.shadow_bind_group, &[]);
            glass_pass.set_bind_group(3, &self.scene_depth_bind_group, &[]);

            for (which, pane) in scene
                .glass_surfaces()
                .iter()
                .filter(|pane| {
                    !is_the_deepest(scene, filling)
                        && Some(pane_wears(scene, pane.target, filling)) != filling
                })
                .enumerate()
            {
                let worn = pane_wears(scene, pane.target, filling);
                let Some(mesh) = self.meshes.get(pane.mesh.0) else {
                    continue;
                };
                let Some(texture) = self.textures.get(worn.0) else {
                    continue;
                };
                if mesh.index_count == 0 {
                    continue;
                }

                // per pane, per spec 0159: water is drawn by the water
                // shader wherever it is drawn
                glass_pass.set_pipeline(if mesh.water {
                    &self.water_glass_pipeline
                } else {
                    &self.glass_pipeline
                });
                glass_pass.set_bind_group(1, texture, &[]);
                glass_pass.set_vertex_buffer(0, self.pool_vertices.slice(..));
                glass_pass.set_vertex_buffer(1, self.glass_buffer.slice(..));
                glass_pass.set_index_buffer(self.pool_indices.slice(..), wgpu::IndexFormat::Uint32);
                counted.saw(mesh.index_count, 1);
                let at = which as u32;
                glass_pass.draw_indexed(
                    mesh.first_index..(mesh.first_index + mesh.index_count),
                    mesh.first_vertex as i32,
                    at..(at + 1),
                );
            }
        }

        // and spec 0098's lenses, which trace the scene rather than sample a
        // picture of it. After the glass, because both stand in the room the
        // mesh pass drew and this one bends what is behind it.
        //
        // **One draw a lens, because each bends by its own index** and the
        // index is in the uniform rather than the instance: a second field on
        // every instance in a scene of sixty four thousand, for a thing a
        // handful of surfaces use, is the trade spec 0060 already refused.
        let lenses = self.upload_lenses(scene);

        // the structure every lens in this frame reads, built for a frame
        // that has a lens in it and for no other, and then the camera and
        // the lamps that go with it
        if lenses > 0 {
            self.upload_top(scene);
        }

        self.upload_traced(scene);
        // **The tracer holds its cloud in a bind group**, which a frame
        // that changed the field has to have made again. Spec 0155.
        let holds = scene.cloud_field().map(|id| id.0);

        // **Written every frame, cloud or none**, because the tracer reads
        // this buffer whatever the sky is doing and a stale one would show
        // yesterday's weather in a mirror. With no cloud the shell comes
        // out turned inside out, which the walk gives nothing for.
        self.queue.write_buffer(
            &self.cloud_buffer,
            0,
            bytemuck::bytes_of(&self.clouded(scene)),
        );

        if holds != self.traced_field {
            self.traced_field = holds;
            self.trace_stale = true;
        }

        self.remake_trace_group();

        if lenses > 0 {
            let (into, onto) = match &self.colour {
                Some(many) => (many, Some(view)),
                None => (view, None),
            };
            let mut lens_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Lens Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: into,
                    depth_slice: None,
                    resolve_target: onto,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth.view,
                    depth_ops: None,
                    stencil_ops: None,
                }),
                timestamp_writes: timing_writes(&mut self.timing, crate::cost::LENS),
                occlusion_query_set: None,
                multiview_mask: None,
            });

            lens_pass.set_pipeline(&self.lens_pipeline);

            for (which, lens) in scene.lenses().iter().enumerate() {
                let Some(mesh) = self.meshes.get(lens.mesh.0) else {
                    continue;
                };

                if mesh.index_count == 0 {
                    continue;
                }

                lens_pass.set_bind_group(0, &self.trace_bind_group, &[]);
                lens_pass.set_vertex_buffer(0, self.pool_vertices.slice(..));
                lens_pass.set_vertex_buffer(1, self.lens_buffer.slice(..));
                lens_pass.set_index_buffer(self.pool_indices.slice(..), wgpu::IndexFormat::Uint32);
                counted.saw(mesh.index_count, 1);

                let at = which as u32;

                lens_pass.draw_indexed(
                    mesh.first_index..(mesh.first_index + mesh.index_count),
                    mesh.first_vertex as i32,
                    at..(at + 1),
                );
            }
        }

        // and spec 0166's fires, after everything in the room that has a
        // surface, because a fire is a body with the room showing
        // through it and what is behind it has to be there to show
        // through.
        let flames = self.upload_flames(scene);

        if flames > 0 {
            let (into, onto) = match &self.colour {
                Some(many) => (many, Some(view)),
                None => (view, None),
            };
            let mut flame_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Flame Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: into,
                    depth_slice: None,
                    resolve_target: onto,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                // read only, so what stands in front of a fire hides it
                // and the pass writes no depth of its own: a fire has
                // no surface for anything to be in front of
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth.view,
                    depth_ops: None,
                    stencil_ops: None,
                }),
                timestamp_writes: timing_writes(&mut self.timing, crate::cost::FLAME),
                occlusion_query_set: None,
                multiview_mask: None,
            });

            flame_pass.set_pipeline(&self.flame_pipeline);
            flame_pass.set_bind_group(0, &self.camera_bind_group, &[0]);
            flame_pass.set_bind_group(1, &self.fire_bind_group, &[]);
            flame_pass.set_vertex_buffer(0, self.flame_buffer.slice(..));
            // the twelve triangles of the box, built in the vertex
            // stage, so a fire needs no mesh of the game's
            flame_pass.draw(0..36, 0..flames);
        }

        // and spec 0155's weather, last of everything that writes colour
        // in the world, because the march reads the depth the rest of it
        // left behind and lays the cloud over what they drew.
        {
            if let Some(field) = scene.cloud_field().and_then(|id| self.volumes.get(id.0)) {
                let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Cloud Bind Group"),
                    layout: &self.cloud_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.cloud_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(field),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(&self.volume_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(&self.depth.view),
                        },
                    ],
                });
                // **Into a picture of its own**, per spec 0164, a fraction
                // of the frame each way. Cleared rather than loaded, because
                // nothing else writes here and a ray that finds no cloud
                // discards.
                let mut cloud_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Cloud Pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &self.cloud_small,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    // **Nothing attached**, because the depth is bound as a
                    // texture here and a pass may not do both.
                    depth_stencil_attachment: None,
                    timestamp_writes: timing_writes(&mut self.timing, crate::cost::CLOUD),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });

                cloud_pass.set_pipeline(&self.cloud_pipeline);
                cloud_pass.set_bind_group(0, &group, &[]);
                cloud_pass.draw(0..3, 0..1);
                drop(cloud_pass);

                // and laid back over the frame, four samples to a pixel,
                // which is where the edges are kept
                let laid = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Cloud Laid Bind Group"),
                    layout: &self.laid_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&self.cloud_small),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&self.depth.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: self.cloud_buffer.as_entire_binding(),
                        },
                    ],
                });
                let (into, onto) = match &self.colour {
                    Some(many) => (many, Some(view)),
                    None => (view, None),
                };
                let mut laid_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Cloud Laid Pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: into,
                        depth_slice: None,
                        resolve_target: onto,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: timing_writes(&mut self.timing, crate::cost::LAID),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });

                laid_pass.set_pipeline(&self.laid_pipeline);
                laid_pass.set_bind_group(0, &laid, &[]);
                laid_pass.draw(0..3, 0..1);
            }
        }

        // **And [`OVER_ALL`] after the cloud, which is what it means.**
        // Spec 0158. Spec 0146 put the rung at the top of the mesh pass
        // and xanadu used it to lift Bifrost's deck clear of the sky's
        // painted shells, which worked for as long as a cloud was a mesh.
        // A body of air is a pass over the whole frame, so the top rung of
        // an earlier pass is under it: Jake, looking up the arc through
        // the weather, *the rainbow seems invisible, or drowned out by the
        // clouds.*
        //
        // **What it costs is written down already**, in the game's own
        // spec for the bridge over the sky:
        // cloud between you and the far end of the arc no longer covers
        // it. Nothing here makes that worse, since what is drawn last was
        // drawn last before as well.
        if drawn.anything {
            let runs = [
                (
                    &self.mesh_pipeline,
                    &self.mesh_pipeline,
                    &self.sky_pipeline,
                    &self.airless_pipeline,
                    &drawn.picture().opaque,
                ),
                (
                    &self.translucent_pipelines[0],
                    &self.water_pipelines[0],
                    &self.sky_translucent_pipelines[0],
                    &self.airless_translucent_pipelines[0],
                    &drawn.picture().translucent,
                ),
                (
                    &self.translucent_pipelines[1],
                    &self.water_pipelines[1],
                    &self.sky_translucent_pipelines[1],
                    &self.airless_translucent_pipelines[1],
                    &drawn.picture().translucent,
                ),
            ];
            let any = runs.iter().any(|(_, _, _, _, batches)| {
                batches
                    .iter()
                    .any(|batch| self.meshes[batch.mesh.0].over == OVER_ALL)
            });

            if any {
                let (into, onto) = match &self.colour {
                    Some(many) => (many, Some(view)),
                    None => (view, None),
                };
                let mut over_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Over The Cloud Pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: into,
                        depth_slice: None,
                        resolve_target: onto,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    // read only, the same way the mesh pass has it: the
                    // prepass settled the depth and this pass samples the
                    // same texture
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.depth.view,
                        depth_ops: None,
                        stencil_ops: None,
                    }),
                    timestamp_writes: timing_writes(&mut self.timing, crate::cost::OVER_CLOUD),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });

                over_pass.set_bind_group(0, &self.camera_bind_group, &[0]);

                for (pipeline, for_water, for_sky, for_airless, batches) in runs {
                    if batches.is_empty() {
                        continue;
                    }
                    let mut set = std::ptr::null();

                    self.draw_a_run(
                        &mut over_pass,
                        batches,
                        (pipeline, for_water, for_sky, for_airless),
                        OVER_ALL..(OVER_ALL + 1),
                        &mut set,
                        &mut counted,
                    );
                }
            }
        }

        // **A target gets no interface painted over it.** Spec 0090: a
        // mirror showing the help text backwards is a mirror of the
        // screen rather than of the room. This is the only pass the two
        // kinds of frame do not share.
        if matches!(frame, Frame::Screen(_)) {
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Render Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: timing_writes(&mut self.timing, crate::cost::OVERLAY),
                occlusion_query_set: None,
                multiview_mask: None,
            });

            // **A draw per run of one texture**, in the order the quads
            // were pushed, because that order is what decides which quad
            // covers which: there is no depth buffer here. Spec 0024.
            if !geometry.runs().is_empty() {
                render_pass.set_pipeline(&self.pipeline);
                render_pass.set_bind_group(0, &self.screen_bind_group, &[]);
                render_pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
                render_pass
                    .set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);

                let whole = (self.config.width, self.config.height);
                // **The clip arrives in points and a scissor is in pixels.**
                // Spec 0143. The two are the same number only where nothing
                // scales, which is every offscreen render and no Mac.
                let scale = self.scale_factor();

                for run in geometry.runs() {
                    render_pass.set_bind_group(
                        1,
                        self.surface_group(run.texture, TextureId::FLAT, TextureId::FLAT),
                        &[],
                    );

                    // **Set on every run and not only on the ones that ask.**
                    // A scissor is pass state, so a run that says nothing
                    // keeps whatever the run before it was cut to, and the
                    // help text would come out trimmed to a map in the
                    // corner. Spec 0113.
                    let (x, y, wide, tall) = scissor_of(run.clip, whole, scale);
                    render_pass.set_scissor_rect(x, y, wide, tall);

                    counted.saw(run.count, 1);
                    render_pass.draw_indexed(run.first..(run.first + run.count), 0, 0..1);
                }

                render_pass.set_scissor_rect(0, 0, whole.0, whole.1);
            }

            self.text_brush.draw(&mut render_pass);
            counted.draws += 1;

            if plain_wanted {
                self.plain_brush.draw(&mut render_pass);
                counted.draws += 1;
            }
        }

        // the queries into a buffer, and that buffer into one that can be
        // mapped. Both in this encoder, before it is submitted: a resolve
        // after the submit is a resolve of the next frame's answers. Spec
        // 0061.
        if self.asked_count > 0 && matches!(frame, Frame::Screen(_)) {
            if let Some(asking) = self.asking.as_mut() {
                encoder.resolve_query_set(&asking.set, 0..self.asked_count, &asking.resolved, 0);
                encoder.copy_buffer_to_buffer(
                    &asking.resolved,
                    0,
                    &asking.read,
                    0,
                    self.asked_count as u64 * 8,
                );
                asking.about = (self.hidden.asked().to_vec(), self.frame);
            }
        }

        self.queue.submit(std::iter::once(encoder.finish()));

        self.counted = counted;

        if let Some(timing) = self.timing.as_mut() {
            if timing.started {
                timing.started = false;
                timing.waiting = timing.wrote;
                timing.wrote = 0;
            }
        }

        // **A target pass is not a frame, as far as this is concerned.**
        // Spec 0091. The counter is what says whether an occlusion answer
        // is current, and advancing it three times per displayed frame
        // leaves gaps in a record that is read by frame number. The clock
        // is read once for the same reason, and the screen pass is last, so
        // it is the one that reads.
        if matches!(frame, Frame::Screen(_)) {
            self.read_the_clock();
            self.read_what_is_hidden();
            self.frame += 1;
        }
    }

    /// Takes whatever the depth buffer has said about the boxes, and asks
    /// for the next lot. Spec 0061.
    ///
    /// One read in flight at a time, the way spec 0056 reads the clock: a
    /// second would be written over the one being read. A frame whose answer
    /// has not landed knows nothing new, and knowing nothing means drawing
    /// everything.
    fn read_what_is_hidden(&mut self) {
        let Some(asking) = self.asking.as_mut() else {
            return;
        };

        if !asking.reading {
            if asking.about.0.is_empty() {
                return;
            }

            let landed = asking.landed.clone();

            asking
                .read
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |got| {
                    landed.store(got.is_ok(), Ordering::Release);
                });
            asking.reading = true;

            return;
        }

        // the callback only runs while the device is polled
        let _ = self.device.poll(wgpu::PollType::Poll);

        let Some(asking) = self.asking.as_mut() else {
            return;
        };

        if asking.reading && asking.landed.swap(false, Ordering::AcqRel) {
            let answers: Option<(Vec<u64>, Vec<u64>, u64)> =
                asking.read.slice(..).get_mapped_range().ok().map(|got| {
                    (
                        asking.about.0.clone(),
                        bytemuck::cast_slice::<u8, u64>(&got).to_vec(),
                        asking.about.1,
                    )
                });

            if let Some((about, samples, frame)) = answers {
                self.hidden.told(&about, &samples, frame);
            }

            if let Some(asking) = self.asking.as_mut() {
                asking.read.unmap();
                asking.reading = false;
                asking.about = (Vec::new(), 0);
            }
        }
    }

    /// What the last frame's drawing came to. Spec 0056.
    pub fn counted(&self) -> Counted {
        self.counted
    }

    /// Told by the loop what the frame's own work came to, in seconds.
    ///
    /// **Not the time from one frame to the next, which is the display's.**
    /// On this machine a window is redrawn when the display says so, and
    /// asking the surface not to wait does not change that: a scene that
    /// costs a millisecond and one that costs seven both arrive 8.33
    /// milliseconds apart, and the gap only moves once the work overruns a
    /// frame, in steps of a whole frame. Measured between frames, this
    /// engine would look flat up to the point where it looks like a
    /// staircase, and neither is a reading of the engine.
    ///
    /// So the loop times itself: everything from the top of the frame to the
    /// end of the submit. That is what the engine costs to use, and it moves
    /// smoothly with the scene.
    pub fn worked(&mut self, seconds: f32) {
        self.worked = without_the_wait(seconds, self.waited);
    }

    /// What that came to, with the wait for the display taken out of it.
    pub fn work_seconds(&self) -> f32 {
        self.worked
    }

    /// Told by the loop what each of the frame's three jobs came to, in
    /// seconds: the game thinking, the game describing what to draw, and
    /// the engine turning that into commands and submitting them. Spec 0161.
    ///
    /// **The submit has the wait for the display taken out of it**, the same
    /// way [`Self::worked`] takes it off the whole. Acquiring the surface
    /// blocks until the display is ready, that wait lands inside the render
    /// call, and a part that kept it while the whole did not would be a part
    /// bigger than its own total.
    ///
    /// Called after the render, because the wait it subtracts is measured
    /// there.
    pub fn parted(&mut self, update: f32, draw: f32, submit: f32) {
        self.updated = update;
        self.described = draw;
        self.submitted = without_the_wait(submit, self.waited);
    }

    /// What the game's own thinking came to.
    pub fn update_seconds(&self) -> f32 {
        self.updated
    }

    /// What describing the scene came to.
    pub fn draw_seconds(&self) -> f32 {
        self.described
    }

    /// And what turning it into commands and submitting them came to, with
    /// the wait for the display taken out.
    pub fn submit_seconds(&self) -> f32 {
        self.submitted
    }

    /// Told by the loop how long it has been since the previous frame, with
    /// no cap on it. Spec 0056.
    pub fn frame_took(&mut self, seconds: f32) {
        self.took = seconds;
    }

    /// What that came to, which is the number a person actually feels and on
    /// a machine that paces redraws is the display's rather than the
    /// engine's until the work overruns a frame.
    pub fn frame_seconds(&self) -> f32 {
        self.took
    }

    /// And how much of the frame was that wait, which is the display's number
    /// rather than the engine's and is most of a frame on anything this
    /// machine can draw comfortably.
    pub fn wait_seconds(&self) -> f32 {
        self.waited
    }

    /// How many samples a pixel is drawn from, which dominates the fill and
    /// therefore most of what the GPU's own clock reports.
    pub fn samples(&self) -> u32 {
        self.depth.samples
    }

    /// And how big the surface is, for the same reason.
    pub fn surface_size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// What the GPU said its own last frame took, in seconds, where the
    /// device will say at all. Spec 0056.
    ///
    /// The first pass of the frame beginning to the last one ending. **Not
    /// the passes added up**, which spec 0067 found can come to more than
    /// the frame did: a pass's pair says when it began and ended, and at
    /// four million instances those came to 23 ms inside a 16 ms frame.
    /// [`Self::gpu_passes`] is for weighing passes against each other and
    /// not for adding up.
    ///
    /// Some frames behind what is on the screen, because a timestamp is
    /// written by the GPU and cannot be read until the work has run. What
    /// comes back is a real frame from a moment ago, which for a number
    /// averaged over a window of them is the same number.
    pub fn gpu_seconds(&self) -> Option<f32> {
        self.timing.as_ref().and_then(|timing| timing.last)
    }

    /// What each pass of that frame took, by name. Spec 0067.
    ///
    /// Only the passes that ran: a spot nobody claimed and the occlusion
    /// pass with the dial off are not in here at all, rather than in here
    /// as a nought or as somebody else's time.
    ///
    /// The lamps are six passes each and the spots one each, and they come
    /// back under one name apiece with their times added, because twelve
    /// columns that each read a fifth of a millisecond say less than one
    /// that reads two and a half.
    ///
    /// **These weigh passes against each other and do not add up to a
    /// frame.** See [`Self::gpu_seconds`] for why.
    pub fn gpu_passes(&self) -> Vec<(&'static str, f32)> {
        let Some(timing) = self.timing.as_ref() else {
            return Vec::new();
        };
        let mut out: Vec<(&'static str, f32)> = Vec::new();

        for (slot, seconds) in timing.passes.iter().enumerate() {
            let Some(seconds) = seconds else {
                continue;
            };
            let name = crate::cost::pass_name(slot);

            match out.iter_mut().find(|(called, _)| *called == name) {
                Some((_, already)) => *already += seconds,
                None => out.push((name, *seconds)),
            }
        }

        out
    }

    /// Whether this device agreed to time a frame at all, which is a
    /// different thing from whether a reading has landed yet. Spec 0056.
    pub fn times_frames(&self) -> bool {
        self.timing.is_some()
    }

    /// Ask for the pair of ticks, or pick them up if they have landed.
    ///
    /// One read in flight at a time. A second would be a second pair of
    /// timestamps written over the pair being read, and the answer would be
    /// two halves of different frames.
    fn read_the_clock(&mut self) {
        let Some(timing) = self.timing.as_mut() else {
            return;
        };

        if !timing.reading {
            if timing.copied == 0 {
                return;
            }

            let landed = timing.landed.clone();

            timing
                .read
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |got| {
                    landed.store(got.is_ok(), Ordering::Release);
                });
            timing.reading = true;
            timing.read_of = timing.copied;
            timing.copied = 0;
        }

        // the callback only runs while the device is polled, and nothing else
        // here polls it
        let _ = self.device.poll(wgpu::PollType::Poll);

        let Some(timing) = self.timing.as_mut() else {
            return;
        };

        if timing.reading && timing.landed.swap(false, Ordering::AcqRel) {
            if let Ok(got) = timing.read.slice(..).get_mapped_range() {
                let ticks: &[u64] = bytemuck::cast_slice(&got);
                let read_of = timing.read_of;
                let period = timing.period;
                // the frame is the first pass beginning to the last one
                // ending, which is what there is once each pass owns its
                // own pair. Spec 0067.
                let mut first = u64::MAX;
                let mut last = 0u64;

                for slot in 0..crate::cost::PASSES {
                    if read_of & (1 << slot) == 0 {
                        timing.passes[slot] = None;

                        continue;
                    }

                    let (began, ended) = (ticks[slot * 2], ticks[slot * 2 + 1]);

                    // a pair that went backwards is a pass the device gave
                    // up on rather than one that took no time
                    timing.passes[slot] =
                        (ended > began).then(|| (ended - began) as f32 * period * 1e-9);

                    if ended > began {
                        first = first.min(began);
                        last = last.max(ended);
                    }
                }

                // **The frame is the span, and the parts do not add up to
                // it.** A pass's pair is when that pass began and ended on
                // the device, which is not the same as how long it had the
                // device to itself: at four million instances the passes
                // here come to 23 ms inside a frame of 16, so they overlap
                // or they count waiting. What they are good for is weight,
                // which is the question this spec was written to answer,
                // and the span is what a frame cost.
                timing.last = (last > first).then(|| (last - first) as f32 * period * 1e-9);
                timing.span = timing.last;
            }

            timing.read.unmap();
            timing.reading = false;
        }
    }

    /// Whether the surface is waiting for the display, which is what a
    /// readout has to say before any number it prints means anything.
    pub fn waiting_for_the_display(&self) -> bool {
        self.config.present_mode == wgpu::PresentMode::Fifo
    }

    /// Packs every instance into one buffer and says where each mesh's run
    /// starts, so each mesh is one instanced draw. The opaque runs come back
    /// separately from the translucent ones, because they are drawn in
    /// different passes, per spec 0018, and the casting runs separately again,
    /// because a glowing thing is drawn but throws nothing, per spec 0039.
    ///
    /// A run is one of four kinds, so the instances of a kind lie together and
    /// a kind is a span rather than a list of indices.
    fn upload_instances(&mut self, scene: &Scene, frame: &Frame) -> Drawn {
        let views = self.views(scene);
        // a target frame also draws what spec 0091 keeps for reflections
        let batches = scene.batches(matches!(frame, Frame::Target(_)));
        let mut pushed: Vec<culling::Pushed> = Vec::with_capacity(batches.len());

        for (mesh, texture, bump, mask, instances) in batches {
            if mesh.0 >= self.meshes.len() {
                log::warn!("a scene asked for mesh {:?}, which was never added", mesh);
                continue;
            }
            if texture.0 >= self.textures.len() {
                log::warn!(
                    "a scene asked for texture {:?}, which was never added",
                    texture
                );
                continue;
            }

            self.want_surface(texture, bump, mask);
            pushed.push(culling::Pushed {
                mesh,
                texture,
                bump,
                mask,
                bounds: self.meshes[mesh.0].bounds,
                chop: self.meshes[mesh.0].chop,
                instances,
                quarters: None,
                hidden: false,
                round: None,
                home: None,
                // a sky a game pushed is a layer, and a layer is
                // see-through whatever alpha it was handed. Spec 0099.
                sky: self.meshes[mesh.0].sky,
            });
        }

        // and whatever stands behind all of it, placed here because here is
        // what knows the far plane. Spec 0086.
        //
        // Handing a mesh over this way is what makes it the sky, so the mark
        // is taken here rather than asked for a second time. It is never
        // taken off: a mesh that was ever the sky is the sky, and a game
        // wanting the same shape as a solid wants a second mesh, which is
        // what `add_water_mesh` already says about water.
        if let Some(sky) = scene.behind_it_all() {
            if sky.mesh.0 < self.meshes.len() {
                self.meshes[sky.mesh.0].sky = true;
            }
        }

        let behind = scene.behind_it_all().and_then(|behind| {
            if behind.mesh.0 >= self.meshes.len() || behind.texture.0 >= self.textures.len() {
                log::warn!("a scene asked for a backdrop that was never added");

                return None;
            }

            let bounds = self.meshes[behind.mesh.0].bounds;
            let by = backdrop_scale(&bounds, self.camera.far);

            Some((
                behind,
                bounds,
                vec![Instance::new(
                    &crate::mesh::Transform::at(self.camera.position)
                        .with_scale(glam::Vec3::splat(by)),
                    behind.color,
                    behind.shininess,
                )],
            ))
        });

        if let Some((behind, bounds, held)) = &behind {
            // **First in the list and not last.** Spec 0099. It was
            // appended, and that worked only because everything else in the
            // opaque run writes depth in the prepass and so holds it off:
            // the thing behind everything was being drawn over everything
            // and relying on the depth test to undo it.
            //
            // A sky writes no depth now, so a cloud deck drawn before this
            // was painted straight over. Drawn first it is what it says it
            // is, and the prepass still keeps it out of the solid world.
            pushed.insert(
                0,
                culling::Pushed {
                    mesh: behind.mesh,
                    texture: behind.texture,
                    bump: TextureId::FLAT,
                    mask: TextureId::FLAT,
                    bounds: *bounds,
                    // a backdrop is never water
                    chop: Instance::STILL,
                    instances: held,
                    quarters: None,
                    hidden: false,
                    round: None,
                    home: None,
                    // and the backdrop is the one sky that is not a layer.
                    // It is opaque and it belongs in the solid run, or it
                    // is drawn over the world instead of behind it.
                    sky: false,
                },
            );
        }

        // and what the game handed over once rather than this frame, per
        // spec 0058: laid out in the buffer first, so a run that nothing has
        // touched is already where it needs to be and this frame writes
        // nothing for it. Spec 0059.
        let holding: Vec<&crate::renderer::scene::Keeping> = scene
            .keepings()
            .filter(|keeping| {
                if keeping.mesh.0 >= self.meshes.len() {
                    log::warn!(
                        "a scene kept mesh {:?}, which was never added",
                        keeping.mesh
                    );
                    return false;
                }
                if keeping.texture.0 >= self.textures.len() {
                    log::warn!(
                        "a scene kept texture {:?}, which was never added",
                        keeping.texture
                    );
                    return false;
                }

                true
            })
            .collect();

        // what to ask the depth buffer about this frame, and the boxes to
        // ask with. Everything kept is asked, including what is already
        // known to be hidden, or a run that goes behind a wall once never
        // comes back. Spec 0061.
        self.asked_count = self.ask_what_is_hidden(&holding);

        let frame = self.frame;
        let eye = self.camera.position;

        // where the kept runs lie, written only when they change, and the
        // table that says where each of them stands this frame. Spec 0063.
        self.lay_out_what_is_kept(&holding);
        self.say_where_they_stand(&holding, eye);

        let kept: Vec<culling::Pushed> = holding
            .iter()
            .map(|keeping| {
                let mut kept = culling::of_a_keeping(
                    keeping,
                    self.meshes[keeping.mesh.0].bounds,
                    self.kept_homes.get(&keeping.id).copied(),
                );

                kept.hidden = self.occluding && self.hidden.is_hidden(keeping.id, frame);

                kept
            })
            .collect();

        let (instances, drawn) = culling::pick(&views, &pushed, &kept, eye);

        // **Written again every frame, kept or pushed.** What reaches the
        // GPU has the eye taken out of it, per spec 0051, and the eye moves.
        // Spec 0059 moved that subtraction into the vertex stage so a kept
        // run could be written once and left alone, and the sun's shadows
        // went with it; the subtraction is back on the CPU and so is this.
        let wanted = instances.len() as u64 * Instance::SIZE;

        let most = self.device.limits().max_buffer_size;

        if let Some(size) = instance_room(self.instance_buffer.size(), wanted, most) {
            if wanted > most {
                log::warn!(
                    "a scene wants {} bytes of instances and this device will give {}",
                    wanted,
                    most
                );
            }

            self.instance_buffer = create_buffer(&self.device, size, wgpu::BufferUsages::VERTEX);
        }

        if !instances.is_empty() {
            self.queue
                .write_buffer(&self.instance_buffer, 0, bytemuck::cast_slice(&instances));
        }

        drawn
    }

    /// Lines up this frame's boxes for the depth buffer to answer about,
    /// and says how many there are. Spec 0061.
    ///
    /// A run's box is the sphere that holds it, drawn as the cube that holds
    /// that: bigger than the run, which is the right way round, since a box
    /// that is too big can only be found less hidden than the thing inside
    /// it.
    fn ask_what_is_hidden(&mut self, holding: &[&crate::renderer::scene::Keeping]) -> u32 {
        if !self.occluding {
            return 0;
        }

        // **A query that is never written answers nought, and nought means
        // hidden.** If the pass below cannot draw the boxes, because the
        // cube to draw them with or the query set itself is not there yet,
        // then nothing is asked at all: a resolve of queries nobody wrote
        // reads as a whole world behind a wall, which is what it did the
        // first time this ran. Spec 0061.
        if self.box_mesh.is_none() {
            return 0;
        }

        let Some(asking) = self.asking.as_mut() else {
            return 0;
        };

        // nothing new is asked while the last answer is still coming back,
        // for the reason spec 0056 reads the clock one frame at a time: the
        // answers being read would be written over by the frame reading
        // them
        if asking.reading {
            return 0;
        }

        let living: std::collections::HashSet<u64> =
            holding.iter().map(|keeping| keeping.id).collect();

        self.hidden.forget(&living);

        // **A run the eye is standing inside is not asked about.** Its box
        // has every part of itself either behind the near plane, where it is
        // clipped away, or behind the thing the box is for: nothing passes,
        // and nothing passing means hidden, so the wall you are looking at
        // is not drawn. Spec 0061, and it took a wall out of the picture
        // before it was written down.
        let eye = self.camera.position;
        let near = self.camera.near;
        let inside: Vec<u64> = holding
            .iter()
            .filter(|keeping| eye.distance(keeping.round.at) <= keeping.round.reach + near * 2.0)
            .map(|keeping| keeping.id)
            .collect();

        for id in inside.iter() {
            self.hidden.forget_one(*id);
        }

        let asking_about: Vec<&crate::renderer::scene::Keeping> = holding
            .iter()
            .filter(|keeping| !inside.contains(&keeping.id))
            .copied()
            .collect();

        let asked = self
            .hidden
            .ask(
                asking_about.iter().map(|keeping| keeping.id),
                hidden::Asking::ROOM,
            )
            .to_vec();
        let boxes: Vec<Instance> = asking_about
            .iter()
            .take(asked.len())
            .map(|keeping| {
                // the eye comes off here as it does for everything else that
                // reaches the buffer, per spec 0051
                Instance::new(
                    &crate::mesh::Transform::at(keeping.round.at)
                        .with_scale(glam::Vec3::splat(keeping.round.reach * 2.0)),
                    glam::Vec4::ONE,
                    Instance::DEFAULT_SHININESS,
                )
                .from_the_eye(eye)
            })
            .collect();

        if boxes.is_empty() {
            return 0;
        }

        self.queue
            .write_buffer(&asking.boxes, 0, bytemuck::cast_slice(&boxes));

        boxes.len() as u32
    }

    /// What each pass of this frame can see. Spec 0057.
    ///
    /// One for every slot, every frame, in the same order: the picture, the
    /// sun, the four spots, then the lamps that cast. A map no light claimed
    /// gets a view that keeps nothing, so the slots never shift and its pass
    /// is skipped anyway.
    ///
    /// With culling off there is one view holding everything and every pass
    /// reads it, which is one copy of the frame in the buffer and what the
    /// engine did before this.
    fn views(&self, scene: &Scene) -> Vec<Seen> {
        if !self.culling {
            return vec![Seen::All];
        }

        let mut views = vec![Seen::Nothing; VIEWS];

        views[PICTURE] = Seen::Through(self.camera.frustum());
        // the sun's map covers the bounds the game gave the renderer, so its
        // frustum is the one the shader is already using
        views[SUN] = Seen::Through(crate::camera::Frustum::of(shadow::light_view_projection(
            scene.light.direction,
            &self.scene_bounds,
        )));

        for (n, spot) in scene
            .spot_lights()
            .iter()
            .take(crate::lighting::MAX_SPOT_LIGHTS)
            .enumerate()
        {
            views[FIRST_SPOT + n] =
                Seen::Through(crate::camera::Frustum::of(spot.view_projection()));
        }

        // and a lamp sees as far as it reaches, which is all six faces of
        // its map at once
        let lamps = scene.point_lights();

        for (n, index) in crate::lighting::casting_lamps(lamps)
            .into_iter()
            .take(crate::lighting::MAX_SHADOWING_POINT_LIGHTS)
            .enumerate()
        {
            views[FIRST_LAMP + n] = Seen::Round {
                at: lamps[index].position,
                reach: lamps[index].range,
            };
        }

        views
    }

    /// Writes this frame's outlines into their buffer, per spec 0046, and
    /// says how many vertices went in.
    fn upload_outlines(&mut self, scene: &Scene) -> u32 {
        let mut vertices: Vec<outline::Vertex> = Vec::new();

        for one in scene.outlines() {
            vertices.extend_from_slice(&outline::vertices(one, self.camera.position));
        }

        if vertices.is_empty() {
            return 0;
        }

        let bytes: &[u8] = bytemuck::cast_slice(&vertices);
        if bytes.len() as u64 > self.outline_buffer.size() {
            self.outline_buffer =
                create_buffer_init(&self.device, bytes, wgpu::BufferUsages::VERTEX);
        } else {
            self.queue.write_buffer(&self.outline_buffer, 0, bytes);
        }

        vertices.len() as u32
    }

    /// Where this frame's glass stands, written the way the outlines are.
    /// Spec 0092.
    fn upload_glass(&mut self, scene: &Scene, filling: Option<TextureId>) -> u32 {
        let instances: Vec<Instance> = scene
            .glass_surfaces()
            .iter()
            .filter(|pane| {
                !is_the_deepest(scene, filling)
                    && Some(pane_wears(scene, pane.target, filling)) != filling
            })
            .map(|pane| {
                let mut one = pane.instance.from_the_eye(self.camera.position);
                // and what its water is doing, per spec 0160, which the
                // mesh carries because the body does
                one.chop = self
                    .meshes
                    .get(pane.mesh.0)
                    .map_or(Instance::STILL, |mesh| mesh.chop);

                one
            })
            .collect();

        if instances.is_empty() {
            return 0;
        }

        let bytes: &[u8] = bytemuck::cast_slice(&instances);
        if bytes.len() as u64 > self.glass_buffer.size() {
            self.glass_buffer = create_buffer_init(&self.device, bytes, wgpu::BufferUsages::VERTEX);
        } else {
            self.queue.write_buffer(&self.glass_buffer, 0, bytes);
        }

        instances.len() as u32
    }

    /// This frame's instances, each with the inverse that takes a ray into
    /// its own space, and a box round it in the world.
    ///
    /// **Every instance the scene holds, and not the ones the picture
    /// keeps.** `culling::pick` answers which instances a pass draws, and a
    /// mirror shows the room behind you: a ray that could only meet what
    /// the camera can see would lose the half of the room that makes a
    /// reflection worth having.
    fn gather(meshes: &[GpuMesh], scene: &Scene) -> (Vec<scene::Placed>, Vec<Aabb>) {
        let mut placed = Vec::new();
        let mut boxes = Vec::new();
        let mut take = |mesh: scene::MeshId, instance: &scene::Instance, middle: glam::Vec3| {
            // **A mesh with no triangles has no tree**, and a root that
            // does not exist is read as whichever mesh's nodes happen to
            // lie at that offset.
            let Some(under) = meshes.get(mesh.0).filter(|under| under.node_count > 0) else {
                return;
            };

            // **And a see-through thing is not traced at all.** A ray that
            // meets a window should go through it and come back as whatever
            // is beyond, which here is the room's own ambient. Spec 0098's
            // box list left the glazing out by hand and xanadu's own
            // comment says why: a slot is what a window looks like from
            // inside a marble.
            //
            // What a hit on glass ought to be was spec 0107's own out of
            // scope, and this is the answer it names: nothing, the way it
            // was before. **Not measured against a picture**: the glass
            // room's reflection changed for the larger reason that it is
            // meshes now, and leaving the panes in or out of it did not
            // move that number either way.
            if instance.is_translucent() {
                return;
            }
            let model = instance.shifted(middle).matrix();
            // the inverse's rows, which are its transpose's columns
            let rows = model.inverse().transpose().to_cols_array_2d();
            let mut round = Aabb::empty();

            for x in [under.bounds.min.x, under.bounds.max.x] {
                for y in [under.bounds.min.y, under.bounds.max.y] {
                    for z in [under.bounds.min.z, under.bounds.max.z] {
                        round = round.union_point(model.transform_point3(glam::Vec3::new(x, y, z)));
                    }
                }
            }

            placed.push(scene::Placed {
                into_it: [rows[0], rows[1], rows[2]],
                color: instance.color,
                first_node: under.first_node,
                first_tri: under.first_tri,
                first_index: under.first_index,
                first_vertex: under.first_vertex,
            });
            boxes.push(round);
        };

        for (mesh, _, _, _, instances) in scene.batches(true) {
            for instance in instances {
                take(mesh, instance, glam::Vec3::ZERO);
            }
        }

        // **A kept run is stored round its own middle**, per spec 0063, so
        // its instances are put back in the world before they are measured.
        for keeping in scene.keepings() {
            for instance in &keeping.instances {
                take(keeping.mesh, instance, keeping.round.at);
            }
        }

        (placed, boxes)
    }

    /// Builds the top level over this frame's instances and puts it on the
    /// card, and says how many instances it holds.
    ///
    /// **Rebuilt rather than refitted, and skipped outright when nothing
    /// moved.** Spec 0107 asks for a refit of what moved, and what that
    /// would save is measured rather than assumed. Over 9,509 instances,
    /// which is the arcade's own count: 0.96 ms for this whole method, of
    /// which 0.22 ms is the gather and 0.62 ms is the build, and 0.23 ms
    /// for a frame that moved nothing. A refit would be chasing the six
    /// tenths, and the gather under it is paid either way.
    ///
    /// **In the world and not with the eye off it**, which is the one place
    /// this parts from spec 0051. Everything the shaders are handed has the
    /// camera subtracted, and a structure handed over that way would be
    /// rebuilt every frame the camera moved, which is every frame. The
    /// shader adds the eye back on to the ray once instead, and the arcade
    /// is sixty metres across, where f32 holds a surface to microns.
    fn upload_top(&mut self, scene: &Scene) -> u32 {
        let (gathered, boxes) = Self::gather(&self.meshes, scene);

        if gathered == self.gathered {
            return self.placed.len() as u32;
        }

        let (nodes, order) = crate::bvh::build(&boxes);

        self.topped = nodes;
        self.tops_built += 1;
        self.placed = order.iter().map(|n| gathered[*n as usize]).collect();
        self.gathered = gathered;

        // **The whole of it**, because a top level is built again rather
        // than appended to: every node may have moved. The mesh pool is the
        // one that is only ever added to, which is what spec 0149's tail
        // write rests on.
        let mut pooling = Pooling::default();

        self.trace_stale |= refill(
            &self.device,
            &self.queue,
            &mut self.top_nodes,
            bytemuck::cast_slice(&self.topped),
            Refill {
                label: "Top Level Nodes",
                usage: STORAGE,
                from: 0,
            },
            &mut pooling,
        );
        self.trace_stale |= refill(
            &self.device,
            &self.queue,
            &mut self.top_placed,
            bytemuck::cast_slice(&self.placed),
            Refill {
                label: "Top Level Instances",
                usage: STORAGE,
                from: 0,
            },
            &mut pooling,
        );

        self.placed.len() as u32
    }

    /// What a ray meets in the world, nearest first, by walking both levels
    /// on the CPU: how far along the ray, and the surface's normal there.
    ///
    /// **Written for the reason `bvh::met` was**: a structure nothing on
    /// this side can read is a structure nothing can check, and the shader's
    /// own walk is held against this. It earns its keep twice over, because
    /// `upload_traced` asks it whether a lamp can be seen from the traced
    /// thing, which is the question that used to walk the box list.
    fn met_in_the_world(&self, from: glam::Vec3, way: glam::Vec3) -> Option<(f32, glam::Vec3)> {
        let mut best: Option<(f32, glam::Vec3)> = None;

        if self.topped.is_empty() {
            return None;
        }

        let mut stack = vec![0usize];

        while let Some(at) = stack.pop() {
            let node = self.topped[at];

            if !crate::bvh::hits(node.bounds(), from, way) {
                continue;
            }

            if !node.is_leaf() {
                stack.push(at + 1);
                stack.push(node.first as usize);

                continue;
            }

            let first = node.first as usize;

            for one in &self.placed[first..first + node.count as usize] {
                let rows = one.into_it;
                let into = glam::Mat4::from_cols(
                    glam::vec4(rows[0][0], rows[1][0], rows[2][0], 0.0),
                    glam::vec4(rows[0][1], rows[1][1], rows[2][1], 0.0),
                    glam::vec4(rows[0][2], rows[1][2], rows[2][2], 0.0),
                    glam::vec4(rows[0][3], rows[1][3], rows[2][3], 1.0),
                );
                // **Not normalised on purpose.** An instance that scales
                // makes the ray longer or shorter in its own space, and
                // leaving the direction alone is what keeps `t` meaning the
                // same thing in both: the hit is at `from + t * way` either
                // way round.
                let start = into.transform_point3(from);
                let along = into.transform_vector3(way);

                if let Some((t, normal)) = self.met_in_a_mesh(one, start, along) {
                    // a normal goes the other way about, by the transpose of
                    // the inverse, which is the transpose of this
                    let turned = (into.transpose() * normal.extend(0.0)).truncate();

                    if best.is_none_or(|(near, _)| t < near) {
                        best = Some((t, turned.normalize()));
                    }
                }
            }
        }

        best
    }

    /// And what it meets inside one instance, in that instance's own space.
    fn met_in_a_mesh(
        &self,
        one: &scene::Placed,
        from: glam::Vec3,
        way: glam::Vec3,
    ) -> Option<(f32, glam::Vec3)> {
        let mut best: Option<(f32, glam::Vec3)> = None;
        let mut stack = vec![one.first_node as usize];

        while let Some(at) = stack.pop() {
            let node = self.pooled_nodes[at];

            if !crate::bvh::hits(node.bounds(), from, way) {
                continue;
            }

            if !node.is_leaf() {
                stack.push(at + 1);
                stack.push(node.first as usize);

                continue;
            }

            let first = node.first as usize;

            for tri in &self.pooled_tris[first..first + node.count as usize] {
                let corner = |n: usize| {
                    let which = self.pooled_indices[*tri as usize * 3 + n] + one.first_vertex;

                    glam::Vec3::from(self.pooled_vertices[which as usize].position)
                };
                let (a, b, c) = (corner(0), corner(1), corner(2));

                if let Some((t, normal)) = met_a_triangle(a, b, c, from, way) {
                    if t >= 0.0 && best.is_none_or(|(near, _)| t < near) {
                        best = Some((t, normal));
                    }
                }
            }
        }

        best
    }

    /// Makes the tracer's bind group again if any pool it names has grown
    /// out of the buffer it was made with.
    ///
    /// **Checked rather than done every frame.** A bind group is cheap and
    /// not free, and the pools stop growing once a game has pushed its
    /// meshes: the arcade makes this once at startup and never again.
    /// What spec 0155's cloud comes to, for the pass and for the tracer
    /// alike, which is the whole of what makes them agree.
    ///
    /// A frame with no cloud in it gets a shell turned inside out rather
    /// than a flag, since the walk already gives nothing for one and a
    /// second way of saying "no cloud" is a second thing to get wrong.
    fn clouded(&self, scene: &Scene) -> Clouded {
        let eye = self.camera.position;
        let back = self.camera.view_projection_from_the_eye().inverse();
        let mut clouds = [CloudOne::default(); crate::renderer::scene::MOST_CLOUDS];
        let mut many = 0;

        for one in scene.clouds() {
            // **Nought stays nought, rather than becoming an up.** A zero
            // sunward is how spec 0157 says a cloud is its own light, so
            // normalising it to anything would quietly give it an hour.
            let way = one.sunward.normalize_or_zero();

            clouds[many] = CloudOne {
                at: [
                    one.at.x - eye.x,
                    one.at.y - eye.y,
                    one.at.z - eye.z,
                    one.floor,
                ],
                sun: [way.x, way.y, way.z, one.ceiling],
                sunlit: [
                    one.sunlit.x,
                    one.sunlit.y,
                    one.sunlit.z,
                    one.across.max(1.0),
                ],
                ambient: [
                    one.ambient.x,
                    one.ambient.y,
                    one.ambient.z,
                    one.dense.max(0.0),
                ],
                drift: [one.drift.x, one.drift.y, one.drift.z, one.cover],
                toward: {
                    let axis = one.toward.normalize_or(glam::Vec3::Y);

                    [axis.x, axis.y, axis.z, one.reach.max(0.0)]
                },
                banks: banded_words(one),
            };
            many += 1;
        }

        Clouded {
            back: back.to_cols_array(),
            eye: [eye.x, eye.y, eye.z, many as f32],
            clouds,
        }
    }

    fn remake_trace_group(&mut self) {
        if !self.trace_stale {
            return;
        }

        self.trace_bind_group = trace_group(
            &self.device,
            &self.trace_layout,
            TraceBuffers {
                seen: &self.seen_buffer,
                top_nodes: &self.top_nodes,
                top_placed: &self.top_placed,
                nodes: &self.pool_nodes,
                tris: &self.pool_tris,
                indices: &self.pool_indices,
                vertices: &self.pool_vertices,
                cloud: &self.cloud_buffer,
                field: self
                    .traced_field
                    .and_then(|n| self.volumes.get(n))
                    .unwrap_or(&self.blank_volume),
                how: &self.volume_sampler,
            },
        );
        self.trace_stale = false;
    }

    /// The camera, the sun and the lamps a tracer reads, per spec 0098.
    ///
    /// **This used to upload the boxes too**, which is the account of the
    /// world spec 0107 took away. What it writes now is only what the
    /// tracer needs that is not geometry.
    fn upload_traced(&mut self, scene: &Scene) -> u32 {
        let used = self.placed.len();
        let light = &scene.light;
        let ambient = light.ambient;

        // **The lamps nearest what is being traced, which is not the eye.**
        // The first go sorted by distance to the camera, copying the mesh
        // pass, and the mesh pass is right to: what it draws is where the
        // eye is looking. A traced surface is somewhere else. A mirror
        // shows the room round itself, so the lamps that matter are the
        // ones round it, and sorting by the eye dropped them the moment you
        // walked away from it.
        let watching = scene
            .lenses()
            .first()
            .map(|lens| glam::Vec3::from(lens.instance.model[3]))
            .unwrap_or(self.camera.position);
        // **And a lamp the traced thing cannot see does not light it.**
        // There is no shadow in `shade`, so every lamp within range reached
        // every surface, through walls and floors: xanadu's ball stood
        // over the room below and wore four highlights from lamps under its
        // own floor. Jake, looking at it: there are lights being reflected
        // on the ball that have no obvious source. The source was a storey
        // down.
        //
        // Asked once a frame from the middle of the traced thing against
        // the very structure it shades with, which is thirty two rays
        // rather than one for every fragment of it. A lamp half behind a
        // pier is in or out whole, and that is a thing a ball an arm's
        // length across can live with.
        //
        // **This walked the box list and now walks the meshes**, which is
        // the whole of spec 0107: one account of the world, asked here and
        // in the shader rather than kept twice.
        let open = |lamp: glam::Vec3| {
            let way = lamp - watching;
            let far = way.length();

            if far < 1e-4 {
                return true;
            }

            let way = way / far;

            // started a little along it, since the traced thing's own
            // geometry stands where this ray does
            match self.met_in_the_world(watching + way * 1e-3, way) {
                Some((at, _)) => at >= far - 1e-3,
                None => true,
            }
        };
        let mut near: Vec<&crate::lighting::PointLight> = scene.point_lights().iter().collect();

        near.sort_by(|one, two| {
            let (a, b) = (
                one.position.distance_squared(watching),
                two.position.distance_squared(watching),
            );

            a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal)
        });
        near.truncate(crate::renderer::scene::MAX_TRACED_LAMPS);

        // **And the sun does not reach a traced thing under a roof.**
        // `shade` has no shadow, so the one light the mesh pass keeps out of
        // every room by shadowing it reached every traced surface through
        // the roof. xanadu's storm rides its lightning on the sun for
        // exactly that reason, per its spec 0016: the sun is the light that
        // cannot get indoors. It got into the ball. Jake: the lightning from
        // the garden and field shows up in the sphere's reflections.
        //
        // The same question the lamps are asked, pointed the other way: can
        // the traced thing see the sky along the light's own line. Far
        // enough out to leave any building, and the structure is the room's
        // own geometry, so outdoors there is nothing to stop it.
        let under_the_sky = if light.intensity > 0.0
            && !open(watching - light.direction.normalize_or_zero() * 1_000.0)
        {
            0.0
        } else {
            1.0
        };
        let lamps_used = near.len() as u32;
        let mut lamps = [[0.0f32; 4]; 64];

        for (n, lamp) in near.iter().enumerate() {
            let at = lamp.position - self.camera.position;
            // **A negative range marks a lamp the traced thing cannot see.**
            // It still lights the room: a wall is lit by the lamp beside it
            // whether or not a mirror across the room has a clear line to
            // that lamp. Taking them out of the list altogether was the
            // first go and put xanadu's whole reflected room out. What a
            // lamp behind a floor may not do is put a highlight on the
            // mirror's own surface, which is the thing with no visible
            // source.
            let reach = if open(lamp.position) {
                lamp.range
            } else {
                -lamp.range
            };

            lamps[n * 2] = at.extend(reach).to_array();
            lamps[n * 2 + 1] = lamp.color.extend(lamp.intensity).to_array();
        }

        self.queue.write_buffer(
            &self.seen_buffer,
            0,
            bytemuck::bytes_of(&Tracing {
                view_projection: self.camera.view_projection_from_the_eye().to_cols_array(),
                camera: self.camera.position.extend(used as f32).to_array(),
                ambient: [ambient.x, ambient.y, ambient.z, 0.0],
                light_direction: light.direction.extend(0.0).to_array(),
                light_color: light
                    .color
                    .extend(light.intensity * under_the_sky)
                    .to_array(),
                lamps_used: [lamps_used, 0, 0, 0],
                lamps,
            }),
        );

        used as u32
    }

    /// Where this frame's fires stand, and what each is doing. Spec
    /// 0166.
    ///
    /// The box each is drawn in, how often it puffs and how tall it
    /// stands are worked out here rather than in the shader, those
    /// being the correlations `renderer::flame` holds the tests for.
    fn upload_flames(&mut self, scene: &Scene) -> u32 {
        let burning: Vec<Burning> = scene
            .flames()
            .map(|one| {
                // the three it is drawn against, so a fire a kilometre
                // round a globe rises out of its own ground rather than
                // toward the world's north, and how far it runs along
                // the first of them
                let (across, up, ahead, long) = flame::frame_of(one.up, one.long);
                let half = flame::box_of(one.across, long, one.kilowatts);
                let at = one.at - self.camera.position;
                // wrapped, and the field's own scale with it: see
                // `flame::turns_in`, which is where the two are chosen
                // together so that nothing jumps when they come round
                let (period, scale) = flame::turns_in(one.across);
                let wind =
                    glam::Vec3::new(one.wind.dot(across), one.wind.dot(up), one.wind.dot(ahead));

                Burning {
                    at: [at.x, at.y, at.z, flame::wrapped(one.since, period)],
                    half: [half.x, half.y, half.z, one.across],
                    burn: [
                        one.kilowatts,
                        one.soot.clamp(0.0, 1.0),
                        flame::puffs_at(one.across),
                        flame::tall_of(one.across, long, one.kilowatts),
                    ],
                    wind: [wind.x, wind.y, wind.z, scale],
                    // the two powers of the fire's own heat that
                    // McCaffrey's correlations are written against,
                    // worked out here rather than at every step of
                    // every ray: they are the same all through one
                    // fire, and a `pow` is not cheap
                    fuel: [
                        one.kilowatts.max(0.001).powf(0.4),
                        one.kilowatts.max(0.001).powf(0.2),
                        0.0,
                        0.0,
                    ],
                    // the w is half the length, which is the line the
                    // march measures from. The field is read off the box
                    // less it, so what breaks a trench up is its own
                    // width rather than its whole footprint.
                    across: [across.x, across.y, across.z, long * 0.5],
                    up: [up.x, up.y, up.z, 0.0],
                }
            })
            .collect();

        if burning.is_empty() {
            return 0;
        }

        let bytes: &[u8] = bytemuck::cast_slice(&burning);

        if bytes.len() as u64 > self.flame_buffer.size() {
            self.flame_buffer = create_buffer_init(&self.device, bytes, wgpu::BufferUsages::VERTEX);
        } else {
            self.queue.write_buffer(&self.flame_buffer, 0, bytes);
        }

        burning.len() as u32
    }

    /// Where this frame's lenses stand, written the way the glass is.
    fn upload_lenses(&mut self, scene: &Scene) -> u32 {
        let instances: Vec<Instance> = scene
            .lenses()
            .iter()
            .map(|lens| lens.instance.from_the_eye(self.camera.position))
            .collect();

        if instances.is_empty() {
            return 0;
        }

        let bytes: &[u8] = bytemuck::cast_slice(&instances);

        if bytes.len() as u64 > self.lens_buffer.size() {
            self.lens_buffer = create_buffer_init(&self.device, bytes, wgpu::BufferUsages::VERTEX);
        } else {
            self.queue.write_buffer(&self.lens_buffer, 0, bytes);
        }

        instances.len() as u32
    }

    /// Writes this frame's quads into the vertex and index buffers, growing them when they are too small.
    fn upload_geometry(&mut self, geometry: &Geometry) {
        let vertices: &[u8] = bytemuck::cast_slice(geometry.vertex_data());
        let indices: &[u8] = bytemuck::cast_slice(geometry.index_data());

        if vertices.len() as u64 > self.vertex_buffer.size() {
            self.vertex_buffer =
                create_buffer_init(&self.device, vertices, wgpu::BufferUsages::VERTEX);
        } else if !vertices.is_empty() {
            self.queue.write_buffer(&self.vertex_buffer, 0, vertices);
        }

        if indices.len() as u64 > self.index_buffer.size() {
            self.index_buffer =
                create_buffer_init(&self.device, indices, wgpu::BufferUsages::INDEX);
        } else if !indices.is_empty() {
            self.queue.write_buffer(&self.index_buffer, 0, indices);
        }
    }
}

/// Which camera draws each mirror, and in what order. Spec 0095.
///
/// **A mirror the eye is not looking at still faces the eye.** Reflecting
/// the eye in it gives a camera standing behind that glass and looking the
/// other way, away from the half-space spec 0093's clip plane keeps, so what
/// it draws is nothing at all. On the screen that costs nothing, because a
/// mirror you are not looking at is not on the screen. Inside another
/// mirror's reflection it is the whole picture: xanadu's corridor showed
/// its far wall as black rectangles, and only ever inside the near wall's
/// glass.
///
/// So a mirror nobody is facing is drawn from the camera that does see it,
/// which is the reflection standing in front of it. That is the second
/// bounce, and it comes back deepest first so the first bounce samples this
/// frame's rather than last frame's.
///
/// **Clipped at its own glass either way, per spec 0093.** Without it the
/// reflection starts at the reflected eye, which is as far behind the glass
/// as the viewer is in front, so everything standing back there is in the
/// picture. That is what stopped xanadu's hall of mirrors being placed
/// three times over.
/// Which of a mirror's two textures a pane of it wears in this frame.
///
/// **The screen's one on the screen, and the other inside another mirror.**
/// Spec 0094: a target is only right for the camera its pass was drawn from,
/// so the picture a pane shows depends on which pass is looking at it. A
/// pane that is not a mirror's wears what the game gave it either way.
fn pane_wears(scene: &Scene, pane: TextureId, filling: Option<TextureId>) -> TextureId {
    let Some(filling) = filling else {
        return pane;
    };

    // which level of the recession this pass is filling. Every mirror's
    // chain is the same depth in practice, but the level is read off the
    // one actually being filled rather than assumed.
    let Some(level) = scene
        .mirrors()
        .iter()
        .find_map(|mirror| mirror.level_of(filling))
    else {
        return pane;
    };

    scene
        .mirrors()
        .iter()
        .find(|mirror| mirror.target() == pane)
        .and_then(|mirror| mirror.chain().get(level + 1).copied())
        .unwrap_or(pane)
}

/// A run's scissor in whole pixels, clamped to the frame it is drawn into.
///
/// **Clamped because wgpu will not have it otherwise.** A scissor reaching
/// past the target is a validation error and takes the process with it, and
/// the caller's rectangle moves under it when the window is resized. An
/// empty one is legal and draws nothing, which is the right answer for a
/// panel that has been scrolled off the screen.
///
/// **The caller's rectangle is in points and this one is in pixels.** Spec
/// 0143, and the fault it was written for: `Quad::clipped_to` is given the
/// same numbers that place the quad, which the quad shader divides by the
/// window in points, while `set_scissor_rect` counts the surface's own
/// pixels. On a 2x display that put the scissor at half the panel's place
/// and half its size, so xanadu's map was cut away to nothing and whatever
/// else reached the stray box showed through it: a flat cream shape hanging
/// in the middle of the baths, which is how Jake found this.
///
/// It never showed in a test or a screenshot because `scale_factor` is 1
/// wherever there is no window, so every offscreen render had the two units
/// agreeing by accident.
fn scissor_of(
    clip: Option<(glam::Vec2, glam::Vec2)>,
    whole: (u32, u32),
    scale: f32,
) -> (u32, u32, u32, u32) {
    let Some((least, most)) = clip else {
        return (0, 0, whole.0, whole.1);
    };

    let (least, most) = (least * scale, most * scale);
    let x = (least.x.floor().max(0.0) as u32).min(whole.0);
    let y = (least.y.floor().max(0.0) as u32).min(whole.1);
    let right = (most.x.ceil().max(0.0) as u32).min(whole.0);
    let bottom = (most.y.ceil().max(0.0) as u32).min(whole.1);

    (x, y, right.saturating_sub(x), bottom.saturating_sub(y))
}

/// Whether this pass is the deepest one, which is the second bounce.
///
/// **Nothing in it wears glass.** Two textures hold two bounces, and a
/// mirror seen in the deepest pass would want a third picture that does not
/// exist. Whatever it wore there was drawn from a camera that cannot see it,
/// so it came out as a black rectangle at the end of the recession: Jake,
/// 2026-11-09, four times over, still black. Left off, the frame at that
/// depth holds the wall behind it instead, which is a room carrying on
/// rather than a window onto nothing, and at two bounces deep nobody is
/// counting mirrors.
fn is_the_deepest(scene: &Scene, filling: Option<TextureId>) -> bool {
    filling.is_some_and(|id| {
        scene
            .mirrors()
            .iter()
            .any(|mirror| mirror.chain().last() == Some(&id))
    })
}

fn in_what_order(camera: &Camera, mirrors: &[Mirror]) -> Vec<(TextureId, Camera)> {
    let seen_from = |camera: &Camera, mirror: &Mirror| {
        camera
            .behind(mirror.on_plane, mirror.normal)
            .clipped_at(mirror.on_plane, mirror.normal)
    };

    // **One camera per level per mirror**, worked down the chain. Level 0
    // is your own reflection in it. Level n is the room seen from whatever
    // fills level n-1 of the mirror facing this one, reflected again, which
    // is what a pane at that depth is actually showing.
    //
    // "The mirror facing this one" and not a particular one: spec 0091
    // carries two, so there is only ever the other. A third would want
    // saying which, which is spec 0154's own out of scope.
    // **A lone mirror has one picture however long its chain is.** Nothing
    // faces it, so there is no second bounce to fill and the old code's
    // `continue` said so. A game may still hand one a chain; the levels
    // past the first would be drawn from a camera reflected in the mirror
    // they are the picture of, which is the glass looking at itself.
    let deepest = match mirrors.len() {
        0 => 0,
        1 => 1,
        _ => mirrors.iter().map(|m| m.chain().len()).max().unwrap_or(0),
    };
    let mut eyes: Vec<Vec<Camera>> = Vec::with_capacity(deepest);

    for level in 0..deepest {
        let mut row = Vec::with_capacity(mirrors.len());

        for (n, mirror) in mirrors.iter().enumerate() {
            row.push(match level {
                0 => seen_from(camera, mirror),
                _ => {
                    let above = &eyes[level - 1];
                    let through = above
                        .iter()
                        .enumerate()
                        .find(|(k, _)| *k != n)
                        .map(|(_, eye)| eye)
                        .unwrap_or(&above[n]);

                    seen_from(through, mirror)
                }
            });
        }

        eyes.push(row);
    }

    // **The deepest first, because every level samples the one below it.**
    // Spec 0095's order, now a chain rather than a pair: filled the other
    // way round, each picture would hold last frame's copy of the one
    // inside it and the recession would lag by a frame per level.
    let mut out = Vec::with_capacity(mirrors.len() * deepest);

    for level in (0..deepest).rev() {
        for (n, mirror) in mirrors.iter().enumerate() {
            if let Some(picture) = mirror.chain().get(level) {
                out.push((*picture, eyes[level][n]));
            }
        }
    }

    out
}

/// How much room a mesh's tree is given when it outgrows the room it had,
/// per spec 0169.
///
/// **A quarter more than it needs, because the count wobbles.** A tree over
/// the same triangles in new places can want a different number of boxes,
/// and a surface rebuilt every frame moves every frame: xanadu's baths
/// wanted a handful more most frames, drifting from 3,427 to 3,631 boxes
/// over eight seconds. Each of those wants abandoned a range, appended
/// another, and sent the whole pool of 8.8 million nodes back to the card,
/// 345 times in those eight seconds, which is a 26 ms frame in a room that
/// otherwise costs four.
///
/// A quarter covers that drift several times over and is paid once, in
/// nodes that are never read: the traversal starts at the root and follows
/// the children it is given, so what is past the tree is not walked.
fn room_for_a_tree(nodes: usize) -> usize {
    nodes + nodes / 4
}

fn create_buffer(
    device: &wgpu::Device,
    size: wgpu::BufferAddress,
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn create_buffer_init(
    device: &wgpu::Device,
    contents: &[u8],
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents,
        usage: usage | wgpu::BufferUsages::COPY_DST,
    })
}

/// One lamp as the shader reads it. Two vec4s exactly: a uniform block aligns
/// every array element to sixteen bytes, so anything that is not a multiple of
/// that gets padding the Rust side does not know about. Packing the range and
/// the intensity into the spare slots is what keeps it honest.
#[repr(C)]
#[derive(Debug, Copy, Clone, Default)]
struct GpuPointLight {
    /// xyz is where it is, w is how far it reaches.
    position_range: [f32; 4],
    /// rgb is the color, a is the intensity.
    color_intensity: [f32; 4],
}

unsafe impl bytemuck::Pod for GpuPointLight {}
unsafe impl bytemuck::Zeroable for GpuPointLight {}

impl GpuPointLight {
    fn new(light: &crate::lighting::PointLight, eye: glam::Vec3) -> Self {
        Self {
            position_range: (light.position - eye)
                .extend(light.range.max(0.0))
                .to_array(),
            color_intensity: light.color.extend(light.intensity).to_array(),
        }
    }
}

/// One spot as the shader reads it: three vec4s of parameters and the matrix
/// that puts a world position on its shadow map. 128 bytes, a multiple of
/// sixteen, so an array of them is not padded apart. See spec 0021.
#[repr(C)]
#[derive(Debug, Copy, Clone, Default)]
struct GpuSpotLight {
    /// xyz is where it is, w is how far it reaches.
    position_range: [f32; 4],
    /// xyz is the way it points, w is the cosine of the outer angle.
    direction_cos_outer: [f32; 4],
    /// rgb is the color, a is the intensity.
    color_intensity: [f32; 4],
    /// x is the cosine of the inner angle. The rest is padding, because the
    /// matrix after it has to start on sixteen bytes.
    cos_inner: [f32; 4],
    /// World to this spot's clip space, for its layer of the shadow map.
    view_projection: [f32; 16],
}

unsafe impl bytemuck::Pod for GpuSpotLight {}
unsafe impl bytemuck::Zeroable for GpuSpotLight {}

impl GpuSpotLight {
    fn new(light: &crate::lighting::SpotLight, eye: glam::Vec3) -> Self {
        let (cos_outer, cos_inner) = light.cone_cosines();
        let direction = light.direction.normalize_or_zero();
        let direction = if direction.length_squared() < 0.5 {
            glam::Vec3::NEG_Y
        } else {
            direction
        };
        let range = light.range.max(0.0);

        Self {
            position_range: (light.position - eye).extend(range).to_array(),
            direction_cos_outer: direction.extend(cos_outer).to_array(),
            color_intensity: light.color.extend(light.intensity).to_array(),
            cos_inner: [cos_inner, 0.0, 0.0, 0.0],
            // worked out in the world and then told where the world went, per
            // spec 0051: a matrix that took a world position takes an
            // eye-relative one by letting the eye back in first. The world
            // one is the light's own, so the map this fills and the frustum
            // spec 0057 culls it against are the same shape.
            view_projection: (light.view_projection() * glam::Mat4::from_translation(eye))
                .to_cols_array(),
        }
    }
}

/// One face of one casting lamp, as the pass that fills it reads it: the matrix
/// onto that face, and the lamp to measure distance from. 80 bytes, a multiple
/// of sixteen, so an array of them is not padded apart. See spec 0022.
#[repr(C)]
#[derive(Debug, Copy, Clone, Default)]
struct GpuPointFace {
    view_projection: [f32; 16],
    /// xyz is the lamp, w is how far it reaches. A range of zero means this
    /// layer belongs to no lamp this frame.
    position_range: [f32; 4],
}

unsafe impl bytemuck::Pod for GpuPointFace {}
unsafe impl bytemuck::Zeroable for GpuPointFace {}

/// The twelve layers for a frame, in the order the passes fill them: a casting
/// lamp's six faces together, then the next lamp's.
///
/// A layer no lamp claimed is left with a zero range, which the pass reads as
/// nothing to draw. Its map is still cleared, so a lamp that stopped casting
/// cannot leave last frame's shadow behind.
fn point_faces(
    lamps: &[crate::lighting::PointLight],
    eye: glam::Vec3,
) -> [GpuPointFace; POINT_SHADOW_LAYERS] {
    let mut faces = [GpuPointFace::default(); POINT_SHADOW_LAYERS];

    for (slot, index) in crate::lighting::casting_lamps(lamps)
        .into_iter()
        .enumerate()
    {
        let lamp = &lamps[index];
        let range = lamp.range.max(0.0);
        for face in 0..6 {
            faces[slot * 6 + face] = GpuPointFace {
                view_projection: (shadow::face_view_projection(lamp.position, face, range)
                    * glam::Mat4::from_translation(eye))
                .to_cols_array(),
                position_range: (lamp.position - eye).extend(range).to_array(),
            };
        }
    }

    faces
}

/// What a frame says about air, which is two separate things. Spec 0122's
/// ball, drawn as a shell and marched, and spec 0140's air about the eye,
/// which is a colour and a depth per metre and no geometry at all.
///
/// One parameter rather than two because `SceneUniform::new` already takes
/// everything a frame knows, and a pair that is always passed together is a
/// pair.
#[derive(Debug, Default, Copy, Clone)]
struct TheAir {
    ball: Option<(glam::Vec3, f32, f32)>,
    about: Option<(glam::Vec3, f32)>,
}

/// The camera, the sun, the lamps and the spots, as the GPU sees them. Every field is
/// padded out to four floats because that is how a uniform block is laid out.
#[repr(C)]
#[derive(Debug, Copy, Clone)]
struct SceneUniform {
    view_projection: [f32; 16],
    camera_position: [f32; 4],
    light_direction: [f32; 4],
    /// rgb is the color, a is the intensity.
    light_color: [f32; 4],
    /// rgb is the fill, a is how much of it a sky keeps where the ball
    /// below stands between it and the sun. Spec 0138.
    ambient: [f32; 4],
    /// A ball the light does not reach through, per spec 0121: xyz is its
    /// middle and w its radius. A radius at or under nought is none, which
    /// is every light until a game says otherwise.
    light_blocked_by: [f32; 4],
    /// The ball of air this frame has, per spec 0122: xyz is its middle, with
    /// the eye off it, and w is how far the ground reaches. A reach at or
    /// under nought is no air at all.
    air_ball: [f32; 4],
    /// x is how far the air goes above the ground, and nothing else is read.
    /// Its own field rather than packed beside the reach because the ground's
    /// reach and the air's top are two questions that happen to have near
    /// answers, and a shared field moves both when one changes.
    air_top: [f32; 4],
    /// The air between the eye and every surface, per spec 0140: rgb is what
    /// a metre of it lends and a is how much of it there is per metre. An a
    /// at or under nought is no air at all, which is every game that has not
    /// asked for it.
    ///
    /// Its own field and not three spare lanes of `air_top`, which had
    /// exactly three: a colour and a density are one fact and would have
    /// been written across two fields that move for different reasons.
    air_near: [f32; 4],
    /// World to the light's clip space, for the shadow map.
    light_view_projection: [f32; 16],
    /// x is how many of the lamps below are real. The rest is padding, because
    /// the block after it has to start on sixteen bytes.
    point_light_count: [u32; 4],
    point_lights: [GpuPointLight; crate::lighting::MAX_POINT_LIGHTS],
    /// x is how many of the spots below are real, and how many layers of the
    /// spot shadow map hold anything.
    spot_light_count: [u32; 4],
    spot_lights: [GpuSpotLight; crate::lighting::MAX_SPOT_LIGHTS],
    /// x is how many lamps cast, y and z are which of the lamps above those
    /// are. w is padding. See spec 0022.
    point_shadow: [u32; 4],
    /// x is one when the contact march runs and zero when it does not, y and z
    /// are the camera's near and far planes, and w is how far the march goes.
    /// The planes are here because the depth buffer holds clip depth, and
    /// nothing can be compared in world units until that is undone. See spec
    /// 0029.
    contact: [f32; 4],
}

unsafe impl bytemuck::Pod for SceneUniform {}
unsafe impl bytemuck::Zeroable for SceneUniform {}

impl SceneUniform {
    fn new(
        camera: &Camera,
        light: &Light,
        lamps: &[crate::lighting::PointLight],
        spots: &[crate::lighting::SpotLight],
        bounds: &Aabb,
        contact_shadows: bool,
        air: TheAir,
    ) -> Self {
        let TheAir { ball: air, about } = air;
        // everything with a position in it is handed over relative to this,
        // per spec 0051, and every matrix that used to take a world position
        // is told where the world went by letting the eye back in first
        let eye = camera.position;

        // the scene caps this already, per spec 0020, but the array is fixed
        // and reading past it would be a different kind of bug
        let used = lamps.len().min(crate::lighting::MAX_POINT_LIGHTS);
        let mut point_lights = [GpuPointLight::default(); crate::lighting::MAX_POINT_LIGHTS];
        for (slot, lamp) in point_lights.iter_mut().zip(&lamps[..used]) {
            *slot = GpuPointLight::new(lamp, eye);
        }

        let lit = spots.len().min(crate::lighting::MAX_SPOT_LIGHTS);
        let mut spot_lights = [GpuSpotLight::default(); crate::lighting::MAX_SPOT_LIGHTS];
        for (slot, spot) in spot_lights.iter_mut().zip(&spots[..lit]) {
            *slot = GpuSpotLight::new(spot, eye);
        }

        // the same rule the scene and the shadow passes use, so a lamp cannot be
        // shadowed in one place and not the other
        let casting = crate::lighting::casting_lamps(&lamps[..used]);
        let mut point_shadow = [0u32; 4];
        point_shadow[0] = casting.len() as u32;
        for (slot, index) in casting.iter().enumerate() {
            point_shadow[slot + 1] = *index as u32;
        }

        Self {
            view_projection: camera.view_projection_from_the_eye().to_cols_array(),
            // the eye is the origin now, so this is where it is. Kept rather
            // than taken out because the shader asks it for the direction to
            // the viewer and nought is the honest answer. Spec 0051.
            camera_position: glam::Vec4::ZERO.to_array(),
            light_direction: light.direction.normalize_or_zero().extend(0.0).to_array(),
            light_color: light.color.extend(light.intensity).to_array(),
            // **And the share of it a sky keeps in the world's shadow in
            // the fourth**, per spec 0138. Its own field would be four
            // bytes and twelve of padding, and this one was spare.
            ambient: light.ambient.extend(light.fill_in_the_shadow).to_array(),
            // **With the eye taken off it, like everything else here.** Spec
            // 0051 puts the eye at the origin, so a ball given in the world
            // would stand a camera's distance from where it is.
            light_blocked_by: match light.blocked_by {
                Some((middle, radius)) if radius > 0.0 => (middle - eye).extend(radius).to_array(),
                _ => [0.0; 4],
            },
            // **The eye comes off this too**, the same as the blocking ball
            // above it. Spec 0051.
            air_ball: match air {
                Some((middle, ground, _)) if ground > 0.0 => {
                    (middle - eye).extend(ground).to_array()
                }
                _ => [0.0; 4],
            },
            air_top: match air {
                Some((_, ground, top)) if ground > 0.0 => [top, 0.0, 0.0, 0.0],
                _ => [0.0; 4],
            },
            // **No eye to take off and no ball to stand on.** Spec 0140 is
            // a colour and a depth per metre, so unlike the two above it
            // there is nothing here that moves when the camera does.
            air_near: match about {
                Some((lends, a_metre)) if a_metre > 0.0 => lends.extend(a_metre).to_array(),
                _ => [0.0; 4],
            },
            light_view_projection: (shadow::light_view_projection(light.direction, bounds)
                * glam::Mat4::from_translation(eye))
            .to_cols_array(),
            point_light_count: [used as u32, 0, 0, 0],
            point_lights,
            spot_light_count: [lit as u32, 0, 0, 0],
            spot_lights,
            point_shadow,
            contact: [
                if contact_shadows { 1.0 } else { 0.0 },
                camera.near,
                camera.far,
                crate::contact::CONTACT_REACH,
            ],
        }
    }
}

/// The 3D pipeline: mesh vertices, one instance per copy, the camera uniform,
/// depth testing and back face culling from spec 0009.
/// Depth only, from the light. No fragment stage and no color target.
fn create_shadow_pipeline(
    device: &wgpu::Device,
    camera_bind_group_layout: &wgpu::BindGroupLayout,
    which_layout: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::include_wgsl!("../../res/shaders/shadow.wgsl"));

    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Shadow Pipeline Layout"),
        bind_group_layouts: &[Some(camera_bind_group_layout), Some(which_layout)],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Shadow Pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[Some(crate::mesh::Vertex::DESC), Some(Instance::DESC)],
            compilation_options: Default::default(),
        },
        fragment: None,
        // front faces are culled instead of back ones, which pushes the
        // recorded depth to the far side of a wall and hides most acne
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: Some(wgpu::Face::Front),
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: shadow::FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// The outlines, per spec 0046: lines, unlit, over the finished scene.
fn create_outline_pipeline(
    device: &wgpu::Device,
    camera_bind_group_layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
    samples: u32,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::include_wgsl!("../../res/shaders/outline.wgsl"));

    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Outline Pipeline Layout"),
        bind_group_layouts: &[Some(camera_bind_group_layout)],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Outline Pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[Some(outline::Vertex::DESC)],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        // lines, and no culling: a line has no side to be the back of
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::LineList,
            ..Default::default()
        },
        depth_stencil: Some(depth::outline_state()),
        multisample: wgpu::MultisampleState {
            count: samples,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

/// A lamp's face. Like the sun's pass but with a fragment stage, because what
/// goes in the map is distance from the lamp rather than the depth its
/// projection happened to produce. See spec 0022.
fn create_point_shadow_pipeline(
    device: &wgpu::Device,
    camera_bind_group_layout: &wgpu::BindGroupLayout,
    which_layout: &wgpu::BindGroupLayout,
    point_faces_layout: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::include_wgsl!("../../res/shaders/shadow.wgsl"));

    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Point Shadow Pipeline Layout"),
        bind_group_layouts: &[
            Some(camera_bind_group_layout),
            Some(which_layout),
            Some(point_faces_layout),
        ],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Point Shadow Pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_point"),
            buffers: &[Some(crate::mesh::Vertex::DESC), Some(Instance::DESC)],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_point"),
            // the depth buffer is the whole output; the fragment stage exists
            // only to write a distance into it
            targets: &[],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: Some(wgpu::Face::Front),
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: shadow::POINT_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// The scene's depth, as something a shader can read. Rebuilt whenever the
/// texture behind it is, which is every resize.
fn scene_depth_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    depth: &depth::DepthTexture,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Scene Depth Bind Group"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(&depth.view),
        }],
    })
}

/// Depth and nothing else, so the mesh pass has the whole scene to read. The
/// same vertex stage as the mesh pipeline, so the depths it writes are the
/// depths that pass will test against. See spec 0029.
fn create_prepass_pipeline(
    device: &wgpu::Device,
    camera_bind_group_layout: &wgpu::BindGroupLayout,
    samples: u32,
) -> wgpu::RenderPipeline {
    let shader = mesh_shader(device, samples);

    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Depth Prepass Pipeline Layout"),
        bind_group_layouts: &[Some(camera_bind_group_layout)],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Depth Prepass Pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[Some(crate::mesh::Vertex::DESC), Some(Instance::DESC)],
            compilation_options: Default::default(),
        },
        fragment: None,
        primitive: depth::mesh_primitive_state(),
        depth_stencil: Some(depth::state()),
        multisample: wgpu::MultisampleState {
            count: samples,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

/// The pipeline that asks whether a box is hidden. Spec 0061.
///
/// The mesh shader's own vertex stage, which is what the prepass uses too,
/// with no fragment stage and no depth writing: what comes out of this is
/// not a picture but a count of samples that passed the depth test, which
/// the pass collects in an occlusion query. Writing depth would let a box
/// hide the box behind it and answer a question nobody asked.
fn create_hidden_pipeline(
    device: &wgpu::Device,
    camera_bind_group_layout: &wgpu::BindGroupLayout,
    samples: u32,
) -> wgpu::RenderPipeline {
    let shader = mesh_shader(device, samples);

    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Hidden Pipeline Layout"),
        bind_group_layouts: &[Some(camera_bind_group_layout)],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Hidden Pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[Some(crate::mesh::Vertex::DESC), Some(Instance::DESC)],
            compilation_options: Default::default(),
        },
        fragment: None,
        primitive: wgpu::PrimitiveState {
            // both faces, because a box the camera is inside has only its
            // far faces toward you and a box nobody can see from outside is
            // not hidden
            cull_mode: None,
            ..depth::mesh_primitive_state()
        },
        depth_stencil: Some(depth::outline_state()),
        multisample: wgpu::MultisampleState {
            count: samples,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

/// The prepass again, with the surface bound so the holes can be cut out of
/// the depth it writes. Spec 0047.
///
/// It exists because the plain prepass binds no texture and so would lay down
/// depth over a cut-out surface's holes, and because the mesh pass cannot
/// write depth at all: it samples the depth texture for spec 0029, and wgpu
/// refuses a texture written as an attachment and read as a resource in one
/// pass. So the one place a hole can be cut before the depth is written is
/// here, in a pass that reads no depth.
///
/// Without it, a surface with holes wrote no depth anywhere. It was tested
/// against everything and invisible to every test, so whatever was drawn
/// after it painted over it however far away that was: Saturn's rings were
/// cut away wherever a column stood behind them, a word on a sign was rubbed
/// out by the wall behind the sign, and the arcade's labels disappeared
/// outright at any distance with a star wall behind them.
///
/// No colour targets. This writes depth and nothing else.
fn create_cutout_prepass_pipeline(
    device: &wgpu::Device,
    camera_bind_group_layout: &wgpu::BindGroupLayout,
    texture_bind_group_layout: &wgpu::BindGroupLayout,
    samples: u32,
) -> wgpu::RenderPipeline {
    let shader = mesh_shader(device, samples);

    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Cutout Prepass Pipeline Layout"),
        bind_group_layouts: &[
            Some(camera_bind_group_layout),
            Some(texture_bind_group_layout),
        ],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Cutout Prepass Pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[Some(crate::mesh::Vertex::DESC), Some(Instance::DESC)],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_cutout"),
            targets: &[],
            compilation_options: Default::default(),
        }),
        primitive: depth::mesh_primitive_state(),
        depth_stencil: Some(depth::state()),
        multisample: wgpu::MultisampleState {
            count: samples,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

/// What a mesh pipeline binds, in the order the shader declares them: the
/// camera, the surface, the shadow maps, and spec 0029's scene depth.
struct MeshLayouts<'a> {
    camera: &'a wgpu::BindGroupLayout,
    texture: &'a wgpu::BindGroupLayout,
    shadow: &'a wgpu::BindGroupLayout,
    scene_depth: &'a wgpu::BindGroupLayout,
}

/// What spec 0098's tracer reads, which is three fields off the camera and
/// nothing else.
///
/// Everything in it is relative to the eye, per spec 0051, which is why the
/// camera is not in it: the eye is the origin.
#[repr(C)]
#[derive(Debug, Copy, Clone)]
struct Tracing {
    view_projection: [f32; 16],
    /// xyz is where the eye is in the world; w is how many instances the
    /// top level holds.
    ///
    /// **It used to be nought, because the eye is the origin of everything
    /// else a shader is handed.** Spec 0107's top level is in the world
    /// instead, so that a frame which moved nothing need not build it
    /// again, and the tracer adds this back on to the ray it starts.
    camera: [f32; 4],
    /// rgb is what a ray that leaves the room comes back as, a is unused
    ambient: [f32; 4],
    light_direction: [f32; 4],
    light_color: [f32; 4],
    /// x is how many lamps are real, the rest is spare
    lamps_used: [u32; 4],
    /// Two rows a lamp: where it is and how far it reaches, then what colour
    /// it is and how hard it burns. Spec 0098.
    lamps: [[f32; 4]; 64],
}

unsafe impl bytemuck::Pod for Tracing {}
unsafe impl bytemuck::Zeroable for Tracing {}

/// One of the clouds spec 0157's pass reads: the shell, the field, the
/// light, and how far it holds.
///
/// Relative to the eye, per spec 0051.
#[repr(C)]
#[derive(Debug, Copy, Clone, Default)]
struct CloudOne {
    /// xyz the middle of the shell from the eye, w how far its floor
    /// stands from that middle
    at: [f32; 4],
    /// xyz which way the sun lies, nought for a cloud that is its own
    /// light, w how far the ceiling stands
    sun: [f32; 4],
    /// rgb what the cloud takes from the sun, or is in its own right, w
    /// how far the field is stretched over the world
    sunlit: [f32; 4],
    /// rgb what it takes from the sky around it, w how much of a ray a
    /// unit of the field takes
    ambient: [f32; 4],
    /// xyz where the field has been carried to, w how much of the sky is
    /// cloud
    drift: [f32; 4],
    /// xyz which way its own axis runs from the shell's middle, w how far
    /// from that axis it holds, nought for everywhere
    toward: [f32; 4],
    /// x how far the band's floor climbs by the edge of that reach, yzw
    /// spare
    banks: [f32; 4],
}

unsafe impl bytemuck::Pod for CloudOne {}
unsafe impl bytemuck::Zeroable for CloudOne {}

/// What spec 0157's cloud pass reads: the frame's clouds, and what they
/// are all read against.
///
/// `eye` is in the world rather than relative to itself, and is added back
/// on when the field is read so that weather stands in the world rather
/// than sliding about as you walk.
#[repr(C)]
#[derive(Debug, Copy, Clone)]
struct Clouded {
    /// clip space back to where the eye stands
    back: [f32; 16],
    /// xyz the eye in the world, w how many of the clouds below to walk
    eye: [f32; 4],
    clouds: [CloudOne; crate::renderer::scene::MOST_CLOUDS],
}

unsafe impl bytemuck::Pod for Clouded {}
unsafe impl bytemuck::Zeroable for Clouded {}

/// The cloud shader's source, for a given sample count.
///
/// The same substitution the mesh shader makes, and for the same reason:
/// a device that will not multisample has a depth texture of another type,
/// and the only thing that would exercise the fallback is a run.
pub fn cloud_source(samples: u32, by: u32) -> std::borrow::Cow<'static, str> {
    let whole = format!(
        "{}\n{}",
        CLOUD_BODY,
        include_str!("../../res/shaders/cloud.wgsl")
    );

    std::borrow::Cow::Owned(for_a_depth_of(marching_by(whole, by), samples))
}

/// Spec 0164's laying, which reads the march's picture and the same depth,
/// and is the only pass that writes the cloud into the frame.
pub fn laid_source(samples: u32, by: u32) -> std::borrow::Cow<'static, str> {
    std::borrow::Cow::Owned(for_a_depth_of(
        marching_by(String::from(CLOUD_LAID), by),
        samples,
    ))
}

/// How many of the frame's pixels one marched pixel stands for, written
/// into the shader rather than passed in a uniform, the way the depth
/// texture's own type is.
fn marching_by(source: String, by: u32) -> String {
    source
        .replace(
            "const MARCH_BY: i32 = 2;",
            &format!("const MARCH_BY: i32 = {};", by),
        )
        .replace(
            "const MARCH_BY: i32 = 1;",
            &format!("const MARCH_BY: i32 = {};", by),
        )
}

/// A device that will not multisample has a depth texture of another type,
/// and the only thing that would exercise the fallback is a run.
fn for_a_depth_of(source: String, samples: u32) -> String {
    if samples > 1 {
        source
    } else {
        source.replace("texture_depth_multisampled_2d", "texture_depth_2d")
    }
}

/// The walk through a cloud, spliced into every shader that does one.
///
/// **Text and not a second copy**, because WGSL has no way to include a
/// file and the alternative is the same arithmetic written twice. A mirror
/// showing a different sky from the window beside it is the fault spec
/// 0067 is about, and two copies of a march is how it happens.
pub const CLOUD_BODY: &str = include_str!("../../res/shaders/cloud_body.wgsl");

/// Spec 0164's laying shader, read as text for the same reason.
pub const CLOUD_LAID: &str = include_str!("../../res/shaders/cloud_laid.wgsl");

/// What the cloud pass binds: its own uniform, the field, how the field is
/// read, and the depth the scene left behind.
fn create_cloud_layout(device: &wgpu::Device, samples: u32) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("Cloud Bind Group Layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D3,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: depth::bound_as(samples),
                count: None,
            },
        ],
    })
}

/// Spec 0155's pass: one triangle over the screen, no depth attached, and
/// the cloud laid over what is already there.
fn create_cloud_pipeline(
    device: &wgpu::Device,
    color_format: wgpu::TextureFormat,
    layout: &wgpu::BindGroupLayout,
    samples: u32,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Cloud Shader"),
        // **The depth's sample count, and the pass's own is one.** Spec
        // 0164 runs the march into a picture of its own, which is never
        // multisampled, while the depth it reads is the frame's and may
        // be.
        source: wgpu::ShaderSource::Wgsl(cloud_source(samples, cloud::MARCH_BY)),
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Cloud Pipeline Layout"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Cloud Pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vertex_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fragment_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: color_format,
                // **Premultiplied**, because the march gives colour that
                // has already been dimmed by what stands in front of it
                // inside the cloud. Ordinary alpha blending would dim it
                // a second time.
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        // **None at all**, rather than a read-only test.** The march stops
        // itself at whatever the scene drew, which a depth test cannot do:
        // a test would throw the whole ray away where a hill stands at the
        // bottom of it, cloud and all.
        depth_stencil: None,
        // **One, whatever the frame is.** The march has a picture of its
        // own now and nothing samples it more than once.
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// What spec 0164's laying binds: the march's picture, the frame's depth,
/// and the front of the cloud's uniform, which is the matrix that turns a
/// pixel and a depth into a distance.
fn create_laid_layout(device: &wgpu::Device, samples: u32) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("Cloud Laid Bind Group Layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: depth::bound_as(samples),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

/// Spec 0164's laying: one triangle over the frame, the march's picture
/// read four samples at a time, and the cloud blended in where it lands.
fn create_laid_pipeline(
    device: &wgpu::Device,
    color_format: wgpu::TextureFormat,
    layout: &wgpu::BindGroupLayout,
    samples: u32,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Cloud Laid Shader"),
        source: wgpu::ShaderSource::Wgsl(laid_source(samples, cloud::MARCH_BY)),
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Cloud Laid Pipeline Layout"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Cloud Laid Pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vertex_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fragment_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: color_format,
                // premultiplied for the reason the march itself was
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState {
            count: samples,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

/// The picture spec 0164's march runs into: a fraction of the frame, never
/// multisampled, and read back by the laying.
fn marched_small(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
) -> wgpu::TextureView {
    let (wide, tall) = cloud::small_of(width, height);
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Marched Cloud"),
        size: wgpu::Extent3d {
            width: wide,
            height: tall,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });

    texture.create_view(&Default::default())
}

/// Spec 0098's shader, read the way `mesh_source` reads the mesh one: the
/// renderer compiles this, and `shaders::TRACE` is the same file read as
/// text so no number in a test can disagree with the one that ships.
pub(crate) fn trace_source() -> String {
    // **The same walk the cloud pass runs**, per spec 0155, so a traced
    // mirror standing outdoors shows the weather the window does.
    format!(
        "{}\n{}",
        CLOUD_BODY,
        include_str!("../../res/shaders/trace.wgsl")
    )
}

/// Spec 0098's pipeline. Its own, because it shares no bind group with the
/// mesh pass and no stage with it either.
/// What every fire of a frame is drawn out of: the two temperatures the
/// table runs between, how bright a metre of the hottest gas is, and the
/// table itself. Spec 0166.
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct Fired {
    how: [f32; 4],
    shades: [[f32; 4]; flame::SHADES],
}

/// How bright a metre of the hottest gas a wood fire runs is, on the
/// screen, where one is white.
///
/// **The one number here nobody measured.** Everything else about a
/// fire's light comes out of Planck's law; this is the exposure, which
/// is a question about the screen and not about the fire. Six, because
/// a hearth fire is the brightest thing in a dark room and its root
/// should be past white rather than at it.
const BRIGHT: f32 = 6.0;

/// Where this frame's fires stand, and how each is burning.
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct Burning {
    at: [f32; 4],
    half: [f32; 4],
    burn: [f32; 4],
    wind: [f32; 4],
    fuel: [f32; 4],
    across: [f32; 4],
    up: [f32; 4],
}

impl Burning {
    const DESC: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<Burning>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &wgpu::vertex_attr_array![
            0 => Float32x4,
            1 => Float32x4,
            2 => Float32x4,
            3 => Float32x4,
            4 => Float32x4,
            5 => Float32x4,
            6 => Float32x4,
        ],
    };
}

fn create_fire_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("Fire Bind Group Layout"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

/// The colours, written once: they are the same every frame and in
/// every game, being a property of hot soot rather than of a scene.
fn fire_group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout) -> wgpu::BindGroup {
    let mut fired = Fired {
        how: [flame::AMBIENT, flame::HOTTEST_FIRE, BRIGHT, 0.0],
        shades: [[0.0; 4]; flame::SHADES],
    };

    for (slot, shade) in flame::table().into_iter().enumerate() {
        fired.shades[slot] = shade;
    }

    let buffer = wgpu::util::DeviceExt::create_buffer_init(
        device,
        &wgpu::util::BufferInitDescriptor {
            label: Some("Fire"),
            contents: bytemuck::bytes_of(&fired),
            usage: wgpu::BufferUsages::UNIFORM,
        },
    );

    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Fire Bind Group"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        }],
    })
}

fn create_flame_pipeline(
    device: &wgpu::Device,
    color_format: wgpu::TextureFormat,
    camera: &wgpu::BindGroupLayout,
    fire: &wgpu::BindGroupLayout,
    primitive: wgpu::PrimitiveState,
    depth_stencil: wgpu::DepthStencilState,
    samples: u32,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Flame Shader"),
        source: wgpu::ShaderSource::Wgsl(include_str!("../../res/shaders/flame.wgsl").into()),
    });

    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Flame Pipeline Layout"),
        bind_group_layouts: &[Some(camera), Some(fire)],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Flame Pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[Some(Burning::DESC)],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: color_format,
                // premultiplied, per the shader: a fire adds its own
                // light to what is behind it and takes some of theirs
                // out with its soot
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive,
        depth_stencil: Some(depth_stencil),
        multisample: wgpu::MultisampleState {
            count: samples,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

fn create_lens_pipeline(
    device: &wgpu::Device,
    color_format: wgpu::TextureFormat,
    trace: &wgpu::BindGroupLayout,
    primitive: wgpu::PrimitiveState,
    depth_stencil: wgpu::DepthStencilState,
    samples: u32,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Trace Shader"),
        source: wgpu::ShaderSource::Wgsl(trace_source().into()),
    });

    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Lens Pipeline Layout"),
        bind_group_layouts: &[Some(trace)],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Lens Pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[Some(crate::mesh::Vertex::DESC), Some(Instance::DESC)],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: color_format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive,
        depth_stencil: Some(depth_stencil),
        multisample: wgpu::MultisampleState {
            count: samples,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

fn create_mesh_pipeline(
    device: &wgpu::Device,
    color_format: wgpu::TextureFormat,
    layouts: MeshLayouts,
    primitive: wgpu::PrimitiveState,
    depth_stencil: wgpu::DepthStencilState,
    samples: u32,
    // which fragment stage: the ordinary one, or spec 0075's water
    shading: &str,
) -> wgpu::RenderPipeline {
    let shader = mesh_shader(device, samples);

    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Mesh Pipeline Layout"),
        bind_group_layouts: &[
            Some(layouts.camera),
            Some(layouts.texture),
            Some(layouts.shadow),
            Some(layouts.scene_depth),
        ],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Mesh Pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[Some(crate::mesh::Vertex::DESC), Some(Instance::DESC)],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some(shading),
            targets: &[Some(wgpu::ColorTargetState {
                format: color_format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive,
        depth_stencil: Some(depth_stencil),
        multisample: wgpu::MultisampleState {
            count: samples,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

/// A vertex or index buffer for a mesh. Empty contents get four zero bytes
/// instead, because `create_buffer_init` panics on nothing at all and an empty
/// mesh is something a game is allowed to hand over.
/// What a mesh's two buffers are for. `COPY_DST` is what lets spec 0042 write
/// new vertices into a buffer already there rather than making another.
const VERTICES: wgpu::BufferUsages = wgpu::BufferUsages::VERTEX.union(wgpu::BufferUsages::COPY_DST);
const INDICES: wgpu::BufferUsages = wgpu::BufferUsages::INDEX.union(wgpu::BufferUsages::COPY_DST);

/// And what the pool's two carry on top of that, since spec 0107's tracer
/// reads the very triangles the mesh pass draws. Named here rather than at
/// each use, because a buffer regrown without this is a buffer the tracer's
/// bind group cannot take.
const POOL_VERTICES: wgpu::BufferUsages = VERTICES.union(wgpu::BufferUsages::STORAGE);
const POOL_INDICES: wgpu::BufferUsages = INDICES.union(wgpu::BufferUsages::STORAGE);

/// Where a ray meets one triangle, and that triangle's own normal.
///
/// Möller and Trumbore's, which is the one the shader will carry too: no
/// plane equation and no division until the end. Two sided, because a
/// reflection shows the inside of a wall and culling it would show the room
/// behind.
fn met_a_triangle(
    a: glam::Vec3,
    b: glam::Vec3,
    c: glam::Vec3,
    from: glam::Vec3,
    way: glam::Vec3,
) -> Option<(f32, glam::Vec3)> {
    let (one, two) = (b - a, c - a);
    let across = way.cross(two);
    let flat = one.dot(across);

    if flat.abs() < 1e-12 {
        return None;
    }

    let back = 1.0 / flat;
    let to = from - a;
    let u = to.dot(across) * back;

    if u < 0.0 || u > 1.0 {
        return None;
    }

    let other = to.cross(one);
    let v = way.dot(other) * back;

    if v < 0.0 || u + v > 1.0 {
        return None;
    }

    Some((two.dot(other) * back, one.cross(two).normalize()))
}

/// The seven buffers spec 0107's tracer reads, so the group can be made in
/// two places without either saying the order.
struct TraceBuffers<'a> {
    seen: &'a wgpu::Buffer,
    top_nodes: &'a wgpu::Buffer,
    top_placed: &'a wgpu::Buffer,
    nodes: &'a wgpu::Buffer,
    tris: &'a wgpu::Buffer,
    indices: &'a wgpu::Buffer,
    vertices: &'a wgpu::Buffer,
    /// and spec 0155's cloud: what it is, the field it is read out of, and
    /// how that field is read
    cloud: &'a wgpu::Buffer,
    field: &'a wgpu::TextureView,
    how: &'a wgpu::Sampler,
}

/// And the group itself. Made again whenever one of the pools grew, because
/// a bind group holds the buffer it was made with.
fn trace_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    of: TraceBuffers,
) -> wgpu::BindGroup {
    let order = [
        of.seen,
        of.top_nodes,
        of.top_placed,
        of.nodes,
        of.tris,
        of.indices,
        of.vertices,
    ];

    let mut entries = order
        .iter()
        .enumerate()
        .map(|(binding, buffer)| wgpu::BindGroupEntry {
            binding: binding as u32,
            resource: buffer.as_entire_binding(),
        })
        .collect::<Vec<_>>();

    entries.push(wgpu::BindGroupEntry {
        binding: 7,
        resource: of.cloud.as_entire_binding(),
    });
    entries.push(wgpu::BindGroupEntry {
        binding: 8,
        resource: wgpu::BindingResource::TextureView(of.field),
    });
    entries.push(wgpu::BindGroupEntry {
        binding: 9,
        resource: wgpu::BindingResource::Sampler(of.how),
    });

    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Trace Bind Group"),
        layout,
        entries: &entries,
    })
}

/// What spec 0107's hierarchies are held in: a shader reads them by index,
/// which a vertex or index buffer cannot be.
const STORAGE: wgpu::BufferUsages = wgpu::BufferUsages::STORAGE.union(wgpu::BufferUsages::COPY_DST);

/// How big a buffer must become to take `want` bytes when it holds `have` now,
/// or `None` when the one already there will do.
///
/// Never shrinks. A surface stepped every frame is the same size every frame,
/// so the first upload is the only allocation; a mesh that grows and shrinks
/// keeps the largest buffer it ever needed, which is a little memory against
/// never allocating twice for the same shape.
fn room(have: u64, want: u64) -> Option<u64> {
    (want > have).then_some(want)
}

/// The same question for the instance buffer, which differs in two ways: it
/// asks for twice what it needs, and there is a ceiling.
///
/// **Twice**, so a scene that grows by a little every frame is not allocated
/// again every frame. **A ceiling**, because doubling is what killed the
/// frame at a million and a half instances: the buffer asked for more than
/// the 256 MB a device usually gives and the allocation failed. `most` is
/// what this device said it would give.
///
/// A scene that wants more than `most` on its own is asked for anyway. The
/// device refuses it and says so, which is the honest end of it; quietly
/// handing back a smaller buffer would draw part of a scene and call it a
/// frame. Spec 0060.
/// How many of a scene's runs fit in a buffer that holds `fits`
/// instances, and how many instances the rest come to. Spec 0069.
///
/// **A run is left out whole or not at all.** A run cut in half is a
/// building with one wall, and nothing downstream can tell that from a
/// building. In the order they were kept, which is the order a game handed
/// them over: leaving out the furthest, or the smallest, or the least
/// recently seen is a policy, and a policy the engine invents is one a
/// game cannot predict.
///
/// Everything after the first run that does not fit is left out too, even
/// a small one that would have. Packing the gaps would make what is drawn
/// depend on the sizes of what is not, which is the kind of rule a person
/// cannot hold in their head while looking at a hole in their world.
/// Where each run lies in the kept buffer, and how many instances they
/// come to altogether. Spec 0070.
///
/// Each run starts where the one before it ended, with nothing between
/// them: the buffer is read as one array of instances and a gap would be
/// read as instances nobody wrote. This exists as a function because the
/// runs are written one at a time now, each at its own offset, so the
/// arithmetic that used to be a `Vec` growing is the only thing holding
/// them in the right places.
fn where_they_lie(lengths: &[usize]) -> (Vec<u32>, usize) {
    let mut at = 0;
    let mut bases = Vec::with_capacity(lengths.len());

    for length in lengths {
        bases.push(at as u32);
        at += length;
    }

    (bases, at)
}

fn what_fits(lengths: &[usize], fits: usize) -> (usize, usize) {
    let mut taken = 0;
    let mut drawn = 0;

    for length in lengths {
        if taken + length > fits {
            break;
        }

        taken += length;
        drawn += 1;
    }

    (drawn, lengths[drawn..].iter().sum())
}

fn instance_room(have: u64, want: u64, most: u64) -> Option<u64> {
    room(have, want).map(|want| want.max(have * 2).min(most))
}

/// Puts `contents` in `buffer`, replacing it when it is too small, and says
/// whether it had to.
///
/// **Whether it had to is the whole of what a caller needs to know.** A bind
/// group holds the buffer it was made with, not the field it was read from,
/// so a pool that grows leaves every bind group naming the old one. Spec
/// 0107's tracer reads four of these.
/// Puts one slice of a pool onto its buffer, at the place it sits in the pool.
///
/// **Beside `refill` because it is the other half of the same question.**
/// That one asks whether the buffer still holds the pool and writes the lot;
/// this one is for when the caller knows what it touched and nothing moved.
/// A buffer is at least as long as its pool here, since every path that makes
/// the pool longer goes through `refill` first.
fn write_range<T: bytemuck::Pod>(
    queue: &wgpu::Queue,
    buffer: &wgpu::Buffer,
    pool: &[T],
    from: usize,
    count: usize,
) {
    if count == 0 {
        return;
    }

    let at = (from * std::mem::size_of::<T>()) as u64;

    queue.write_buffer(buffer, at, bytemuck::cast_slice(&pool[from..from + count]));
}

/// What a buffer is called, what it is for, and where its first changed
/// byte lies: the three things about a refill that are not the buffer or its
/// contents.
struct Refill<'a> {
    label: &'a str,
    usage: wgpu::BufferUsages,
    from: usize,
}

fn refill(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buffer: &mut wgpu::Buffer,
    contents: &[u8],
    is: Refill<'_>,
    pooling: &mut Pooling,
) -> bool {
    let Refill { label, usage, from } = is;

    match room(buffer.size(), contents.len() as u64) {
        // nothing to write is not nothing to do: the mesh keeps its buffer and
        // the caller drops its index count to zero, which draws nothing
        None if contents.is_empty() => false,
        None => {
            // **From the first byte that changed.** A pool is only ever
            // appended to or written over in place, so everything before
            // `from` is already on the card. Spec 0149: xanadu's pool
            // reached 242 MB and this wrote all of it about twenty times
            // every two hundred frames, which is staging the queue keeps
            // until something is submitted.
            let from = from.min(contents.len());

            queue.write_buffer(buffer, from as u64, &contents[from..]);
            pooling.written += (contents.len() - from) as u64;

            false
        }
        Some(wants) => {
            *buffer = mesh_buffer(device, label, usage, pool_room(wants));
            queue.write_buffer(buffer, 0, contents);
            pooling.made += 1;
            pooling.written += contents.len() as u64;

            true
        }
    }
}

/// How big a pool buffer is made when it has to be made again: half again
/// what is asked for, rounded up to what a copy must be aligned to.
///
/// **Because `room` asks for exactly what is wanted and never shrinks**,
/// which is right for a surface that is the same size every frame and wrong
/// for one that creeps. A mesh handed over with one more triangle than last
/// time took a new buffer every time, and the one before it was dropped:
/// xanadu's field pond and the baths' crust did that about twenty times
/// every two hundred frames, each making and dropping some eighty five
/// megabytes. This is the same bargain `instance_room` already struck, and
/// for the same reason.
fn pool_room(want: u64) -> u64 {
    let wants = want + want / 2;
    let over = wants % wgpu::COPY_BUFFER_ALIGNMENT;

    wants + (wgpu::COPY_BUFFER_ALIGNMENT - over) % wgpu::COPY_BUFFER_ALIGNMENT
}

/// A pool buffer of the size asked for, which is room rather than contents:
/// what goes in it is written after, from wherever it changed.
fn mesh_buffer(
    device: &wgpu::Device,
    label: &str,
    usage: wgpu::BufferUsages,
    size: u64,
) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size.max(wgpu::COPY_BUFFER_ALIGNMENT),
        usage,
        mapped_at_creation: false,
    })
}

/// Quads are drawn in the order they are pushed, with no depth testing, per
/// spec 0001. The 3D pipeline is the one that uses `depth::state()`.
const QUAD_DEPTH_STENCIL: Option<wgpu::DepthStencilState> = None;

/// A uniform buffer binding, which is the shape both the screen size and the
/// scene use. `visibility` matters: the scene uniform carries the light, so the
/// fragment stage reads it too, and a vertex-only layout fails validation.
/// Binds what one batch needs that its pass has not already bound: the
/// buffer its instances lie in, and the entry of the standing table that
/// puts them back in the world. Spec 0063.
///
/// A free function rather than a method, because every pass does this and
/// each of them is already holding a borrow of the renderer.
fn as_it_stands(
    pass: &mut wgpu::RenderPass<'_>,
    batch: &crate::renderer::scene::Batch,
    camera: &wgpu::BindGroup,
    standing_stride: u64,
    frame: &wgpu::Buffer,
    kept: &wgpu::Buffer,
) {
    use crate::renderer::scene::Where;

    pass.set_bind_group(
        0,
        camera,
        &[(batch.standing as u64 * standing_stride) as u32],
    );
    pass.set_vertex_buffer(
        1,
        match batch.from {
            Where::Frame => frame,
            Where::Kept => kept,
        }
        .slice(..),
    );
}

/// How big one entry of the standing table is: a `vec4` of which three are
/// the run's middle with the eye taken off. Spec 0063.
const STANDING: u64 = 16;

/// The scene's uniform and the standing table together, which is one bind
/// group because the second is read at an offset rather than rebound.
fn standing_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    camera: &wgpu::Buffer,
    standing: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Camera Bind Group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: camera.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: standing,
                    offset: 0,
                    size: wgpu::BufferSize::new(STANDING),
                }),
            },
        ],
    })
}

fn uniform_bind_group_layout(
    device: &wgpu::Device,
    label: &str,
    visibility: wgpu::ShaderStages,
) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(&format!("{} Bind Group Layout", label)),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

/// How many pixels of a surface one point covers, per spec 0142.
///
/// Written out here rather than only on `Renderer`, because `made` wants the
/// answer before there is a `Renderer` to ask and two spellings of one
/// question come apart. A window that answers nothing usable, which is a
/// nought or a NaN out of a platform nobody here runs, is a window with a
/// pixel to the point.
fn scale_of(window: Option<&Window>) -> f32 {
    window
        .map(|window| window.scale_factor() as f32)
        .filter(|scale| scale.is_finite() && *scale > 0.0)
        .unwrap_or(1.0)
}

/// A surface's own pixel count as the points a game lays out in, per spec
/// 0142.
///
/// One line, and written out because five callers wanted it: the uniform the
/// quad shader divides by, the size a game is handed, the camera's viewport in
/// `made`, and `Renderer::in_points` for the other two. Divided in five
/// places it would be five accounts of one conversion.
fn in_points_of(width: f32, height: f32, scale: f32) -> (f32, f32) {
    (width / scale, height / scale)
}

/// The screen size uniform the quad shader converts a quad's position with.
///
/// **In points, not pixels, per spec 0142.** `quad.wgsl` divides a position
/// by this, so writing the surface's own count here is what made a quad mean
/// pixels; writing the points across makes the same shader mean points, and
/// the shader did not have to change at all.
fn screen_size(config: &wgpu::SurfaceConfiguration, scale: f32) -> [f32; 4] {
    let (across, down) = in_points_of(config.width as f32, config.height as f32, scale);

    [across, down, 0.0, 0.0]
}

/// The mesh shader, built for however many samples the device gave.
///
/// **The depth binding's type is part of the shader**, and it has to agree
/// with the bind group layout or the pipeline will not build at all. Written
/// multisampled and nothing else, as it was first, this engine crashed on
/// startup on any device that would not give four samples: the fallback that
/// spec 0052 promised drew as it always did could not even open a window.
///
/// It was not caught because the one run that exercised it was read wrong. The
/// window never appeared, and that was taken for a screenshot that missed
/// rather than a game that had died.
///
/// `textureLoad`'s third argument means the mip level on a plain texture and
/// the sample on a multisampled one, and nought is right either way, so the
/// type is the whole of the difference.
fn mesh_shader(device: &wgpu::Device, samples: u32) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Mesh Shader"),
        source: wgpu::ShaderSource::Wgsl(mesh_source(samples)),
    })
}

/// The mesh shader's source, for a given sample count.
///
/// Its own function so the substitution can be checked without a device, which
/// is the whole of what went wrong: the only thing that exercised the fallback
/// was a run of the game, and a run of the game that died looked the same as a
/// screenshot that missed.
pub fn mesh_source(samples: u32) -> std::borrow::Cow<'static, str> {
    const SOURCE: &str = include_str!("../../res/shaders/mesh.wgsl");

    if samples > 1 {
        std::borrow::Cow::Borrowed(SOURCE)
    } else {
        std::borrow::Cow::Owned(SOURCE.replace("texture_depth_multisampled_2d", "texture_depth_2d"))
    }
}

/// What the surface is configured as, and what everything is drawn through.
///
/// **What is drawn into is not always what is presented.**
///
/// The shader works in linear light and the surface is what turns that into
/// what a screen wants, so an sRGB one is not a preference: a plain one shows
/// linear values as though they were already encoded, and every mid tone
/// comes out dark. In the arcade that was a lit hall with its lamps and its
/// neon still bright and everything else nearly black, which reads as a
/// building with the power off. Jake, clicking play on the site: it got dark.
///
/// A browser cannot be given one. WebGPU lets a canvas be configured as
/// `rgba8unorm`, `bgra8unorm` or `rgba16float` and nothing else, so wgpu's
/// web backend advertises exactly those three and a search for an sRGB format
/// among them finds nothing. What WebGPU does allow is an sRGB *view* of that
/// canvas, declared up front as a view format, and drawing through that view
/// encodes on the way out. Spec 0053.
///
/// So there are two formats. The first is what the surface is configured as
/// and is all the surface ever hears about; the second is what every
/// pipeline, the multisampled target and the frame's own view are made with.
/// On a native surface they are the same value and none of this does
/// anything, which is why it went unnoticed for as long as it did.
fn formats(offered: &[wgpu::TextureFormat]) -> (wgpu::TextureFormat, wgpu::TextureFormat) {
    let format = offered
        .iter()
        .copied()
        .find(|format| format.is_srgb())
        .unwrap_or_else(|| offered.first().copied().unwrap_or(crate::texture::FORMAT));

    (format, format.add_srgb_suffix())
}

/// The texture the world is drawn into when the device multisamples.
///
/// One of these and not several: the surface's own texture cannot be
/// multisampled, because it is what gets presented, so the samples live here
/// and are resolved onto it. Nothing samples this, so it needs no binding.
/// A texture the renderer draws into rather than one a game loads.
/// Spec 0090.
///
/// **Three things and not one, because a pass's attachments have to agree on
/// how many samples they hold.** The world is drawn into a multisampled
/// colour and resolved onto the single-sample one that something else wears,
/// which is how the screen's own frame already works, per spec 0052. The
/// depth is this size rather than the window's: one the window's size would
/// test this pass's fragments against a different picture's shape.
struct Target {
    /// What the camera's aspect is set from. A target drawn with the
    /// window's aspect is a reflection stretched by whatever shape the
    /// window happens to be.
    size: (u32, u32),
    /// The view a `TextureId` names: resolved onto, and sampled.
    view: wgpu::TextureView,
    /// What the world is drawn into first, when there is multisampling.
    colour: Option<wgpu::TextureView>,
    depth: depth::DepthTexture,
}

/// Whether a frame is the one somebody is looking at, or a texture
/// something in that frame will wear. Spec 0090.
///
/// The difference is three things: a target queues no text, paints no
/// interface over what it drew, and reports its world pass under a slot of
/// its own. Everything else about the two is the same code, for the reason
/// spec 0062 gives.
enum Frame<'a> {
    Screen(&'a TextRenderer),
    /// Filling this target, which is the one pane of glass the pass must
    /// leave out: sampling a texture that is a colour attachment of the same
    /// pass is a validation error, not a dim reflection.
    Target(TextureId),
}

impl Frame<'_> {
    /// Which slot the world's own pass reports under.
    fn mesh_slot(&self) -> usize {
        match self {
            Frame::Screen(_) => crate::cost::MESH,
            Frame::Target(_) => crate::cost::TARGET,
        }
    }
}

/// A part of a frame with the display's wait taken off it, never below
/// nought. Spec 0161.
///
/// Its own function so the arithmetic can be tested without a device, the
/// renderer being a thing no test here may build.
/// The four words a cloud's `banks` is handed over as.
///
/// x is how far its floor climbs by the edge of its reach, per spec 0157,
/// and y and z are spec 0162's band profile in two of the three words that
/// were spare beside it. Neither share may be nought, since the march
/// divides by both.
///
/// **A function of the cloud and nothing else**, so a test can ask what
/// the shader will be told without a window to tell it through.
fn banded_words(one: &crate::renderer::scene::Cloud) -> [f32; 4] {
    [
        one.banks,
        one.rises.max(cloud::LEAST_BAND),
        one.thins.max(cloud::LEAST_BAND),
        0.0,
    ]
}

pub fn without_the_wait(part: f32, waited: f32) -> f32 {
    (part - waited).max(0.0)
}

fn multisampled(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    samples: u32,
) -> Option<wgpu::TextureView> {
    if samples <= 1 {
        return None;
    }

    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Multisampled Colour"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });

    Some(texture.create_view(&wgpu::TextureViewDescriptor::default()))
}

fn create_render_pipeline(
    device: &wgpu::Device,
    color_format: wgpu::TextureFormat,
    screen_bind_group_layout: &wgpu::BindGroupLayout,
    texture_bind_group_layout: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::include_wgsl!("../../res/shaders/quad.wgsl"));

    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Pipeline Layout"),
        bind_group_layouts: &[
            Some(screen_bind_group_layout),
            Some(texture_bind_group_layout),
        ],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Render Pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[Some(Vertex::DESC)],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: color_format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: QUAD_DEPTH_STENCIL,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// What the focused item carries, and what every other selectable item is
/// indented by to match it. The same width either way, so a word keeps its
/// left edge as focus moves. See spec 0023.
const FOCUS_CARET: &str = "> ";
const FOCUS_INDENT: &str = "  ";

/// How much of its colour a selectable item keeps while it is not the focused
/// one. Colour rather than alpha, so it recedes against a light background
/// instead of disappearing.
const DIMMED: f32 = 0.6;

/// One line, ready for the brush, with its points turned into the pixels
/// `wgpu_text` places glyphs in. Spec 0142.
///
/// **The brush is the one thing that cannot be told the unit.** A quad's
/// position is divided by a uniform this engine writes, so points were a
/// number change and no shader change. `wgpu_text` rasterises a glyph at the
/// size it is handed and puts it at the screen position it is handed, both in
/// the target's own pixels, so here the multiplication is written out.
///
/// Bounds come along, since they are a width a line wraps at and a game gives
/// them in the same unit as everything else. An unbounded line is infinite,
/// and infinity times two is infinity.
fn text_section(text: &RenderText, scale: f32) -> Section<'_> {
    let layout = Layout::default().h_align(if text.centered {
        HorizontalAlign::Center
    } else {
        HorizontalAlign::Left
    });

    let color = if text.selectable && !text.focused {
        glam::vec4(
            text.color.x * DIMMED,
            text.color.y * DIMMED,
            text.color.z * DIMMED,
            text.color.w,
        )
    } else {
        text.color
    };

    let mut section = Section::default()
        .with_screen_position((text.position.x * scale, text.position.y * scale))
        .with_bounds((text.bounds.x * scale, text.bounds.y * scale))
        .with_layout(layout);

    if text.selectable {
        let prefix = if text.focused {
            FOCUS_CARET
        } else {
            FOCUS_INDENT
        };
        section = section.add_text(
            Text::new(prefix)
                .with_color(color)
                .with_scale(text.size * scale),
        );
    }

    section.add_text(
        Text::new(&text.text)
            .with_color(color)
            .with_scale(text.size * scale),
    )
}

#[cfg(test)]
mod text_tests {
    use super::*;

    fn item(selectable: bool, focused: bool) -> RenderText {
        RenderText {
            text: String::from("Play"),
            size: 32.0,
            color: glam::vec4(1.0, 1.0, 1.0, 1.0),
            selectable,
            focused,
            ..Default::default()
        }
    }

    fn colors(section: &Section<'_>) -> Vec<[f32; 4]> {
        section.text.iter().map(|t| t.extra.color).collect()
    }

    fn words<'a>(section: &Section<'a>) -> Vec<&'a str> {
        section.text.iter().map(|t| t.text).collect()
    }

    /// A line the game placed in points reaches the brush in the target's
    /// own pixels, per spec 0142.
    #[test]
    fn a_line_is_placed_and_sized_in_points() {
        let mut line = item(false, false);
        line.position = glam::vec2(40.0, 30.0);
        line.bounds = glam::vec2(300.0, 90.0);

        let section = text_section(&line, 2.0);

        assert_eq!(
            section.screen_position,
            (80.0, 60.0),
            "a point is two pixels on a 2x screen, so the corner moves with it"
        );
        assert_eq!(
            section.bounds,
            (600.0, 180.0),
            "the width a line wraps at is a width, so it comes along"
        );
        assert_eq!(
            section.text[0].scale.y, 64.0,
            "and 32 points of letter is 64 pixels of letter"
        );
    }

    /// The control for the one above: a screen that is one pixel to a point
    /// is every screen this engine drew for before spec 0142, and nothing
    /// about it may move.
    #[test]
    fn one_point_to_one_pixel_changes_nothing() {
        let mut line = item(false, false);
        line.position = glam::vec2(40.0, 30.0);
        line.bounds = glam::vec2(300.0, 90.0);

        let section = text_section(&line, 1.0);

        assert_eq!(section.screen_position, (40.0, 30.0));
        assert_eq!(section.bounds, (300.0, 90.0));
        assert_eq!(section.text[0].scale.y, 32.0);
    }

    /// What the whole of spec 0142 is for: one layout, written once, looks
    /// the same on a laptop's screen and on the monitor beside it.
    ///
    /// Both windows are the same size to the game, 1728 by 1084 points. One
    /// has that many pixels and the other has twice as many in each
    /// direction. A line a quarter of the way across has to land a quarter
    /// of the way across either surface, and be the same fraction of its
    /// height.
    #[test]
    fn the_same_point_lands_in_the_same_place_on_either_screen() {
        let mut line = item(false, false);
        line.position = glam::vec2(432.0, 271.0);

        let across_of = |pixels: f32, scale: f32| {
            let section = text_section(&line, scale);
            let (points, _) = in_points_of(pixels, pixels, scale);

            (
                section.screen_position.0 / pixels,
                section.text[0].scale.y / pixels,
                points,
            )
        };

        let ordinary = across_of(1728.0, 1.0);
        let retina = across_of(3456.0, 2.0);

        assert_eq!(ordinary, retina);
        assert_eq!(ordinary.2, 1728.0, "and both are 1728 points wide");
    }

    /// An unbounded line stays unbounded, whatever it is multiplied by.
    #[test]
    fn a_line_with_no_bound_keeps_having_none() {
        let line = item(false, false);

        assert!(text_section(&line, 2.0).bounds.0.is_infinite());
    }

    /// The points across a surface, which is the uniform `quad.wgsl`
    /// divides by.
    #[test]
    fn a_surface_is_fewer_points_than_pixels_when_a_point_is_several() {
        assert_eq!(in_points_of(3456.0, 2168.0, 2.0), (1728.0, 1084.0));
        // the control: one to one, which is what a picture and an ordinary
        // monitor both are
        assert_eq!(in_points_of(3456.0, 2168.0, 1.0), (3456.0, 2168.0));
    }

    #[test]
    fn plain_text_is_left_alone() {
        let title = item(false, false);
        let section = text_section(&title, 1.0);

        assert_eq!(words(&section), vec!["Play"]);
        assert_eq!(colors(&section), vec![[1.0, 1.0, 1.0, 1.0]]);
    }

    #[test]
    fn plain_text_gets_no_prefix() {
        // a title has nothing to line up with, so it is not indented either
        let mut title = item(false, false);
        title.focused = true;

        assert_eq!(words(&text_section(&title, 1.0)), vec!["Play"]);
    }

    #[test]
    fn a_selectable_item_is_dimmed() {
        let dim = item(true, false);
        let section = text_section(&dim, 1.0);

        for color in colors(&section) {
            assert_eq!(color[0], DIMMED, "red");
            assert_eq!(color[1], DIMMED, "green");
            assert_eq!(color[2], DIMMED, "blue");
        }
    }

    #[test]
    fn the_focused_item_is_not_dimmed() {
        let focused = item(true, true);
        let section = text_section(&focused, 1.0);

        for color in colors(&section) {
            assert_eq!(color[..3], [1.0, 1.0, 1.0], "full colour");
        }
    }

    #[test]
    fn dimming_leaves_alpha_alone() {
        let mut half = item(true, false);
        half.color = glam::vec4(1.0, 1.0, 1.0, 0.5);

        for color in colors(&text_section(&half, 1.0)) {
            assert_eq!(color[3], 0.5, "alpha is untouched");
        }
    }

    #[test]
    fn the_focused_item_carries_a_caret() {
        let focused = item(true, true);
        let section = text_section(&focused, 1.0);

        assert_eq!(words(&section), vec![FOCUS_CARET, "Play"]);
    }

    #[test]
    fn an_unfocused_item_is_indented_to_match() {
        let unfocused = item(true, false);
        let section = text_section(&unfocused, 1.0);

        assert_eq!(words(&section), vec![FOCUS_INDENT, "Play"]);
    }

    #[test]
    fn the_two_prefixes_are_the_same_width() {
        // the caret is drawn in the same monospaced font as the word, so equal
        // character counts is equal width, and nothing shifts as focus moves
        assert_eq!(FOCUS_CARET.chars().count(), FOCUS_INDENT.chars().count());
    }

    #[test]
    fn focus_does_not_change_the_size() {
        let sizes: Vec<f32> = [item(true, true), item(true, false), item(false, false)]
            .iter()
            .flat_map(|t| {
                text_section(t, 1.0)
                    .text
                    .iter()
                    .map(|p| p.scale.x)
                    .collect::<Vec<_>>()
            })
            .collect();

        assert!(sizes.iter().all(|s| *s == 32.0), "sizes were {:?}", sizes);
    }
}

/// Whether the surface waits for the display. Spec 0056.
///
/// **A frame rate with this on is a reading of the display.** Everything in
/// this engine has always waited, which is right for a game: it is the
/// cheapest way to have no tearing and no frames nobody sees. It also means
/// that a scene costing four milliseconds and one costing fifteen both report
/// sixty a second, so there is no way to tell from the picture whether
/// something got slower until it gets slow enough to miss a frame, which is a
/// cliff rather than a measurement.
///
/// So a game can ask for the other one. The only one that does is the one
/// whose whole job is to say what a frame costs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Presenting {
    /// Wait for the display, which is what every game wants.
    #[default]
    WaitForTheDisplay,
    /// Draw as fast as the device will, tearing and all.
    AsFastAsItWill,
}

/// What a pass writes into the query set, if anything is timing at all.
///
/// A free function rather than a method, because every call site has a render
/// pass descriptor half built out of `self` and a method would be a second
/// borrow of it.
fn timing_writes(
    timing: &mut Option<Timing>,
    slot: usize,
) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
    timing.as_mut().and_then(|timing| timing.writes(slot))
}

impl Counted {
    /// One instanced draw of a mesh with this many indices.
    fn saw(&mut self, indices: u32, instances: u32) {
        self.draws += 1;
        self.triangles += indices / 3 * instances;
    }
}

/// The GPU's own time for a frame, where the device will give it. Spec 0056.
///
/// **A frame's cost on the CPU is mostly waiting.** The loop measures the
/// wall clock between one frame and the next, which on a scene the GPU is
/// struggling with is the GPU's time arriving late rather than the work the
/// CPU did. So the device is asked directly, and what comes back is a pair of
/// ticks written either side of the frame's passes.
///
/// Two things make this fiddly rather than one line. The timestamps are
/// written by the GPU, so they are only readable once the frame has actually
/// run, which is some frames after it was submitted: this keeps one read in
/// flight and picks it up whenever it lands, so what the readout shows is a
/// real frame a moment ago rather than nothing. And on this machine the
/// device gives `TIMESTAMP_QUERY` and neither of the two that allow a
/// timestamp anywhere other than the edge of a render pass, which is why the
/// beginning is written by whichever pass happens to run first and the end by
/// the one that always runs last.
struct Timing {
    set: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    read: wgpu::Buffer,
    /// Nanoseconds a tick, from the queue.
    period: f32,
    /// Whether a read is in flight, and whether it has landed.
    reading: bool,
    landed: Arc<AtomicBool>,
    /// Whether this frame has written its first timestamp yet.
    started: bool,
    /// Which slots this frame has written into, one bit each. Spec 0067:
    /// the query set is never cleared, so a slot nobody wrote holds the
    /// last frame that did, and this is what says which are worth reading.
    wrote: u32,
    /// The same, for the pair sitting in the query set unresolved, and for
    /// the one copied into the buffer that can be mapped, and for the one
    /// being read. Each travels with its data because they are three
    /// different frames.
    waiting: u32,
    copied: u32,
    read_of: u32,
    /// What each pass of the last reported frame took. Spec 0067.
    passes: [Option<f32>; crate::cost::PASSES],
    /// The last frame the GPU reported: its first pass beginning to its
    /// last one ending.
    last: Option<f32>,
    /// The same number under its other name, which the passes are held
    /// against.
    span: Option<f32>,
}

impl Timing {
    /// How many queries there are: a pair for each pass. Spec 0067.
    const QUERIES: u32 = crate::cost::PASSES as u32 * 2;
    /// And how many bytes that resolves to, which is a `u64` each.
    const BYTES: u64 = Self::QUERIES as u64 * 8;

    fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self {
            set: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("Frame Timestamps"),
                ty: wgpu::QueryType::Timestamp,
                count: Self::QUERIES,
            }),
            resolved: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Timestamps Resolved"),
                size: Self::BYTES,
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            read: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Timestamps Read"),
                size: Self::BYTES,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            period: queue.get_timestamp_period(),
            reading: false,
            landed: Arc::new(AtomicBool::new(false)),
            started: false,
            wrote: 0,
            waiting: 0,
            copied: 0,
            read_of: 0,
            passes: [None; crate::cost::PASSES],
            last: None,
            span: None,
        }
    }

    /// The pair of queries one pass writes, which is its own two and
    /// nobody else's. Spec 0067.
    ///
    /// **A slot a pass, so there is no first and last to get wrong.** This
    /// used to take a `last` flag and hand the beginning to whichever pass
    /// asked first and the end to the one that always runs last. A
    /// diagnostic left in by mistake made every pass but the last return
    /// nothing here, and the engine reported the 2D pass as the frame for a
    /// day without anything noticing. A pass that names its own slot cannot
    /// be read as another one.
    fn writes(&mut self, slot: usize) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
        // nothing is written while a read is in flight, or the pairs being
        // read would be overwritten by the frame that is reading them
        if self.reading || slot >= crate::cost::PASSES {
            return None;
        }

        self.started = true;
        self.wrote |= 1 << slot;

        Some(wgpu::RenderPassTimestampWrites {
            query_set: &self.set,
            beginning_of_pass_write_index: Some(slot as u32 * 2),
            end_of_pass_write_index: Some(slot as u32 * 2 + 1),
        })
    }
}

impl Presenting {
    /// Which of the surface's own modes that is.
    ///
    /// Asked of the surface rather than assumed, like the sample count in
    /// spec 0052 and the sRGB view in 0053. `Immediate` is the one that never
    /// waits and not every device has it; `Mailbox` still waits for the
    /// display to swap but never blocks the game, which is the next best
    /// thing; `Fifo` is the one every device has.
    pub fn out_of(self, offered: &[wgpu::PresentMode]) -> wgpu::PresentMode {
        let wanted: &[wgpu::PresentMode] = match self {
            Presenting::WaitForTheDisplay => &[wgpu::PresentMode::Fifo],
            Presenting::AsFastAsItWill => &[
                wgpu::PresentMode::Immediate,
                wgpu::PresentMode::Mailbox,
                wgpu::PresentMode::Fifo,
            ],
        };

        wanted
            .iter()
            .copied()
            .find(|mode| offered.contains(mode))
            .unwrap_or(wgpu::PresentMode::Fifo)
    }
}

/// What a picture is drawn into and read back through. Spec 0085.
///
/// **Made once and kept.** A texture and a buffer per call was nothing
/// while a picture was one frame of a run. A picture draws every frame now
/// and a film reads back every frame, so the arcade's 46 seconds would be
/// 2760 textures of four and a half megabytes made and dropped, and the
/// same again in buffers.
struct PictureInto {
    /// What it was made for. A surface that changed shape gets a new one.
    size: (u32, u32),
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    read: wgpu::Buffer,
    /// The row stride the copy wants, which is the picture's rounded up to
    /// `COPY_BYTES_PER_ROW_ALIGNMENT`.
    padded: u32,
}

/// How big a backdrop has to be to sit just inside the far plane.
///
/// **The mesh's own size is half the sum.** A sky mesh is not a unit
/// sphere: the arcade's is 19 across, so a scale of 22 is a 209 metre
/// dome, and against a far plane of 100 every vertex of it is clipped and
/// the sky is simply absent. The arcade had both numbers and neither file
/// could see the other. Spec 0086.
///
/// Nought when the mesh has no size at all, which would otherwise be a
/// division by nought and a backdrop scaled to infinity.
pub fn backdrop_scale(bounds: &crate::collision::Aabb, far: f32) -> f32 {
    // **From the mesh's own origin and not from the middle of its box.**
    // A backdrop is placed with its origin at the eye, so what has to fit
    // inside the far plane is the furthest point of it from that origin.
    // Half the box's diagonal is the right answer only for a mesh built
    // round its middle, and the arcade's sky is a dome sprung from its
    // rim: that reads 14.7 where the true reach is 18, which scaled the
    // sky a fifth too big and put its four corners through the far plane.
    // `field::tests::you_can_see_as_far_as_the_sky` caught it.
    let mut reach = 0.0f32;

    for x in [bounds.min.x, bounds.max.x] {
        for y in [bounds.min.y, bounds.max.y] {
            for z in [bounds.min.z, bounds.max.z] {
                reach = reach.max(glam::vec3(x, y, z).length());
            }
        }
    }

    if reach <= f32::EPSILON {
        return 0.0;
    }

    crate::renderer::scene::backdrop_reach(far) / reach
}

/// A frame, as pixels. Spec 0062.
///
/// Rgba8 with no padding, top row first, which is what a picture test
/// compares and what it writes out when the comparison fails.
#[derive(Debug, Clone)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// What one frame of drawing came to, which travels with its time in
/// [`crate::cost::Frame`]. Spec 0056.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counted {
    /// Every draw call the frame made, in every pass: the shadow maps and the
    /// depth prepass as well as the picture, because they are what the frame
    /// cost and leaving them out would make a scene with shadows look free.
    pub draws: u32,
    /// And the triangles those calls asked for, instances counted.
    pub triangles: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spec 0169: a tree that outgrew its place is given room to wobble in.
    ///
    /// The number that has to be covered is the drift measured in xanadu's
    /// baths, 3,427 boxes to 3,631 over eight seconds, which was 345 regrows
    /// and a whole pool sent back to the card on each. A quarter covers it
    /// more than three times over.
    ///
    /// And the half that keeps it honest: room is room, so it is never less
    /// than what it is asked to hold. An empty tree asks for nothing and is
    /// given nothing, which is the one case where those two agree.
    #[test]
    fn a_regrown_tree_has_room_to_wobble() {
        assert!(
            room_for_a_tree(3427) >= 3631,
            "a tree of 3,427 boxes is given {} and the baths drifted to \
             3,631, so the pool goes back to the card again",
            room_for_a_tree(3427)
        );

        for nodes in [0, 1, 2, 3, 7, 100, 3427, 8187, 1_000_000] {
            assert!(
                room_for_a_tree(nodes) >= nodes,
                "a tree of {} boxes is given room for {}, which is less than \
                 it holds",
                nodes,
                room_for_a_tree(nodes)
            );
        }
    }

    /// Every derivative in the mesh shader is asked before its function
    /// has branched.
    ///
    /// **A browser refuses what this machine compiles.** `dpdx` and
    /// `dpdy` are the difference across a quad of neighbouring
    /// fragments, so they may only be asked where every fragment of
    /// that quad is going to ask them. Naga, which is what runs here,
    /// takes one anywhere; Tint, which is what Chrome and Edge run,
    /// refuses the whole module for it, and a refused module is every
    /// mesh pipeline invalid and a black page. Spec 0160 put one after
    /// an early return and that is exactly what shipped.
    ///
    /// Three things make a derivative unsafe and this reads two of
    /// them: sitting inside a block, and sitting after one or after a
    /// return that some fragments took. The third is being in a
    /// function that is itself called from a branch, which no reading
    /// of this file can see. Naga has no check to borrow here: it
    /// validates both the shipped shader and the fixed one without a
    /// word.
    #[test]
    fn no_derivative_in_the_mesh_shader_is_asked_after_a_branch() {
        let source = mesh_source(4);
        let mut depth = 0i32;
        let mut branched = false;

        for (number, line) in source.lines().enumerate() {
            let trimmed = line.trim();

            if depth == 0 {
                branched = false;
            }

            if (line.contains("dpdx(") || line.contains("dpdy(")) && (depth != 1 || branched) {
                panic!(
                    "mesh.wgsl line {} asks a derivative {} braces deep{}, and a browser \
                     takes one only before its function branches: {}",
                    number + 1,
                    depth,
                    if branched { " after a branch" } else { "" },
                    trimmed
                );
            }

            let opens = line.matches('{').count() as i32;

            if depth >= 1
                && (opens > 0 || (trimmed.starts_with("return") && trimmed.ends_with(';')))
            {
                branched = true;
            }

            depth += opens - line.matches('}').count() as i32;
        }
    }

    /// Spec 0116: a texel is sampled more than once.
    ///
    /// **A field nobody had named.** The sampler was trilinear from spec
    /// 0011 and `..Default::default()` left the clamp at 1, so a street
    /// running away from you was filtered as though it were minified as
    /// hard across as along. The number is the whole of the change and
    /// this is the line that says somebody chose it.
    #[test]
    fn a_texel_is_sampled_more_than_once() {
        assert!(
            sampling().anisotropy_clamp > 1,
            "a texel is sampled {} time(s), which is no anisotropy at all",
            sampling().anisotropy_clamp
        );
    }

    /// Spec 0116: and every filter on that sampler is linear.
    ///
    /// **Which is wgpu's rule and not a preference.** A clamp over one with
    /// any filter at `Nearest` is a sampler the library refuses, and the
    /// refusal lands at device creation, so a game that wanted a crisp
    /// texel and reached for `Nearest` here would take every game with it.
    /// The two settings move together or neither moves.
    #[test]
    fn sampling_more_than_once_wants_every_filter_linear() {
        let asked = sampling();

        if asked.anisotropy_clamp <= 1 {
            return;
        }

        assert_eq!(
            asked.mag_filter,
            wgpu::FilterMode::Linear,
            "sampling a texel {} times wants a linear magnify",
            asked.anisotropy_clamp
        );
        assert_eq!(
            asked.min_filter,
            wgpu::FilterMode::Linear,
            "sampling a texel {} times wants a linear minify",
            asked.anisotropy_clamp
        );
        assert_eq!(
            asked.mipmap_filter,
            wgpu::MipmapFilterMode::Linear,
            "sampling a texel {} times wants a linear walk between mips",
            asked.anisotropy_clamp
        );
    }

    /// Spec 0113: a run that asks for no window gets the whole frame, and
    /// one that asks for more than the frame gets the frame.
    ///
    /// **Because wgpu takes the process with it otherwise.** A scissor
    /// reaching past its target is a validation error, and the rectangle
    /// comes from a game that is working in the window's pixels while the
    /// window is being dragged to another size.
    #[test]
    fn a_scissor_is_cut_to_the_frame_it_is_drawn_into() {
        let whole = (800u32, 600u32);

        assert_eq!(scissor_of(None, whole, 1.0), (0, 0, 800, 600));
        assert_eq!(
            scissor_of(
                Some((glam::vec2(10.0, 20.0), glam::vec2(110.0, 70.0))),
                whole,
                1.0
            ),
            (10, 20, 100, 50)
        );
        assert_eq!(
            scissor_of(
                Some((glam::vec2(-50.0, -50.0), glam::vec2(9999.0, 9999.0))),
                whole,
                1.0
            ),
            (0, 0, 800, 600)
        );
        assert_eq!(
            scissor_of(
                Some((glam::vec2(900.0, 700.0), glam::vec2(950.0, 750.0))),
                whole,
                1.0
            ),
            (800, 600, 0, 0),
            "a panel off the screen draws nothing rather than drawing everything"
        );
    }

    /// Spec 0143: a scissor is in the surface's pixels and the rectangle it
    /// is given is in points, so a 2x display doubles it.
    ///
    /// **Jake found this as a shape hanging in a room.** The arcade's map
    /// is cut to its panel in the window's bottom corner. On his Mac the
    /// scissor landed at half that place and half that size, up near the
    /// middle of the screen, so the map was cut away to nothing and the one
    /// corner of a room rectangle that reached the stray box was drawn
    /// there instead: a flat cream quadrilateral in mid air, 2026-12-09.
    ///
    /// Nothing caught it because `scale_factor` is 1 wherever there is no
    /// window. Every offscreen render, every picture test and every
    /// screenshot had the two units agreeing by accident, which is why the
    /// control below is the whole of the old behaviour and passes at 1.
    #[test]
    fn a_scissor_counts_pixels_where_the_rectangle_counted_points() {
        let whole = (1600u32, 1264u32);
        // xanadu's map panel in a window 800 points across: 224 wide, 22 in
        // from each edge, less a 3 point border.
        let panel = Some((glam::vec2(557.0, 389.0), glam::vec2(775.0, 607.0)));

        assert_eq!(
            scissor_of(panel, whole, 2.0),
            (1114, 778, 436, 436),
            "a panel in the bottom corner of a 2x window is cut in the \
             bottom corner of the surface"
        );

        // the control: the same call at the scale that hid this for a year
        assert_eq!(
            scissor_of(panel, whole, 1.0),
            (557, 389, 218, 218),
            "at 1x the two units agree, which is why no test saw this"
        );
    }

    /// Spec 0107: every mesh's triangles are in the pool at the offset it
    /// recorded, and a mesh added after another does not move it.
    ///
    /// **A buffer a mesh is a buffer a shader cannot index.** That is the
    /// whole reason spec 0098's tracer reads boxes instead of the meshes it
    /// is standing in front of, and the pool is what takes the reason away.
    /// Spec 0127: every upload hands wgpu's staging back, because nothing
    /// else does and a `load` is hundreds of uploads with no frame between
    /// them.
    ///
    /// **A count and not a measurement.** What goes wrong is memory, and
    /// memory is the one thing a test here cannot read portably: the fault
    /// showed as 130.53 GB on somebody's desk, not as a number any assertion
    /// could reach. So the renderer counts the times it handed the staging
    /// back and this asks that an upload is one of them. Take either call
    /// out and this fails; that is the whole of what it is for.
    #[test]
    fn every_upload_hands_the_staging_back() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(16, 16)) else {
            return;
        };

        let before = renderer.staged_back();

        renderer.add_texture(&crate::texture::TextureData::from_pixels(
            1,
            1,
            vec![255, 255, 255, 255],
        ));

        let after_a_texture = renderer.staged_back();

        assert!(
            after_a_texture > before,
            "a texture staged its bytes and kept them"
        );

        renderer.add_mesh(&crate::mesh::MeshData::plane());

        assert!(
            renderer.staged_back() > after_a_texture,
            "a mesh staged its bytes and kept them"
        );
    }

    /// What this holds is the claim the passes rely on: a mesh is a range,
    /// and ranges do not move under each other.
    #[test]
    fn the_pool_holds_every_mesh_where_it_says() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(16, 16)) else {
            return;
        };

        let of = |n: u32| {
            let vertices = (0..n)
                .map(|v| {
                    crate::mesh::Vertex::new([v as f32, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0])
                })
                .collect::<Vec<_>>();
            let indices = (0..n).collect::<Vec<u32>>();

            MeshData::new(vertices, indices)
        };

        let (one, two, three) = (of(3), of(6), of(9));
        let ids = [
            renderer.add_mesh(&one),
            renderer.add_mesh(&two),
            renderer.add_mesh(&three),
        ];

        for (id, data) in ids.iter().zip([&one, &two, &three]) {
            let mesh = &renderer.meshes[id.0];
            let v = mesh.first_vertex as usize;
            let i = mesh.first_index as usize;

            assert_eq!(
                mesh.index_count as usize,
                data.indices.len(),
                "a mesh of {} indices says it has {}",
                data.indices.len(),
                mesh.index_count
            );
            assert_eq!(
                &renderer.pooled_vertices[v..v + data.vertices.len()],
                data.vertices.as_slice(),
                "mesh {} is not in the pool where it says it is",
                id.0
            );
            assert_eq!(
                &renderer.pooled_indices[i..i + data.indices.len()],
                data.indices.as_slice(),
                "mesh {}'s indices are not where it says they are",
                id.0
            );
        }

        // and the ranges are laid end to end rather than on top of each
        // other, which is the fault a pool can have that a buffer a mesh
        // cannot
        let starts: Vec<u32> = ids
            .iter()
            .map(|id| renderer.meshes[id.0].first_index)
            .collect();

        assert_eq!(starts, vec![0, 3, 9], "the ranges overlap: {:?}", starts);
    }

    /// Spec 0107: a mesh handed over again every frame does not grow the
    /// pools for ever.
    ///
    /// **The leak this had, and the reason the spec's own out of scope is
    /// not the whole rule.** That paragraph says a mesh that grows takes a
    /// new range and leaves its old one dead, on the grounds that nothing
    /// rebuilds a mesh per frame. Three things do: xanadu hands over the
    /// garden's pond, the baths' water and the tesseract on every single
    /// frame, so appending each time grew the pool for as long as the game
    /// ran.
    #[test]
    fn an_updated_mesh_does_not_grow_the_pools_for_ever() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(16, 16)) else {
            return;
        };

        let id = renderer.add_mesh(&MeshData::cube());
        let after = (
            renderer.pooled_vertices.len(),
            renderer.pooled_indices.len(),
            renderer.pooled_nodes.len(),
            renderer.pooled_tris.len(),
        );

        // the same shape moved, which is what a water surface is
        for n in 0..100 {
            let mut data = MeshData::cube();

            for vertex in data.vertices.iter_mut() {
                vertex.position[1] += (n as f32 * 0.31).sin() * 0.2;
            }

            renderer.update_mesh(id, &data);
        }

        assert_eq!(
            (
                renderer.pooled_vertices.len(),
                renderer.pooled_indices.len(),
                renderer.pooled_nodes.len(),
                renderer.pooled_tris.len(),
            ),
            after,
            "a hundred updates of one mesh moved the pools"
        );

        // and the mesh still traces where it was moved to, which is what
        // says the tree went in rather than being skipped
        let mut scene = Scene::new();
        scene.push(id, &crate::mesh::Transform::new());
        renderer.upload_top(&scene);

        let top = 0.5 + (99.0f32 * 0.31).sin() * 0.2;
        let (t, _) = renderer
            .met_in_the_world(glam::vec3(0.0, 10.0, 0.0), -glam::Vec3::Y)
            .expect("the moved cube is not there");

        assert!(
            (t - (10.0 - top)).abs() < 1e-3,
            "the cube's top reads at {} and was moved to {}",
            10.0 - t,
            top
        );
    }

    /// Spec 0149: what a creeping mesh costs is what changed, not what else
    /// is in the building.
    ///
    /// **A mesh that creeps** is what xanadu's field pond and the baths'
    /// crust of foam are: handed over every frame with a few more triangles
    /// than last time. Each one used to take a new buffer and copy the whole
    /// pool into it, so the same sixty updates cost twenty times as much in
    /// a building with twenty times as much in it.
    ///
    /// So the measurement is two buildings and the same sixty updates. A
    /// bound on the bytes would only say what today's numbers are; this says
    /// the thing the fault was.
    #[test]
    fn a_creeping_mesh_costs_what_changed_and_not_what_else_is_pooled() {
        /// `n` cubes in one mesh, so the count can be made to creep.
        fn cubes(n: usize) -> MeshData {
            let one = MeshData::cube();
            let mut data = MeshData::default();

            for _ in 0..n {
                let over = data.vertices.len() as u32;

                data.vertices.extend(one.vertices.iter().copied());
                data.indices.extend(one.indices.iter().map(|i| i + over));
            }

            data
        }

        /// What sixty creeping updates cost with `others` other meshes in
        /// the pool, and how much is in the pool when they start.
        fn creeping(others: usize) -> Option<(Pooling, usize)> {
            let mut renderer = pollster::block_on(Renderer::offscreen(16, 16))?;

            for _ in 0..others {
                renderer.add_mesh(&cubes(20));
            }

            let creeping = renderer.add_mesh(&cubes(1));
            let before = renderer.pooling();
            let pool = renderer.pooled_vertices.len();

            for n in 1..=60 {
                renderer.update_mesh(creeping, &cubes(n));
            }

            let now = renderer.pooling();

            Some((
                Pooling {
                    made: now.made - before.made,
                    written: now.written - before.written,
                },
                pool,
            ))
        }

        let Some((small, few)) = creeping(4) else {
            return;
        };
        let (big, many) = creeping(80).expect("the second renderer");

        assert!(
            many > few * 8,
            "the two buildings hold {} and {} vertices and are meant to differ",
            few,
            many
        );
        assert!(
            big.written < small.written * 3 / 2,
            "the same sixty updates wrote {} bytes in the small building and {} in the big one",
            small.written,
            big.written
        );
        // **The big building and not the small one.** In the small one the
        // creeping mesh is most of the pool, so half again of the pool is
        // passed on most updates and the buffer is honestly made again.
        assert!(
            big.made <= 16,
            "sixty creeping updates made {} buffers, and four is one growth of all four pools",
            big.made
        );
    }

    /// Spec 0107: the top level holds every instance the frame draws, and a
    /// ray that misses them all misses.
    #[test]
    fn the_structure_holds_what_the_frame_draws() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(16, 16)) else {
            return;
        };

        let cube = renderer.add_mesh(&MeshData::cube());
        let mut scene = Scene::new();
        let mut places = Vec::new();

        for x in 0..6 {
            for z in 0..7 {
                let at = glam::vec3(x as f32 * 2.0, 0.0, z as f32 * 2.0);

                scene.push(cube, &crate::mesh::Transform::at(at));
                places.push(at);
            }
        }

        let held = renderer.upload_top(&scene);

        assert_eq!(held as usize, places.len(), "the top level lost instances");

        // every instance is in exactly one leaf, which is what makes the
        // leaves a partition of the frame rather than a sample of it
        let mut seen = vec![0u32; places.len()];

        for leaf in renderer.topped.iter().filter(|node| node.is_leaf()) {
            for n in leaf.first..leaf.first + leaf.count {
                seen[n as usize] += 1;
            }
        }

        assert!(
            seen.iter().all(|times| *times == 1),
            "some instance is in no leaf or in two"
        );

        // and each one is where it was put
        for at in &places {
            let (t, normal) = renderer
                .met_in_the_world(*at + glam::Vec3::Y * 10.0, -glam::Vec3::Y)
                .unwrap_or_else(|| panic!("nothing at {:?}", at));

            assert!(
                (t - 9.5).abs() < 1e-4,
                "the cube at {:?} reads at {}",
                at,
                t
            );
            assert!(
                normal.dot(glam::Vec3::Y) > 0.99,
                "its top faces {:?}",
                normal
            );
        }

        // while a ray over the top of the whole frame meets nothing
        assert!(
            renderer
                .met_in_the_world(glam::vec3(-20.0, 40.0, -20.0), glam::Vec3::X)
                .is_none(),
            "a ray well clear of the frame met something"
        );
    }

    /// Spec 0107: the structure is built when an instance moves and left
    /// alone when nothing does.
    #[test]
    fn it_refits_only_what_moved() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(16, 16)) else {
            return;
        };

        let cube = renderer.add_mesh(&MeshData::cube());
        let standing = |at: glam::Vec3| {
            let mut scene = Scene::new();

            for n in 0..20 {
                scene.push(cube, &crate::mesh::Transform::at(glam::Vec3::X * n as f32));
            }

            scene.push(cube, &crate::mesh::Transform::at(at));

            scene
        };

        let still = standing(glam::vec3(0.0, 4.0, 0.0));

        renderer.upload_top(&still);

        let once = renderer.tops_built;

        assert_eq!(once, 1, "the first frame built {} structures", once);

        // the same frame again, which is what a scene that is reset and
        // pushed the same way every frame looks like from here
        for _ in 0..5 {
            renderer.upload_top(&standing(glam::vec3(0.0, 4.0, 0.0)));
        }

        assert_eq!(
            renderer.tops_built, once,
            "five frames of a still scene built the structure again"
        );

        // and one thing moving builds it
        renderer.upload_top(&standing(glam::vec3(0.0, 4.5, 0.0)));

        assert_eq!(
            renderer.tops_built,
            once + 1,
            "an instance moved and nothing was rebuilt"
        );

        let (t, _) = renderer
            .met_in_the_world(glam::vec3(0.0, 10.0, 0.0), -glam::Vec3::Y)
            .expect("the moved cube is not there");

        assert!(
            (t - 5.0).abs() < 1e-4,
            "the cube moved to 4.5 has its top at {}",
            10.0 - t
        );
    }

    /// Spec 0107: a mesh that is a box traces the same hits as that box did,
    /// which is the old path's own answer held against the new one.
    #[test]
    fn a_box_mesh_traces_like_the_box() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(16, 16)) else {
            return;
        };

        let cube = renderer.add_mesh(&MeshData::cube());
        let at = glam::vec3(1.5, 0.75, -2.0);
        let size = glam::vec3(3.0, 1.5, 4.0);
        let mut scene = Scene::new();

        scene.push(
            cube,
            &crate::mesh::Transform {
                position: at,
                rotation: glam::Quat::IDENTITY,
                scale: size,
            },
        );
        renderer.upload_top(&scene);

        // the box spec 0098 would have been handed for the same thing
        let boxy = Aabb::from_center_size(at, size);
        let mut hits = 0;

        for n in 0..200 {
            let a = n as f32 * 0.41;
            let from = at
                + glam::vec3(a.sin(), (a * 0.7).cos() * 0.5 + 0.4, (a * 1.3).cos()).normalize()
                    * 12.0;
            let way = (at + glam::vec3((a * 2.1).sin(), (a * 1.1).sin(), (a * 0.3).cos()) * 0.6
                - from)
                .normalize();
            let ray = crate::collision::Ray::new(from, way);
            let theirs = ray.hit_aabb(&boxy);
            let ours = renderer.met_in_the_world(from, way);

            match (theirs, ours) {
                (Some(theirs), Some((t, normal))) => {
                    hits += 1;

                    assert!(
                        (t - theirs.distance).abs() < 1e-3,
                        "ray {} meets the mesh at {} and the box at {}",
                        n,
                        t,
                        theirs.distance
                    );
                    assert!(
                        normal.dot(theirs.normal) > 0.99,
                        "ray {} meets a face facing {:?} and the box's {:?}",
                        n,
                        normal,
                        theirs.normal
                    );
                }
                (None, None) => {}
                (theirs, ours) => panic!(
                    "ray {} from {:?} along {:?}: the box says {:?} and the mesh says {:?}",
                    n, from, way, theirs, ours
                ),
            }
        }

        assert!(
            hits > 100,
            "only {} of 200 rays hit, which proves little",
            hits
        );
    }

    /// Spec 0107: a ray against a turned instance hits where the drawn
    /// triangle is, which is the thing instance space is for.
    ///
    /// **Held against the triangles the vertex stage would put in the
    /// world**, rather than against a second account of where the mesh
    /// ought to be. That is the whole fault this spec is written against,
    /// so the oracle here is the mesh's own vertices through the instance's
    /// own matrix and nothing else.
    #[test]
    fn a_turned_instance_is_hit_where_it_is_drawn() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(16, 16)) else {
            return;
        };

        let data = MeshData::cube();
        let cube = renderer.add_mesh(&data);
        let mut scene = Scene::new();
        let standing = [
            crate::mesh::Transform {
                position: glam::vec3(2.0, 1.0, -3.0),
                rotation: glam::Quat::from_rotation_y(0.7),
                scale: glam::vec3(1.0, 2.5, 1.0),
            },
            crate::mesh::Transform {
                position: glam::vec3(-4.0, 0.5, 1.0),
                rotation: glam::Quat::from_euler(glam::EulerRot::YXZ, 1.9, 0.4, -0.3),
                scale: glam::Vec3::splat(1.6),
            },
        ];

        for one in &standing {
            scene.push(cube, one);
        }

        renderer.upload_top(&scene);

        // where the vertex stage would put every triangle of them
        let mut drawn: Vec<(glam::Vec3, glam::Vec3, glam::Vec3)> = Vec::new();

        for one in &standing {
            let model = one.matrix();

            for face in data.indices.as_chunks::<3>().0 {
                let corner = |n: usize| {
                    model.transform_point3(glam::Vec3::from(
                        data.vertices[face[n] as usize].position,
                    ))
                };

                drawn.push((corner(0), corner(1), corner(2)));
            }
        }

        let mut hits = 0;

        for n in 0..300 {
            let a = n as f32 * 0.29;
            let from = glam::vec3(
                a.sin() * 9.0,
                (a * 0.6).cos() * 5.0 + 1.0,
                (a * 1.4).cos() * 9.0,
            );
            let aim = standing[n % standing.len()].position
                + glam::vec3((a * 2.3).sin(), (a * 0.9).cos(), (a * 1.7).sin()) * 0.5;
            let way = (aim - from).normalize();

            // the nearest of the triangles as they are drawn
            let theirs = drawn
                .iter()
                .filter_map(|(x, y, z)| met_a_triangle(*x, *y, *z, from, way))
                .filter(|(t, _)| *t >= 0.0)
                .min_by(|(one, _), (two, _)| one.total_cmp(two));
            let ours = renderer.met_in_the_world(from, way);

            match (theirs, ours) {
                (Some((t, normal)), Some((ours, faces))) => {
                    hits += 1;

                    assert!(
                        (t - ours).abs() < 1e-3,
                        "ray {} meets a drawn triangle at {} and the structure says {}",
                        n,
                        t,
                        ours
                    );
                    assert!(
                        faces.dot(normal).abs() > 0.99,
                        "ray {} meets a face facing {:?} and the drawn one faces {:?}",
                        n,
                        faces,
                        normal
                    );
                }
                (None, None) => {}
                (theirs, ours) => panic!(
                    "ray {} from {:?} along {:?}: drawn {:?}, structure {:?}",
                    n, from, way, theirs, ours
                ),
            }
        }

        assert!(
            hits > 150,
            "only {} of 300 rays hit, which proves little",
            hits
        );
    }

    /// Spec 0094 and spec 0095. Two mirrors facing each other, with the eye
    /// between them.
    ///
    /// **Each one is drawn twice, because a target is right for one camera.**
    /// Spec 0092's glass samples by screen position, so what a pane shows
    /// belongs to the pass that drew it. On the screen a mirror wants the
    /// eye reflected in it. Inside the mirror facing it, the same panes want
    /// that other mirror's camera reflected in it. One texture held one of
    /// them, and whichever was chosen the other went black: both were
    /// shipped on 2026-11-09 and Jake reported both within the hour.
    #[test]
    fn each_mirror_is_drawn_once_for_the_screen_and_once_for_the_other() {
        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);

        let ahead = Mirror::hung(
            &[TextureId(1), TextureId(11)],
            glam::vec3(0.0, 0.0, -4.0),
            glam::Vec3::Z,
        );
        let behind_you = Mirror::hung(
            &[TextureId(2), TextureId(12)],
            glam::vec3(0.0, 0.0, 4.0),
            -glam::Vec3::Z,
        );
        let both = [ahead, behind_you];

        let order = in_what_order(&eye, &both);

        assert_eq!(order.len(), 4, "two mirrors are four pictures");

        // the inside ones first, so the screen's ones sample this frame's
        assert_eq!(
            order.iter().map(|(target, _)| *target).collect::<Vec<_>>(),
            vec![
                ahead.chain()[1],
                behind_you.chain()[1],
                ahead.target(),
                behind_you.target()
            ],
        );

        let of = |target: TextureId| {
            both.iter()
                .find(|m| m.level_of(target).is_some())
                .copied()
                .unwrap()
        };

        // **A camera looking away from its own glass is not a fault here.**
        // It was treated as one all morning. Where a mirror's glass lands on
        // a picture, the ray that got there reflects into the half-space its
        // clip plane keeps, so there is something to draw at exactly those
        // pixels. Where it lands nowhere, the picture is empty and nothing
        // samples it. That is why this needs no test of which way anything
        // points, and why two of them went in and came out again.
        for (target, camera) in &order {
            let mirror = of(*target);

            assert!(
                (camera.position - mirror.on_plane).dot(mirror.normal) < 0.0,
                "every one of them is drawn from behind its own glass"
            );
        }

        // **The screen's picture is your own reflection and the inside one
        // is not.** They are different cameras, which is the whole of spec
        // 0094: one texture cannot be both.
        let screen = order
            .iter()
            .find(|(target, _)| *target == ahead.target())
            .unwrap()
            .1;
        let inside = order
            .iter()
            .find(|(target, _)| *target == ahead.chain()[1])
            .unwrap()
            .1;

        assert!(
            screen.position.distance(inside.position) > 1.0,
            "the two pictures of one mirror are drawn from the same place, so \
             one texture would have done"
        );
        assert_eq!(
            screen.position,
            eye.behind(ahead.on_plane, ahead.normal).position,
            "the screen's picture is the eye reflected in the glass"
        );
    }

    /// Spec 0095. One mirror, which is every game that is not a hall of
    /// mirrors, gets exactly the reflection it got before.
    #[test]
    fn a_single_mirror_is_drawn_from_the_eye_as_it_always_was() {
        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);

        let one = Mirror::hung(
            &[TextureId(1), TextureId(11)],
            glam::vec3(0.0, 0.0, -4.0),
            glam::Vec3::Z,
        );
        let order = in_what_order(&eye, &[one]);
        let plainly = eye
            .behind(one.on_plane, one.normal)
            .clipped_at(one.on_plane, one.normal);

        assert_eq!(order.len(), 1);
        assert_eq!(order[0].1.position, plainly.position);
        assert_eq!(order[0].1.aim(), plainly.aim());
    }

    /// Spec 0095. Edge on, every mirror is still drawn, both pictures of it.
    ///
    /// A frame that filled none would leave each one holding a reflection of
    /// somewhere else. Nothing about the order depends on an angle now, so
    /// this holds the thing that used to flicker: there is no threshold left
    /// for a turn to cross.
    #[test]
    fn mirrors_edge_on_to_the_eye_are_all_still_filled() {
        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        // straight along both planes, so neither dot comes out positive
        eye.look_at(glam::Vec3::X);

        let walls = [
            Mirror::hung(
                &[TextureId(1), TextureId(11)],
                glam::vec3(0.0, 0.0, -4.0),
                glam::Vec3::Z,
            ),
            Mirror::hung(
                &[TextureId(2), TextureId(12)],
                glam::vec3(0.0, 0.0, 4.0),
                -glam::Vec3::Z,
            ),
        ];

        assert_eq!(in_what_order(&eye, &walls).len(), walls.len() * 2);
    }

    /// Two mirrors and a chain, for spec 0154's tests.
    ///
    /// Facing each other four metres either side of the origin, so the
    /// arithmetic of each bounce is a round number: reflected in the one
    /// ahead the eye goes to -8, and every level after that is eight
    /// further on the same side.
    fn facing(deep: usize) -> [Mirror; 2] {
        let chain =
            |first: usize| -> Vec<TextureId> { (0..deep).map(|n| TextureId(first + n)).collect() };

        [
            Mirror::hung(&chain(1), glam::vec3(0.0, 0.0, -4.0), glam::Vec3::Z),
            Mirror::hung(&chain(21), glam::vec3(0.0, 0.0, 4.0), -glam::Vec3::Z),
        ]
    }

    fn at_the_origin() -> Camera {
        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        eye
    }

    /// Spec 0154. A chain of two is what spec 0091 always did.
    ///
    /// The generalisation is only worth having if it leaves the case it
    /// replaced alone, and this is that case written out: four passes, both
    /// second bounces before either first one.
    #[test]
    fn two_mirrors_two_deep_order_as_they_always_did() {
        let order = in_what_order(&at_the_origin(), &facing(2));
        let ids: Vec<TextureId> = order.iter().map(|(id, _)| *id).collect();

        assert_eq!(
            ids,
            vec![TextureId(2), TextureId(22), TextureId(1), TextureId(21)],
            "the inside pictures first, then the screen's"
        );
    }

    /// Spec 0154. Four deep is eight passes, and the bottom is filled first.
    #[test]
    fn a_longer_chain_is_filled_from_the_bottom() {
        let order = in_what_order(&at_the_origin(), &facing(4));
        let ids: Vec<TextureId> = order.iter().map(|(id, _)| *id).collect();

        assert_eq!(
            ids,
            vec![
                TextureId(4),
                TextureId(24),
                TextureId(3),
                TextureId(23),
                TextureId(2),
                TextureId(22),
                TextureId(1),
                TextureId(21),
            ],
            "deepest level first, both mirrors at each level"
        );
    }

    /// Spec 0154. Each level stands where the level above it in the other
    /// mirror stands, reflected again.
    ///
    /// **This is the whole of the recursion.** Written out for the pair
    /// facing each other across the origin: your reflection in the near
    /// wall is four metres behind it, the far wall's copy of that is eight
    /// further, and so on. If a level were drawn from the wrong camera the
    /// picture inside the picture would be of somewhere else, which is
    /// exactly what the two-deep version looked like at its own bottom.
    #[test]
    fn each_level_looks_through_the_one_before_it() {
        let order = in_what_order(&at_the_origin(), &facing(4));
        let of = |id: usize| {
            order
                .iter()
                .find(|(target, _)| *target == TextureId(id))
                .map(|(_, eye)| eye.position.z)
                .unwrap()
        };

        assert!((of(1) - -8.0).abs() < 0.001, "your own reflection in it");
        assert!((of(2) - -16.0).abs() < 0.001);
        assert!((of(3) - -24.0).abs() < 0.001);
        assert!((of(4) - -32.0).abs() < 0.001);

        assert!((of(21) - 8.0).abs() < 0.001, "and the same the other way");
        assert!((of(22) - 16.0).abs() < 0.001);
        assert!((of(23) - 24.0).abs() < 0.001);
        assert!((of(24) - 32.0).abs() < 0.001);
    }

    /// Spec 0154. A pane drawn into level n shows level n+1.
    ///
    /// **This is what makes the recession go.** Before, a pane inside any
    /// target wore the one fixed `inside` picture, so there was one step
    /// down and no more.
    #[test]
    fn a_pane_inside_a_mirror_wears_the_next_level_down() {
        let mut scene = Scene::new();

        for mirror in facing(4) {
            scene.mirror(mirror.chain(), mirror.on_plane, mirror.normal);
        }

        // on the screen, a pane wears what the game hung on it
        assert_eq!(
            pane_wears(&scene, TextureId(1), None),
            TextureId(1),
            "nothing is swapped outside a target pass"
        );

        // and inside each level, the one below it
        assert_eq!(
            pane_wears(&scene, TextureId(1), Some(TextureId(1))),
            TextureId(2)
        );
        assert_eq!(
            pane_wears(&scene, TextureId(1), Some(TextureId(22))),
            TextureId(3)
        );
        assert_eq!(
            pane_wears(&scene, TextureId(21), Some(TextureId(3))),
            TextureId(24)
        );
    }

    /// Spec 0154, keeping spec 0091's ending: the last level holds no glass.
    #[test]
    fn the_deepest_pass_has_no_glass_in_it() {
        let mut scene = Scene::new();

        for mirror in facing(4) {
            scene.mirror(mirror.chain(), mirror.on_plane, mirror.normal);
        }

        assert!(!is_the_deepest(&scene, None));
        assert!(!is_the_deepest(&scene, Some(TextureId(1))));
        assert!(!is_the_deepest(&scene, Some(TextureId(3))));
        assert!(
            is_the_deepest(&scene, Some(TextureId(4))),
            "the bottom of one chain"
        );
        assert!(
            is_the_deepest(&scene, Some(TextureId(24))),
            "and of the other"
        );
    }

    /// Spec 0154. One picture apiece is a mirror with nothing in it but the
    /// room, which is a hall of mirrors that has been switched off rather
    /// than a panic or a black pane.
    #[test]
    fn a_chain_of_one_is_a_mirror_that_shows_no_mirror() {
        let walls = facing(1);
        let order = in_what_order(&at_the_origin(), &walls);

        assert_eq!(order.len(), 2, "one pass each");

        let mut scene = Scene::new();

        for mirror in walls {
            scene.mirror(mirror.chain(), mirror.on_plane, mirror.normal);
        }

        assert!(
            is_the_deepest(&scene, Some(TextureId(1))),
            "its only picture is also its deepest, so it carries no glass"
        );
    }

    /// Spec 0086. The rule the engine owns, which is pure arithmetic and
    /// wants no card.
    #[test]
    fn a_backdrop_is_scaled_to_sit_inside_the_far_plane() {
        // a mesh built round its own middle, reaching 1 from the origin
        let unit = crate::collision::Aabb::new(glam::Vec3::splat(-1.0), glam::Vec3::splat(1.0));
        let by = backdrop_scale(&unit, 100.0);

        assert!(
            (by * 3.0f32.sqrt() - 90.0).abs() < 0.01,
            "its furthest corner should land on nine tenths of the far plane"
        );
    }

    /// **The one that was wrong.** Half the bounding box's diagonal is the
    /// reach only for a mesh built round its middle. The arcade's sky is a
    /// dome sprung from its rim, so its origin is on its underside: the
    /// box diagonal reads a fifth short and the sky went a fifth too big,
    /// which put its four corners back through the far plane.
    #[test]
    fn a_dome_is_measured_from_its_rim_and_not_from_the_middle_of_its_box() {
        // 19 across and 12 tall, springing from y nought, which is the
        // arcade's own sky
        let dome =
            crate::collision::Aabb::new(glam::vec3(-9.5, 0.0, -9.5), glam::vec3(9.5, 12.0, 9.5));
        let half_a_diagonal = (dome.max - dome.min).length() * 0.5;
        let from_the_origin = dome.max.length();

        assert!(
            from_the_origin > half_a_diagonal * 1.15,
            "the two readings have to differ or this test proves nothing: \
             {} against {}",
            from_the_origin,
            half_a_diagonal
        );

        let by = backdrop_scale(&dome, 100.0);

        assert!(
            (by * from_the_origin - 90.0).abs() < 0.01,
            "scaled {} it reaches {} and the far plane is 100",
            by,
            by * from_the_origin
        );
        assert!(
            by * from_the_origin < 100.0,
            "and that has to be inside it, which is the whole point"
        );
    }

    /// A mesh with no size at all is a division by nought and a backdrop
    /// scaled to infinity.
    #[test]
    fn a_backdrop_with_no_size_is_scaled_to_nothing() {
        let nothing = crate::collision::Aabb::new(glam::Vec3::ZERO, glam::Vec3::ZERO);

        assert_eq!(backdrop_scale(&nothing, 100.0), 0.0);
    }

    /// Spec 0056: a game that waits for the display always gets Fifo, and one
    /// that does not gets the best the surface will give it.
    ///
    /// Asked of the surface rather than assumed, like the sample count in
    /// spec 0052. `Immediate` is the one that never waits and not every
    /// device has it.
    #[test]
    fn the_present_mode_is_what_the_surface_will_give() {
        use wgpu::PresentMode::*;

        // every game but the one that measures, on any surface at all
        for offered in [
            vec![Fifo],
            vec![Fifo, Immediate, Mailbox],
            vec![Mailbox, Fifo],
            vec![],
        ] {
            assert_eq!(
                Presenting::WaitForTheDisplay.out_of(&offered),
                Fifo,
                "offered {:?}",
                offered
            );
        }

        // and the one that does not wait takes the best on offer
        assert_eq!(
            Presenting::AsFastAsItWill.out_of(&[Fifo, Mailbox, Immediate]),
            Immediate,
            "Immediate is the one that never waits"
        );
        assert_eq!(
            Presenting::AsFastAsItWill.out_of(&[Fifo, Mailbox]),
            Mailbox,
            "and Mailbox is the next best"
        );
        assert_eq!(
            Presenting::AsFastAsItWill.out_of(&[Fifo]),
            Fifo,
            "a surface with neither still has to draw"
        );
        assert_eq!(
            Presenting::AsFastAsItWill.out_of(&[]),
            Fifo,
            "and so does one that offers nothing"
        );
    }

    /// Spec 0056: what a frame drew is counted as it is drawn, instances and
    /// all, so a number that moves can be attributed.
    #[test]
    fn a_draw_is_counted_with_its_instances() {
        let mut counted = Counted::default();

        // one cube, which is twelve triangles
        counted.saw(36, 1);
        assert_eq!(counted.draws, 1);
        assert_eq!(counted.triangles, 12);

        // and a thousand of them in one instanced call, which is one draw
        // and a thousand times the triangles
        counted.saw(36, 1000);
        assert_eq!(counted.draws, 2, "instancing is one draw");
        assert_eq!(counted.triangles, 12 + 12_000);

        // a mesh with no indices is not a draw at all
        let mut empty = Counted::default();
        empty.saw(0, 10);
        assert_eq!(empty.triangles, 0);
    }

    /// Spec 0053: what is drawn through is sRGB whatever the surface offers.
    ///
    /// The browser's list is the case this exists for. A canvas can be
    /// configured as `rgba8unorm`, `bgra8unorm` or `rgba16float` and nothing
    /// else, so there is no sRGB format in it to find, and drawing linear
    /// light into one of those without the encode is what took the arcade's
    /// lights out on the site.
    #[test]
    fn what_is_drawn_through_is_always_srgb() {
        use wgpu::TextureFormat::*;

        // a browser, which offers nothing sRGB at all
        let (surface, drawn) = formats(&[Bgra8Unorm, Rgba8Unorm, Rgba16Float]);
        assert_eq!(surface, Bgra8Unorm, "the canvas takes what it can be given");
        assert_eq!(drawn, Bgra8UnormSrgb, "and is drawn through sRGB");
        assert!(drawn.is_srgb());

        // a native surface, which offers one, and where the two are one thing
        let (surface, drawn) = formats(&[Bgra8Unorm, Bgra8UnormSrgb]);
        assert_eq!(surface, Bgra8UnormSrgb, "an sRGB surface is taken as it is");
        assert_eq!(drawn, surface, "and nothing is laid over it");

        // and whatever is offered, what is drawn through encodes
        for offered in [
            vec![Rgba8Unorm],
            vec![Bgra8Unorm],
            vec![Rgba8UnormSrgb, Rgba8Unorm],
            vec![Bgra8Unorm, Rgba8Unorm],
        ] {
            let (surface, drawn) = formats(&offered);

            assert!(
                drawn.is_srgb(),
                "offered {:?}, drawn through {:?}",
                offered,
                drawn
            );
            assert!(
                offered.contains(&surface),
                "the surface was configured as {:?}, which was not offered",
                surface
            );
            assert_eq!(
                drawn.remove_srgb_suffix(),
                surface.remove_srgb_suffix(),
                "the view and the surface are the same format underneath"
            );
        }
    }

    /// Spec 0042: a buffer that can take the new bytes is written into rather
    /// than replaced, which is what makes a surface stepped every frame cost
    /// no allocation at all after the first.
    #[test]
    fn a_buffer_that_fits_is_kept() {
        assert_eq!(
            room(4096, 4096),
            None,
            "an exact fit asked for a new buffer"
        );
        assert_eq!(room(4096, 2048), None);
    }

    /// Spec 0042: and one too small is replaced with one big enough.
    #[test]
    fn a_buffer_too_small_is_replaced() {
        assert_eq!(room(2048, 4096), Some(4096));
        assert_eq!(room(0, 4), Some(4));
    }

    /// Spec 0042: a buffer is never shrunk.
    ///
    /// A mesh that grows and shrinks would otherwise allocate twice for every
    /// shape it has already had, which is the common case for anything built
    /// from a count that moves.
    #[test]
    fn a_buffer_is_never_shrunk() {
        assert_eq!(
            room(1 << 20, 16),
            None,
            "a big buffer was given up for a small write"
        );
    }

    /// Spec 0060: the instance buffer asks for twice what it needs, and never
    /// for more than this device said it would give.
    ///
    /// Doubling is what made four million cubes draw without an allocation a
    /// frame. Doubling with no ceiling is what killed the frame at a million
    /// and a half: 256 MB is the room a device usually gives, and the ask
    /// went past it.
    #[test]
    fn a_buffer_asks_for_no_more_than_the_device_will_give() {
        const MOST: u64 = 256 << 20;

        assert_eq!(
            instance_room(1 << 20, 1 << 10, MOST),
            None,
            "a buffer that already holds it was made again"
        );
        assert_eq!(
            instance_room(1 << 20, (1 << 20) + 1, MOST),
            Some(2 << 20),
            "a buffer that grew by a byte did not double"
        );
        assert_eq!(
            instance_room(200 << 20, 210 << 20, MOST),
            Some(MOST),
            "doubling past what the device gives was asked for anyway"
        );
    }

    /// Spec 0070: every run lies where the one before it ended, with
    /// nothing between them.
    ///
    /// The runs are written one at a time now, each at its own offset, so
    /// this arithmetic is the only thing putting them in the right places.
    /// A gap would be read as instances nobody wrote, which is a hole in
    /// the world made of whatever the buffer held before.
    #[test]
    fn every_run_is_written_where_it_lies() {
        assert_eq!(where_they_lie(&[3, 1, 4]), (vec![0, 3, 4], 8));
        assert_eq!(where_they_lie(&[]), (vec![], 0));
        assert_eq!(
            where_they_lie(&[0, 5]),
            (vec![0, 0], 5),
            "an empty run moved the one after it"
        );

        // and the general shape of it: each base is the sum of what came
        // before, which is what "nothing between them" means
        let lengths = [7usize, 11, 0, 29, 3];
        let (bases, all) = where_they_lie(&lengths);

        for (n, base) in bases.iter().enumerate() {
            assert_eq!(*base as usize, lengths[..n].iter().sum::<usize>());
        }

        assert_eq!(all, lengths.iter().sum::<usize>());
    }

    /// Spec 0069: a run that will not fit is left out whole, and the ones
    /// before it are still drawn.
    #[test]
    fn what_does_not_fit_is_left_out_whole() {
        // four runs of a thousand into a buffer that holds two and a half
        // thousand: two fit, and the third is left out rather than the
        // first five hundred of it being drawn
        assert_eq!(what_fits(&[1000, 1000, 1000, 1000], 2500), (2, 2000));
        assert_eq!(
            what_fits(&[1000, 1000], 2500),
            (2, 0),
            "a scene that fits had something turned away"
        );
        assert_eq!(
            what_fits(&[4000], 2500),
            (0, 4000),
            "one run too big for any buffer was drawn anyway"
        );
        assert_eq!(what_fits(&[], 2500), (0, 0));
        // and a small run after a large one goes too, rather than being
        // packed into the gap the large one left
        assert_eq!(what_fits(&[2000, 1000, 10], 2500), (1, 1010));
    }

    /// Spec 0069: a buffer is never asked for more than the device gives.
    ///
    /// **Spec 0060 decided the other way and was wrong.** It asked for the
    /// whole of what a scene wanted even after the device had said no, on
    /// the grounds that the device would refuse it out loud rather than
    /// two thirds of a scene being drawn and called a frame. The out loud
    /// is a fatal validation error from inside wgpu, which is not this
    /// engine saying anything, and it is the only cap here that kills the
    /// game instead of saying what it turned away.
    #[test]
    fn a_buffer_never_asks_for_more_than_the_device_gives() {
        const MOST: u64 = 256 << 20;

        assert_eq!(
            instance_room(1 << 20, 300 << 20, MOST),
            Some(MOST),
            "a buffer was asked for more than this device will give"
        );
        assert_eq!(
            instance_room(1 << 20, MOST, MOST),
            Some(MOST),
            "a scene that exactly fits was not given the room"
        );
    }

    /// Spec 0042: and nothing to write asks for no buffer.
    ///
    /// An empty mesh is legal to upload, so it is legal to update to. wgpu
    /// refuses a buffer with nothing in it, so the mesh keeps the placeholder
    /// it was built with and draws nothing by its index count.
    #[test]
    fn empty_data_asks_for_nothing() {
        assert_eq!(room(4, 0), None);
        assert_eq!(MeshData::new(Vec::new(), Vec::new()).indices.len(), 0);
    }

    #[test]
    fn the_2d_pipeline_ignores_depth() {
        // quads and text keep painting over each other in push order
        assert!(QUAD_DEPTH_STENCIL.is_none());
    }
}

#[cfg(test)]
mod uniform_tests {
    use super::*;
    use crate::lighting::{PointLight, SpotLight, MAX_POINT_LIGHTS, MAX_SPOT_LIGHTS};

    #[test]
    fn the_scene_uniform_is_laid_out_for_the_gpu() {
        // a uniform block wants each field on a 16 byte boundary
        assert_eq!(
            std::mem::size_of::<SceneUniform>(),
            64 + 16 * 8 + 64 + 16 + 32 * MAX_POINT_LIGHTS + 16 + 128 * MAX_SPOT_LIGHTS + 16 + 16
        );
        assert_eq!(
            std::mem::offset_of!(SceneUniform, light_view_projection),
            192
        );
        assert_eq!(std::mem::offset_of!(SceneUniform, camera_position), 64);
        assert_eq!(std::mem::offset_of!(SceneUniform, light_direction), 80);
        assert_eq!(std::mem::offset_of!(SceneUniform, light_color), 96);
        assert_eq!(std::mem::offset_of!(SceneUniform, ambient), 112);
        // spec 0121's ball, between the fill and the shadow's matrix
        assert_eq!(std::mem::offset_of!(SceneUniform, light_blocked_by), 128);
        // spec 0122's air, after it
        assert_eq!(std::mem::offset_of!(SceneUniform, air_ball), 144);
        assert_eq!(std::mem::offset_of!(SceneUniform, air_top), 160);
        // spec 0140's air about the eye, after that
        assert_eq!(std::mem::offset_of!(SceneUniform, air_near), 176);
        assert_eq!(std::mem::offset_of!(SceneUniform, point_light_count), 256);
        assert_eq!(std::mem::offset_of!(SceneUniform, point_lights), 272);

        // everything past the lamps moves when there is room for more of them,
        // so these follow the count rather than restating it. Written out as
        // numbers they said the block was laid out for eight lamps and nothing
        // else, which is a test that fails the day the answer changes rather
        // than the day it goes wrong.
        let lamps = 32 * MAX_POINT_LIGHTS;
        let spot_count = 272 + lamps;
        let spots = spot_count + 16;
        let shadow = spots + 128 * MAX_SPOT_LIGHTS;
        let contact = shadow + 16;

        assert_eq!(
            std::mem::offset_of!(SceneUniform, spot_light_count),
            spot_count
        );
        assert_eq!(std::mem::offset_of!(SceneUniform, spot_lights), spots);
        assert_eq!(std::mem::offset_of!(SceneUniform, point_shadow), shadow);
        assert_eq!(std::mem::offset_of!(SceneUniform, contact), contact);

        for offset in [
            0, 64, 80, 96, 112, 128, 144, 208, 224, spot_count, spots, shadow,
        ] {
            assert_eq!(offset % 16, 0, "{} is not on sixteen bytes", offset);
        }
    }

    #[test]
    fn the_uniform_carries_the_light() {
        let mut light = Light::new();
        light.intensity = 0.5;
        let uniform = SceneUniform::new(
            &Camera::new(),
            &light,
            &[],
            &[],
            &shadow::default_bounds(),
            true,
            TheAir::default(),
        );

        assert_eq!(uniform.light_color[3], 0.5);
        // pointing down, as the default light comes from above
        assert!(uniform.light_direction[1] < 0.0);
    }

    #[test]
    fn a_lamp_is_two_vec4s_and_nothing_else() {
        // an array in a uniform block puts each element on sixteen bytes, so a
        // lamp that is not a multiple of that gets padding the Rust side does
        // not know about, and every lamp after the first reads shifted
        assert_eq!(std::mem::size_of::<GpuPointLight>(), 32);
        assert_eq!(std::mem::offset_of!(GpuPointLight, position_range), 0);
        assert_eq!(std::mem::offset_of!(GpuPointLight, color_intensity), 16);
        assert!(std::mem::align_of::<GpuPointLight>() <= 16);
        assert_eq!(
            std::mem::size_of::<[GpuPointLight; MAX_POINT_LIGHTS]>(),
            32 * MAX_POINT_LIGHTS
        );
    }

    #[test]
    fn the_uniform_carries_the_lamps_it_is_given() {
        let lamps = [
            PointLight::new(
                glam::vec3(1.0, 2.0, 3.0),
                glam::vec3(1.0, 0.0, 0.0),
                2.0,
                5.0,
            ),
            PointLight::new(
                glam::vec3(-4.0, 0.0, 0.0),
                glam::vec3(0.0, 1.0, 0.0),
                0.5,
                9.0,
            ),
        ];
        let uniform = SceneUniform::new(
            &Camera::new(),
            &Light::new(),
            &lamps,
            &[],
            &shadow::default_bounds(),
            true,
            TheAir::default(),
        );

        assert_eq!(uniform.point_light_count[0], 2);
        // from the eye, per spec 0051, and the default camera stands at
        // (0, 1, 5), so (1, 2, 3) is two in front of it and one above
        assert_eq!(
            uniform.point_lights[0].position_range,
            [1.0, 1.0, -2.0, 5.0]
        );
        assert_eq!(
            uniform.point_lights[0].color_intensity,
            [1.0, 0.0, 0.0, 2.0]
        );
        assert_eq!(
            uniform.point_lights[1].position_range,
            [-4.0, -1.0, -5.0, 9.0]
        );
        // the rest stay at nothing, so a lamp from a past frame cannot light
        assert_eq!(uniform.point_lights[2].color_intensity, [0.0; 4]);
    }

    #[test]
    fn no_lamps_is_a_count_of_none() {
        let uniform = SceneUniform::new(
            &Camera::new(),
            &Light::new(),
            &[],
            &[],
            &shadow::default_bounds(),
            true,
            TheAir::default(),
        );

        assert_eq!(uniform.point_light_count[0], 0);
        for lamp in uniform.point_lights.iter() {
            assert_eq!(lamp.position_range, [0.0; 4]);
        }
    }

    #[test]
    fn more_lamps_than_fit_are_cut_rather_than_overrunning() {
        let many: Vec<PointLight> = (0..MAX_POINT_LIGHTS + 5)
            .map(|index| {
                PointLight::new(glam::Vec3::splat(index as f32), glam::Vec3::ONE, 1.0, 1.0)
            })
            .collect();
        let uniform = SceneUniform::new(
            &Camera::new(),
            &Light::new(),
            &many,
            &[],
            &shadow::default_bounds(),
            true,
            TheAir::default(),
        );

        assert_eq!(uniform.point_light_count[0] as usize, MAX_POINT_LIGHTS);
    }

    #[test]
    fn a_spot_is_laid_out_for_an_array() {
        // 128 bytes, a multiple of sixteen, or every spot after the first
        // reads shifted by however much padding was inserted
        assert_eq!(std::mem::size_of::<GpuSpotLight>(), 128);
        assert_eq!(std::mem::size_of::<GpuSpotLight>() % 16, 0);
        assert_eq!(std::mem::offset_of!(GpuSpotLight, position_range), 0);
        assert_eq!(std::mem::offset_of!(GpuSpotLight, direction_cos_outer), 16);
        assert_eq!(std::mem::offset_of!(GpuSpotLight, color_intensity), 32);
        assert_eq!(std::mem::offset_of!(GpuSpotLight, cos_inner), 48);
        assert_eq!(std::mem::offset_of!(GpuSpotLight, view_projection), 64);
        assert_eq!(
            std::mem::size_of::<[GpuSpotLight; MAX_SPOT_LIGHTS]>(),
            128 * MAX_SPOT_LIGHTS
        );
    }

    #[test]
    fn the_uniform_carries_the_spots_it_is_given() {
        let spots = [SpotLight::new(
            glam::vec3(0.0, 3.0, 0.0),
            -glam::Vec3::Y,
            glam::vec3(1.0, 0.0, 0.0),
            2.0,
            9.0,
            0.2,
            0.5,
        )];
        let uniform = SceneUniform::new(
            &Camera::new(),
            &Light::new(),
            &[],
            &spots,
            &shadow::default_bounds(),
            true,
            TheAir::default(),
        );

        assert_eq!(uniform.spot_light_count[0], 1);
        // from the eye, per spec 0051, with the default camera at (0, 1, 5)
        assert_eq!(uniform.spot_lights[0].position_range, [0.0, 2.0, -5.0, 9.0]);
        assert_eq!(uniform.spot_lights[0].color_intensity, [1.0, 0.0, 0.0, 2.0]);
        // the wider angle has the smaller cosine, and it is the outer one
        let cos_outer = uniform.spot_lights[0].direction_cos_outer[3];
        let cos_inner = uniform.spot_lights[0].cos_inner[0];
        assert!(cos_outer < cos_inner, "the cone is inside out");
        // and its matrix is real rather than left at zero
        assert!(uniform.spot_lights[0]
            .view_projection
            .iter()
            .any(|v| *v != 0.0));
        assert!(uniform.spot_lights[0]
            .view_projection
            .iter()
            .all(|v| v.is_finite()));

        // the rest stay dark
        assert_eq!(uniform.spot_lights[1].color_intensity, [0.0; 4]);
    }

    #[test]
    fn a_negative_range_reaches_nothing_rather_than_wrapping() {
        let bad = PointLight::new(glam::Vec3::ZERO, glam::Vec3::ONE, 1.0, -3.0);
        let uniform = SceneUniform::new(
            &Camera::new(),
            &Light::new(),
            &[bad],
            &[],
            &shadow::default_bounds(),
            true,
            TheAir::default(),
        );

        assert_eq!(uniform.point_lights[0].position_range[3], 0.0);
    }

    #[test]
    fn a_face_is_a_matrix_and_a_lamp_and_nothing_else() {
        assert_eq!(std::mem::size_of::<GpuPointFace>(), 80);
        assert_eq!(std::mem::offset_of!(GpuPointFace, view_projection), 0);
        assert_eq!(std::mem::offset_of!(GpuPointFace, position_range), 64);
        assert!(std::mem::align_of::<GpuPointFace>() <= 16);
        assert_eq!(
            std::mem::size_of::<[GpuPointFace; POINT_SHADOW_LAYERS]>(),
            80 * POINT_SHADOW_LAYERS
        );
    }

    #[test]
    fn the_uniform_says_where_each_casting_lamp_starts() {
        let lamps = [
            PointLight::new(glam::Vec3::ZERO, glam::Vec3::ONE, 1.0, 5.0),
            PointLight::new(glam::Vec3::X, glam::Vec3::ONE, 1.0, 5.0).casting(),
            PointLight::new(glam::Vec3::Y, glam::Vec3::ONE, 1.0, 5.0),
            PointLight::new(glam::Vec3::Z, glam::Vec3::ONE, 1.0, 5.0).casting(),
        ];
        let uniform = SceneUniform::new(
            &Camera::new(),
            &Light::new(),
            &lamps,
            &[],
            &shadow::default_bounds(),
            true,
            TheAir::default(),
        );

        assert_eq!(uniform.point_shadow[0], 2, "the count is wrong");
        // the lamps that cast, by their place in the array the shader loops over
        assert_eq!(uniform.point_shadow[1], 1);
        assert_eq!(uniform.point_shadow[2], 3);

        // and all four still light, per spec 0022
        assert_eq!(uniform.point_light_count[0], 4);
    }

    #[test]
    fn no_lamp_casting_is_a_count_of_none() {
        let lamps = [PointLight::new(glam::Vec3::ZERO, glam::Vec3::ONE, 1.0, 5.0)];
        let uniform = SceneUniform::new(
            &Camera::new(),
            &Light::new(),
            &lamps,
            &[],
            &shadow::default_bounds(),
            true,
            TheAir::default(),
        );

        assert_eq!(uniform.point_shadow, [0; 4]);
    }

    #[test]
    fn a_casting_lamp_gets_six_layers_and_the_rest_get_none() {
        let lamps =
            [PointLight::new(glam::vec3(0.0, 3.0, 0.0), glam::Vec3::ONE, 1.0, 8.0).casting()];
        let faces = point_faces(&lamps, glam::Vec3::ZERO);

        for (layer, face) in faces.iter().take(6).enumerate() {
            assert_eq!(
                face.position_range,
                [0.0, 3.0, 0.0, 8.0],
                "layer {} is not the lamp's",
                layer
            );
            // and the matrix is the one that face's pass will use
            assert_eq!(
                face.view_projection,
                shadow::face_view_projection(glam::vec3(0.0, 3.0, 0.0), layer, 8.0).to_cols_array()
            );
        }

        // the second lamp's six belong to nobody, and a range of nothing is how
        // the pass knows to draw nothing into them
        for (layer, face) in faces.iter().enumerate().skip(6) {
            assert_eq!(face.position_range[3], 0.0, "layer {} was claimed", layer);
        }
    }

    #[test]
    fn the_faces_and_the_uniform_agree_on_which_lamps_cast() {
        // the shader finds a lamp's layers from its slot in the uniform's table,
        // so the table and the order the passes fill the layers in have to be
        // the same order
        let lamps = [
            PointLight::new(glam::Vec3::X * 2.0, glam::Vec3::ONE, 1.0, 4.0),
            PointLight::new(glam::Vec3::Y * 2.0, glam::Vec3::ONE, 1.0, 4.0).casting(),
            PointLight::new(glam::Vec3::Z * 2.0, glam::Vec3::ONE, 1.0, 4.0).casting(),
        ];
        let camera = Camera::new();
        let uniform = SceneUniform::new(
            &camera,
            &Light::new(),
            &lamps,
            &[],
            &shadow::default_bounds(),
            true,
            TheAir::default(),
        );
        // and both sides have to have moved the world the same way, per spec
        // 0051, or the slot points at a lamp standing somewhere else
        let faces = point_faces(&lamps, camera.position);

        for slot in 0..uniform.point_shadow[0] as usize {
            let lamp = uniform.point_lights[uniform.point_shadow[slot + 1] as usize];
            assert_eq!(
                faces[slot * 6].position_range,
                lamp.position_range,
                "slot {} points at a different lamp than its layers hold",
                slot
            );
        }
    }
}

#[cfg(test)]
mod asked {
    use super::*;

    /// Spec 0162: a cloud's band profile reaches the shader, in the two
    /// words that were spare beside how far its floor climbs.
    #[test]
    fn a_cloud_hands_over_its_band() {
        let mut one = crate::renderer::scene::Cloud {
            at: glam::Vec3::ZERO,
            floor: 1000.0,
            ceiling: 1400.0,
            shape: None,
            across: 4000.0,
            cover: 0.5,
            dense: 0.055,
            drift: glam::Vec3::ZERO,
            reach: 0.0,
            banks: 12.0,
            toward: glam::Vec3::Y,
            sunward: glam::Vec3::Y,
            sunlit: glam::Vec3::ONE,
            ambient: glam::Vec3::splat(0.4),
            rises: 0.05,
            thins: 0.18,
        };

        let words = banded_words(&one);

        assert_eq!(words[0], 12.0, "the bank went missing");
        assert_eq!(words[1], 0.05, "the rise is not where the shader looks");
        assert_eq!(words[2], 0.18, "the thinning is not where the shader looks");

        // and a profile of nothing is held off nought, since the march
        // divides by both
        one.rises = 0.0;
        one.thins = -1.0;

        let words = banded_words(&one);

        assert!(
            words[1] >= cloud::LEAST_BAND && words[2] >= cloud::LEAST_BAND,
            "the shader was handed {:?} to divide by",
            words
        );
    }

    /// Spec 0155. A volume is big enough that a wrong stride draws
    /// something plausible and wrong, which is worse than nothing.
    #[test]
    fn a_volume_that_does_not_match_its_size_is_refused() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(16, 16)) else {
            return;
        };
        let right = vec![0u8; 4 * 4 * 4 * 4];

        assert!(
            renderer.add_volume(4, 4, 4, &right).is_some(),
            "a volume whose bytes match its size was refused, so this proves nothing"
        );
        assert!(
            renderer
                .add_volume(4, 4, 4, &right[..right.len() - 4])
                .is_none(),
            "a volume four bytes short was taken"
        );
        assert!(
            renderer.add_volume(4, 4, 5, &right).is_none(),
            "a volume a layer short was taken"
        );
        assert!(
            renderer.add_volume(0, 4, 4, &[]).is_none(),
            "a volume with no width was taken"
        );
    }

    /// A picture is its own pixels, per spec 0142.
    ///
    /// The guard on every blessed frame in this project. The overlay is
    /// measured in points now, and a point is as many pixels as the window
    /// says; a renderer drawing into a texture has no window to ask, so it
    /// answers one, and nothing about the machine a test runs on can move
    /// what a reference picture holds.
    ///
    /// Its control is the arithmetic next door in `text_tests`: at any other
    /// scale these two would differ.
    #[test]
    fn a_picture_has_a_point_to_a_pixel() {
        let Some(renderer) = pollster::block_on(Renderer::offscreen(200, 100)) else {
            return;
        };

        assert_eq!(renderer.scale_factor(), 1.0);
        assert_eq!(renderer.in_points(), (200.0, 100.0));
        assert_eq!(
            renderer.in_points(),
            (renderer.width(), renderer.height()),
            "and the two units are the same one here"
        );
    }

    /// Every answer that is not a frame to draw into.
    fn no_frame() -> [wgpu::CurrentSurfaceTexture; 4] {
        [
            wgpu::CurrentSurfaceTexture::Outdated,
            wgpu::CurrentSurfaceTexture::Lost,
            wgpu::CurrentSurfaceTexture::Timeout,
            wgpu::CurrentSurfaceTexture::Occluded,
        ]
    }

    /// Writing a texture again is refused when the size does not match, and
    /// adds nothing when it does.
    ///
    /// **What is not tested here, and why.** That the new pixels reach the
    /// screen was tried as a drawn frame read back, and what it measured
    /// was the render pipeline rather than the write: a lit cube came out
    /// saturated white whatever texture was on it, so both shots matched
    /// and the test failed for a reason that had nothing to do with this.
    /// There is no way to read a texture back, so the honest proof is the
    /// arcade's panel, where a write that did not land is a picture that
    /// does not change as you move. That is in the spec by hand.
    /// And writing it adds no texture, which is the leak it is here to stop.
    #[test]
    fn writing_a_texture_again_adds_no_texture() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(16, 16)) else {
            return;
        };

        let flat =
            |shade: u8| crate::texture::TextureData::from_pixels(4, 4, vec![shade; 4 * 4 * 4]);
        let id = renderer.add_texture(&flat(30));
        let before = renderer.images.len();

        for _ in 0..50 {
            renderer.write_texture(id, &flat(200));
        }

        assert_eq!(
            renderer.images.len(),
            before,
            "fifty writes added {} textures",
            renderer.images.len() - before
        );
    }

    /// And it is still the same id, so everything already drawing with it
    /// draws the new picture.
    #[test]
    fn writing_a_texture_again_keeps_its_id() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(16, 16)) else {
            return;
        };

        let flat =
            |shade: u8| crate::texture::TextureData::from_pixels(4, 4, vec![shade; 4 * 4 * 4]);

        let id = renderer.add_texture(&flat(30));
        let next = renderer.add_texture(&flat(60));

        renderer.write_texture(id, &flat(200));

        assert_eq!(
            renderer.add_texture(&flat(90)).0,
            next.0 + 1,
            "a write moved the ids along"
        );
    }

    /// A write of the wrong size is refused rather than half done.
    ///
    /// A game wanting a different size wants a different texture. Making
    /// one here would hand back an id for something that is no longer what
    /// it says it is.
    #[test]
    fn a_write_of_the_wrong_size_is_refused() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(16, 16)) else {
            return;
        };

        let id = renderer.add_texture(&crate::texture::TextureData::from_pixels(
            4,
            4,
            vec![30; 4 * 4 * 4],
        ));
        assert!(
            !renderer.write_texture(
                id,
                &crate::texture::TextureData::from_pixels(8, 8, vec![200; 8 * 8 * 4]),
            ),
            "a write of the wrong size said it had written"
        );
        assert!(
            renderer.write_texture(
                id,
                &crate::texture::TextureData::from_pixels(4, 4, vec![200; 4 * 4 * 4]),
            ),
            "a write of the right size said it had not"
        );
    }

    /// A frame that draws nothing still hands its staging back.
    ///
    /// The one that matters, and the one that was wrong. `write_buffer` stages
    /// into memory that only comes back on a submit, so a frame that uploads
    /// and then returns without submitting keeps what it uploaded for ever.
    /// A window behind another window never presents, so nothing waits on a
    /// vsync either and the loop runs flat out: the arcade grew by the better
    /// part of half a gigabyte a second that way, reached a hundred and
    /// sixty-six gigabytes, and took the machine down with it four times over
    /// six days before anybody caught it.
    ///
    /// It only happened while nobody was looking at the window, which is why a
    /// test is the only thing that can hold it: there is no screenshot of this.
    /// The top rung is drawn after the cloud, which is what it means.
    ///
    /// **Read off the source, because no test here may open a device.**
    /// What this holds is the order of the two passes and that the mesh
    /// pass stops short of the rung, which is the whole of spec 0158: a
    /// rung drawn before a full-frame pass cannot be over it, however
    /// high the rung.
    #[test]
    fn the_top_rung_is_drawn_after_the_cloud() {
        let body = include_str!("mod.rs");
        let cloud = body
            .find("label: Some(\"Cloud Pass\")")
            .expect("the cloud pass has been renamed");
        let over = body
            .find("label: Some(\"Over The Cloud Pass\")")
            .expect("the pass that draws the top rung has been renamed");

        assert!(
            cloud < over,
            "the top rung is drawn at {} and the cloud at {}, so the cloud is painted over it",
            over,
            cloud
        );
        // asked of the naming rather than of the two numbers, which
        // clippy will not let a bare assertion compare: a slot with no
        // name of its own is a slot the readout folds into another pass.
        assert_eq!(
            crate::cost::pass_name(crate::cost::OVER_CLOUD),
            "over the cloud"
        );
        assert_ne!(
            crate::cost::pass_name(crate::cost::OVER_CLOUD),
            crate::cost::pass_name(crate::cost::CLOUD),
            "the top rung is timed as part of the cloud pass"
        );
    }

    /// Spec 0161: a part of a frame is reported with the display's wait
    /// taken out of it, the same way the whole frame is, and never below
    /// nought however long the wait was.
    #[test]
    fn the_submit_leaves_out_the_wait_for_the_display() {
        assert!(
            (crate::renderer::without_the_wait(0.0090, 0.0073) - 0.0017).abs() < 1e-6,
            "nine milliseconds of submit with seven of it waiting is two of work"
        );

        assert_eq!(
            crate::renderer::without_the_wait(0.0041, 0.0062),
            0.0,
            "a wait longer than the part it is inside leaves nought, not a \
             negative millisecond on the plate"
        );

        assert_eq!(
            crate::renderer::without_the_wait(0.0041, 0.0),
            0.0041,
            "with nothing waited for, the part is the whole of itself"
        );
    }

    /// And both loops report the three, per spec 0161. The offscreen one is
    /// where a frame is measured without a window over somebody's screen, so
    /// a split only the window had would be a split nobody could read, and
    /// an uninstrumented loop says nought rather than failing.
    #[test]
    fn both_loops_report_the_three_parts() {
        let source = include_str!("../lib.rs");
        let reported = source.matches(".parted(").count();

        assert!(
            reported >= 2,
            "the frame's three parts are reported from {} place(s) in the \
             loop file, and there are two loops in it",
            reported
        );
    }

    #[test]
    fn a_frame_that_draws_nothing_still_flushes() {
        for got in no_frame() {
            let asked = Asked::at(&got);

            assert!(!asked.draws, "{:?} is not a frame to draw into", got);
            assert!(
                asked.must_flush(),
                "{:?} gives up without handing its staging back",
                got
            );
        }
    }

    /// Being occluded or timing out is not a fault and is not logged.
    ///
    /// At a thousand frames a second an occluded window writes a thousand lines
    /// a second, which is its own way of filling a disk.
    #[test]
    fn a_hidden_window_is_not_an_error() {
        for got in [
            wgpu::CurrentSurfaceTexture::Timeout,
            wgpu::CurrentSurfaceTexture::Occluded,
        ] {
            assert!(!Asked::at(&got).complain, "{:?} is logged as a fault", got);
        }
        for got in [
            wgpu::CurrentSurfaceTexture::Outdated,
            wgpu::CurrentSurfaceTexture::Lost,
        ] {
            assert!(
                !Asked::at(&got).complain && Asked::at(&got).reconfigure,
                "{:?} should be set up again rather than complained about",
                got
            );
        }
    }

    /// Spec 0090. A target is a texture in every respect the texture table
    /// cares about, and adding one adds exactly one of each thing an
    /// ordinary texture adds.
    ///
    /// **The leak this is really guarding.** Three parallel Vecs are indexed
    /// by the same `TextureId`, so a target that pushed two bind groups and
    /// one image, or forgot `holed`, would give every texture added after it
    /// somebody else's pixels. Nothing about a wrongly coloured wall says
    /// which.
    #[test]
    fn a_target_is_a_texture_like_any_other() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(16, 16)) else {
            return;
        };

        let textures = renderer.textures.len();
        let images = renderer.images.len();
        let holed = renderer.holed.len();

        let id = renderer.add_target(8, 8);

        assert_eq!(renderer.textures.len(), textures + 1);
        assert_eq!(renderer.images.len(), images + 1);
        assert_eq!(renderer.holed.len(), holed + 1);
        assert_eq!(id.0, textures, "the id does not index what was pushed");
        assert!(!renderer.holed[id.0], "a target has nothing cut out of it");

        // and an ordinary texture added after one still lines up
        let flat = crate::texture::TextureData::from_pixels(2, 2, vec![40; 2 * 2 * 4]);
        let after = renderer.add_texture(&flat);
        assert_eq!(after.0, id.0 + 1);
        assert_eq!(renderer.images.len(), renderer.textures.len());
        assert_eq!(renderer.holed.len(), renderer.textures.len());
    }

    /// Spec 0132: a mask makes a run cut-out whatever its own picture is,
    /// which is what the depth prepass and the shadow passes go by.
    ///
    /// Without it they treat the run as solid: the prepass writes depth over
    /// the holes and the colour pass then cuts them out, so what shows
    /// through is the clear colour. On xanadu's round world that was a black
    /// band along every coast.
    #[test]
    fn a_mask_makes_a_run_cut_out() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(16, 16)) else {
            return;
        };

        let solid = crate::texture::TextureData::from_pixels(2, 2, vec![255; 2 * 2 * 4]);
        let mut holes = vec![255u8; 2 * 2 * 4];
        holes[3] = 0;
        let holes = crate::texture::TextureData::from_pixels(2, 2, holes);

        let solid = renderer.add_texture(&solid);
        let holes = renderer.add_texture(&holes);

        let run = |texture, mask| crate::renderer::scene::Batch {
            mesh: MeshId(0),
            texture,
            bump: TextureId::FLAT,
            mask,
            first: 0,
            count: 1,
            from: crate::renderer::scene::Where::Frame,
            standing: 0,
        };

        assert!(
            !renderer.has_holes(&run(solid, TextureId::FLAT)),
            "a solid picture under no mask was called cut-out, which costs \
             it the plain prepass for nothing"
        );
        assert!(
            renderer.has_holes(&run(holes, TextureId::FLAT)),
            "a picture with a hole in it was called solid"
        );
        assert!(
            renderer.has_holes(&run(solid, holes)),
            "a solid picture under a mask was called solid, so the prepass \
             writes depth over what the mask cuts away and the clear colour \
             shows through it"
        );
    }

    /// Spec 0134: a mask tints as well as cuts, and a draw with no mask
    /// binds a plain white one.
    ///
    /// **The default is what can break and say nothing.** A mask and a bump
    /// are both the second picture of a pair and they shared one view while
    /// the mask was read for its alpha alone. A flat bump is 128, 128, 255,
    /// so binding that where the mask goes is a lilac wash over every
    /// surface in every game on this engine, and nothing in the code says
    /// which. Held as an identity: no mask and a white mask draw one frame.
    ///
    /// **Both ways round the bind group**, because there are two. A draw
    /// with a bump builds its set out of the texture table, where no mask
    /// is keyed `TextureId::FLAT` and `FLAT`'s picture *is* the flat
    /// normal, so that path washed lilac after the plain one was fixed.
    /// `tests/pictures.rs`'s two bump tests caught it; this says it in one
    /// line.
    #[test]
    fn a_mask_tints_and_no_mask_tints_by_one() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(32, 32)) else {
            return;
        };

        let cube = renderer.add_mesh(&crate::mesh::MeshData::cube());
        let plain = renderer.add_texture(&crate::texture::TextureData::from_pixels(
            1,
            1,
            vec![255, 255, 255, 255],
        ));
        let half = renderer.add_texture(&crate::texture::TextureData::from_pixels(
            1,
            1,
            vec![128, 128, 128, 255],
        ));
        // the same numbers as `TextureId::FLAT`, so it leans the normal
        // nowhere, but its own id: `want_surface` skips the bumped group
        // altogether when the bump and the mask are both `FLAT`, so a draw
        // under `FLAT` never reaches the path this is here for.
        let level = renderer.add_texture(&crate::texture::TextureData::from_pixels(
            1,
            1,
            vec![128, 128, 255, 255],
        ));

        let geometry = Geometry::new();
        let text = TextRenderer::new();

        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        let stands = crate::mesh::Transform::at(glam::vec3(0.0, 0.0, -2.0));

        // **A bump makes this a different bind group**, built from the
        // texture table rather than from the views kept beside it, and that
        // is the one that bound the flat normal where the mask goes. So
        // each of these is drawn both ways.
        let shot = |renderer: &mut Renderer, mask: Option<TextureId>, bumped: bool| {
            let mut scene = Scene::new();
            scene.light.intensity = 0.0;
            scene.light.ambient = glam::Vec3::ONE;

            match (mask, bumped) {
                (None, true) => scene.push_bumped(
                    cube,
                    TextureId::WHITE,
                    level,
                    &stands,
                    glam::Vec4::ONE,
                    32.0,
                ),
                (Some(_), true) => unreachable!("nothing pushes a bump and a mask"),
                (None, false) => scene.push_cut(
                    cube,
                    TextureId::WHITE,
                    &stands,
                    glam::Vec4::ONE,
                    32.0,
                    crate::renderer::scene::Cut::WHOLE,
                ),
                (Some(mask), false) => scene.push_cut_wrapped(
                    cube,
                    TextureId::WHITE,
                    mask,
                    &stands,
                    glam::Vec4::ONE,
                    32.0,
                    crate::renderer::scene::Cut::WHOLE,
                ),
            }

            let shot = renderer.picture(&scene, &geometry, &text).pixels;
            let at = ((16 * 32) + 16) * 4;

            [shot[at], shot[at + 1], shot[at + 2]]
        };

        let bare = shot(&mut renderer, None, false);
        let white = shot(&mut renderer, Some(plain), false);
        let grey = shot(&mut renderer, Some(half), false);

        let bumped = shot(&mut renderer, None, true);

        assert!(
            bare.iter().any(|&n| n > 20),
            "the cube drew nothing at all, so the rest of this asks nothing: \
             {:?}",
            bare
        );
        assert_eq!(
            bare, white,
            "no mask drew {:?} and a white mask {:?}, so what a draw with no \
             mask binds is not white",
            bare, white
        );
        assert_eq!(
            bare, bumped,
            "the same surface drew {:?} plain and {:?} under a level bump: \
             the bumped bind group reads the mask out of the texture table, \
             where no mask is keyed `FLAT` and `FLAT` is the lilac normal",
            bare, bumped
        );
        assert!(
            grey[0] < bare[0] && grey[1] < bare[1] && grey[2] < bare[2],
            "a grey mask came back at {:?} against {:?}, so the mask's colour \
             is not reaching the surface",
            grey,
            bare
        );
    }

    /// Spec 0135: the fill goes out with the sun on a sky that stands
    /// somewhere, so the night side of a world has night on its cloud.
    ///
    /// **The term that had no night in it.** `fs_sky` is
    /// `base * (ambient + sun_on_a_sky(..))` and only the second of those
    /// carried spec 0121's ball. A deck's own colour is the daylight the
    /// game hands it, so the fill alone put a full day on the dark half of
    /// a world: measured from 58 km over xanadu, twenty to thirty levels
    /// flat across the night side with no lean toward the sun at all.
    ///
    /// The sun is turned off here and the fill turned up, so what is
    /// measured is the fill and nothing else.
    #[test]
    fn a_sky_that_stands_somewhere_loses_its_fill_to_the_night() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(32, 32)) else {
            return;
        };

        let wall = crate::mesh::MeshData::new(
            vec![
                crate::mesh::Vertex::new([-4.0, -4.0, -5.0], [0.0, 0.0, 1.0], [0.0, 1.0]),
                crate::mesh::Vertex::new([4.0, -4.0, -5.0], [0.0, 0.0, 1.0], [1.0, 1.0]),
                crate::mesh::Vertex::new([4.0, 4.0, -5.0], [0.0, 0.0, 1.0], [1.0, 0.0]),
                crate::mesh::Vertex::new([-4.0, 4.0, -5.0], [0.0, 0.0, 1.0], [0.0, 0.0]),
            ],
            vec![0, 1, 2, 0, 2, 3],
        );
        let sky = renderer.add_sky_mesh(&wall);
        let geometry = Geometry::new();
        let text = TextRenderer::new();

        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        // the light travels toward +x, so what the wall faces is -x. A ball
        // out that way stands between the wall and the sun; the same ball
        // the other way is behind the wall and is not in the way at all.
        let shot = |renderer: &mut Renderer, blocker: f32, sun: f32| {
            let mut scene = Scene::new();
            scene.light.direction = glam::Vec3::X;
            scene.light.intensity = 0.0;
            scene.light.ambient = glam::Vec3::ONE;
            scene.light.blocked_by = Some((glam::vec3(blocker, 0.0, -5.0), 1.0));
            scene.push_sunlit(
                sky,
                TextureId::WHITE,
                TextureId::FLAT,
                &crate::mesh::Transform::default(),
                glam::Vec4::ONE,
                crate::renderer::scene::Cut::WHOLE,
                sun,
            );

            let shot = renderer.picture(&scene, &geometry, &text).pixels;
            let at = ((16 * 32) + 16) * 4;

            [shot[at], shot[at + 1], shot[at + 2]]
        };

        let lit = shot(&mut renderer, 3.0, 1.0);
        let night = shot(&mut renderer, -3.0, 1.0);
        // and a backdrop, which takes no sun and so takes no night either
        let behind = shot(&mut renderer, -3.0, 0.0);

        assert!(
            lit.iter().any(|&n| n > 200),
            "the wall with nothing in the way came back at {:?}, so the fill \
             is not what this is measuring",
            lit
        );
        assert!(
            night.iter().all(|&n| n < 20),
            "the wall with the world between it and the sun came back at \
             {:?} against {:?} lit, so its fill has no night in it",
            night,
            lit
        );
        assert_eq!(
            lit, behind,
            "a sky that takes no sun came back at {:?} against {:?}: spec \
             0086's backdrop is not lit by a world's sun and must not be \
             dimmed by its shadow",
            behind, lit
        );
    }

    /// Spec 0138: and what it keeps of that fill is the game's to say,
    /// rather than nothing.
    ///
    /// **Because nothing is blacker than the ground under it.** Spec 0135
    /// is right in direction, a deck lit on one side and filled on both
    /// being a deck with no night on it, and taken the whole way it leaves
    /// a cloud deck at pure black on the night side of a globe: under a
    /// sky the game has given a night colour of its own, over ground that
    /// keeps its fill and reads as night. From 190 km over xanadu that
    /// drew ink shards on a lit planet, and the only pure black in the
    /// frame was its weather.
    ///
    /// Its control is `nothing` here, which is the field a game has not
    /// set and is what the test above this one measures all the way down.
    #[test]
    fn a_sky_in_the_world_s_shadow_keeps_the_fill_a_game_leaves_it() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(32, 32)) else {
            return;
        };

        let wall = crate::mesh::MeshData::new(
            vec![
                crate::mesh::Vertex::new([-4.0, -4.0, -5.0], [0.0, 0.0, 1.0], [0.0, 1.0]),
                crate::mesh::Vertex::new([4.0, -4.0, -5.0], [0.0, 0.0, 1.0], [1.0, 1.0]),
                crate::mesh::Vertex::new([4.0, 4.0, -5.0], [0.0, 0.0, 1.0], [1.0, 0.0]),
                crate::mesh::Vertex::new([-4.0, 4.0, -5.0], [0.0, 0.0, 1.0], [0.0, 0.0]),
            ],
            vec![0, 1, 2, 0, 2, 3],
        );
        let sky = renderer.add_sky_mesh(&wall);
        let geometry = Geometry::new();
        let text = TextRenderer::new();

        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        // the same wall and the same ball as the test above, always in the
        // way: what moves here is only what the game leaves behind it.
        let shot = |renderer: &mut Renderer, left: f32| {
            let mut scene = Scene::new();
            scene.light.direction = glam::Vec3::X;
            scene.light.intensity = 0.0;
            scene.light.ambient = glam::Vec3::ONE;
            scene.light.blocked_by = Some((glam::vec3(-3.0, 0.0, -5.0), 1.0));
            scene.light.fill_in_the_shadow = left;
            scene.push_sunlit(
                sky,
                TextureId::WHITE,
                TextureId::FLAT,
                &crate::mesh::Transform::default(),
                glam::Vec4::ONE,
                crate::renderer::scene::Cut::WHOLE,
                1.0,
            );

            let shot = renderer.picture(&scene, &geometry, &text).pixels;
            let at = ((16 * 32) + 16) * 4;

            [shot[at], shot[at + 1], shot[at + 2]]
        };

        let nothing = shot(&mut renderer, 0.0);
        let some = shot(&mut renderer, 0.25);
        let whole = shot(&mut renderer, 1.0);

        assert!(
            nothing.iter().all(|&n| n < 20),
            "with nothing left behind the world the wall came back at {:?},              so this is not measuring the shadow at all",
            nothing
        );
        assert!(
            some.iter().all(|&n| n > 40) && some.iter().all(|&n| n < 200),
            "with a quarter of the fill left the wall came back at {:?},              which is either the black it was or the day it never had",
            some
        );
        assert!(
            whole.iter().all(|&n| n > 200),
            "with the whole fill left the wall came back at {:?}, so the              share is not reaching the shader",
            whole
        );
    }

    /// Spec 0136: the air's column is read at its own texel centres, so the
    /// top of it is not the bottom of it.
    ///
    /// **The air is an eighth of a row and the rest of it is nothing**, so
    /// every ray whose closest approach stands above the air's halfway mark
    /// has nothing to find. Against a solid row, which lights the ball right
    /// out to its silhouette, that is a visibly smaller disc: 0.56 of the
    /// air's height is the last texel with anything in it, which on a ball
    /// whose air runs from one radius to two is 0.78 of the rim.
    ///
    /// Its control is the solid row beside it, which says the ball draws at
    /// all, and the fault it is here for: read with the engine's one
    /// repeating sampler, the empty top blends into the dense bottom and the
    /// disc reaches the rim either way.
    #[test]
    fn the_air_s_column_does_not_wrap_round_to_its_own_floor() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(128, 128)) else {
            return;
        };

        let ball = renderer.add_sky_mesh(&crate::mesh::MeshData::sphere(64, 32));
        let mut row = |half: bool| {
            let mut pixels = Vec::new();

            for n in 0..8 {
                pixels.extend_from_slice(&[255, 255, 255]);
                pixels.push(if half && n >= 4 { 0 } else { 255 });
            }

            renderer.add_texture(&crate::texture::TextureData::from_pixels(8, 1, pixels))
        };
        let thins = row(true);
        let solid = row(false);

        let geometry = Geometry::new();
        let text = TextRenderer::new();

        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        // a ball of air from one radius out to two, five out in front of the
        // eye, which stands outside it as spec 0122's air always is
        let middle = glam::vec3(0.0, 0.0, -5.0);
        let across = |renderer: &mut Renderer, column: TextureId| {
            let mut scene = Scene::new();

            scene.air(
                ball,
                column,
                &crate::mesh::Transform::at(middle).with_scale(glam::Vec3::splat(4.0)),
                glam::Vec4::ONE,
                crate::renderer::scene::Air {
                    middle,
                    ground: 1.0,
                    top: 1.0,
                    floor: 0.0,
                },
            );

            let shot = renderer.picture(&scene, &geometry, &text).pixels;

            (0..128)
                .filter(|x| {
                    let at = ((64 * 128) + x) * 4;

                    shot[at..at + 3].iter().any(|&n| n >= 8)
                })
                .count()
        };

        let whole = across(&mut renderer, solid);
        let thin = across(&mut renderer, thins);

        assert!(
            whole > 16,
            "a ball of air under a solid column came back {} pixels across, \
             so this is measuring nothing",
            whole
        );
        assert!(
            thin > 0,
            "a ball of air whose lower half has air in it came back empty"
        );
        assert!(
            (thin as f32) < 0.85 * whole as f32,
            "the air reached {} pixels across where its own column stops \
             partway up, against {} for a solid one: the top of the column \
             is reading as the bottom of it",
            thin,
            whole
        );
    }

    /// Spec 0090. A target's pixels are drawn, so a write to one is pixels
    /// the next frame throws away. Refused, and nothing changed by asking.
    #[test]
    fn a_target_cannot_be_written_from_the_cpu() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(16, 16)) else {
            return;
        };

        let id = renderer.add_target(4, 4);
        let textures = renderer.textures.len();
        let flat = crate::texture::TextureData::from_pixels(4, 4, vec![70; 4 * 4 * 4]);

        assert!(
            !renderer.write_texture(id, &flat),
            "a target took a write from the CPU"
        );
        assert_eq!(
            renderer.textures.len(),
            textures,
            "a refused write still added a texture"
        );

        // and the refusal is about being a target, not about the size: an
        // ordinary texture of the same shape takes it
        let ordinary = renderer.add_texture(&flat);
        assert!(renderer.write_texture(ordinary, &flat));
    }

    /// Spec 0090. `draw_to` takes the target out of the map so its views can
    /// be borrowed, and has to put it back.
    ///
    /// **Why this is worth a test of its own.** A target that is not put
    /// back draws once and is silently a black rectangle for ever after,
    /// with a warning in a log nobody is reading. Drawing twice is what says
    /// the first draw did not consume it.
    #[test]
    fn drawing_to_a_target_leaves_it_there_to_draw_again() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(16, 16)) else {
            return;
        };

        let id = renderer.add_target(8, 8);
        let scene = Scene::new();
        let geometry = Geometry::new();
        let camera = Camera::new().behind(glam::Vec3::X, glam::Vec3::NEG_X);

        for round in 0..3 {
            renderer.draw_to(id, &camera, &scene, &geometry);
            assert!(
                renderer.targets.contains_key(&id.0),
                "the target was gone after round {}",
                round
            );
        }
    }

    /// Spec 0090. An ordinary texture is not a target, and asking to draw
    /// into one is refused rather than drawn somewhere.
    #[test]
    fn an_ordinary_texture_is_not_a_target_to_draw_into() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(16, 16)) else {
            return;
        };

        let flat = crate::texture::TextureData::from_pixels(4, 4, vec![90; 4 * 4 * 4]);
        let ordinary = renderer.add_texture(&flat);
        let targets = renderer.targets.len();

        renderer.draw_to(ordinary, &Camera::new(), &Scene::new(), &Geometry::new());

        assert_eq!(
            renderer.targets.len(),
            targets,
            "drawing into an ordinary texture made it a target"
        );
    }

    /// Spec 0090. A target keeps its own size, so the camera's aspect is the
    /// target's rather than the window's.
    ///
    /// A reflection drawn with the window's aspect is a room squeezed
    /// sideways by whatever shape the window happens to be, and it looks
    /// like a modelling fault rather than a projection one.
    #[test]
    fn a_target_is_drawn_at_its_own_shape() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(64, 16)) else {
            return;
        };

        // square, against a window four times as wide as it is tall
        let id = renderer.add_target(32, 32);
        assert_eq!(renderer.targets[&id.0].size, (32, 32));

        let was = renderer.camera.aspect();
        renderer.draw_to(id, &Camera::new(), &Scene::new(), &Geometry::new());

        assert!(
            (renderer.camera.aspect() - was).abs() < 1e-6,
            "the window's camera came back with the target's aspect, {} not {}",
            renderer.camera.aspect(),
            was
        );
    }

    /// Spec 0091. A target pass draws what the reflection bracket holds and
    /// a screen pass does not.
    ///
    /// **This is the wiring and not the arithmetic.** `Scene::batches` is
    /// tested either way in its own module; what can break silently here is
    /// `upload_instances` asking for the wrong set, and the symptom would be
    /// a mirror with nobody in it or a screen with a head in the way.
    /// Neither says which from a picture.
    #[test]
    fn a_target_pass_draws_what_the_screen_pass_leaves_out() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(32, 32)) else {
            return;
        };

        let cube = renderer.add_mesh(&crate::mesh::MeshData::cube());
        let target = renderer.add_target(16, 16);
        let geometry = Geometry::new();
        let text = TextRenderer::new();

        let mut scene = Scene::new();
        scene.push(
            cube,
            &crate::mesh::Transform::at(glam::Vec3::new(0.0, 0.0, -4.0)),
        );
        scene.only_in_reflections();
        scene.push(
            cube,
            &crate::mesh::Transform::at(glam::Vec3::new(2.0, 0.0, -4.0)),
        );
        scene.and_everywhere();

        renderer.drew(&scene, &geometry, &text);
        let on_screen = renderer.counted();

        renderer.draw_to(target, &Camera::new(), &scene, &geometry);
        let in_glass = renderer.counted();

        assert!(
            in_glass.triangles > on_screen.triangles,
            "the glass drew {} triangles and the screen {}, so the bracket is \
             not reaching the target pass",
            in_glass.triangles,
            on_screen.triangles
        );
    }

    /// Spec 0092. The glass samples flipped in x and not in y, read out of
    /// the shader that ships rather than out of a copy of its arithmetic.
    ///
    /// **Flipping y as well is the mistake that looks almost right**, which
    /// is why this checks both halves. Spec 0090's equivalence is that the
    /// view from behind the glass plus one flip in x is the true reflection,
    /// and `camera::tests::a_camera_behind_the_glass_and_a_flip_is_a_true_mirror`
    /// is what holds that. This is the other end of the same claim: that the
    /// shader does what the claim says.
    #[test]
    fn the_glass_samples_flipped_in_x_alone() {
        let glass = crate::shaders::MESH
            .split("fn fs_glass")
            .nth(1)
            .expect("fs_glass is not in the shader that ships");
        let uv = glass
            .lines()
            .find(|line| line.contains("let uv ="))
            .expect("fs_glass builds no uv");

        assert!(
            uv.contains("ndc.x * -0.5 + 0.5"),
            "x is not flipped, so the glass shows the room from behind it \
             rather than reflected: {}",
            uv.trim()
        );
        assert!(
            uv.contains("ndc.y * -0.5 + 0.5"),
            "y is not what the rest of this shader does, so the reflection \
             is upside down: {}",
            uv.trim()
        );
    }

    /// Spec 0092. Glass is drawn, which is the wiring the arithmetic tests
    /// cannot see.
    ///
    /// **What this would catch.** A pass guarded on the wrong thing, a
    /// pipeline never bound, an instance buffer never written: any of them
    /// leaves the glass simply not drawn, and the room behind it looks
    /// perfectly fine because the wall is still there.
    #[test]
    fn glass_is_a_pass_of_its_own() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(32, 32)) else {
            return;
        };

        let cube = renderer.add_mesh(&crate::mesh::MeshData::cube());
        let target = renderer.add_target(16, 16);
        let geometry = Geometry::new();
        let text = TextRenderer::new();
        let at = crate::mesh::Transform::at(glam::Vec3::new(0.0, 0.0, -4.0));

        let mut plain = Scene::new();
        plain.push(cube, &at);
        renderer.drew(&plain, &geometry, &text);
        let without = renderer.counted();

        let mut glazed = Scene::new();
        glazed.push(cube, &at);
        glazed.glass(cube, target, &at, glam::Vec4::ONE);
        renderer.drew(&glazed, &geometry, &text);
        let with = renderer.counted();

        assert!(
            with.draws > without.draws,
            "{} draws with glass and {} without, so the glass pass never ran",
            with.draws,
            without.draws
        );
    }

    /// Spec 0092 and 0093, in the smallest room there is.
    ///
    /// **Every diagnosis of xanadu's mirrors came from a room with
    /// thirteen other things in it**, read off a pane through a reflected
    /// camera and a screen-space sample. Seven of them were wrong. This is
    /// two quads and a block in an empty scene, read back as pixels.
    ///
    /// The mirror faces the camera across the origin with one lit block
    /// behind the eye. If the glass shows anything but the clear colour,
    /// the reflection reached it.
    #[test]
    fn a_mirror_in_an_empty_room_shows_something() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(256, 256)) else {
            return;
        };

        let cube = renderer.add_mesh(&crate::mesh::MeshData::cube());
        let quad = renderer.add_mesh(&crate::mesh::MeshData::plane());
        let target = renderer.add_target(256, 256);
        let geometry = Geometry::new();
        let text = TextRenderer::new();

        // the eye at the origin looking down -z, the glass four along, and a
        // block behind the eye for the glass to have something to show
        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        let glass_at = glam::Vec3::new(0.0, 0.0, -4.0);
        let facing = glam::Vec3::Z;

        let mut scene = Scene::new();
        scene.push_material(
            cube,
            &crate::mesh::Transform::at(glam::Vec3::new(0.0, 0.0, 3.0))
                .with_scale(glam::Vec3::splat(1.5)),
            glam::vec4(1.0, 1.0, 1.0, 1.0),
            64.0,
        );
        scene.mirror(&[target, TextureId(target.0 + 1)], glass_at, facing);
        scene.glass(
            quad,
            target,
            &crate::mesh::Transform::at(glass_at)
                .with_rotation(glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2))
                .with_scale(glam::Vec3::new(3.0, 1.0, 3.0)),
            glam::vec4(1.0, 1.0, 1.0, 1.0),
        );

        let shot = renderer.picture(&scene, &geometry, &text);

        // the middle of the picture, which is the middle of the glass
        let at = ((shot.height / 2) * shot.width + shot.width / 2) as usize * 4;
        let (r, g, b) = (shot.pixels[at], shot.pixels[at + 1], shot.pixels[at + 2]);

        assert!(
            r > 8 || g > 8 || b > 8,
            "the glass in an empty room came back {},{},{}, which is the \
             clear colour: the reflection is not reaching it at all",
            r,
            g,
            b
        );
    }

    /// Spec 0099: and a sky layer is see-through at a full alpha too.
    ///
    /// **The moment the moon clipped through the cloud.** This engine reads
    /// translucency off an instance's own alpha, which is right for
    /// everything a game tints and wrong for a cloud deck: a deck's tint is
    /// its colour and its holes are in its picture. xanadu hands the
    /// deck the share of the weather it is drawing, and for every second
    /// outside a turn that share is exactly one, so the deck was sorted
    /// solid. In the solid run the batches go out in the order their meshes
    /// were uploaded, and the deck's mesh was made before the moon's, so
    /// the sky was drawn and then a body seventy metres further off was
    /// drawn over it. For the two and a half seconds of a turn the share
    /// was short of one, the deck went see-through, and the moon went back
    /// behind the cloud. Jake saw it flip.
    ///
    /// So: the deck's mesh is uploaded first here, which is what puts it
    /// earlier in the solid run, and the wall behind it is pushed with a
    /// full alpha like the moon's. The wall has to end up veiled.
    #[test]
    fn a_sky_layer_at_a_full_alpha_is_still_see_through() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(64, 64)) else {
            return;
        };

        let up = [0.0, 1.0, 0.0];
        let wall = |z: f32| {
            crate::mesh::MeshData::new(
                vec![
                    crate::mesh::Vertex::new([-1.0, -1.0, z], up, [0.0, 1.0]),
                    crate::mesh::Vertex::new([1.0, -1.0, z], up, [1.0, 1.0]),
                    crate::mesh::Vertex::new([1.0, 1.0, z], up, [1.0, 0.0]),
                    crate::mesh::Vertex::new([-1.0, 1.0, z], up, [0.0, 0.0]),
                ],
                vec![0, 1, 2, 0, 2, 3],
            )
        };
        // the deck first, so it is earlier in the solid run than the thing
        // it has to cover. That is the arrangement xanadu had by
        // accident and it is the whole of what this holds.
        let deck = renderer.add_sky_mesh(&wall(-1.0));
        let beyond = renderer.add_mesh(&wall(-3.0));

        let picture = crate::texture::TextureData::from_pixels(
            4,
            1,
            vec![
                255, 255, 255, 0, 255, 255, 255, 153, 255, 255, 255, 153, 255, 255, 255, 153,
            ],
        );
        let picture = renderer.add_texture(&picture);
        let geometry = Geometry::new();
        let text = TextRenderer::new();

        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        let mut scene = Scene::new();
        scene.light.intensity = 0.0;
        scene.light.ambient = glam::Vec3::ONE;
        // a full alpha on both: the deck's see-through-ness is its picture's
        scene.push_textured(
            deck,
            picture,
            &crate::mesh::Transform::default(),
            glam::vec4(0.0, 0.0, 0.0, 1.0),
            32.0,
        );
        scene.push_textured(
            beyond,
            TextureId::WHITE,
            &crate::mesh::Transform::default(),
            glam::Vec4::ONE,
            32.0,
        );

        let shot = renderer.picture(&scene, &geometry, &text).pixels;
        let got = shot[(((32 * 64) + 48) * 4) as usize];

        assert!(
            got < 200,
            "the wall beyond came back at {}, so the sky in front of it was \
             sorted solid and drawn before it",
            got
        );
        assert!(got > 20, "nothing of the wall beyond survived: {}", got);
    }

    /// Spec 0099: a sky does not hide what is behind it.
    ///
    /// **The fault that made the whole thing look like a map.** A cloud
    /// deck's picture is mostly alpha, so the renderer calls its texture
    /// holed and sends it to spec 0047's cut-out depth prepass. That
    /// prepass discards below `CUTOUT` and writes depth for everything
    /// above, which is a hard binary mask at 0.35, and the mask then
    /// rejected the backdrop behind every cloud: the cloud blended over
    /// the clear colour instead of over the sky, and wore the threshold
    /// as a coastline. Jake played it and said the sky reads like an
    /// atlas of continents.
    ///
    /// A sky occludes nothing. What the prepass is for is a cut-out thing
    /// occluding what is behind it, and there is nothing behind a sky.
    ///
    /// A backdrop of white, a deck of black at six tenths alpha over it,
    /// and the question is whether the white is still there to blend
    /// with. Six tenths is above `CUTOUT`, so under the fault it wrote
    /// depth and the white was gone.
    #[test]
    fn a_sky_does_not_hide_what_is_behind_it() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(64, 64)) else {
            return;
        };

        let up = [0.0, 1.0, 0.0];
        let wall = |z: f32| {
            crate::mesh::MeshData::new(
                vec![
                    crate::mesh::Vertex::new([-1.0, -1.0, z], up, [0.0, 1.0]),
                    crate::mesh::Vertex::new([1.0, -1.0, z], up, [1.0, 1.0]),
                    crate::mesh::Vertex::new([1.0, 1.0, z], up, [1.0, 0.0]),
                    crate::mesh::Vertex::new([-1.0, 1.0, z], up, [0.0, 0.0]),
                ],
                vec![0, 1, 2, 0, 2, 3],
            )
        };
        let behind = renderer.add_mesh(&wall(-2.0));
        let deck = renderer.add_sky_mesh(&wall(-1.0));

        // holed, because one texel is clear: that is what sends a texture
        // to the cut-out run at all. The other is six tenths, which the
        // cut keeps.
        // Four across rather than two, so there is a stretch of plain six
        // tenths to measure in. At two, the only place to sample was the
        // seam, where the filter lands near three tenths and the cut lets
        // it through anyway: the test passed its own control.
        let picture = crate::texture::TextureData::from_pixels(
            4,
            1,
            vec![
                255, 255, 255, 0, 255, 255, 255, 153, 255, 255, 255, 153, 255, 255, 255, 153,
            ],
        );
        let picture = renderer.add_texture(&picture);
        let geometry = Geometry::new();
        let text = TextRenderer::new();

        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        let shot = |renderer: &mut Renderer, over: bool| {
            let mut scene = Scene::new();
            scene.light.intensity = 0.0;
            scene.light.ambient = glam::Vec3::ONE;
            scene.backdrop(behind, TextureId::WHITE, glam::Vec4::ONE, 32.0);

            if over {
                scene.push_textured(
                    deck,
                    picture,
                    &crate::mesh::Transform::default(),
                    glam::vec4(0.0, 0.0, 0.0, 1.0),
                    32.0,
                );
            }

            renderer.picture(&scene, &geometry, &text).pixels
        };

        let plain = shot(&mut renderer, false);
        let under = shot(&mut renderer, true);

        // three quarters across, which is plain six tenths and well clear
        // of the seam. Dimmer than the bare backdrop, because black is
        // blended over it, and not black, because four tenths of the white
        // has to survive.
        let at = ((32 * 64) + 48) * 4;
        let (bare, got) = (plain[at], under[at]);

        assert!(bare > 200, "the backdrop alone came back at {}", bare);
        assert!(
            got > bare / 4 && got < bare,
            "under a six tenths deck the backdrop reads {} against {} bare: \
             at nothing the sky behind the cloud is being thrown away",
            got,
            bare
        );
    }

    /// Spec 0166: a fire is drawn where the fire is, and nowhere else.
    ///
    /// **A drawing test and not an arithmetic one**, because what this
    /// holds is the pass: that the box is wound the way the cull
    /// expects, that the instance reaches the shader, and that what
    /// comes out the other end is light added to the room rather than
    /// a black box over it. All of that is invisible to
    /// `renderer::flame`'s own tests, and all of it was wrong once.
    #[test]
    fn a_fire_is_drawn_where_the_fire_is() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(64, 64)) else {
            return;
        };

        let up = [0.0, 1.0, 0.0];
        let wall = crate::mesh::MeshData::new(
            vec![
                crate::mesh::Vertex::new([-4.0, -4.0, -3.0], up, [0.0, 1.0]),
                crate::mesh::Vertex::new([4.0, -4.0, -3.0], up, [1.0, 1.0]),
                crate::mesh::Vertex::new([4.0, 4.0, -3.0], up, [1.0, 0.0]),
                crate::mesh::Vertex::new([-4.0, 4.0, -3.0], up, [0.0, 0.0]),
            ],
            vec![0, 1, 2, 0, 2, 3],
        );
        let behind = renderer.add_mesh(&wall);
        let geometry = Geometry::new();
        let text = TextRenderer::new();

        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        let shot = |renderer: &mut Renderer, lit: bool| {
            let mut scene = Scene::new();
            scene.light.intensity = 0.0;
            scene.light.ambient = glam::Vec3::splat(0.25);
            scene.backdrop(behind, TextureId::WHITE, glam::Vec4::ONE, 32.0);

            if lit {
                scene.push_flame(scene::Flame {
                    // a hand's width under the middle of the frame, so
                    // the flame stands up through it
                    at: glam::vec3(0.0, -0.45, -2.0),
                    across: 0.3,
                    kilowatts: 120.0,
                    since: 3.0,
                    soot: 0.4,
                    wind: glam::Vec3::ZERO,
                    up: glam::Vec3::Y,
                    long: glam::Vec3::ZERO,
                });
            }

            renderer.picture(&scene, &geometry, &text).pixels
        };

        let bare = shot(&mut renderer, false);
        let burning = shot(&mut renderer, true);

        let at = |x: usize, y: usize| (y * 64 + x) * 4;
        let middle = at(32, 30);
        let corner = at(2, 2);

        assert!(
            burning[middle] > bare[middle] + 20,
            "the fire read {} where the wall behind it reads {}",
            burning[middle],
            bare[middle]
        );
        assert!(
            burning[middle] > burning[middle + 2] + 20,
            "the fire came out {} red and {} blue, which is not a fire",
            burning[middle],
            burning[middle + 2]
        );
        assert_eq!(
            [burning[corner], burning[corner + 1], burning[corner + 2]],
            [bare[corner], bare[corner + 1], bare[corner + 2]],
            "the corner of the room changed, so the fire is drawn where it is not"
        );
    }

    /// Spec 0166: a fire burns along its own up.
    ///
    /// **The village asked for this.** A hearth a kilometre round the
    /// curve of a globe has an up of its own, and drawn against the
    /// world's it lies down and burns out through the wall. Laid over
    /// on its side here, where the difference is plain to count: the
    /// same fire, the same place, turned a quarter, and what was above
    /// it has to be beside it.
    #[test]
    fn a_fire_burns_along_its_own_up() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(64, 64)) else {
            return;
        };

        let up = [0.0, 1.0, 0.0];
        let behind = renderer.add_mesh(&crate::mesh::MeshData::new(
            vec![
                crate::mesh::Vertex::new([-4.0, -4.0, -3.0], up, [0.0, 1.0]),
                crate::mesh::Vertex::new([4.0, -4.0, -3.0], up, [1.0, 1.0]),
                crate::mesh::Vertex::new([4.0, 4.0, -3.0], up, [1.0, 0.0]),
                crate::mesh::Vertex::new([-4.0, 4.0, -3.0], up, [0.0, 0.0]),
            ],
            vec![0, 1, 2, 0, 2, 3],
        ));
        let geometry = Geometry::new();
        let text = TextRenderer::new();

        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        let shot = |renderer: &mut Renderer, up: glam::Vec3| {
            let mut scene = Scene::new();
            scene.light.intensity = 0.0;
            scene.light.ambient = glam::Vec3::splat(0.25);
            scene.backdrop(behind, TextureId::WHITE, glam::Vec4::ONE, 32.0);
            scene.push_flame(scene::Flame {
                at: glam::vec3(0.0, 0.0, -2.0),
                across: 0.3,
                kilowatts: 120.0,
                since: 3.0,
                soot: 0.4,
                wind: glam::Vec3::ZERO,
                up,
                long: glam::Vec3::ZERO,
            });

            renderer.picture(&scene, &geometry, &text).pixels
        };

        let stood = shot(&mut renderer, glam::Vec3::Y);
        let laid = shot(&mut renderer, glam::Vec3::X);

        // the fire's base is in the middle of the frame, so one of
        // these is up the flame and the other is out to the side of it
        let at = |x: usize, y: usize| (y * 64 + x) * 4;
        let over = at(32, 22);
        let beside = at(42, 32);

        assert!(
            stood[over] > stood[beside] + 20,
            "a fire told to stand up read {} over its base and {} beside it",
            stood[over],
            stood[beside]
        );
        assert!(
            laid[beside] > laid[over] + 20,
            "a fire laid on its side read {} beside its base and {} over it",
            laid[beside],
            laid[over]
        );
    }

    /// Spec 0166: a fire with a length burns down the whole of it.
    ///
    /// **Valhalla asked for this.** A sixteen metre trench built as a
    /// row of round fires is a row of round fires, and it is sixty-six
    /// of them. The same fire twice here, one of them given a length:
    /// where the round one is dark a yard out to the side, the long one
    /// has to be burning.
    #[test]
    fn a_fire_with_a_length_burns_down_it() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(64, 64)) else {
            return;
        };

        let up = [0.0, 1.0, 0.0];
        let behind = renderer.add_mesh(&crate::mesh::MeshData::new(
            vec![
                crate::mesh::Vertex::new([-4.0, -4.0, -3.0], up, [0.0, 1.0]),
                crate::mesh::Vertex::new([4.0, -4.0, -3.0], up, [1.0, 1.0]),
                crate::mesh::Vertex::new([4.0, 4.0, -3.0], up, [1.0, 0.0]),
                crate::mesh::Vertex::new([-4.0, 4.0, -3.0], up, [0.0, 0.0]),
            ],
            vec![0, 1, 2, 0, 2, 3],
        ));
        let geometry = Geometry::new();
        let text = TextRenderer::new();

        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        let shot = |renderer: &mut Renderer, long: glam::Vec3| {
            let mut scene = Scene::new();
            scene.light.intensity = 0.0;
            scene.light.ambient = glam::Vec3::splat(0.25);
            scene.backdrop(behind, TextureId::WHITE, glam::Vec4::ONE, 32.0);
            scene.push_flame(scene::Flame {
                at: glam::vec3(0.0, 0.0, -2.0),
                across: 0.3,
                kilowatts: 120.0,
                since: 3.0,
                soot: 0.4,
                wind: glam::Vec3::ZERO,
                up: glam::Vec3::Y,
                long,
            });

            renderer.picture(&scene, &geometry, &text).pixels
        };

        let trench = shot(&mut renderer, glam::Vec3::X * 1.6);
        let round = shot(&mut renderer, glam::Vec3::ZERO);

        // the fire's base is in the middle of the bottom half of the
        // frame, so one of these is over the middle of it and the other
        // is well down the length
        let at = |x: usize, y: usize| (y * 64 + x) * 4;
        let end = at(52, 28);
        let middle = at(32, 28);

        assert!(
            trench[end] > round[end] + 20,
            "a yard out to the side, a fire with a length read {} and a round one {}",
            trench[end],
            round[end]
        );
        assert!(
            u32::from(trench[end]) * 2 > u32::from(trench[middle]),
            "a trench read {} at its end against {} in the middle, so it is a point with a long box",
            trench[end],
            trench[middle]
        );
    }

    /// Spec 0166: what stands in front of a fire hides it.
    #[test]
    fn a_wall_in_front_of_a_fire_hides_it() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(64, 64)) else {
            return;
        };

        let up = [0.0, 1.0, 0.0];
        let wall = |z: f32| {
            crate::mesh::MeshData::new(
                vec![
                    crate::mesh::Vertex::new([-4.0, -4.0, z], up, [0.0, 1.0]),
                    crate::mesh::Vertex::new([4.0, -4.0, z], up, [1.0, 1.0]),
                    crate::mesh::Vertex::new([4.0, 4.0, z], up, [1.0, 0.0]),
                    crate::mesh::Vertex::new([-4.0, 4.0, z], up, [0.0, 0.0]),
                ],
                vec![0, 1, 2, 0, 2, 3],
            )
        };
        let behind = renderer.add_mesh(&wall(-3.0));
        let across = renderer.add_mesh(&wall(-1.0));
        let geometry = Geometry::new();
        let text = TextRenderer::new();

        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        let shot = |renderer: &mut Renderer, shut: bool| {
            let mut scene = Scene::new();
            scene.light.intensity = 0.0;
            scene.light.ambient = glam::Vec3::splat(0.25);
            scene.backdrop(behind, TextureId::WHITE, glam::Vec4::ONE, 32.0);
            scene.push_flame(scene::Flame {
                at: glam::vec3(0.0, -0.45, -2.0),
                across: 0.3,
                kilowatts: 120.0,
                since: 3.0,
                soot: 0.4,
                wind: glam::Vec3::ZERO,
                up: glam::Vec3::Y,
                long: glam::Vec3::ZERO,
            });

            if shut {
                scene.push_colored(
                    across,
                    &crate::mesh::Transform::default(),
                    glam::vec4(0.0, 0.0, 1.0, 1.0),
                );
            }

            renderer.picture(&scene, &geometry, &text).pixels
        };

        let open = shot(&mut renderer, false);
        let shut = shot(&mut renderer, true);
        let at = (30 * 64 + 32) * 4;

        assert!(
            open[at] > open[at + 2],
            "the fire alone came out {} red and {} blue",
            open[at],
            open[at + 2]
        );
        assert!(
            shut[at + 2] > shut[at],
            "through a wall in front of it the fire still reads {} red to {} blue",
            shut[at],
            shut[at + 2]
        );
    }

    /// Spec 0099: a shell of sky is drawn after the world's own
    /// see-through things, so a deck you are above lies over them.
    ///
    /// **Because nothing else orders two see-through meshes.** Spec
    /// 0018's far-then-near is the two sides of one mesh, and which of two
    /// runs goes first is the order they were batched in, which is a
    /// hash's order and not a distance. xanadu's tree crowns painted
    /// themselves on top of a cloud that was between them and the eye, and
    /// ninety metres up that reads as snow lying on the field with the
    /// trees in it.
    #[test]
    fn a_shell_of_sky_is_drawn_over_what_is_under_it() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(64, 64)) else {
            return;
        };

        let up = [0.0, 1.0, 0.0];
        let wall = |z: f32| {
            crate::mesh::MeshData::new(
                vec![
                    crate::mesh::Vertex::new([-1.0, -1.0, z], up, [0.0, 1.0]),
                    crate::mesh::Vertex::new([1.0, -1.0, z], up, [1.0, 1.0]),
                    crate::mesh::Vertex::new([1.0, 1.0, z], up, [1.0, 0.0]),
                    crate::mesh::Vertex::new([-1.0, 1.0, z], up, [0.0, 0.0]),
                ],
                vec![0, 1, 2, 0, 2, 3],
            )
        };
        // the far one is the world's own see-through thing and the near
        // one is the deck over it, which is the way round a cloud is
        let under = renderer.add_mesh(&wall(-2.0));
        let deck = renderer.add_shell_mesh(&wall(-1.0));
        // holed, since that is what a cloud's picture is, and solid where
        // this samples it. Four across and not two, for the reason
        // `a_sky_does_not_hide_what_is_behind_it` gives: at two the only
        // place to sample is the seam and what the filter lands on there
        // is not what either texel says.
        let picture = renderer.add_texture(&crate::texture::TextureData::from_pixels(
            4,
            1,
            vec![
                255, 255, 255, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
            ],
        ));
        let geometry = Geometry::new();
        let text = TextRenderer::new();

        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        let mut scene = Scene::new();
        scene.light.intensity = 0.0;
        scene.light.ambient = glam::Vec3::ONE;
        // the deck first, so that the order this test is about is the one
        // the renderer imposes and not the one it was handed
        scene.push_textured(
            deck,
            picture,
            &crate::mesh::Transform::default(),
            glam::vec4(0.0, 0.0, 1.0, 1.0),
            32.0,
        );
        scene.push_colored(
            under,
            &crate::mesh::Transform::default(),
            glam::vec4(1.0, 0.0, 0.0, 0.5),
        );

        let shot = renderer.picture(&scene, &geometry, &text).pixels;
        // three quarters across, which is the solid half of the picture
        let at = ((32 * 64) + 48) * 4;
        let (red, blue) = (shot[at], shot[at + 2]);

        assert!(
            blue > 200 && red < 64,
            "over a half-clear red wall the deck reads r {} b {}: \
             the wall was drawn on top of a deck in front of it",
            red,
            blue
        );
    }

    /// Spec 0141: a mesh can stand outside spec 0140's air.
    ///
    /// **With its own negative control in the frame.** The two walls are
    /// one geometry at one distance under one air, and the only thing that
    /// differs is which `add_*` uploaded them: take the mark off and the
    /// right half reads what the left half reads, which is the air.
    #[test]
    fn an_airless_mesh_is_not_drawn_through_the_air() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(64, 64)) else {
            return;
        };

        let up = [0.0, 0.0, 1.0];
        let wall = crate::mesh::MeshData::new(
            vec![
                crate::mesh::Vertex::new([-20.0, -20.0, -50.0], up, [0.0, 1.0]),
                crate::mesh::Vertex::new([20.0, -20.0, -50.0], up, [1.0, 1.0]),
                crate::mesh::Vertex::new([20.0, 20.0, -50.0], up, [1.0, 0.0]),
                crate::mesh::Vertex::new([-20.0, 20.0, -50.0], up, [0.0, 0.0]),
            ],
            vec![0, 1, 2, 0, 2, 3],
        );
        let hazed = renderer.add_mesh(&wall);
        let clear = renderer.add_airless_mesh(&wall);

        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        let mut scene = Scene::new();
        scene.light.intensity = 0.0;
        scene.light.ambient = glam::Vec3::ONE;
        // fifty metres out at six hundredths a metre, which covers 0.95 of
        // whatever is behind it
        scene.air_about_you(glam::vec3(0.0, 0.0, 1.0), 0.06);
        scene.push_colored(
            hazed,
            &crate::mesh::Transform::at(glam::vec3(-21.0, 0.0, 0.0)),
            glam::vec4(1.0, 0.0, 0.0, 1.0),
        );
        scene.push_colored(
            clear,
            &crate::mesh::Transform::at(glam::vec3(21.0, 0.0, 0.0)),
            glam::vec4(1.0, 0.0, 0.0, 1.0),
        );

        let shot = renderer
            .picture(&scene, &Geometry::new(), &TextRenderer::new())
            .pixels;
        let red = |x: usize| shot[((32 * 64) + x) * 4];
        let blue = |x: usize| shot[((32 * 64) + x) * 4 + 2];

        assert!(
            red(16) < 64 && blue(16) > 192,
            "through the air a red wall reads r {} b {}",
            red(16),
            blue(16)
        );
        assert!(
            red(48) > 192 && blue(48) < 64,
            "outside it the same wall reads r {} b {}",
            red(48),
            blue(48)
        );
    }

    /// Spec 0099: and a shell is a sky, so it keeps `fs_sky` with it.
    #[test]
    fn a_shell_of_sky_is_a_sky() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(16, 16)) else {
            return;
        };

        let flat = crate::mesh::MeshData::new(Vec::new(), Vec::new());
        let sky = renderer.add_sky_mesh(&flat);
        let shell = renderer.add_shell_mesh(&flat);

        assert!(renderer.meshes[sky.0].sky && renderer.meshes[sky.0].over == 0);
        assert!(renderer.meshes[shell.0].sky && renderer.meshes[shell.0].over == OVER_THE_WORLD);
    }

    /// Spec 0147: a surface that is its own light does not change when the
    /// room's does, and one that merely glows does.
    ///
    /// **Both halves, because the first alone passes on a dead shader.** A
    /// branch that returned a constant would hold the unlit sheet still and
    /// say nothing about whether the room reaches anything, so the glowing
    /// sheet beside it is the control and it has to move.
    #[test]
    fn a_surface_of_its_own_light_does_not_take_the_rooms() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(32, 32)) else {
            return;
        };

        let up = [0.0, 0.0, 1.0];
        let sheet = renderer.add_mesh(&crate::mesh::MeshData::new(
            vec![
                crate::mesh::Vertex::new([-4.0, -4.0, -1.0], up, [0.0, 1.0]),
                crate::mesh::Vertex::new([4.0, -4.0, -1.0], up, [1.0, 1.0]),
                crate::mesh::Vertex::new([4.0, 4.0, -1.0], up, [1.0, 0.0]),
                crate::mesh::Vertex::new([-4.0, 4.0, -1.0], up, [0.0, 0.0]),
            ],
            vec![0, 1, 2, 0, 2, 3],
        ));

        let geometry = Geometry::new();
        let text = TextRenderer::new();

        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        let at = ((16 * 32) + 16) * 4;
        let mut read = |fill: f32, own: bool| {
            let mut scene = Scene::new();

            scene.light.intensity = 0.0;
            scene.light.ambient = glam::Vec3::splat(fill);

            let white = glam::Vec4::new(1.0, 1.0, 1.0, 1.0);
            let where_ = crate::mesh::Transform::default();

            match own {
                true => scene.push_its_own_light(sheet, TextureId::WHITE, &where_, white, 0.5),
                false => scene.push_glowing_textured(
                    sheet,
                    TextureId::WHITE,
                    &where_,
                    white,
                    Instance::DEFAULT_SHININESS,
                    0.5,
                ),
            }

            renderer.picture(&scene, &geometry, &text).pixels[at]
        };

        let dim = read(0.05, false);
        let bright = read(0.80, false);

        assert!(
            bright > dim + 20,
            "a glowing sheet read {} under a dim room and {} under a bright \
             one, so the room reaches nothing and this test is not testing \
             anything",
            dim,
            bright
        );

        let dim = read(0.05, true);
        let bright = read(0.80, true);

        assert_eq!(
            dim, bright,
            "a sheet of its own light read {} under a dim room and {} under \
             a bright one, so the room still reaches it",
            dim, bright
        );
    }

    /// Spec 0146: a see-through mesh put in a higher layer is drawn after
    /// one in a lower, whatever order the two were made in.
    ///
    /// **With its own negative control in the test.** The same frame is
    /// drawn twice, and the only thing that differs is the one call: left
    /// alone, the far sheet is the later mesh and paints over the near one,
    /// which is the fault this answers.
    #[test]
    fn a_see_through_mesh_is_drawn_in_the_layer_it_was_given() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(32, 32)) else {
            return;
        };

        let up = [0.0, 1.0, 0.0];
        let sheet = |z: f32| {
            crate::mesh::MeshData::new(
                vec![
                    crate::mesh::Vertex::new([-4.0, -4.0, z], up, [0.0, 1.0]),
                    crate::mesh::Vertex::new([4.0, -4.0, z], up, [1.0, 1.0]),
                    crate::mesh::Vertex::new([4.0, 4.0, z], up, [1.0, 0.0]),
                    crate::mesh::Vertex::new([-4.0, 4.0, z], up, [0.0, 0.0]),
                ],
                vec![0, 1, 2, 0, 2, 3],
            )
        };
        // the near one made first, so its id is the lower and the order
        // this corrects is the wrong way round before the call
        let near = renderer.add_mesh(&sheet(-1.0));
        let far = renderer.add_mesh(&sheet(-2.0));

        let geometry = Geometry::new();
        let text = TextRenderer::new();

        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        let mut scene = Scene::new();
        scene.light.intensity = 0.0;
        scene.light.ambient = glam::Vec3::ONE;
        scene.push_colored(
            near,
            &crate::mesh::Transform::default(),
            glam::vec4(1.0, 0.0, 0.0, 0.5),
        );
        scene.push_colored(
            far,
            &crate::mesh::Transform::default(),
            glam::vec4(0.0, 0.0, 1.0, 0.5),
        );

        let at = ((16 * 32) + 16) * 4;
        let control = renderer.picture(&scene, &geometry, &text).pixels;
        let (was_red, was_blue) = (control[at], control[at + 2]);

        renderer.draw_over(near, 1);

        let shot = renderer.picture(&scene, &geometry, &text).pixels;
        let (red, blue) = (shot[at], shot[at + 2]);

        assert!(
            was_blue > was_red,
            "the control reads r {} b {}: the far sheet was already drawn \
             first, so this test is not testing anything",
            was_red,
            was_blue
        );
        assert!(
            red > blue,
            "a layer up, the near sheet reads r {} b {} where the control \
             read r {} b {}: it is still being drawn under the far one",
            red,
            blue,
            was_red,
            was_blue
        );
    }

    /// Spec 0146: and a mesh at the top layer is drawn over a shell of
    /// sky, which is where a thing that stands above the cloud goes.
    ///
    /// **Because over the world is the wrong answer for a thing that
    /// leaves it.** xanadu's Bifröst reaches 2,600 metres and the highest
    /// of that world's cloud decks hangs at a thousand, so the rail at the
    /// top of the climb had cloud painted on it a metre from the eye.
    /// Jake, 2026-12-20: *clouds appear over it*.
    ///
    /// **With its own negative control in the test.** The same frame is
    /// drawn twice and the only thing that differs is the one call: left
    /// alone, the shell is over the lot and paints over the near sheet,
    /// which is the fault this answers.
    #[test]
    fn a_mesh_at_the_top_layer_is_drawn_over_a_shell() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(32, 32)) else {
            return;
        };

        let up = [0.0, 1.0, 0.0];
        let sheet = |z: f32| {
            crate::mesh::MeshData::new(
                vec![
                    crate::mesh::Vertex::new([-4.0, -4.0, z], up, [0.0, 1.0]),
                    crate::mesh::Vertex::new([4.0, -4.0, z], up, [1.0, 1.0]),
                    crate::mesh::Vertex::new([4.0, 4.0, z], up, [1.0, 0.0]),
                    crate::mesh::Vertex::new([-4.0, 4.0, z], up, [0.0, 0.0]),
                ],
                vec![0, 1, 2, 0, 2, 3],
            )
        };
        // the near one made first, so nothing but the layers can be what
        // puts the shell behind it
        let near = renderer.add_mesh(&sheet(-1.0));
        let shell = renderer.add_shell_mesh(&sheet(-2.0));

        let geometry = Geometry::new();
        let text = TextRenderer::new();

        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        let mut scene = Scene::new();
        scene.light.intensity = 0.0;
        scene.light.ambient = glam::Vec3::ONE;
        scene.push_colored(
            near,
            &crate::mesh::Transform::default(),
            glam::vec4(1.0, 0.0, 0.0, 0.5),
        );
        scene.push_colored(
            shell,
            &crate::mesh::Transform::default(),
            glam::vec4(0.0, 0.0, 1.0, 0.5),
        );

        let at = ((16 * 32) + 16) * 4;
        let control = renderer.picture(&scene, &geometry, &text).pixels;
        let (was_red, was_blue) = (control[at], control[at + 2]);

        renderer.draw_over(near, OVER_ALL);

        let shot = renderer.picture(&scene, &geometry, &text).pixels;
        let (red, blue) = (shot[at], shot[at + 2]);

        assert!(
            was_blue > was_red,
            "the control reads r {} b {}: the shell was already drawn \
             under the near sheet, so this test is not testing anything",
            was_red,
            was_blue
        );
        assert!(
            red > blue,
            "at the top layer the near sheet reads r {} b {} where the \
             control read r {} b {}: a cloud deck is still painting over \
             what stands above it",
            red,
            blue,
            was_red,
            was_blue
        );
    }

    /// Spec 0146: and a shell can be drawn over another shell, which is
    /// what a cloud made of two meshes needs.
    ///
    /// **Because the test above only answers a mesh that is not a shell.**
    /// Both halves of a cloud deck come from `add_shell_mesh`, so both land
    /// at `OVER_THE_WORLD` and the one handed over later wins. In xanadu
    /// that is the painted sphere, and the lumps standing on it were behind
    /// it in every overcast frame.
    ///
    /// **With its own negative control**, the same as the test above: the
    /// frame is drawn twice and the one call is the only difference.
    #[test]
    fn a_shell_over_the_sky_is_drawn_over_another_shell() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(32, 32)) else {
            return;
        };

        let up = [0.0, 1.0, 0.0];
        let sheet = |z: f32| {
            crate::mesh::MeshData::new(
                vec![
                    crate::mesh::Vertex::new([-4.0, -4.0, z], up, [0.0, 1.0]),
                    crate::mesh::Vertex::new([4.0, -4.0, z], up, [1.0, 1.0]),
                    crate::mesh::Vertex::new([4.0, 4.0, z], up, [1.0, 0.0]),
                    crate::mesh::Vertex::new([-4.0, 4.0, z], up, [0.0, 0.0]),
                ],
                vec![0, 1, 2, 0, 2, 3],
            )
        };
        // the near one made first, so the later-made far one is over it on
        // mesh order alone, which is the fault
        let near = renderer.add_shell_mesh(&sheet(-1.0));
        let far = renderer.add_shell_mesh(&sheet(-2.0));

        let geometry = Geometry::new();
        let text = TextRenderer::new();

        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        let mut scene = Scene::new();
        scene.light.intensity = 0.0;
        scene.light.ambient = glam::Vec3::ONE;
        scene.push_colored(
            near,
            &crate::mesh::Transform::default(),
            glam::vec4(1.0, 0.0, 0.0, 0.5),
        );
        scene.push_colored(
            far,
            &crate::mesh::Transform::default(),
            glam::vec4(0.0, 0.0, 1.0, 0.5),
        );

        let at = ((16 * 32) + 16) * 4;
        let control = renderer.picture(&scene, &geometry, &text).pixels;
        let (was_red, was_blue) = (control[at], control[at + 2]);

        renderer.draw_over(near, OVER_THE_SKY);

        let shot = renderer.picture(&scene, &geometry, &text).pixels;
        let (red, blue) = (shot[at], shot[at + 2]);

        assert!(
            was_blue > was_red,
            "the control reads r {} b {}: the far shell was already drawn \
             under the near one, so this test is not testing anything",
            was_red,
            was_blue
        );
        assert!(
            red > blue,
            "over the sky the near shell reads r {} b {} where the control \
             read r {} b {}: a shell is still painting over a shell that \
             stands on it",
            red,
            blue,
            was_red,
            was_blue
        );
    }

    /// Spec 0099: nor does it move a cloud deck.
    ///
    /// **The same claim one layer down.** Spec 0086's backdrop takes its sky
    /// mark where it is handed over and is opaque, so it only ever meets the
    /// opaque run. A deck is pushed like any other mesh and is see-through,
    /// so it goes through the translucent runs, and those were `fs_main`:
    /// without a sky pipeline on the translucent states it would wear the
    /// terminator the backdrop had taken off it.
    ///
    /// The same wall, half transparent, pushed rather than handed over.
    #[test]
    fn the_sun_does_not_move_a_cloud_deck() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(64, 64)) else {
            return;
        };

        let up = [0.0, 1.0, 0.0];
        let wall = crate::mesh::MeshData::new(
            vec![
                crate::mesh::Vertex::new([-1.0, -1.0, -1.0], up, [0.0, 1.0]),
                crate::mesh::Vertex::new([1.0, -1.0, -1.0], up, [1.0, 1.0]),
                crate::mesh::Vertex::new([1.0, 1.0, -1.0], up, [1.0, 0.0]),
                crate::mesh::Vertex::new([-1.0, 1.0, -1.0], up, [0.0, 0.0]),
            ],
            vec![0, 1, 2, 0, 2, 3],
        );
        let deck = renderer.add_sky_mesh(&wall);
        let geometry = Geometry::new();
        let text = TextRenderer::new();

        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        // half alpha, so it lands in the translucent runs rather than the
        // opaque one. That is the whole point of the test and it is worth
        // saying out loud: at a full alpha this would pass on the backdrop's
        // own pipeline and prove nothing.
        let shot = |renderer: &mut Renderer, from: Option<glam::Vec3>| {
            let mut scene = Scene::new();
            scene.light.intensity = 0.5;
            scene.light.ambient = glam::Vec3::splat(0.2);

            if let Some(from) = from {
                scene.light.direction = from;
                scene.push_textured(
                    deck,
                    TextureId::WHITE,
                    &crate::mesh::Transform::default(),
                    glam::vec4(1.0, 1.0, 1.0, 0.5),
                    32.0,
                );
            }

            renderer.picture(&scene, &geometry, &text).pixels
        };

        let lit = shot(&mut renderer, Some(glam::Vec3::NEG_Y));
        let away = shot(&mut renderer, Some(glam::Vec3::Y));
        let none = shot(&mut renderer, None);

        assert_ne!(
            lit, none,
            "the deck drew nothing, so this test is testing nothing"
        );
        assert_eq!(
            lit, away,
            "the sky changed when the sun did, so a see-through sky is still \
             being shaded like a solid"
        );
    }

    /// Spec 0086: the sun does not move the sky.
    ///
    /// **xanadu had the sun on its sky dome for a fortnight and it read
    /// as a fault in the weather.** A backdrop went through `fs_main` like
    /// any other mesh, so the half of the dome turned toward the sun came
    /// out brighter, and where `max(dot(N, L), 0)` clipped at nought there
    /// was a hard edge across the sky in the shape of the dome's own
    /// terminator. It was hunted in the storm's picture four times over: the
    /// radial term was taken out, the picture was dumped and found even, the
    /// texture was swapped for a grid and the edge stayed behind the grid,
    /// and every mip level was painted its own hue and all of it came back
    /// level nought. What found it was turning the sun off.
    ///
    /// So the claim is the general one rather than the terminator's: a
    /// backdrop is drawn the same whichever way the light points. That holds
    /// the diffuse, the highlight and the shadow at once, which is what
    /// `fs_sky` drops.
    ///
    /// A wall across the view rather than a dome, because a backdrop is
    /// placed at the eye and a dome seen from inside is back faces. It is
    /// wound toward the camera and its normal points up, square to the
    /// view, so the two suns are straight onto that normal and straight at
    /// the back of it: under `fs_main` one lights it fully and the other
    /// leaves it at the fill.
    #[test]
    fn the_sun_does_not_move_the_sky() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(64, 64)) else {
            return;
        };

        // counter-clockwise seen from the origin looking down -z, so it is a
        // front face and the mesh pass does not cull it
        let up = [0.0, 1.0, 0.0];
        let wall = crate::mesh::MeshData::new(
            vec![
                crate::mesh::Vertex::new([-1.0, -1.0, -1.0], up, [0.0, 1.0]),
                crate::mesh::Vertex::new([1.0, -1.0, -1.0], up, [1.0, 1.0]),
                crate::mesh::Vertex::new([1.0, 1.0, -1.0], up, [1.0, 0.0]),
                crate::mesh::Vertex::new([-1.0, 1.0, -1.0], up, [0.0, 0.0]),
            ],
            vec![0, 1, 2, 0, 2, 3],
        );
        let wall = renderer.add_mesh(&wall);
        let geometry = Geometry::new();
        let text = TextRenderer::new();

        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        // `None` draws no backdrop at all, which is what says the other two
        // drew one. The first draft asked instead that the picture was
        // neither black nor white, and a backdrop lit to clipping is white:
        // the guard failed before the claim could, so breaking `fs_sky` on
        // purpose reported the wrong thing.
        let shot = |renderer: &mut Renderer, from: Option<glam::Vec3>| {
            let mut scene = Scene::new();
            scene.light.intensity = 0.5;
            scene.light.ambient = glam::Vec3::splat(0.2);

            if let Some(from) = from {
                scene.light.direction = from;
                scene.backdrop(wall, TextureId::WHITE, glam::Vec4::ONE, 32.0);
            }

            renderer.picture(&scene, &geometry, &text).pixels
        };

        // straight down onto the wall's own normal, and straight up at the
        // back of it
        let lit = shot(&mut renderer, Some(glam::Vec3::NEG_Y));
        let away = shot(&mut renderer, Some(glam::Vec3::Y));
        let none = shot(&mut renderer, None);

        assert_eq!(lit.len(), away.len());
        assert_ne!(
            lit, none,
            "the backdrop drew nothing, so this test is testing nothing"
        );
        assert_eq!(
            lit, away,
            "the sky changed when the sun did, so a backdrop is still being \
             shaded like a solid"
        );
    }

    /// A cube instance filling a box, which is how a test says "a wall
    /// there" now that spec 0107's tracer reads what is drawn.
    fn standing(box_: Aabb) -> crate::mesh::Transform {
        crate::mesh::Transform::at(box_.center()).with_scale(box_.size())
    }

    /// Spec 0098: an index at or under nought is a mirror and not a lens.
    ///
    /// **A mirror shows what is behind you and a lens shows what is in
    /// front**, so the two are told apart by putting something behind the
    /// eye and nothing in front. xanadu's ball was a lens and read as a
    /// smear of bands in the room's floor colour; what its spec 0064 wants
    /// is the room, the right way up.
    #[test]
    fn a_lens_with_no_index_is_a_mirror() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(128, 128)) else {
            return;
        };

        let cube = renderer.add_mesh(&crate::mesh::MeshData::cube());
        let ball = renderer.add_mesh(&crate::mesh::MeshData::sphere(20, 20));
        let geometry = Geometry::new();
        let text = TextRenderer::new();

        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        let shot = |renderer: &mut Renderer, index: f32| {
            let mut scene = Scene::new();
            scene.light.intensity = 0.0;
            scene.light.ambient = glam::Vec3::ONE;
            // a red wall behind the eye, and nothing at all in front of the
            // ball for a lens to find
            scene.push_colored(
                cube,
                &standing(Aabb::new(
                    glam::vec3(-9.0, -9.0, 4.0),
                    glam::vec3(9.0, 9.0, 5.0),
                )),
                glam::vec4(1.0, 0.0, 0.0, 1.0),
            );
            scene.lens(
                ball,
                &crate::mesh::Transform::at(glam::vec3(0.0, 0.0, -3.0))
                    .with_scale(glam::Vec3::splat(2.0)),
                glam::Vec4::ONE,
                index,
            );

            let shot = renderer.picture(&scene, &geometry, &text);
            let at = ((shot.height / 2) * shot.width + shot.width / 2) as usize * 4;

            (shot.pixels[at], shot.pixels[at + 1], shot.pixels[at + 2])
        };

        let mirror = shot(&mut renderer, -1.0);
        let lens = shot(&mut renderer, 1.52);

        assert!(
            mirror.0 > 100 && mirror.1 < 60 && mirror.2 < 60,
            "the middle of the mirror is {:?}, which is not the wall behind the eye",
            mirror
        );
        assert_ne!(
            mirror, lens,
            "a lens and a mirror drew the same pixel, so the index is not \
             choosing between them"
        );
    }

    /// Spec 0107: a round thing reflects round, because the mirror reads the
    /// mesh that is drawn.
    ///
    /// **This was spec 0098's `Traced::round`**, a flag that said to trace a
    /// cylinder standing in a box, and it existed because the tracer could
    /// not read a turned mesh. It can, so the flag is gone and the claim is
    /// the same one measured the same way: a cylinder is pi over four of the
    /// square it stands in, so it must take visibly less of the ball. A
    /// corner is gone, and nothing had to be told twice for it to go.
    #[test]
    fn a_round_mesh_reflects_round() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(200, 200)) else {
            return;
        };

        let ball = renderer.add_mesh(&crate::mesh::MeshData::sphere(24, 24));
        let cube = renderer.add_mesh(&crate::mesh::MeshData::cube());
        // a unit cylinder in the same bounds as that cube, so the two differ
        // in nothing but their corners
        let tube = renderer.add_mesh(
            &crate::mesh::MeshData::surface(32, 2, |u, v| {
                let round = u * std::f32::consts::TAU;

                glam::vec3(round.cos() * 0.5, v - 0.5, round.sin() * 0.5)
            })
            .two_sided(),
        );
        let geometry = Geometry::new();
        let text = TextRenderer::new();

        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        let covered = |renderer: &mut Renderer, round: bool| {
            let mut scene = Scene::new();
            scene.light.intensity = 0.0;
            scene.light.ambient = glam::Vec3::ONE;

            // a red post behind the eye, which only the mirror can find
            let post = Aabb::new(glam::vec3(-1.0, -4.0, 3.0), glam::vec3(1.0, 4.0, 5.0));
            let red = glam::vec4(1.0, 0.0, 0.0, 1.0);

            scene.push_colored(if round { tube } else { cube }, &standing(post), red);
            scene.lens(
                ball,
                &crate::mesh::Transform::at(glam::vec3(0.0, 0.0, -3.0))
                    .with_scale(glam::Vec3::splat(2.0)),
                glam::Vec4::ONE,
                -1.0,
            );

            let shot = renderer.picture(&scene, &geometry, &text);

            shot.pixels
                .chunks(4)
                .filter(|pixel| pixel[0] > 120 && pixel[1] < 70 && pixel[2] < 70)
                .count()
        };

        let square = covered(&mut renderer, false);
        let round = covered(&mut renderer, true);

        assert!(
            square > 200,
            "the square post covers {} pixels of the ball, which is too few \
             to be measuring anything",
            square
        );
        assert!(
            round < square * 9 / 10,
            "round it covers {} pixels and square {}, which is not a corner \
             gone",
            round,
            square
        );
        assert!(
            round > 100,
            "round it covers {} pixels, so it is not being traced at all",
            round
        );
    }

    /// Spec 0098: the sun does not reach a traced thing under a roof.
    ///
    /// **`shade` has no shadow**, so the one light the mesh pass keeps out
    /// of every room by shadowing it reached every traced surface through
    /// the roof. xanadu rides its lightning on the sun for exactly that
    /// reason, its spec 0016 being that the sun is the light that cannot
    /// get indoors, and the storm outside flashed in a ball two floors in.
    ///
    /// The ambient is nought here, so the sun is the only light there is: a
    /// wall the mirror can see is its colour or it is black.
    #[test]
    fn the_sun_does_not_reach_a_traced_thing_under_a_roof() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(128, 128)) else {
            return;
        };

        let ball = renderer.add_mesh(&crate::mesh::MeshData::sphere(20, 20));
        let cube = renderer.add_mesh(&crate::mesh::MeshData::cube());
        let geometry = Geometry::new();
        let text = TextRenderer::new();

        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        let red = |renderer: &mut Renderer, roofed: bool| {
            let mut scene = Scene::new();
            scene.light.ambient = glam::Vec3::ZERO;
            scene.light.color = glam::Vec3::ONE;
            scene.light.intensity = 1.0;
            // down and away, so it falls on the face of the wall the
            // mirror can see rather than on the wall's top
            scene.light.direction = glam::vec3(0.0, -1.0, 1.0).normalize();

            let wall = Aabb::new(glam::vec3(-9.0, -9.0, 4.0), glam::vec3(9.0, 9.0, 5.0));

            scene.push_colored(cube, &standing(wall), glam::vec4(1.0, 0.0, 0.0, 1.0));

            if roofed {
                // **Wider than the wall, and that is not tidiness.** The
                // roof was nine across and the ray to the sun leaves the
                // ball at (0, 0, -3) along (0, 1, -1) normalised, so it
                // reaches y of 6 at z of exactly -9: the roof's own corner.
                // Spec 0098's slab test counted a corner as a hit and spec
                // 0107's triangles are a coin toss there, so the test was
                // standing on a coincidence. Fourteen puts the ray through
                // the middle of it, which is what the claim is about.
                scene.push_colored(
                    cube,
                    &standing(Aabb::new(
                        glam::vec3(-14.0, 6.0, -14.0),
                        glam::vec3(14.0, 7.0, 14.0),
                    )),
                    glam::vec4(0.0, 0.0, 1.0, 1.0),
                );
            }
            scene.lens(
                ball,
                &crate::mesh::Transform::at(glam::vec3(0.0, 0.0, -3.0))
                    .with_scale(glam::Vec3::splat(2.0)),
                glam::Vec4::ONE,
                -1.0,
            );

            let shot = renderer.picture(&scene, &geometry, &text);

            shot.pixels
                .chunks(4)
                .filter(|pixel| pixel[0] > 90 && pixel[1] < 70 && pixel[2] < 70)
                .count()
        };

        let open = red(&mut renderer, false);
        let roofed = red(&mut renderer, true);

        assert!(
            open > 200,
            "with the sky open the sun lights {} pixels of the wall, which is \
             too few to be measuring anything",
            open
        );
        assert!(
            roofed < open / 10,
            "under a roof the sun still lights {} pixels against {} open",
            roofed,
            open
        );
    }

    /// Spec 0091's cap of two, in the same empty room: two mirrors facing
    /// each other, which is what a hall of mirrors is and what xanadu's
    /// corridor does not do.
    ///
    /// The one-mirror version above passes, so whatever is wrong there is
    /// either the second mirror or the room. This is the second mirror,
    /// alone.
    #[test]
    fn two_mirrors_facing_each_other_both_show_something() {
        let Some(mut renderer) = pollster::block_on(Renderer::offscreen(256, 256)) else {
            return;
        };

        let cube = renderer.add_mesh(&crate::mesh::MeshData::cube());
        let quad = renderer.add_mesh(&crate::mesh::MeshData::plane());
        let near = renderer.add_target(256, 256);
        let far = renderer.add_target(256, 256);
        let geometry = Geometry::new();
        let text = TextRenderer::new();

        // the eye between them, looking at the far one
        let mut eye = Camera::new();
        eye.position = glam::Vec3::ZERO;
        eye.look_at(-glam::Vec3::Z);
        renderer.set_camera(eye);

        let mut scene = Scene::new();
        // **A floor under the whole room, not one small block to one side.**
        // The first version put a single 0.8 cube at x 1.4 and sampled a
        // third of the way across: from one mirror's viewpoint that cube
        // need not land on that pixel at all, so "black" may only have meant
        // "nothing there". A floor fills every sample point from both.
        scene.push_material(
            cube,
            &crate::mesh::Transform::at(glam::Vec3::new(0.0, -1.5, 0.0))
                .with_scale(glam::Vec3::new(12.0, 0.2, 12.0)),
            glam::vec4(1.0, 1.0, 1.0, 1.0),
            64.0,
        );
        scene.push_material(
            cube,
            &crate::mesh::Transform::at(glam::Vec3::new(1.4, 0.0, 0.0))
                .with_scale(glam::Vec3::splat(0.8)),
            glam::vec4(1.0, 1.0, 1.0, 1.0),
            64.0,
        );

        for (target, z, facing) in [
            (far, -4.0f32, glam::Vec3::Z),
            (near, 4.0f32, -glam::Vec3::Z),
        ] {
            let at = glam::Vec3::new(0.0, 0.0, z);
            scene.mirror(&[target, TextureId(target.0 + 1)], at, facing);
            scene.glass(
                quad,
                target,
                &crate::mesh::Transform::at(at)
                    .with_rotation(glam::Quat::from_rotation_x(
                        std::f32::consts::FRAC_PI_2 * facing.z.signum(),
                    ))
                    .with_scale(glam::Vec3::new(3.0, 1.0, 3.0)),
                glam::vec4(1.0, 1.0, 1.0, 1.0),
            );
        }

        // **The offscreen device runs at eight samples with a multisample
        // colour, the same as a window**, so this reproduces the window's
        // conditions and not a simpler path. Checked, because every
        // conclusion below would need re-reading if it did not.
        //
        // **This failed for a day and the engine was right the whole
        // time.** It sampled the horizon row, and a camera at eye height
        // never meets a floor below it, so what it was asking was whether
        // empty sky is lit. One mirror happened to have a cube on that row
        // and the other did not, which produced an asymmetry that looked
        // like a rendering fault and was a sampling one.
        //
        // Twelve things were investigated off the back of it: a warm-up,
        // the fill order, the quad's orientation, the recursion depth, the
        // oblique frustum, submission hazards, usage conflicts, the state
        // swap in `draw_to`, drawing the second target, the multisample
        // resolve, what `Scene` does with two mirrors, and drawing no glass
        // in a target frame at all. None of them was wrong with the engine.
        //
        // So: sample where there is certainly something to see, and say so.
        let shot = renderer.picture(&scene, &geometry, &text);
        // three quarters down, which looks at the floor. The horizon row
        // is level with the eye, and a camera at eye height never meets a
        // floor below it: sampling there asked whether empty sky is lit.
        let at = ((shot.height * 3 / 4) * shot.width + shot.width / 3) as usize * 4;
        let (r, g, b) = (shot.pixels[at], shot.pixels[at + 1], shot.pixels[at + 2]);

        assert!(
            r > 8 || g > 8 || b > 8,
            "the first mirror filled came back {},{},{} a third of the way \
             across, where the room is plainly in view and no bounce is \
             needed. The second mirror in the same frame draws",
            r,
            g,
            b
        );
    }
}

/// The wireframe pass, per spec 0153.
///
/// The mesh pass's two vertex buffers and its camera group, with the edge
/// pool as the index buffer and one colour for the whole frame at group one.
fn create_wireframe_pipeline(
    device: &wgpu::Device,
    camera_bind_group_layout: &wgpu::BindGroupLayout,
    ink_layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
    samples: u32,
) -> wgpu::RenderPipeline {
    let shader =
        device.create_shader_module(wgpu::include_wgsl!("../../res/shaders/wireframe.wgsl"));

    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Wireframe Pipeline Layout"),
        bind_group_layouts: &[Some(camera_bind_group_layout), Some(ink_layout)],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Wireframe Pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[Some(crate::mesh::Vertex::DESC), Some(Instance::DESC)],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        // lines, and no culling: a line has no side to be the back of
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::LineList,
            ..Default::default()
        },
        depth_stencil: Some(depth::outline_state()),
        multisample: wgpu::MultisampleState {
            count: samples,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

/// What the wireframe's colour is bound as: one `vec4`, written when the
/// colour changes rather than every frame.
fn create_ink_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("Wireframe Ink Layout"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}
