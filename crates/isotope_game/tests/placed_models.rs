// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Models that a map places, as players see them.

use assets::{
    Animation, Assets, Error, Folder, Look, Mesh, Model, Point, Skeleton, Skin, Texture, Track,
    Transparency, Values,
};
use game_client::loading::Contents;
use game_client::scene::{Scene, Statistics, camera};
use game_client::versions::LastVersions;
use game_client::view::View;
use glam::{Mat4, Quat, Vec3, vec3};
use isotope_game::MODULES;
use map_build::{Quality, Settings};
use physics_api::Pose;
use render_api::*;
use std::collections::HashSet;
use std::f32::consts::FRAC_PI_2;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const SIZE: u32 = 100;
/// A busy computer can be this late.
const LATE: Duration = Duration::from_secs(20);

/// Two rooms with a wall between them. Everything is gray.
const ROOMS: &str = "isotope-map 1
ambient 200 200 200
spawn at 0 0 0
box min -5 -5 -1 max 15 5 0 texture bricks
box min -5 -5 4 max 15 5 5 texture bricks
box min -5 -5 0 max -4 5 4 texture bricks
box min 14 -5 0 max 15 5 4 texture bricks
box min -4 -5 0 max 14 -4 4 texture bricks
box min -4 4 0 max 14 5 4 texture bricks
box min 5 -4 0 max 6 4 4 texture bricks
";

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
/// The triangles of `block`.
const BLOCK: usize = 12;

/// A block from its origin to these corners, in one color.
fn block(size: Vec3, color: [u8; 4]) -> Vec<u8> {
    model_gltf::write(&block_model(size, color), None)
}

fn block_model(size: Vec3, color: [u8; 4]) -> Model {
    let (mut points, mut triangles) = (Vec::new(), Vec::new());
    for axis in 0..3 {
        let (next, last) = ((axis + 1) % 3, (axis + 2) % 3);
        for (end, order) in [(0.0, [0, 2, 1, 0, 3, 2]), (1.0, [0, 1, 2, 0, 2, 3])] {
            let first = points.len() as u32;
            let mut normal = [0.0; 3];
            normal[axis] = end * 2.0 - 1.0;
            for (a, b) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                let mut position = [0.0; 3];
                position[axis] = end * size[axis];
                position[next] = a * size[next];
                position[last] = b * size[last];
                points.push(Point {
                    position,
                    normal,
                    uv: [0.5; 2],
                });
            }
            let order: [u32; 6] = order;
            triangles.extend(order.map(|i| first + i).as_chunks::<3>().0);
        }
    }
    let texture = Texture {
        width: 1,
        height: 1,
        rgba: color.into(),
        reduced_from: None,
    };
    let mesh = Mesh {
        material: "paint".into(),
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
        triangles,
    };
    Model {
        meshes: vec![mesh],
        textures: vec![texture],
        skeleton: None,
    }
}

/// A project of its own, which is deleted at the end, and what shows it.
struct Studio {
    folder: PathBuf,
    assets: Assets,
    renderer: Counting,
}

