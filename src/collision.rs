//! Shapes that can touch, and the one piece of movement the engine provides.
//!
//! See `specs/0014-collision.md`. Pure maths on the CPU: no GPU, no rigid
//! bodies, no solver. A game decides what a collision means.

use glam::{Quat, Vec3};

/// How far a slide stops short of a surface, so it does not end up inside it
/// and stick there.
const SKIN: f32 = 1e-3;

/// A box aligned to the world axes.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    /// Takes the corners in any order.
    pub fn new(a: Vec3, b: Vec3) -> Self {
        Self {
            min: a.min(b),
            max: a.max(b),
        }
    }

    pub fn from_center_size(center: Vec3, size: Vec3) -> Self {
        let half = size.abs() * 0.5;
        Self {
            min: center - half,
            max: center + half,
        }
    }

    /// An empty box that grows to fit whatever is added to it.
    pub fn empty() -> Self {
        Self {
            min: Vec3::splat(f32::INFINITY),
            max: Vec3::splat(f32::NEG_INFINITY),
        }
    }

    pub fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    pub fn size(&self) -> Vec3 {
        (self.max - self.min).max(Vec3::ZERO)
    }

    pub fn contains_point(&self, point: Vec3) -> bool {
        point.cmpge(self.min).all() && point.cmple(self.max).all()
    }

    /// Touching exactly counts as overlapping, so a ball resting on the floor
    /// is in contact with it.
    pub fn intersects(&self, other: &Aabb) -> bool {
        self.min.cmple(other.max).all() && self.max.cmpge(other.min).all()
    }

    /// The point of this box nearest to `point`, which is the point itself when
    /// it is inside.
    pub fn closest_point(&self, point: Vec3) -> Vec3 {
        point.clamp(self.min, self.max)
    }

    pub fn expanded(&self, amount: Vec3) -> Self {
        Self {
            min: self.min - amount,
            max: self.max + amount,
        }
    }

    pub fn union_point(&self, point: Vec3) -> Self {
        Self {
            min: self.min.min(point),
            max: self.max.max(point),
        }
    }

    pub fn union(&self, other: &Aabb) -> Self {
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Sphere {
    pub center: Vec3,
    pub radius: f32,
}

impl Sphere {
    pub fn new(center: Vec3, radius: f32) -> Self {
        Self {
            center,
            radius: radius.max(0.0),
        }
    }

    pub fn contains_point(&self, point: Vec3) -> bool {
        (point - self.center).length_squared() <= self.radius * self.radius
    }

    pub fn intersects(&self, other: &Sphere) -> bool {
        let reach = self.radius + other.radius;
        (other.center - self.center).length_squared() <= reach * reach
    }

    /// True when the box's nearest point is within reach, which covers a face,
    /// an edge and a corner alike.
    pub fn intersects_aabb(&self, box_: &Aabb) -> bool {
        let closest = box_.closest_point(self.center);
        (closest - self.center).length_squared() <= self.radius * self.radius
    }
}

/// Where something was hit, how far along, and which way the surface faces.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Hit {
    pub distance: f32,
    pub point: Vec3,
    pub normal: Vec3,
}

#[derive(Debug, Copy, Clone)]
pub struct Ray {
    pub origin: Vec3,
    /// Always a unit vector.
    pub direction: Vec3,
}

impl Ray {
    pub fn new(origin: Vec3, direction: Vec3) -> Self {
        Self {
            origin,
            direction: direction.normalize_or_zero(),
        }
    }

    pub fn at(&self, distance: f32) -> Vec3 {
        self.origin + self.direction * distance
    }

    /// The slab method: clip the ray against each pair of parallel faces and
    /// see whether anything is left.
    pub fn hit_aabb(&self, box_: &Aabb) -> Option<Hit> {
        let mut near = 0.0f32;
        let mut far = f32::INFINITY;
        let mut axis = 0;

        for i in 0..3 {
            let direction = self.direction[i];
            let origin = self.origin[i];

            if direction.abs() < f32::EPSILON {
                // parallel to this pair of faces, so it has to start between them
                if origin < box_.min[i] || origin > box_.max[i] {
                    return None;
                }
                continue;
            }

            let mut t1 = (box_.min[i] - origin) / direction;
            let mut t2 = (box_.max[i] - origin) / direction;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }

            if t1 > near {
                near = t1;
                axis = i;
            }
            far = far.min(t2);

            if near > far {
                return None;
            }
        }

        let mut normal = Vec3::ZERO;
        normal[axis] = if self.direction[axis] < 0.0 {
            1.0
        } else {
            -1.0
        };

        Some(Hit {
            distance: near,
            point: self.at(near),
            normal,
        })
    }

    pub fn hit_sphere(&self, sphere: &Sphere) -> Option<Hit> {
        let to_center = self.origin - sphere.center;
        let b = to_center.dot(self.direction);
        let c = to_center.length_squared() - sphere.radius * sphere.radius;

        // starting outside and pointing away
        if c > 0.0 && b > 0.0 {
            return None;
        }

        let discriminant = b * b - c;
        if discriminant < 0.0 {
            return None;
        }

        let distance = (-b - discriminant.sqrt()).max(0.0);
        let point = self.at(distance);

        Some(Hit {
            distance,
            point,
            normal: (point - sphere.center).normalize_or_zero(),
        })
    }
}

/// Moves a sphere along `movement` and reports the first box it touches.
///
/// A sphere sweeping past a box meets a shape with flat faces, rounded edges
/// and rounded corners: the box grown by the radius, with its corners filed
/// off. Growing the box and casting a ray at it gets the faces right and the
/// corners wrong, and the difference is not academic. A ball rolling level with
/// the top of a platform toward the next one is nowhere near touching it, but a
/// square corner says otherwise and stops it dead at the seam.
pub fn sweep_sphere(sphere: &Sphere, movement: Vec3, box_: &Aabb) -> Option<Hit> {
    let travel = movement.length();
    if travel < f32::EPSILON {
        return None;
    }

    let grown = box_.expanded(Vec3::splat(sphere.radius));

    // Already in contact, which is what resting on a floor is, and what
    // sitting at its edge is. The sphere can be clear of the box while its
    // center is inside the grown one. A ray from in there reports a hit at no
    // distance, on whichever axis the slab test looked at first. That blocks
    // rolling along a floor as surely as falling through it. Decide by
    // direction instead: into the surface is blocked, away from it or along it
    // is free.
    // Whether that is true is decided against the box itself, not the grown
    // one. A center inside the grown box only means the sphere is near, and
    // near is not touching: beside a step 0.05 high, a walking sphere sits 0.40
    // under the grown top and well inside the grown side, so the nearest face
    // of the grown box is its top. That reads as resting on the step, sideways
    // counts as along the surface, and the sphere walks through it. The lower
    // the step the more certainly it happens, so the one riser too small to be
    // in the way was the one nothing could climb.
    let touching = sphere
        .center
        .distance_squared(box_.closest_point(sphere.center))
        <= (sphere.radius + SKIN * 2.0) * (sphere.radius + SKIN * 2.0);

    if touching && grown.contains_point(sphere.center) {
        // Which way out is the way out of the box, not the way out of the grown
        // one. Those agree against a face and disagree against every edge, and
        // the grown box's answer is the one that was wrong: beside a step 0.05
        // high a walking sphere is a quarter of a unit inside the grown side
        // and a twentieth under the grown top, so the nearest grown face is the
        // top. It answered "you are standing on this", sideways counted as
        // along the surface, and the sphere walked through the step.
        //
        // From the box's own closest point the same sphere gets a normal
        // leaning up and back, which blocks it and lifts it, which is what the
        // top edge of a step is.
        let closest = box_.closest_point(sphere.center);
        let offset = sphere.center - closest;
        let away = if offset.length_squared() > 1e-12 {
            offset.normalize()
        } else {
            // dead centre inside it, where there is no direction out
            nearest_face(&grown, sphere.center)
        };

        // **Nothing you are standing on top of is in your way.** With your
        // feet at or above its top there is no part of you beside it to
        // block, so the only answers it has are the ground you are already
        // on and, at its edge, a normal leaning up and aside that reads as
        // a surface to be turned along. A body on the seam between two
        // slabs of one floor gets that from the slab it is leaving, and a
        // stride a tenth of a degree into it comes round to the same
        // contact four times and the frame ends where it began: from the
        // inside, a line across the floor you cannot walk over except
        // square on. The arcade's imaginarium has one, where its floor is
        // cut round the stair, and the camera stood on it for the last
        // hundred seconds of a take.
        //
        // Upward and along only. Falling, this is the ground, and the sweep
        // down is how you land on it.
        if movement.y >= 0.0 && sphere.center.y - sphere.radius >= box_.max.y - SKIN {
            return None;
        }

        return if movement.dot(away) >= 0.0 {
            None
        } else {
            Some(Hit {
                distance: 0.0,
                point: closest,
                normal: away,
            })
        };
    }

    let ray = Ray::new(sphere.center, movement);

    // From inside the grown box the slab test has nothing to report: there is
    // no entry, the sphere is already past it. That is what the shortcut above
    // was covering for, and covering for it by answering "resting on the
    // nearest grown face" is what let a sphere walk through a low step. A
    // sphere in there is in one of the rounded off corners of the grown box, so
    // what it is heading for is worked out from where it stands rather than
    // from where it came in.
    let inside = grown.contains_point(sphere.center);
    let entry = match ray.hit_aabb(&grown) {
        Some(entry) => entry,
        None if inside => Hit {
            distance: 0.0,
            point: sphere.center,
            normal: Vec3::ZERO,
        },
        None => return None,
    };
    if entry.distance > travel {
        return None;
    }

    // Which faces of the grown box that point sits beyond says what the sphere
    // is about to meet: one axis a flat face, two a rounded edge, three a
    // rounded corner.
    let point = ray.at(entry.distance);
    let mut beyond = [false; 3];
    let mut count = 0;
    for axis in 0..3 {
        if point[axis] < box_.min[axis] || point[axis] > box_.max[axis] {
            beyond[axis] = true;
            count += 1;
        }
    }

    if count <= 1 {
        return Some(Hit {
            distance: entry.distance,
            point,
            normal: entry.normal,
        });
    }

    // The corner or edge the sphere is heading for, as a point or a segment.
    let mut corner = Vec3::ZERO;
    for axis in 0..3 {
        corner[axis] = if point[axis] < box_.min[axis] {
            box_.min[axis]
        } else if point[axis] > box_.max[axis] {
            box_.max[axis]
        } else {
            point[axis]
        };
    }

    let distance = if count == 3 {
        // a corner: the rounded part is a sphere sitting on it
        ray.hit_sphere(&Sphere::new(corner, sphere.radius))
            .map(|hit| hit.distance)
    } else {
        // an edge: the rounded part is a cylinder lying along it
        let free = (0..3)
            .find(|axis| !beyond[*axis])
            .expect("two axes are beyond");
        sweep_against_edge(&ray, corner, free, box_, sphere.radius)
    }?;

    if distance > travel {
        return None;
    }

    let center = ray.at(distance);
    let normal = (center - box_.closest_point(center)).normalize_or_zero();

    Some(Hit {
        distance,
        point: box_.closest_point(center),
        normal: if normal.length_squared() < 0.5 {
            entry.normal
        } else {
            normal
        },
    })
}

