//! Drawing a frame and comparing it against one that was right. Spec 0062.
//!
//! **Because five hundred tests passed while the sun stopped casting
//! shadows.** Every other test in this engine checks arithmetic that can be
//! checked without a GPU, which is most of what the engine is and the wrong
//! shape for anything between an instance in a buffer and a lit pixel. That
//! has to be drawn and looked at.
//!
//! A failure writes what was drawn and the difference beside the reference
//! and says where they are, because the only useful thing to do with a
//! failed picture test is look at it. `BLESS=1 cargo test --test pictures`
//! writes what the renderer produced over the references, and a blessed
//! picture is looked at before it is committed, which is the rule this
//! project already has for its clips.

use blitzkit::camera::Camera;
use blitzkit::geometry::Geometry;
use blitzkit::lighting::PointLight;
use blitzkit::mesh::{MeshData, Transform};
use blitzkit::renderer::render_text::TextRenderer;
use blitzkit::renderer::scene::{Instance, MeshId, Scene, TextureId};
use blitzkit::renderer::{Picture, Renderer};
use glam::{vec3, vec4, Vec3};

/// A body for the water meshes these pictures draw, which have no
/// simulation behind them: spec 0160 asks a water mesh what its ripples
/// are doing, and a plane standing in for a pool is doing nothing.
fn still_water() -> blitzkit::water::Water {
    let mut water = blitzkit::water::Water::new(Vec3::ZERO, glam::vec2(1.0, 1.0), 1.0, 4);
    water.chop = 0.0;

    water
}

/// How big a picture is, which the engine says rather than this file,
/// because every game that takes one wants the same answer. See
/// `blitzkit::picture::SIZE`.
const WIDE: u32 = blitzkit::picture::SIZE.0;
const TALL: u32 = blitzkit::picture::SIZE.1;

/// How different is too different lives in the engine now, per the arcade's
/// spec 0027: a game cannot reach a test, and two tolerances would drift.
use blitzkit::picture::{CHANNEL, SHARE};

/// How many samples a pixel the references in `tests/pictures` were drawn
/// from.
///
/// **Not a setting. A record of what blessed them.** The renderer takes the
/// best count the device will give, so this number is the machine's and not
/// this engine's: eight here, four on a device that supports four without
/// `TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES`, one on a device that will not
/// multisample at all. Spec 0062 accepts that a reference is not a promise
/// about a stranger's GPU, and said for two years that these were drawn at
/// one sample, which they never were.
///
/// The test below is here so that a count which does not match says so in one
/// line, rather than twenty six pictures failing on edges with nothing saying
/// why. Spec 0096 is where this was settled, along with what a ray path would
/// owe these files.
const SAMPLES: u32 = 8;

/// What the tests draw, and the one place a scene is described.
struct Shot {
    name: &'static str,
    scene: fn(&mut Scene, &Meshes),
    camera: fn(&mut Camera),
}

struct Meshes {
    cube: MeshId,
    sphere: MeshId,
    floor: MeshId,
    /// The same plane again, handed over as water. Spec 0075.
    pool: MeshId,
}

fn shots() -> Vec<Shot> {
    vec![
        // the sun, the shadow map, and a cast shadow: the picture spec 0059
        // would have failed
        Shot {
            name: "a-lit-box-casts-its-shadow",
            scene: |scene, meshes| {
                // Low and across, so the shadow lies out on the floor where
                // the camera can see it. The engine's default sun is almost
                // overhead, and the first blessing of this picture had the
                // box standing on its own shadow with nothing to look at.
                scene.light.direction = vec3(-0.8, -0.9, 0.5).normalize();
                scene.push_colored(
                    meshes.floor,
                    &Transform::at(Vec3::ZERO).with_scale(vec3(20.0, 1.0, 20.0)),
                    vec4(0.6, 0.6, 0.62, 1.0),
                );
                scene.push_colored(
                    meshes.cube,
                    &Transform::at(vec3(0.0, 1.0, 0.0)).with_scale(Vec3::splat(2.0)),
                    vec4(0.8, 0.5, 0.3, 1.0),
                );
            },
            camera: |camera| {
                camera.position = vec3(4.2, 2.6, 5.4);
                camera.look_at(vec3(-0.4, 0.7, 0.0));
            },
        },
        // the specular highlight and the normal matrix spec 0060 rebuilt in
        // the vertex stage
        Shot {
            name: "a-sphere-has-a-highlight",
            scene: |scene, meshes| {
                scene.push_material(
                    meshes.sphere,
                    &Transform::at(vec3(0.0, 1.0, 0.0)).with_scale(Vec3::splat(2.0)),
                    vec4(0.9, 0.7, 0.2, 1.0),
                    96.0,
                );
            },
            camera: |camera| {
                camera.position = vec3(0.0, 2.0, 6.0);
                camera.look_at(vec3(0.0, 1.0, 0.0));
            },
        },
        // spec 0098: a surface that traces the scene rather than sampling a
        // picture of it. A row of boxes behind a glass ball, which is the one
        // thing the glass of spec 0092 cannot do: a render to texture shows
        // what a second camera could see, and this shows the row inverted.
        //
        // **Spec 0107 is what this shot shows now.** Every box here used to
        // be pushed twice, once to be drawn and once to be traced, the two
        // calls side by side with the same numbers in them. The second one
        // is gone and the picture is the same, which is the whole claim.
        Shot {
            name: "a-lens-bends-what-is-behind-it",
            scene: |scene, meshes| {
                // a row running away, so the cone the ball squeezes has
                // something different in it at every angle. A flat wall
                // behind a lens is a flat disc, which the arcade found by
                // trying it four times.
                for n in 0..9 {
                    let at = vec3(0.0, 0.5, -2.0 - n as f32 * 2.0);
                    let wide = vec3(0.6, 1.0 + n as f32 * 0.1, 0.6);
                    let tint = vec4(
                        0.25 + (n % 3) as f32 * 0.3,
                        0.35 + (n % 2) as f32 * 0.4,
                        0.75 - (n % 4) as f32 * 0.15,
                        1.0,
                    );

                    for side in [-1.0f32, 1.0] {
                        let stands = vec3(at.x + side * 1.6, at.y, at.z);

                        scene.push_material(
                            meshes.cube,
                            &Transform::at(stands).with_scale(wide),
                            tint,
                            96.0,
                        );
                    }
                }

                // a floor, so the picture is of a room rather than of a
                // ball in the dark, and so the ray that goes straight
                // through the middle of the glass meets something
                let floor = vec3(0.0, -0.01, -10.0);
                let floor_wide = vec3(14.0, 0.02, 30.0);

                scene.push_material(
                    meshes.cube,
                    &Transform::at(floor).with_scale(floor_wide),
                    vec4(0.55, 0.55, 0.6, 1.0),
                    4.0,
                );
                scene.lens(
                    meshes.sphere,
                    &Transform::at(vec3(0.0, 0.9, 1.0)).with_scale(Vec3::splat(0.9)),
                    vec4(1.0, 1.0, 1.0, 1.0),
                    1.5,
                );
            },
            camera: |camera| {
                camera.position = vec3(0.0, 1.1, 4.4);
                camera.look_at(vec3(0.0, 0.9, 1.0));
            },
        },
        // spec 0051's whole reason, which was tested by counting distinct
        // floats and is now a picture of a marble that either has a surface
        // or has seven steps
        Shot {
            name: "a-marble-at-the-far-wall",
            scene: |scene, meshes| {
                scene.push_material(
                    meshes.sphere,
                    &Transform::at(vec3(0.0, 0.0, 33_280.0)).with_scale(Vec3::splat(0.02)),
                    vec4(0.9, 0.7, 0.2, 1.0),
                    96.0,
                );
            },
            camera: |camera| {
                camera.position = vec3(0.0, 0.0, 33_280.0 - 0.08);
                camera.look_at(vec3(0.0, 0.0, 33_280.0));
                camera.near = 0.01;
                camera.far = 10.0;
            },
        },
        // a point light with a shadow, per spec 0022, which no arithmetic
        // test covers at all
        Shot {
            name: "a-lamp-throws-a-shadow",
            scene: |scene, meshes| {
                scene.light.intensity = 0.0;
                scene.light.ambient = Vec3::splat(0.02);
                scene.push_light(
                    PointLight::new(vec3(0.0, 4.0, 3.0), vec3(1.0, 0.95, 0.9), 3.0, 14.0).casting(),
                );
                scene.push_colored(
                    meshes.floor,
                    &Transform::at(Vec3::ZERO).with_scale(vec3(20.0, 1.0, 20.0)),
                    vec4(0.6, 0.6, 0.62, 1.0),
                );
                scene.push_colored(
                    meshes.cube,
                    &Transform::at(vec3(0.0, 1.0, 0.0)).with_scale(Vec3::splat(2.0)),
                    vec4(0.8, 0.5, 0.3, 1.0),
                );
            },
            camera: |camera| {
                camera.position = vec3(5.0, 4.0, 7.0);
                camera.look_at(vec3(0.0, 1.0, 0.0));
            },
        },
        // spec 0063: a run the game handed over once, far enough out that
        // an f32 world position would show its steps. What is drawn comes
        // out of the buffer it was written into, relative to the middle of
        // the run, with the eye off that middle rather than off each of
        // them.
        Shot {
            name: "a-kept-run-at-the-far-wall",
            scene: |scene, meshes| {
                let far = 33_280.0;
                let instances: Vec<Instance> = (0..4)
                    .map(|n| {
                        Instance::new(
                            &Transform::at(vec3(
                                (n as f32 - 1.5) * 0.09,
                                0.0,
                                far + (n % 2) as f32 * 0.05,
                            ))
                            .with_scale(Vec3::splat(0.05)),
                            vec4(0.85, 0.6, 0.25, 1.0),
                            64.0,
                        )
                    })
                    .collect();

                scene.keep(meshes.cube, TextureId::WHITE, instances);
            },
            camera: |camera| {
                camera.position = vec3(0.0, 0.07, 33_280.0 - 0.35);
                camera.look_at(vec3(0.0, 0.0, 33_280.0));
                camera.near = 0.01;
                camera.far = 10.0;
            },
        },
        // spec 0067: something with enough in its mesh pass that the pass
        // reads heavier than one box does
        Shot {
            name: "a-thousand-boxes",
            scene: |scene, meshes| {
                scene.light.direction = vec3(-0.8, -0.9, 0.5).normalize();
                scene.push_colored(
                    meshes.floor,
                    &Transform::at(Vec3::ZERO).with_scale(vec3(60.0, 1.0, 60.0)),
                    vec4(0.6, 0.6, 0.62, 1.0),
                );

                for n in 0..1000 {
                    let n = n as f32;

                    scene.push_colored(
                        meshes.cube,
                        &Transform::at(vec3((n * 0.7).sin() * 18.0, 0.5, (n * 0.31).cos() * 18.0)),
                        vec4(0.8, 0.5, 0.3, 1.0),
                    );
                }
            },
            camera: |camera| {
                camera.position = vec3(0.0, 9.0, 26.0);
                camera.look_at(vec3(0.0, 0.0, 0.0));
            },
        },
        // spec 0075: a pool over a pale floor, from low enough that the far
        // end of it is nearly edge on and the near end is not
        Shot {
            name: "a-pool-answers-the-angle",
            scene: |scene, meshes| {
                scene.push_colored(
                    meshes.floor,
                    &Transform::at(Vec3::ZERO).with_scale(vec3(40.0, 1.0, 40.0)),
                    vec4(0.72, 0.68, 0.6, 1.0),
                );
                // a tight highlight, the way water is pushed in the ripple
                // example: a broad one is a sheet of light over the whole
                // surface and hides the thing this picture is of
                scene.push_material(
                    meshes.pool,
                    &Transform::at(vec3(0.0, 1.4, 0.0)).with_scale(vec3(20.0, 1.0, 20.0)),
                    vec4(0.16, 0.45, 0.6, 0.12),
                    220.0,
                );
            },
            camera: |camera| {
                camera.position = vec3(0.0, 4.0, 14.0);
                camera.look_at(vec3(0.0, 1.4, 0.0));
            },
        },
        // the see-through pass and its ordering, per spec 0018
        Shot {
            name: "glass-over-a-wall",
            scene: |scene, meshes| {
                scene.push_colored(
                    meshes.cube,
                    &Transform::at(vec3(0.0, 1.0, -2.0)).with_scale(vec3(6.0, 3.0, 0.4)),
                    vec4(0.7, 0.35, 0.3, 1.0),
                );
                scene.push_colored(
                    meshes.cube,
                    &Transform::at(vec3(0.0, 1.0, 1.0)).with_scale(vec3(3.0, 2.0, 0.1)),
                    vec4(0.5, 0.8, 0.9, 0.45),
                );
            },
            camera: |camera| {
                camera.position = vec3(0.0, 2.0, 7.0);
                camera.look_at(vec3(0.0, 1.0, 0.0));
            },
        },
    ]
}

