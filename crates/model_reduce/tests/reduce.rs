// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

mod heavier;

use assets::{
    Asset, Bone, Importers, Look, Mesh, Model, Offset, Point, Shape, Skeleton, Skin, Texture,
    Transform, Transparency,
};
use glam::{Mat4, Vec2, Vec3};
use heavier::heavier;
use model_reduce::reduce;
use std::collections::HashSet;

fn importers() -> Importers {
    let mut modules = modules::assemble(&[&texture_png::PngModule]).unwrap();
    modules.take().unwrap()
}

fn player() -> Model {
    let file = include_bytes!("heavier/player.glb");
    model_gltf::import(file, &importers()).unwrap()
}

/// The nearest place on a triangle, as shares of its corners.
fn nearest(p: Vec3, [a, b, c]: [Vec3; 3]) -> Vec3 {
    let (ab, ac, normal) = (b - a, c - a, (b - a).cross(c - a));
    let area = normal.length_squared();
    let v = (p - a).cross(ac).dot(normal) / area;
    let w = ab.cross(p - a).dot(normal) / area;
    if area > 0.0 && v >= 0.0 && w >= 0.0 && v + w <= 1.0 {
        return Vec3::new(1.0 - v - w, v, w);
    }
    let on_edge = |from: Vec3, to: Vec3| {
        let edge = to - from;
        let share = (p - from).dot(edge) / edge.length_squared().max(1e-12);
        share.clamp(0.0, 1.0)
    };
    let (ab, bc, ca) = (on_edge(a, b), on_edge(b, c), on_edge(c, a));
    let places = [
        Vec3::new(1.0 - ab, ab, 0.0),
        Vec3::new(0.0, 1.0 - bc, bc),
        Vec3::new(ca, 0.0, 1.0 - ca),
    ];
    let far = |s: &Vec3| p.distance_squared(a * s.x + b * s.y + c * s.z);
    places
        .into_iter()
        .min_by(|x, y| far(x).total_cmp(&far(y)))
        .unwrap()
}

/// How far a point is from the surface of a mesh, and how far its place on the
/// texture is from the one there, on the better side of an edge of the texture.
fn off(point: &Point, mesh: &Mesh, points: &[Point]) -> (f32, f32) {
    let p = Vec3::from(point.position);
    let each = mesh.triangles.iter().map(|triangle| {
        let corners = triangle.map(|i| &points[i as usize]);
        let positions = corners.map(|corner| Vec3::from(corner.position));
        let shares = nearest(p, positions);
        let [a, b, c] = positions;
        let place = a * shares.x + b * shares.y + c * shares.z;
        let [a, b, c] = corners.map(|corner| Vec2::from(corner.uv));
        let uv = a * shares.x + b * shares.y + c * shares.z;
        (p.distance(place), uv.distance(point.uv.into()))
    });
    let near: Vec<(f32, f32)> = each.filter(|(far, _)| *far < 0.02).collect();
    let far = near
        .iter()
        .map(|(far, _)| *far)
        .fold(f32::INFINITY, f32::min);
    let same = near.iter().filter(|(other, _)| *other < far + 0.002);
    (far, same.map(|(_, uv)| *uv).fold(f32::INFINITY, f32::min))
}

/// The largest one that is left without the worst hundredth.
fn most(mut numbers: Vec<f32>) -> f32 {
    numbers.sort_by(f32::total_cmp);
    numbers[numbers.len() * 99 / 100]
}