/// How far along `ray` a sphere of `radius` first touches the box edge running
/// along `free` through `corner`.
fn sweep_against_edge(
    ray: &Ray,
    corner: Vec3,
    free: usize,
    box_: &Aabb,
    radius: f32,
) -> Option<f32> {
    // flatten out the axis the edge runs along: what is left is a circle
    let others: Vec<usize> = (0..3).filter(|axis| *axis != free).collect();
    let (a, b) = (others[0], others[1]);

    let ox = ray.origin[a] - corner[a];
    let oy = ray.origin[b] - corner[b];
    let dx = ray.direction[a];
    let dy = ray.direction[b];

    let quadratic_a = dx * dx + dy * dy;
    if quadratic_a < f32::EPSILON {
        // travelling straight along the edge, so it never closes in on it
        return None;
    }

    let half_b = ox * dx + oy * dy;
    let c = ox * ox + oy * oy - radius * radius;
    let discriminant = half_b * half_b - quadratic_a * c;
    if discriminant < 0.0 {
        return None;
    }

    let distance = (-half_b - discriminant.sqrt()) / quadratic_a;
    if distance < 0.0 {
        return None;
    }

    // it only counts if it lands on the edge itself rather than past its ends,
    // where a corner takes over
    let along = ray.origin[free] + ray.direction[free] * distance;
    if along < box_.min[free] || along > box_.max[free] {
        return ray
            .hit_sphere(&Sphere::new(nearest_end(corner, free, box_, along), radius))
            .map(|hit| hit.distance);
    }

    Some(distance)
}

fn nearest_end(corner: Vec3, free: usize, box_: &Aabb, along: f32) -> Vec3 {
    let mut end = corner;
    end[free] = if along < box_.min[free] {
        box_.min[free]
    } else {
        box_.max[free]
    };
    end
}

/// Which way out of a box a point is nearest to, as an outward normal.
///
/// This is the contact normal for a sphere already touching a box, taken from
/// the box grown by its radius. Taking it from the nearest point on the box
/// itself looks reasonable and is wrong. A ball resting level with the top of
/// a box reads as pressed into its side, so rolling from one platform to
/// another at the same height blocks at the seam.
fn nearest_face(box_: &Aabb, point: Vec3) -> Vec3 {
    let to_min = point - box_.min;
    let to_max = box_.max - point;

    let mut normal = Vec3::Y;
    let mut nearest = f32::INFINITY;

    for axis in 0..3 {
        if to_min[axis] < nearest {
            nearest = to_min[axis];
            normal = Vec3::ZERO;
            normal[axis] = -1.0;
        }
        if to_max[axis] < nearest {
            nearest = to_max[axis];
            normal = Vec3::ZERO;
            normal[axis] = 1.0;
        }
    }

    normal
}

/// Moves a sphere by `velocity` for `dt`, sliding along whatever it hits rather
/// than stopping dead, and returns where it ends up.
///
/// It gives up after four surfaces, so a corner settles instead of ringing
/// between two walls forever.
/// How far a ray travels before it meets a box that can be turned, or
/// `None` if it never does. Spec 0035, and xanadu's spec 0136.
///
/// **Because asking what is under your feet is not a sweep.** A body
/// finding the ground asks a question about one line, not about a moving
/// sphere, and on a square box that is `max.y` and nothing else. On a
/// turned one the world vertical enters the top face somewhere that
/// depends on the turn, so it wants a ray.
///
/// The same frame trick as the sweep beside it: into the box's own frame,
/// where it is a slab test, and the distance that comes back is a distance
/// either way because turning does not stretch anything.
///
/// A ray starting inside answers nought, which is the honest answer to
/// "how far to the surface" and is what a body standing in the floor
/// should hear.
pub fn ray_turned(origin: Vec3, direction: Vec3, box_: &Obb) -> Option<f32> {
    let into = box_.turn.inverse();
    let from = into * (origin - box_.at);
    let along = into * direction;

    let mut near = f32::NEG_INFINITY;
    let mut far = f32::INFINITY;

    for n in 0..3 {
        let half = box_.half[n];

        if along[n].abs() < 1e-6 {
            // parallel to this pair of faces, so it is in or out for the
            // whole of the ray
            if from[n].abs() > half {
                return None;
            }

            continue;
        }

        let one = (-half - from[n]) / along[n];
        let other = (half - from[n]) / along[n];
        let (lower, upper) = if one < other {
            (one, other)
        } else {
            (other, one)
        };

        near = near.max(lower);
        far = far.min(upper);

        if near > far {
            return None;
        }
    }

    (far >= 0.0).then(|| near.max(0.0))
}

/// The same sweep against a box that can be turned. Spec 0035, and
/// xanadu's spec 0136, which is what asked for it.
///
/// **In the box's own frame rather than in a second test.** `sweep_sphere`
/// above is a slab test and three quarters of its length is the reasoning
/// about resting contact, which is the part that was hard and the part that
/// a turned box needs exactly as much. So nothing here decides anything:
/// the sphere and its movement go into the box's frame, where the box is
/// axis aligned and is that function's own problem, and the normal that
/// comes back is turned into the world again.
///
/// A box with no turn in it costs one quaternion multiply of identity and
/// gives the same answer, which is what lets a world of walls go through
/// here without being split into turned and unturned first.
pub fn sweep_sphere_turned(sphere: &Sphere, movement: Vec3, box_: &Obb) -> Option<Hit> {
    // **A box with no turn in it takes the old path exactly.** Going
    // through the frame and back is two quaternion multiplies by identity,
    // which is not the identity on floats: the answer moves in the last
    // bits, and xanadu's step is a threshold, so a hair of difference
    // moves which frame a body climbs on and a centimetre of its walk.
    // Every room in every game on this engine is square today, so that is
    // the whole world paying a perturbation for a feature none of it uses.
    if box_.turn == Quat::IDENTITY {
        return sweep_sphere(
            sphere,
            movement,
            &Aabb::new(box_.at - box_.half, box_.at + box_.half),
        );
    }

    let into = box_.turn.inverse();
    let here = Sphere::new(into * (sphere.center - box_.at), sphere.radius);
    let along = into * movement;
    let square = Aabb::new(-box_.half, box_.half);

    sweep_sphere(&here, along, &square).map(|hit| Hit {
        distance: hit.distance,
        point: box_.at + box_.turn * hit.point,
        normal: box_.turn * hit.normal,
    })
}

pub fn move_and_slide(sphere: Sphere, velocity: Vec3, dt: f32, colliders: &[Aabb]) -> Vec3 {
    slide(sphere, velocity, dt, |moving, remaining| {
        colliders
            .iter()
            .filter_map(|box_| sweep_sphere(moving, remaining, box_))
            .min_by(|a, b| a.distance.total_cmp(&b.distance))
    })
}

