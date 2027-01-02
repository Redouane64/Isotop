// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Every backend must pass these. A new renderer is done when it does.

use assets::{Asset, Assets, Model, Name, Point, Skin, Source, Stamp};
use debug_shapes::Shape;
use game_client::model;
use game_client::scene::{Figure, Scene, camera};
use game_client::wireframe::Wireframe;
use game_shared::gait::IDLE;
use glam::{Mat4, Vec3};
use map_api::Brush;
use modules::assemble;
use physics_api::Pose;
use render_api::*;
use std::collections::{HashMap, HashSet};
use std::f32::consts::PI;
use std::io::Write;
use std::process::Command;
use std::time::{Duration, Instant};

const TARGET: Target = Target::Offscreen {
    width: 640,
    height: 360,
};

fn open(name: Option<&str>) -> Result<Box<dyn Renderer>, RenderError> {
    let mut registry = assemble(isotope_editor::MODULES).unwrap();
    registry.take::<Renderers>().unwrap().open(name, TARGET)
}

/// On Windows, OpenGL only draws to windows, and tests have none.
fn backends() -> impl Iterator<Item = Backend> {
    let mut registry = assemble(isotope_editor::MODULES).unwrap();
    let renderers = registry.take::<Renderers>().unwrap().0;
    renderers
        .into_iter()
        .filter(|b| b.name != "gl" || !cfg!(windows))
}

/// Seen from above, so that the whole map is in the picture.
const YARD: &[u8] = b"isotope-map 1
ambient 54 58 68
light at -2 -1 4 color 255 236 205 brightness 1.8 radius 14
light at 3 2 3 color 150 190 255 brightness 1.5 radius 8
spawn at 0 0 0
box min -5 -5 -0.5 max 5 5 0 texture tiles
box min -5 4.5 0 max 5 5 2 texture bricks
box min 4.5 -5 0 max 5 4.5 2 texture metal
box min 0 0 0 max 1.2 1.2 1.2 texture crate fit turn 28
wedge min -4 1 0 max -1 3 1.5 texture concrete rises +x";

fn load(renderer: &mut dyn Renderer, map: &[u8]) -> Scene {
    let map = (map_text::FORMAT.parse)(map).unwrap();
    let assets = assets::Assets::new(vec![], Default::default(), None);
    Scene::load(renderer, &map, &assets).unwrap()
}

/// Where a player would stand. Walls and floor reach behind the camera.
fn inside() -> Camera {
    camera(Vec3::new(-7.0, -4.0, 1.7), 0.5, -0.08)
}

/// Apple's software renderer loses parts of large triangles that it has to
/// clip: those that reach behind the camera, and some that reach far out of the
/// picture. Only virtual Macs without a graphics card use it, such as GitHub's.
fn clips_wrongly(info: &Info) -> bool {
    cfg!(target_os = "macos") && info.device.starts_with("Apple Software Renderer")
}

fn draw(renderer: &mut dyn Renderer, camera: Camera, draws: &[Draw]) -> Result<(), RenderError> {
    renderer.render(&Frame {
        camera,
        area: None,
        clear: [0.0; 3],
        sky: None,
        fog: None,
        draws,
        sprites: &[],
        overlay: &Overlay::default(),
        lights: &[],
    })
}

fn draw_map(renderer: &mut dyn Renderer, map: &[u8], camera: Camera) -> Image {
    let scene = load(renderer, map);
    let figure = Figure {
        position: Vec3::new(-3.0, -3.0, 0.0),
        yaw: 2.5,
        pitch: 0.0,
        ducked: false,
        animations: vec![IDLE],
        acting: Vec::new(),
        item: None,
        limp: None,
    };
    let posed = scene.pose(&[figure], None);
    // Drawing at another size first must leave no trace.
    renderer.resize(64, 64).unwrap();
    draw(
        renderer,
        camera,
        &scene.draws(None, &[], &[], Duration::ZERO),
    )
    .unwrap();
    renderer.resize(640, 360).unwrap();
    draw(
        renderer,
        camera,
        &scene.draws(None, &posed, &[], Duration::ZERO),
    )
    .unwrap();
    renderer.present().unwrap();
    renderer.capture().unwrap()
}

#[test]
fn a_camera_can_fill_a_part_of_the_picture() {
    let view = camera(Vec3::new(0.0, -5.0, 1.7), PI / 2.0, 0.0);
    for backend in backends() {
        let mut renderer = open(Some(backend.name)).unwrap();
        let scene = load(renderer.as_mut(), PANELS.as_bytes());
        let sky = sky(renderer.as_mut());
        let draws = scene.draws(None, &[], &[], Duration::ZERO);
        let mut picture = |[width, height]: [u32; 2], area| {
            renderer.resize(width, height).unwrap();
            let frame = Frame {
                camera: view,
                area,
                clear: [1.0, 0.0, 1.0],
                sky: Some(sky),
                fog: None,
                draws: &draws,
                sprites: &[],
                overlay: &Overlay::default(),
                lights: &[],
            };
            renderer.render(&frame).unwrap();
            renderer.capture().unwrap()
        };
        let small = picture([200, 120], None);
        let large = picture([320, 240], Some([90, 40, 290, 160]));
        let (small, large) = [&small, &large].map(|i| i.rgba.as_chunks::<4>().0).into();
        let mut off = 0;
        for (i, pixel) in large.iter().enumerate() {
            let (x, y) = (i % 320, i / 320);
            if (90..290).contains(&x) && (40..160).contains(&y) {
                let expected = small[(y - 40) * 200 + x - 90];
                off += usize::from((0..3).any(|c| pixel[c].abs_diff(expected[c]) > 8));
            } else {
                assert_eq!(*pixel, [255, 0, 255, 255], "{}: {x} {y}", backend.name);
            }
        }
        assert!(off < 100, "{}: {off} pixels differ", backend.name);
        // One that is not in the picture is no reason to fail.
        picture([32, 32], Some([500, 7, 3, 900]));
    }
}

#[test]
fn shapes_of_entities_are_drawn_where_they_moved() {
    // Everything fits in the picture, for the sake of `clips_wrongly`.
    let map = b"isotope-map 1
ambient 255 255 255
spawn at 0 0 0
entity door name door
box min 3 -3 -1.8 max 4 3 1.8 texture crate entity door
box min 8 -9 -5 max 9 9 5 texture metal";
    for backend in backends() {
        let mut renderer = open(Some(backend.name)).unwrap();
        let scene = load(renderer.as_mut(), map);
        let mut picture = |movers: &[Pose]| {
            let draws = scene.draws(None, &[], movers, Duration::ZERO);
            draw(renderer.as_mut(), camera(Vec3::ZERO, 0.0, 0.0), &draws).unwrap();
            renderer.capture().unwrap()
        };
        let closed = picture(&[]);
        // Not every driver draws the same frame twice without any difference.
        let percent = difference(&closed, &picture(&[Pose::HOME]));
        assert!(percent < 0.5, "{}: {percent}% differs", backend.name);
        let open = picture(&[(Vec3::Z * 20.0).into()]);
        let percent = difference(&closed, &open);
        assert!(percent > 50.0, "{}: only {percent}% changed", backend.name);
        // Both show the wall.
        let percent = difference(&open, &picture(&[(Vec3::Y * 20.0).into()]));
        assert!(percent < 0.5, "{}: {percent}% differs", backend.name);
    }
}

#[test]
fn backends_draw_the_same_picture() {
    let room = content::map("room").unwrap();
    let above = camera(Vec3::new(-7.0, -7.0, 7.0), 0.785, -0.65);
    for (name, map, camera) in [("room", room, inside()), ("yard", YARD, above)] {
        let mut soft = open(Some("soft")).unwrap();
        let reference = draw_map(soft.as_mut(), map, camera);
        let reference = reference.rgba.as_chunks::<4>().0;
        let distinct: HashSet<_> = reference.iter().collect();
        assert!(
            distinct.len() > 1000,
            "the reference picture of the {name} is nearly blank"
        );
        for backend in backends() {
            let mut renderer = open(Some(backend.name)).unwrap();
            let info = renderer.info();
            let image = draw_map(renderer.as_mut(), map, camera);
            let pixels = image.rgba.as_chunks::<4>().0.iter().zip(reference);
            let off = pixels
                .filter(|(a, b)| a.iter().zip(b.iter()).any(|(a, b)| a.abs_diff(*b) > 8))
                .count();
            let percent = off as f64 / (640.0 * 360.0) * 100.0;
            let mut report = format!(
                "{} ({}): {percent:.3}% of pixels differ visibly in the {name}\n",
                backend.name, info.device
            );
            let excused = name == "room" && clips_wrongly(&info);
            if excused && percent >= 0.5 {
                report = format!("NOT CHECKED, because this driver clips wrongly: {report}");
            }
            // Unlike `println`, this is visible although the test passes.
            std::io::stderr().write_all(report.as_bytes()).unwrap();
            assert!(
                excused || percent < 0.5,
                "{} differs in {percent:.2}% of pixels in the {name}",
                backend.name
            );
        }
    }
}

/// Files by name.
struct Files(HashMap<&'static str, Vec<u8>>);

impl Source for Files {
    fn read(&self, name: &Name, _: usize) -> Result<Vec<u8>, assets::Error> {
        let file = self.0.get(name.as_str()).cloned();
        file.ok_or(assets::Error::Missing)
    }

    fn stamp(&self, _: &Name) -> Option<Stamp> {
        None
    }
}

/// Of any size and with every alpha: colored rings that fade out.
fn rings(width: u32, height: u32) -> Vec<u8> {
    let pixels = (0..width * height).flat_map(|i| {
        let (x, y) = ((i % width) as f32, (i / width) as f32);
        let (x, y) = (x / width as f32 - 0.5, y / height as f32 - 0.5);
        let ring = (x.hypot(y) * 40.0).sin() * 0.5 + 0.5;
        let color = [ring, 1.0 - ring, x + 0.5, (1.4 - 2.0 * x.hypot(y)).min(1.0)];
        color.map(|c| (c * 255.0) as u8)
    });
    png(width, height, &pixels.collect::<Vec<_>>())
}

fn png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(rgba).unwrap();
    writer.finish().unwrap();
    file
}

/// Draws a map whose materials and textures are in `files`.
fn draw_with(
    backend: &str,
    map: &str,
    files: &[(&'static str, Vec<u8>)],
    camera: Camera,
    (movers, time): (&[Pose], Duration),
) -> Image {
    let mut registry = assemble(isotope_editor::MODULES).unwrap();
    let files = Files(files.iter().cloned().collect());
    let importers = registry.take().unwrap();
    let assets = Assets::new(vec![Box::new(files)], importers, None);
    let map = (map_text::FORMAT.parse)(map.as_bytes()).unwrap();
    let mut renderer = open(Some(backend)).unwrap();
    let scene = Scene::load(renderer.as_mut(), &map, &assets).unwrap();
    // The second frame must not see what the first one left.
    for _ in 0..2 {
        let frame = Frame {
            camera,
            area: None,
            clear: [0.0; 3],
            sky: None,
            fog: scene.fog(camera.position),
            draws: &scene.draws(None, &[], movers, time),
            sprites: &[],
            overlay: &Overlay::default(),
            lights: &[],
        };
        renderer.render(&frame).unwrap();
    }
    renderer.capture().unwrap()
}

/// How many percent of the pixels differ visibly.
fn difference(a: &Image, b: &Image) -> f64 {
    let (a, b) = (a.rgba.as_chunks::<4>().0, b.rgba.as_chunks::<4>().0);
    assert_eq!(a.len(), b.len());
    let differs = |(a, b): &(&[u8; 4], &[u8; 4])| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 8);
    a.iter().zip(b).filter(differs).count() as f64 / a.len() as f64 * 100.0
}

/// A panel with the material `panel`, in front of others that show through.
/// Nothing reaches behind the camera, for the sake of `clips_wrongly`.
const PANELS: &str = "isotope-map 1
ambient 60 60 70
light at 0 -4 3 brightness 1.5 radius 12
spawn at 0 -5 0
box min -6 -2 -0.5 max 6 6 0 texture tiles
box min -6 4 0 max 6 4.5 5 texture bricks
box min -2 0 0.5 max 1 0.2 3.5 texture panel
box min -1 1 0.2 max 2 1.2 3 texture panel tile 0.7
box min 0 2 0 max 3 2.2 2.5 texture crate turn 10";

#[test]
fn backends_draw_models_the_same() {
    let mut registry = assemble(isotope_editor::MODULES).unwrap();
    let file = include_bytes!("../../../test-files/models/drum.glb");
    let model = model_gltf::import(file, &registry.take().unwrap()).unwrap();
    let mut first: Option<Image> = None;
    for backend in backends() {
        let mut renderer = open(Some(backend.name)).unwrap();
        let bones = model::still(&model);
        let draws = model::draws(renderer.as_mut(), &model, &bones).unwrap();
        let camera = model::camera(&model, 2.2, -0.35);
        draw(renderer.as_mut(), camera, &draws).unwrap();
        let picture = renderer.capture().unwrap();
        let pixels = picture.rgba.as_chunks::<4>().0;
        let is_drawn = |x: usize, y: usize| pixels[y * 640 + x][..3] != [0; 3];
        assert!(is_drawn(320, 180), "{}: nothing is there", backend.name);
        // The whole model is in the picture, and nearly fills it.
        assert!(!(0..640).any(|x| is_drawn(x, 0) || is_drawn(x, 359)));
        assert!((0..640).any(|x| is_drawn(x, 60)) && (0..640).any(|x| is_drawn(x, 300)));
        if let Some(first) = &first {
            let percent = difference(first, &picture);
            assert!(percent < 0.5, "{}: {percent}% differs", backend.name);
        }
        first.get_or_insert(picture);
    }
}

#[test]
fn backends_add_colors_and_glow_the_same() {
    let mut white = Model::placeholder();
    white.textures = vec![assets::Texture::new(1, 1, vec![255; 4]).unwrap()];
    let light = ModelLight {
        towards: Vec3::Z,
        shadow: Vec3::splat(0.5),
        direct: Vec3::ZERO,
    };
    let (half, clear) = ([1.0, 0.5, 0.0, 1.0], [1.0, 1.0, 1.0, 0.4]);
    let glow = Vec3::new(0.25, 0.25, 9.0);
    // In front of blue, and with half of it as fog in the last one.
    let (blended, cut_out) = (Transparency::Blended, Transparency::CutOut);
    let cases = [
        (half, Vec3::ZERO, Transparency::None, [128, 64, 0]),
        (half, glow, Transparency::None, [191, 128, 255]),
        (clear, glow, Transparency::None, [191, 191, 255]),
        (clear, Vec3::ZERO, blended, [51, 51, 204]),
        (clear, glow, cut_out, [0, 0, 255]),
        ([1.0; 4], Vec3::ZERO, cut_out, [128; 3]),
        (half, glow, Transparency::None, [96, 64, 255]),
    ];
    for backend in backends() {
        let mut renderer = open(Some(backend.name)).unwrap();
        let bones = model::still(&white);
        let mut one = model::draws(renderer.as_mut(), &white, &bones).unwrap()[0];
        let albedo = match one.material {
            Material::Model { albedo, .. } => albedo,
            _ => unreachable!(),
        };
        for (i, (color, glow, transparency, expected)) in cases.into_iter().enumerate() {
            one.material = Material::Model {
                albedo,
                color,
                glow,
                glow_map: None,
                both_sides: false,
                transparency,
                light,
            };
            let fog = Fog {
                color: [0.0, 0.0, 1.0],
                near: 0.5,
                end: 1e6,
            };
            renderer
                .render(&Frame {
                    camera: model::camera(&white, 0.0, 0.0),
                    area: None,
                    clear: [0.0, 0.0, 1.0],
                    sky: None,
                    fog: (i == cases.len() - 1).then_some(fog),
                    draws: &[one],
                    sprites: &[],
                    overlay: &Overlay::default(),
                    lights: &[],
                })
                .unwrap();
            let image = renderer.capture().unwrap();
            let [r, g, b, _] = image.rgba.as_chunks::<4>().0[180 * 640 + 320];
            let near = [r, g, b].into_iter().zip(expected);
            assert!(
                near.into_iter().all(|(a, b)| a.abs_diff(b) <= 2),
                "{}: {:?} instead of {expected:?} in {i}",
                backend.name,
                [r, g, b]
            );
        }
    }
}

/// A square of 2 m around the origin that shows its front to the south. Its picture is
/// upright there.
fn square() -> [ModelVertex; 4] {
    [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].map(|[x, z]| ModelVertex {
        position: [x, 0.0, z],
        normal: [0.0, -1.0, 0.0],
        uv: [(x + 1.0) / 2.0, (1.0 - z) / 2.0],
        bones: [0; 4],
        weights: [u16::MAX, 0, 0, 0],
    })
}

fn add_square(renderer: &mut dyn Renderer, colors: &[[u8; 4]]) -> MeshId {
    let data = ModelMeshData {
        vertices: &square(),
        colors,
        indices: &[0, 1, 2, 0, 2, 3],
    };
    renderer.create_model_mesh(&data).unwrap()
}

/// A row of pixels.
fn add_row(renderer: &mut dyn Renderer, pixels: &[[u8; 4]]) -> TextureId {
    let data = TextureData {
        width: pixels.len() as u32,
        height: 1,
        rgba: pixels.as_flattened(),
        wrap: Wrap::Clamp,
        has_smaller: false,
    };
    renderer.create_texture(&data).unwrap()
}

/// What shows an albedo as it is.
const BRIGHT: ModelLight = ModelLight {
    towards: Vec3::Z,
    shadow: Vec3::ONE,
    direct: Vec3::ZERO,
};
const UNLIT: ModelLight = ModelLight {
    shadow: Vec3::ZERO,
    ..BRIGHT
};

fn plain(albedo: TextureId, light: ModelLight) -> Material {
    Material::Model {
        albedo,
        color: [1.0; 4],
        glow: Vec3::ZERO,
        glow_map: None,
        both_sides: false,
        transparency: Transparency::None,
        light,
    }
}

fn one(mesh: MeshId, material: Material) -> Draw<'static> {
    Draw {
        mesh,
        transform: Mat4::IDENTITY,
        material,
        bones: &[Mat4::IDENTITY],
        vertices: &[],
        lights: 1,
    }
}

