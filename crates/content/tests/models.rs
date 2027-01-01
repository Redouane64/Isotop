// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The models that maps place, and what they do to spawns and to the checksum.

use assets::{
    Animation, Asset, Assets, Cache, Embedded, Importer, Importers, Mistake, Model, Skeleton, Skin,
    Transparency,
};
use content::{Loaded, Maps, place_models};
use glam::Vec3;
use map_api::{Format, MAX_MODEL_FILES, Map};
use physics_classic::BACKEND;
use project::{FolderName, Line, NewProject};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

const START: &str = "isotope-map 1
spawn at 0 0 0
box min -9 -9 -1 max 9 9 0 texture a
";

const FILES: &[(&str, &[u8])] = &[
    ("models/box.glb", b"solid"),
    ("models/glass.glb", b"glass"),
    ("models/broken.glb", b"broken"),
];

/// A cube of one metre on the ground, with two triangles on each side. One of `glass`
/// has one more part, twice as high, that light gets through.
fn read(file: &[u8]) -> Result<Model, Mistake> {
    let mut model = Model::placeholder();
    match file {
        b"solid" => {}
        b"glass" => {
            let mut glass = model.meshes[0].clone();
            glass.transparency = Transparency::Blended;
            glass.points.iter_mut().for_each(|p| p.position[2] *= 2.0);
            model.meshes.push(glass);
        }
        b"fan" => {
            model.limit(4);
            let mut skeleton = Skeleton::still();
            skeleton.animations = vec![animation("Fan Action"), animation("stop")];
            let mesh = &mut model.meshes[0];
            mesh.skins = vec![Skin::one(0); mesh.points.len()];
            model.skeleton = Some(skeleton);
        }
        b"huge" => {
            let mesh = &mut model.meshes[0];
            mesh.triangles = vec![mesh.triangles[0]; Model::MAX_TRIANGLES];
        }
        _ => return Err(Mistake::with_fix("is broken", "repair it")),
    }
    Ok(model)
}

fn animation(name: &str) -> Animation {
    Animation {
        name: name.into(),
        repeats: false,
        events: Vec::new(),
        tracks: Vec::new(),
        shapes: Vec::new(),
        looks: Vec::new(),
    }
}

fn assets(files: &'static [(&'static str, &'static [u8])]) -> Assets {
    let mut importers = Importers::default();
    let importer = Importer::new::<Model>("test", 1, &["glb"], read);
    importers.add(importer).unwrap();
    Assets::new(vec![Box::new(Embedded(files))], importers, None)
}

fn parse(lines: &str) -> Map {
    map_text::parse(format!("{START}{lines}").as_bytes()).unwrap()
}

/// The problems as line, message and fix.
fn problems(map: &mut Map, assets: &Assets) -> Vec<(usize, String, Option<String>)> {
    let problems = place_models(map, assets, "maps/a.map");
    let problems = problems.into_iter().map(|problem| {
        assert_eq!(problem.file, "maps/a.map");
        (problem.line.unwrap(), problem.message, problem.fix)
    });
    problems.collect()
}

#[test]
fn models_get_what_their_file_shows_and_what_is_solid() {
    let mut map = parse(
        "model glass at 3 0 0 scale 2
        model box at -3 0 0 solid none
        model box at -3 3 0
        entity door name hall
        model box at 5 5 0 entity hall",
    );
    assert_eq!(problems(&mut map, &assets(FILES)), []);
    let [glass, open, solid, moved] = &map.models[..] else {
        panic!("{:?}", map.models);
    };
    let shape = glass.shape.as_ref().unwrap();
    assert_eq!(shape.opaque.len(), 12, "without what light gets through");
    assert_eq!(
        (shape.min, shape.max),
        (Vec3::new(-0.5, -0.5, 0.0), Vec3::new(0.5, 0.5, 2.0))
    );
    let (min, max) = glass.brushes[0].bounds();
    assert_eq!(
        (min, max),
        (Vec3::new(2.0, -1.0, 0.0), Vec3::new(4.0, 1.0, 4.0))
    );
    assert!(open.brushes.is_empty() && solid.brushes.len() == 1);
    let shapes = [open, solid].map(|model| model.shape.as_ref().unwrap());
    assert!(std::sync::Arc::ptr_eq(shapes[0], shapes[1]), "loaded once");
    assert!(moved.shape.is_some() && moved.brushes.len() == 1);
    assert_eq!(
        map.mover_bounds(0),
        Some((Vec3::new(4.5, 4.5, 0.0), Vec3::new(5.5, 5.5, 1.0)))
    );
}