/// What a shot puts in front of the camera, in the shape spec 0076's
/// harness asks for: given the renderer, because the meshes have to be
/// uploaded to it, give back what to draw and where from.
fn standing(shot: &Shot) -> impl FnOnce(&mut Renderer) -> (Scene, Camera) + '_ {
    move |renderer| {
        let meshes = Meshes {
            cube: renderer.add_mesh(&MeshData::cube()),
            sphere: renderer.add_mesh(&MeshData::sphere(32, 24)),
            floor: renderer.add_mesh(&MeshData::plane()),
            pool: renderer.add_water_mesh(&MeshData::plane(), &still_water()),
        };
        let mut scene = Scene::new();
        let mut camera = Camera::new();

        (shot.scene)(&mut scene, &meshes);
        (shot.camera)(&mut camera);

        (scene, camera)
    }
}

/// Draws one shot, or nothing at all when this machine has no adapter.
///
/// **For the controls rather than for the comparisons.** A test that holds
/// a picture against a file goes through `looks_right` below and never
/// touches this; what wants the pixels themselves is the handful that
/// measure a band, draw the same scene twice, or break something on
/// purpose and ask how far it moved.
fn drawn(shot: &Shot) -> Option<Picture> {
    let mut renderer = pollster::block_on(Renderer::offscreen(WIDE, TALL))?;
    let (scene, camera) = standing(shot)(&mut renderer);

    renderer.set_camera(camera);

    Some(renderer.picture(&scene, &Geometry::new(), &TextRenderer::new()))
}

/// Where the references live, and where a failure writes what it saw.
fn beside(name: &str, what: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/pictures")
        .join(format!("{}{}.png", name, what))
}

/// How many pixels differ by more than a channel's worth, and a picture of
/// where.
fn apart(was: &image::RgbaImage, now: &Picture) -> (usize, image::RgbaImage) {
    let mut count = 0;
    let mut diff = image::RgbaImage::new(now.width, now.height);

    for y in 0..now.height {
        for x in 0..now.width {
            let at = ((y * now.width + x) * 4) as usize;
            let mine = &now.pixels[at..at + 4];
            let theirs = was.get_pixel(x, y).0;
            let off = (0..3)
                .map(|n| (mine[n] as i32 - theirs[n] as i32).abs())
                .max()
                .unwrap_or(0);

            if off > CHANNEL {
                count += 1;
                diff.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
            } else {
                diff.put_pixel(
                    x,
                    y,
                    image::Rgba([mine[0] / 3, mine[1] / 3, mine[2] / 3, 255]),
                );
            }
        }
    }

    (count, diff)
}

/// Draws a shot and holds it against its reference. Spec 0076: the
/// renderer, the empty overlay, the comparison and the skip are the
/// engine's to assemble, so what is left here is which shot and which
/// file.
fn looks_right(name: &str) {
    let shots = shots();
    let shot = shots
        .iter()
        .find(|shot| shot.name == name)
        .expect("a shot by that name");

    blitzkit::picture::drawn_looks_right(&beside(name, ""), (WIDE, TALL), standing(shot));
}

/// The mean brightness of a band of a picture, which is what spec 0075's two
/// measurements are made of.
///
/// A band and not a whole frame, because both of its claims are about one
/// part of a picture reading differently from another part of the same one.
fn brightness(picture: &Picture, left: u32, top: u32, right: u32, bottom: u32) -> f32 {
    let mut total = 0.0;
    let mut counted: f32 = 0.0;

    for y in top..bottom {
        for x in left..right {
            let at = ((y * picture.width + x) * 4) as usize;

            total += (picture.pixels[at] as f32
                + picture.pixels[at + 1] as f32
                + picture.pixels[at + 2] as f32)
                / 3.0;
            counted += 1.0;
        }
    }

    total / counted.max(1.0)
}

/// Spec 0075: the pool shot with its floor in a colour of your choosing, for
/// asking how much of that floor arrives through the water.
fn drawn_with_a_floor(floor: glam::Vec4) -> Option<Picture> {
    thread_local! {
        static FLOOR: std::cell::Cell<[f32; 4]> = const { std::cell::Cell::new([0.0; 4]) };
    }

    FLOOR.with(|held| held.set(floor.to_array()));

    let shots = shots();
    let shot = shots
        .iter()
        .find(|shot| shot.name == "a-pool-answers-the-angle")
        .expect("the pool shot");

    drawn(&Shot {
        name: shot.name,
        scene: |scene, meshes| {
            scene.push_colored(
                meshes.floor,
                &Transform::at(Vec3::ZERO).with_scale(vec3(40.0, 1.0, 40.0)),
                glam::Vec4::from(FLOOR.with(|held| held.get())),
            );
            scene.push_material(
                meshes.pool,
                &Transform::at(vec3(0.0, 1.4, 0.0)).with_scale(vec3(20.0, 1.0, 20.0)),
                vec4(0.16, 0.45, 0.6, 0.12),
                220.0,
            );
        },
        camera: shot.camera,
    })
}