#[test]
fn a_quarter_of_a_million_triangles_become_a_usable_character() {
    let heavy = heavier(&player(), 10);
    assert_eq!(heavy.triangles(), 2640 * 10 * 10);
    let light = reduce(&heavy, 5000).unwrap();
    let count = light.triangles();
    assert!((4500..=5000).contains(&count), "{count}");
    assert_eq!(light.skeleton, heavy.skeleton);

    // Every point that is left is one of the old ones, with its weights.
    let (old, new) = (&heavy.meshes[0], &light.meshes[0]);
    let numbers = |p: &Point| (p.position.map(f32::to_bits), p.uv.map(f32::to_bits));
    let all = |mesh: &Mesh| -> HashSet<_> {
        let points = mesh.points.iter().zip(&mesh.skins);
        points
            .map(|(p, s)| (numbers(p), s.bones, s.weights))
            .collect()
    };
    assert!(all(new).is_subset(&all(old)));

    // In any pose, the surface is where it was, and so is the texture on it.
    let skeleton = heavy.skeleton.as_ref().unwrap();
    let mut poses = vec![skeleton.matrices(None, 0.0)];
    for animation in &skeleton.animations {
        let middle = animation.seconds() / 3.0;
        poses.push(skeleton.matrices(Some(animation), middle));
    }
    for (at, bones) in poses.iter().enumerate() {
        let (before, after) = (old.bent(bones, &[]), new.bent(bones, &[]));
        let sample = |points: &[Point], mesh, on: &[Point]| {
            let step = points.len() / 300;
            let points = points.iter().step_by(step);
            points.map(|p| off(p, mesh, on)).unzip()
        };
        let (gone, uvs): (Vec<_>, Vec<_>) = sample(&before, new, &after);
        let (gone, uvs) = (most(gone), most(uvs));
        // Tiny differences in the waves, as between two systems, lead to other
        // triangles. 18 such models came to at most 8 mm and 0.019.
        assert!(gone < 0.012, "pose {at}: {gone} m");
        assert!(uvs < 0.03, "pose {at}: {uvs} of the texture");
    }
}

/// A ball of `rows` rows, in two materials.
fn ball(rows: u32, flat: bool) -> Model {
    let columns = rows * 2;
    let at = |row: u32, column: u32| {
        let up = row as f32 / rows as f32 * std::f32::consts::PI;
        let around = (column % columns) as f32 / columns as f32 * std::f32::consts::TAU;
        // Exactly 0 at both ends, so that no hole is left there.
        let wide = if row.is_multiple_of(rows) {
            0.0
        } else {
            up.sin()
        };
        let normal = Vec3::new(wide * around.cos(), wide * around.sin(), up.cos());
        Point {
            position: (normal + Vec3::ZERO).into(),
            normal: normal.normalize().into(),
            uv: match row.is_multiple_of(rows) {
                true => [0.5, up],
                false => [column as f32 / columns as f32, up],
            },
        }
    };
    let half = |from: u32, to: u32, material: &str| {
        let mut points = Vec::new();
        for (row, column) in (from..to).flat_map(|row| (0..columns).map(move |c| (row, c))) {
            let [a, b, c, d] = [
                at(row, column),
                at(row + 1, column),
                at(row + 1, column + 1),
                at(row, column + 1),
            ];
            if row + 1 < rows {
                points.extend([a, b, c]);
            }
            if row > 0 {
                points.extend([a, c, d]);
            }
        }
        if flat {
            for corners in points.as_chunks_mut::<3>().0 {
                let [a, b, c] = corners.map(|p| Vec3::from(p.position));
                let normal = (b - a).cross(c - a).normalize();
                corners.iter_mut().for_each(|p| p.normal = normal.into());
            }
        }
        let corners: Vec<u32> = (0..points.len() as u32).collect();
        Mesh {
            material: material.into(),
            texture: 0,
            transparency: Transparency::None,
            look: Look::PLAIN,
            glow_texture: None,
            both_sides: false,
            colors: Vec::new(),
            moving_look: None,
            points,
            skins: Vec::new(),
            shapes: Vec::new(),
            triangles: corners.as_chunks().0.to_vec(),
        }
    };
    let meshes = vec![half(0, rows / 2, "top"), half(rows / 2, rows, "bottom")];
    let texture = Texture::new(1, 1, vec![255; 4]).unwrap();
    Model::new_source(meshes, vec![texture], None).unwrap()
}

/// Edges that only one triangle has, whatever its material is.
fn open_edges(model: &Model) -> usize {
    let mut edges = HashSet::new();
    for mesh in &model.meshes {
        for triangle in &mesh.triangles {
            let [a, b, c] = triangle.map(|i| mesh.points[i as usize].position.map(f32::to_bits));
            for (from, to) in [(a, b), (b, c), (c, a)] {
                if !edges.remove(&(to, from)) {
                    edges.insert((from, to));
                }
            }
        }
    }
    edges.len()
}

