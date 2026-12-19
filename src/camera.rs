//! Where the scene is looked at from, and the matrices that follow.
//!
//! Right-handed with y up, and the projection is where that becomes the
//! screen's coordinates. See `specs/0008-camera.md`.

use crate::collision::{Aabb, Ray};
use glam::{Mat3, Mat4, Vec2, Vec3, Vec4};

/// What a camera can see, as six planes facing inward.
///
/// For throwing away work on things that are not in the picture. The arcade
/// asks it which of its lamps are worth sending: a building with a room a
/// hundred and fifty nine metres across has more fittings than the engine
/// carries lamps, and most of them are behind you.
///
/// **A lamp is in the picture when its reach is**, which is why this takes a
/// sphere rather than a point. A lamp outside the view still lights what is
/// inside it, so a lamp may only be thrown away when nothing it could light
/// is on screen. [`PointLight::falloff`] is exactly nought at the range, so
/// everything a lamp lights is inside a sphere of that radius, and the test
/// is whether that sphere reaches the picture.
///
/// [`PointLight::falloff`]: crate::lighting::PointLight::falloff
#[derive(Debug, Copy, Clone)]
pub struct Frustum {
    /// Left, right, bottom, top, near, far. Each is `xyz` a normal pointing
    /// into the frustum and `w` its offset, normalised so the dot product is
    /// a distance in metres.
    sides: [Vec4; 6],
}

impl Frustum {
    /// The planes of a view projection, by Gribb and Hartmann: each side is
    /// the w row of the matrix plus or minus one of the others.
    ///
    /// Normalised on the way in, so `holds_sphere` can compare against a
    /// radius in metres. Unnormalised the test still answers yes or no in
    /// the right places for a point and is wrong for everything else, which
    /// is the kind of wrong that looks right until a lamp winks out.
    pub fn of(view_projection: Mat4) -> Self {
        let m = view_projection.to_cols_array_2d();
        let row = |n: usize| Vec4::new(m[0][n], m[1][n], m[2][n], m[3][n]);
        let (w, x, y, z) = (row(3), row(0), row(1), row(2));

        // near is `w - z` and far is `z`, because spec 0117 reverses the
        // depth: one at the near plane and nought at the far. Which of the
        // two is called which does not change the answer, since the pair is
        // the same pair either way and every side is tested alike, but a
        // comment saying the old thing would be read as the convention.
        let sides = [w + x, w - x, w + y, w - y, w - z, z].map(|side| {
            let length = Vec3::new(side.x, side.y, side.z).length();

            if length > 1e-6 {
                side / length
            } else {
                side
            }
        });

        Self { sides }
    }

    /// Whether any part of a sphere is inside, taking the planes one at a
    /// time.
    ///
    /// Says yes to some spheres that are wholly outside, in the corners
    /// where two planes both pass them. That is the cheap test's one cost
    /// and it is the right way round: it keeps a lamp that did not need
    /// keeping, where the other kind of wrong is a lamp going out.
    pub fn holds_sphere(&self, at: Vec3, radius: f32) -> bool {
        self.sides
            .iter()
            .all(|side| Vec3::new(side.x, side.y, side.z).dot(at) + side.w >= -radius)
    }

    /// Whether the whole of a sphere is inside, with none of it hanging
    /// over an edge.
    ///
    /// The other question, and the one spec 0058 asks first: a thing that is
    /// wholly inside needs none of its parts measured, and a thing that only
    /// touches does. Says no to some spheres that are wholly inside, in the
    /// corners, which costs a run being measured one at a time rather than
    /// taken whole. The error is the right way round for the same reason
    /// `holds_sphere`'s is.
    pub fn holds_all_of(&self, at: Vec3, radius: f32) -> bool {
        self.sides
            .iter()
            .all(|side| Vec3::new(side.x, side.y, side.z).dot(at) + side.w >= radius)
    }

    /// Whether any part of a box is inside.
    ///
    /// **Because a sphere round a long thin thing is nearly all air.**
    /// Spec 0151. The renderer culls by sphere and is right to: it asks
    /// the question once per instance and a sphere is four operations.
    /// A caller that asks it a handful of times a frame can afford the
    /// box, and for a brook a hundred and sixty metres long and three
    /// across the difference is the whole answer, the sphere round it
    /// reaching eighty metres in every direction.
    ///
    /// Taken a plane at a time, against the corner of the box furthest
    /// along that plane's own normal: if even that corner is behind the
    /// plane, the whole box is. Says yes to some boxes that are wholly
    /// outside, in the corners where two planes both pass them, which is
    /// `holds_sphere`'s error and is the right way round for the reason
    /// written there.
    pub fn holds_aabb(&self, held: Aabb) -> bool {
        self.sides.iter().all(|side| {
            let normal = Vec3::new(side.x, side.y, side.z);
            let far = Vec3::select(normal.cmpge(Vec3::ZERO), held.max, held.min);

            normal.dot(far) + side.w >= 0.0
        })
    }

    /// Whether a point is inside.
    pub fn holds(&self, at: Vec3) -> bool {
        self.holds_sphere(at, 0.0)
    }
}

/// Turns a projection's depth back to front: one at the near plane, nought at
/// the far. Spec 0117.
///
/// **Why a buffer wants it that way round.** The depth stored is roughly one
/// over the distance, so under the plain convention almost every value in a
/// long view is crowded up against one, where a float32 steps by two to the
/// minus twenty fourth and no finer. Reversed, that crowd sits against nought
/// instead, where a float has an exponent to spend and the step shrinks with
/// the value. What comes out is precision that falls off with the distance
/// rather than with its square. `renderer::depth::Depth` does that arithmetic
/// and its tests hold the numbers.
///
/// **A matrix after the fact rather than a projection built reversed.**
/// Swapping the near and far arguments to the perspective gives the same
/// matrix when there is no mirror in play, and [`sheared`] is why that is not
/// enough: it puts the near plane on a pane of glass and the algebra it does
/// so with is written for depth nought at the near plane. Shearing in the old
/// convention and reversing afterwards leaves that proof standing, and the
/// glass still lands on the near plane, which is now one rather than nought.
///
/// It maps z to w minus z and leaves the rest alone, so after the divide by w
/// a depth of d becomes one minus d.
fn reversed_depth() -> Mat4 {
    Mat4::from_cols_array(&[
        1.0, 0.0, 0.0, 0.0, //
        0.0, 1.0, 0.0, 0.0, //
        0.0, 0.0, -1.0, 0.0, //
        0.0, 0.0, 1.0, 1.0,
    ])
}