/// The same against boxes that can be turned, which is what a building
/// standing on curved ground is made of. xanadu's spec 0136.
///
/// **Its own name rather than a parameter on the one above.** Sixteen games
/// call that one with a list of `Aabb`s and a world with no turn in it
/// should not have to say so at every call site, which is the argument
/// `Scene::push_bumped` makes next door for the same shape of choice.
pub fn move_and_slide_turned(sphere: Sphere, velocity: Vec3, dt: f32, colliders: &[Obb]) -> Vec3 {
    slide(sphere, velocity, dt, |moving, remaining| {
        colliders
            .iter()
            .filter_map(|box_| sweep_sphere_turned(moving, remaining, box_))
            .min_by(|a, b| a.distance.total_cmp(&b.distance))
    })
}

/// The sliding itself, which both of the above are.
///
/// **One loop and not two.** Everything hard about moving against a surface
/// is in here: stopping short by a skin, separating a body that started in
/// contact, and the three ways of unsticking it that were tried and
/// rejected. A second copy of that for turned boxes would be two accounts
/// of one thing, which is the fault this project has written down under a
/// dozen names, and the first build of the turned slide was exactly that
/// and had already dropped the separation step.
///
/// What differs between the two is which boxes are swept, so that is what
/// is handed in.
fn slide(
    sphere: Sphere,
    velocity: Vec3,
    dt: f32,
    nearest: impl Fn(&Sphere, Vec3) -> Option<Hit>,
) -> Vec3 {
    let mut position = sphere.center;
    let mut remaining = velocity * dt;

    for _ in 0..4 {
        if remaining.length_squared() < f32::EPSILON {
            break;
        }

        let moving = Sphere::new(position, sphere.radius);
        let hit = nearest(&moving, remaining);

        let hit = match hit {
            Some(hit) => hit,
            None => {
                position += remaining;
                break;
            }
        };

        // stop just short of the surface, then carry the rest of the movement
        // along it rather than into it
        let travelled = (hit.distance - SKIN).max(0.0);
        let direction = remaining.normalize_or_zero();
        position += direction * travelled;

        // **And off the surface by a skin when you were already on it.**
        // A sweep that starts in contact answers at no distance at all, so
        // the loop takes the movement along the face and comes round to the
        // same contact, four times, and the frame ends where it began. From
        // the inside that is walking into a wall at an angle and sticking to
        // it. It wants the body separated before it is slid, which is what
        // every later sweep is measuring from.
        //
        // Found at the foot of the arcade's way up: a body coming in at
        // twenty degrees settled against the bottom step and stood there for
        // ever. Spec 0042 of that game had written the same fault up as a
        // threshold that stops you dead on one heading and lets you through
        // on either side of it.
        let left = remaining.length() - travelled;
        let along = direction - hit.normal * direction.dot(hit.normal);

        // **And off the surface by a skin when you were already on it and
        // have somewhere to go along it.** A sweep that starts in contact
        // answers at no distance at all, so nothing is travelled and the
        // movement is only turned along the face; come round to the same
        // contact four times and the call ends where it began. From the
        // inside that is walking into a wall at an angle and sticking to it
        // rather than sliding down it. Separating first is what lets the
        // next sweep measure a distance to travel.
        //
        // Only where there is something left to slide, so a body pressed
        // straight into a surface stays where it is. Without that it is
        // every falling body as well: resting on a floor, the sweep down
        // answers at no distance, and the skin becomes a millimetre of
        // hover that the ground has to take back every frame.
        //
        // **Off walls only, and not off anything you could be standing on.**
        // Which face a sweep calls nearest is a compromise already, per
        // `nearest_face`: a body level with the top of a box reads as
        // pressed into its side so that it can roll from one platform onto
        // the next. Three ways of unsticking it were tried against that and
        // each broke something else. Off the normal whatever it is, and a
        // body stood against a riser gets a skin of lift a frame and
        // ratchets over one it had no ration to climb. Off the horizontal
        // part only, and it will not roll onto the next platform, because
        // the seam is that platform's side. Along the face, and it walks a
        // millimetre a frame into whatever it is pressed against.
        //
        // What is left is the case this is for: a face that is a wall, where
        // there is nothing to stand on and nothing to roll onto, and being
        // held against it is never what was wanted.
        //
        // Found at the foot of the arcade's way up, where a body coming in
        // at twenty degrees settled against the bottom step and stood there
        // for ever. Spec 0042 of that game had written the same fault up
        // once already, as a threshold that stops you dead on one heading
        // and lets you through on either side of it. What proves it is that
        // game's `nobody_sticks_at_the_foot_of_the_way_up`, which walks
        // seven hundred ways at the flight: eight of them stand still
        // without this and none with it.
        if travelled <= 0.0 && along.length_squared() > 1e-8 && hit.normal.y.abs() < 0.5 {
            position += hit.normal * SKIN;
        }

        remaining = along * left;
    }

    position
}

/// A box that can be turned, which an `Aabb` cannot. Spec 0035.
///
/// The static world is made of `Aabb`s, read as these with no rotation, so a
/// block against a wall and a block against a block are the same test.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Obb {
    pub at: Vec3,
    pub turn: Quat,
    /// Half the width, height and depth, in the box's own frame.
    pub half: Vec3,
}

impl Obb {
    pub fn new(at: Vec3, turn: Quat, half: Vec3) -> Self {
        Self { at, turn, half }
    }

    pub fn from_aabb(wall: &Aabb) -> Self {
        Self {
            at: wall.center(),
            turn: Quat::IDENTITY,
            half: wall.size() * 0.5,
        }
    }

    /// Which way one of its own three axes points, in the world.
    pub fn axis(&self, n: usize) -> Vec3 {
        self.turn
            * match n {
                0 => Vec3::X,
                1 => Vec3::Y,
                _ => Vec3::Z,
            }
    }

    /// Whether a point is inside it. Spec 0035, and xanadu's spec 0136.
    ///
    /// **The real test and not the bounds.** `Aabb::contains_point` next
    /// door is four comparisons; this is the same four asked in the box's
    /// own frame, which is the only place a turned box is square. Asked of
    /// the bounds instead it says yes in the corners a turned box does not
    /// reach, which for a leaning trunk is most of them.
    pub fn contains_point(&self, point: Vec3) -> bool {
        let here = self.turn.inverse() * (point - self.at);

        (0..3).all(|n| here[n].abs() <= self.half[n])
    }

    /// The smallest upright box that holds it. Spec 0035, and the arcade's
    /// own curved ground is what asked for it.
    ///
    /// **For filtering and never for deciding.** A turned box's upright
    /// bounds are bigger than the box, so what this answers is "could this
    /// possibly be in the way", which is the right question for thinning a
    /// list before the real test runs and the wrong one for standing on.
    /// xanadu's walk asks it to find which of a room's boxes are tall
    /// enough to stop you, then sweeps the ones that are.
    ///
    /// An unturned box gives itself back.
    pub fn bounds(&self) -> Aabb {
        let reach = Vec3::new(
            self.reach_along(Vec3::X),
            self.reach_along(Vec3::Y),
            self.reach_along(Vec3::Z),
        );

        Aabb::new(self.at - reach, self.at + reach)
    }

    /// How far it reaches from its middle along a direction, which is the
    /// shadow it casts on that line.
    fn reach_along(&self, way: Vec3) -> f32 {
        (0..3)
            .map(|n| (self.half[n] * self.axis(n).dot(way)).abs())
            .sum()
    }

    /// The corner furthest along a direction.
    fn furthest(&self, way: Vec3) -> Vec3 {
        (0..3).fold(self.at, |at, n| {
            at + self.axis(n) * self.half[n] * self.axis(n).dot(way).signum()
        })
    }
}

/// Where two shapes meet, and how far in. Spec 0035.
#[derive(Debug, Clone)]
pub struct Meeting {
    /// Points from the first towards the second, so pushing the second along it
    /// takes them apart.
    pub normal: Vec3,
    pub depth: f32,
    /// Up to four places they touch. A face resting on a face gives four, a
    /// face on an edge two, and an edge crossing an edge one. A single point
    /// cannot hold a box level: resolved at one corner it see-saws onto the
    /// next.
    pub points: Vec<Touch>,
}

/// One place two shapes touch, and which parts of them made it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Touch {
    pub at: Vec3,
    /// What made this point, so the same one can be recognised next frame: a
    /// corner of the incident face, or the crossing of one of its edges with
    /// one of the reference face's sides. Spec 0036 carries a contact's
    /// accumulated impulse over on this, and matching by position instead would
    /// drift.
    pub named: u32,
}

impl Touch {
    fn new(at: Vec3, named: u32) -> Self {
        Self { at, named }
    }
}

/// Only take a cross-product axis over a face axis when it is clearly better.
/// Two boxes lying square on each other have nine cross axes that tie with the
/// face. A tie broken the wrong way gives one contact point where four were
/// wanted, and the box rocks.
const PREFER_A_FACE: f32 = 1.01;