/// Spec 0102: the pool shot again, with one lamp put where you say, for
/// asking what a light under a water surface does to the surface itself.
///
/// **The sun off and nothing behind the water that a lamp can touch.** A
/// black floor is not enough: a highlight is light reflected and does not
/// care what colour the thing reflecting it is, so a lamp under the water
/// put a bright plume on a floor of pure black and that arrived through
/// the surface. Black *and* no shininess, and the only thing in the scene
/// a lamp can change is the water.
fn pool_lit_from(lamp: Option<Vec3>) -> Option<Picture> {
    thread_local! {
        static LAMP: std::cell::Cell<[f32; 4]> = const { std::cell::Cell::new([0.0; 4]) };
    }

    LAMP.with(|held| {
        held.set(match lamp {
            Some(at) => [at.x, at.y, at.z, 1.0],
            None => [0.0; 4],
        })
    });

    let shots = shots();
    let shot = shots
        .iter()
        .find(|shot| shot.name == "a-pool-answers-the-angle")
        .expect("the pool shot");

    drawn(&Shot {
        name: shot.name,
        scene: |scene, meshes| {
            scene.light.intensity = 0.0;
            scene.light.ambient = Vec3::splat(0.03);

            let said = LAMP.with(|held| held.get());

            if said[3] > 0.5 {
                scene.push_light(PointLight::new(
                    vec3(said[0], said[1], said[2]),
                    vec3(0.9, 0.95, 1.0),
                    3.0,
                    9.0,
                ));
            }

            scene.push_material(
                meshes.floor,
                &Transform::at(Vec3::ZERO).with_scale(vec3(40.0, 1.0, 40.0)),
                vec4(0.0, 0.0, 0.0, 1.0),
                0.0,
            );
            scene.push_material(
                meshes.pool,
                &Transform::at(vec3(0.0, 1.4, 0.0)).with_scale(vec3(20.0, 1.0, 20.0)),
                vec4(0.16, 0.45, 0.6, 0.12),
                220.0,
            );
        },
        camera: shot.camera,
    })
}

/// Draws a scene of its own with the camera of a named shot, and says what
/// share of the pixels differ from that shot's reference. `None` when there is
/// no adapter.
///
/// This is what the controls below are made of: a picture test is only worth
/// having if a known fault moves the number past the tolerance.
fn apart_from_the_shot(name: &str, scene: fn(&mut Scene, &Meshes)) -> Option<f32> {
    let shots = shots();
    let shot = shots
        .iter()
        .find(|shot| shot.name == name)
        .expect("a shot by that name");
    let changed = drawn(&Shot {
        name: shot.name,
        scene,
        camera: shot.camera,
    })?;
    let was = image::open(beside(name, ""))
        .expect("a reference that can be read")
        .to_rgba8();
    let (count, _) = apart(&was, &changed);

    Some(count as f32 / (changed.width * changed.height) as f32)
}

/// The tests, in a module of their own, so a spec can cite
/// `pictures::tests::<name>` and `check-specs` can find it: that check counts
/// a cited name as a test only when a segment of it ends in "tests".
mod pictures {
    pub mod tests {
        use super::super::*;

        #[test]
        fn a_lit_box_casts_its_shadow() {
            looks_right("a-lit-box-casts-its-shadow");
        }

        #[test]
        fn a_sphere_has_a_highlight() {
            looks_right("a-sphere-has-a-highlight");
        }

        /// Spec 0098: a lens shows the row behind it, inverted, which is
        /// what a render to texture cannot do.
        #[test]
        fn a_lens_bends_what_is_behind_it() {
            looks_right("a-lens-bends-what-is-behind-it");
        }

        #[test]
        fn a_marble_at_the_far_wall_has_a_surface() {
            looks_right("a-marble-at-the-far-wall");
        }

        #[test]
        fn a_lamp_throws_a_shadow() {
            looks_right("a-lamp-throws-a-shadow");
        }

        /// Spec 0063: a kept run is drawn out of the buffer it was written
        /// into, and lands where it was put however far out that is.
        ///
        /// Every other picture here is pushed, so this is the only one that
        /// goes down the path spec 0063 built. Far out, because that is
        /// where storing a run relative to its own middle is the difference
        /// between a cube and a smear.
        #[test]
        fn a_kept_run_is_drawn_where_it_lies() {
            looks_right("a-kept-run-at-the-far-wall");
        }

        #[test]
        fn glass_is_drawn_over_what_is_behind_it() {
            looks_right("glass-over-a-wall");
        }

        /// Spec 0075: the committed picture of a pool, which is the whole of
        /// it rather than one measurement.
        #[test]
        fn a_pool_answers_the_angle() {
            looks_right("a-pool-answers-the-angle");
        }

        /// Spec 0102: a lamp under a water surface lights it from beneath.
        ///
        /// **The whole of what the spec adds.** Before it, a light below a
        /// surface lit nothing of it: the lambert on the face you can see
        /// is negative and `point_light` returns nought on a negative
        /// lambert, so a pool light was a lamp shining at the back of a
        /// sheet of glass.
        ///
        /// Measured against the same scene with no lamp at all rather than
        /// against a lamp above the water, because a lamp above it always
        /// lit it and would pass this whether or not anything changed.
        ///
        /// **The floor this is measured over is black and has no
        /// shininess.** Black alone was not enough and the first version of
        /// this test passed with the whole feature reverted: a highlight is
        /// light reflected and does not care what colour the thing
        /// reflecting it is, so a lamp under the water put a bright plume
        /// on a floor of pure black, and that arrived through the surface
        /// and read as the surface being lit.
        #[test]
        fn a_lamp_under_water_lights_the_surface() {
            let Some(dark) = pool_lit_from(None) else {
                return;
            };
            let Some(under) = pool_lit_from(Some(vec3(0.0, 0.5, 0.0))) else {
                return;
            };

            // the middle of the water, well inside both edges at this
            // camera, which puts the far edge at row 105 and the near one
            // at 200
            let was = brightness(&dark, 80, 130, 240, 180);
            let now = brightness(&under, 80, 130, 240, 180);

            assert!(
                now > was + 6.0,
                "a lamp under the water left the surface at {:.1} against {:.1} with no lamp \
                 at all, so nothing came through it",
                now,
                was
            );
        }

        /// Spec 0102: and a lamp that cannot reach it does not.
        ///
        /// **The near miss is a term that does not fall off.** What comes
        /// through is `point_light`'s own falloff, so a lamp past its range
        /// gives nothing, and a transmission added flat would light a pool
        /// from a lamp in the next room.
        #[test]
        fn a_lamp_out_of_range_lights_nothing_through_the_water() {
            let Some(dark) = pool_lit_from(None) else {
                return;
            };
            let Some(far_off) = pool_lit_from(Some(vec3(0.0, -40.0, 0.0))) else {
                return;
            };

            let was = brightness(&dark, 80, 130, 240, 180);
            let now = brightness(&far_off, 80, 130, 240, 180);

            assert!(
                (now - was).abs() < 0.5,
                "a lamp forty metres under the water moved the surface from {:.1} to {:.1}",
                was,
                now
            );
        }

        /// Spec 0075: the far end of a pool shows less of its floor than the
        /// near end does.
        ///
        /// Measured by changing the floor and watching which end of the water
        /// follows it, rather than by brightness. Brightness would be a claim
        /// about this scene: a glancing surface gives back the room, and
        /// whether that is lighter or darker than the floor under it depends
        /// on the room. How much of the floor arrives is the claim the spec
        /// actually makes.
        ///
        /// Both halves of the spec push this way, the angle and the path, and
        /// this does not tell them apart. The one below holds the angle still
        /// and moves only the path, which is the half that can be isolated.
        #[test]
        fn the_far_end_of_a_pool_shows_less_of_its_floor() {
            let Some(pale) = drawn_with_a_floor(vec4(0.72, 0.68, 0.6, 1.0)) else {
                return;
            };
            let Some(dark) = drawn_with_a_floor(vec4(0.06, 0.06, 0.07, 1.0)) else {
                return;
            };

            // where this camera puts the two ends of the water: the far edge
            // is at row 105 and the near one at 200.
            let far =
                (brightness(&pale, 80, 110, 240, 132) - brightness(&dark, 80, 110, 240, 132)).abs();
            let near =
                (brightness(&pale, 80, 174, 240, 196) - brightness(&dark, 80, 174, 240, 196)).abs();

            assert!(
                near > far * 1.5,
                "changing the floor moved the near water by {:.1} and the far water by {:.1}, so \
                 the far end is showing as much of its floor as the near end",
                near,
                far
            );
        }

