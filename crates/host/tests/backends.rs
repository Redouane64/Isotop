// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Every backend must pass these. A new renderer is done when it does.

use host::{BACKENDS, open};
use render_api::*;
use std::process::Command;

const TARGET: Target = Target::Offscreen {
    width: 640,
    height: 360,
};

fn draw_room(name: &str) -> Image {
    let mut renderer = open(Some(name), TARGET).unwrap();
    let room = game_room::Room::load(renderer.as_mut()).unwrap();
    renderer.render(&room.frame()).unwrap();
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
    for backend in BACKENDS {
        let image = draw_room(backend.name);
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
    for backend in BACKENDS {
        let mut r = open(Some(backend.name), TARGET).unwrap();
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

        let room = game_room::Room::load(r.as_mut()).unwrap();
        let mesh = room.frame().draws[0].mesh;
        r.destroy_mesh(mesh);
        assert!(matches!(r.render(&room.frame()), Err(RenderError::UnknownMesh(m)) if m == mesh));
    }
}

#[test]
fn a_named_backend_never_falls_back() {
    assert!(matches!(
        open(Some("metal"), TARGET),
        Err(RenderError::Unavailable(_))
    ));
}

/// The rule that makes swapping possible: the game never links a renderer.
#[test]
fn the_game_does_not_depend_on_any_backend() {
    let out = Command::new(env!("CARGO"))
        .args([
            "tree",
            "-p",
            "game_room",
            "--prefix",
            "none",
            "--edges",
            "normal",
            "--offline",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let tree = String::from_utf8(out.stdout).unwrap();
    assert!(tree.contains("render_api"));
    for banned in ["render_gl", "render_soft", "glow", "khronos-egl"] {
        assert!(
            !tree.lines().any(|l| l.starts_with(banned)),
            "game_room depends on {banned}"
        );
    }
}