/// Whether two boxes overlap, and where, by separating axes. Spec 0035.
///
/// Fifteen of them: three faces of each, and the nine cross products of their
/// edge directions. The cross ones are what catch an edge landing on an edge,
/// and leaving them out is what lets a box sink corner first into another one.
pub fn obbs_meet(one: &Obb, other: &Obb) -> Option<Meeting> {
    let between = other.at - one.at;

    let mut least = f32::INFINITY;
    let mut normal = Vec3::ZERO;
    let mut which = usize::MAX;

    for n in 0..15 {
        let axis = if n < 3 {
            one.axis(n)
        } else if n < 6 {
            other.axis(n - 3)
        } else {
            one.axis((n - 6) / 3).cross(other.axis((n - 6) % 3))
        };

        // two boxes square on each other have parallel edges, and the cross of
        // two parallel directions is nothing rather than an axis
        if axis.length_squared() < 1e-8 {
            continue;
        }

        let way = axis.normalize();
        let overlap = one.reach_along(way) + other.reach_along(way) - between.dot(way).abs();
        if overlap <= 0.0 {
            return None;
        }

        let judged = if n < 6 {
            overlap
        } else {
            overlap * PREFER_A_FACE
        };
        if judged < least {
            least = judged;
            which = n;
            normal = if between.dot(way) < 0.0 { -way } else { way };
        }
    }

    if which == usize::MAX {
        return None;
    }

    let depth = one.reach_along(normal) + other.reach_along(normal) - between.dot(normal).abs();

    let points = if which < 3 {
        face_points(one, other, normal)
    } else if which < 6 {
        face_points(other, one, -normal)
    } else {
        edge_point(one, other, normal, (which - 6) / 3, (which - 6) % 3)
    };

    Some(Meeting {
        normal,
        depth,
        points,
    })
}

/// The one place two crossing edges touch: the nearest points of the two edges
/// that are furthest along the normal.
fn edge_point(one: &Obb, other: &Obb, normal: Vec3, i: usize, j: usize) -> Vec<Touch> {
    let here = one.furthest(normal) - one.axis(i) * one.half[i] * one.axis(i).dot(normal).signum();
    let there = other.furthest(-normal)
        - other.axis(j) * other.half[j] * other.axis(j).dot(-normal).signum();

    let (u, v) = (one.axis(i), other.axis(j));
    let w = here - there;
    let (b, d, e) = (u.dot(v), u.dot(w), v.dot(w));
    let denominator = 1.0 - b * b;

    // which two edges crossed is the whole of its name
    let named = 0x0100_0000 | (i as u32) << 4 | j as u32;

    if denominator.abs() < 1e-6 {
        return vec![Touch::new((here + there) * 0.5, named)];
    }

    let s = (b * e - d) / denominator;
    let t = (e - b * d) / denominator;
    let on_one = here + u * s.clamp(-one.half[i], one.half[i]);
    let on_other = there + v * t.clamp(-other.half[j], other.half[j]);

    vec![Touch::new((on_one + on_other) * 0.5, named)]
}