#[test]
fn materials_stay_together_without_gaps() {
    let mut ball = ball(100, false);
    ball.meshes[1].look.glow = [3.0; 3];
    assert_eq!(open_edges(&ball), 0);
    let light = reduce(&ball, 1000).unwrap();
    assert!((900..=1000).contains(&light.triangles()));
    let names: Vec<_> = light.meshes.iter().map(|m| m.material.as_str()).collect();
    assert_eq!(names, ["top", "bottom"]);
    let looks: Vec<_> = light.meshes.iter().map(|m| m.look.glow).collect();
    assert_eq!(looks, [[0.0; 3], [3.0; 3]]);
    assert_eq!(open_edges(&light), 0);
}

/// Straight as it is, nothing but the bones shows that its middle needs points.
#[test]
fn a_straight_limb_can_still_bend() {
    const ROWS: u32 = 200;
    const COLUMNS: u32 = 40;
    let mut limb = ball(4, false);
    limb.meshes.truncate(1);
    let mesh = &mut limb.meshes[0];
    (mesh.points, mesh.triangles) = (Vec::new(), Vec::new());
    for (row, column) in (0..=ROWS).flat_map(|row| (0..COLUMNS).map(move |c| (row, c))) {
        let around = column as f32 / COLUMNS as f32 * std::f32::consts::TAU;
        let z = row as f32 / ROWS as f32 * 2.0 - 1.0;
        let normal = [around.cos(), around.sin(), 0.0];
        mesh.points.push(Point {
            position: [normal[0] * 0.1, normal[1] * 0.1, z],
            normal,
            uv: [0.0; 2],
        });
        // From one bone to the other within 20 cm.
        let second = ((z / 0.2 + 0.5).clamp(0.0, 1.0) * f32::from(Skin::WHOLE)) as u16;
        let first = Skin::WHOLE - second;
        mesh.skins.push(match first >= second {
            true => Skin {
                bones: [0, 1, 0, 0],
                weights: [first, second, 0, 0],
            },
            false => Skin {
                bones: [1, 0, 0, 0],
                weights: [second, first, 0, 0],
            },
        });
        if row < ROWS {
            let right = row * COLUMNS + (column + 1) % COLUMNS;
            let at = row * COLUMNS + column;
            mesh.triangles.push([at, right, right + COLUMNS]);
            mesh.triangles.push([at, right + COLUMNS, at + COLUMNS]);
        }
    }
    let bone = |name: &str| Bone {
        name: name.into(),
        parent: None,
        rest: Transform::NONE,
        to_bone: Mat4::IDENTITY,
    };
    limb.skeleton = Some(Skeleton {
        bones: vec![bone("upper"), bone("lower")],
        shapes: Vec::new(),
        looks: Vec::new(),
        animations: Vec::new(),
        attachments: Vec::new(),
    });
    let light = reduce(&limb, 800).unwrap();
    let bones = [Mat4::IDENTITY, Mat4::from_rotation_x(1.2)];
    let (old, new) = (&limb.meshes[0], &light.meshes[0]);
    let after = new.bent(&bones, &[]);
    let gone = old
        .bent(&bones, &[])
        .iter()
        .step_by(7)
        .map(|p| off(p, new, &after).0)
        .collect();
    let gone = most(gone);
    assert!(gone < 0.01, "{gone} m");
}

/// It lies flat, so nothing but the shapes shows where it needs points. Waves run
/// through one half of it.
#[test]
fn a_flat_cloth_can_still_fold() {
    const SIDE: u32 = 60;
    let mut cloth = ball(4, false);
    cloth.meshes.truncate(1);
    let mesh = &mut cloth.meshes[0];
    let places = (0..=SIDE).flat_map(|y| (0..=SIDE).map(move |x| [x, y]));
    let points = places.map(|place| {
        let [x, y] = place.map(|n| n as f32 / SIDE as f32);
        Point {
            position: [x, y, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0; 2],
        }
    });
    mesh.points = points.collect();
    mesh.skins = vec![Skin::one(0); mesh.points.len()];
    let squares = (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| y * (SIDE + 1) + x));
    let triangles = squares.flat_map(|at| {
        let up = at + SIDE + 1;
        [[at, at + 1, up + 1], [at, up + 1, up]]
    });
    mesh.triangles = triangles.collect();
    let mut skeleton = Skeleton::still();
    for frame in 0..20 {
        skeleton.shapes.push(Shape {
            name: format!("cloth {frame}"),
            rest: 0.0,
        });
        let offsets = mesh.points.iter().zip(0..).map(|(at, point)| {
            let [x, ..] = at.position;
            let height = 0.1 * (0.5 - x).max(0.0);
            let (sin, cos) = (x * 40.0 + frame as f32 / 3.0).sin_cos();
            Offset {
                point,
                position: [0.0, 0.0, height * sin],
                normal: [-height * 40.0 * cos, 0.0, 0.0],
            }
        });
        mesh.shapes.push(offsets.collect());
    }
    cloth.skeleton = Some(skeleton);
    let light = reduce(&cloth, 400).unwrap();
    let (old, new) = (&cloth.meshes[0], &light.meshes[0]);
    // It is still smooth, so its triangles share points.
    assert!(new.points.len() < new.triangles.len());
    let mut gone = Vec::new();
    for frame in 0..20 {
        let mut weights = [0.0; 20];
        weights[frame] = 1.0;
        let after = new.shaped(&weights);
        let before = old.shaped(&weights).into_iter().step_by(7);
        gone.extend(before.map(|p| off(&p, new, &after).0));
    }
    let gone = most(gone);
    assert!(gone < 0.005, "{gone} m");
}

