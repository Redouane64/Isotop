// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Every backend must pass these. A new renderer is done when it does.

use assets::{Assets, Name, Source, Stamp};
use game_client::model;
use game_client::scene::{Figure, Scene, camera};
use glam::Vec3;
use modules::assemble;
use render_api::*;
use std::collections::{HashMap, HashSet};
use std::f32::consts::PI;
use std::io::Write;
use std::process::Command;
use std::time::Duration;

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
/// clip. Only virtual Macs without a graphics card use it, such as GitHub's.
fn clips_wrongly(info: &Info) -> bool {
    cfg!(target_os = "macos") && info.device.starts_with("Apple Software Renderer")
}

fn draw(renderer: &mut dyn Renderer, camera: Camera, draws: &[Draw]) -> Result<(), RenderError> {
    renderer.render(&Frame {
        camera,
        clear: [0.0; 3],
        draws,
        overlay: &Overlay::default(),
    })
}

fn draw_map(renderer: &mut dyn Renderer, map: &[u8], camera: Camera) -> Image {
    let scene = load(renderer, map);
    let figure = Figure {
        position: Vec3::new(-3.0, -3.0, 0.0),
        yaw: 2.5,
        ducked: false,
    };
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
        &scene.draws(None, &[figure], &[], Duration::ZERO),
    )
    .unwrap();
    renderer.present().unwrap();
    renderer.capture().unwrap()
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
        let mut picture = |movers: &[Vec3]| {
            let draws = scene.draws(None, &[], movers, Duration::ZERO);
            draw(renderer.as_mut(), camera(Vec3::ZERO, 0.0, 0.0), &draws).unwrap();
            renderer.capture().unwrap()
        };
        let closed = picture(&[]);
        // Not every driver draws the same frame twice without any difference.
        let percent = difference(&closed, &picture(&[Vec3::ZERO]));
        assert!(percent < 0.5, "{}: {percent}% differs", backend.name);
        let open = picture(&[Vec3::Z * 20.0]);
        let percent = difference(&closed, &open);
        assert!(percent > 50.0, "{}: only {percent}% changed", backend.name);
        // Both show the wall.
        let percent = difference(&open, &picture(&[Vec3::Y * 20.0]));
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
    (movers, time): (&[Vec3], Duration),
) -> Image {
    let mut registry = assemble(isotope_editor::MODULES).unwrap();
    let files = Files(files.iter().cloned().collect());
    let importers = registry.take().unwrap();
    let assets = Assets::new(vec![Box::new(files)], importers, None);
    let map = (map_text::FORMAT.parse)(map.as_bytes()).unwrap();
    let mut renderer = open(Some(backend)).unwrap();
    let scene = Scene::load(renderer.as_mut(), &map, &assets).unwrap();
    draw(
        renderer.as_mut(),
        camera,
        &scene.draws(None, &[], movers, time),
    )
    .unwrap();
    // A second frame must not see what the first one left.
    draw(
        renderer.as_mut(),
        camera,
        &scene.draws(None, &[], movers, time),
    )
    .unwrap();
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
    let file = include_bytes!("../../../examples/showcase/models/drum.glb");
    let model = model_gltf::import(file, &registry.take().unwrap()).unwrap();
    let mut first: Option<Image> = None;
    for backend in backends() {
        let mut renderer = open(Some(backend.name)).unwrap();
        let draws = model::draws(renderer.as_mut(), &model).unwrap();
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
                    (&[red], Duration::ZERO),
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

#[test]
fn backends_reject_bad_data_and_stale_ids() {
    for backend in backends() {
        let mut r = open(Some(backend.name)).unwrap();
        let v = Vertex {
            position: [0.0; 3],
            uv: [0.0; 2],
            light_uv: [0.0; 2],
        };
        let bad = MeshData {
            vertices: &[v; 3],
            indices: &[0, 1, 3],
        };
        assert!(matches!(
            r.create_mesh(&bad),
            Err(RenderError::InvalidData(_))
        ));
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

        let draws = load(r.as_mut(), YARD).draws(None, &[], &[], Duration::ZERO);
        let mesh = draws[0].mesh;
        r.destroy_mesh(mesh);
        let result = draw(r.as_mut(), inside(), &draws);
        assert!(matches!(result, Err(RenderError::UnknownMesh(m)) if m == mesh));
    }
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
    assert_eq!(error("broken"), "renderer unavailable: broken: no driver");
    assert_eq!(
        error("metal"),
        "renderer unavailable: no such renderer in this build"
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