/// The patch where a face of `reference` is met by whatever of `incident` is
/// nearest it, found by clipping one against the sides of the other.
///
/// `normal` points from the reference towards the incident.
fn face_points(reference: &Obb, incident: &Obb, normal: Vec3) -> Vec<Touch> {
    let out = (0..3)
        .max_by(|a, b| {
            reference
                .axis(*a)
                .dot(normal)
                .abs()
                .total_cmp(&reference.axis(*b).dot(normal).abs())
        })
        .unwrap_or(0);
    let facing = reference.axis(out) * reference.axis(out).dot(normal).signum();
    let plane = reference.at + facing * reference.half[out];

    // the face of the incident box that looks back at it most squarely
    let into = (0..3)
        .min_by(|a, b| {
            incident
                .axis(*a)
                .dot(normal)
                .abs()
                .total_cmp(&incident.axis(*b).dot(normal).abs())
                .reverse()
        })
        .unwrap_or(0);
    let back = -incident.axis(into) * incident.axis(into).dot(normal).signum();
    let (p, q) = ((into + 1) % 3, (into + 2) % 3);

    let middle = incident.at + back * incident.half[into];
    let (across, along) = (
        incident.axis(p) * incident.half[p],
        incident.axis(q) * incident.half[q],
    );
    // the four corners of the incident face, each named by which corner it is,
    // which face it came off, and which way that face was pointing
    let stamp = (into as u32) << 8 | ((incident.axis(into).dot(normal) < 0.0) as u32) << 12;
    let mut polygon = vec![
        Touch::new(middle - across - along, stamp),
        Touch::new(middle + across - along, stamp | 1),
        Touch::new(middle + across + along, stamp | 2),
        Touch::new(middle - across + along, stamp | 3),
    ];

    // clipped against the four sides of the reference face, which is what keeps
    // a face hanging over an edge from reporting contact out in mid air
    for n in 0..3 {
        if n == out {
            continue;
        }

        for (s, side) in [1.0f32, -1.0].iter().enumerate() {
            let edge = reference.axis(n) * *side;
            let plane = (n as u32) << 17 | (s as u32) << 16;

            polygon = clipped(
                &polygon,
                edge,
                reference.at.dot(edge) + reference.half[n],
                plane,
            );
            if polygon.is_empty() {
                return Vec::new();
            }
        }
    }

    // and then only the ones actually at or under the face
    let mut touching: Vec<Touch> = polygon
        .into_iter()
        .filter(|point| (point.at - plane).dot(facing) <= 0.0)
        .collect();

    // four is as many as a rectangle meeting a rectangle can need, and clipping
    // can leave more when corners land on edges
    while touching.len() > 4 {
        let (drop, _) = touching
            .iter()
            .enumerate()
            .map(|(n, point)| (n, (point.at - plane).dot(facing)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap();
        touching.remove(drop);
    }

    touching
}

/// Sutherland and Hodgman, for one plane: keeps what is on the inside of
/// `point · way <= limit`, and puts a new corner where an edge crosses out.
fn clipped(polygon: &[Touch], way: Vec3, limit: f32, plane: u32) -> Vec<Touch> {
    let mut kept = Vec::with_capacity(polygon.len() + 1);

    for n in 0..polygon.len() {
        let (here, next) = (polygon[n], polygon[(n + 1) % polygon.len()]);
        let (near, far) = (here.at.dot(way) - limit, next.at.dot(way) - limit);

        if near <= 0.0 {
            kept.push(here);
        }

        if (near > 0.0) != (far > 0.0) && (near - far).abs() > 1e-9 {
            // a corner the clip made, named by the edge it came from and the
            // side it crossed, so it is the same corner again next frame
            kept.push(Touch::new(
                here.at + (next.at - here.at) * (near / (near - far)),
                0x0200_0000 | plane | here.named & 0xffff,
            ));
        }
    }

    kept
}

/// Where a sphere meets a box. Spec 0035.
///
/// The nearest point of the box to the middle of the sphere, which is the box's
/// own clamp done in the box's own frame. One contact point, because a sphere
/// has only ever touched anything at one.
pub fn sphere_meets_obb(ball: &Sphere, boxy: &Obb) -> Option<Meeting> {
    let into_box = boxy.turn.inverse();
    let middle = into_box * (ball.center - boxy.at);
    let near = middle.clamp(-boxy.half, boxy.half);
    let out = middle - near;
    let apart = out.length();

    if apart >= ball.radius {
        return None;
    }

    // the middle inside the box: push it out of whichever face is closest,
    // since there is no direction from a point to itself
    let (way, depth) = if apart < 1e-6 {
        let room = boxy.half - middle.abs();
        let n = (0..3)
            .min_by(|a, b| room[*a].total_cmp(&room[*b]))
            .unwrap_or(0);
        let mut way = Vec3::ZERO;
        way[n] = middle[n].signum();

        (way, room[n] + ball.radius)
    } else {
        (out / apart, ball.radius - apart)
    };

    Some(Meeting {
        // from the box towards the sphere, then turned the way the contact
        // convention wants: from the first named towards the second
        normal: -(boxy.turn * way),
        depth,
        points: vec![Touch::new(boxy.at + boxy.turn * near, 0)],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec3;

    fn cube(at: Vec3) -> Obb {
        Obb::new(at, Quat::IDENTITY, Vec3::ONE)
    }

    #[test]
    fn two_boxes_apart_do_not_meet() {
        assert!(obbs_meet(&cube(Vec3::ZERO), &cube(vec3(0.0, 2.1, 0.0))).is_none());
        assert!(obbs_meet(&cube(Vec3::ZERO), &cube(vec3(5.0, 0.0, 0.0))).is_none());
    }

    #[test]
    fn a_face_resting_on_a_face_gives_four_points() {
        let met = obbs_meet(&cube(Vec3::ZERO), &cube(vec3(0.0, 1.9, 0.0))).expect("they overlap");

        assert!((met.normal - Vec3::Y).length() < 1e-5, "{}", met.normal);
        assert!((met.depth - 0.1).abs() < 1e-5, "{}", met.depth);
        assert_eq!(met.points.len(), 4, "{:?}", met.points);

        // all four on the shared face, which is y = 1 give or take the overlap
        for point in &met.points {
            assert!(point.at.y > 0.8 && point.at.y < 1.0, "{}", point.at);
            assert!(point.at.x.abs() <= 1.0 + 1e-5 && point.at.z.abs() <= 1.0 + 1e-5);
        }
    }

    #[test]
    fn a_face_hanging_over_an_edge_only_touches_where_it_is_held() {
        // shifted so half of it is out past the edge of the one below
        let met = obbs_meet(&cube(Vec3::ZERO), &cube(vec3(1.0, 1.9, 0.0))).expect("they overlap");

        assert_eq!(met.points.len(), 4, "{:?}", met.points);
        for point in &met.points {
            assert!(
                point.at.x <= 1.0 + 1e-5,
                "contact out in mid air at {}",
                point.at
            );
        }
    }

    #[test]
    fn fewer_points_for_an_edge_or_a_corner() {
        // turned a half turn about z so it comes down on one of its long edges
        let on_edge = Obb::new(
            vec3(0.0, 2.3, 0.0),
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_4),
            Vec3::ONE,
        );
        let met = obbs_meet(&cube(Vec3::ZERO), &on_edge).expect("they overlap");
        assert!(
            met.points.len() <= 2,
            "an edge gave {} points: {:?}",
            met.points.len(),
            met.points
        );

        // turned about two axes so it comes down on a corner
        let on_corner = Obb::new(
            vec3(0.0, 2.5, 0.0),
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_4)
                * Quat::from_rotation_x(std::f32::consts::FRAC_PI_4),
            Vec3::ONE,
        );
        let met = obbs_meet(&cube(Vec3::ZERO), &on_corner).expect("they overlap");
        assert!(
            met.points.len() <= 2,
            "a corner gave {} points: {:?}",
            met.points.len(),
            met.points
        );
    }

    #[test]
    fn an_edge_crossing_an_edge_is_found() {
        // one long bar along x, another along z, crossed and overlapping a
        // little. Nothing separates them on any face axis, so only a cross
        // product can find it.
        let along_x = Obb::new(Vec3::ZERO, Quat::IDENTITY, vec3(4.0, 0.5, 0.5));
        let along_z = Obb::new(
            vec3(0.0, 0.9, 0.0),
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            vec3(4.0, 0.5, 0.5),
        );

        let met = obbs_meet(&along_x, &along_z).expect("they overlap");
        assert!((met.normal - Vec3::Y).length() < 1e-4, "{}", met.normal);
        assert!((met.depth - 0.1).abs() < 1e-4, "{}", met.depth);
    }

    /// Spec 0035: a point is inside a turned box when it is inside the
    /// box, not when it is inside the bounds.
    ///
    /// **The corners are the whole of it.** A cube turned 45 degrees
    /// reaches root two along x, so its bounds hold a corner that the cube
    /// itself is nowhere near. A test that asked the bounds would say the
    /// body is standing on a tree it is a metre clear of.
    #[test]
    fn a_point_is_in_a_turned_box_only_where_the_box_is() {
        let half = 1.0f32;
        let turned = Obb::new(
            Vec3::ZERO,
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_4),
            Vec3::splat(half),
        );

        assert!(
            turned.contains_point(Vec3::ZERO),
            "its own middle is outside it"
        );

        // the bounds reach root two along x and the cube does not
        let corner = vec3(half * 1.3, 0.0, half * 1.3);

        assert!(
            turned.bounds().contains_point(corner),
            "the bounds do not hold {:?}, so this proves nothing",
            corner
        );
        assert!(
            !turned.contains_point(corner),
            "{:?} is in the bounds and not in the box, and the box said yes",
            corner
        );

        // and an unturned box answers what an Aabb answers
        let square = Aabb::from_center_size(vec3(1.0, -2.0, 3.0), vec3(2.0, 1.0, 4.0));
        let read = Obb::from_aabb(&square);

        for point in [
            vec3(1.0, -2.0, 3.0),
            vec3(1.9, -2.0, 3.0),
            vec3(2.5, -2.0, 3.0),
            vec3(1.0, -1.4, 3.0),
        ] {
            assert_eq!(
                read.contains_point(point),
                square.contains_point(point),
                "an unturned box and the Aabb it came from disagree about {:?}",
                point
            );
        }
    }

    /// Spec 0035: the upright bounds of a turned box hold it and nothing
    /// much more.
    ///
    /// **Both halves.** Too small and a filter built on it drops boxes
    /// that were in the way, which is a body walking through a wall. Too
    /// large and it stops being a filter. An unturned box has to give
    /// itself back exactly, since that is the case every room in the
    /// building is today.
    #[test]
    fn the_upright_bounds_of_a_turned_box_hold_it() {
        let square = Aabb::from_center_size(vec3(1.0, 2.0, -3.0), vec3(2.0, 4.0, 6.0));
        let back = Obb::from_aabb(&square).bounds();

        assert!(
            back.min.distance(square.min) < 1e-5 && back.max.distance(square.max) < 1e-5,
            "an unturned box came back as {:?} rather than itself",
            back
        );

        // a cube turned 45 degrees about y reaches sqrt(2) along x and z
        // and is unchanged in height
        let half = 1.0f32;
        let turned = Obb::new(
            Vec3::ZERO,
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_4),
            Vec3::splat(half),
        );
        let held = turned.bounds();
        let root_two = half * std::f32::consts::SQRT_2;

        assert!(
            (held.max.x - root_two).abs() < 1e-4 && (held.max.z - root_two).abs() < 1e-4,
            "a cube turned 45 degrees reaches {:?}, not root two",
            held.max
        );
        assert!(
            (held.max.y - half).abs() < 1e-5,
            "turning about y changed the height to {:.4}",
            held.max.y
        );

        // and whatever the turn, every corner of the box is inside them
        for turn in [
            Quat::from_rotation_x(0.6),
            Quat::from_euler(glam::EulerRot::XYZ, 0.3, -0.8, 1.2),
        ] {
            let box_ = Obb::new(vec3(2.0, -1.0, 0.5), turn, vec3(1.5, 0.5, 3.0));
            let held = box_.bounds();

            for corner in 0..8 {
                let mut at = box_.at;

                for n in 0..3 {
                    let way = if corner & (1 << n) == 0 { -1.0 } else { 1.0 };

                    at += box_.axis(n) * box_.half[n] * way;
                }

                assert!(
                    at.cmpge(held.min - 1e-4).all() && at.cmple(held.max + 1e-4).all(),
                    "a corner at {:?} is outside the bounds {:?}",
                    at,
                    held
                );
            }
        }
    }

    /// Spec 0035 and xanadu's 0136: a ray finds a turned box where the
    /// box is.
    ///
    /// **Why a ray and not the sweep beside it.** A body finding the
    /// ground asks about one line, not about a moving sphere. On a square
    /// box that question is `max.y`; on a turned one the world vertical
    /// enters the top face somewhere the turn decides.
    ///
    /// Held by invariance for the same reason the sweep is: turning the
    /// box and the ray together must not move the distance, and nothing
    /// short of a correct frame does that. The misses and the ray that
    /// starts inside are the two edges a slab test gets wrong on its own.
    #[test]
    fn a_ray_finds_a_turned_box_where_the_box_is() {
        let box_ = Obb::new(vec3(0.0, -1.0, 0.0), Quat::IDENTITY, vec3(4.0, 1.0, 4.0));
        let from = vec3(0.3, 5.0, -0.7);
        let down = Vec3::NEG_Y;

        let straight = ray_turned(from, down, &box_).expect("the ray missed a box under it");

        assert!(
            (straight - 5.0).abs() < 1e-4,
            "the top of the box is at nought and the ray fell {:.4} from 5.0",
            straight
        );

        for turn in [
            Quat::from_rotation_y(0.9),
            Quat::from_rotation_x(0.35),
            Quat::from_euler(glam::EulerRot::XYZ, 0.2, 0.6, -0.4),
        ] {
            let elsewhere = Obb::new(turn * box_.at, turn * box_.turn, box_.half);
            let also = ray_turned(turn * from, turn * down, &elsewhere)
                .expect("the ray missed the box it had just turned with");

            assert!(
                (also - straight).abs() < 1e-3,
                "turned by {:?} the ray travels {:.4} against {:.4} standing \
                 still",
                turn,
                also,
                straight
            );
        }

        // and the two edges
        assert!(
            ray_turned(vec3(40.0, 5.0, 0.0), down, &box_).is_none(),
            "a ray well to the side of the box still found it"
        );
        assert!(
            ray_turned(from, Vec3::Y, &box_).is_none(),
            "a ray pointing away from the box found it behind itself"
        );

        let inside = ray_turned(vec3(0.0, -1.0, 0.0), down, &box_);

        assert_eq!(
            inside,
            Some(0.0),
            "a ray starting in the middle of the box answered {:?}",
            inside
        );
    }

    /// Spec 0035 and xanadu's 0136: turning the whole world turns the
    /// answer and changes nothing else.
    ///
    /// **Invariance and not a hand picked stop.** The first build of this
    /// put a body at a wall and checked that it stopped, which two wrong
    /// implementations both passed: a frame conversion left uninverted and
    /// a normal never turned back into the world. Stopping is not the
    /// claim. The claim is that a scene, a body and a movement all turned
    /// together give the turned answer, and nothing short of a correct
    /// frame does that.
    ///
    /// The scene has a floor and a wall in it so the slide along a surface
    /// is exercised and not only the stop, since the normal is what the
    /// slide is taken from and an unturned normal slides the wrong way.
    #[test]
    fn turning_the_world_turns_the_answer_and_nothing_else() {
        let radius = 0.4;
        let dt = 1.0;
        let from = vec3(-3.0, 1.0, 0.3);
        let push = vec3(5.0, -2.0, 1.0);

        let scene = [
            Aabb::from_center_size(vec3(0.0, -1.0, 0.0), vec3(20.0, 2.0, 20.0)),
            Aabb::from_center_size(vec3(2.0, 1.0, 0.0), vec3(1.0, 4.0, 8.0)),
        ];

        let plain = move_and_slide(Sphere::new(from, radius), push, dt, &scene);

        // the unturned world has to give what it always gave, or every game
        // on this engine moves the day anything switches over
        let unturned: Vec<Obb> = scene.iter().map(Obb::from_aabb).collect();
        let same = move_and_slide_turned(Sphere::new(from, radius), push, dt, &unturned);

        // **To the last bit, and not to a tolerance.** This was 1e-5 when
        // it went in, which is a tolerance that looks harmless and is not:
        // xanadu's step is a threshold, so a difference in the last bits
        // moves which frame a body climbs on and a centimetre of where it
        // ends up, and one of that game's tour tests caught it where this
        // one let it through. What makes it exact is the identity turn
        // taking the old path whole, so this is also the guard on that.
        assert_eq!(
            same, plain,
            "an unturned world gives {:?} the old way and {:?} the new",
            plain, same
        );

        // and it has to be a real slide rather than a body that went
        // nowhere, or everything below holds trivially
        assert!(
            plain.distance(from) > 1.0 && plain.distance(from + push * dt) > 0.1,
            "the body went from {:?} to {:?}, which is not a slide against \
             anything",
            from,
            plain
        );

        for turn in [
            Quat::from_rotation_y(0.7),
            Quat::from_rotation_x(0.4),
            Quat::from_rotation_z(-1.1),
            Quat::from_euler(glam::EulerRot::XYZ, 0.3, -0.9, 0.5),
        ] {
            let elsewhere: Vec<Obb> = scene
                .iter()
                .map(|box_| {
                    let upright = Obb::from_aabb(box_);

                    Obb::new(turn * upright.at, turn * upright.turn, upright.half)
                })
                .collect();

            let there = move_and_slide_turned(
                Sphere::new(turn * from, radius),
                turn * push,
                dt,
                &elsewhere,
            );
            let back = turn.inverse() * there;

            assert!(
                back.distance(plain) < 1e-3,
                "the world turned by {:?} gives {:?} brought back, against \
                 {:?} standing still, which is {:.5} apart",
                turn,
                back,
                plain,
                back.distance(plain)
            );

            // **And the point it reports, which the slide above never
            // reads.** Nothing in `slide` touches `Hit::point`, so an
            // untransformed one survives every check above and waits for
            // the next caller. It has to be on the box it hit, in the
            // world.
            let wall = elsewhere[1];
            let hit = sweep_sphere_turned(&Sphere::new(turn * from, radius), turn * push, &wall);

            if let Some(hit) = hit {
                // on the box grown by the body's radius, which is where
                // the middle of the sphere stands when it touches: the
                // sweep is against the grown box, per `sweep_sphere`
                let local = wall.turn.inverse() * (hit.point - wall.at);
                let furthest = (0..3)
                    .map(|n| (local[n] / (wall.half[n] + radius)).abs())
                    .fold(0.0f32, f32::max);

                assert!(
                    (furthest - 1.0).abs() < 1e-2,
                    "the hit point {:?} sits {:.4} of the way out of the box \
                     it hit, so it is not on it",
                    hit.point,
                    furthest
                );
            }
        }
    }

    #[test]
    fn a_turned_box_is_separated_where_a_square_one_would_not_be() {
        // a cube turned 45 degrees about y reaches sqrt(2) along x, not 1, and
        // a test that forgot its axes would say these two overlap
        let turned = Obb::new(
            vec3(2.2, 0.0, 0.0),
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_4),
            Vec3::ONE,
        );

        assert!(
            obbs_meet(&cube(Vec3::ZERO), &turned).is_some(),
            "1 + 1.414 > 2.2"
        );
        assert!(obbs_meet(&cube(Vec3::ZERO), &cube(vec3(2.2, 0.0, 0.0))).is_none());
    }

    #[test]
    fn a_wall_is_a_box_with_no_turn() {
        let wall = Aabb::from_center_size(vec3(0.0, -1.0, 0.0), vec3(20.0, 2.0, 20.0));
        let read = Obb::from_aabb(&wall);

        assert_eq!(read.at, vec3(0.0, -1.0, 0.0));
        assert_eq!(read.half, vec3(10.0, 1.0, 10.0));
        assert_eq!(read.turn, Quat::IDENTITY);
    }

    #[test]
    fn a_sphere_meets_a_box_on_its_nearest_point() {
        let ball = Sphere::new(vec3(0.0, 1.4, 0.0), 0.5);
        let met = sphere_meets_obb(&ball, &cube(Vec3::ZERO)).expect("they overlap");

        // from the box towards the sphere is up, and the convention here is
        // from the first named towards the second, so it points down
        assert!((met.normal + Vec3::Y).length() < 1e-5, "{}", met.normal);
        assert!((met.depth - 0.1).abs() < 1e-5, "{}", met.depth);
        assert_eq!(met.points.len(), 1);
        assert!((met.points[0].at - vec3(0.0, 1.0, 0.0)).length() < 1e-5);

        assert!(
            sphere_meets_obb(&Sphere::new(vec3(0.0, 1.6, 0.0), 0.5), &cube(Vec3::ZERO)).is_none()
        );
    }

    #[test]
    fn a_sphere_inside_a_box_comes_out_the_near_side() {
        // middle of the sphere inside the box, closer to +x than anything else
        let ball = Sphere::new(vec3(0.8, 0.0, 0.0), 0.5);
        let met = sphere_meets_obb(&ball, &cube(Vec3::ZERO)).expect("it is inside");

        assert!((met.normal + Vec3::X).length() < 1e-5, "{}", met.normal);
        assert!(met.depth > 0.0);
    }

    fn unit_box() -> Aabb {
        Aabb::from_center_size(Vec3::ZERO, Vec3::splat(2.0))
    }

    #[test]
    fn boxes_overlap_or_miss() {
        let box_ = unit_box();

        assert!(box_.intersects(&Aabb::from_center_size(vec3(1.5, 0.0, 0.0), Vec3::ONE)));
        assert!(!box_.intersects(&Aabb::from_center_size(vec3(3.0, 0.0, 0.0), Vec3::ONE)));
        // touching exactly counts, so a ball resting on a floor is in contact
        assert!(box_.intersects(&Aabb::from_center_size(
            vec3(2.0, 0.0, 0.0),
            Vec3::splat(2.0)
        )));
    }

    #[test]
    fn spheres_overlap_or_miss() {
        let sphere = Sphere::new(Vec3::ZERO, 1.0);

        assert!(sphere.intersects(&Sphere::new(vec3(1.5, 0.0, 0.0), 1.0)));
        assert!(!sphere.intersects(&Sphere::new(vec3(2.5, 0.0, 0.0), 1.0)));
        assert!(sphere.intersects(&Sphere::new(vec3(2.0, 0.0, 0.0), 1.0)));
    }

    #[test]
    fn a_sphere_meets_a_box() {
        let box_ = unit_box();

        // through a face
        assert!(Sphere::new(vec3(1.5, 0.0, 0.0), 0.6).intersects_aabb(&box_));
        assert!(!Sphere::new(vec3(1.5, 0.0, 0.0), 0.4).intersects_aabb(&box_));

        // at an edge, where the nearest point is on two faces at once
        assert!(Sphere::new(vec3(1.3, 1.3, 0.0), 0.5).intersects_aabb(&box_));
        assert!(!Sphere::new(vec3(1.6, 1.6, 0.0), 0.5).intersects_aabb(&box_));

        // at a corner, the hardest case for a naive test
        assert!(Sphere::new(vec3(1.2, 1.2, 1.2), 0.5).intersects_aabb(&box_));
        assert!(!Sphere::new(vec3(1.5, 1.5, 1.5), 0.5).intersects_aabb(&box_));
    }

    #[test]
    fn points_are_inside_or_outside() {
        let box_ = unit_box();
        assert!(box_.contains_point(Vec3::ZERO));
        assert!(box_.contains_point(vec3(1.0, 1.0, 1.0)));
        assert!(!box_.contains_point(vec3(1.1, 0.0, 0.0)));

        let sphere = Sphere::new(Vec3::ZERO, 1.0);
        assert!(sphere.contains_point(vec3(0.5, 0.5, 0.0)));
        assert!(!sphere.contains_point(vec3(0.9, 0.9, 0.0)));
    }

    #[test]
    fn a_ray_hits_a_box() {
        let hit = Ray::new(vec3(-5.0, 0.0, 0.0), Vec3::X)
            .hit_aabb(&unit_box())
            .expect("the ray points straight at it");

        assert!(
            (hit.distance - 4.0).abs() < 1e-5,
            "distance {}",
            hit.distance
        );
        assert!((hit.point - vec3(-1.0, 0.0, 0.0)).length() < 1e-5);
        // the face it struck looks back along the ray
        assert!((hit.normal - vec3(-1.0, 0.0, 0.0)).length() < 1e-5);
    }

    #[test]
    fn a_ray_pointing_away_misses() {
        let ray = Ray::new(vec3(-5.0, 0.0, 0.0), -Vec3::X);

        assert!(ray.hit_aabb(&unit_box()).is_none());
        assert!(ray.hit_sphere(&Sphere::new(Vec3::ZERO, 1.0)).is_none());
    }

    #[test]
    fn a_ray_hits_a_sphere() {
        let hit = Ray::new(vec3(0.0, 0.0, 5.0), -Vec3::Z)
            .hit_sphere(&Sphere::new(Vec3::ZERO, 2.0))
            .expect("the ray points straight at it");

        // the near surface, not the far one
        assert!(
            (hit.distance - 3.0).abs() < 1e-5,
            "distance {}",
            hit.distance
        );
        assert!((hit.normal - Vec3::Z).length() < 1e-5);
    }

    #[test]
    fn a_swept_sphere_does_not_tunnel() {
        let wall = Aabb::from_center_size(vec3(5.0, 0.0, 0.0), vec3(0.2, 10.0, 10.0));
        let ball = Sphere::new(Vec3::ZERO, 0.5);

        // a step that would jump clean past a thin wall
        let hit = sweep_sphere(&ball, vec3(20.0, 0.0, 0.0), &wall)
            .expect("the sweep catches what a snapshot would miss");

        assert!(hit.distance < 5.0, "stopped at {}", hit.distance);
        // and a test of where it ended up would have seen nothing
        assert!(!Sphere::new(vec3(20.0, 0.0, 0.0), 0.5).intersects_aabb(&wall));
    }

    #[test]
    fn resting_on_a_floor_rolls_but_does_not_sink() {
        let floor = Aabb::from_center_size(vec3(0.0, -0.5, 0.0), vec3(20.0, 1.0, 20.0));
        // exactly touching, which is where a ball at rest ends up
        let ball = Sphere::new(vec3(0.0, 0.5, 0.0), 0.5);

        // along the floor is free
        assert!(sweep_sphere(&ball, vec3(1.0, 0.0, 0.0), &floor).is_none());
        // up and away is free
        assert!(sweep_sphere(&ball, vec3(0.0, 1.0, 0.0), &floor).is_none());
        // down into it is not
        let hit = sweep_sphere(&ball, vec3(0.0, -1.0, 0.0), &floor)
            .expect("gravity should still be stopped by the floor");
        assert_eq!(hit.distance, 0.0);
        assert!((hit.normal - Vec3::Y).length() < 1e-5, "{:?}", hit.normal);

        // and rolling along it keeps its whole step
        let end = move_and_slide(ball, vec3(4.0, 0.0, 0.0), 1.0, &[floor]);
        assert!((end.x - 4.0).abs() < 1e-3, "rolled to {:?}", end);
    }

    /// Spec 0051: collision is still done in world coordinates, and this is
    /// what that costs at the far end of the biggest world built on this
    /// engine.
    ///
    /// 0051 moved the drawing to the eye and left collision where it was,
    /// saying a game that wants to walk thirty kilometres from its origin has
    /// to say so to a future spec. The arcade walks thirty-three, down the
    /// line of its true scale solar system, so this is the measurement rather
    /// than the warning.
    ///
    /// The same second of walking, sixty frames of it with gravity on, at the
    /// origin and at Neptune's 33,477 metres. The large coordinate is the one
    /// being walked along, which is the hard way round and the arcade's own:
    /// every frame adds a step to a number that has already spent its digits.
    ///
    /// It costs almost nothing. A second goes 4.219 metres out there against
    /// 4.200 here, which is half a per cent, and a body rests at the same
    /// height to five places. The reason is in the last assertion: a frame's
    /// walk is 0.070 metres and f32 counts in 0.004 out there, so a step is
    /// seventeen times the grain and never rounds away.
    ///
    /// Seventeen is not a lot of headroom, which is why that is the assertion
    /// to watch rather than the other two. A thousand times further out the
    /// grain passes the step and a second of walking goes nought metres: not
    /// jittery, not slow, stopped. Walking is what breaks first, and it breaks
    /// all at once.
    #[test]
    fn a_floor_thirty_three_kilometres_out_is_still_a_floor() {
        // where spec 0018 of the arcade stands Neptune
        const FAR: f32 = 33_477.0;
        const PACE: f32 = 4.2;
        const FRAMES: u32 = 60;

        let walked = |out: f32| {
            let floor = Aabb::from_center_size(vec3(0.0, -0.5, out), vec3(40.0, 1.0, 400.0));
            // exactly touching, which is where a body at rest ends up
            let mut at = vec3(0.0, 0.5, out);
            let mut least = f32::MAX;

            for _ in 0..FRAMES {
                let was = at;
                let step = 1.0 / FRAMES as f32;

                at = move_and_slide(Sphere::new(at, 0.5), Vec3::NEG_Y * 9.8, step, &[floor]);
                at = move_and_slide(Sphere::new(at, 0.5), Vec3::Z * PACE, step, &[floor]);
                least = least.min((at.z - was.z).abs());
            }

            (at, least)
        };

        let (near, _) = walked(0.0);
        let (far, least) = walked(FAR);

        // it neither sinks into the floor nor hovers over it
        assert!(
            (far.y - near.y).abs() < 1e-3,
            "a body rests at {:.5} out there and at {:.5} here",
            far.y,
            near.y
        );
        // and a second of walking covers what a second of walking covers
        assert!(
            ((far.z - FAR) - near.z).abs() < 0.05,
            "a second went {:.3} m out there and {:.3} m here",
            far.z - FAR,
            near.z
        );

        // which it does because a frame's step is nowhere near the smallest
        // number f32 can tell apart out there. That is the one to watch: it is
        // what a world bigger than this would spend, and when a frame's walk
        // stops being several times this, walking is what breaks first.
        let grain = FAR * f32::EPSILON;
        assert!(
            least > grain * 8.0,
            "the smallest frame moved {:.5} m and f32 counts in {:.5} m out there, \
             which is only {:.1} times over",
            least,
            grain,
            least / grain
        );
    }

    #[test]
    fn a_ball_rolls_off_the_end_of_a_floor() {
        // the floor runs to x = 10, and the ball is just past its edge: clear of
        // the box, but still inside the box grown by its radius
        let floor = Aabb::from_center_size(vec3(0.0, -0.5, 0.0), vec3(20.0, 1.0, 20.0));
        let ball = Sphere::new(vec3(10.14, 0.5, 0.0), 0.5);

        assert!(!ball.intersects_aabb(&floor), "the ball is past the edge");

        // carrying on outward is free, not blocked by the floor behind it
        assert!(sweep_sphere(&ball, vec3(1.0, 0.0, 0.0), &floor).is_none());
        let end = move_and_slide(ball, vec3(4.0, 0.0, 0.0), 1.0, &[floor]);
        assert!(end.x > 13.0, "it stopped at the edge: {:?}", end);
    }

    /// A low step is something you meet, not something you are standing on.
    ///
    /// The shortcut for "already in contact" decided that from the center being
    /// inside the box grown by the radius, and took the nearest face of the
    /// grown box as the surface under you. Beside a step 0.05 high a walking
    /// sphere sits 0.40 under the grown top and well inside the grown side, so
    /// the nearest grown face is the top: it read as resting on the step,
    /// sideways read as along the surface, and the sphere walked through it.
    ///
    /// The lower the step the more certain it was, which is the wrong way
    /// round: the one riser too small to be in anybody's way was the one riser
    /// nothing could get over.
    #[test]
    fn a_low_step_is_not_a_floor_you_are_standing_on() {
        for riser in [0.05f32, 0.1, 0.2, 0.3] {
            let step = Aabb::from_center_size(
                vec3(8.0, riser * 0.5 - 1.0, 0.0),
                vec3(12.0, 2.0 + riser, 40.0),
            );
            let floor = Aabb::from_center_size(vec3(0.0, -1.0, 0.0), vec3(40.0, 2.0, 40.0));

            // walked at it one small step at a time, the way a frame does
            let radius = 0.45;
            let mut at = vec3(0.0, radius, 0.0);
            for _ in 0..240 {
                at = move_and_slide(
                    Sphere::new(at, radius),
                    Vec3::X * 4.2,
                    1.0 / 60.0,
                    &[floor, step],
                );
            }

            // over it or stopped at it, but never through it. Through is what
            // it did: the feet stayed at nought the whole way across, which is
            // a quarter of a unit inside a step 0.05 high.
            let feet = at.y - radius;
            if at.x > 2.0 {
                assert!(
                    feet > riser - 1e-2,
                    "a sphere is inside a step {} high: x {}, feet {}",
                    riser,
                    at.x,
                    feet
                );
            }
        }
    }

    #[test]
    fn a_ball_rolls_from_one_platform_onto_the_next() {
        // two platforms whose tops are level, meeting at z = 0
        let first = Aabb::from_center_size(vec3(0.0, -0.5, 4.0), vec3(10.0, 1.0, 10.0));
        let second = Aabb::from_center_size(vec3(0.0, -0.5, -6.0), vec3(5.0, 1.0, 12.0));
        let ball = Sphere::new(vec3(0.0, 0.5, 0.5), 0.5);

        // rolling toward the seam is not rolling into a wall. Stated as what
        // the sweep must not do rather than as nothing at all: a ball level
        // with the next platform's top does graze its edge, and a graze whose
        // normal points up is a floor, not a wall. Asked for no hit of any kind
        // this read as a test about the seam and was a test about which branch
        // the sweep happened to take.
        let way = vec3(0.0, 0.0, -2.0);
        if let Some(hit) = sweep_sphere(&ball, way, &second) {
            assert!(
                hit.normal.dot(way.normalize()) > -0.1,
                "the seam stopped it, with a normal of {:?}",
                hit.normal
            );
        }

        let end = move_and_slide(ball, vec3(0.0, 0.0, -6.0), 1.0, &[first, second]);
        assert!(end.z < -4.0, "it stopped at the seam: {:?}", end);
    }

    #[test]
    fn a_ball_level_with_a_platform_top_is_not_blocked_by_its_side() {
        // the exact case the marble game hit: rolling along one platform toward
        // another whose top is at the same height. The ball's center is 0.57
        // from the platform, well clear of its 0.4 radius, so nothing should
        // stop it, though a square cornered sweep says otherwise.
        let next = Aabb::from_center_size(vec3(0.0, -0.5, -6.0), vec3(5.0, 1.0, 12.0));
        let ball = Sphere::new(vec3(0.0, 0.4, 0.6), 0.4);

        assert!(
            sweep_sphere(&ball, vec3(0.0, 0.0, -0.5), &next).is_none(),
            "stopped short of a platform it is level with"
        );

        let end = move_and_slide(ball, vec3(0.0, 0.0, -6.0), 1.0, &[next]);
        assert!(end.z < -4.0, "it stopped at the seam: {:?}", end);
    }

    #[test]
    fn a_ball_still_lands_on_a_platform_from_above() {
        let platform = Aabb::from_center_size(vec3(0.0, -0.5, 0.0), vec3(10.0, 1.0, 10.0));
        let ball = Sphere::new(vec3(0.0, 4.0, 0.0), 0.4);

        let hit = sweep_sphere(&ball, vec3(0.0, -8.0, 0.0), &platform)
            .expect("falling onto a platform still stops");

        assert!(
            (hit.distance - 3.6).abs() < 1e-3,
            "distance {}",
            hit.distance
        );
        assert!((hit.normal - Vec3::Y).length() < 1e-3, "{:?}", hit.normal);
    }

    #[test]
    fn a_ball_is_still_stopped_by_a_wall_it_faces() {
        let wall = Aabb::from_center_size(vec3(3.0, 1.0, 0.0), vec3(1.0, 2.0, 10.0));
        let ball = Sphere::new(vec3(0.0, 0.5, 0.0), 0.4);

        let hit = sweep_sphere(&ball, vec3(6.0, 0.0, 0.0), &wall).expect("a wall stops it");

        // the wall's near face is at x 2.5, so contact is 0.4 short of it
        assert!(
            (hit.distance - 2.1).abs() < 1e-3,
            "distance {}",
            hit.distance
        );
        assert!(
            (hit.normal - vec3(-1.0, 0.0, 0.0)).length() < 1e-3,
            "{:?}",
            hit.normal
        );
    }

    #[test]
    fn a_corner_is_rounded_rather_than_square() {
        let box_ = Aabb::from_center_size(Vec3::ZERO, Vec3::splat(2.0));
        // heading at the corner diagonally from outside
        let ball = Sphere::new(vec3(3.0, 3.0, 0.0), 0.5);

        let hit = sweep_sphere(&ball, vec3(-4.0, -4.0, 0.0), &box_).expect("it meets the corner");

        // a square corner would stop it at the grown box, 0.5 further out than
        // the rounded one, which sits 0.5 from the corner along the diagonal
        let center = vec3(3.0, 3.0, 0.0) + vec3(-4.0, -4.0, 0.0).normalize() * hit.distance;
        let corner = vec3(1.0, 1.0, 0.0);
        assert!(
            ((center - corner).length() - 0.5).abs() < 1e-3,
            "contact was {} from the corner",
            (center - corner).length()
        );
    }

    #[test]
    fn move_and_slide_slides() {
        let wall = Aabb::from_center_size(vec3(2.0, 0.0, 0.0), vec3(1.0, 10.0, 10.0));
        let ball = Sphere::new(Vec3::ZERO, 0.5);

        // driven diagonally into a wall that blocks x but not z
        let end = move_and_slide(ball, vec3(4.0, 0.0, 4.0), 1.0, &[wall]);

        assert!(
            end.x < 1.1,
            "should be stopped by the wall, x was {}",
            end.x
        );
        assert!(end.z > 1.0, "should have slid along it, z was {}", end.z);
    }

    #[test]
    fn move_and_slide_settles_in_a_corner() {
        let walls = [
            Aabb::from_center_size(vec3(2.0, 0.0, 0.0), vec3(1.0, 10.0, 10.0)),
            Aabb::from_center_size(vec3(0.0, 0.0, 2.0), vec3(10.0, 10.0, 1.0)),
        ];
        let ball = Sphere::new(Vec3::ZERO, 0.5);

        let end = move_and_slide(ball, vec3(4.0, 0.0, 4.0), 1.0, &walls);

        // wedged, not shot through either wall and not flung away
        assert!(end.x < 1.1 && end.z < 1.1, "ended at {:?}", end);
        assert!(end.x > -0.1 && end.z > -0.1, "ended at {:?}", end);
        for wall in walls.iter() {
            assert!(
                !Sphere::new(end, 0.5).intersects_aabb(wall),
                "inside a wall at {:?}",
                end
            );
        }
    }

    #[test]
    fn move_and_slide_leaves_open_space_alone() {
        let far_away = Aabb::from_center_size(vec3(50.0, 0.0, 0.0), Vec3::ONE);
        let ball = Sphere::new(Vec3::ZERO, 0.5);

        let end = move_and_slide(ball, vec3(1.0, 2.0, 3.0), 0.5, &[far_away]);

        assert!(
            (end - vec3(0.5, 1.0, 1.5)).length() < 1e-5,
            "ended at {:?}",
            end
        );
    }

    /// A floor cut into two slabs is still a floor to walk on.
    ///
    /// **Along the seam, which is the heading that jammed.** Straight
    /// across it the sweep reads the slab ahead as ground and lets the
    /// ball by. Along it, with a hair of the movement into the slab
    /// behind, the contact answers at no distance on a normal that is
    /// almost straight up, the movement is turned along that normal, and
    /// four passes later the ball is where it started. A game's floor is
    /// slabs whenever there is a hole in it, so this is every such floor.
    ///
    /// Twenty-one lanes across the seam by seventeen headings along it.
    /// Without the rule in `sweep_sphere`, seventeen of the three hundred
    /// and fifty-seven stand still.
    #[test]
    fn a_ball_on_the_seam_of_two_slabs_still_moves() {
        let west = Aabb::new(vec3(-10.0, -1.0, -10.0), vec3(0.0, 0.0, 10.0));
        let east = Aabb::new(vec3(0.0, -1.0, -10.0), vec3(10.0, 0.0, 10.0));
        let radius = 0.45;
        let mut stuck = Vec::new();

        for lane in 0..=20 {
            let x = -0.1 + 0.2 * lane as f32 / 20.0;

            for off in -8..=8 {
                // nought is straight along the seam, and the sign is
                // which slab the step leans into
                let way = (off as f32 * 4.0f32).to_radians();
                let wish = vec3(-way.sin(), 0.0, -way.cos()) * 4.2;
                let from = vec3(x, radius, 0.0);
                let mut at = from;

                for _ in 0..60 {
                    at = move_and_slide(Sphere::new(at, radius), wish, 1.0 / 60.0, &[west, east]);
                }

                if at.distance(from) < 1.0 {
                    stuck.push((x, way.to_degrees(), at));
                }
            }
        }

        assert!(
            stuck.is_empty(),
            "{} of 357 ways along the seam stand still, first {:?}",
            stuck.len(),
            stuck.first()
        );
    }
}