#[test]
fn a_flat_model_is_reduced_and_stays_flat() {
    let light = reduce(&ball(100, true), 1000).unwrap();
    assert!((900..=1000).contains(&light.triangles()));
    assert_eq!(open_edges(&light), 0);
    for mesh in &light.meshes {
        for corners in &mesh.triangles {
            let points = corners.map(|i| mesh.points[i as usize]);
            let [a, b, c] = points.map(|p| Vec3::from(p.position));
            let flat = (b - a).cross(c - a).normalize();
            assert!(points.iter().all(|p| flat.distance(p.normal.into()) < 1e-3));
            assert!(flat.dot(a) > 0.8, "a triangle of the ball looks inwards");
        }
    }
}

#[test]
fn a_flat_material_stays_flat_beside_a_smooth_one() {
    let mut mixed = ball(100, true);
    mixed.meshes[0] = ball(100, false).meshes.swap_remove(0);
    let light = reduce(&mixed, 1000).unwrap();
    let flat = |mesh: &Mesh| {
        let normals = |corners: &[u32; 3]| corners.map(|i| mesh.points[i as usize].normal);
        let same = |[a, b, c]: [[f32; 3]; 3]| a == b && b == c;
        mesh.triangles.iter().all(|corners| same(normals(corners)))
    };
    assert_eq!(
        light.meshes.iter().map(flat).collect::<Vec<_>>(),
        [false, true]
    );
}

const RED: [u8; 4] = [220, 30, 20, 255];
const CREAM: [u8; 4] = [240, 230, 200, 255];

/// A sheet with a hill and two textures, painted with what `paint` says for each place. If
/// it is flat, each square has one color, so a border has the points of both. If not, the
/// colors blend into each other within a square, and nothing else shows where they change.
fn painted(flat: bool, paint: fn(f32, f32) -> [u8; 4]) -> Model {
    const SIDE: u32 = 60;
    let mut sheet = ball(4, false);
    sheet.meshes.truncate(1);
    sheet.textures.push(sheet.textures[0].clone());
    let mesh = &mut sheet.meshes[0];
    (mesh.glow_texture, mesh.both_sides) = (Some(1), true);
    (mesh.points, mesh.triangles) = (Vec::new(), Vec::new());
    let point = |x: u32, y: u32| {
        let [x, y] = [x, y].map(|n| n as f32 / SIDE as f32);
        let hill = |n: f32| (n * std::f32::consts::PI).sin();
        let slope = |n: f32| (n * std::f32::consts::PI).cos() * std::f32::consts::PI;
        let normal = Vec3::new(-0.2 * slope(x) * hill(y), -0.2 * hill(x) * slope(y), 1.0);
        Point {
            position: [x, y, 0.2 * hill(x) * hill(y)],
            normal: normal.normalize().into(),
            uv: [x, y],
        }
    };
    for (x, y) in (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| (x, y))) {
        let middle = [x, y].map(|n| (n as f32 + 0.5) / SIDE as f32);
        let corners = [(0, 0), (1, 0), (1, 1), (0, 0), (1, 1), (0, 1)];
        for corners in corners.as_chunks::<3>().0 {
            let first = mesh.points.len() as u32;
            let corners = corners.map(|(right, up)| point(x + right, y + up));
            mesh.points.extend(corners);
            mesh.colors.extend(corners.map(|corner| {
                let [x, y] = if flat { middle } else { corner.uv };
                paint(x, y)
            }));
            mesh.triangles.push([first, first + 1, first + 2]);
            if flat {
                mesh.flatten();
            }
        }
    }
    sheet
}