/// Shears a projection's near plane onto a world-space plane. Spec 0093.
///
/// Lengyel's oblique frustum, adapted to the 0 at the near plane and 1 at the
/// far that this engine's projection targets rather than the -1 to 1 the
/// published version assumes.
///
/// **The algebra is not the part worth trusting, so the tests do not check
/// it.** They check what it is for: a point on the plane lands at depth 0, a
/// point behind it lands at less than 0 and is clipped, a point in front of
/// it lands where it already did, and the far plane does not move. Any of
/// those failing is this being wrong, whichever line of it.
fn sheared(projection: Mat4, view: Mat4, plane: Vec4) -> Mat4 {
    // the plane in the camera's own space, where the frustum lives. A plane
    // transforms by the inverse transpose of what moves a point.
    let in_view = view.inverse().transpose() * plane;

    // the corner of the near plane furthest into the half-space being kept,
    // found by unprojecting the sign of the plane's own x and y
    let corner = Vec4::new(in_view.x.signum(), in_view.y.signum(), 1.0, 1.0);
    let unprojected = projection.inverse() * corner;

    let along = in_view.dot(unprojected);
    if along.abs() < 1e-9 {
        // the plane passes through the eye, so there is no near plane to put
        // on it and nothing sensible to shear to
        return projection;
    }

    // the third row carries depth, and replacing it with the plane scaled to
    // meet that corner is what puts the near plane on it. glam is column
    // major, so a row is one component taken across the four columns.
    //
    // **The scale is the fourth row dotted with that corner, not the fourth
    // row's own z.** Taking the constant was the first version and it put
    // the near plane on the glass correctly while sending everything else
    // out of the depth range: a point a metre in front landed at 1.54 and
    // the far plane at -1.03. Read off the matrix rather than assumed, so
    // this holds for any projection and not only the one in use.
    let fourth = Vec4::new(
        projection.x_axis.w,
        projection.y_axis.w,
        projection.z_axis.w,
        projection.w_axis.w,
    );
    let row = in_view * (fourth.dot(unprojected) / along);

    let mut out = projection;
    out.x_axis.z = row.x;
    out.y_axis.z = row.y;
    out.z_axis.z = row.z;
    out.w_axis.z = row.w;

    out
}

/// Where the scene is looked at from.
///
/// World space is right-handed with y up, per `specs/0007-math-types.md`, and
/// the projection targets wgpu's clip space, with the depth reversed per spec
/// 0117: 1 at the near plane and 0 at the far.
#[derive(Debug, Copy, Clone)]
pub struct Camera {
    pub position: Vec3,
    /// Which way it looks, as a unit vector.
    ///
    /// **Private, and that is the whole of spec 0128.** A camera used to
    /// hold the point it looked at, and a game standing a long way from the
    /// origin set that point as `position + facing`. A unit vector added to
    /// a position six hundred kilometres out does not survive: f32 steps
    /// 6.25 cm there, so `target - position` gave the direction back with
    /// most of it rounded away. Measured on xanadu's orbit, the aim was off
    /// by a median 0.70 degrees and a worst of 1.87, a fresh wrong number
    /// every frame, which is a view shaking 13 pixels and sometimes 34.
    ///
    /// A direction has no position in it and cannot be damaged that way.
    /// Set it with [`Camera::look_along`], or [`Camera::look_at`] when what
    /// you have is a point.
    aim: Vec3,
    pub up: Vec3,
    /// Vertical field of view, in radians.
    pub fov_y: f32,
    pub near: f32,
    pub far: f32,
    /// A plane this camera will not draw past, in world space, as
    /// (normal, distance). Spec 0093.
    ///
    /// `None` for every camera but a mirror's, and a camera with none has
    /// exactly the projection it had before this existed.
    clip: Option<Vec4>,
    /// The window, in points, kept in step by the renderer. Spec 0142.
    ///
    /// The size and not only its ratio: a cursor cannot be turned back into a
    /// position in the picture without knowing how big the picture is.
    viewport: Vec2,
}

impl Camera {
    pub fn new() -> Self {
        let position = Vec3::new(0.0, 1.0, 5.0);

        Self {
            position,
            aim: (Vec3::ZERO - position).normalize(),
            up: Vec3::Y,
            fov_y: 60f32.to_radians(),
            near: 0.1,
            far: 100.0,
            clip: None,
            viewport: Vec2::ONE,
        }
    }

    pub fn aspect(&self) -> f32 {
        self.viewport.x / self.viewport.y
    }

    /// The window the camera is drawing into, in points.
    pub fn viewport(&self) -> Vec2 {
        self.viewport
    }

    /// Called by the renderer when the surface changes size. A zero-sized
    /// window would make the projection meaningless, so it is ignored.
    pub(crate) fn set_viewport(&mut self, width: f32, height: f32) {
        if width > 0.0 && height > 0.0 {
            self.viewport = Vec2::new(width, height);
        }
    }

    pub fn view(&self) -> Mat4 {
        glam::camera::rh::view::look_to_mat4(self.position, self.aim, self.up)
    }

    /// Which way it looks, as a unit vector.
    pub fn aim(&self) -> Vec3 {
        self.aim
    }

    /// A point it is looking at, one metre ahead of the eye.
    ///
    /// **For reading and not for aiming.** It is the eye plus the aim, so at
    /// a position far from the origin it is the lossy pair spec 0128 exists
    /// to stop being the stored form. Anything that wants the direction
    /// should ask for [`Camera::aim`].
    pub fn target(&self) -> Vec3 {
        self.position + self.aim
    }

    /// Look this way. Spec 0128.
    ///
    /// The length does not matter and a direction of nothing leaves the
    /// camera looking where it was, rather than sending the view to NaN.
    pub fn look_along(&mut self, direction: Vec3) {
        if let Some(unit) = direction.try_normalize() {
            self.aim = unit;
        }
    }

    /// Look at this point.
    ///
    /// The same as [`Camera::look_along`] of the way from the eye to it, and
    /// a point the camera is already standing on leaves the aim alone. Set
    /// the position first: this reads it, so aiming and then moving leaves
    /// the camera pointing the way it was and not at the point.
    pub fn look_at(&mut self, point: Vec3) {
        self.look_along(point - self.position);
    }

    /// What the renderer draws with: depth reversed, per spec 0117.
    ///
    /// **Built reversed where it can be, and reversed afterwards where it
    /// cannot.** [`reversed_depth`] says the two are the same matrix with no
    /// mirror in play. They are, in real arithmetic. In f32 they are not,
    /// and the product is the one that loses.
    ///
    /// The forward projection carries `far / (far - near)`, which is one
    /// plus `near / (far - near)`. Reversing subtracts one from it, so what
    /// the far plane is made of is whatever survived storing a number a
    /// hair over one in a float that steps by `2^-23` there. Past a ratio of
    /// about eight million the hair is finer than the step: it rounds to
    /// nought and there is no far plane, or it rounds up to a whole step and
    /// the far plane lands at `near * 2^23` whatever `far` says.
    ///
    /// xanadu's round world asks for a near of 0.1 and a far of 1,687,430,
    /// so the second one happened: the real far plane stood at 838,861 and
    /// the sky, hung at 876,814, had a cap of itself clipped off around the
    /// way the camera was pointing. What showed through was the colour the
    /// frame is cleared to. Jake, flying: *there's something black on the
    /// horizon*, and then, with the horizon fixed: *the black thing is
    /// still there*.
    ///
    /// Built reversed, the same two entries are `near / (far - near)` and
    /// `near * far / (far - near)`, which are small numbers a float has the
    /// exponent for. Nothing cancels and the far plane is where it is asked
    /// for.
    pub fn projection(&self) -> Mat4 {
        if self.clip.is_some() {
            return reversed_depth() * self.forward_depth_projection();
        }

        glam::camera::rh::proj::directx::perspective(self.fov_y, self.aspect(), self.far, self.near)
    }