/// 120 x 120 pixels in front of blue. Every second one shows what the first one left behind.
fn small_picture(
    renderer: &mut dyn Renderer,
    camera: Camera,
    draws: &[Draw],
    lights: &[Light],
) -> Image {
    renderer.resize(120, 120).unwrap();
    for _ in 0..2 {
        let frame = Frame {
            camera,
            area: None,
            clear: [0.0, 0.0, 1.0],
            sky: None,
            fog: None,
            draws,
            sprites: &[],
            overlay: &Overlay::default(),
            lights,
        };
        renderer.render(&frame).unwrap();
    }
    renderer.capture().unwrap()
}

/// Three metres in front of a square, or behind it.
fn towards_square(is_behind: bool) -> Camera {
    let side = if is_behind { 1.0 } else { -1.0 };
    camera(Vec3::Y * 3.0 * side, -side * PI / 2.0, 0.0)
}

const BLUE: [u8; 3] = [0, 0, 255];

/// Fails unless the picture has this color at a place from 0 to 1.
fn expect_color(image: &Image, [x, y]: [f32; 2], expected: [u8; 3], what: &str) {
    let at = |share: f32, size: u32| (share * size as f32) as usize;
    let i = at(y, image.height) * image.width as usize + at(x, image.width);
    let found = image.rgba.as_chunks::<4>().0[i];
    let near = found.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 4);
    assert!(near, "{what}: {found:?} instead of {expected:?}");
}

#[test]
fn backends_draw_colors_of_points_the_same() {
    let model = Model::placeholder();
    let points = &model.meshes[0].points;
    let vertices: Vec<_> = points
        .iter()
        .map(|point| ModelVertex {
            position: point.position,
            normal: point.normal,
            uv: point.uv,
            ..square()[0]
        })
        .collect();
    // Another one at each corner of the box, which fades out towards the ground.
    let colors: Vec<_> = points
        .iter()
        .map(|point| {
            let [x, y, z] = point.position.map(|p| if p > 0.1 { 255 } else { 0 });
            [x, y, 255 - x / 2, z]
        })
        .collect();
    let indices = model.meshes[0].triangles.as_flattened();
    let (red, green) = ([255, 0, 0, 255], [0, 255, 0, 0]);
    let mut references = Vec::new();
    for backend in backends() {
        let mut renderer = open(Some(backend.name)).unwrap();
        let renderer = renderer.as_mut();
        let albedo = add_row(renderer, &[[255; 4]]);
        let mut mesh = |colors| {
            let data = ModelMeshData {
                vertices: &vertices,
                colors,
                indices,
            };
            renderer.create_model_mesh(&data).unwrap()
        };
        let (white, colored) = (mesh(&[]), mesh(&colors));
        let flat = add_square(renderer, &[red, green, green, red]);
        for (i, transparency) in [
            Transparency::None,
            Transparency::CutOut,
            Transparency::Blended,
        ]
        .into_iter()
        .enumerate()
        {
            let what = format!("{} {transparency:?}", backend.name);
            let mut material = plain(albedo, BRIGHT);
            if let Material::Model {
                transparency: of, ..
            } = &mut material
            {
                *of = transparency;
            }
            let view = model::camera(&model, 2.2, -0.35);
            let mut picture = |mesh| small_picture(renderer, view, &[one(mesh, material)], &[]);
            let (white, colored) = (picture(white), picture(colored));
            let percent = difference(&white, &colored);
            assert!(percent > 10.0, "{what}: colors change only {percent}%");
            if references.len() == i {
                references.push(colored.clone());
            }
            let percent = difference(&references[i], &colored);
            assert!(percent < 0.5, "{what}: {percent:.3}% differs");

            // From red to green, which is clear.
            let image = small_picture(renderer, towards_square(false), &[one(flat, material)], &[]);
            expect_color(&image, [0.02, 0.5], BLUE, &what);
            let (middle, right) = match transparency {
                Transparency::None => ([128, 128, 0], [64, 191, 0]),
                Transparency::CutOut => ([133, 122, 0], BLUE),
                Transparency::Blended => ([64, 64, 128], [16, 48, 191]),
            };
            // The square fills a part of the picture that depends on the field of view.
            let half = 1.0 / (3.0 * (towards_square(false).fov_y / 2.0).tan()) / 2.0;
            // Just left of the middle, because what is cut out starts there.
            let left = if transparency == Transparency::CutOut {
                0.04
            } else {
                0.0
            };
            expect_color(&image, [0.5 - left * half, 0.5], middle, &what);
            expect_color(&image, [0.5 + half / 2.0, 0.5], right, &what);
        }
    }
}

#[test]
fn a_glow_picture_shows_in_the_dark() {
    let mut reference = None;
    for backend in backends() {
        let mut renderer = open(Some(backend.name)).unwrap();
        let renderer = renderer.as_mut();
        let albedo = add_row(renderer, &[[90, 200, 90, 255]]);
        // Its alpha means nothing.
        let windows = add_row(renderer, &[[0, 0, 0, 255], [255, 255, 255, 0]]);
        let mesh = add_square(renderer, &[]);
        let glows = |map| {
            let mut material = plain(albedo, UNLIT);
            if let Material::Model { glow, glow_map, .. } = &mut material {
                (*glow, *glow_map) = (Vec3::new(1.0, 0.5, 0.0), map);
            }
            material
        };
        let shifted =
            |z: f32| Mat4::from_translation(Vec3::Z * z) * Mat4::from_scale(Vec3::splat(0.5));
        // The picture of one draw does not stay for the next.
        let draws = [(0.6, Some(windows)), (-0.6, None)].map(|(z, map)| Draw {
            transform: shifted(z),
            ..one(mesh, glows(map))
        });
        let image = small_picture(renderer, towards_square(false), &draws, &[]);
        let scale = 1.0 / (6.0 * (towards_square(false).fov_y / 2.0).tan());
        for (x, z, expected) in [
            (-0.35, 0.6, [0; 3]),
            (0.35, 0.6, [255, 128, 0]),
            (-0.35, -0.6, [255, 128, 0]),
            (0.35, -0.6, [255, 128, 0]),
        ] {
            let place = [0.5 + x * scale, 0.5 - z * scale];
            expect_color(&image, place, expected, backend.name);
        }
        let percent = difference(reference.get_or_insert(image.clone()), &image);
        assert!(percent < 0.5, "{}: {percent:.3}% differs", backend.name);
    }
}

#[test]
fn backs_have_the_light_of_their_side() {
    let turned = Mat4::from_rotation_z(PI);
    let mirror = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
    let lit = |y: f32| ModelLight {
        towards: Vec3::new(0.0, y, 0.6),
        shadow: Vec3::splat(0.1),
        direct: Vec3::splat(0.8),
    };
    let lamp = |y: f32| [all_around(Vec3::new(0.3, y, 0.2), Vec3::ONE * 3.0, 6.0)];
    let (none, near, far) = (vec![], lamp(1.5).to_vec(), lamp(-1.5).to_vec());
    // The back is seen from the north.
    let cases = [
        ("light on the back", lit(0.8), &none, 170..=255),
        ("light on the front", lit(-0.8), &none, 20..=60),
        ("a lamp at the back", UNLIT, &near, 100..=255),
        ("a lamp at the front", UNLIT, &far, 0..=0),
    ];
    for (name, light, lights, brightness) in cases {
        let mut reference = None;
        for backend in backends() {
            let what = format!("{} with {name}", backend.name);
            let mut renderer = open(Some(backend.name)).unwrap();
            let renderer = renderer.as_mut();
            let albedo = add_row(renderer, &[[255; 4]]);
            let mesh = add_square(renderer, &[]);
            let one_side = one(mesh, plain(albedo, light));
            let mut both = one_side;
            if let Material::Model { both_sides, .. } = &mut both.material {
                *both_sides = true;
            }
            let mut picture = |is_behind, draw: Draw, transform| {
                let draw = Draw { transform, ..draw };
                small_picture(renderer, towards_square(is_behind), &[draw], lights)
            };
            let home = Mat4::IDENTITY;
            let front_of_turned = picture(true, one_side, turned);
            let middle = front_of_turned.rgba.as_chunks::<4>().0[60 * 120 + 60][0];
            assert!(brightness.contains(&middle), "{what}: {middle}");
            let same = |picture: &Image, expected: &Image, which: &str| {
                let percent = difference(picture, expected);
                assert!(percent < 1.0, "{what}: {percent:.3}% differs {which}");
            };
            let back = picture(true, both, home);
            same(&back, &front_of_turned, "at the back");
            same(&back, reference.get_or_insert(back.clone()), "from soft");
            let front = picture(false, one_side, home);
            same(&picture(false, both, home), &front, "at the front");
            // A mirror swaps the sides of triangles, but not what faces the light.
            same(&picture(true, both, mirror), &back, "behind a mirror");
            same(&picture(false, both, mirror), &front, "in a mirror");

            let nothing = picture(true, one_side, home);
            let pixels = nothing.rgba.as_chunks::<4>().0;
            assert!(pixels.iter().all(|p| p[..3] == BLUE), "{what}");
            // The next draw has no backs again.
            let aside = Draw {
                transform: Mat4::from_translation(Vec3::Y * 0.5),
                ..one_side
            };
            let view = towards_square(true);
            let image = small_picture(renderer, view, &[both, aside], lights);
            let percent = difference(&image, &back);
            assert!(percent < 1.0, "{what}: {percent:.3}% differs with another");
        }
    }
}

#[test]
fn vertices_of_a_draw_keep_the_colors_of_the_mesh() {
    let small = square().map(|vertex| ModelVertex {
        position: vertex.position.map(|p| p * 0.4),
        ..vertex
    });
    let (red, white) = ([255, 0, 0], [255; 3]);
    for backend in backends() {
        let mut renderer = open(Some(backend.name)).unwrap();
        let renderer = renderer.as_mut();
        let albedo = add_row(renderer, &[[255; 4]]);
        let colored = add_square(renderer, &[[255, 0, 0, 255]; 4]);
        let uncolored = add_square(renderer, &[]);
        let scale = 1.0 / (6.0 * (towards_square(false).fov_y / 2.0).tan());
        // With vertices of their own and without, in every order of colors.
        let all = [
            (colored, true, red),
            (uncolored, true, white),
            (colored, false, red),
            (uncolored, false, white),
            (colored, true, red),
            (uncolored, false, white),
            (uncolored, true, white),
            (colored, false, red),
            (uncolored, true, white),
        ];
        let place = |i: usize| Vec3::new(i as f32 % 3.0 - 1.0, 0.0, (i / 3) as f32 - 1.0);
        let draws: Vec<_> = (0..)
            .zip(all)
            .map(|(i, (mesh, has_own, _))| {
                let size = if has_own { 1.0 } else { 0.4 };
                Draw {
                    transform: Mat4::from_translation(place(i))
                        * Mat4::from_scale(Vec3::splat(size)),
                    vertices: if has_own { &small } else { &[] },
                    ..one(mesh, plain(albedo, BRIGHT))
                }
            })
            .collect();
        let image = small_picture(renderer, towards_square(false), &draws, &[]);
        for (i, (.., expected)) in all.into_iter().enumerate() {
            let at = place(i) * scale;
            let what = format!("{} {i}", backend.name);
            expect_color(&image, [0.5 + at.x, 0.5 - at.z], expected, &what);
        }
    }
}

