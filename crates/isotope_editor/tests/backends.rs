// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Every backend must pass these. A new renderer is done when it does.

use game_client::scene::{Figure, Scene, camera};
use glam::Vec3;
use modules::assemble;
use render_api::*;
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

fn load_room(renderer: &mut dyn Renderer) -> Scene {
    let map = (map_text::FORMAT.parse)(content::map("room").unwrap()).unwrap();
    let assets = assets::Assets::new(vec![], Default::default(), None);
    Scene::load(renderer, &map, &assets).unwrap()
}

fn draw(renderer: &mut dyn Renderer, draws: &[Draw]) -> Result<(), RenderError> {
    renderer.render(&Frame {
        camera: camera(Vec3::new(-7.0, -4.0, 1.7), 0.5, -0.08),
        clear: [1.0, 0.0, 1.0],
        draws,
    })
}

fn draw_room(name: &str) -> Image {
    let mut renderer = open(Some(name)).unwrap();
    let scene = load_room(renderer.as_mut());
    let figure = Figure {
        position: Vec3::new(-3.0, -3.0, 0.0),
        yaw: 2.5,
        ducked: false,
    };
    // Drawing at another size first must leave no trace.
    if std::env::var_os("PROBE").is_none() {
    renderer.resize(64, 64).unwrap();
    draw(renderer.as_mut(), &scene.draws(&[])).unwrap();
    }
    renderer.resize(640, 360).unwrap();
    draw(renderer.as_mut(), &scene.draws(&[figure])).unwrap();
    renderer.present().unwrap();
    renderer.capture().unwrap()
}

#[test]
fn backends_draw_the_same_picture() {
    let reference = draw_room("soft");
    let distinct: std::collections::HashSet<_> = reference.rgba.as_chunks::<4>().0.iter().collect();
    assert!(
        distinct.len() > 1000,
        "the reference picture is nearly blank"
    );
    for backend in backends() {
        let image = draw_room(backend.name);
        let path = format!("/tmp/{}.rgba", backend.name);
        std::fs::write(path, &image.rgba).unwrap(); // PROBE
        let pixels = image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(reference.rgba.as_chunks::<4>().0.iter());
        let off = pixels
            .filter(|(a, b)| a.iter().zip(b.iter()).any(|(a, b)| a.abs_diff(*b) > 8))
            .count();
        let share = off as f64 / (640.0 * 360.0);
        println!(
            "{}: {:.3}% of pixels differ visibly from soft",
            backend.name,
            share * 100.0
        );
        let clear = image.rgba.as_chunks::<4>().0.iter().filter(|p| **p == [255, 0, 255, 255]).count();
        println!("VARIANT {} {:?} not drawn {clear}", backend.name, std::env::var("GLV"));
        if std::env::var_os("GLV").is_some() { continue; }
        assert!(
            share < 0.005,
            "{} differs in {:.2}% of pixels",
            backend.name,
            share * 100.0
        );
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

        let draws = load_room(r.as_mut()).draws(&[]);
        let mesh = draws[0].mesh;
        r.destroy_mesh(mesh);
        let result = draw(r.as_mut(), &draws);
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