        /// Spec 0075: and the same water over a floor further down hides it.
        ///
        /// One camera and one surface, with nothing moved but the floor, so
        /// the only thing that differs between the two is how far the ray
        /// travels through the water.
        #[test]
        fn deep_water_hides_a_floor_that_shallow_water_shows() {
            let shots = shots();
            let shot = shots
                .iter()
                .find(|shot| shot.name == "a-pool-answers-the-angle")
                .expect("the pool shot");

            let deeper = |scene: &mut Scene, meshes: &Meshes| {
                scene.push_colored(
                    meshes.floor,
                    &Transform::at(vec3(0.0, -4.0, 0.0)).with_scale(vec3(40.0, 1.0, 40.0)),
                    vec4(0.72, 0.68, 0.6, 1.0),
                );
                scene.push_material(
                    meshes.pool,
                    &Transform::at(vec3(0.0, 1.4, 0.0)).with_scale(vec3(20.0, 1.0, 20.0)),
                    vec4(0.16, 0.45, 0.6, 0.12),
                    220.0,
                );
            };

            let Some(shallow) = drawn(shot) else {
                return;
            };
            let Some(deep) = drawn(&Shot {
                name: shot.name,
                scene: deeper,
                camera: shot.camera,
            }) else {
                return;
            };

            let over_the_floor = (80, 150, 240, 196);
            let shallow = brightness(
                &shallow,
                over_the_floor.0,
                over_the_floor.1,
                over_the_floor.2,
                over_the_floor.3,
            );
            let deep = brightness(
                &deep,
                over_the_floor.0,
                over_the_floor.1,
                over_the_floor.2,
                over_the_floor.3,
            );

            assert!(
                shallow > deep * 1.1,
                "water half a metre deep reads {:.1} and water five metres deep {:.1}, so the \
                 depth is doing nothing",
                shallow,
                deep
            );
        }

        /// Spec 0062: the comparison can fail.
        ///
        /// The lit box with the sun turned off, held against the picture of
        /// it with the sun on. A picture test that cannot fail is a file
        /// nobody reads.
        #[test]
        fn a_picture_test_can_fail() {
            let Some(share) = apart_from_the_shot("a-lit-box-casts-its-shadow", |scene, meshes| {
                let shots = shots();
                let lit = shots
                    .iter()
                    .find(|shot| shot.name == "a-lit-box-casts-its-shadow")
                    .expect("the lit shot");

                (lit.scene)(scene, meshes);
                scene.light.intensity = 0.0;
            }) else {
                return;
            };

            assert!(
                share > SHARE,
                "a scene with the sun off looks the same as one with it on, so this test checks \
                 nothing"
            );
        }

        /// Spec 0062: and it can fail on something the size of a highlight.
        ///
        /// The sun going out changes most of the frame, so a test that only
        /// watches for that would pass with any tolerance at all, which is
        /// what the first draft of this file did: the box lost its shadow and
        /// the comparison called it a match, because the shadow was 0.96% of
        /// the picture and the tolerance was 1%. This one takes the gold ball
        /// and dulls it, which moves a highlight and nothing else, and it is
        /// the smallest change any of these scenes is meant to catch.
        #[test]
        fn the_tolerance_can_see_a_highlight() {
            let Some(share) = apart_from_the_shot("a-sphere-has-a-highlight", |scene, meshes| {
                scene.push_material(
                    meshes.sphere,
                    &Transform::at(vec3(0.0, 1.0, 0.0)).with_scale(Vec3::splat(2.0)),
                    vec4(0.9, 0.7, 0.2, 1.0),
                    4.0,
                );
            }) else {
                return;
            };

            assert!(
                share > SHARE,
                "a ball with a different highlight counts as a match, so the tolerance is looser \
                 than the thing spec 0059 broke"
            );
        }

        /// Spec 0012: the shader honours a specular strength, and a strength
        /// of one is what it did before the term existed.
        ///
        /// **Both halves matter and only the second is free.** The Rust copy
        /// of this shading is held by `lighting::tests`, and on the morning
        /// of 2026-11-09 the shader grew a rule those three functions did not
        /// and nothing noticed for a day. So the term is asked of the real
        /// pipeline here: the same gold ball at nought keeps its colour and
        /// loses its highlight, and at one it is the reference to the pixel.
        #[test]
        fn the_shader_honours_a_specular_strength() {
            let Some(dulled) = apart_from_the_shot("a-sphere-has-a-highlight", |scene, meshes| {
                scene.push_surface(
                    meshes.sphere,
                    blitzkit::renderer::scene::TextureId::WHITE,
                    &Transform::at(vec3(0.0, 1.0, 0.0)).with_scale(Vec3::splat(2.0)),
                    vec4(0.9, 0.7, 0.2, 1.0),
                    96.0,
                    0.0,
                );
            }) else {
                return;
            };

            assert!(
                dulled > SHARE,
                "the shader draws the same ball with the highlight turned off, so it is not \
                 reading the strength at all"
            );

            let Some(same) = apart_from_the_shot("a-sphere-has-a-highlight", |scene, meshes| {
                scene.push_surface(
                    meshes.sphere,
                    blitzkit::renderer::scene::TextureId::WHITE,
                    &Transform::at(vec3(0.0, 1.0, 0.0)).with_scale(Vec3::splat(2.0)),
                    vec4(0.9, 0.7, 0.2, 1.0),
                    96.0,
                    1.0,
                );
            }) else {
                return;
            };

            assert!(
                same <= SHARE,
                "a strength of one is not what push_material already drew, so every game's \
                 pictures moved when this arrived: {} of them",
                same
            );
        }

        /// Spec 0024: an image on a 2D quad, drawn the right way up.
        ///
        /// **No reference file, because a corner is enough.** The spec said
        /// how the GPU samples cannot be tested on the CPU and put the right
        /// way up on the by-hand list. It can be tested: a texture bright in
        /// one quadrant and dark in the other three says where that quadrant
        /// landed, and a mirror, a flip or a transpose each move it somewhere
        /// this can see. What stays by hand is whether a picture looks good,
        /// which is not this.
        ///
        /// Three quads, because each answers something the others cannot.
        /// Spec 0096: the references hold for one sample count, and this says
        /// which rather than leaving it to be inferred from the diffs.
        ///
        /// **A control that can fail.** Set `SAMPLES` to seven and this
        /// fails while every picture still passes, which is the point: it
        /// catches the configuration rather than the pixels.
        #[test]
        fn the_references_were_drawn_at_the_count_this_device_gives() {
            let Some(renderer) = pollster::block_on(Renderer::offscreen(WIDE, TALL)) else {
                eprintln!("no adapter here, so nothing was drawn");
                return;
            };

            assert_eq!(
                renderer.samples(),
                SAMPLES,
                "the pictures in tests/pictures were drawn from {} samples a pixel and this \
                 device gives {}, so every one of them will differ along its edges. Nothing is \
                 wrong with the engine: the references are this machine's, per spec 0062.",
                SAMPLES,
                renderer.samples()
            );
        }