#[test]
fn only_meshes_with_colors_take_memory_for_them() {
    for backend in backends() {
        let mut renderer = open(Some(backend.name)).unwrap();
        let memory = |renderer: &mut dyn Renderer| {
            let mut recorder = measurements::Recorder::default();
            recorder.begin("test");
            draw(renderer, inside(), &[]).unwrap();
            recorder.pause();
            let counts = &recorder.frames()[0].counts;
            let meshes = counts.iter().find(|c| c.name == measurements::MESH_MEMORY);
            meshes.unwrap().value
        };
        let renderer = renderer.as_mut();
        add_square(renderer, &[]);
        // Four vertices of 44 bytes and 6 indices.
        assert_eq!(memory(renderer), 4 * 44 + 6 * 4, "{}", backend.name);
        let colored = add_square(renderer, &[[9; 4]; 4]);
        let both = 2 * (4 * 44 + 6 * 4) + 4 * 4;
        assert_eq!(memory(renderer), both, "{}", backend.name);
        renderer.destroy_mesh(colored);
        assert_eq!(memory(renderer), 4 * 44 + 6 * 4, "{}", backend.name);

        for count in [1, 3, 5] {
            let result = renderer.create_model_mesh(&ModelMeshData {
                vertices: &square(),
                colors: &vec![[255; 4]; count],
                indices: &[0, 1, 2],
            });
            assert!(matches!(result, Err(RenderError::InvalidData(_))));
        }
    }
}

/// A round column of 5,000 triangles that stands on the origin, 2 m high, and
/// bends all the way up.
fn column(bones: u8) -> (Model, Vec<Mat4>) {
    const SIDES: u32 = 20;
    const RINGS: u32 = 125;
    let (mut points, mut skins) = (Vec::new(), Vec::new());
    for ring in 0..=RINGS {
        let up = ring as f32 / RINGS as f32;
        // Between the middles of two bones, a point follows both.
        let along = (up * f32::from(bones) - 0.5).clamp(0.0, f32::from(bones - 1));
        let first = (along as u8).min(bones - 2);
        let second = ((along - f32::from(first)) * f32::from(Skin::WHOLE)) as u16;
        for side in 0..SIDES {
            let (y, x) = (side as f32 / SIDES as f32 * 2.0 * PI).sin_cos();
            points.push(Point {
                position: [x * 0.2, y * 0.2, up * 2.0],
                normal: [x, y, 0.0],
                uv: [side as f32 / SIDES as f32 * 4.0, up * 8.0],
            });
            skins.push(Skin {
                bones: [first, first + 1, 0, 0],
                weights: [Skin::WHOLE - second, second, 0, 0],
            });
        }
    }
    let triangles = (0..RINGS * SIDES).flat_map(|i| {
        let next = i / SIDES * SIDES + (i + 1) % SIDES;
        [[i, next, next + SIDES], [i, next + SIDES, i + SIDES]]
    });
    let mesh = assets::Mesh {
        material: "column".into(),
        texture: 0,
        transparency: assets::Transparency::None,
        look: assets::Look::PLAIN,
        glow_texture: None,
        both_sides: false,
        colors: Vec::new(),
        moving_look: None,
        points,
        skins,
        shapes: Vec::new(),
        triangles: triangles.collect(),
    };
    let mut registry = assemble(isotope_editor::MODULES).unwrap();
    let file = include_bytes!("../../../test-files/models/drum.glb");
    let drum = model_gltf::import(file, &registry.take().unwrap()).unwrap();
    let model = Model {
        meshes: vec![mesh],
        textures: drum.textures[..1].to_vec(),
        skeleton: None,
    };
    let length = 2.0 / f32::from(bones);
    let joint = |bone: u8| {
        let place = Vec3::Z * f32::from(bone) * length;
        let turn = Mat4::from_rotation_y(1.5 / f32::from(bones));
        Mat4::from_translation(place) * turn * Mat4::from_translation(-place)
    };
    let bent = (0..bones).scan(Mat4::IDENTITY, |bent, bone| {
        *bent *= joint(bone);
        Some(*bent)
    });
    (model, bent.collect())
}

#[test]
fn backends_bend_models_the_same() {
    let mut registry = assemble(isotope_editor::MODULES).unwrap();
    let file = include_bytes!("../../../test-files/models/plant.glb");
    let plant = model_gltf::import(file, &registry.take().unwrap()).unwrap();
    let skeleton = plant.skeleton.as_ref().unwrap();
    let sway = skeleton.animations.iter().find(|a| a.name == "sway");
    let sway = skeleton.matrices(sway, 0.25);
    let (column, bent) = column(MAX_BONES as u8);
    // Turning a model must not turn its light, nor stretching it bend that.
    let turned = Mat4::from_translation(Vec3::new(3.0, -2.0, 1.0))
        * Mat4::from_scale(Vec3::new(2.0, 0.7, 1.0))
        * Mat4::from_rotation_z(2.0);
    let mirrored = turned * Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
    for (name, model, bones, transform) in [
        ("plant", &plant, &sway, Mat4::IDENTITY),
        ("turned plant", &plant, &sway, turned),
        // Shows its triangles from behind, but the light must stay outside.
        ("mirrored plant", &plant, &sway, mirrored),
        ("column", &column, &bent, turned),
    ] {
        // The same shape without bones, and its light calculated on the CPU.
        let mut expected = model.clone();
        expected.skeleton = None;
        for mesh in &mut expected.meshes {
            let points = mesh.bent(bones, &[]);
            mesh.points = points.iter().map(|p| p.moved(&transform)).collect();
            mesh.skins.clear();
        }
        let camera = model::camera(&expected, 2.2, -0.35);
        let picture = |backend: &str, model: &Model, bones: &[Mat4], transform| {
            let mut renderer = open(Some(backend)).unwrap();
            let mut draws = model::draws(renderer.as_mut(), model, bones).unwrap();
            draws.iter_mut().for_each(|draw| draw.transform = transform);
            draw(renderer.as_mut(), camera, &draws).unwrap();
            (renderer.capture().unwrap(), renderer.info().device)
        };
        let still = [Mat4::IDENTITY; MAX_BONES];
        let (reference, _) = picture("soft", &expected, &still[..1], Mat4::IDENTITY);
        let (unbent, _) = picture("soft", model, &still, transform);
        let percent = difference(&unbent, &reference);
        assert!(percent > 2.0, "bones move only {percent}% of the {name}");
        for backend in backends() {
            let (image, device) = picture(backend.name, model, bones, transform);
            let percent = difference(&image, &reference);
            let report = format!(
                "{} ({device}): {percent:.3}% differs in the bent {name}\n",
                backend.name
            );
            std::io::stderr().write_all(report.as_bytes()).unwrap();
            assert!(percent < 0.5, "{report}");
        }
    }
}

/// Nothing of one draw may stay for the next, which has another shader or bones.
#[test]
fn backends_draw_models_between_maps_the_same() {
    let mut registry = assemble(isotope_editor::MODULES).unwrap();
    let file = include_bytes!("../../../test-files/models/plant.glb");
    let plant = model_gltf::import(file, &registry.take().unwrap()).unwrap();
    let sway = plant.skeleton.as_ref().unwrap();
    let sway = sway.matrices(sway.animations.first(), 0.25);
    let (column, bent) = column(MAX_BONES as u8);
    let view = camera(Vec3::new(0.0, -5.0, 1.7), PI / 2.0, 0.0);
    let mut pictures = backends().map(|backend| {
        let mut renderer = open(Some(backend.name)).unwrap();
        let renderer = renderer.as_mut();
        let scene = load(renderer, PANELS.as_bytes());
        let map = scene.draws(None, &[], &[], Duration::ZERO);
        let mut both = [
            model::draws(renderer, &column, &bent).unwrap(),
            model::draws(renderer, &plant, &sway).unwrap(),
        ];
        for (draws, x) in both.iter_mut().zip([-2.0, 2.0]) {
            let place = Mat4::from_translation(Vec3::new(x, -2.0, 0.0));
            draws.iter_mut().for_each(|draw| draw.transform = place);
        }
        draw(renderer, view, &map).unwrap();
        let empty = renderer.capture().unwrap();
        let [column, plant] = both;
        let all = [&column, &map[..], &plant].concat();
        draw(renderer, view, &all).unwrap();
        let image = renderer.capture().unwrap();
        let percent = difference(&image, &empty);
        assert!(percent > 2.0, "models cover only {percent}%");
        // The next picture shows nothing of them. Not every driver draws the
        // same frame twice without any difference.
        draw(renderer, view, &map).unwrap();
        let percent = difference(&renderer.capture().unwrap(), &empty);
        assert!(percent < 0.5, "{}: {percent}% differs", backend.name);
        (backend.name, renderer.info(), image)
    });
    let (_, _, first) = pictures.next().unwrap();
    for (name, info, image) in pictures {
        let percent = difference(&image, &first);
        assert!(
            percent < 0.5 || clips_wrongly(&info),
            "{name} ({}): {percent:.3}% differs",
            info.device
        );
    }
}

/// The points of a model as a renderer wants them, each moved by `change`.
fn changed(model: &Model, change: impl Fn(&Point) -> Point) -> Vec<ModelVertex> {
    let mesh = &model.meshes[0];
    let vertices = mesh.points.iter().zip(&mesh.skins).map(|(point, skin)| {
        let point = change(point);
        ModelVertex {
            position: point.position,
            normal: point.normal,
            uv: point.uv,
            bones: skin.bones,
            weights: skin.weights,
        }
    });
    vertices.collect()
}

/// The point further from the axis of the column, or nearer to it.
fn wider(point: &Point, by: f32) -> Point {
    let [x, y, z] = point.position;
    Point {
        position: [x * by, y * by, z],
        ..*point
    }
}

#[test]
fn backends_draw_vertices_of_a_draw_the_same() {
    let (model, bones) = column(MAX_BONES as u8);
    let (thin, thick) = (|p: &Point| wider(p, 0.4), |p: &Point| wider(p, 2.0));
    let shapes = [changed(&model, thin), changed(&model, thick), Vec::new()];
    // The same three shapes, each as a mesh of its own.
    let with_points = |change: fn(&Point) -> Point| {
        let mut model = model.clone();
        let points = &mut model.meshes[0].points;
        points.iter_mut().for_each(|p| *p = change(p));
        model
    };
    let models = [with_points(thin), with_points(thick), model.clone()];
    let view = camera(Vec3::new(0.0, -5.0, 1.7), PI / 2.0, -0.1);
    let place = |i: usize| Mat4::from_translation(Vec3::X * (i as f32 * 2.0 - 2.5));

    let mut soft = open(Some("soft")).unwrap();
    let mut picture = |models: [&Model; 3]| {
        let draws = models.into_iter().enumerate().map(|(i, model)| Draw {
            transform: place(i),
            ..model::draws(soft.as_mut(), model, &bones).unwrap()[0]
        });
        let draws: Vec<_> = draws.collect();
        draw(soft.as_mut(), view, &draws).unwrap();
        soft.capture().unwrap()
    };
    let expected = picture([&models[0], &models[1], &models[2]]);
    let unchanged = picture([&model; 3]);
    let percent = difference(&expected, &unchanged);
    assert!(percent > 2.0, "the shapes change only {percent}%");

    for backend in backends() {
        let mut renderer = open(Some(backend.name)).unwrap();
        let one = model::draws(renderer.as_mut(), &model, &bones).unwrap()[0];
        let mut check = |shapes: [&[ModelVertex]; 3], expected| {
            let mut draws = [one; 3];
            for (i, (draw, vertices)) in draws.iter_mut().zip(shapes).enumerate() {
                draw.transform = place(i);
                draw.vertices = vertices;
            }
            draw(renderer.as_mut(), view, &draws).unwrap();
            let percent = difference(&renderer.capture().unwrap(), expected);
            assert!(percent < 0.5, "{}: {percent:.3}% differs", backend.name);
        };
        check([&shapes[0], &shapes[1], &shapes[2]], &expected);
        // Nothing of them stays for the next frame.
        check([&[]; 3], &unchanged);
    }
}

#[test]
fn backends_draw_debugging_shapes_the_same() {
    // Lines in front of the wall, on it and behind it.
    let map = b"isotope-map 1
ambient 54 58 68
spawn at 0 0 0
box min 1 -6 -0.5 max 9 6 0 texture tiles
box min 5 -4 0 max 5.5 4 3 texture bricks";
    let view = camera(Vec3::Z * 1.5, 0.0, 0.0);
    let across = |x: f32, z: f32| Shape::line(Vec3::new(x, -9.0, z), Vec3::new(x, 9.0, z));
    let corners = (Vec3::new(5.0, -3.0, 0.0), Vec3::new(5.5, -1.0, 3.0));
    let shapes = [
        across(4.0, 2.0).color([255, 0, 0]),
        across(7.0, 1.2).color([0, 255, 0]),
        across(7.0, 1.0).color([0, 128, 255]).in_front(),
        across(5.0, 1.8).color([255, 255, 0]),
        Shape::sphere(Vec3::new(4.0, 1.5, 1.0), 0.5).color([255, 0, 255]),
        Shape::cuboid(corners.0, corners.1),
    ];
    let mut first: Option<Image> = None;
    for backend in backends() {
        let mut renderer = open(Some(backend.name)).unwrap();
        let scene = load(renderer.as_mut(), map);
        let mut wireframe = Wireframe::new(renderer.as_mut()).unwrap();
        let mut draws = scene.draws(None, &[], &[], Duration::ZERO);
        draws.extend(wireframe.draws(&view, 360.0, 640.0 / 360.0, shapes.iter()));
        draw(renderer.as_mut(), view, &draws).unwrap();
        let picture = renderer.capture().unwrap();
        // How many columns of a part of the picture have a color somewhere.
        let columns = |from: usize, to: usize, color: [u8; 3]| {
            let pixels = picture.rgba.as_chunks::<4>().0;
            let has = |x: &usize| (0..360).any(|y| pixels[y * 640 + x][..3] == color);
            (from..to).filter(has).count()
        };
        let seen = [[255, 0, 0], [0, 255, 0], [0, 128, 255], [255, 255, 0]]
            // Here is the wall, left of the white box.
            .map(|color| columns(200, 360, color));
        assert_eq!(seen, [160, 0, 160, 160], "{}", backend.name);
        // The wall ends where the line behind it can be seen.
        assert!(columns(0, 640, [0, 255, 0]) > 50, "{}", backend.name);
        if let Some(first) = &first {
            let percent = difference(first, &picture);
            assert!(percent < 0.5, "{}: {percent}% differs", backend.name);
        }
        first.get_or_insert(picture);
    }
}