    /// The same projection with depth the way round it used to be: nought at
    /// the near plane and one at the far.
    ///
    /// Not what anything draws with. It is here because [`sheared`] is
    /// written for this convention and because a test that wants to say what
    /// the reversal did needs the thing it was done to.
    fn forward_depth_projection(&self) -> Mat4 {
        let plain = glam::camera::rh::proj::directx::perspective(
            self.fov_y,
            self.aspect(),
            self.near,
            self.far,
        );

        match self.clip {
            None => plain,
            Some(plane) => sheared(plain, self.view(), plane),
        }
    }

    /// The same camera, with a plane it will not draw past. Spec 0093.
    ///
    /// `on_plane` is any point on it and `normal` is which way the kept side
    /// faces; the length of the normal does not matter. A normal of nothing
    /// is not a plane and leaves the camera as it was.
    ///
    /// **What this is for is a mirror in a dense building.** A reflection is
    /// drawn from behind the glass, so standing two metres off a panel puts
    /// the reflected eye two metres into whatever is back there, and
    /// everything between it and the glass lands in the picture. No wall
    /// thickness helps. Without this a mirror can only hang on the outside
    /// of a building, which is what blocked three placements of xanadu's
    /// own hall of mirrors.
    pub fn clipped_at(&self, on_plane: Vec3, normal: Vec3) -> Self {
        let Some(n) = normal.try_normalize() else {
            return *self;
        };

        Self {
            clip: Some(n.extend(-n.dot(on_plane))),
            ..*self
        }
    }

    /// Whether this camera has a plane it will not draw past.
    pub fn clips(&self) -> bool {
        self.clip.is_some()
    }

    /// One matrix taking a world position to clip space.
    pub fn view_projection(&self) -> Mat4 {
        self.projection() * self.view()
    }

    /// The same, for a world already moved so that the eye is at the origin,
    /// per spec 0051.
    ///
    /// This is what the GPU gets. Everything with a position in it is handed
    /// over shifted by `-position` first, and this is the matrix that goes
    /// with that shift: the same view, turned the same way, standing at
    /// nought.
    ///
    /// **Why the shift is worth the trouble.** A coordinate's precision in
    /// f32 is a fraction of its own size, so a surface detail a centimetre
    /// across is lost inside a position thirty kilometres from the origin:
    /// the numbers there step 3.9 mm at a time, and a two centimetre ball
    /// has five of them across it. The shift is done before the model matrix
    /// multiplies anything, so what the GPU adds a centimetre to is a small
    /// number and every digit survives. See spec 0051.
    pub fn view_projection_from_the_eye(&self) -> Mat4 {
        let look = glam::camera::rh::view::look_to_mat4(Vec3::ZERO, self.aim, self.up);

        self.projection() * look
    }

    /// The six planes of what this camera can see, per spec 0050.
    pub fn frustum(&self) -> Frustum {
        Frustum::of(self.view_projection())
    }

    /// The reflection of the world through a plane.
    ///
    /// `on_plane` is any point on the mirror and `normal` is which way it
    /// faces; the length of the normal does not matter. A normal of nothing
    /// is not a plane and gives back the identity.
    ///
    /// Private because no game wants it. What a game wants is [`behind`],
    /// and this is here so that the mirror and the test that holds it are
    /// not two accounts of one reflection.
    ///
    /// [`behind`]: Camera::behind
    fn reflection_in(on_plane: Vec3, normal: Vec3) -> Mat4 {
        let Some(n) = normal.try_normalize() else {
            return Mat4::IDENTITY;
        };

        // p - 2((p - on) . n)n, written as a matrix: the linear part turns
        // the direction and the last column carries the plane's offset.
        let turned = Mat3::IDENTITY - 2.0 * Mat3::from_cols(n * n.x, n * n.y, n * n.z);

        Mat4::from_translation(2.0 * on_plane.dot(n) * n) * Mat4::from_mat3(turned)
    }

    /// The same camera stood the other side of a plane, looking back at it.
    /// Spec 0090.
    ///
    /// This is what a mirror draws with. `on_plane` is any point on the
    /// glass and `normal` is which way it faces; the length of the normal
    /// does not matter, and a normal of nothing leaves the camera where it
    /// is rather than sending it to NaN.
    ///
    /// **What comes out is the reflection with left and right swapped, and
    /// undoing that is the caller's.** Lay the target on the glass with `u`
    /// running the other way. That is the whole of the correction, and
    /// `a_camera_behind_the_glass_and_a_flip_is_a_true_mirror` is what says
    /// so: the pair is identical to reflecting the world and drawing it from
    /// where you already stand, which is the definition of a mirror.
    ///
    /// **Why the flip is not done here.** Negating x in the matrix would
    /// make this a true reflection and give it a negative determinant, which
    /// flips the winding of every triangle in the scene. The pipelines cull
    /// by face, so the mirror would then need a back-culled twin of the
    /// prepass, the hidden pass and the mesh pass. An ordinary camera and a
    /// texture coordinate cost nothing instead.
    pub fn behind(&self, on_plane: Vec3, normal: Vec3) -> Self {
        let across = Self::reflection_in(on_plane, normal);

        Self {
            position: across.transform_point3(self.position),
            // both directions, so they turn without picking up the plane's
            // offset. Moved as a point either would tilt the mirror image
            // by however far the glass is from the origin. Reflecting the
            // aim is exactly reflecting the old target point: the plane's
            // translation cancels in `target - position`, which is what
            // that pair was ever read for.
            aim: across.transform_vector3(self.aim).normalize_or(self.aim),
            up: across.transform_vector3(self.up),
            ..*self
        }
    }

    /// The ray a cursor points along, per spec 0025.
    ///
    /// `cursor` is in points from the window's top left with y going
    /// down, which is where spec 0001 puts everything and where spec 0013
    /// reports it.
    ///
    /// Built by unprojecting twice rather than from the camera's position.
    /// Taking the eye as the origin is the same picture today and only today:
    /// under a perspective projection every ray starts there, and under the
    /// orthographic one spec 0008 leaves out they are parallel and start
    /// nowhere near it. Two unprojections cost one more matrix multiply and
    /// stay right either way.
    ///
    /// A cursor outside the window still gives a ray, pointing where the
    /// window would have been looking. Whether that means anything is the
    /// game's question.
    pub fn ray_through(&self, cursor: Vec2) -> Ray {
        let picture = Vec2::new(
            cursor.x / self.viewport.x * 2.0 - 1.0,
            1.0 - cursor.y / self.viewport.y * 2.0,
        );

        let back = self.view_projection().inverse();
        // depth one is the near plane and nought the far, per spec 0117, and
        // each point is divided by its own w
        let at = |depth: f32| {
            let out = back * Vec4::new(picture.x, picture.y, depth, 1.0);

            out.truncate() / out.w
        };

        let near = at(1.0);

        Ray::new(near, at(0.0) - near)
    }
}

impl Default for Camera {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {

    /// Spec 0151: a box is held by where the box is, not by where a
    /// sphere round it would reach.
    ///
    /// The brook is the case that wanted this. A hundred and sixty metres
    /// of water three metres across, off to one side: the sphere round it
    /// has a radius of eighty and is in front of you from almost
    /// anywhere, and the box is not.
    #[test]
    fn a_frustum_holds_a_box_by_the_box() {
        let mut camera = Camera::new();
        camera.position = Vec3::ZERO;
        camera.look_at(-Vec3::Z);
        camera.fov_y = 60f32.to_radians();

        let seen = camera.frustum();
        let ahead = Aabb::new(Vec3::new(-1.0, -1.0, -20.0), Vec3::new(1.0, 1.0, -10.0));
        let behind = Aabb::new(Vec3::new(-1.0, -1.0, 10.0), Vec3::new(1.0, 1.0, 20.0));

        assert!(seen.holds_aabb(ahead), "straight ahead");
        assert!(!seen.holds_aabb(behind), "at your back");

        // and the one the sphere cannot tell: a long thin run beside you,
        // wholly out of view, whose sphere reaches across the whole
        // picture.
        let alongside = Aabb::new(Vec3::new(80.0, -1.0, -80.0), Vec3::new(83.0, 1.0, 80.0));
        let (middle, radius) = (
            (alongside.min + alongside.max) * 0.5,
            (alongside.max - alongside.min).length() * 0.5,
        );

        assert!(
            !seen.holds_aabb(alongside),
            "a run of water off to the side is not in front of you"
        );
        assert!(
            seen.holds_sphere(middle, radius),
            "and the sphere round it says it is, which is why this exists"
        );
    }

    /// Spec 0050: a frustum holds what is in front of it and not what is
    /// behind.
    ///
    /// The one that matters is behind. An unguarded projection sends a point
    /// at your back through a negative w and it comes out mirrored into the
    /// middle of the picture, which is how a thing nobody can see takes the
    /// place of one they can. Planes have no such trick: behind is behind.
    #[test]
    fn a_frustum_holds_what_is_in_front_of_it() {
        let mut camera = Camera::new();
        camera.position = Vec3::ZERO;
        camera.look_at(-Vec3::Z);
        camera.fov_y = 60f32.to_radians();

        let seen = camera.frustum();

        assert!(seen.holds(Vec3::new(0.0, 0.0, -10.0)), "straight ahead");
        assert!(!seen.holds(Vec3::new(0.0, 0.0, 10.0)), "at your back");
        assert!(
            !seen.holds(Vec3::new(0.0, 0.0, -0.01)),
            "inside the near plane"
        );
        assert!(
            !seen.holds(Vec3::new(0.0, 0.0, -(camera.far + 1.0))),
            "past the far plane"
        );
        assert!(
            !seen.holds(Vec3::new(40.0, 0.0, -10.0)),
            "far off to the side"
        );
    }

    /// Spec 0050: and holds a sphere whose middle is outside but whose edge
    /// is not.
    ///
    /// The whole reason it takes a radius. A lamp beside the picture lights
    /// what is in it, so throwing the lamp away because its middle is out of
    /// shot puts out a light you can see the work of.
    ///
    /// Walks a sphere sideways out of the picture and finds where it stops
    /// being held, then checks that place against the plane itself. The
    /// control is a radius of nought: the same sphere is then dropped a good
    /// deal earlier.
    #[test]
    fn a_frustum_holds_a_sphere_it_only_clips() {
        let mut camera = Camera::new();
        camera.position = Vec3::ZERO;
        camera.look_at(-Vec3::Z);
        camera.fov_y = 60f32.to_radians();

        let seen = camera.frustum();
        let reach = 3.0f32;
        let out = |radius: f32| {
            let mut across = 0.0f32;

            while across < 60.0 {
                if !seen.holds_sphere(Vec3::new(across, 0.0, -10.0), radius) {
                    return across;
                }
                across += 0.01;
            }

            across
        };

        let with_it = out(reach);
        let without = out(0.0);

        assert!(
            with_it > without + reach * 0.5,
            "a sphere of {} reaches {:.2} against a point's {:.2}",
            reach,
            with_it,
            without
        );

        // and a sphere wholly past the side is still dropped
        assert!(
            !seen.holds_sphere(Vec3::new(without + reach * 4.0, 0.0, -10.0), reach),
            "a sphere well outside was held"
        );
    }

    /// Spec 0050: the planes are normalised, so a radius means metres.
    ///
    /// Unnormalised, the test still answers correctly for a point and is
    /// wrong by whatever each row happens to scale to for a sphere, which
    /// looks right until a lamp winks out.
    ///
    /// Against a side plane, and that is the whole of why this test is
    /// written the way it is. A first draft measured the near plane and
    /// passed with the normalising taken out, because this projection's z
    /// row is already a hair over unit length: normalising it does nothing
    /// and the test was watching the one plane that could not tell. The side
    /// planes come out twice as long at this field of view, so they can.
    ///
    /// The distance is worked out from the geometry rather than from the
    /// frustum. A camera at the origin looking down -z has its right plane
    /// through the origin with inward unit normal `(-cos p, 0, -sin p)`,
    /// where `p` is the horizontal half angle. A point a metre beyond the
    /// edge is `cos p` from the plane, so a sphere there is held when its
    /// radius reaches that and not before.
    #[test]
    fn the_sides_of_a_frustum_measure_in_metres() {
        let mut camera = Camera::new();
        camera.position = Vec3::ZERO;
        camera.look_at(-Vec3::Z);
        camera.fov_y = 60f32.to_radians();

        let seen = camera.frustum();
        let half = ((camera.fov_y * 0.5).tan() * camera.aspect()).atan();
        let ahead = 10.0f32;
        // a metre beyond where the edge crosses this depth
        let out = Vec3::new(ahead * half.tan() + 1.0, 0.0, -ahead);
        let reach = half.cos();

        assert!(
            seen.holds_sphere(out, reach * 1.05),
            "a sphere of {:.3} m did not reach a plane {:.3} m off",
            reach * 1.05,
            reach
        );
        assert!(
            !seen.holds_sphere(out, reach * 0.95),
            "a sphere of {:.3} m did reach it",
            reach * 0.95
        );
    }
    use super::*;
    use glam::{vec2, vec3};

    /// True when a world point lands inside the box the GPU keeps: x and y
    /// within -w to w, and depth within 0 to w.
    fn is_on_screen(camera: &Camera, point: Vec3) -> bool {
        let clip = camera.view_projection() * point.extend(1.0);

        clip.w > 0.0
            && clip.x.abs() <= clip.w
            && clip.y.abs() <= clip.w
            && (0.0..=clip.w).contains(&clip.z)
    }

    #[test]
    fn view_matrix_places_the_camera() {
        let camera = Camera::new();
        // the camera's own position is the origin of view space
        let eye = camera.view() * camera.position.extend(1.0);

        assert!(eye.truncate().length() < 1e-5, "eye was {:?}", eye);

        // and it looks down -z, so the target is in front of it
        let target = camera.view() * camera.target().extend(1.0);
        assert!(target.z < 0.0, "target was {:?}", target);
    }

    /// Spec 0117: the near plane is one and the far plane nought, which is
    /// the way round wgpu's clip space will take and this engine's depth
    /// state is written for.
    #[test]
    fn projection_matches_wgpu_clip_space() {
        let camera = Camera::new();
        let projection = camera.projection();

        let near = projection * glam::vec4(0.0, 0.0, -camera.near, 1.0);
        let far = projection * glam::vec4(0.0, 0.0, -camera.far, 1.0);

        assert!(
            (near.z / near.w - 1.0).abs() < 1e-5,
            "near was {}",
            near.z / near.w
        );
        assert!((far.z / far.w).abs() < 1e-5, "far was {}", far.z / far.w);
    }