impl Studio {
    fn new(name: &str) -> Self {
        let name = format!("isotope-placed-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(folder.join("models")).unwrap();
        let importers = modules::assemble(MODULES).unwrap().take().unwrap();
        let source = Folder::open(&folder).unwrap();
        let target = Target::Offscreen {
            width: SIZE,
            height: SIZE,
        };
        Self {
            folder,
            assets: Assets::new(vec![Box::new(source)], importers, None),
            renderer: Counting {
                renderer: (render_soft::BACKEND.create)(target).unwrap(),
                meshes: HashSet::new(),
                textures: HashSet::new(),
            },
        }
    }

    fn write(&self, name: &str, bytes: impl AsRef<[u8]>) {
        std::fs::write(self.folder.join("models").join(name), bytes).unwrap();
    }

    /// From `test-files`.
    fn copy(&self, name: &str) {
        let files = concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-files/models/");
        self.write(name, std::fs::read(format!("{files}{name}")).unwrap());
    }

    fn contents(&self, models: &str) -> Contents {
        self.contents_of(ROOMS, models)
    }

    fn contents_of(&self, place: &str, models: &str) -> Contents {
        let map = map_text::parse(format!("{place}{models}").as_bytes()).unwrap();
        let settings = Settings::new(Quality::Preview);
        Contents::load(&map, &self.assets, settings, |_| true).unwrap()
    }

    fn scene(&mut self, models: &str) -> Scene {
        self.scene_of(ROOMS, models)
    }

    fn scene_of(&mut self, place: &str, models: &str) -> Scene {
        let contents = self.contents_of(place, models);
        Scene::new(&mut self.renderer, contents).unwrap()
    }

    /// Straight ahead from the first room, as high as `eye`.
    fn picture(&mut self, scene: &Scene) -> Picture {
        self.picture_at(scene, Duration::ZERO)
    }

    /// The scene must know the time already.
    fn picture_at(&mut self, scene: &Scene, time: Duration) -> Picture {
        let frame = Frame {
            camera: eyes(),
            area: None,
            clear: [0.0; 3],
            sky: None,
            fog: None,
            draws: &scene.draws(Some(&view()), &[], &[], time),
            sprites: &[],
            overlay: &Overlay::default(),
            lights: &[],
        };
        self.renderer.render(&frame).unwrap();
        Picture(self.renderer.capture().unwrap())
    }
}

impl Drop for Studio {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn eyes() -> Camera {
    camera(vec3(-3.0, 0.0, 1.0), 0.0, 0.0)
}

fn view() -> View<'static> {
    View::new(&eyes(), 1.0)
}

struct Picture(Image);

impl Picture {
    /// What of the wall at the end of the first room is in this color: the smallest and
    /// largest Y and Z, in metres at a distance of `away`.
    fn colored(&self, color: usize, away: f32) -> Option<[f32; 4]> {
        let half = SIZE as f32 / 2.0;
        let metres = (eyes().fov_y / 2.0).tan() * away / half;
        let pixels = self.0.rgba.as_chunks::<4>().0.iter().enumerate();
        let others = |p: &[u8; 4]| (0..3).filter(|i| *i != color).map(|i| p[i]).max();
        let shown = pixels.filter(|(_, p)| p[color] > 30 && others(p) < Some(p[color] / 4));
        shown.fold(None, |found, (i, _)| {
            let (x, y) = (i as u32 % SIZE, i as u32 / SIZE);
            let left = (half - x as f32) * metres;
            let up = (half - y as f32) * metres + eyes().position.z;
            let [a, b, c, d] = found.unwrap_or([f32::MAX, f32::MIN, f32::MAX, f32::MIN]);
            Some([
                a.min(left - metres),
                b.max(left),
                c.min(up - metres),
                d.max(up),
            ])
        })
    }
}

fn assert_near(found: Option<[f32; 4]>, expected: [f32; 4]) {
    let found = found.expect("the model shows");
    let pairs = found.iter().zip(expected);
    let is_near = pairs.into_iter().all(|(a, b)| (a - b).abs() < 0.12);
    assert!(is_near, "{found:?} instead of {expected:?}");
}

#[test]
fn a_model_is_at_its_place_turned_and_scaled() {
    let mut studio = Studio::new("place");
    studio.write("plank.glb", block(vec3(0.5, 0.05, 1.0), RED));
    // Its front is 4 metres from the eye. The side is seen as well, further away.
    let scene = studio.scene("model plank at 1 1 0");
    let shown = studio.picture(&scene).colored(0, 4.0);
    assert_near(shown, [4.0 / 4.5, 1.05, 0.0, 1.0]);
    // Its longer side is now across, and twice as long.
    let scene = studio.scene("model plank at 1 -1 0.5 turn 90 scale 2");
    let shown = studio.picture(&scene).colored(0, 3.9);
    assert_near(shown, [-1.0, 0.0, 0.5, 2.5]);
}

#[test]
fn a_model_behind_a_wall_is_not_drawn() {
    let mut studio = Studio::new("hidden");
    studio.write("block.glb", block(Vec3::ONE, RED));
    let count = |scene: &Scene| scene.statistics(&view(), &[]);
    let empty = studio.scene("");
    let empty = count(&empty);
    assert!(empty.visible_areas < empty.areas);
    for (models, all, drawn) in [
        ("model block at 2 0 0", 1, 1),
        ("model block at 9 0 0", 1, 0),
        // Behind the eye.
        ("model block at -4 3 0", 1, 0),
        (
            "model block at 2 0 0\nmodel block at 2 2 0\nmodel block at 9 0 0",
            3,
            2,
        ),
        ("model block at 2 0 0 entity a\nentity a name a", 1, 1),
    ] {
        let scene = studio.scene(models);
        let expected = Statistics {
            triangles: empty.triangles + all * BLOCK,
            drawn_triangles: empty.drawn_triangles + drawn * BLOCK,
            ..empty
        };
        assert_eq!(count(&scene), expected, "{models}");
    }
}

#[test]
fn a_model_of_an_entity_shows_where_that_is_now_in_the_light_there() {
    let mut studio = Studio::new("moved");
    studio.write("block.glb", block(Vec3::ONE, [255; 4]));
    // The lamp is only in the first room.
    let map = "light at 0 3 1 color 255 255 255 brightness 60 radius 9
entity a name a
entity b name b
model block at 9 -1 0 entity b";
    let scene = studio.scene(map);
    let shown = |view: Option<&View>, movers: &[Pose]| {
        let draws = scene.draws(view, &[], movers, Duration::ZERO);
        let models = draws.iter().filter_map(|draw| match draw.material {
            Material::Model { light, .. } => {
                let sum = (light.direct + light.shadow).element_sum();
                Some((draw.transform.w_axis.truncate(), sum))
            }
            _ => None,
        });
        models.collect::<Vec<_>>()
    };
    let view = view();
    let triangles = |movers: &[Pose]| scene.statistics(&view, movers).drawn_triangles;
    // Hidden at first, and then in front of the eye.
    let [(home, dark)] = shown(None, &[])[..] else {
        panic!("not one model");
    };
    assert_eq!(home, vec3(9.0, -1.0, 0.0));
    assert!(shown(Some(&view), &[]).is_empty());
    let movers = [vec3(-9.0, 0.0, 0.0).into()];
    let [(place, lit)] = shown(Some(&view), &movers)[..] else {
        panic!("not one model");
    };
    assert_eq!(place, vec3(0.0, -1.0, 0.0));
    assert!(lit > 1.5 * dark, "{lit} {dark}");
    assert_eq!(triangles(&movers), triangles(&[]) + BLOCK);
    let gone = [Pose::GONE];
    assert!(shown(Some(&view), &gone).is_empty());
    assert_eq!(triangles(&gone), triangles(&[]));
}

#[test]
fn a_model_of_an_entity_shows_where_that_turned_it() {
    let mut studio = Studio::new("turned");
    studio.write("plank.glb", block(vec3(0.2, 3.0, 0.2), RED));
    // It lies along Y, and begins just left of what the picture shows.
    let scene = studio.scene("entity a name a\nmodel plank at -2.5 1 1 entity a");
    let turned = |angle| {
        let turn = Quat::from_rotation_z(angle);
        Pose::new(Vec3::ZERO, turn, vec3(-2.5, 1.0, 1.0)).unwrap()
    };
    let (ahead, behind) = (turned(-FRAC_PI_2), turned(FRAC_PI_2));
    let draws = scene.draws(None, &[], &[ahead], Duration::ZERO);
    let is_model = |draw: &&Draw| matches!(draw.material, Material::Model { .. });
    let model = draws.iter().find(is_model).unwrap();
    let end = model.transform.transform_point3(Vec3::Y * 3.0);
    assert!(end.distance(vec3(0.5, 1.0, 1.0)) < 1e-5, "{end}");
    let view = view();
    let triangles = |movers: &[Pose]| scene.statistics(&view, movers).drawn_triangles;
    let nothing = triangles(&[Pose::GONE]);
    assert_eq!(triangles(&[]), nothing);
    assert_eq!(triangles(&[ahead]), nothing + BLOCK);
    assert_eq!(triangles(&[behind]), nothing);
}

#[test]
fn a_model_is_lit_where_it_is_although_its_middle_is_in_the_floor() {
    let mut studio = Studio::new("light");
    studio.write("block.glb", block(Vec3::ONE, [255; 4]));
    let light = |studio: &mut Studio, map: &str| {
        let scene = studio.scene(map);
        let draws = scene.draws(None, &[], &[], Duration::ZERO);
        let lights = draws.iter().filter_map(|draw| match draw.material {
            Material::Model { light, .. } => Some(light),
            _ => None,
        });
        lights.collect::<Vec<_>>()
    };
    // The lamp is only in the first room, on the left of the model there.
    let map = "light at 0 3 1 color 255 255 255 brightness 60 radius 9
model block at 0 -1 -0.8
model block at 9 -1 -0.8";
    let [lit, dark] = light(&mut studio, map)[..] else {
        panic!("not two models");
    };
    assert!(lit.towards.y > 0.5, "{lit:?}");
    let sum = |light: ModelLight| (light.direct + light.shadow).element_sum();
    assert!(sum(lit) > 1.5 * sum(dark), "{lit:?} {dark:?}");
    assert!(sum(dark) > 0.0, "{dark:?}");
}

#[test]
fn a_model_with_several_ways_to_move_stands_at_rest() {
    let mut studio = Studio::new("rest");
    for name in ["player.glb", "plant.glb", "drum.glb"] {
        studio.copy(name);
    }
    for name in ["player", "plant animation none", "drum"] {
        let empty = studio.scene("");
        let without = studio.picture(&empty).0.rgba;
        let (file, more) = name.split_once(' ').unwrap_or((name, ""));
        let contents = studio.contents(&format!("model {file} at 0 0 0 {more}"));
        assert!(contents.problems().is_empty(), "{:?}", contents.problems());
        let mut scene = Scene::new(&mut studio.renderer, contents).unwrap();
        let picture = studio.picture(&scene).0.rgba;
        assert!(picture != without, "{name}");
        assert!(!scene.is_moving(&view(), &[]));
        scene.set_time(SECOND);
        assert_eq!(studio.picture_at(&scene, SECOND).0.rgba, picture);
        assert_eq!(scene.model_poses(), 0);
    }
}

const SECOND: Duration = Duration::from_secs(1);

/// What moves `swinging`: the first animation moves it to the left, one metre each
/// second for two seconds. The second one turns it a quarter to the left.
const SLIDE: &str = "slide left";
const TURN: &str = "turn";

/// A red block with the corner at its origin, on one bone with these animations.
fn swinging(names: &[&str]) -> Vec<u8> {
    let animation = |name: &&str| {
        let values = match *name {
            SLIDE => Values::Position(vec![Vec3::ZERO, Vec3::Y * 2.0]),
            _ => Values::Rotation(vec![Quat::IDENTITY, Quat::from_rotation_z(FRAC_PI_2)]),
        };
        let track = Track {
            bone: 0,
            step: false,
            times: vec![0.0, 2.0],
            values,
        };
        Animation {
            name: name.to_string(),
            repeats: false,
            events: Vec::new(),
            tracks: vec![track],
            shapes: Vec::new(),
            looks: Vec::new(),
        }
    };
    let mut model = block_model(vec3(0.5, 0.5, 1.0), RED);
    let mut skeleton = Skeleton::still();
    skeleton.bones[0].name = "bone".into();
    skeleton.animations = names.iter().map(animation).collect();
    let mesh = &mut model.meshes[0];
    mesh.skins = vec![Skin::one(0); mesh.points.len()];
    model.skeleton = Some(skeleton);
    model_gltf::write(&model, None)
}

/// Where the first bone of each model in the map is, and the address of its bones.
fn bones(draws: &[Draw]) -> Vec<(Vec3, *const Mat4)> {
    let models = draws
        .iter()
        .filter(|draw| matches!(draw.material, Material::Model { .. }));
    let bones = models.map(|draw| {
        let first = draw.transform * draw.bones[0];
        (first.w_axis.truncate(), draw.bones.as_ptr())
    });
    bones.collect()
}

#[test]
fn a_model_plays_what_its_line_says() {
    let mut studio = Studio::new("plays");
    studio.write("one.glb", swinging(&[SLIDE]));
    studio.write("both.glb", swinging(&[SLIDE, TURN]));
    studio.write("fight.glb", swinging(&[SLIDE, "slide right"]));
    let slide = format!("animation \"{SLIDE}\"");
    for (name, more, left, is_turned) in [
        ("one", "", 1.0, false),
        ("one", "animation none", 0.0, false),
        ("one", "animation gone", 0.0, false),
        ("both", "", 1.0, true),
        ("both", &slide, 1.0, false),
        ("both", "animation turn", 0.0, true),
        // The second animation moves the same bone in the same way, although differently.
        ("fight", &slide, 1.0, false),
    ] {
        let mut scene = studio.scene(&format!("model {name} at 1 -2 0 {more}"));
        let moves = left > 0.0 || is_turned;
        assert_eq!(scene.is_moving(&view(), &[]), moves, "{name} {more}");
        for (seconds, share) in [(1.0, 1.0), (4.5, 0.5), (0.0, 0.0)] {
            let time = Duration::from_secs_f64(seconds);
            scene.set_time(time);
            let draws = scene.draws(None, &[], &[], time);
            let found = bones(&draws)[0].0;
            let expected = vec3(1.0, -2.0 + left * share, 0.0);
            assert!(found.distance(expected) < 1e-5, "{name} {more}: {found}");
            let model = draws.iter().find(|draw| !draw.bones.is_empty()).unwrap();
            let way = model.bones[0].transform_vector3(Vec3::X);
            assert_eq!(way.y > 0.1, is_turned && share > 0.0, "{name} {more}");
        }
    }
    let mut scene = studio.scene("model one at 1 -1.5 0");
    for (seconds, left) in [(0.0, -1.5), (1.0, -0.5), (3.5, 0.0)] {
        let time = Duration::from_secs_f64(seconds);
        scene.set_time(time);
        let shown = studio.picture_at(&scene, time).colored(0, 4.0);
        let [right, ..] = shown.expect("the model shows");
        let expected = if left < 0.0 { left } else { left * 4.0 / 4.5 };
        assert!((right - expected).abs() < 0.12, "{seconds}: {shown:?}");
    }
}

#[test]
fn all_places_of_a_file_share_a_pose_and_hidden_ones_need_none() {
    let mut studio = Studio::new("shared");
    studio.write("one.glb", swinging(&[SLIDE]));
    let hidden = "model one at 9 0 0\nmodel one at -4 3 0";
    let mut scene = studio.scene(hidden);
    scene.set_time(SECOND);
    let empty = studio.scene("");
    let count = empty.draws(Some(&view()), &[], &[], SECOND).len();
    assert_eq!(
        scene.draws(Some(&view()), &[], &[], SECOND).len(),
        count,
        "nothing is drawn"
    );
    assert_eq!(scene.model_poses(), 0, "nothing is calculated");
    assert!(!scene.is_moving(&view(), &[]));

    let more = format!(
        "{hidden}\nmodel one at 1 0 0\nmodel one at 1 1 0\nmodel one at 1 -1 0 animation none
entity a name a\nmodel one at 9 -1 0 animation \"{SLIDE}\" entity a"
    );
    let mut scene = studio.scene(&more);
    for seconds in 1..3 {
        let time = SECOND * seconds;
        scene.set_time(time);
        let draws = scene.draws(Some(&view()), &[], &[], time);
        let [(_, first), (_, second), (still, other)] = bones(&draws)[..] else {
            panic!("not three models");
        };
        assert!(first == second && first != other);
        assert_eq!(still, vec3(1.0, -1.0, 0.0));
        assert_eq!(scene.model_poses(), 1);
        // The entity brings another one, with its own animation, into view.
        let movers = [vec3(-8.0, 0.0, 0.0).into()];
        let draws = scene.draws(Some(&view()), &[], &movers, time);
        let moved = bones(&draws)[3].0;
        let left = (seconds % 2) as f32;
        assert!(moved.distance(vec3(1.0, -1.0 + left, 0.0)) < 1e-5);
        assert_eq!(scene.model_poses(), 2);
    }
    assert!(scene.is_moving(&view(), &[]));
}

#[test]
fn a_model_shows_as_long_as_its_animation_brings_it_into_view() {
    let mut studio = Studio::new("into-view");
    studio.write("one.glb", swinging(&[SLIDE]));
    // To the right of the picture at first, and its light stays that of this place.
    let lamp = "light at 0 -3 1 color 255 255 255 brightness 60 radius 3\n";
    let mut scene = studio.scene(&format!("{lamp}model one at -1.5 -2.5 0.5"));
    assert!(studio.picture(&scene).colored(0, 1.5).is_none());
    assert!(scene.is_moving(&view(), &[]));
    let light = |scene: &Scene, time| {
        let draws = scene.draws(None, &[], &[], time);
        let mut lights = draws.iter().filter_map(|draw| match draw.material {
            Material::Model { light, .. } => Some([light.towards, light.shadow, light.direct]),
            _ => None,
        });
        lights.next().unwrap()
    };
    let end = SECOND * 19 / 10;
    scene.set_time(end);
    assert!(studio.picture_at(&scene, end).colored(0, 1.5).is_some());
    let still = studio.scene(&format!("{lamp}model one at -1.5 -2.5 0.5 animation none"));
    assert_eq!(light(&scene, end), light(&still, Duration::ZERO));
}

#[test]
fn a_missing_or_broken_file_is_a_problem_but_no_failure() {
    let mut studio = Studio::new("missing");
    studio.write("broken.glb", "not a model");
    let empty = studio.scene("");
    let models = "model missing at 0 0 0\nmodel broken at 1 0 0\nmodel missing at 2 0 0";
    let contents = studio.contents(models);
    let problems = contents.problems();
    let [(missing, error), (broken, mistake)] = &problems[..] else {
        panic!("{problems:?}");
    };
    assert_eq!((*missing, error), ("models/missing.glb", &Error::Missing));
    assert_eq!(*broken, "models/broken.glb");
    assert!(matches!(mistake, Error::Other(_)), "{mistake:?}");
    let scene = Scene::new(&mut studio.renderer, contents).unwrap();
    let count = |scene: &Scene| scene.draws(None, &[], &[], Duration::ZERO).len();
    assert_eq!(count(&scene), count(&empty));
    assert_eq!(
        scene.statistics(&view(), &[]),
        empty.statistics(&view(), &[])
    );
}

#[test]
fn a_changed_file_shows_and_nothing_is_left_at_the_end() {
    let mut studio = Studio::new("changed");
    studio.assets.watch().unwrap();
    let mut scene = studio.scene("model block at 1 0 0\nmodel block at 1 2 0");
    let empty = studio.renderer.kept();
    let wait_for = |studio: &mut Studio, scene: &mut Scene, color: Option<usize>| {
        let start = Instant::now();
        loop {
            scene.refresh(&mut studio.renderer, &studio.assets).unwrap();
            let picture = studio.picture(scene);
            let seen = [0, 1]
                .into_iter()
                .find(|c| picture.colored(*c, 4.0).is_some());
            if seen == color {
                return picture;
            }
            assert!(start.elapsed() < LATE, "{color:?}: {seen:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    wait_for(&mut studio, &mut scene, None);
    // One set for both places.
    let one = (empty.0 + 1, empty.1 + 1);
    studio.write("block.glb", block(Vec3::ONE, RED));
    wait_for(&mut studio, &mut scene, Some(0));
    assert_eq!(studio.renderer.kept(), one);
    // Larger, so that the box around it has to change, too.
    studio.write("block.glb", block(vec3(1.0, 1.0, 2.0), GREEN));
    let picture = wait_for(&mut studio, &mut scene, Some(1));
    assert_near(picture.colored(1, 4.0), [0.0, 2.7, 0.0, 2.0]);
    assert_eq!(studio.renderer.kept(), one);
    // One that moves, and then one that doesn't again.
    studio.write("block.glb", swinging(&[SLIDE]));
    wait_for(&mut studio, &mut scene, Some(0));
    assert_eq!(studio.renderer.kept(), one);
    assert!(scene.is_moving(&view(), &[]));
    studio.write("block.glb", block(Vec3::ONE, GREEN));
    wait_for(&mut studio, &mut scene, Some(1));
    assert!(!scene.is_moving(&view(), &[]));
    std::fs::remove_file(studio.folder.join("models/block.glb")).unwrap();
    wait_for(&mut studio, &mut scene, None);
    assert_eq!(studio.renderer.kept(), empty);
    studio.write("block.glb", block(Vec3::ONE, RED));
    wait_for(&mut studio, &mut scene, Some(0));

    scene.destroy(&mut studio.renderer);
    assert_eq!(studio.renderer.kept(), (0, 0));
}

/// A floor to look over, all in one light.
const FIELD: &str = "isotope-map 1
ambient 200 200 200
spawn at 0 0 0
box min -50 -50 -1 max 50 50 0 texture bricks
";

/// The eyes of someone this far from the middle of the field, who looks there.
fn from_afar(away: f32) -> Camera {
    camera(vec3(-away, 0.0, 1.6), 0.0, 0.0)
}

/// How many triangles of models are drawn, and how many they have in full detail. `empty`
/// is the field without them.
fn model_triangles(scene: &Scene, empty: &Scene, view: &View) -> [usize; 2] {
    let count = |scene: &Scene| {
        let statistics = scene.statistics(view, &[]);
        [statistics.drawn_triangles, statistics.triangles]
    };
    let (all, floor) = (count(scene), count(empty));
    [all[0] - floor[0], all[1] - floor[1]]
}

#[test]
fn models_far_away_need_half_of_their_triangles() {
    let mut studio = Studio::new("far");
    let empty = studio.scene_of(FIELD, "");
    for name in ["player", "drum"] {
        studio.copy(&format!("{name}.glb"));
        let places = (0..100).map(|i| {
            let (x, y) = (i / 10, i % 10 * 2 - 9);
            format!("model {name} at {x} {y} 0\n")
        });
        let scene = studio.scene_of(FIELD, &places.collect::<String>());
        let camera = from_afar(25.0);
        let view = View::new(&camera, 1.6);
        let [drawn, all] = model_triangles(&scene, &empty, &view);
        assert!(drawn > 0 && drawn <= all / 2, "{name}: {drawn} of {all}");
        // What is drawn is what is counted.
        let whole = scene.draws(None, &[], &[], Duration::ZERO);
        let draws = scene.draws(Some(&view), &[], &[], Duration::ZERO);
        let meshes = |draws: &[Draw]| {
            let meshes = draws.iter().filter(|draw| !draw.bones.is_empty());
            meshes.map(|draw| draw.mesh).collect::<HashSet<_>>()
        };
        assert!(meshes(&whole).is_disjoint(&meshes(&draws)));
        let near = scene.statistics(&View::new(&camera, 1.6).with_rows(1e6), &[]);
        assert_eq!(near.drawn_triangles, near.triangles, "{name}");
    }
}

#[test]
fn a_model_changes_once_on_the_way_and_not_back_and_forth() {
    let mut studio = Studio::new("steps");
    studio.copy("player.glb");
    let scene = studio.scene_of(FIELD, "model player at 0 0 0");
    let empty = studio.scene_of(FIELD, "");
    let drawn = |away: f32, last: Option<&LastVersions>| {
        let camera = from_afar(away);
        let view = View::new(&camera, 1.6);
        model_triangles(&scene, &empty, &last.into_iter().fold(view, View::after))[0]
    };
    let last = LastVersions::default();
    let mut changes = Vec::new();
    let mut before = drawn(40.0, Some(&last));
    for step in 0..780 {
        let away = 40.0 - step as f32 * 0.05;
        let now = drawn(away, Some(&last));
        assert!(now >= before, "never less detail on the way there");
        if now != before {
            changes.push(away);
        }
        before = now;
    }
    assert_eq!(changes.len(), 2, "{changes:?}");
    assert!(changes[1] > 4.0, "{changes:?}");
    // Someone who shakes around any place, also one where it changed.
    for away in changes.into_iter().chain([6.0, 9.0, 17.0]) {
        let last = LastVersions::default();
        drawn(away + 0.2, Some(&last));
        let first = drawn(away - 0.2, Some(&last));
        for shake in 0..20 {
            let now = drawn(away + [0.2, -0.2][shake % 2], Some(&last));
            assert_eq!(now, first, "{away}");
        }
    }
    // A picture of its own doesn't depend on others.
    assert!(drawn(10.0, None) == drawn(10.0, Some(&LastVersions::default())));
}

#[test]
fn nobody_notices_that_a_model_changes_during_a_walk() {
    const SIZE: [u32; 2] = [640, 360];
    const FRAMES: usize = 60;
    let mut studio = Studio::new("walk");
    for name in ["player.glb", "drum.glb", "plant.glb"] {
        studio.copy(name);
    }
    let models = "model player at 0 -1 0 turn 90\nmodel drum at 1 0 0\nmodel plant at 0 1 0
model player at 4 1 0 turn 200\nmodel drum at 6 -2 0 turn 40\nmodel plant at 8 2 0";
    let mut scene = studio.scene_of(FIELD, models);
    let empty = studio.scene_of(FIELD, "");
    let [width, height] = SIZE;
    studio.renderer.resize(width, height).unwrap();
    let renderer = &mut studio.renderer;
    let mut picture = |draws: &[Draw], camera| {
        let frame = Frame {
            camera,
            area: None,
            clear: [0.0; 3],
            sky: None,
            fog: None,
            draws,
            sprites: &[],
            overlay: &Overlay::default(),
            lights: &[],
        };
        renderer.render(&frame).unwrap();
        renderer.capture().unwrap().rgba
    };
    // How many pixels have a color that the other picture doesn't have there, nor in the
    // pixels around it: an edge that moves by one pixel doesn't count.
    let differ = |a: &[u8], b: &[u8]| {
        let (a, b) = (a.as_chunks::<4>().0, b.as_chunks::<4>().0);
        let is_like = |a: &[u8; 4], b: &[u8; 4]| (0..3).all(|i| a[i].abs_diff(b[i]) <= 32);
        let inside = |i: &usize| {
            let (x, y) = (*i as u32 % width, *i as u32 / width);
            (1..width - 1).contains(&x) && (1..height - 1).contains(&y)
        };
        let is_lost = |i: &usize| {
            let rows = [i - width as usize, *i, i + width as usize];
            let mut around = rows.into_iter().flat_map(|i| &b[i - 1..=i + 1]);
            !around.any(|b| is_like(&a[*i], b))
        };
        (0..a.len()).filter(inside).filter(is_lost).count()
    };
    let (last, mut worst, mut seen) = (LastVersions::default(), 0.0f32, HashSet::new());
    for step in 0..FRAMES {
        let camera = from_afar(30.0 - step as f32 * 0.45);
        let aspect = width as f32 / height as f32;
        let view = View::new(&camera, aspect).with_rows(height as f32);
        let view = view.after(&last);
        let time = SECOND * step as u32 / 20;
        scene.set_time(time);
        let whole = picture(&scene.draws(None, &[], &[], time), camera);
        let without = picture(&empty.draws(None, &[], &[], time), camera);
        let lighter = picture(&scene.draws(Some(&view), &[], &[], time), camera);
        seen.insert(model_triangles(&scene, &empty, &view)[0]);
        let lost = differ(&whole, &lighter) + differ(&lighter, &whole);
        let share = lost as f32 / differ(&whole, &without).max(1) as f32;
        worst = worst.max(share);
    }
    assert!(seen.len() > 4, "models change on the way: {seen:?}");
    assert!(worst < 0.05, "{worst}");
}

#[test]
fn an_artist_can_make_the_versions_for_far_away() {
    let mut studio = Studio::new("own");
    studio.assets.watch().unwrap();
    let paint = |color| {
        let model = block_model(Vec3::ONE, color);
        model_gltf::write(&model, None)
    };
    studio.write("block.glb", paint(RED));
    let mut scene = studio.scene_of(FIELD, "model block at 0 -0.5 1");
    let one = studio.renderer.kept();
    let shown = |studio: &mut Studio, scene: &Scene, away: f32| {
        let camera = from_afar(away);
        let view = View::new(&camera, 1.0);
        let frame = Frame {
            camera,
            area: None,
            clear: [0.0; 3],
            sky: None,
            fog: None,
            draws: &scene.draws(Some(&view), &[], &[], Duration::ZERO),
            sprites: &[],
            overlay: &Overlay::default(),
            lights: &[],
        };
        studio.renderer.render(&frame).unwrap();
        let picture = Picture(studio.renderer.capture().unwrap());
        [0, 1]
            .into_iter()
            .find(|c| picture.colored(*c, away).is_some())
    };
    assert_eq!(
        [2.0, 5.0, 12.0].map(|away| shown(&mut studio, &scene, away)),
        [Some(0); 3]
    );
    let wait_for = |studio: &mut Studio, scene: &mut Scene, expected: [Option<usize>; 3]| {
        let start = Instant::now();
        loop {
            scene.refresh(&mut studio.renderer, &studio.assets).unwrap();
            let seen = [2.0, 5.0, 12.0].map(|away| shown(studio, scene, away));
            if seen == expected {
                return;
            }
            assert!(start.elapsed() < LATE, "{seen:?} instead of {expected:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    // Each is enough alone.
    studio.write("block.farthest.glb", paint(GREEN));
    wait_for(&mut studio, &mut scene, [Some(0), Some(0), Some(1)]);
    assert_eq!(studio.renderer.kept(), (one.0 + 1, one.1 + 1));
    studio.write("block.far.glb", paint(GREEN));
    wait_for(&mut studio, &mut scene, [Some(0), Some(1), Some(1)]);
    studio.write("block.farthest.glb", "not a model");
    studio.write("block.far.glb", paint(RED));
    wait_for(&mut studio, &mut scene, [Some(0); 3]);
    for name in ["block.far.glb", "block.farthest.glb"] {
        std::fs::remove_file(studio.folder.join("models").join(name)).unwrap();
    }
    let start = Instant::now();
    while studio.renderer.kept() != one {
        assert!(start.elapsed() < LATE, "{:?}", studio.renderer.kept());
        scene.refresh(&mut studio.renderer, &studio.assets).unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
    scene.destroy(&mut studio.renderer);
    assert_eq!(studio.renderer.kept(), (0, 0));
}

#[test]
fn a_version_of_an_artist_plays_the_animation_with_the_same_name() {
    let mut studio = Studio::new("own-plays");
    studio.write("one.glb", swinging(&[SLIDE]));
    let camera = from_afar(12.0);
    let view = View::new(&camera, 1.6);
    for (animations, expected) in [(&[TURN, SLIDE][..], 1.0), (&[TURN], 0.0)] {
        studio.write("one.far.glb", swinging(animations));
        let model = format!("model one at 0 0 0 animation \"{SLIDE}\"");
        let mut scene = studio.scene_of(FIELD, &model);
        scene.set_time(SECOND);
        let [whole, far] = [None, Some(&view)].map(|view| {
            let draws = scene.draws(view, &[], &[], SECOND);
            bones(&draws)[0]
        });
        assert_eq!([whole.0, far.0], [Vec3::Y, Vec3::Y * expected]);
        assert!(whole.1 != far.1);
    }
}

#[test]
fn a_version_of_an_artist_shows_where_it_is_larger_than_the_model() {
    let mut studio = Studio::new("own-larger");
    studio.write("block.glb", block(Vec3::ONE, RED));
    studio.write("block.far.glb", block(vec3(1.0, 9.0, 1.0), GREEN));
    studio.write("slide.glb", swinging(&[SLIDE]));
    studio.write("slide.far.glb", block(vec3(1.0, 9.0, 1.0), GREEN));
    for name in ["block", "slide"] {
        let empty = studio.scene_of(FIELD, "");
        // The whole model is far to the right of what the camera sees.
        let scene = studio.scene_of(FIELD, &format!("model {name} at 0 -11 1"));
        let camera = camera(vec3(-8.0, 1.0, 1.6), 0.0, 0.0);
        let view = View::new(&camera, 1.0);
        assert!(view.shows((vec3(0.0, -3.0, 1.0), vec3(1.0, -2.0, 2.0))));
        assert!(!view.shows((vec3(0.0, -11.0, 1.0), vec3(1.0, -8.0, 2.0))));
        let [shown, floor] = [&scene, &empty].map(|scene| {
            let draws = scene.draws(Some(&view), &[], &[], Duration::ZERO);
            draws.len()
        });
        assert_eq!(shown, floor + 1, "{name}");
    }
}

/// Knows what is not freed yet.
struct Counting {
    renderer: Box<dyn Renderer>,
    meshes: HashSet<MeshId>,
    textures: HashSet<TextureId>,
}

impl Counting {
    fn kept(&self) -> (usize, usize) {
        (self.meshes.len(), self.textures.len())
    }
}

impl Renderer for Counting {
    fn info(&self) -> Info {
        self.renderer.info()
    }
    fn create_mesh(&mut self, data: &MeshData) -> Result<MeshId, RenderError> {
        let id = self.renderer.create_mesh(data)?;
        self.meshes.insert(id);
        Ok(id)
    }
    fn create_model_mesh(&mut self, data: &ModelMeshData) -> Result<MeshId, RenderError> {
        let id = self.renderer.create_model_mesh(data)?;
        self.meshes.insert(id);
        Ok(id)
    }
    fn create_texture(&mut self, data: &TextureData) -> Result<TextureId, RenderError> {
        let id = self.renderer.create_texture(data)?;
        self.textures.insert(id);
        Ok(id)
    }
    fn update_texture_rows(
        &mut self,
        id: TextureId,
        first_row: u32,
        rgba: &[u8],
    ) -> Result<(), RenderError> {
        self.renderer.update_texture_rows(id, first_row, rgba)
    }
    fn destroy_mesh(&mut self, id: MeshId) {
        assert!(self.meshes.remove(&id));
        self.renderer.destroy_mesh(id);
    }
    fn destroy_texture(&mut self, id: TextureId) {
        assert!(self.textures.remove(&id));
        self.renderer.destroy_texture(id);
    }
    fn render(&mut self, frame: &Frame) -> Result<(), RenderError> {
        self.renderer.render(frame)
    }
    fn present(&mut self) -> Result<(), RenderError> {
        self.renderer.present()
    }
    fn resize(&mut self, width: u32, height: u32) -> Result<(), RenderError> {
        self.renderer.resize(width, height)
    }
    fn capture(&mut self) -> Result<Image, RenderError> {
        self.renderer.capture()
    }
}