/// Mesa can pretend to be as old as the oldest OpenGL we support. Other drivers
/// ignore this.
#[test]
#[cfg(target_os = "linux")]
fn models_water_and_sky_work_with_opengl_3_1() {
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "a_glow_picture_shows_in_the_dark",
            "backs_have_the_light_of_their_side",
            "backends_draw_colors_of_points_the_same",
            "vertices_of_a_draw_keep_the_colors_of_the_mesh",
            "backends_add_colors_and_glow_the_same",
            "backends_bend_models_the_same",
            "backends_draw_models_between_maps_the_same",
            "backends_draw_the_sky_the_same_behind_everything",
            "backends_draw_lights_that_move_the_same",
            "backends_draw_vertices_of_a_draw_the_same",
            "backends_draw_water_the_same_from_above_and_below",
            "glass_and_water_mix_in_the_right_order",
            "backends_draw_the_water_of_the_engine_the_same_and_see_through",
        ])
        .env("MESA_GL_VERSION_OVERRIDE", "3.1")
        .env("MESA_GLSL_VERSION_OVERRIDE", "140")
        .status();
    assert!(status.unwrap().success());
}

/// A dark room with everything that can get light: flat and curved shapes, one that has
/// turned, glass and water.
const DARK: &str = "isotope-map 1
ambient 12 12 16
spawn at 0 0 0
entity gate name gate
box min -5 -4 -0.5 max 5 4.5 0 texture concrete
box min -5 4 0 max 5 4.5 4 texture bricks
cylinder min -3 1 0 max -1 3 2.5 texture concrete
box min -0.5 0 0 max 0.5 1 1 texture crate entity gate
box min 1.5 1 0 max 3.5 1.1 2 texture pane
water min 1 -3 0 max 4 -1 0.3 texture tiles";

fn all_around(position: Vec3, color: Vec3, radius: f32) -> Light {
    Light {
        position,
        color,
        radius,
        beam: None,
    }
}

fn beam(from: Vec3, to: Vec3, color: Vec3) -> Light {
    Light {
        beam: Some(Beam {
            direction: (to - from).normalize(),
            edge: 0.9,
            full: 0.96,
        }),
        ..all_around(from, color, 14.0)
    }
}

/// One of each material in the dark, and a model whose transform is a mirror.
fn draw_dark(backend: &str, lights: &[Light], bits: u8) -> Image {
    let files = Files(HashMap::from([
        (
            "materials/pane.toml",
            b"texture = \"red\"\ntransparency = \"blended\"".to_vec(),
        ),
        ("textures/red.png", png(1, 1, &[200, 40, 40, 90])),
    ]));
    let mut registry = assemble(isotope_editor::MODULES).unwrap();
    let importers = registry.take().unwrap();
    let file = include_bytes!("../../../test-files/models/drum.glb");
    let model = model_gltf::import(file, &importers).unwrap();
    let assets = Assets::new(vec![Box::new(files)], importers, None);
    let map = (map_text::FORMAT.parse)(DARK.as_bytes()).unwrap();
    let mut renderer = open(Some(backend)).unwrap();
    let scene = Scene::load(renderer.as_mut(), &map, &assets).unwrap();
    let bones = model::still(&model);
    let drums = model::draws(renderer.as_mut(), &model, &bones).unwrap();
    let turned = Pose::from(Vec3::new(0.3, -1.0, 0.6));
    let moved = [turned];
    let mut draws = scene.draws(None, &[], &moved, Duration::ZERO);
    let place = Mat4::from_translation(Vec3::new(-2.5, -1.5, 0.0))
        * Mat4::from_rotation_z(0.7)
        * Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
    draws.extend(drums.iter().map(|drum| Draw {
        transform: place * drum.transform,
        ..*drum
    }));
    for draw in &mut draws {
        draw.lights = bits;
    }
    let frame = Frame {
        // Sees everything whole, for the sake of `clips_wrongly`.
        camera: camera(Vec3::new(-0.7, -10.0, 3.6), 1.5, -0.3),
        area: None,
        clear: [0.0; 3],
        sky: None,
        fog: None,
        lights,
        draws: &draws,
        sprites: &[],
        overlay: &Overlay::default(),
    };
    renderer.render(&frame).unwrap();
    renderer.capture().unwrap()
}

#[test]
fn backends_draw_lights_that_move_the_same() {
    let lamp = all_around(Vec3::new(0.5, -1.8, 2.0), Vec3::new(3.0, 2.2, 1.2), 7.0);
    let (from, to) = (Vec3::new(1.0, -5.0, 2.0), Vec3::new(-1.0, 3.0, 1.0));
    let spot = beam(from, to, Vec3::new(1.0, 2.0, 5.0));
    let many: Vec<Light> = (0..MAX_LIGHTS)
        .map(|i| {
            let color = Vec3::new((i % 3) as f32, (i % 2) as f32, 0.5) * 2.0;
            all_around(
                Vec3::new(i as f32 - 3.5, 1.0 - i as f32 * 0.5, 0.8),
                color,
                2.5,
            )
        })
        .collect();
    let dark = draw_dark("soft", &[], 0);
    for (name, lights, bits) in [
        ("a lamp", vec![lamp], 1),
        ("a spotlight", vec![spot], 1),
        ("the second of two", vec![lamp, spot], 2),
        ("as many as there can be", many, 255),
    ] {
        let reference = draw_dark("soft", &lights, bits);
        let percent = difference(&dark, &reference);
        assert!(percent > 5.0, "{name} changes only {percent}%");
        for backend in backends() {
            assert!(difference(&dark, &draw_dark(backend.name, &lights, 0)) < 0.5);
            let percent = difference(&draw_dark(backend.name, &lights, bits), &reference);
            let report = format!("{}: {percent:.3}% differs with {name}\n", backend.name);
            std::io::stderr().write_all(report.as_bytes()).unwrap();
            assert!(percent < 0.5, "{report}");
        }
    }
}

/// A lamp of a map and one that moves shine the same, apart from what surfaces pass on.
#[test]
fn a_light_that_moves_looks_like_one_of_the_map() {
    let map = "isotope-map 1\nspawn at 0 0 0\nambient 0 0 0
        box min -6 -6 -1 max 6 6 0 texture concrete";
    let lit = format!("{map}\nlight at 0 1 1.5 size 0 radius 9 brightness 3");
    let mut pictures = Vec::new();
    for (map, lights) in [
        (lit.as_str(), vec![]),
        (
            map,
            vec![all_around(Vec3::new(0.0, 1.0, 1.5), Vec3::splat(3.0), 9.0)],
        ),
    ] {
        let mut renderer = open(Some("soft")).unwrap();
        let scene = load(renderer.as_mut(), map.as_bytes());
        let mut draws = scene.draws(None, &[], &[], Duration::ZERO);
        draws.iter_mut().for_each(|draw| draw.lights = 1);
        let frame = Frame {
            camera: camera(Vec3::new(0.0, -5.0, 4.0), 1.57, -0.8),
            area: None,
            clear: [0.0; 3],
            sky: None,
            fog: None,
            lights: &lights,
            draws: &draws,
            sprites: &[],
            overlay: &Overlay::default(),
        };
        renderer.render(&frame).unwrap();
        pictures.push(renderer.capture().unwrap());
    }
    let percent = difference(&pictures[0], &pictures[1]);
    assert!(percent < 2.0, "{percent}% differs");
}

/// Not a check, but a measurement of what lights that move cost where they fill the picture.
#[test]
#[ignore = "only measures time"]
fn time_of_moving_lights() {
    for backend in backends() {
        let mut renderer = open(Some(backend.name)).unwrap();
        renderer.resize(1280, 720).unwrap();
        let scene = load(renderer.as_mut(), YARD);
        for count in [0, 1, 2, 4, 8] {
            let light = all_around(Vec3::new(-2.0, -2.0, 2.0), Vec3::splat(0.5), 20.0);
            let lights = vec![light; count];
            let mut draws = scene.draws(None, &[], &[], Duration::ZERO);
            draws.iter_mut().for_each(|draw| draw.lights = 255);
            let frame = Frame {
                camera: inside(),
                area: None,
                clear: [0.0; 3],
                sky: None,
                fog: None,
                lights: &lights,
                draws: &draws,
                sprites: &[],
                overlay: &Overlay::default(),
            };
            let mut times: Vec<_> = (0..20)
                .map(|_| {
                    let start = Instant::now();
                    renderer.render(&frame).unwrap();
                    // Waits until the picture is there.
                    renderer.capture().unwrap();
                    start.elapsed()
                })
                .collect();
            times.sort();
            let middle = times[times.len() / 2].as_secs_f64() * 1000.0;
            println!("{}: {middle:.1} ms with {count} lights", backend.name);
        }
    }
}

/// Not a check, but a measurement: `docs/performance.md` shows how to run it.
#[test]
#[ignore = "only measures time"]
fn time_of_backs() {
    let (model, bones) = column(2);
    for backend in backends() {
        let mut renderer = open(Some(backend.name)).unwrap();
        renderer.resize(1280, 720).unwrap();
        let one = model::draws(renderer.as_mut(), &model, &bones).unwrap();
        // 500 of them, which stand in front of each other.
        let places = (0..500).map(|i| Vec3::new((i / 25) as f32, (i % 25) as f32 - 12.0, 0.0));
        let places: Vec<_> = places.map(Mat4::from_translation).collect();
        let camera = camera(Vec3::new(-4.5, 0.0, 2.6), 0.0, -0.3);
        // The first is thrown away.
        for both in [false, false, true] {
            let mut draws: Vec<_> = places
                .iter()
                .flat_map(|&transform| one.iter().map(move |&draw| Draw { transform, ..draw }))
                .collect();
            for draw in &mut draws {
                if let Material::Model { both_sides, .. } = &mut draw.material {
                    *both_sides = both;
                }
            }
            let mut times: Vec<_> = (0..20)
                .map(|_| {
                    let start = Instant::now();
                    draw(renderer.as_mut(), camera, &draws).unwrap();
                    // Waits until the picture is there.
                    renderer.capture().unwrap();
                    start.elapsed()
                })
                .collect();
            times.sort();
            println!(
                "{}: {:.1} ms with {} triangles, backs: {both}",
                backend.name,
                times[times.len() / 2].as_secs_f64() * 1000.0,
                draws.len() * model.triangles(),
            );
        }
    }
}

/// Not a check, but a measurement: `docs/performance.md` shows how to run it.
#[test]
#[ignore = "only measures time"]
fn time_of_32_characters() {
    let (model, bones) = column(64);
    for backend in backends() {
        let mut renderer = open(Some(backend.name)).unwrap();
        renderer.resize(1280, 720).unwrap();
        let one = model::draws(renderer.as_mut(), &model, &bones).unwrap();
        let places = (0..32).map(|i| Vec3::new((i / 8) as f32, (i % 8) as f32 - 3.5, 0.0));
        let draws = places.flat_map(|place| {
            let transform = Mat4::from_translation(place);
            one.iter().map(move |&draw| Draw { transform, ..draw })
        });
        let draws: Vec<_> = draws.collect();
        let camera = camera(Vec3::new(-4.5, 0.0, 2.6), 0.0, -0.3);
        let mut times: Vec<_> = (0..30)
            .map(|_| {
                let start = Instant::now();
                draw(renderer.as_mut(), camera, &draws).unwrap();
                // Waits until the picture is there.
                renderer.capture().unwrap();
                start.elapsed()
            })
            .collect();
        times.sort();
        println!(
            "{} ({}): {:.1} ms, the median of {}",
            backend.name,
            renderer.info().device,
            times[times.len() / 2].as_secs_f64() * 1000.0,
            times.len()
        );
    }
}

#[test]
fn backends_draw_every_material_setting_the_same() {
    let camera = camera(Vec3::new(-1.0, -4.0, 2.2), 1.35, -0.05);
    let picture = |backend: &str, settings: &str| {
        let material = format!("texture = \"rings\"\n{settings}").into_bytes();
        // Not a power of two, which every size of the picture has to cope with.
        let texture = ("textures/rings.png", rings(150, 85));
        let files = [("materials/panel.toml", material), texture];
        draw_with(
            backend,
            PANELS,
            &files,
            camera,
            (&[], Duration::from_millis(1300)),
        )
    };
    let mut seen: Vec<(&str, Image)> = Vec::new();
    for settings in [
        "",
        "scale = 2.5",
        "scale = 0.125",
        "scroll = [0.3, -0.2]",
        "glow = 0.6",
        "transparency = \"cut-out\"",
        "transparency = \"blended\"",
        "transparency = \"cut-out\"\nscale = 0.25\nglow = 1\nscroll = [9, 7]",
        "transparency = \"blended\"\nscale = 0.25\nglow = 1\nscroll = [9, 7]",
    ] {
        let reference = picture("soft", settings);
        for (other, image) in &seen {
            let percent = difference(&reference, image);
            assert!(percent > 2.0, "{settings:?} looks like {other:?}");
        }
        for backend in backends() {
            let percent = difference(&picture(backend.name, settings), &reference);
            let report = format!(
                "{}: {percent:.3}% differs with {settings:?}\n",
                backend.name
            );
            std::io::stderr().write_all(report.as_bytes()).unwrap();
            assert!(percent < 0.5, "{report}");
        }
        seen.push((settings, reference));
    }
}

/// A door and a player go from a room with a lamp into one without.
#[test]
fn what_moves_has_the_light_of_where_it_is() {
    let map = b"isotope-map 1
ambient 30 30 30
light at 0 -6 2.5 radius 9
spawn at 0 0 0
entity door name door
box min -2 -7 0.5 max -1.5 -5 2.5 texture concrete entity door
box min -4 -9 -0.2 max 4 9 0 texture concrete
box min -4 -9 3 max 4 9 3.2 texture concrete
box min -4 -0.1 0 max -1 0.1 3 texture concrete
box min 1 -0.1 0 max 4 0.1 3 texture concrete";
    let mut pictures = Vec::new();
    for backend in backends() {
        let mut renderer = open(Some(backend.name)).unwrap();
        let scene = load(renderer.as_mut(), map);
        let mut last = None;
        let mut brightness = Vec::new();
        for i in 0..=24 {
            // The eye goes along, and sees only the door.
            let way = Vec3::Y * i as f32 * 0.5;
            let draws = scene.draws(None, &[], &[way.into()], Duration::ZERO);
            let eye = camera(way + Vec3::new(-0.8, -6.0, 1.5), PI, 0.0);
            draw(renderer.as_mut(), eye, &draws).unwrap();
            let image = renderer.capture().unwrap();
            let sum: u64 = image.rgba.iter().map(|n| u64::from(*n)).sum();
            brightness.push(sum as f64 / image.rgba.len() as f64);
            last = Some(image);
        }
        let (first, end) = (brightness[0], brightness[24]);
        // The alpha channel is a quarter of the picture.
        assert!(first - 64.0 > 2.0 * (end - 64.0), "{brightness:?}");
        for pair in brightness.windows(2) {
            assert!((pair[0] - pair[1]).abs() < 0.2 * first, "{brightness:?}");
        }
        pictures.push(last.unwrap());
    }
    for picture in &pictures[1..] {
        let percent = difference(picture, &pictures[0]);
        assert!(percent < 0.5, "{percent}% differs");
    }
}