#[test]
fn a_model_that_can_not_be_used_is_left_out_with_a_problem() {
    let mut map = parse(
        "model broken at 0 0 0
        model gone at 1 0 0
        model gone at 2 0 0
        model box at 999.9 0 0",
    );
    let text = |text: &str| Some(String::from(text));
    let expected = [
        (
            4,
            "the model models/broken.glb is broken".into(),
            text("repair it"),
        ),
        (
            5,
            "the model models/gone.glb does not exist".into(),
            text("add the file, or use the name of another model"),
        ),
        (
            7,
            "nobody can bump into the model models/box.glb, because it reaches out of the \
             largest map"
                .into(),
            text("move it towards the middle of the map, make it smaller, or write solid none"),
        ),
    ];
    assert_eq!(problems(&mut map, &assets(FILES)), expected);
    assert!(map.models.iter().all(|model| model.brushes.is_empty()));
    let shown = map.models.iter().map(|model| model.shape.is_some());
    assert_eq!(shown.collect::<Vec<_>>(), [false, false, false, true]);
}

#[test]
fn an_animation_that_a_model_does_not_have_is_a_problem() {
    const FILES: &[(&str, &[u8])] = &[
        ("models/fan.glb", b"fan"),
        ("models/box.glb", b"solid"),
        ("models/broken.glb", b"broken"),
    ];
    let mut map = parse(
        "model fan at 0 0 0 animation \"Fan Action\"
        model fan at 1 0 0 animation none
        model fan at 2 0 0 animation fan
        model box at 3 0 0 animation fan
        model broken at 4 0 0 animation fan
        path rails at 0 5 0 at 9 5 0
        repeat-model rails model fan every 3 animation fan",
    );
    let found = problems(&mut map, &assets(FILES));
    let missing = |line, model: &str, has: &str| {
        let message = format!(
            "the model models/{model}.glb stands still, because it has no animation \"fan\""
        );
        (
            line,
            message,
            Some(format!("use another animation: it has {has}")),
        )
    };
    let names = "\"Fan Action\", \"stop\"";
    assert_eq!(found[0], missing(6, "fan", names));
    assert_eq!(found[1], missing(7, "box", "no animation"));
    assert!(found[2].0 == 8 && found[2].1.ends_with("is broken"));
    // Only once for the line.
    assert_eq!(found[3..], [missing(10, "fan", names)]);
    let shown = map.models.iter().filter(|model| model.shape.is_some());
    assert_eq!(shown.count(), 8);
}

#[test]
fn too_many_files_or_triangles_are_a_problem_and_nothing_worse() {
    let lines = |count: usize| -> String {
        (0..count)
            .map(|i| format!("model huge{i} at 0 0 0\n"))
            .collect()
    };
    // One that comes again after too many others is left out too, as nothing draws it.
    let last = "model box at 0 0 0\n";
    let mut map = parse(&(last.to_owned() + &lines(MAX_MODEL_FILES + 4) + last));
    let found = problems(&mut map, &assets(FILES));
    assert!(map.models[0].shape.is_some());
    let again = map.models.last().unwrap();
    assert!(again.shape.is_none() && again.brushes.is_empty());
    assert_eq!(found.len(), MAX_MODEL_FILES);
    let (line, message, _) = found.last().unwrap();
    assert_eq!(*line, 4 + MAX_MODEL_FILES);
    assert!(
        message.contains("more than 256 different models"),
        "{message}"
    );

    // Twenty of the largest are as many as fit.
    let files = (0..22).map(|i| {
        let name: &'static str = String::leak(format!("models/huge{i}.glb"));
        (name, &b"huge"[..])
    });
    let huge = assets(Vec::leak(files.collect()));
    let mut map = parse(&lines(22));
    let found = problems(&mut map, &huge);
    let places: Vec<_> = found.iter().map(|(line, ..)| *line).collect();
    assert_eq!(places, [24, 25]);
    assert!(found[0].1.contains("throws no shadow"), "{}", found[0].1);
    let last = map.models[21].shape.as_ref().unwrap();
    assert!(last.opaque.is_empty() && map.models[21].brushes.len() == 1);
}