        #[test]
        fn a_quad_wears_its_image_the_right_way_up() {
            let Some(mut renderer) = pollster::block_on(Renderer::offscreen(WIDE, TALL)) else {
                eprintln!("no adapter here, so nothing was drawn");
                return;
            };

            // 64 by 64: bright top-left, half-lit top-right, dark below.
            //
            // **Three values and not two**, which the first version of this
            // got wrong. One bright quadrant at the top left is symmetric
            // about the diagonal, so sampling the image transposed moves
            // nothing and the test passed with `uv.yx` in the shader. A
            // third value in one of the other quadrants is what tells a
            // transpose from the truth.
            let mut pixels = Vec::with_capacity(64 * 64 * 4);

            for y in 0..64 {
                for x in 0..64 {
                    let shade = match (x < 32, y < 32) {
                        (true, true) => 255,
                        (false, true) => 128,
                        _ => 0,
                    };

                    pixels.extend_from_slice(&[shade, shade, shade, 255]);
                }
            }

            let image =
                renderer.add_texture(&blitzkit::texture::TextureData::from_pixels(64, 64, pixels));

            let mut geometry = Geometry::new();
            let quad = 100.0;
            let whole = glam::vec2(quad * 0.5, quad * 0.5);
            let part = glam::vec2(quad * 1.5, quad * 0.5);
            let flat = glam::vec2(quad * 2.5, quad * 0.5);

            geometry.push_quad(&blitzkit::geometry::quad::Quad::textured(
                whole,
                glam::Vec2::splat(quad),
                image,
            ));
            // the bright quadrant alone, stretched over the whole face, so
            // the uv rectangle has to have reached the corners it claims
            geometry.push_quad(&blitzkit::geometry::quad::Quad::part_of(
                part,
                glam::Vec2::splat(quad),
                image,
                glam::Vec2::ZERO,
                glam::Vec2::splat(0.5),
            ));
            // and one that asked for no image at all, which samples the one
            // white pixel and is its own colour exactly
            geometry.push_quad(&blitzkit::geometry::quad::Quad::colored(
                flat,
                glam::Vec2::splat(quad),
                glam::vec4(1.0, 1.0, 1.0, 1.0),
            ));

            let scene = Scene::new();
            renderer.set_camera(Camera::new());

            let shot = renderer.picture(&scene, &geometry, &TextRenderer::new());

            // the average of the three colour channels, which says nothing
            // about whether they arrive as RGBA or BGRA and is all this asks
            let shade = |at: glam::Vec2| {
                let (x, y) = (at.x as u32, at.y as u32);
                let on = ((y * shot.width + x) * 4) as usize;
                let rgb: u32 = shot.pixels[on..on + 3].iter().map(|c| *c as u32).sum();

                rgb as f32 / 3.0
            };

            let quarter = quad * 0.25;
            let corners = |middle: glam::Vec2| {
                [
                    glam::vec2(-quarter, -quarter),
                    glam::vec2(quarter, -quarter),
                    glam::vec2(-quarter, quarter),
                    glam::vec2(quarter, quarter),
                ]
                .map(|off| shade(middle + off))
            };

            let [top_left, top_right, bottom_left, bottom_right] = corners(whole);

            // **Compared with each other rather than with numbers.** The
            // three come back through whatever colour space the target is
            // in, and which of the quadrants is which does not depend on
            // knowing that.
            assert!(
                top_left > top_right + 30.0,
                "the brightest quadrant is not at the quad's top left: {}, {}, {}, {}",
                top_left,
                top_right,
                bottom_left,
                bottom_right
            );
            assert!(
                top_right > bottom_left + 20.0 && top_right > bottom_right + 20.0,
                "the half-lit quadrant is not at the top right: {}, {}, {}, {}",
                top_left,
                top_right,
                bottom_left,
                bottom_right
            );

            assert!(
                corners(part).iter().all(|shade| *shade >= top_left),
                "a quad given the bright quadrant alone is not bright all over: {:?}",
                corners(part)
            );
            assert!(
                corners(flat).iter().all(|shade| *shade >= top_left),
                "a quad that asked for no image is not its own colour: {:?}",
                corners(flat)
            );
        }

        /// Spec 0062: drawing the same thing twice gives the same pixels,
        /// which is what makes a reference worth keeping at all.
        #[test]
        fn blessing_twice_changes_nothing() {
            let shots = shots();
            let shot = shots
                .iter()
                .find(|shot| shot.name == "a-sphere-has-a-highlight")
                .expect("the sphere");
            let (Some(once), Some(twice)) = (drawn(shot), drawn(shot)) else {
                eprintln!("no adapter here, so nothing was drawn");
                return;
            };

            assert_eq!(
                once.pixels, twice.pixels,
                "the same scene drawn twice came out differently"
            );
        }

        /// Spec 0078: the overlay call puts the 2D in shot, and the
        /// 3D call still leaves it out.
        ///
        /// **Both halves, because either one alone proves nothing.** A
        /// call that drew the overlay for everybody would pass the first
        /// check and quietly change every reference the project has.
        ///
        /// No committed file is touched. The frame with the quad writes
        /// itself a reference in the temp directory, and the frames after
        /// it are held against that.
        #[test]
        fn an_overlay_is_in_shot_only_when_it_is_asked_for() {
            let shots = shots();
            let shot = shots
                .iter()
                .find(|shot| shot.name == "a-sphere-has-a-highlight")
                .expect("the sphere");

            let kept = std::env::temp_dir().join("blitzkit-0078-control.png");
            let litter = ["", "-drawn", "-diff"].map(|what| {
                std::env::temp_dir().join(format!("blitzkit-0078-control{}.png", what))
            });
            for path in &litter {
                let _ = std::fs::remove_file(path);
            }

            // a band across the middle, far too big for any share to
            // forgive and nowhere near an edge
            let bar = |geometry: &mut Geometry| {
                geometry.push_quad(&blitzkit::geometry::quad::Quad::colored(
                    glam::vec2(0.0, (TALL / 3) as f32),
                    glam::vec2(WIDE as f32, (TALL / 3) as f32),
                    glam::vec4(1.0, 0.0, 1.0, 1.0),
                ));
            };

            let drew = blitzkit::picture::drawn_with_overlay_looks_right(
                &kept,
                (WIDE, TALL),
                |renderer, geometry, _text| {
                    bar(geometry);

                    standing(shot)(renderer)
                },
            );

            if !drew {
                eprintln!("no adapter here, so the overlay was not exercised");

                return;
            }

            // the same shot through the same call with nothing in the
            // overlay is a different picture, so the quad was in the first
            let without = std::panic::catch_unwind(|| {
                blitzkit::picture::drawn_with_overlay_looks_right(
                    &kept,
                    (WIDE, TALL),
                    |renderer, _geometry, _text| standing(shot)(renderer),
                )
            });
            assert!(
                without.is_err(),
                "the overlay call drew the same frame with and without a quad in it"
            );

            // and the 3D call, which leaves the overlay out, draws that
            // same quadless frame however much is pushed into the geometry
            let litter_again = litter.clone();
            for path in &litter_again {
                let _ = std::fs::remove_file(path);
            }
            blitzkit::picture::drawn_looks_right(&kept, (WIDE, TALL), standing(shot));

            let with_a_quad_it_ignores =
                blitzkit::picture::drawn_looks_right(&kept, (WIDE, TALL), standing(shot));
            assert!(
                with_a_quad_it_ignores,
                "the 3D call did not draw at all the second time"
            );

            for path in &litter {
                let _ = std::fs::remove_file(path);
            }
        }

        /// Spec 0078: `looks_right_within` compares to the share it is
        /// handed and not to the engine's own.
        ///
        /// Two plainly different frames, which a share of one forgives and
        /// a share of nothing does not. The boundary itself is not worth a
        /// test: what is worth one is that the number arrives at all, which
        /// is what a defaulted argument quietly stops doing.
        #[test]
        fn the_share_is_the_callers() {
            let shots = shots();
            let one = shots
                .iter()
                .find(|shot| shot.name == "a-sphere-has-a-highlight")
                .expect("the sphere");
            let other = shots
                .iter()
                .find(|shot| shot.name == "a-lamp-throws-a-shadow")
                .expect("the lamp");

            let (Some(sphere), Some(lamp)) = (drawn(one), drawn(other)) else {
                eprintln!("no adapter here, so the share was not exercised");

                return;
            };

            let kept = std::env::temp_dir().join("blitzkit-0078-share.png");
            let _ = std::fs::remove_file(&kept);
            // the first write is a bless, so this leaves the sphere on disk
            assert!(blitzkit::picture::looks_right(&sphere, &kept).is_ok());

            assert!(
                blitzkit::picture::looks_right_within(&lamp, &kept, 1.0).is_ok(),
                "a share of one refused two frames, so nothing may differ at all"
            );
            assert!(
                blitzkit::picture::looks_right_within(&lamp, &kept, 0.0).is_err(),
                "a share of nothing allowed two different frames through"
            );

            for what in ["", "-drawn", "-diff"] {
                let _ = std::fs::remove_file(
                    std::env::temp_dir().join(format!("blitzkit-0078-share{}.png", what)),
                );
            }
        }