/// Where shapes meet, no pixel shows what is behind the map. So nothing changes in a
/// closed room when only the background does.
#[test]
fn a_closed_room_hides_what_is_behind_it() {
    let map = content::map("room").unwrap();
    let shapes = (map_text::FORMAT.parse)(map).unwrap().brushes;
    for backend in backends() {
        let mut renderer = open(Some(backend.name)).unwrap();
        if clips_wrongly(&renderer.info()) {
            continue; // In a closed room, something is always behind the camera.
        }
        let scene = load(renderer.as_mut(), map);
        renderer.resize(320, 180).unwrap();
        let draws = scene.draws(None, &[], &[], Duration::ZERO);
        let mut picture = |camera: Camera, clear: [f32; 3]| {
            let frame = Frame {
                camera,
                area: None,
                clear,
                sky: None,
                fog: None,
                draws: &draws,
                sprites: &[],
                lights: &[],
                overlay: &Overlay::default(),
            };
            renderer.render(&frame).unwrap();
            renderer.capture().unwrap()
        };
        // Of 3000 places, `gl` had such pixels at one in 16, and `soft` only at two, which
        // are among these.
        for view in 1960..2024 {
            let share = |step: f32| (view as f32 * step).fract();
            let (x, y) = (share(0.618_034) * 15.0 - 7.5, share(0.414_214) * 11.0 - 5.5);
            let place = Vec3::new(x, y, 0.3 + share(0.732_051) * 4.0);
            let is_near = |brush: &Brush| {
                let (min, max) = brush.bounds();
                place.cmpge(min - 0.1).all() && place.cmple(max + 0.1).all()
            };
            if shapes.iter().any(is_near) {
                continue; // It sees the shape from inside.
            }
            let view = camera(
                place,
                share(0.236_068) * 2.0 * PI,
                share(0.645_751) * 1.2 - 0.9,
            );
            let [dark, bright] = [[0.0; 3], [1.0; 3]].map(|clear| picture(view, clear));
            let pixels = [&dark, &bright].map(|image| image.rgba.as_chunks::<4>().0);
            let strays = pixels[0].iter().zip(pixels[1]).filter(|(a, b)| a != b);
            assert_eq!(strays.count(), 0, "{} from {view:?}", backend.name);
        }
    }
}

/// Far away, a fine pattern becomes its average instead of flickering.
#[test]
fn distant_surfaces_do_not_flicker() {
    let map = "isotope-map 1\nambient 255 255 255\nspawn at 0 0 0\n\
        box min 100 -130 -75 max 101 130 75 texture stripes tile 0.5";
    let stripes = |i: u32| match i % 2 {
        0 => [255, 255, 255, 255],
        _ => [0, 0, 0, 255],
    };
    let stripes = png(64, 64, &(0..64 * 64).flat_map(stripes).collect::<Vec<_>>());
    for backend in backends() {
        let files = [("textures/stripes.png", stripes.clone())];
        let camera = camera(Vec3::ZERO, 0.0, 0.0);
        let image = draw_with(backend.name, map, &files, camera, (&[], Duration::ZERO));
        let is_gray = |p: &[u8; 4]| p[..3].iter().all(|c| c.abs_diff(128) <= 2);
        assert!(image.rgba.as_chunks().0.iter().all(is_gray));
    }
}

#[test]
fn blended_surfaces_mix_from_far_to_near() {
    let panes = [
        ("red", 1, [255, 0, 0]),
        ("green", 2, [0, 255, 0]),
        ("blue", 3, [0, 0, 255]),
    ];
    let mut files = Vec::new();
    for (material, texture, color) in [
        ("materials/red.toml", "textures/red.png", panes[0].2),
        ("materials/green.toml", "textures/green.png", panes[1].2),
        ("materials/blue.toml", "textures/blue.png", panes[2].2),
    ] {
        let name = &texture[9..texture.len() - 4];
        let text = format!("texture = \"{name}\"\ntransparency = \"blended\"\nglow = 1\nlight = 0");
        files.push((material, text.into_bytes()));
        files.push((texture, png(1, 1, &[color[0], color[1], color[2], 128])));
    }
    let map = |order: [usize; 3]| {
        let boxes = order.map(|i| {
            let (name, x, _) = panes[i];
            let entity = if name == "red" { "entity red" } else { "" };
            format!("box min {x} -2 -2 max {x}.2 2 2 texture {name} {entity}\n")
        });
        let boxes = boxes.concat();
        format!("isotope-map 1\nspawn at 0 0 0\nentity door name red\n{boxes}")
    };
    for backend in backends() {
        // Red is the nearest, or from the other side the furthest. It also is when
        // it moves there.
        let moved = Vec3::X * 3.0;
        for (x, yaw, red, expected) in [
            (0.0, 0.0, Vec3::ZERO, [128, 64, 32]),
            (5.0, PI, Vec3::ZERO, [32, 64, 128]),
            (0.0, 0.0, moved, [32, 128, 64]),
        ] {
            for order in [[0, 1, 2], [2, 1, 0], [1, 2, 0]] {
                let camera = camera(Vec3::new(x, 0.0, 0.0), yaw, 0.0);
                let image = draw_with(
                    backend.name,
                    &map(order),
                    &files,
                    camera,
                    (&[red.into()], Duration::ZERO),
                );
                let middle = &image.rgba[(180 * 640 + 320) * 4..][..4];
                let close = expected
                    .iter()
                    .zip(middle)
                    .all(|(a, b)| b.abs_diff(*a) <= 2);
                assert!(
                    close && middle[3] == 255,
                    "{} {order:?} {middle:?}",
                    backend.name
                );
            }
        }
    }
}

/// A pool with a crate in it, and a pane that stands in the water.
const POOL: &str = "isotope-map 1
ambient 60 60 70
light at 0 0 4 brightness 2 radius 14
spawn at -5 0 0
box min -4 -4 -3.5 max 6 4 -3 texture tiles
box min 6 -4 -3.5 max 6.5 4 3 texture bricks
box min -4 4 -3.5 max 6 4.5 1 texture bricks
box min 2 -2 -3 max 3.5 -0.5 -1.5 texture crate turn 20
box min 1 0 -3 max 1.1 3 1.5 texture pane
water min -4 -4 -3 max 6 4 0 texture water";

#[test]
fn backends_draw_water_the_same_from_above_and_below() {
    let water = b"texture = \"rings\"\nscale = 1.5\nscroll = [0.1, 0]\nglow = 0.2".to_vec();
    let pane = b"texture = \"red\"\ntransparency = \"blended\"".to_vec();
    let files = [
        ("materials/water.toml", water),
        ("materials/pane.toml", pane),
        ("textures/rings.png", rings(128, 128)),
        ("textures/red.png", png(1, 1, &[200, 40, 40, 90])),
    ];
    let picture = |backend: &str, map: &str, camera, millis| {
        let time = Duration::from_millis(millis);
        draw_with(backend, map, &files, camera, (&[], time))
    };
    let dry = POOL.replace("water min", "ladder min");
    let dry = dry.replace("texture water", "facing 0");
    let above = camera(Vec3::new(-6.0, -3.0, 2.0), 0.5, -0.45);
    let below = camera(Vec3::new(-3.5, -3.0, -2.0), 0.5, 0.25);
    for (view, camera) in [("above", above), ("below", below)] {
        let reference = picture("soft", POOL, camera, 1300);
        // The water can be seen, and it moves.
        for (map, millis) in [(dry.as_str(), 1300), (POOL, 2300)] {
            let other = picture("soft", map, camera, millis);
            let percent = difference(&reference, &other);
            assert!(percent > 10.0, "only {percent}% changed {view}");
        }
        for backend in backends() {
            let renderer = open(Some(backend.name)).unwrap();
            if view == "below" && clips_wrongly(&renderer.info()) {
                continue;
            }
            let image = picture(backend.name, POOL, camera, 1300);
            let percent = difference(&image, &reference);
            let report = format!("{}: {percent:.3}% differs {view} water\n", backend.name);
            std::io::stderr().write_all(report.as_bytes()).unwrap();
            assert!(percent < 0.5, "{report}");
        }
    }
}

/// A project needs no material and no picture for water.
#[test]
fn backends_draw_the_water_of_the_engine_the_same_and_see_through() {
    let files = [("textures/pane.png", png(1, 1, &[200, 40, 40, 255]))];
    let above = camera(Vec3::new(-6.0, -3.0, 2.0), 0.5, -0.45);
    let time = Duration::from_millis(1300);
    let picture = |backend: &str, map: &str| draw_with(backend, map, &files, above, (&[], time));
    let reference = picture("soft", POOL);
    // The water can be seen, and so can the crate on the bottom through it.
    let dry = POOL.replace("water min", "ladder min");
    let dry = dry.replace("texture water", "facing 0");
    let empty = POOL.replace("texture crate", "texture tiles unseen");
    for (other, least) in [(dry, 10.0), (empty, 1.0)] {
        let percent = difference(&reference, &picture("soft", &other));
        assert!(percent > least, "only {percent}% changed");
    }
    for backend in backends() {
        let percent = difference(&picture(backend.name, POOL), &reference);
        let report = format!("{}: {percent:.3}% differs own water\n", backend.name);
        std::io::stderr().write_all(report.as_bytes()).unwrap();
        assert!(percent < 0.5, "{report}");
    }
}

/// A sky with everything, whose panorama is red towards the south and the east, and
/// green elsewhere.
fn sky(renderer: &mut dyn Renderer) -> Sky {
    let colors = (0..64 * 32).flat_map(|i| {
        let (x, y) = (i % 64, i / 64);
        let alpha = if (x + y) % 16 < 8 { 255 } else { 90 };
        match (32..48).contains(&x) {
            true => [200, 40, 10 * (y / 4) as u8, alpha],
            false => [40, 200, 10 * (y / 4) as u8, alpha],
        }
    });
    let texture = renderer.create_texture(&TextureData {
        width: 64,
        height: 32,
        rgba: &colors.collect::<Vec<u8>>(),
        wrap: Wrap::Around,
        has_smaller: false,
    });
    Sky {
        horizon: [0.8, 0.7, 0.6],
        top: [0.2, 0.4, 0.8],
        ground: [0.4, 0.6, 0.2],
        sun: Some(SkySun {
            towards: Vec3::new(2.0, 3.0, 2.0).normalize(),
            color: [1.0, 0.9, 0.7],
        }),
        panorama: Some(Panorama {
            texture: texture.unwrap(),
            height: 0.6,
        }),
    }
}

#[test]
fn backends_draw_the_sky_the_same_behind_everything() {
    let overlay = Overlay::default();
    let frame = |camera, sky, fog| Frame {
        camera,
        area: None,
        clear: [0.0; 3],
        sky: Some(sky),
        fog,
        draws: &[],
        sprites: &[],
        overlay: &overlay,
        lights: &[],
    };
    let sides = [0.0f32, 0.9, 2.2, PI, -1.9, -0.8].map(|yaw| (yaw, 0.2));
    for (yaw, pitch) in [(0.6, 1.5), (0.6, -1.5)].into_iter().chain(sides) {
        let camera = camera(Vec3::new(5.0, 9.0, 40.0), yaw, pitch);
        let mut reference: Option<Image> = None;
        for backend in backends() {
            let mut renderer = open(Some(backend.name)).unwrap();
            let sky = sky(renderer.as_mut());
            renderer.render(&frame(camera, sky, None)).unwrap();
            let image = renderer.capture().unwrap();
            if let Some(reference) = &reference {
                let percent = difference(reference, &image);
                let name = backend.name;
                assert!(percent < 0.5, "{name}: {percent}% differs at {yaw} {pitch}");
            }
            reference.get_or_insert(image);
        }
    }
    for backend in backends() {
        let mut renderer = open(Some(backend.name)).unwrap();
        let renderer = renderer.as_mut();
        let sky = sky(renderer);
        let mut middle = |yaw, pitch, sky, fog| {
            let camera = camera(Vec3::ZERO, yaw, pitch);
            renderer.render(&frame(camera, sky, fog)).unwrap();
            let image = renderer.capture().unwrap();
            <[u8; 3]>::try_from(&image.rgba[(180 * 640 + 320) * 4..][..3]).unwrap()
        };
        // To the right of the east is the south.
        for (yaw, is_red) in [(-0.3, true), (-1.2, true), (0.3, false), (-1.9, false)] {
            let [red, green, _] = middle(yaw, 0.1, sky, None);
            assert_eq!(red > green, is_red, "{} at {yaw}", backend.name);
        }
        let plain = Sky {
            panorama: None,
            ..sky
        };
        let up = Vec3::new(2.0, 3.0, 2.0).normalize().z.asin();
        assert_eq!(middle(3.0f32.atan2(2.0), up, plain, None)[0], 255);
        assert_eq!(middle(0.0, -1.0, sky, None), [102, 153, 51]);
        let fog = Fog {
            color: [0.0, 1.0, 0.0],
            near: 0.5,
            end: 9.0,
        };
        assert_eq!(middle(0.0, 0.1, sky, Some(fog)), [0, 255, 0]);
        // A wall hides the sky, and the other way round never.
        let scene = load(
            renderer,
            b"isotope-map 1\nambient 255 255 255\nspawn at 0 0 0\n\
            sky color 100 150 200\nbox min 3 -3 -3 max 4 3 3 texture crate",
        );
        let draws = scene.draws(None, &[], &[], Duration::ZERO);
        let draw = |renderer: &mut dyn Renderer, sky| {
            let frame = Frame {
                draws: &draws,
                sprites: &[],
                sky,
                ..frame(camera(Vec3::ZERO, 0.0, 0.0), plain, None)
            };
            renderer.render(&frame).unwrap();
            renderer.capture().unwrap()
        };
        let (with, without) = (draw(renderer, scene.sky), draw(renderer, None));
        let at = |image: &Image, x: usize| image.rgba[(180 * 640 + x) * 4];
        assert_eq!(at(&with, 320), at(&without, 320));
        assert!(at(&with, 5) > 90 && at(&without, 5) == 0);
        // Its picture must exist.
        renderer.destroy_texture(sky.panorama.unwrap().texture);
        let result = renderer.render(&frame(inside(), sky, None));
        assert!(matches!(result, Err(RenderError::UnknownTexture(_))));
    }
}