/// The color of a mesh that lies over the ground, above a place.
fn color_above(mesh: &Mesh, x: f32, y: f32) -> Option<Vec3> {
    mesh.triangles.iter().find_map(|triangle| {
        let [a, b, c] = triangle.map(|i| {
            let [x, y, _] = mesh.points[i as usize].position;
            Vec2::new(x, y)
        });
        let p = Vec2::new(x, y);
        let area = (b - a).perp_dot(c - a);
        let shares = [(c - b, p - b), (a - c, p - c), (b - a, p - a)];
        let shares = shares.map(|(edge, to)| edge.perp_dot(to) / area);
        if area == 0.0 || shares.iter().any(|share| *share < -1e-4) {
            return None;
        }
        let colors = triangle.map(|i| {
            let [red, green, blue, _] = mesh.colors[i as usize].map(f32::from);
            Vec3::new(red, green, blue) / 255.0
        });
        Some((0..3).map(|i| colors[i] * shares[i]).sum())
    })
}

/// How far the colors of two meshes are apart, on average.
fn color_change(old: &Mesh, new: &Mesh) -> f32 {
    const SAMPLES: usize = 47;
    let places = (0..SAMPLES * SAMPLES).map(|i| [i % SAMPLES, i / SAMPLES]);
    let changes = places.map(|place| {
        let [x, y] = place.map(|n| (n as f32 + 0.5) / SAMPLES as f32);
        let before = color_above(old, x, y).unwrap();
        // The edge can move a little.
        color_above(new, x, y).map_or(0.0, |after| (before - after).abs().max_element())
    });
    changes.sum::<f32>() / (SAMPLES * SAMPLES) as f32
}

fn stripes(x: f32, _: f32) -> [u8; 4] {
    if ((x * 6.0) as u32).is_multiple_of(2) {
        RED
    } else {
        CREAM
    }
}

#[test]
fn a_painted_sheet_keeps_its_stripes_glow_and_backs() {
    for flat in [false, true] {
        let sheet = painted(flat, stripes);
        let light = reduce(&sheet, 300).unwrap();
        assert!(light.triangles() <= 300);
        let (old, new) = (&sheet.meshes[0], &light.meshes[0]);
        assert_eq!((new.glow_texture, new.both_sides), (Some(1), true));
        assert_eq!(light.textures, sheet.textures);

        // Every point that is left has a color that was there.
        let all = |mesh: &Mesh| -> HashSet<_> {
            assert_eq!(mesh.points.len(), mesh.colors.len());
            let points = mesh.points.iter().zip(&mesh.colors);
            points
                .map(|(p, color)| (p.position.map(f32::to_bits), *color))
                .collect()
        };
        assert!(all(new).is_subset(&all(old)), "{flat}");
        let change = color_change(old, new);
        assert!(change < 0.02, "{flat}: {change}");
    }
}

#[test]
fn only_meshes_with_colors_have_them_afterwards() {
    let mut ball = ball(60, false);
    ball.meshes[0].colors = vec![RED; ball.meshes[0].points.len()];
    let light = reduce(&ball, 600).unwrap();
    let [top, bottom] = &light.meshes[..] else {
        panic!("{} meshes", light.meshes.len());
    };
    assert_eq!(top.colors, vec![RED; top.points.len()]);
    assert!(bottom.colors.is_empty());
    assert_eq!(open_edges(&light), 0);
}

/// They would take hours.
#[test]
fn too_many_triangles_at_one_point_are_refused() {
    let fan = |sides: u32| {
        let mut fan = ball(4, false);
        fan.meshes.truncate(1);
        let point = fan.meshes[0].points[0];
        let around = (0..=sides).map(|i| {
            let angle = i as f32 / sides as f32 * std::f32::consts::TAU;
            [angle.cos(), angle.sin(), 0.0]
        });
        let places = std::iter::once([0.0; 3]).chain(around);
        let points = places.map(|position| Point { position, ..point });
        fan.meshes[0].points = points.collect();
        fan.meshes[0].triangles = (1..=sides).map(|i| [0, i, i + 1]).collect();
        reduce(&fan, 1000)
    };
    assert!(fan(5_000).unwrap().triangles() <= 1000);
    let error = fan(200_000).unwrap_err();
    assert!(error.message.contains("up to 200000 at one"), "{error}");
}