        /// Spec 0076: the harness draws and compares, and does not only
        /// skip.
        ///
        /// **A call that said true without looking at anything would pass
        /// every test in this file.** So one shot is written to a
        /// reference of its own, by the path spec 0062 gave a file that
        /// does not exist yet, and then a different shot is held against
        /// it. The second has to panic. The panic it prints on the way
        /// past is the thing being checked.
        #[test]
        fn the_harness_draws_and_compares() {
            let shots = shots();
            let one = shots
                .iter()
                .find(|shot| shot.name == "a-sphere-has-a-highlight")
                .expect("the sphere");
            let other = shots
                .iter()
                .find(|shot| shot.name == "a-lamp-throws-a-shadow")
                .expect("the lamp");

            // somewhere that is not this repo, because a control that can
            // write next to the committed references is a control that can
            // poison them
            let kept = std::env::temp_dir().join("blitzkit-0076-control.png");
            let litter = ["", "-drawn", "-diff"].map(|what| {
                std::env::temp_dir().join(format!("blitzkit-0076-control{}.png", what))
            });

            for path in &litter {
                let _ = std::fs::remove_file(path);
            }

            if !blitzkit::picture::drawn_looks_right(&kept, (WIDE, TALL), standing(one)) {
                eprintln!("no adapter here, so the harness was not exercised");

                return;
            }

            let fell = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                blitzkit::picture::drawn_looks_right(&kept, (WIDE, TALL), standing(other))
            }));

            for path in &litter {
                let _ = std::fs::remove_file(path);
            }

            assert!(
                fell.is_err(),
                "a lamp held against the sphere's own picture passed, so the harness is \
                 comparing nothing"
            );
        }

        /// Spec 0090: a target can be looked at, which is what tells a
        /// target that holds nothing from one that holds the wrong thing.
        ///
        /// **Built after a night of hanging them on walls as posters.** That
        /// puts the lighting of whatever the poster is made of between you
        /// and the picture, and a second mirror too when the wall is in the
        /// room the mirrors face. Two readings on 2026-11-09 were wrong for
        /// exactly that, and a third called a room cold when the only thing
        /// cold was the byte order.
        #[test]
        fn a_target_hands_back_what_was_drawn_into_it() {
            let Some(mut renderer) = pollster::block_on(Renderer::offscreen(64, 64)) else {
                eprintln!("no adapter here, which is a skip and not a failure");
                return;
            };

            let target = renderer.add_target(32, 24);

            // nothing drawn into it yet, and it still answers with a picture
            // of the right shape rather than nothing at all
            let blank = renderer.target_picture(target);

            assert_eq!((blank.width, blank.height), (32, 24));
            assert_eq!(blank.pixels.len(), 32 * 24 * 4);

            // and one with a mesh in it comes back with something on it
            let mut scene = Scene::new();
            let cube = renderer.add_mesh(&MeshData::cube());

            scene.push_colored(cube, &Transform::at(Vec3::ZERO), vec4(1.0, 1.0, 1.0, 1.0));
            scene.push_light(PointLight::new(vec3(0.0, 2.0, 2.0), Vec3::ONE, 4.0, 20.0));

            let mut camera = Camera::new();
            camera.position = vec3(0.0, 0.0, 2.0);
            camera.look_at(Vec3::ZERO);

            renderer.draw_to(target, &camera, &scene, &Geometry::new());

            let drawn = renderer.target_picture(target);
            let lit = drawn
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|texel| texel[0] > 40 || texel[1] > 40 || texel[2] > 40)
                .count();

            // **Against the blank, not against a number out of the air.**
            // An empty target is what this has to tell a drawn one from.
            assert_eq!(
                blank
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|texel| texel[0] > 40 || texel[1] > 40 || texel[2] > 40)
                    .count(),
                0,
                "the target had something on it before anything was drawn"
            );
            assert!(
                lit > 100,
                "a target with a lit cube in it came back with {} pixels on",
                lit
            );
        }

        /// Spec 0062: a machine with no adapter skips rather than fails.
        #[test]
        fn no_device_is_not_a_failure() {
            match pollster::block_on(Renderer::offscreen(16, 16)) {
                Some(_) => (),
                None => eprintln!("no adapter here, which is a skip and not a failure"),
            }
        }
    }
}

/// Spec 0065: the GPU says how long it took, and the number is believable.
///
/// **The one thing in this engine that cannot be checked without a device.**
/// The pair of timestamps a frame writes was resolved in the same submission
/// that wrote it, so the end tick came back holding the frame before's, the
/// pair went backwards, and a backwards pair is thrown away. The column was
/// blank on every frame fast enough for the CPU to run ahead, which after
/// specs 0063 and 0064 is every frame worth measuring.
///
/// A handful of frames rather than one, because the reading is some frames
/// behind the work by design: the GPU writes the ticks and they cannot be
/// read until the work has run.
mod clock {
    pub mod tests {
        use super::super::*;

        /// Spec 0067: each pass says what it took, and a pass that did not
        /// run says nothing.
        ///
        /// The occlusion pass of spec 0061 is the one that is off unless a
        /// game asks, so it is the one that has to be absent. If it were
        /// in here it would be holding another pass's time, which is the
        /// fault fixed slots exist to make impossible.
        #[test]
        fn every_pass_of_a_frame_is_timed() {
            let Some((passes, _)) = timed("a-lit-box-casts-its-shadow") else {
                return;
            };

            assert!(
                passes.iter().any(|(name, _)| *name == "mesh"),
                "the mesh pass did not say what it took"
            );
            assert!(
                passes.iter().any(|(name, _)| *name == "sun"),
                "the sun's shadow pass did not say what it took"
            );
            assert!(
                !passes.iter().any(|(name, _)| *name == "hidden"),
                "a pass that never ran reported a time"
            );

            // **And every pass that did run is in there.** This is the
            // check that would have caught the diagnostic left in spec
            // 0065, where every pass but the last stopped writing a
            // timestamp and the engine reported the 2D pass as the frame
            // for a day.
            for named in ["sun", "prepass", "mesh", "overlay"] {
                assert!(
                    passes.iter().any(|(name, _)| *name == named),
                    "the {} pass of a frame that drew one was not timed",
                    named
                );
            }

            for (name, seconds) in &passes {
                assert!(
                    *seconds > 0.0 && *seconds < 1.0,
                    "the {} pass says it took {} seconds",
                    name,
                    seconds
                );
            }
        }

        /// Spec 0067: no pass claims more than the frame it is part of.
        ///
        /// What this catches is slots crossed or written over, which is
        /// what forty four queries invite: a pair taken from two different
        /// frames reads longer than the frame did.
        ///
        /// It deliberately does not check that the passes add up to the
        /// frame. They do not: a pass's pair says when it began and ended
        /// on the device, and at four million instances those come to 23 ms
        /// inside a frame of 16. `every_pass_of_a_frame_is_timed` is what
        /// holds the thing that check was for.
        #[test]
        fn no_pass_is_longer_than_the_frame() {
            let Some((passes, span)) = timed("a-lit-box-casts-its-shadow") else {
                return;
            };
            for (name, seconds) in &passes {
                assert!(
                    *seconds <= span,
                    "the {} pass says it took {} of a {} second frame",
                    name,
                    seconds,
                    span
                );
            }
        }