#[test]
fn backends_count_what_they_draw() {
    let quad = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].map(|[x, y]| Vertex {
        position: [x, y, 0.0],
        normal: [0.0, 0.0, 1.0],
        uv: [0.0; 2],
        light_uv: [0.0; 2],
    });
    let corner = |x, y| OverlayVertex {
        position: [x, y],
        uv: [0.0; 2],
        color: [255; 4],
    };
    for backend in backends() {
        let mut renderer = (backend.create)(TARGET).unwrap();
        let mut texture = |size: u32| {
            let data = TextureData {
                width: size,
                height: size,
                rgba: &vec![255; (size * size * 4) as usize],
                wrap: Wrap::Clamp,
                has_smaller: false,
            };
            renderer.create_texture(&data).unwrap()
        };
        let (albedo, unused) = (texture(4), texture(16));
        let mut mesh = |indices: &[u32]| {
            let vertices = &quad;
            renderer
                .create_mesh(&MeshData {
                    vertices,
                    indices,
                    pieces: &[],
                })
                .unwrap()
        };
        let (square, triangle) = (mesh(&[0, 1, 2, 0, 2, 3]), mesh(&[0, 1, 2]));
        renderer.destroy_texture(unused);
        renderer.destroy_mesh(triangle);
        let draw = Draw {
            mesh: square,
            transform: Mat4::IDENTITY,
            material: Material::Unlit { albedo },
            bones: &[],
            vertices: &[],
            lights: 0,
        };
        let part = |indices| OverlayPart {
            texture: albedo,
            clip: [0, 0, 640, 360],
            indices,
        };
        let overlay = Overlay {
            vertices: vec![corner(0.0, 0.0), corner(9.0, 0.0), corner(0.0, 9.0)],
            indices: [0, 1, 2].repeat(4),
            parts: vec![part(0..9), part(9..12)],
        };
        let sky = Sky {
            panorama: None,
            ..sky(renderer.as_mut())
        };
        let frame = Frame {
            camera: camera(Vec3::new(-3.0, 0.0, 3.0), 0.0, -0.8),
            area: None,
            clear: [0.0; 3],
            sky: Some(sky),
            fog: None,
            draws: &[draw, draw, draw],
            sprites: &[],
            overlay: &overlay,
            lights: &[],
        };
        let mut recorder = measurements::Recorder::default();
        recorder.begin("test");
        renderer.render(&frame).unwrap();
        recorder.pause();
        let counts = &recorder.frames()[0].counts;
        let count = |name| counts.iter().find(|c| c.name == name).unwrap().value;
        let name = backend.name;
        // The sky, three meshes and two parts of the overlay.
        assert_eq!(count(measurements::DRAW_CALLS), 1 + 3 + 2, "{name}");
        assert_eq!(count(measurements::TRIANGLES), 1 + 3 * 2 + 4, "{name}");
        // The square, and what `sky` creates.
        let pixels = 4 * 4 + 64 * 32;
        assert_eq!(count(measurements::TEXTURE_MEMORY), pixels * 4, "{name}");
        // Four vertices of 10 numbers and 6 indices.
        assert_eq!(count(measurements::MESH_MEMORY), (4 * 10 + 6) * 4, "{name}");
    }
}

/// Rows of panes in two colors, which are two meshes, and water through them. A mesh with a
/// piece for each pane must look like a mesh for each, with fewer draw calls.
#[test]
fn pieces_of_a_mesh_look_like_separate_meshes() {
    // Across x at different places, and seen from both sides.
    let pane = |x: f32, y: f32| {
        let corner = |y: f32, z: f32| Vertex {
            position: [x, y, z],
            uv: [y, z],
            light_uv: [0.5; 2],
            normal: [-1.0, 0.0, 0.0],
        };
        let [a, b, c, d] = [
            corner(y + 0.9, -1.0),
            corner(y, -1.0),
            corner(y, 1.0),
            corner(y + 0.9, 1.0),
        ];
        ([a, b, c, d], [0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2])
    };
    let places = |first: i32| {
        let rows = (0..3).map(move |row| (row * 2 + first) as f32 * 0.5);
        rows.flat_map(|x| (0..4).map(move |y| (x, y as f32 - 2.0)))
    };
    for backend in backends() {
        let mut r = (backend.create)(TARGET).unwrap();
        if clips_wrongly(&r.info()) {
            continue; // Panes and water reach behind the camera.
        }
        let mut texture = |rgba: [u8; 4]| {
            let data = TextureData {
                width: 1,
                height: 1,
                rgba: &rgba,
                wrap: Wrap::Repeat,
                has_smaller: false,
            };
            r.create_texture(&data).unwrap()
        };
        let lightmap = texture([128; 4]);
        let colors = [[255, 40, 0, 100], [0, 60, 255, 140]].map(&mut texture);
        let water = texture([0, 255, 0, 90]);
        let (mut apart, mut together) = (Vec::new(), Vec::new());
        let show = |mesh, material| Draw {
            mesh,
            material,
            transform: Mat4::from_rotation_z(0.1),
            bones: &[],
            vertices: &[],
            lights: 0,
        };
        for (first, albedo) in (0..).zip(colors) {
            let glass = Material::Lightmapped {
                albedo,
                lightmap,
                transparency: Transparency::Blended,
                tint: Vec3::ONE,
                glow: Vec3::ZERO,
                uv_scale: 1.0,
                uv_offset: [0.0; 2],
            };
            let (mut vertices, mut indices, mut pieces) = (Vec::new(), Vec::new(), Vec::new());
            for (x, y) in places(first) {
                let (corners, triangles) = pane(x, y);
                let alone = MeshData {
                    vertices: &corners,
                    indices: &triangles,
                    pieces: &[],
                };
                apart.push(show(r.create_mesh(&alone).unwrap(), glass));
                let (start, before) = (indices.len() as u32, vertices.len() as u32);
                vertices.extend(corners);
                indices.extend(triangles.map(|i| i + before));
                pieces.push(start..indices.len() as u32);
            }
            let all = MeshData {
                vertices: &vertices,
                indices: &indices,
                pieces: &pieces,
            };
            together.push(show(r.create_mesh(&all).unwrap(), glass));
        }
        let corner = |x: f32, y: f32| Vertex {
            position: [x, y, 0.0],
            uv: [x, y],
            light_uv: [0.5; 2],
            normal: [0.0, 0.0, 1.0],
        };
        let surface = MeshData {
            vertices: &[
                corner(-3.0, -3.0),
                corner(5.0, -3.0),
                corner(5.0, 3.0),
                corner(-3.0, 3.0),
            ],
            indices: &[0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2],
            pieces: &[],
        };
        let water = Material::Water {
            albedo: water,
            lightmap,
            glow: 0.0,
            uv_scale: 1.0,
            uv_offset: [0.0; 2],
            wave: 0.2,
        };
        let water = show(r.create_mesh(&surface).unwrap(), water);
        apart.push(water);
        together.push(water);
        for (eye, yaw, pitch) in [
            (Vec3::new(-3.0, 0.0, 0.5), 0.0, 0.0),
            (Vec3::new(5.5, 0.3, -0.5), PI, 0.1),
            (Vec3::new(1.2, -4.5, 1.5), PI / 2.0, -0.3),
            (Vec3::new(-2.0, 3.5, 2.5), -0.8, -0.5),
            (Vec3::new(0.7, 0.1, 0.4), 0.3, 0.0),
        ] {
            let mut picture = |draws: &[Draw]| {
                let mut recorder = measurements::Recorder::default();
                recorder.begin("test");
                draw(r.as_mut(), camera(eye, yaw, pitch), draws).unwrap();
                recorder.pause();
                let counts = &recorder.frames()[0].counts;
                let calls = counts.iter().find(|c| c.name == measurements::DRAW_CALLS);
                (r.capture().unwrap().rgba, calls.unwrap().value)
            };
            let (expected, many) = picture(&apart);
            let (found, few) = picture(&together);
            let name = backend.name;
            assert!(expected == found, "{name} from {eye}");
            assert!(expected.chunks(4).any(|p| p != [0, 0, 0, 255]), "{name}");
            assert_eq!(many, 3 * 4 * 2 + 1, "{name}");
            assert!(few < many, "{name} from {eye}: {few}");
        }
    }
}

/// Everything shows its own color, so what is in front can be read from the mix.
#[test]
fn glass_and_water_mix_in_the_right_order() {
    let look =
        |name| format!("texture = \"{name}\"\ntransparency = \"blended\"\nglow = 1\nlight = 0");
    let files = [
        ("materials/red.toml", look("red").into_bytes()),
        ("materials/blue.toml", look("blue").into_bytes()),
        ("textures/red.png", png(1, 1, &[255, 0, 0, 128])),
        ("textures/blue.png", png(1, 1, &[0, 0, 255, 128])),
    ];
    // The middle of the water is further away than the pane, which reaches through
    // it.
    let map = "isotope-map 1\nspawn at 0 0 0\n\
        water min 0.2 -2 -9 max 30 2 0 texture blue\n\
        box min 2 -2 -3 max 2.1 2 3.5 texture red";
    let (red_first, blue_first) = ([128, 0, 64], [64, 0, 128]);
    for backend in backends() {
        // The eye is one metre above the water, or below it but beside it, so without
        // fog. It looks along x, and meets the water after 1 or after 4 metres.
        for (height, slope, expected) in [
            (1.0, -1.0f32, blue_first),
            (1.0, -0.25, red_first),
            (-1.0, 1.0, blue_first),
            (-1.0, 0.25, red_first),
        ] {
            let camera = camera(Vec3::Z * height, 0.0, slope.atan());
            let image = draw_with(backend.name, map, &files, camera, (&[], Duration::ZERO));
            let middle = &image.rgba[(180 * 640 + 320) * 4..][..3];
            let close = expected
                .iter()
                .zip(middle)
                .all(|(a, b)| b.abs_diff(*a) <= 2);
            assert!(close, "{} {height} {slope}: {middle:?}", backend.name);
        }
    }
}

/// Not a check, but a measurement: `docs/performance.md` shows how to run it.
#[test]
#[ignore = "only measures time"]
fn time_of_water() {
    // Water or glass fills most of the picture, once from above and once from below.
    let glass = POOL.replace(
        "water min -4 -4 -3 max 6 4 0",
        "box min -4 -4 -0.1 max 6 4 0",
    );
    let dry = POOL.replace("water min", "ladder min");
    let dry = dry.replace("texture water", "facing 0");
    let water = b"texture = \"rings\"\ntransparency = \"blended\"".to_vec();
    let files = [
        ("materials/water.toml", water),
        ("textures/rings.png", rings(256, 256)),
    ];
    for backend in backends() {
        let mut renderer = open(Some(backend.name)).unwrap();
        renderer.resize(1280, 720).unwrap();
        for (name, map) in [
            ("nothing", &dry),
            ("glass", &glass),
            ("water", &POOL.into()),
        ] {
            let mut registry = assemble(isotope_editor::MODULES).unwrap();
            let files = Files(files.iter().cloned().collect());
            let assets = Assets::new(vec![Box::new(files)], registry.take().unwrap(), None);
            let map = map_text::parse(map.as_bytes()).unwrap();
            let scene = Scene::load(renderer.as_mut(), &map, &assets).unwrap();
            let draws = scene.draws(None, &[], &[], Duration::ZERO);
            for (view, height, pitch) in [("above", 1.0, -0.7), ("below", -2.5, 0.7)] {
                let camera = camera(Vec3::new(-3.5, 0.0, height), 0.0, pitch);
                let frame = Frame {
                    camera,
                    area: None,
                    clear: [0.0; 3],
                    sky: None,
                    fog: scene.fog(camera.position),
                    draws: &draws,
                    sprites: &[],
                    overlay: &Overlay::default(),
                    lights: &[],
                };
                let mut times: Vec<_> = (0..30)
                    .map(|_| {
                        let start = Instant::now();
                        renderer.render(&frame).unwrap();
                        // Waits until the picture is there.
                        renderer.capture().unwrap();
                        start.elapsed().as_secs_f64() * 1000.0
                    })
                    .collect();
                times.sort_by(f64::total_cmp);
                println!("{}: {name} from {view}: {:.1} ms", backend.name, times[15]);
            }
        }
    }
}

/// Not a check, but a measurement: `docs/performance.md` shows how to run it.
#[test]
#[ignore = "only measures time"]
fn time_of_8000_panes() {
    let look = |name| format!("texture = \"{name}\"\ntransparency = \"blended\"").into_bytes();
    let files = [
        ("materials/clear.toml", look("clear")),
        ("materials/green.toml", look("green")),
        ("textures/clear.png", png(1, 1, &[60, 90, 90, 90])),
        ("textures/green.png", png(1, 1, &[60, 120, 90, 120])),
    ];
    // 80 rows of 100, where the color changes with each row or only in the middle.
    let map = |rows: usize| {
        let mut map = String::from(
            "isotope-map 1\nambient 90 90 90\nspawn at -4 50 1\n\
        box min -5 -1 -0.2 max 85 101 0 texture floor\n",
        );
        for i in 0..8000 {
            let (x, y) = (i / 100, i % 100);
            let name = ["clear", "green"][x / rows % 2];
            map += &format!("box min {x} {y} 0 max {x}.1 {y}.9 2 texture {name}\n");
        }
        map
    };
    let maps = [("mixed", map(1)), ("apart", map(40))];
    for (backend, (colors, map)) in backends().flat_map(|b| maps.iter().map(move |map| (b, map))) {
        let mut renderer = open(Some(backend.name)).unwrap();
        renderer.resize(1280, 720).unwrap();
        let mut registry = assemble(isotope_editor::MODULES).unwrap();
        let files = Files(files.iter().cloned().collect());
        let assets = Assets::new(vec![Box::new(files)], registry.take().unwrap(), None);
        let map = map_text::parse(map.as_bytes()).unwrap();
        let scene = Scene::load(renderer.as_mut(), &map, &assets).unwrap();
        let draws = scene.draws(None, &[], &[], Duration::ZERO);
        for (view, eye, yaw) in [
            ("across the rows", Vec3::new(-4.0, 50.0, 6.0), 0.0),
            ("from a corner", Vec3::new(-4.0, 0.0, 6.0), 0.7),
        ] {
            let frame = Frame {
                camera: camera(eye, yaw, -0.2),
                area: None,
                clear: [0.0; 3],
                sky: None,
                fog: None,
                draws: &draws,
                sprites: &[],
                overlay: &Overlay::default(),
                lights: &[],
            };
            let mut recorder = measurements::Recorder::default();
            recorder.begin("test");
            renderer.render(&frame).unwrap();
            recorder.pause();
            let counts = &recorder.frames()[0].counts;
            let calls = counts.iter().find(|c| c.name == measurements::DRAW_CALLS);
            let times = (0..if backend.name == "soft" { 3 } else { 15 }).map(|_| {
                let start = Instant::now();
                renderer.render(&frame).unwrap();
                // Waits until the picture is there.
                renderer.capture().unwrap();
                start.elapsed().as_secs_f64() * 1000.0
            });
            let mut times: Vec<_> = times.collect();
            times.sort_by(f64::total_cmp);
            let (calls, time) = (calls.unwrap().value, times[times.len() / 2]);
            println!(
                "{}: colors {colors}, {view}: {calls} draw calls, {time:.1} ms",
                backend.name
            );
        }
    }
}