    /// And that a far plane a million times the near one is still the far
    /// plane, which is what `Camera::projection` is built reversed for.
    ///
    /// The numbers are xanadu's own on a world 213 km in radius. Under the
    /// fault everything past 838,861 was clipped away, the sky among it.
    #[test]
    fn a_far_plane_far_past_the_near_one_is_still_where_it_was_asked_for() {
        let mut camera = Camera::new();
        camera.set_viewport(1200.0, 948.0);
        camera.near = 0.1;
        camera.far = 1_687_430.4;

        let depth = |z: f32| {
            let at = camera.projection() * glam::vec4(0.0, 0.0, -z, 1.0);

            at.z / at.w
        };

        // where xanadu hangs its sky, which is the thing that went missing
        assert!(depth(876_814.0) > 0.0, "the sky was clipped");

        for share in [0.001f32, 0.5, 0.9, 0.999] {
            let at = depth(camera.far * share);

            assert!(
                at > 0.0 && at < 1.0,
                "{} of the way out landed at depth {at}",
                share
            );
        }

        assert!(
            depth(camera.far * 1.001) < 0.0,
            "past the far plane was still drawn"
        );
    }

    /// And that the reversal is the whole of the difference, so nothing else
    /// about the picture moved with it.
    #[test]
    fn the_reversal_is_one_minus_the_depth_and_nothing_else() {
        let mut camera = Camera::new();
        camera.set_viewport(1600.0, 900.0);

        for z in [0.2f32, 1.0, 7.5, 60.0, 99.0] {
            let at = glam::vec4(0.9, -0.4, -z, 1.0);
            let was = camera.forward_depth_projection() * at;
            let now = camera.projection() * at;

            assert!((now.w - was.w).abs() < 1e-5, "w moved at {} metres", z);
            assert!(
                (now.x - was.x).abs() < 1e-5 && (now.y - was.y).abs() < 1e-5,
                "the picture moved at {} metres",
                z
            );
            assert!(
                (now.z / now.w - (1.0 - was.z / was.w)).abs() < 1e-5,
                "at {z} the depth went to {} where one minus the old is {}",
                now.z / now.w,
                1.0 - was.z / was.w
            );
        }
    }

    #[test]
    fn the_viewport_is_kept_and_aspect_still_follows_it() {
        // the size and not only its ratio: a cursor cannot be turned back into
        // a position in the picture without knowing how big the picture is
        let mut camera = Camera::new();
        camera.set_viewport(1600.0, 900.0);

        assert_eq!(camera.viewport(), vec2(1600.0, 900.0));
        assert_eq!(camera.aspect(), 16.0 / 9.0);

        camera.set_viewport(800.0, 800.0);

        assert_eq!(camera.viewport(), vec2(800.0, 800.0));
        assert_eq!(camera.aspect(), 1.0);
    }

    #[test]
    fn a_zero_viewport_is_ignored() {
        // a minimized window reports zero, and a projection through it is
        // meaningless rather than merely wrong
        let mut camera = Camera::new();
        camera.set_viewport(800.0, 800.0);
        camera.set_viewport(0.0, 0.0);

        assert_eq!(camera.viewport(), vec2(800.0, 800.0));
        assert_eq!(camera.aspect(), 1.0);
    }

    /// A camera looking at the origin from along +z, with a window to point at.
    fn looking() -> Camera {
        let mut camera = Camera::new();
        camera.position = vec3(0.0, 0.0, 10.0);
        camera.look_at(Vec3::ZERO);
        camera.set_viewport(1600.0, 900.0);

        camera
    }

    #[test]
    fn the_middle_of_the_window_looks_at_the_target() {
        let camera = looking();
        let ray = camera.ray_through(camera.viewport() * 0.5);

        let toward = camera.aim();

        assert!(
            ray.direction.dot(toward) > 0.9999,
            "the middle points {:?}, not {:?}",
            ray.direction,
            toward
        );
    }

    #[test]
    fn a_ray_goes_back_through_the_point_that_made_it() {
        // the whole of what this is for: a world point projected to a pixel,
        // and that pixel's ray passing back through the point
        let camera = looking();
        let point = vec3(1.5, -0.8, 2.0);

        let clip = camera.view_projection() * point.extend(1.0);
        let ndc = clip.truncate() / clip.w;
        let cursor = vec2(
            (ndc.x * 0.5 + 0.5) * camera.viewport().x,
            (1.0 - (ndc.y * 0.5 + 0.5)) * camera.viewport().y,
        );

        let ray = camera.ray_through(cursor);
        let along = (point - ray.origin).dot(ray.direction);
        let nearest = ray.at(along);

        assert!(
            (nearest - point).length() < 1e-3,
            "the ray passes {:?}, not {:?}",
            nearest,
            point
        );
    }

    #[test]
    fn a_cursor_ray_starts_at_the_near_plane() {
        let camera = looking();
        let ray = camera.ray_through(camera.viewport() * 0.5);

        let off = (ray.origin - camera.position).length();

        assert!(
            (off - camera.near).abs() < 1e-3,
            "it starts {} from the eye, not {}",
            off,
            camera.near
        );
    }

    #[test]
    fn a_cursor_ray_is_normalised() {
        // so a distance a ray cast reports is a distance in world units rather
        // than a multiple of the near to far span
        let camera = looking();

        for at in [vec2(0.0, 0.0), vec2(1600.0, 900.0), vec2(300.0, 700.0)] {
            let ray = camera.ray_through(at);

            assert!(
                (ray.direction.length() - 1.0).abs() < 1e-5,
                "{:?} gave a direction of {}",
                at,
                ray.direction.length()
            );
        }
    }

    #[test]
    fn the_two_sides_of_the_window_point_to_their_own_sides() {
        let camera = looking();
        let middle = camera.viewport().y * 0.5;

        let left = camera.ray_through(vec2(10.0, middle));
        let right = camera.ray_through(vec2(1590.0, middle));

        assert!(
            left.direction.x < 0.0,
            "the left points {:?}",
            left.direction
        );
        assert!(
            right.direction.x > 0.0,
            "the right points {:?}",
            right.direction
        );
    }

    #[test]
    fn the_corners_spread_outwards() {
        let camera = looking();
        let middle = camera.ray_through(camera.viewport() * 0.5);

        let corners = [
            vec2(0.0, 0.0),
            vec2(1600.0, 0.0),
            vec2(0.0, 900.0),
            vec2(1600.0, 900.0),
        ];

        for corner in corners {
            let ray = camera.ray_through(corner);

            assert!(
                ray.direction.dot(middle.direction) < 0.99,
                "{:?} points the same way as the middle",
                corner
            );
        }

        // and away from each other rather than converging
        let top_left = camera.ray_through(corners[0]).direction;
        let bottom_right = camera.ray_through(corners[3]).direction;

        assert!(top_left.x < 0.0 && top_left.y > 0.0, "{:?}", top_left);
        assert!(
            bottom_right.x > 0.0 && bottom_right.y < 0.0,
            "{:?}",
            bottom_right
        );
    }