#[test]
fn a_model_that_would_lose_its_shape_is_refused() {
    let error = reduce(&ball(100, false), 3).unwrap_err();
    assert!(
        error.message.contains("without losing its shape"),
        "{error}"
    );
    let light = Model::placeholder();
    assert_eq!(reduce(&light, 12), Ok(light));
}

/// One shape lifts the ball by its height, and the other touches one half only.
#[test]
fn points_that_stay_keep_their_shapes() {
    for flat in [false, true] {
        let mut ball = ball(40, flat);
        let mut skeleton = Skeleton::still();
        for name in ["lift", "side"] {
            skeleton.shapes.push(Shape {
                name: name.into(),
                rest: 0.0,
            });
        }
        ball.skeleton = Some(skeleton);
        for (index, mesh) in ball.meshes.iter_mut().enumerate() {
            mesh.skins = vec![Skin::one(0); mesh.points.len()];
            let offsets = |normal, by: fn([f32; 3]) -> [f32; 3]| {
                let points = mesh.points.iter().zip(0..);
                let all = points.map(|(at, point)| Offset {
                    point,
                    position: by(at.position),
                    normal,
                });
                all.collect::<Vec<_>>()
            };
            let mut side = offsets([0.0; 3], |[x, ..]| [x, 0.0, 1.0]);
            side.retain(|_| index == 0);
            mesh.shapes = vec![offsets([0.0, 0.0, 0.5], |[.., z]| [0.0, 0.0, z]), side];
        }
        let light = reduce(&ball, 600).unwrap();
        assert!(light.triangles() <= 600 && light.skeleton == ball.skeleton);
        for (index, mesh) in light.meshes.iter().enumerate() {
            let moved = mesh.shaped(&[1.0, 1.0]);
            for (point, moved) in mesh.points.iter().zip(&moved) {
                let [x, y, z] = point.position;
                let expected = match index {
                    0 => [x + x, y, z + z + 1.0],
                    _ => [x, y, z + z],
                };
                let far = Vec3::from(moved.position).distance(expected.into());
                assert!(far < 1e-5, "{flat} {index}: {point:?} {moved:?}");
            }
            let lifted = mesh.shaped(&[1.0, 0.0]);
            for corners in mesh.triangles.iter().filter(|_| flat) {
                let [a, b, c] = corners.map(|i| lifted[i as usize]);
                let [p, q, r] = [a, b, c].map(|point| Vec3::from(point.position));
                let normal = (q - p).cross(r - p).normalize();
                assert!(normal.distance(a.normal.into()) < 1e-3);
            }
            if !flat {
                let leans = mesh.shapes[0].iter().map(|offset| offset.normal);
                assert_eq!(leans.len(), mesh.points.len());
                assert!(leans.into_iter().all(|lean| lean == [0.0, 0.0, 0.5]));
            }
        }
    }
}

#[test]
fn a_written_model_is_read_as_it_was() {
    let model = player();
    let again = model_gltf::import(&model_gltf::write(&model, None), &importers()).unwrap();
    assert_eq!(again.textures, model.textures);
    assert_eq!(again.triangles(), model.triangles());
    let (old, new) = (
        model.skeleton.as_ref().unwrap(),
        again.skeleton.as_ref().unwrap(),
    );
    assert_eq!(new.animations.len(), old.animations.len());
    let same = |a: Vec<Mat4>, b: Vec<Mat4>| {
        let points = model.meshes[0].bent(&a, &[]).into_iter();
        for (a, b) in points.zip(again.meshes[0].bent(&b, &[])) {
            let far = Vec3::from(a.position).distance(b.position.into());
            assert!(far < 1e-4 && a.uv == b.uv, "{a:?} {b:?}");
            assert!(Vec3::from(a.normal).distance(b.normal.into()) < 1e-3);
        }
    };
    same(old.matrices(None, 0.0), new.matrices(None, 0.0));
    for (a, b) in old.animations.iter().zip(&new.animations) {
        assert_eq!((&a.name, a.seconds()), (&b.name, b.seconds()));
        for at in [0.0, a.seconds() / 3.0, a.seconds()] {
            same(old.matrices(Some(a), at), new.matrices(Some(b), at));
        }
    }
}