#[test]
fn backends_draw_the_new_rows_of_a_texture() {
    let rows = |rows: std::ops::Range<u32>, seed: u32| -> Vec<u8> {
        let pixels = rows.flat_map(|y| (0..8).map(move |x| (x, y)));
        pixels
            .flat_map(|(x, y)| [x * 30 + seed, y * 50, 255 - seed, 255].map(|c| c as u8))
            .collect()
    };
    for backend in backends() {
        let mut r = open(Some(backend.name)).unwrap();
        let corner = |y: f32, z: f32| Vertex {
            position: [1.0, y, z],
            uv: [0.5 - y / 2.0, 0.5 - z / 2.0],
            light_uv: [0.0; 2],
            normal: [-1.0, 0.0, 0.0],
        };
        let mesh = MeshData {
            vertices: &[
                corner(1.0, -1.0),
                corner(-1.0, -1.0),
                corner(-1.0, 1.0),
                corner(1.0, 1.0),
            ],
            indices: &[0, 1, 2, 0, 2, 3],
            pieces: &[],
        };
        let mesh = r.create_mesh(&mesh).unwrap();
        let mut create = |rgba: &[u8]| {
            r.create_texture(&TextureData {
                width: 8,
                height: 4,
                rgba,
                wrap: Wrap::Clamp,
                has_smaller: false,
            })
            .unwrap()
        };
        let before = rows(0..4, 0);
        let after = [rows(0..1, 0), rows(1..3, 40), rows(3..4, 0)].concat();
        let (changed, expected) = (create(&before), create(&after));
        let picture = |r: &mut dyn Renderer, albedo| {
            let wall = Draw {
                mesh,
                material: Material::Unlit { albedo },
                transform: Mat4::IDENTITY,
                bones: &[],
                vertices: &[],
                lights: 0,
            };
            draw(r, camera(Vec3::ZERO, 0.0, 0.0), &[wall]).unwrap();
            r.capture().unwrap()
        };
        let old = picture(r.as_mut(), changed);
        r.update_texture_rows(changed, 1, &rows(1..3, 40)).unwrap();
        let new = picture(r.as_mut(), changed);
        assert!(difference(&old, &new) > 1.0, "{}", backend.name);
        let expected = picture(r.as_mut(), expected);
        // Apple's own renderer draws single pixels of even the same picture with a
        // difference of 1. The new rows are 40 away from the old ones.
        let mut bytes = new.rgba.iter().zip(&expected.rgba);
        let is_same = bytes.all(|(a, b)| a.abs_diff(*b) <= 2);
        assert!(is_same, "{}", backend.name);

        let with_smaller = TextureData {
            width: 2,
            height: 1,
            rgba: &[255; 12],
            wrap: Wrap::Clamp,
            has_smaller: true,
        };
        let with_smaller = r.create_texture(&with_smaller).unwrap();
        for (id, first, rgba) in [
            (changed, 0, &[0; 31][..]),
            (changed, 0, &[]),
            (changed, 3, &[0; 64]),
            (changed, 4, &[0; 32]),
            (changed, u32::MAX, &[0; 32]),
            (with_smaller, 0, &[0; 8]),
        ] {
            let result = r.update_texture_rows(id, first, rgba);
            assert!(matches!(result, Err(RenderError::InvalidData(_))));
        }
        r.destroy_texture(changed);
        let result = r.update_texture_rows(changed, 0, &[0; 32]);
        assert!(matches!(result, Err(RenderError::UnknownTexture(id)) if id == changed));
    }
}

#[test]
fn backends_reject_bad_data_and_stale_ids() {
    for backend in backends() {
        let mut r = open(Some(backend.name)).unwrap();
        let v = Vertex {
            position: [0.0; 3],
            uv: [0.0; 2],
            light_uv: [0.0; 2],
            normal: [-1.0, 0.0, 0.0],
        };
        let mut mesh = |index, pieces| {
            r.create_mesh(&MeshData {
                vertices: &[v; 3],
                indices: &[0, 1, index, 0, 1, 2],
                pieces,
            })
        };
        mesh(2, &[0..3, 3..6]).unwrap();
        for (index, pieces) in [
            (3, &[][..]),
            (2, &[0..3, 3..9]),
            (2, &[0..4, 4..6]),
            (2, &[3..6, 0..3]),
        ] {
            let result = mesh(index, pieces);
            assert!(matches!(result, Err(RenderError::InvalidData(_))));
        }
        let v = ModelVertex {
            position: [0.0; 3],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0; 2],
            bones: [2, 0, 0, 0],
            weights: [u16::MAX, 0, 0, 0],
        };
        let mut model = |bone, index| {
            r.create_model_mesh(&ModelMeshData {
                vertices: &[
                    ModelVertex {
                        bones: [0, 0, 0, bone],
                        ..v
                    },
                    v,
                    v,
                ],
                indices: &[0, 1, index],
                colors: &[],
            })
        };
        let last = MAX_BONES as u8 - 1;
        assert!(matches!(model(0, 3), Err(RenderError::InvalidData(_))));
        assert!(matches!(
            model(last + 1, 2),
            Err(RenderError::InvalidData(_))
        ));
        model(last, 2).unwrap();
        let mesh = model(0, 2).unwrap();
        let albedo = r.create_texture(&TextureData {
            width: 1,
            height: 1,
            rgba: &[255; 4],
            wrap: Wrap::Clamp,
            has_smaller: false,
        });
        let albedo = albedo.unwrap();
        let light = ModelLight {
            towards: Vec3::Z,
            shadow: Vec3::ZERO,
            direct: Vec3::ONE,
        };
        let material = Material::Model {
            color: [1.0; 4],
            glow: Vec3::ZERO,
            glow_map: None,
            both_sides: false,
            albedo,
            transparency: Transparency::None,
            light,
        };
        let bones = [Mat4::IDENTITY; MAX_BONES + 1];
        let far = ModelVertex {
            bones: [0, 3, 0, 0],
            ..v
        };
        let (own, own_far) = ([v; 4], [v, v, far]);
        let mut try_draw = |material, bones, vertices| {
            let transform = Mat4::IDENTITY;
            let one = Draw {
                mesh,
                material,
                transform,
                bones,
                vertices,
                lights: 0,
            };
            draw(r.as_mut(), inside(), &[one])
        };
        // The mesh follows its third bone.
        try_draw(material, &bones[..3], &[]).unwrap();
        try_draw(material, &bones[..MAX_BONES], &[]).unwrap();
        try_draw(material, &bones[..3], &own[..3]).unwrap();
        try_draw(material, &bones[..4], &own_far).unwrap();
        for bad in [
            try_draw(material, &bones[..2], &[]),
            try_draw(material, &bones, &[]),
            try_draw(Material::Unlit { albedo }, &bones[..3], &[]),
            try_draw(material, &bones[..3], &own[..2]),
            try_draw(material, &bones[..3], &own),
            try_draw(material, &bones[..3], &own_far),
        ] {
            assert!(matches!(bad, Err(RenderError::InvalidData(_))));
        }

        let bad = TextureData {
            width: 2,
            height: 2,
            rgba: &[0; 4],
            wrap: Wrap::Clamp,
            has_smaller: false,
        };
        assert!(matches!(
            r.create_texture(&bad),
            Err(RenderError::InvalidData(_))
        ));

        // The picture, but no smaller versions of it.
        let bad = TextureData {
            rgba: &[0; 16],
            has_smaller: true,
            ..bad
        };
        assert!(matches!(
            r.create_texture(&bad),
            Err(RenderError::InvalidData(_))
        ));

        assert!(matches!(r.resize(0, 10), Err(RenderError::InvalidData(_))));

        let yard = load(r.as_mut(), YARD);
        let draws = yard.draws(None, &[], &[], Duration::ZERO);
        let mesh = draws[0].mesh;
        r.destroy_mesh(mesh);
        let result = draw(r.as_mut(), inside(), &draws);
        assert!(matches!(result, Err(RenderError::UnknownMesh(m)) if m == mesh));

        // A map's mesh has no bones, so it can't have a model's material or
        // vertices.
        let wrong_material = Draw {
            material,
            bones: &bones[..1],
            ..draws[1]
        };
        let wrong_vertices = Draw {
            vertices: &[v; 3],
            ..draws[1]
        };
        for wrong in [wrong_material, wrong_vertices] {
            let result = draw(r.as_mut(), inside(), &[wrong]);
            assert!(matches!(result, Err(RenderError::InvalidData(_))));
        }

        // Bad sprite data or unknown sprite texture must return an error.
        let bad_sprite = Sprite {
            position: Vec3::ZERO,
            size: [0.0, 1.0],
            texture: TextureId(999_999),
            color: [1.0; 4],
            brightness: 1.0,
            blend: Blend::Alpha,
        };
        let bad_frame = Frame {
            camera: inside(),
            area: None,
            clear: [0.0; 3],
            sky: None,
            fog: None,
            draws: &[],
            sprites: &[bad_sprite],
            overlay: &Overlay::default(),
            lights: &[],
        };
        assert!(matches!(
            r.render(&bad_frame),
            Err(RenderError::InvalidData(_))
        ));
        let missing_sprite = Sprite {
            size: [1.0, 1.0],
            ..bad_sprite
        };
        let missing_frame = Frame {
            sprites: &[missing_sprite],
            ..bad_frame
        };
        assert!(matches!(
            r.render(&missing_frame),
            Err(RenderError::UnknownTexture(TextureId(999_999)))
        ));
    }
}

fn sample(image: &Image, [x, y]: [f32; 2]) -> [u8; 4] {
    let at = |share: f32, size: u32| ((share * size as f32) as usize).min(size as usize - 1);
    let i = at(y, image.height) * image.width as usize + at(x, image.width);
    image.rgba.as_chunks::<4>().0[i]
}

#[test]
fn backends_draw_camera_facing_sprites_the_same() {
    // 4x4 picture with transparent outer border and solid white inner core.
    let mut pixels = vec![0u8; 4 * 4 * 4];
    for y in 0..4 {
        for x in 0..4 {
            let i = (y * 4 + x) * 4;
            let inside = (1..3).contains(&x) && (1..3).contains(&y);
            let alpha = if inside { 200 } else { 0 };
            pixels[i..i + 4].copy_from_slice(&[240, 220, 200, alpha]);
        }
    }
    let fog = Some(Fog {
        color: [0.2, 0.3, 0.4],
        near: 0.1,
        end: 15.0,
    });
    for (view_name, cam, view_fog) in [
        ("head-on", camera(Vec3::new(-4.0, 0.0, 1.0), 0.0, 0.0), None),
        (
            "angled-with-fog",
            camera(Vec3::new(-3.5, -2.5, 2.2), 0.58, -0.25),
            fog,
        ),
    ] {
        let mut reference: Option<Image> = None;
        for backend in backends() {
            let mut r = open(Some(backend.name)).unwrap();
            let tex = r
                .create_texture(&TextureData {
                    width: 4,
                    height: 4,
                    rgba: &pixels,
                    wrap: Wrap::Clamp,
                    has_smaller: false,
                })
                .unwrap();
            let sprites = [
                Sprite {
                    position: Vec3::new(0.0, -1.2, 1.0),
                    size: [1.2, 1.2],
                    texture: tex,
                    color: [1.0, 0.4, 0.2, 0.9],
                    brightness: 1.5,
                    blend: Blend::Alpha,
                },
                Sprite {
                    position: Vec3::new(0.0, 0.0, 1.0),
                    size: [1.4, 1.0],
                    texture: tex,
                    color: [0.3, 0.7, 1.0, 0.8],
                    brightness: 1.4,
                    blend: Blend::Add,
                },
                Sprite {
                    position: Vec3::new(0.0, 1.2, 1.0),
                    size: [1.2, 1.2],
                    texture: tex,
                    color: [0.3, 0.6, 0.9, 1.0],
                    brightness: 1.0,
                    blend: Blend::Multiply,
                },
            ];
            let frame = Frame {
                camera: cam,
                area: None,
                clear: [0.4, 0.4, 0.4],
                sky: None,
                fog: view_fog,
                draws: &[],
                sprites: &sprites,
                overlay: &Overlay::default(),
                lights: &[],
            };
            // Render twice to verify blend state never leaks across frames.
            r.render(&frame).unwrap();
            r.render(&frame).unwrap();
            let image = r.capture().unwrap();
            if view_fog.is_none() {
                // Center additive sprite brightens the [102, 102, 102] grey background.
                let mid = sample(&image, [0.5, 0.5]);
                assert!(
                    mid[2] > 150,
                    "{} additive sprite did not brighten center: {mid:?}",
                    backend.name
                );
            }
            match &reference {
                None => reference = Some(image),
                Some(ref_img) => {
                    let diff = difference(ref_img, &image);
                    assert!(
                        diff < 0.5,
                        "{} differed from reference by {diff:.2}% for sprites ({view_name})",
                        backend.name
                    );
                }
            }
        }
    }
}