        /// Spec 0067: a pass with more in it reads heavier.
        ///
        /// A clock that reports a plausible number for everything is a
        /// clock nobody can tell from a constant.
        ///
        /// **One camera and one floor, and the boxes are the only thing
        /// that differs.** This held `a-lit-box-casts-its-shadow` against
        /// `a-thousand-boxes` and failed four runs in five on an idle
        /// machine, always the same way round: a thousand boxes read
        /// 0.00013 and one read 0.00023. Both are true. The mesh pass is
        /// paid for in shaded pixels before it is paid for in instances,
        /// the lit box is a close-up that fills the frame, and the
        /// thousand is a distant scatter under a lot of sky. More in the
        /// pass was never what those two differed by, and the years it
        /// passed were luck.
        #[test]
        fn a_heavier_pass_reads_heavier() {
            /// How many boxes the heavy scene carries, and how many times
            /// each scene is timed. Both are read off the measurements in
            /// the note below rather than picked.
            const MANY: usize = 4000;
            const ROUNDS: usize = 5;

            let eye = |camera: &mut Camera| {
                camera.position = vec3(0.0, 9.0, 26.0);
                camera.look_at(Vec3::ZERO);
            };
            let ground = |scene: &mut Scene, meshes: &Meshes| {
                scene.light.direction = vec3(-0.8, -0.9, 0.5).normalize();
                scene.push_colored(
                    meshes.floor,
                    &Transform::at(Vec3::ZERO).with_scale(vec3(60.0, 1.0, 60.0)),
                    vec4(0.6, 0.6, 0.62, 1.0),
                );
            };
            let boxes = |scene: &mut Scene, meshes: &Meshes, how_many: usize| {
                for n in 0..how_many {
                    let n = n as f32;

                    scene.push_colored(
                        meshes.cube,
                        &Transform::at(vec3((n * 0.7).sin() * 18.0, 0.5, (n * 0.31).cos() * 18.0)),
                        vec4(0.8, 0.5, 0.3, 1.0),
                    );
                }
            };

            let mesh = |passes: &[(&'static str, f32)]| {
                passes
                    .iter()
                    .find(|(name, _)| *name == "mesh")
                    .map(|(_, seconds)| *seconds)
                    .expect("a mesh pass")
            };
            let cost = |how_many: usize| {
                timed_scene(
                    |scene, meshes| {
                        ground(scene, meshes);
                        boxes(scene, meshes, how_many);
                    },
                    eye,
                )
                .map(|(passes, _)| mesh(&passes))
            };

            // **Interleaved, and the best of several.** One reading is
            // worth nothing here. The same scene timed nine times gave
            // 0.00004 to 0.00176, a spread of forty-four to one, and the
            // noise only ever adds: the minima came out clean and in
            // order, 0.0000396 for one box, 0.0000433 for ten, 0.0000555
            // for a hundred, 0.000112 for a thousand and 0.000284 for
            // four thousand. So what is compared is the floor each
            // reaches, and they are interleaved because whichever is
            // built first pays the device's warm-up.
            //
            // **One against four thousand and not against a thousand.**
            // The gap wanted to be bigger than a reading that misses its
            // floor. A thousand is 2.8 times one, which a single unlucky
            // round clears; four thousand is 7.2 times, and a round has
            // to be seven times its own floor to beat it.
            let mut few = f32::INFINITY;
            let mut many = f32::INFINITY;

            for _ in 0..ROUNDS {
                let (Some(one), Some(lots)) = (cost(1), cost(MANY)) else {
                    return;
                };

                few = few.min(one);
                many = many.min(lots);
            }

            assert!(
                many > few,
                "{} boxes cost {} and one cost {}, best of {} rounds each",
                MANY,
                many,
                few,
                ROUNDS
            );
        }

        /// Draws a shot for long enough that the clock reports, and hands
        /// back what each pass took and how long the GPU held the frame.
        fn timed(name: &str) -> Option<(Vec<(&'static str, f32)>, f32)> {
            let shots = shots();
            let shot = shots.iter().find(|shot| shot.name == name)?;

            timed_scene(shot.scene, shot.camera)
        }

        /// The same, for a scene written here rather than one of `shots`.
        ///
        /// **Because two shots are never a fair pair.** A shot is composed
        /// to be looked at, so two of them differ in the camera, the floor
        /// and how much of the frame is sky as well as in whatever the test
        /// meant to vary. `a_heavier_pass_reads_heavier` compared a
        /// close-up of one box against a distant field of a thousand and
        /// read the close-up as heavier, every time, because the mesh pass
        /// is paid for in shaded pixels and the close-up filled the frame.
        fn timed_scene(
            scene_of: impl FnOnce(&mut Scene, &Meshes),
            camera_of: impl FnOnce(&mut Camera),
        ) -> Option<(Vec<(&'static str, f32)>, f32)> {
            let mut renderer = pollster::block_on(Renderer::offscreen(WIDE, TALL))?;

            if !renderer.times_frames() {
                eprintln!("this device will not time a frame, which is not a failure");

                return None;
            }

            let meshes = Meshes {
                cube: renderer.add_mesh(&MeshData::cube()),
                sphere: renderer.add_mesh(&MeshData::sphere(32, 24)),
                floor: renderer.add_mesh(&MeshData::plane()),
                pool: renderer.add_water_mesh(&MeshData::plane(), &still_water()),
            };
            let mut scene = Scene::new();
            let geometry = Geometry::new();
            let text = TextRenderer::new();

            scene_of(&mut scene, &meshes);

            let mut camera = Camera::new();

            camera_of(&mut camera);
            renderer.set_camera(camera);

            let mut said = None;

            for _ in 0..24 {
                renderer.picture(&scene, &geometry, &text);

                if let Some(span) = renderer.gpu_seconds() {
                    let passes = renderer.gpu_passes();

                    if !passes.is_empty() {
                        said = Some((passes, span));
                    }
                }
            }

            Some(said.expect("the device timed twenty four frames and said nothing"))
        }

        #[test]
        fn the_gpu_says_how_long_it_took() {
            let shots = shots();
            let shot = shots
                .iter()
                .find(|shot| shot.name == "a-lit-box-casts-its-shadow")
                .expect("the lit box");
            let Some(mut renderer) = pollster::block_on(Renderer::offscreen(WIDE, TALL)) else {
                eprintln!("no adapter here, so nothing was timed");
                return;
            };

            if !renderer.times_frames() {
                eprintln!("this device will not time a frame, which is not a failure");
                return;
            }

            let meshes = Meshes {
                cube: renderer.add_mesh(&MeshData::cube()),
                sphere: renderer.add_mesh(&MeshData::sphere(32, 24)),
                floor: renderer.add_mesh(&MeshData::plane()),
                pool: renderer.add_water_mesh(&MeshData::plane(), &still_water()),
            };
            let mut scene = Scene::new();
            let geometry = Geometry::new();
            let text = TextRenderer::new();

            (shot.scene)(&mut scene, &meshes);

            let mut camera = Camera::new();

            (shot.camera)(&mut camera);
            renderer.set_camera(camera);

            let mut said: Option<f32> = None;

            for _ in 0..24 {
                renderer.picture(&scene, &geometry, &text);

                if let Some(seconds) = renderer.gpu_seconds() {
                    said = Some(seconds);
                }
            }

            let seconds = said.expect("the device timed twenty four frames and said nothing");

            assert!(
                seconds > 0.0 && seconds < 1.0,
                "the GPU says a frame of a box on a floor took {} seconds",
                seconds
            );
        }
    }
}

/// What a bump map does to the light, per spec 0110.
///
/// **Not a blessed picture, because the claim here is a direction and not a
/// likeness.** Every shot above says this is what it looked like when
/// somebody was happy with it, which is the right test for a lens or a
/// highlight and the wrong one for this: a bump map bent the opposite way
/// draws a cobbled street that reads just as much like stone, so a
/// reference of it would hold the mistake for ever and look right doing it.
/// These draw one floor several ways instead and compare the frames with
/// each other.
mod bumps {
    pub mod tests {
        use super::super::*;

        /// How big the floor is, in metres. Enough to fill the frame, so
        /// every pixel compared is floor and there is no silhouette for
        /// multisampling to decide twice.
        const FLOOR: f32 = 200.0;

        /// How many levels of the eight bit frame count as a difference.
        ///
        /// The gaps this is asked about are tens of levels wide: the five
        /// frames below come to 167 flat, 198 leaning into the sun and 78
        /// leaning away, on either axis. It is here so that a bend which
        /// barely registers fails rather than passing on rounding.
        const MARGIN: f32 = 8.0;

        /// Draws a floor that fills the frame with `bump` bound to it, lit
        /// by a sun travelling in `sun`.
        ///
        /// That is the whole instrument: the frame's brightness is the dot
        /// product of the normal and the light, and nothing else in here
        /// moves.
        fn floor_with(
            renderer: &mut Renderer,
            mesh: MeshId,
            bump: TextureId,
            sun: Vec3,
        ) -> Picture {
            let mut scene = Scene::new();

            scene.light.direction = sun;
            scene.push_bumped(
                mesh,
                TextureId::WHITE,
                bump,
                &Transform::at(Vec3::ZERO).with_scale(vec3(FLOOR, 1.0, FLOOR)),
                vec4(0.5, 0.5, 0.5, 1.0),
                // no highlight, so the frame is the diffuse term and nothing
                // else: a specular moves with the bend as well, and there
                // would be no saying which of the two the brightness came
                // from
                0.0,
            );

            let mut camera = Camera::new();

            camera.position = vec3(0.0, 10.0, 6.0);
            camera.look_at(Vec3::ZERO);
            renderer.set_camera(camera);

            renderer.picture(&scene, &Geometry::new(), &TextRenderer::new())
        }

        /// The mean of every colour channel in the frame, in levels.
        fn brightness(picture: &Picture) -> f32 {
            let mut total = 0.0;
            let mut count = 0usize;

            for pixel in picture.pixels.as_chunks::<4>().0 {
                for level in &pixel[..3] {
                    total += *level as f32;
                    count += 1;
                }
            }

            total / count.max(1) as f32
        }

        /// A one pixel bump map leaning by `red` along u and `green` along
        /// v, where 128 is each axis asking for nothing.
        fn leaning(renderer: &mut Renderer, red: u8, green: u8) -> TextureId {
            renderer.add_texture(&blitzkit::texture::TextureData::from_pixels(
                1,
                1,
                vec![red, green, 255, 255],
            ))
        }

        /// Spec 0110: a channel above a half leans the normal along its own
        /// axis of the surface, which on `MeshData::plane()` is +x for u and
        /// +z for v.
        ///
        /// **The one thing a flat bump map cannot tell you.** Every picture
        /// in this repo and all twenty of xanadu's draw through the bump
        /// binding and so hold that a flat one changes nothing, which was
        /// the whole of the evidence. Nothing asked which way a bump that is
        /// not flat bends, and it bent the wrong way for a day: both axes of
        /// the derivative frame came out negated, which is the map turned
        /// half a turn about the normal.
        ///
        /// Both axes, because one of them cannot tell a frame that is
        /// negated from a frame whose axes are swapped.
        #[test]
        fn a_bump_leans_the_normal_the_way_its_channels_say() {
            let Some(mut renderer) = pollster::block_on(Renderer::offscreen(WIDE, TALL)) else {
                eprintln!("no adapter here, so nothing was drawn");
                return;
            };

            let floor = renderer.add_mesh(&MeshData::plane());
            let along_u = leaning(&mut renderer, 230, 128);
            let against_u = leaning(&mut renderer, 26, 128);
            let along_v = leaning(&mut renderer, 128, 230);
            let against_v = leaning(&mut renderer, 128, 26);

            // where the light travels, so each of these is up and off
            // toward the far end of one axis of the surface
            let over_u = vec3(-1.0, -0.8, 0.0).normalize();
            let over_v = vec3(0.0, -0.8, -1.0).normalize();

            let flat = brightness(&floor_with(&mut renderer, floor, TextureId::FLAT, over_u));
            let into_u = brightness(&floor_with(&mut renderer, floor, along_u, over_u));
            let out_of_u = brightness(&floor_with(&mut renderer, floor, against_u, over_u));
            let into_v = brightness(&floor_with(&mut renderer, floor, along_v, over_v));
            let out_of_v = brightness(&floor_with(&mut renderer, floor, against_v, over_v));

            assert!(
                into_u > flat + MARGIN,
                "leaning along u into the sun read {} against {} flat",
                into_u,
                flat
            );
            assert!(
                out_of_u + MARGIN < flat,
                "leaning along u away from it read {} against {} flat",
                out_of_u,
                flat
            );
            assert!(
                into_v > flat + MARGIN,
                "leaning along v into the sun read {} against {} flat",
                into_v,
                flat
            );
            assert!(
                out_of_v + MARGIN < flat,
                "leaning along v away from it read {} against {} flat",
                out_of_v,
                flat
            );
        }

        /// Spec 0110: a uv that does not change across the screen leaves a
        /// tangent frame of nothing, and the normal is left as it was.
        ///
        /// **Without the guard this is not a flat floor but a NaN.** Both
        /// axes of the frame come out as zero vectors and their lengths with
        /// them, so the scaling is an inverse square root of nought: the
        /// bend is zero times infinity in two channels, and the sum that
        /// reaches `normalize` is not a direction at all.
        #[test]
        fn a_surface_whose_uv_never_changes_is_left_alone() {
            let Some(mut renderer) = pollster::block_on(Renderer::offscreen(WIDE, TALL)) else {
                eprintln!("no adapter here, so nothing was drawn");
                return;
            };

            let up = [0.0, 1.0, 0.0];
            let corners = [
                [-0.5, 0.0, 0.5],
                [0.5, 0.0, 0.5],
                [0.5, 0.0, -0.5],
                [-0.5, 0.0, -0.5],
            ];
            let still = renderer.add_mesh(&MeshData::new(
                corners
                    .iter()
                    .map(|at| blitzkit::mesh::Vertex::new(*at, up, [0.0, 0.0]))
                    .collect(),
                vec![0, 1, 2, 0, 2, 3],
            ));
            let ordinary = renderer.add_mesh(&MeshData::plane());
            let bump = leaning(&mut renderer, 230, 230);
            let sun = vec3(-1.0, -0.8, 0.0).normalize();

            let bent = floor_with(&mut renderer, still, bump, sun);
            let left = floor_with(&mut renderer, still, TextureId::FLAT, sun);
            let plain = floor_with(&mut renderer, ordinary, TextureId::FLAT, sun);

            assert_eq!(
                blitzkit::picture::how_far_apart(&bent, &left),
                0.0,
                "a bump moved the light on a surface whose uv never changes"
            );
            assert_eq!(
                blitzkit::picture::how_far_apart(&left, &plain),
                0.0,
                "the still floor is not the plain one, so neither is the test above"
            );
        }
    }
}

/// Spec 0144: a surface whose picture does not lie in its own plane.
mod relief {
    pub mod tests {
        use super::super::*;

        /// How big the floor is, in metres.
        ///
        /// **Small, because the shift is in metres and the texture is in
        /// uv.** One unit of u is this wide, so a relief of half a metre on
        /// a floor of two moves the reading by up to a quarter of the
        /// picture. On the 200 metre floor the bump tests use it would move
        /// it by a quarter of a per cent, which is a test that passes on
        /// rounding.
        const FLOOR: f32 = 2.0;

        /// How deep the height field runs, in metres.
        /// How deep the height field runs, in metres.
        ///
        /// **Deep against the floor on purpose.** A quarter of this is a
        /// shift of a quarter of the picture, and the picture is two
        /// texels: at a tenth of it the whole march moves less than one
        /// texel and the frame does not change at all. Measured, 2026-12-09:
        /// a tenth reads 0.2902 against 0.2886 flat, which is noise in the
        /// boundary's filtering, and this reads 0.2792.
        const DEEP: f32 = 0.5;

        /// A floor that is black over the half of u where the height field
        /// stands high, and white over the half where it has fallen away.
        ///
        /// Two texels and not two hundred: what is being asked is where the
        /// boundary between them lands, and a boundary is as sharp either
        /// way.
        fn split(renderer: &mut Renderer) -> TextureId {
            renderer.add_texture(&blitzkit::texture::TextureData::from_pixels(
                2,
                1,
                vec![0, 0, 0, 255, 255, 255, 255, 255],
            ))
        }

        /// The same split as a height: the black half is the top of the
        /// field and the white half is the bottom of it.
        ///
        /// **Flat in red and green**, so spec 0110 leaves the normal alone
        /// and every level that moves in the frame moved because the
        /// picture was read somewhere else, not because the light was.
        fn steps(renderer: &mut Renderer) -> TextureId {
            renderer.add_texture(&blitzkit::texture::TextureData::from_pixels(
                2,
                1,
                vec![128, 128, 255, 255, 128, 128, 255, 0],
            ))
        }

        /// Draws that floor from off to one side along u, at `relief`
        /// metres of depth.
        fn floor_at(renderer: &mut Renderer, relief: f32) -> Picture {
            let mesh = renderer.add_mesh(&MeshData::plane());
            let face = split(renderer);
            let height = steps(renderer);
            let mut scene = Scene::new();

            scene.light.direction = vec3(0.0, -1.0, 0.0);
            scene.push_in_relief(
                mesh,
                face,
                height,
                &Transform::at(Vec3::ZERO).with_scale(vec3(FLOOR, 1.0, FLOOR)),
                vec4(1.0, 1.0, 1.0, 1.0),
                0.0,
                // the shininess above is nought, so no highlight is drawn
                // whatever this says
                1.0,
                relief,
                // no glow, so the frame is the picture and nothing else
                0.0,
            );

            let mut camera = Camera::new();

            // off along +u and low, so the ray crosses the field at a slant
            // and has a long way to travel through it
            camera.position = vec3(1.9, 0.75, 0.0);
            camera.look_at(Vec3::ZERO);
            renderer.set_camera(camera);

            renderer.picture(&scene, &Geometry::new(), &TextRenderer::new())
        }

        /// What share of the frame is nearer white than black.
        fn pale(picture: &Picture) -> f32 {
            let pixels = picture.pixels.as_chunks::<4>().0;
            let bright = pixels.iter().filter(|p| p[0] > 128).count();

            bright as f32 / pixels.len().max(1) as f32
        }

        /// Spec 0144: depth in a bump map moves where a slanted ray reads
        /// the picture, and a normal map cannot.
        ///
        /// **The one thing that tells a relief map from a bump map.** Spec
        /// 0110 bends the light and leaves the picture exactly where the
        /// quad put it, so a painted dome slides with the surface instead
        /// of against it. Jake, of xanadu's foam, 2026-12-09: *bubbles
        /// still look like texture on the water without their own volume.*
        ///
        /// Measured 2026-12-09: 0.28859 of the frame is the low half with
        /// the two in one plane and 0.27917 with half a metre of depth
        /// between them, a shift of just under a point of the frame. The
        /// bar is half of that, which is a long way above the control:
        /// asked for no relief twice this reads 0.28859 both times, to
        /// every digit it prints.
        ///
        /// It is not a point because the shift is small. It is a point
        /// because a repeating picture of two texels cannot show a shift
        /// of more than half a texel without wrapping round to where it
        /// started, which is what a bigger number here measures.
        ///
        /// Looked at from the near side of the high half, the high half
        /// stands over the low one and hides some of it, so there is less
        /// of the pale half in the frame than when the two lie in one
        /// plane. With no relief at all the frame must be the one the
        /// engine has always drawn.
        #[test]
        fn depth_in_a_bump_map_moves_where_a_slanted_ray_reads_a_picture() {
            let Some(mut renderer) = pollster::block_on(Renderer::offscreen(WIDE, TALL)) else {
                eprintln!("no adapter here, so nothing was drawn");
                return;
            };

            let flat = pale(&floor_at(&mut renderer, 0.0));
            let deep = pale(&floor_at(&mut renderer, DEEP));

            assert!(
                flat > 0.05 && flat < 0.95,
                "the instrument needs both halves in shot, and it read {}",
                flat
            );
            assert!(
                deep + 0.005 < flat,
                "a floor with {} m of relief showed {} of its low half \
                 against {} with none, so the ray read the picture in the \
                 same place either way",
                DEEP,
                deep,
                flat
            );
        }
    }
}