    #[test]
    fn a_ray_through_a_box_hits_it() {
        // what this is for: the ray goes straight into the cast spec 0014
        // already does, so pointing at a thing is this and then that
        let camera = looking();
        let box_ = crate::collision::Aabb::from_center_size(Vec3::ZERO, Vec3::splat(2.0));

        let middle = camera.ray_through(camera.viewport() * 0.5);
        assert!(middle.hit_aabb(&box_).is_some(), "the middle missed it");

        let corner = camera.ray_through(Vec2::ZERO);
        assert!(corner.hit_aabb(&box_).is_none(), "a corner hit it");
    }

    #[test]
    fn a_cursor_off_the_edge_still_gives_a_ray() {
        // the arithmetic holds past the edges, and whether a cursor that has
        // left the window means anything is the game's question
        let camera = looking();
        let ray = camera.ray_through(vec2(-400.0, 1400.0));

        assert!((ray.direction.length() - 1.0).abs() < 1e-5);
        assert!(ray.direction.x < 0.0, "{:?}", ray.direction);
        assert!(ray.direction.y < 0.0, "{:?}", ray.direction);
    }

    #[test]
    fn the_default_camera_sees_the_origin() {
        let camera = Camera::new();

        assert!(is_on_screen(&camera, Vec3::ZERO));
        // and a point behind the camera is not on screen
        assert!(!is_on_screen(&camera, Vec3::new(0.0, 1.0, 10.0)));
    }

    /// Spec 0128: an aim is the same direction however far from the origin
    /// the eye stands.
    ///
    /// **The fault this closes, in one number.** xanadu rode an orbit six
    /// hundred kilometres out and set its aim as `position + facing`. f32
    /// steps 6.25 cm out there, so the unit vector landed on that grid and
    /// came back out of `target - position` with most of itself gone: over
    /// 200 frames of one ride the aim was off by a median 0.70 degrees and a
    /// worst of 1.87, a fresh wrong number every frame, which is a view that
    /// shakes by 13 pixels and sometimes 34. A direction has no position in
    /// it, so there is nothing for the eye's own magnitude to round away.
    #[test]
    fn an_aim_survives_a_long_way_from_the_origin() {
        let truth = Vec3::new(0.3, -0.82, 0.49).normalize();

        for out in [0.0f32, 1_000.0, 320_000.0, 600_000.0, 2_000_000.0] {
            let mut camera = Camera::new();
            camera.position = Vec3::splat(out);
            camera.look_along(truth);

            let off = camera.aim().dot(truth).clamp(-1.0, 1.0).acos().to_degrees();

            assert!(
                off < 1e-3,
                "{} m out, the aim was {} degrees off and came out {}",
                out,
                off,
                camera.aim()
            );
        }
    }

    /// And through the matrix the GPU is actually handed, which is where it
    /// mattered.
    ///
    /// Spec 0051 shifts the world so the eye is at nought, and that shift
    /// cannot help an aim already rounded away before it: the matrix was
    /// built from `target - position`, so the view was turned by whatever
    /// the rounding came to. A thing dead ahead lands in the middle of the
    /// picture, at any distance from the origin.
    #[test]
    fn the_eyes_own_matrix_keeps_the_aim_a_long_way_out() {
        let truth = Vec3::new(0.3, -0.82, 0.49).normalize();

        for out in [0.0f32, 320_000.0, 600_000.0] {
            let mut camera = Camera::new();
            camera.set_viewport(1920.0, 1080.0);
            camera.position = Vec3::splat(out);
            camera.look_along(truth);

            // a hundred metres straight ahead, in the shifted world
            let clip = camera.view_projection_from_the_eye() * (truth * 100.0).extend(1.0);

            assert!(clip.w > 0.0, "{} m out, it came out behind the camera", out);
            assert!(
                (clip.x / clip.w).abs() < 1e-4 && (clip.y / clip.w).abs() < 1e-4,
                "{} m out, a thing dead ahead landed at {}, {}",
                out,
                clip.x / clip.w,
                clip.y / clip.w
            );
        }
    }

    #[test]
    fn moving_the_camera_changes_the_view() {
        let camera = Camera::new();
        let before = camera.view();

        // a pan: the eye moves and the camera keeps facing the same way, so
        // the world slides across the screen. Spec 0128 is why there is one
        // line here and not two: the aim is a direction, so moving the eye
        // leaves it alone and there is nothing to move along with it.
        let mut panned = camera;
        panned.position += Vec3::new(2.0, 0.0, 0.0);

        assert_ne!(before, panned.view());

        let was = camera.view_projection() * Vec3::ZERO.extend(1.0);
        let now = panned.view_projection() * Vec3::ZERO.extend(1.0);
        assert!(
            now.x / now.w < was.x / was.w,
            "the origin should sit further left after panning right"
        );
    }

    /// Spec 0128: moving the eye keeps the way the camera looks, and not
    /// the point it was looking at.
    ///
    /// **Which is the opposite of what this test used to say.** A camera held
    /// the point, so moving the position alone swung it round to keep that
    /// point in the middle of the picture. Nothing leaned on that: every call
    /// site in the engine and in all fourteen games sets the aim after the
    /// position, every frame, so each of them aims itself afresh anyway.
    #[test]
    fn moving_the_eye_keeps_the_way_it_looks() {
        let mut camera = Camera::new();
        camera.look_at(Vec3::ZERO);

        let aimed = camera.aim();
        let was = camera.view_projection() * Vec3::ZERO.extend(1.0);
        assert!((was.x / was.w).abs() < 1e-5, "the origin starts centred");

        // two metres to the right, and nothing said to look anywhere
        camera.position += Vec3::new(2.0, 0.0, 0.0);

        assert!(
            camera.aim().distance(aimed) < 1e-6,
            "the aim came out {} rather than {}",
            camera.aim(),
            aimed
        );

        // so the origin is off to one side now rather than still centred
        let now = camera.view_projection() * Vec3::ZERO.extend(1.0);
        assert!(now.w > 0.0, "the origin is still in front of the camera");
        assert!(
            now.x / now.w < -1e-3,
            "the origin should have slid left, and sat at {}",
            now.x / now.w
        );
    }

    /// Spec 0051: moving the world under the eye puts a thing in the same
    /// place on the screen, so nothing at ordinary distances changes.
    #[test]
    fn the_eye_at_the_origin_sees_what_the_eye_in_the_world_saw() {
        let mut camera = Camera::new();
        camera.position = Vec3::new(3.0, 2.0, 40.0);
        camera.look_at(Vec3::new(-1.0, 0.5, 0.0));
        camera.viewport = Vec2::new(1600.0, 900.0);

        let world = camera.view_projection();
        let eyed = camera.view_projection_from_the_eye();

        for at in [
            Vec3::ZERO,
            Vec3::new(5.0, 1.0, 10.0),
            Vec3::new(-20.0, -3.0, -15.0),
            Vec3::new(0.25, 60.0, 2.0),
        ] {
            let was = world * at.extend(1.0);
            let is = eyed * (at - camera.position).extend(1.0);
            let was = was.truncate() / was.w;
            let is = is.truncate() / is.w;

            assert!(
                was.distance(is) < 1e-4,
                "{} landed at {} from the world and {} from the eye",
                at,
                was,
                is
            );
        }
    }