#[test]
fn sprites_glass_and_water_draw_in_order() {
    // Camera at (-3, 0, 1.8) looks down toward (+1, 0, 0) through:
    //   1. Nearest: red-tinted alpha sprite above water at (-1.0, 0.0, 0.9)
    //   2. Middle: green translucent glass pane at (0.0, 0.0, 0.45)
    //   3. Water plane at z = 0.0 (blue)
    //   4. Furthest: bright yellow sprite under water at (1.5, 0.0, -0.5)
    // Also verify a sprite behind glass vs in front of glass composites in the right order.
    let mut reference: Option<Image> = None;
    for backend in backends() {
        let mut r = open(Some(backend.name)).unwrap();
        let make_tex = |r: &mut dyn Renderer, rgba: [u8; 4]| {
            r.create_texture(&TextureData {
                width: 1,
                height: 1,
                rgba: &rgba,
                wrap: Wrap::Clamp,
                has_smaller: false,
            })
            .unwrap()
        };
        let white = make_tex(r.as_mut(), [255, 255, 255, 255]);
        let glass_tex = make_tex(r.as_mut(), [0, 220, 0, 128]);
        let water_tex = make_tex(r.as_mut(), [20, 60, 220, 150]);
        let light = make_tex(r.as_mut(), [128, 128, 128, 255]);
        let make_quad = |r: &mut dyn Renderer, verts: [[f32; 3]; 4], normal: [f32; 3]| {
            let vertices = [
                Vertex {
                    position: verts[0],
                    normal,
                    uv: [0.0, 0.0],
                    light_uv: [0.5, 0.5],
                },
                Vertex {
                    position: verts[1],
                    normal,
                    uv: [1.0, 0.0],
                    light_uv: [0.5, 0.5],
                },
                Vertex {
                    position: verts[2],
                    normal,
                    uv: [1.0, 1.0],
                    light_uv: [0.5, 0.5],
                },
                Vertex {
                    position: verts[3],
                    normal,
                    uv: [0.0, 1.0],
                    light_uv: [0.5, 0.5],
                },
            ];
            r.create_mesh(&MeshData {
                vertices: &vertices,
                indices: &[0, 1, 2, 0, 2, 3],
                pieces: &[],
            })
            .unwrap()
        };
        let water_mesh = make_quad(
            r.as_mut(),
            [
                [-4.0, -4.0, 0.0],
                [6.0, -4.0, 0.0],
                [6.0, 4.0, 0.0],
                [-4.0, 4.0, 0.0],
            ],
            [0.0, 0.0, 1.0],
        );
        let glass_mesh = make_quad(
            r.as_mut(),
            [
                [0.0, 2.0, 0.1],
                [0.0, -2.0, 0.1],
                [0.0, -2.0, 2.0],
                [0.0, 2.0, 2.0],
            ],
            [-1.0, 0.0, 0.0],
        );
        let draws = [
            Draw {
                mesh: water_mesh,
                material: Material::Water {
                    albedo: water_tex,
                    lightmap: light,
                    glow: 0.0,
                    uv_scale: 1.0,
                    uv_offset: [0.0; 2],
                    wave: 0.0,
                },
                transform: Mat4::IDENTITY,
                bones: &[],
                vertices: &[],
                lights: 0,
            },
            Draw {
                mesh: glass_mesh,
                material: Material::Lightmapped {
                    albedo: glass_tex,
                    lightmap: light,
                    transparency: Transparency::Blended,
                    tint: Vec3::ONE,
                    glow: Vec3::ZERO,
                    uv_scale: 1.0,
                    uv_offset: [0.0; 2],
                },
                transform: Mat4::IDENTITY,
                bones: &[],
                vertices: &[],
                lights: 0,
            },
        ];
        // Left sprite is IN FRONT of glass (x = -1.0, red); right sprite is BEHIND glass (x = 1.0, red).
        // Under-water sprite is below z = 0 (yellow).
        let sprites = [
            Sprite {
                position: Vec3::new(-1.0, 0.6, 1.0),
                size: [0.8, 0.8],
                texture: white,
                color: [1.0, 0.0, 0.0, 0.5],
                brightness: 1.0,
                blend: Blend::Alpha,
            },
            Sprite {
                position: Vec3::new(1.0, -0.6, 1.0),
                size: [1.6, 1.6],
                texture: white,
                color: [1.0, 0.0, 0.0, 0.5],
                brightness: 1.0,
                blend: Blend::Alpha,
            },
            Sprite {
                position: Vec3::new(2.0, 0.0, -0.6),
                size: [1.5, 1.5],
                texture: white,
                color: [1.0, 1.0, 0.0, 0.9],
                brightness: 1.0,
                blend: Blend::Alpha,
            },
        ];
        let frame = Frame {
            camera: camera(Vec3::new(-3.0, 0.0, 1.3), 0.0, -0.22),
            area: None,
            clear: [0.0; 3],
            sky: None,
            fog: None,
            draws: &draws,
            sprites: &sprites,
            overlay: &Overlay::default(),
            lights: &[],
        };
        r.render(&frame).unwrap();
        let image = r.capture().unwrap();
        // Left side (red sprite in front of green glass): red > green.
        let front = sample(&image, [0.35, 0.36]);
        // Right side (green glass in front of red sprite): green > red.
        let behind = sample(&image, [0.56, 0.36]);
        assert!(
            front[0] > front[1] + 20,
            "{}: red sprite in front of green glass should be redder: {front:?}",
            backend.name
        );
        assert!(
            behind[1] > behind[0] + 20,
            "{}: green glass in front of red sprite should be greener: {behind:?}",
            backend.name
        );
        match &reference {
            None => reference = Some(image),
            Some(ref_img) => {
                let diff = difference(ref_img, &image);
                assert!(
                    diff < 0.5,
                    "{} differed from reference by {diff:.2}% for sprite/glass/water order",
                    backend.name
                );
            }
        }
    }
}

#[test]
fn backends_draw_marks_the_same_and_marks_stay_on_a_moving_door() {
    let map_text = b"isotope-map 1
ambient 160 160 160
spawn at -4 0 1
box min -6 -6 -0.5 max 6 6 0 texture concrete
box min 2 -4 0 max 2.5 4 4 texture metal
mark sign at 2 -1.2 1.5 facing -1 0 0 size 1.0
box min 1.5 -0.8 0 max 1.9 0.8 2.5 texture planks entity gate
entity door name gate";
    let map = (map_text::FORMAT.parse)(map_text).unwrap();
    // Surface-specific variant `hit_metal` (bright blue) vs fallback `hit` (bright red),
    // and fixed map mark `sign` (bright green).
    let files: HashMap<&str, Vec<u8>> = [
        (
            "textures/sign.png",
            png(4, 4, &[20, 230, 40, 255].repeat(16)),
        ),
        (
            "textures/hit.png",
            png(4, 4, &[235, 30, 30, 255].repeat(16)),
        ),
        (
            "textures/hit_metal.png",
            png(4, 4, &[30, 60, 240, 255].repeat(16)),
        ),
    ]
    .into_iter()
    .collect();

    let cam = camera(Vec3::new(-3.5, 0.0, 1.4), 0.0, 0.0);
    let moved_pose = Pose::new(Vec3::new(0.0, 1.6, 0.0), glam::Quat::IDENTITY, Vec3::ZERO).unwrap();
    let mut ref_closed: Option<Image> = None;
    let mut ref_open: Option<Image> = None;

    for backend in backends() {
        let mut r = open(Some(backend.name)).unwrap();
        let mut registry = assemble(isotope_editor::MODULES).unwrap();
        let assets = Assets::new(
            vec![Box::new(Files(files.clone()))],
            registry.take().unwrap(),
            None,
        );
        let mut scene = Scene::load(r.as_mut(), &map, &assets).unwrap();
        assert_eq!(scene.mark_counts(), (1, 0));

        // Dynamic mark on the metal wall should resolve `hit_metal` (blue).
        let wall_mark =
            world::Mark::new("hit", Vec3::new(2.0, 1.2, 1.5), Vec3::NEG_X, 0.9, 0.0, None).unwrap();
        scene
            .place_mark(r.as_mut(), &assets, &wall_mark, Duration::ZERO)
            .unwrap();

        // Dynamic mark on the wooden door (mover 0) falls back to `hit` (red).
        let door_mark = world::Mark::new(
            "hit",
            Vec3::new(1.5, 0.0, 1.4),
            Vec3::NEG_X,
            0.8,
            0.0,
            Some(0),
        )
        .unwrap();
        scene
            .place_mark(r.as_mut(), &assets, &door_mark, Duration::ZERO)
            .unwrap();
        assert_eq!(scene.mark_counts(), (1, 2));

        let render_at = |r: &mut dyn Renderer, scene: &Scene, pose: Pose| {
            let draws = scene.draws(None, &[], &[pose], Duration::ZERO);
            let frame = Frame {
                camera: cam,
                area: None,
                clear: [0.0; 3],
                sky: None,
                fog: None,
                draws: &draws,
                sprites: &[],
                overlay: &Overlay::default(),
                lights: &[],
            };
            r.render(&frame).unwrap();
            r.capture().unwrap()
        };

        // Closed door: red mark is right in the middle of the picture.
        let closed = render_at(r.as_mut(), &scene, Pose::HOME);
        let center_closed = sample(&closed, [0.5, 0.5]);
        assert!(
            center_closed[0] > 140 && center_closed[0] > center_closed[2] + 60,
            "{}: red door mark should appear at center when closed: {center_closed:?}",
            backend.name
        );

        // Open door (+Y shift moves door to the left of the camera looking along +X):
        // mark moves with the door to the left, and center now shows the plain wall!
        let open_img = render_at(r.as_mut(), &scene, moved_pose);
        let center_open = sample(&open_img, [0.5, 0.5]);
        assert!(
            center_open[0] < center_closed[0].saturating_sub(40),
            "{}: door mark should leave center after door opens: closed={center_closed:?} open={center_open:?}",
            backend.name
        );
        // Sample the shifted door position (left of center).
        let moved_hit = (120..260).any(|px| {
            let p = sample(&open_img, [px as f32 / 640.0, 0.5]);
            p[0] > 140 && p[0] > p[1] + 60 && p[0] > p[2] + 60
        });
        assert!(
            moved_hit,
            "{}: red mark did not stay on the moved door",
            backend.name
        );

        // Verify the blue surface-specific mark (`hit_metal` at y = +1.2, left of center)
        // and the green fixed map mark (`sign` at y = -1.2, right of center) both rendered.
        let saw_blue = (40..280).any(|px| {
            let p = sample(&closed, [px as f32 / 640.0, 0.48]);
            p[2] > 140 && p[2] > p[0] + 60
        });
        assert!(
            saw_blue,
            "{}: surface-specific hit_metal mark was not drawn in blue",
            backend.name
        );
        let saw_green = (360..600).any(|px| {
            let p = sample(&closed, [px as f32 / 640.0, 0.48]);
            p[1] > 140 && p[1] > p[0] + 60
        });
        assert!(
            saw_green,
            "{}: fixed map mark `sign` was not drawn in green",
            backend.name
        );

        for (reference, current, label) in [
            (&mut ref_closed, closed, "closed"),
            (&mut ref_open, open_img, "open"),
        ] {
            match reference {
                None => *reference = Some(current),
                Some(ref_img) => {
                    let diff = difference(ref_img, &current);
                    assert!(
                        diff < 0.5,
                        "{} differed from reference by {diff:.2}% for marks ({label})",
                        backend.name
                    );
                }
            }
        }
    }
}

#[test]
fn dynamic_marks_keep_the_global_limit_and_fade_the_oldest() {
    let map_text = b"isotope-map 1
ambient 140 140 140
spawn at -3 0 1
box min 2 -4 0 max 2.5 4 4 texture concrete
mark sign at 2 0 1 facing -1 0 0 size 0.5";
    let map = (map_text::FORMAT.parse)(map_text).unwrap();
    let mut r = open(Some("soft")).unwrap();
    let assets = Assets::new(vec![], Default::default(), None);
    let mut scene = Scene::load(r.as_mut(), &map, &assets).unwrap();
    const LIMIT: usize = 32;
    scene.set_mark_limit(r.as_mut(), LIMIT);
    assert_eq!(scene.mark_limit(), LIMIT);
    assert_eq!(scene.mark_counts(), (1, 0));

    // Stress test: rapidly place 500 dynamic marks across the wall.
    for i in 0..500u32 {
        let y = -3.0 + (i % 60) as f32 * 0.1;
        let z = 0.5 + ((i / 60) % 10) as f32 * 0.25;
        let mark =
            world::Mark::new("scorch", Vec3::new(2.0, y, z), Vec3::NEG_X, 0.3, 0.0, None).unwrap();
        let now = Duration::from_millis(u64::from(i) * 10);
        scene.place_mark(r.as_mut(), &assets, &mark, now).unwrap();
        let (fixed, dynamic) = scene.mark_counts();
        assert_eq!(fixed, 1, "fixed map marks must never be evicted");
        assert!(
            dynamic <= LIMIT,
            "dynamic mark count {dynamic} exceeded limit {LIMIT} at mark {i}"
        );
    }

    // Oldest marks near the cap should fade smoothly over time and eventually vanish.
    let before_fade = scene.oldest_mark_alpha().unwrap();
    scene.step_marks(r.as_mut(), Duration::from_millis(500 * 10 + 1000));
    let mid_fade = scene.oldest_mark_alpha().unwrap();
    assert!(
        mid_fade < before_fade,
        "oldest mark did not fade: before={before_fade} mid={mid_fade}"
    );
    scene.step_marks(r.as_mut(), Duration::from_millis(500 * 10 + 3000));
    assert!(
        scene.mark_counts().1 < LIMIT,
        "faded oldest marks should be removed and freed"
    );
}

#[test]
fn only_an_automatic_choice_falls_back() {
    let unavailable = |_: Target| Err(RenderError::Unavailable("no driver".into()));
    let broken = Backend {
        name: "broken",
        create: unavailable,
    };
    let renderers = Renderers(vec![broken, render_soft::BACKEND]);
    let error = |name| {
        let result = renderers.open(Some(name), TARGET);
        result.err().unwrap().to_string()
    };
    assert_eq!(
        error("broken"),
        "cannot draw: this renderer does not work here. broken: no driver"
    );
    assert_eq!(
        error("metal"),
        "cannot draw: this program has no renderer \"metal\", only broken and soft"
    );
    let automatic = renderers.open(None, TARGET).unwrap();
    assert_eq!(automatic.info().backend, "soft");
}

/// Every crate that a package pulls in, by name.
fn dependencies(package: &str) -> Vec<String> {
    let out = Command::new(env!("CARGO"))
        .args(["tree", "-p", package, "--prefix", "none"])
        .args(["--edges", "normal", "--offline"])
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{errors}");
    let tree = String::from_utf8(out.stdout).unwrap();
    let names = tree.lines().filter_map(|l| l.split(' ').next());
    names.map(String::from).collect()
}

/// The rule that makes swapping possible: game code never links an implementation.
#[test]
fn game_code_depends_only_on_interfaces() {
    let implementations = [
        "render_gl",
        "render_soft",
        "platform_winit",
        "platform_test",
        "physics_classic",
        "net_udp",
        "net_memory",
        "map_text",
        "material_toml",
        "texture_jpeg",
        "texture_png",
        "model_gltf",
    ];
    for package in ["game_shared", "game_client", "game_server"] {
        let found = dependencies(package);
        assert!(found.iter().any(|d| d == "physics_api"));
        for banned in implementations {
            assert!(
                !found.iter().any(|d| d == banned),
                "{package} depends on {banned}"
            );
        }
    }
}

/// Then it would not start on servers, where its commands must work.
#[cfg(target_os = "linux")]
#[test]
fn the_editor_needs_no_library_for_sound_on_linux() {
    let found = dependencies("isotope_editor");
    assert!(found.iter().any(|d| d == "audio_program"));
    for banned in ["audio_device", "cpal", "alsa", "alsa-sys"] {
        assert!(
            !found.iter().any(|d| d == banned),
            "the editor depends on {banned}"
        );
    }
}

#[test]
fn the_server_has_no_graphics() {
    let found = dependencies("isotope_server");
    assert!(found.iter().any(|d| d == "game_server"));
    for banned in [
        "render_api",
        "platform_api",
        "winit",
        "glow",
        "glutin",
        "cpal",
        "rodio",
    ] {
        assert!(
            !found.iter().any(|d| d == banned),
            "the server depends on {banned}"
        );
    }
}
