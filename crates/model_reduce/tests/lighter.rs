// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use assets::{
    Animation, Assets, Embedded, Lighter, LighterVersion, Mesh, Model, Offset, Point, Shape,
    ShapeTrack, Skeleton, Skin, Texture, Transparency,
};
use model_reduce::{LighterModule, lighter};
use modules::Module;
use std::collections::HashSet;
use std::time::{Duration, Instant};

const PLAYER: &[u8] = include_bytes!("../../../test-files/models/player.glb");
const WRENCH: &[u8] = include_bytes!("../../../test-files/models/wrench.glb");

fn assets(files: &'static [(&str, &[u8])]) -> Assets {
    let modules: [&dyn Module; 3] = [
        &texture_png::PngModule,
        &model_gltf::GltfModule,
        &LighterModule,
    ];
    let importers = modules::assemble(&modules).unwrap().take().unwrap();
    Assets::new(vec![Box::new(Embedded(files))], importers, None)
}

fn triangles(lighter: &Lighter, model: &Model) -> [Option<usize>; 2] {
    let versions = lighter.of(model);
    versions.map(|version| version.map(LighterVersion::triangles))
}

/// A cloth of this many squares on each side, which shapes move.
fn cloth(side: u32, shapes: u32) -> Model {
    let (mut points, mut triangles) = (Vec::new(), Vec::new());
    for (row, column) in (0..=side).flat_map(|row| (0..=side).map(move |c| (row, c))) {
        let (x, z) = (column as f32 / side as f32, row as f32 / side as f32);
        points.push(Point {
            position: [x, 0.0, z],
            normal: [0.0, -1.0, 0.0],
            uv: [x, z],
        });
        if row < side && column < side {
            let at = row * (side + 1) + column;
            triangles.push([at, at + 1, at + side + 2]);
            triangles.push([at, at + side + 2, at + side + 1]);
        }
    }
    let offsets = |shape: u32| {
        let moved = points.iter().zip(0..).map(|(point, index)| {
            let x = point.position[0];
            let (sin, cos) = (x * 9.0 + shape as f32 * 0.2).sin_cos();
            Offset {
                point: index,
                position: [0.0, 0.2 * x * sin, 0.0],
                // As steep as the wave is there.
                normal: [0.2 * sin + 1.8 * x * cos, 0.0, 0.0],
            }
        });
        moved.collect()
    };
    let track = |shape: u32| ShapeTrack {
        shape,
        step: false,
        times: [0, 1, 2].map(|n| (shape + n) as f32 / 24.0).into(),
        weights: vec![0.0, 1.0, 0.0],
    };
    let mut skeleton = Skeleton::still();
    let shape = |shape: u32| Shape {
        name: shape.to_string(),
        rest: 0.0,
    };
    skeleton.shapes = (0..shapes).map(shape).collect();
    skeleton.animations = vec![Animation {
        name: "wave".into(),
        repeats: true,
        events: Vec::new(),
        tracks: Vec::new(),
        shapes: (0..shapes).map(track).collect(),
        looks: Vec::new(),
    }];
    let mesh = Mesh {
        skins: vec![Skin::one(0); points.len()],
        glow_texture: None,
        both_sides: false,
        colors: Vec::new(),
        shapes: (0..shapes).map(offsets).collect(),
        points,
        triangles,
        ..plain()
    };
    Model::new(vec![mesh], white(), Some(skeleton)).unwrap()
}

fn plain() -> Mesh {
    Mesh {
        look: assets::Look::PLAIN,
        glow_texture: None,
        both_sides: false,
        colors: Vec::new(),
        moving_look: None,
        material: "plain".into(),
        texture: 0,
        transparency: Transparency::None,
        points: Vec::new(),
        skins: Vec::new(),
        shapes: Vec::new(),
        triangles: Vec::new(),
    }
}

fn white() -> Vec<Texture> {
    vec![Texture::new(1, 1, vec![255; 4]).unwrap()]
}