    /// A mirror on the wall at x = 2, facing back down the room.
    const GLASS_ON: Vec3 = Vec3::new(2.0, 1.5, 0.0);
    const GLASS_FACES: Vec3 = Vec3::NEG_X;

    fn standing_at(position: Vec3, target: Vec3) -> Camera {
        let mut camera = Camera::new();
        camera.position = position;
        camera.look_at(target);
        camera.set_viewport(800.0, 600.0);
        camera
    }

    #[test]
    fn a_camera_behind_the_glass_stands_the_same_distance_the_other_side() {
        // half a metre short of the glass, looking straight at it
        let camera = standing_at(Vec3::new(1.5, 1.5, 0.0), GLASS_ON);
        let seen = camera.behind(GLASS_ON, GLASS_FACES);

        assert!(
            (seen.position.x - 2.5).abs() < 1e-5,
            "stood at {} rather than half a metre past the glass",
            seen.position
        );
        // nothing moved along the plane
        assert!((seen.position.y - 1.5).abs() < 1e-5);
        assert!(seen.position.z.abs() < 1e-5);
        // and it looks back the way it came
        assert!(
            seen.target().x < seen.position.x,
            "looking away from the glass: at {} from {}",
            seen.target(),
            seen.position
        );
    }

    #[test]
    fn the_plane_itself_does_not_move() {
        let across = Camera::reflection_in(GLASS_ON, GLASS_FACES);

        for along in [
            Vec3::ZERO,
            Vec3::Y * 3.0,
            Vec3::Z * -4.0,
            Vec3::new(0.0, 1.0, 2.0),
        ] {
            let on = GLASS_ON + along;
            let seen = across.transform_point3(on);
            assert!(
                seen.distance(on) < 1e-5,
                "a point on the plane moved from {} to {}",
                on,
                seen
            );
        }
    }

    #[test]
    fn standing_behind_the_glass_twice_is_standing_still() {
        let camera = standing_at(Vec3::new(-3.0, 2.2, 4.5), Vec3::new(0.5, 1.0, -1.0));
        let back = camera
            .behind(GLASS_ON, GLASS_FACES)
            .behind(GLASS_ON, GLASS_FACES);

        assert!(back.position.distance(camera.position) < 1e-5);
        assert!(back.aim().distance(camera.aim()) < 1e-5);
        assert!(back.up.distance(camera.up) < 1e-5);
    }

    #[test]
    fn up_turns_without_picking_up_the_plane_s_offset() {
        // the glass is two metres off the origin, so moving `up` as though
        // it were a position would shift it by that two metres as well as
        // turning it, and the mirror would show the room leaning.
        let camera = standing_at(Vec3::new(1.0, 1.5, 0.0), GLASS_ON);
        let seen = camera.behind(GLASS_ON, GLASS_FACES);

        // this glass faces along x and up is along y, so up is untouched
        assert!(
            seen.up.distance(Vec3::Y) < 1e-5,
            "up came out as {} rather than straight up",
            seen.up
        );
    }

    #[test]
    fn a_plane_with_no_normal_leaves_the_camera_where_it_is() {
        let camera = standing_at(Vec3::new(1.0, 1.5, 0.0), Vec3::ZERO);
        let seen = camera.behind(GLASS_ON, Vec3::ZERO);

        assert!(seen.position.is_finite(), "{}", seen.position);
        assert!(seen.position.distance(camera.position) < 1e-5);
        assert!(seen.aim().distance(camera.aim()) < 1e-5);
        assert!(seen.up.distance(camera.up) < 1e-5);
    }

    #[test]
    fn a_camera_behind_the_glass_does_not_turn_the_picture_inside_out() {
        // **Why the mirror pass needs no pipeline of its own.** A true
        // reflection has a negative determinant and flips the winding of
        // every triangle, which would mean a back-culled twin of the
        // prepass, the hidden pass and the mesh pass. A camera cannot have a
        // negative determinant, so this one draws with the pipelines that
        // already exist.
        let camera = standing_at(Vec3::new(1.0, 1.6, 0.5), Vec3::new(2.0, 1.4, -0.5));
        let seen = camera.behind(GLASS_ON, GLASS_FACES);

        let straight = camera.view_projection().determinant();
        let mirrored = seen.view_projection().determinant();

        assert!(
            straight * mirrored > 0.0,
            "the determinants disagree in sign, {} and {}, so this camera \
             flips winding after all and the mirror needs its own cull",
            straight,
            mirrored
        );
    }

    #[test]
    fn a_camera_behind_the_glass_and_a_flip_is_a_true_mirror() {
        // **The claim the whole design rests on.** A mirror is the world
        // reflected through the glass and drawn from where you already
        // stand. That is not a camera, because its determinant is negative.
        //
        // What is a camera is the view from behind the glass, and the two
        // differ by one flip in x. So the renderer draws an ordinary frame
        // and the glass wears it with `u` the other way round, and nothing
        // anywhere needs a reflected pipeline.
        //
        // If this ever fails, the flip is not the correction and the mirror
        // is showing the room with left and right swapped, which no picture
        // of a room can tell you.
        let flip_x = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));

