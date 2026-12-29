// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Every backend must pass these. A new renderer is done when it does.

use game_client::scene::{Figure, Scene, camera};
use glam::Vec3;
use modules::assemble;
use render_api::*;
use std::collections::HashSet;
use std::io::Write;
use std::process::Command;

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
    draw(renderer, camera, &scene.draws(&[], &[])).unwrap();
    renderer.resize(640, 360).unwrap();
    draw(renderer, camera, &scene.draws(&[figure], &[])).unwrap();
    renderer.present().unwrap();
    renderer.capture().unwrap()
}

#[test]
fn shapes_of_entities_are_drawn_where_they_moved() {
    let map = b"isotope-map 1
ambient 255 255 255
spawn at 0 0 0
entity door name door
box min 3 -9 -9 max 4 9 9 texture crate entity door
box min 8 -9 -9 max 9 9 9 texture metal";
    for backend in backends() {
        let mut renderer = open(Some(backend.name)).unwrap();
        let scene = load(renderer.as_mut(), map);
        let mut picture = |movers: &[Vec3]| {
            let draws = scene.draws(&[], movers);
            draw(renderer.as_mut(), camera(Vec3::ZERO, 0.0, 0.0), &draws).unwrap();
            renderer.capture().unwrap().rgba
        };
        let closed = picture(&[]);
        assert!(closed == picture(&[Vec3::ZERO]));
        let open = picture(&[Vec3::Z * 20.0]);
        assert!(open != closed, "{} left the door closed", backend.name);
        assert!(open == picture(&[Vec3::Y * 20.0]), "both show the wall");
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
        };
        assert!(matches!(
            r.create_texture(&bad),
            Err(RenderError::InvalidData(_))
        ));

        assert!(matches!(r.resize(0, 10), Err(RenderError::InvalidData(_))));

        let draws = load(r.as_mut(), YARD).draws(&[], &[]);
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
        "texture_png",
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