#[test]
fn the_file_of_a_model_also_gives_its_lighter_versions() {
    let assets = assets(&[("models/player.glb", PLAYER), ("models/wrench.glb", WRENCH)]);
    let model = assets.load::<Model>("models/player.glb").get();
    assert!(assets.can_make::<Lighter>("models/player.glb"));
    assert!(!assets.can_make::<Lighter>("models/player.png"));
    let handle = assets.load::<Lighter>("models/player.glb");
    assert_eq!(handle.problem(), None);
    let lighter = handle.get();
    let [Some(far), Some(farthest)] = lighter.of(&model) else {
        panic!("{:?}", triangles(&lighter, &model));
    };
    assert!(far.triangles() * 10 <= model.triangles() * 7);
    assert!(farthest.triangles() * 2 <= model.triangles());
    assert!(0.0 < far.change && far.change < farthest.change && farthest.change < 0.02);

    // Every point that is left is one of the old ones, with its weights.
    let numbers = |mesh: &Mesh| -> HashSet<_> {
        let points = mesh.points.iter().zip(&mesh.skins);
        points
            .map(|(p, s)| (p.position.map(f32::to_bits), s.bones, s.weights))
            .collect()
    };
    assert!(numbers(&farthest.meshes[0]).is_subset(&numbers(&model.meshes[0])));

    // So few triangles cost nothing.
    let model = assets.load::<Model>("models/wrench.glb").get();
    let lighter = assets.load::<Lighter>("models/wrench.glb").get();
    assert_eq!(triangles(&lighter, &model), [None, None]);
}

#[test]
fn a_cloth_keeps_its_shapes_and_takes_no_seconds() {
    let model = cloth(43, Skeleton::MAX_SHAPES as u32);
    let offsets: usize = model.meshes[0].shapes.iter().map(Vec::len).sum();
    assert!(offsets > Model::MAX_OFFSETS * 9 / 10, "{offsets}");
    let start = Instant::now();
    let lighter = lighter(&model);
    // About half a second while nothing else runs, without optimization.
    assert!(start.elapsed() < Duration::from_secs(15));
    let [Some(_), Some(farthest)] = lighter.of(&model) else {
        panic!("{:?}", triangles(&lighter, &model));
    };
    assert!(farthest.triangles() * 2 <= model.triangles());
    let mesh = &farthest.meshes[0];
    assert!(
        mesh.shapes
            .iter()
            .all(|shape| shape.len() == mesh.points.len())
    );
}

/// Its versions are for places from where stripes this wide still show.
#[test]
fn a_painted_cloth_keeps_its_colors_glow_and_backs() {
    let mut model = cloth(40, 1);
    model.textures.extend(white());
    let mesh = &mut model.meshes[0];
    let (red, blue) = ([255, 0, 0, 255], [0, 0, 255, 255]);
    let stripe = |point: &Point| ((point.position[0] * 4.0) as u32).is_multiple_of(2);
    let colors = mesh
        .points
        .iter()
        .map(|point| if stripe(point) { red } else { blue });
    mesh.colors = colors.collect();
    (mesh.glow_texture, mesh.both_sides) = (Some(1), true);
    let lighter = lighter(&model);
    let [Some(far), Some(farthest)] = lighter.of(&model) else {
        panic!("{:?}", triangles(&lighter, &model));
    };
    for version in [far, farthest] {
        let mesh = &version.meshes[0];
        assert_eq!((mesh.glow_texture, mesh.both_sides), (Some(1), true));
        assert_eq!(mesh.colors.len(), mesh.points.len());
        for (point, color) in mesh.points.iter().zip(&mesh.colors) {
            assert_eq!(*color, if stripe(point) { red } else { blue });
        }
    }
}

/// Many sheets, each as large as the whole model.
#[test]
fn a_model_that_would_take_minutes_has_no_versions() {
    let corner = |x, z| Point {
        position: [x, 0.0, z],
        normal: [0.0, -1.0, 0.0],
        uv: [0.0; 2],
    };
    let sheets = (0..16_000).map(|i| i as f32 * 0.01);
    let points = sheets.flat_map(|n| {
        [
            corner(n, 0.0),
            corner(1000.0 - n, 0.1),
            corner(n / 2.0, 1000.0 - n),
        ]
    });
    let mesh = Mesh {
        points: points.collect(),
        triangles: (0..16_000).map(|i| [i * 3, i * 3 + 1, i * 3 + 2]).collect(),
        ..plain()
    };
    let model = Model::new(vec![mesh], white(), None).unwrap();
    let start = Instant::now();
    assert_eq!(lighter(&model), Lighter::none());
    assert!(start.elapsed() < Duration::from_secs(15));
}