/// What only a comparison of every bit can find: numbers that were rounded.
#[test]
fn the_cache_changes_nothing() {
    static READ: AtomicUsize = AtomicUsize::new(0);
    fn uneven(file: &[u8]) -> Result<Model, Mistake> {
        READ.fetch_add(1, Relaxed);
        let mut model = read(file)?;
        let points = model.meshes.iter_mut().flat_map(|mesh| &mut mesh.points);
        for (i, point) in points.enumerate() {
            point.position = point.position.map(|n| n / 3.0 - (i as f32).sqrt() / 7.0);
        }
        Ok(model)
    }
    let folder = std::env::temp_dir().join(format!("isotope-outline-{}", std::process::id()));
    let lines = "model glass at 3 0.1 0 turn 33 scale 0.7\nmodel box at -3 0 0 pitch 5 solid box\n\
                 model broken at 0 0 0\nmodel gone at 1 0 0";
    // As a program does that starts again. Also returns how many files were converted.
    let place = |cache| {
        let mut importers = Importers::default();
        let importer = Importer::new::<Model>("uneven", 1, &["glb"], uneven);
        importers.add(importer).unwrap();
        let assets = Assets::new(vec![Box::new(Embedded(FILES))], importers, cache);
        let mut map = parse(lines);
        let before = READ.load(Relaxed);
        let problems = problems(&mut map, &assets);
        assert_eq!(problems.len(), 2);
        // Texts of numbers that Rust writes are exact, and tell 0 from -0.
        let text = format!("{:?} {problems:?}", map.models);
        (text, READ.load(Relaxed) - before)
    };
    let cache = || Some(Cache::open(&folder).unwrap());
    let (plain, _) = place(None);
    assert!(place(cache()) == (plain.clone(), 3));
    assert!(
        place(cache()) == (plain.clone(), 1),
        "only the broken one again"
    );
    // Damaged files are made again.
    for file in std::fs::read_dir(&folder).unwrap() {
        std::fs::write(file.unwrap().path(), "damaged").unwrap();
    }
    assert!(place(cache()) == (plain, 3));
    std::fs::remove_dir_all(folder).unwrap();
}

const TEXT: Format = map_text::FORMAT;

#[test]
fn spawns_stand_on_models_and_never_in_them() {
    let spawns = |lines: &str| {
        let map = format!("isotope-map 1\n{lines}");
        let read = content::parse(TEXT, BACKEND, &assets(FILES), "a", map.as_bytes());
        read.map(|(_, problems)| problems.len())
            .map_err(|error| (error.line, error.message))
    };
    let stuck = "a player who appears at this spawn is stuck in a shape";
    let inside = spawns("model box at 0 0 0\nspawn at 0 0 0.2");
    assert_eq!(inside, Err((Some(3), stuck.into())));
    assert_eq!(spawns("model box at 0 0 0\nspawn at 0 0 1"), Ok(0));
    let no_floor = "there is no floor below this spawn";
    for lines in ["model box at 0 0 0 solid none", "model gone at 0 0 0"] {
        let above = spawns(&format!("{lines}\nspawn at 0 0 1"));
        assert_eq!(above, Err((Some(3), no_floor.into())), "{lines}");
    }
}

#[test]
fn the_checksum_counts_what_players_bump_into() {
    let parent = std::env::temp_dir().join(format!("isotope-solid-{}", std::process::id()));
    std::fs::create_dir(&parent).unwrap();
    let line = |text| Line::new(text).unwrap();
    let new = NewProject {
        folder: FolderName::new("game").unwrap(),
        name: line("Game"),
        author: line("Ada"),
        license: line("MIT"),
    };
    project::create(&parent, &new).unwrap();
    let folder = parent.join("game");
    let plain = START.to_string();
    let placed = format!("{START}model box at 3 0 0\nmodel gone at 5 0 0");
    let moved = format!("{START}entity door name hall\nmodel box at 3 0 0 entity hall");
    std::fs::write(folder.join("maps/moved.map"), &moved).unwrap();
    std::fs::write(folder.join("maps/plain.map"), &plain).unwrap();
    std::fs::write(folder.join("maps/placed.map"), &placed).unwrap();
    let project = Some(project::open(&folder, &[]).unwrap());
    let maps = Maps { project };
    let load = |assets: &Assets, name| maps.load(TEXT, BACKEND, assets, name).unwrap();

    let ours = assets(FILES);
    let loaded: Loaded = load(&ours, "maps/plain.map");
    assert_eq!(loaded.checksum, game_shared::checksum(plain.as_bytes()));
    let loaded = load(&ours, "maps/placed.map");
    assert_eq!(loaded.problems.len(), 1);
    assert_eq!(
        loaded.checksum,
        load(&assets(FILES), "maps/placed.map").checksum
    );
    let others: [&[(&str, &[u8])]; 2] = [&[], &[("models/box.glb", b"glass")]];
    for name in ["maps/placed.map", "maps/moved.map"] {
        let loaded = load(&ours, name);
        for files in others {
            let theirs = load(&assets(files), name);
            assert_ne!(loaded.checksum, theirs.checksum, "{name}");
        }
    }
    std::fs::remove_dir_all(parent).unwrap();
}