        for (at, looking) in [
            (Vec3::new(1.0, 1.6, 0.5), Vec3::new(2.0, 1.4, -0.5)),
            (Vec3::new(-6.0, 1.7, 3.0), Vec3::new(2.0, 1.5, 0.5)),
            (Vec3::new(0.2, 0.9, -2.0), Vec3::new(2.0, 2.0, 1.0)),
        ] {
            let camera = standing_at(at, looking);

            let truly = camera.view_projection() * Camera::reflection_in(GLASS_ON, GLASS_FACES);
            let cheaply = flip_x * camera.behind(GLASS_ON, GLASS_FACES).view_projection();

            for point in [
                Vec3::ZERO,
                Vec3::new(1.0, 0.5, 1.0),
                Vec3::new(-4.0, 2.0, -2.0),
                Vec3::new(1.9, 1.5, 0.2),
                Vec3::new(-1.0, 3.0, -7.0),
            ] {
                let a = truly * point.extend(1.0);
                let b = cheaply * point.extend(1.0);
                let a = a.truncate() / a.w;
                let b = b.truncate() / b.w;

                assert!(
                    a.distance(b) < 1e-4,
                    "from {} the mirror puts {} at {} and the flipped camera at {}",
                    at,
                    point,
                    a,
                    b
                );
            }
        }
    }

    /// A camera two metres west of the glass, looking at it.
    fn at_the_glass() -> Camera {
        // **A mirror's camera, which is the only arrangement this clip is
        // for.** Putting the near plane on the glass keeps what is beyond
        // the glass from where the camera stands, which for a mirror is the
        // room, and clips what is between them, which is whatever stands
        // behind the real panel. The first version of these tests had the
        // camera in front and expected the near side kept, which is the
        // other arrangement entirely.
        standing_at(GLASS_ON - Vec3::X * 2.0 + Vec3::Y * 0.1, GLASS_ON)
            .behind(GLASS_ON, GLASS_FACES)
    }

    /// Where a point lands in normalised device coordinates.
    fn lands(camera: &Camera, at: Vec3) -> Vec3 {
        let clip = camera.view_projection() * at.extend(1.0);
        clip.truncate() / clip.w
    }

    #[test]
    fn a_camera_with_no_clip_plane_is_unchanged() {
        let camera = at_the_glass();

        assert!(!camera.clips());

        // **Near enough and not the same bits**, since `Camera::projection`
        // builds this one reversed rather than reversing it. The two are one
        // matrix in real arithmetic and differ in the last place or two of
        // the depth row, where the one built reversed is the nearer of the
        // two to the real answer.
        let was = reversed_depth()
            * glam::camera::rh::proj::directx::perspective(
                camera.fov_y,
                camera.aspect(),
                camera.near,
                camera.far,
            );

        assert!(
            camera
                .projection()
                .to_cols_array()
                .iter()
                .zip(was.to_cols_array())
                .all(|(now, was)| (now - was).abs() <= 1e-6 * was.abs().max(1.0)),
            "a camera with no plane does not have the projection it had: {:?} against {:?}",
            camera.projection(),
            was
        );

        // and a normal of nothing is not a plane
        let still = camera.clipped_at(GLASS_ON, Vec3::ZERO);
        assert!(!still.clips(), "a normal of nothing made a clip plane");
    }

    #[test]
    fn the_clip_plane_lands_on_the_near_plane() {
        // the glass faces back down the room, and what is kept is the side
        // the camera is on
        let camera = at_the_glass().clipped_at(GLASS_ON, GLASS_FACES);
        assert!(camera.clips());

        // points on the plane, spread across it so this is not one lucky spot
        for along in [
            Vec3::ZERO,
            Vec3::Y,
            Vec3::Z * 1.5,
            Vec3::new(0.0, -0.8, -1.0),
        ] {
            let on = GLASS_ON + along;
            let depth = lands(&camera, on).z;

            assert!(
                (depth - 1.0).abs() < 1e-3,
                "{} is on the glass and landed at depth {:.5}, where spec 0117 \
                 puts the near plane at 1. A mirror whose own surface is \
                 clipped has a seam down it",
                on,
                depth
            );
        }
    }

    #[test]
    fn what_is_behind_the_glass_is_clipped() {
        let camera = at_the_glass().clipped_at(GLASS_ON, GLASS_FACES);

        // the nook's fitting that found this: 30 cm the far side of the glass
        for past in [0.3f32, 1.0, 1.8] {
            let behind = GLASS_ON - GLASS_FACES * past;
            let depth = lands(&camera, behind).z;

            assert!(
                depth > 1.0,
                "{:.1} m behind the glass landed at depth {:.4}, which is \
                 inside the frustum, so it is drawn in the reflection",
                past,
                depth
            );
        }
    }

    #[test]
    fn shearing_the_near_plane_moves_nothing_in_front_of_it() {
        let plain = at_the_glass();
        let clipped = plain.clipped_at(GLASS_ON, GLASS_FACES);

        // **Across the picture and not in depth.** Shearing the near plane
        // is a change to depth by construction; what must not change is
        // where a thing sits on the screen, or the reflection would be a
        // different picture of the room rather than the same one clipped.
        for at in [
            GLASS_ON + Vec3::new(-0.5, 0.4, 0.3),
            GLASS_ON + Vec3::new(-2.5, -0.3, -0.6),
            GLASS_ON + Vec3::new(-6.0, 0.0, 1.1),
        ] {
            let was = lands(&plain, at);
            let is = lands(&clipped, at);

            assert!(
                (was.x - is.x).abs() < 1e-4 && (was.y - is.y).abs() < 1e-4,
                "{} was at {:.4},{:.4} across the picture and is now at \
                 {:.4},{:.4}",
                at,
                was.x,
                was.y,
                is.x,
                is.y
            );
            assert!(
                is.z > 0.0 && is.z < 1.0,
                "{} is in front of the glass and landed at depth {:.4}, so it \
                 is clipped",
                at,
                is.z
            );
        }
    }

    #[test]
    fn shearing_the_near_plane_does_not_bring_the_far_one_closer() {
        // **The far plane moves, and this is what it must not do.** An
        // oblique frustum replaces the depth row, so the distance that lands
        // at 1 is no longer `far`. The published method is clear about that
        // and this spec was not, until the test that claimed the far plane
        // stayed put failed. What would actually hurt is it coming *nearer*,
        // because then a reflection is cut short in the middle of the room.
        let plain = at_the_glass();
        let clipped = plain.clipped_at(GLASS_ON, GLASS_FACES);

        let away = plain.aim();

        for metres in [4.0f32, 10.0, 30.0, 60.0] {
            let at = plain.position + away * metres;
            let depth = lands(&clipped, at).z;

            assert!(
                depth < 1.0,
                "{} metres down the room landed at depth {:.4}, so the far \
                 plane is nearer than that and the reflection is cut short",
                metres,
                depth
            );
            assert!(
                depth > 0.0,
                "{} metres down the room landed at depth {:.4}, so it reads \
                 as behind the glass, which it is not",
                metres,
                depth
            );
        }
    }

    /// Spec 0093. **Everything on the kept side is drawn, not a sliver at
    /// the plane.**
    ///
    /// The five tests above all pass against a shear that keeps almost
    /// nothing: they sample a handful of points, and the one that walks away
    /// from the glass walks straight down the view axis, dead centre, where
    /// the shear does least. xanadu's mirrors came back holding one
    /// figure standing near the glass and nothing else, and every one of
    /// these was green.
    ///
    /// So this sweeps a grid: several depths beyond the plane, and across
    /// the picture at each of them, because a frustum is a volume and the
    /// faults live off the axis.
    #[test]
    fn everything_beyond_the_glass_is_drawn_and_not_a_sliver() {
        let camera = at_the_glass().clipped_at(GLASS_ON, GLASS_FACES);
        let plain = at_the_glass();

        let away = plain.aim();
        // the two directions across the picture, from the camera's own frame
        let right = away.cross(Vec3::Y).normalize();
        let up = right.cross(away).normalize();

        let mut drawn = 0;
        let mut lost = Vec::new();

        // **Beyond the glass, which is two metres out.** The first version
        // of this started at one metre, which is between the eye and the
        // plane and so is meant to be clipped: nine failures that were the
        // test being wrong rather than the shear.
        for metres in [2.5f32, 4.0, 8.0, 20.0, 45.0] {
            // a width that stays inside the frustum at that distance: the
            // field of view is 60 degrees, so half of it is well under the
            // distance itself
            let spread = metres * 0.3;

            for across in [-1.0f32, 0.0, 1.0] {
                for over in [-1.0f32, 0.0, 1.0] {
                    let at = plain.position
                        + away * metres
                        + right * (across * spread)
                        + up * (over * spread);

                    let clip = camera.view_projection() * at.extend(1.0);
                    if clip.w <= 0.0 {
                        lost.push((metres, across, over, -1.0));
                        continue;
                    }
                    let depth = clip.z / clip.w;

                    if (0.0..=1.0).contains(&depth) {
                        drawn += 1;
                    } else {
                        lost.push((metres, across, over, depth));
                    }
                }
            }
        }

        assert!(
            lost.is_empty(),
            "{} of {} points on the kept side fell outside the depth range, \
             so the reflection is a sliver at the glass rather than the room \
             beyond it. The first few: {:?}",
            lost.len(),
            drawn + lost.len(),
            &lost[..lost.len().min(6)]
        );
    }
}
