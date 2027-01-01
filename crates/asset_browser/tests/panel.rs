// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Uses the panel without a window, with a project that is only made up.

use asset_browser::AssetBrowserModule;
use editor_api::egui::{
    Context, DragAndDrop, Event, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2,
    RawInput, Rect, ScrollArea, Shape, TextureId, TouchPhase, load::SizedTexture, pos2, vec2,
};
use editor_api::{
    Asset, AssetKind, ChosenModel, ChosenTexture, Dragged, Library, MapMaterial, MapModel,
    MissingAsset, ModelDetails, ModelLimits, ModelParts, ModelView, Open, Panels, PlayingSound,
    Request, SoundDetails, Weight,
};
use modules::{Module, Registry};
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use world::EntityTypes;

const NARROW: [f32; 2] = [230.0, 500.0];
const LOW: [f32; 2] = [230.0, 260.0];
const WIDE: [f32; 2] = [900.0, 400.0];

/// Has 3,000 of each kind, and remembers what it is asked for.
struct Fake {
    materials: Vec<MapMaterial>,
    models: Vec<MapModel>,
    assets: Vec<Asset>,
    missing: Vec<MissingAsset>,
    details: ModelDetails,
    limits: ModelLimits,
    parts: ModelParts,
    sound: SoundDetails,
    pictures: RefCell<BTreeSet<String>>,
    views: RefCell<Vec<ModelView>>,
    sounds: RefCell<BTreeSet<String>>,
    playing: RefCell<Option<(AssetKind, String)>>,
    /// Whether the panel asked what plays.
    is_heard: Cell<bool>,
}

impl Library for Fake {
    fn materials(&self) -> Option<&[MapMaterial]> {
        Some(&self.materials)
    }

    fn problem(&self) -> Option<&str> {
        None
    }

    fn picture(&self, name: &str) -> Option<SizedTexture> {
        self.pictures.borrow_mut().insert(name.into());
        None
    }

    fn models(&self) -> Option<&[MapModel]> {
        Some(&self.models)
    }

    fn model_picture(&self, name: &str) -> Option<SizedTexture> {
        self.picture(name)
    }

    fn model_details(&self, _: &str) -> Option<&ModelDetails> {
        Some(&self.details)
    }

    fn model_limits(&self, _: &str) -> Option<&ModelLimits> {
        Some(&self.limits)
    }

    fn model_view(&self, view: &ModelView) -> Option<SizedTexture> {
        self.views.borrow_mut().push(view.clone());
        Some(SizedTexture::new(TextureId::default(), vec2(1.0, 1.0)))
    }

    fn model_parts(&self, _: &str) -> Option<&ModelParts> {
        Some(&self.parts)
    }

    fn assets(&self) -> Option<&[Asset]> {
        Some(&self.assets)
    }

    fn missing_assets(&self) -> &[MissingAsset] {
        &self.missing
    }

    fn sound_details(&self, _: AssetKind, name: &str) -> Option<&SoundDetails> {
        self.sounds.borrow_mut().insert(name.into());
        Some(&self.sound)
    }

    fn play_sound(&self, kind: AssetKind, name: &str) {
        *self.playing.borrow_mut() = Some((kind, name.into()));
    }

    fn stop_sound(&self) {
        self.playing.take();
    }

    fn playing_sound(&self) -> Option<PlayingSound<'_>> {
        self.is_heard.set(true);
        // Whatever plays has the name of a sound of the list.
        let playing = self.playing.borrow();
        let (kind, name) = playing.as_ref()?;
        let mut all = self.assets.iter();
        let asset = all.find(|asset| asset.kind == *kind && asset.name == *name)?;
        Some(PlayingSound {
            kind: asset.kind,
            name: &asset.name,
            seconds: 0.5,
        })
    }
}

fn weight(triangles: usize) -> Weight {
    Weight {
        triangles,
        texture_size: 512,
        bones: 0,
    }
}

fn fake() -> Fake {
    let names = |start: &str| Vec::from_iter((0..3000).map(|i| format!("{start}-{i:04}")));
    let materials = names("stone").into_iter().map(|name| MapMaterial {
        file: Some(format!("textures/{name}.png")),
        package: None,
        name,
    });
    let models = names("tree").into_iter().map(|name| MapModel {
        file: format!("models/{name}.glb"),
        package: None,
        name,
    });
    let kinds = [
        (AssetKind::Material, "stone"),
        (AssetKind::Model, "tree"),
        (AssetKind::Sound, "bang"),
        (AssetKind::Music, "song"),
    ];
    let assets = kinds.into_iter().flat_map(|(kind, start)| {
        // The last two are unused.
        names(start)
            .into_iter()
            .enumerate()
            .map(move |(i, name)| Asset {
                kind,
                file: Some(name.clone()),
                package: None,
                is_used: Some(i < 2998),
                name,
            })
    });
    let missing = |kind, file: &str, used_by: &str, line| MissingAsset {
        kind,
        file: file.into(),
        used_by: used_by.into(),
        line,
    };
    Fake {
        materials: materials.collect(),
        models: models.collect(),
        assets: assets.collect(),
        missing: vec![
            missing(
                AssetKind::Model,
                "models/lost.glb",
                "maps/start.map",
                Some(7),
            ),
            missing(AssetKind::Sound, "sounds/gone.ogg", "sounds.toml", None),
        ],
        details: ModelDetails {
            min: [0.0; 3],
            max: [1.0, 2.0, 0.5],
            triangles: 400,
            problem: None,
        },
        limits: ModelLimits {
            model_type: "small_prop".into(),
            is_named: true,
            limit: weight(500),
            now: weight(400),
            before: None,
            lighter: None,
        },
        parts: ModelParts::default(),
        sound: SoundDetails {
            seconds: 1.25,
            rate: 44100,
            loudness: vec![0.5; 100],
            problem: None,
        },
        pictures: RefCell::default(),
        views: RefCell::default(),
        sounds: RefCell::default(),
        playing: RefCell::default(),
        is_heard: Cell::default(),
    }
}

struct Window {
    context: Context,
    library: Fake,
    folder: &'static str,
    size: [f32; 2],
    texture: ChosenTexture,
    model: ChosenModel,
    panels: Panels,
    requests: Vec<Request>,
    /// What people can see after the last frame, and where.
    texts: Vec<(String, Rect)>,
    time: f64,
}

impl Window {
    fn new(size: [f32; 2], library: Fake) -> Self {
        let mut registry = Registry::default();
        AssetBrowserModule.register(&mut registry).unwrap();
        let mut window = Self {
            context: Context::default(),
            library,
            folder: "game",
            size,
            texture: registry.slot::<ChosenTexture>().clone(),
            model: registry.slot::<ChosenModel>().clone(),
            panels: registry.take().unwrap(),
            requests: Vec::new(),
            texts: Vec::new(),
            time: 0.0,
        };
        window.rest();
        window
    }

    /// Each kind has its own name in the row.
    fn showing(kind: &str, size: [f32; 2], library: Fake) -> Self {
        let mut window = Self::new(size, library);
        window.click(kind);
        window
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 1.0 / 60.0;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size.into())),
            time: Some(self.time),
            events,
            ..RawInput::default()
        };
        let types = EntityTypes::default();
        let open = Open {
            folder: self.folder,
            map_name: "",
            map: None,
            text: "",
            revision: "",
            entity_types: &types,
            groups: &[],
            library: &self.library,
            files: &(),
            shown_file: None,
            unsaved: &[],
            visible_marks: &(),
        };
        self.library.pictures.take();
        self.library.views.take();
        self.library.sounds.take();
        self.library.is_heard.take();
        let (panels, requests) = (&mut self.panels, &mut self.requests);
        let mut output = self.context.run_ui(input, |ui| {
            // As the window does.
            let list = ScrollArea::vertical().auto_shrink([false; 2]);
            list.show(ui, |ui| panels.0[0].draw(ui, &open, requests));
        });
        let texts = output.shapes.iter().filter_map(|shape| match &shape.shape {
            Shape::Text(text) => {
                let place = text.visual_bounding_rect().intersect(shape.clip_rect);
                let text = text.galley.text().to_owned();
                place.is_positive().then_some((text, place))
            }
            _ => None,
        });
        self.texts = texts.collect();
        output.textures_delta.clear();
    }

    /// Until nothing moves any more.
    fn rest(&mut self) {
        for _ in 0..3 {
            self.frame(Vec::new());
        }
    }

    fn press(&mut self, at: Pos2, pressed: bool) {
        self.frame(vec![Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }

    fn click_at(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.press(at, true);
        self.press(at, false);
        self.rest();
    }

    fn click(&mut self, text: &str) {
        self.click_at(self.place(text));
    }

    fn write(&mut self, text: &str) {
        self.click("Search");
        self.frame(vec![Event::Text(text.into())]);
        self.rest();
    }

    /// Holds the button there, moves the pointer, and does not let go.
    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.frame(vec![Event::PointerMoved(from)]);
        self.press(from, true);
        self.frame(vec![Event::PointerMoved(to)]);
        self.frame(Vec::new());
    }

    fn wheel(&mut self, at: Pos2, by: f32) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, by),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        }]);
        for _ in 0..30 {
            self.frame(Vec::new());
        }
    }

    fn place(&self, text: &str) -> Pos2 {
        let found = self.texts.iter().find(|(other, _)| other == text);
        let (_, place) = found.unwrap_or_else(|| panic!("no {text:?} in {:?}", self.texts));
        place.center()
    }

    fn shows(&self, text: &str) -> bool {
        self.texts.iter().any(|(other, _)| other.contains(text))
    }

    fn view(&self) -> ModelView {
        self.library.views.borrow().last().unwrap().clone()
    }
}

#[test]
fn a_material_is_found_and_chosen_for_the_tools() {
    for size in [NARROW, LOW, WIDE] {
        let mut window = Window::new(size, fake());
        let asked = window.library.pictures.borrow().len();
        assert!((2..=80).contains(&asked), "{asked} pictures");
        window.write("STONE-2997");
        assert_eq!(window.library.pictures.borrow().len(), 1);
        window.click("stone-2997");
        assert_eq!(window.texture.get(), "stone-2997");
        assert_eq!(window.model.get(), "");
        assert!(window.library.views.borrow().is_empty());
    }
}

#[test]
fn a_model_is_chosen_and_seen_from_all_sides() {
    for size in [NARROW, LOW, WIDE] {
        let mut window = Window::showing("Models", size, fake());
        assert!(window.library.views.borrow().is_empty());
        window.click("tree-0001");
        assert_eq!(window.model.get(), "tree-0001");
        let first = window.view();
        assert_eq!(first.model, "tree-0001");
        // It is below its name.
        let name = window.texts.iter().filter(|(text, _)| text == "tree-0001");
        let lowest = name.map(|(_, place)| place.bottom()).max_by(f32::total_cmp);
        let heading = window.place("Close");
        let middle = match size {
            WIDE => heading - vec2(100.0, -60.0),
            _ => pos2(100.0, lowest.unwrap() + 30.0),
        };
        window.drag(middle, middle + vec2(20.0, 10.0));
        let turned = window.view();
        assert!(turned.facing < first.facing && turned.pitch < first.pitch);
        window.press(middle, false);
        window.wheel(middle, 40.0);
        assert!(window.view().zoom > 1.0);
        window.wheel(middle, -80.0);
        assert!(window.view().zoom < 1.0);
        assert_eq!(window.place("Close"), heading, "the panel has scrolled");
        window.click("Close");
        assert!(window.library.views.borrow().is_empty());
    }
}

#[test]
fn the_model_that_people_click_stays_in_view_when_its_preview_opens() {
    let mut window = Window::showing("Models", NARROW, fake());
    let names = window.texts.iter().rev();
    let mut names = names.filter(|(text, _)| text.starts_with("tree-"));
    let (last, _) = names.next().unwrap().clone();
    window.click(&last);
    // In the grid, and above the preview.
    let shown = window.texts.iter().filter(|(text, _)| *text == last);
    assert_eq!(shown.count(), 2);
}

#[test]
fn the_preview_follows_the_tool_and_ends_with_the_project() {
    let mut window = Window::showing("Models", WIDE, fake());
    window.model.set("tree-0002");
    window.rest();
    assert!(window.library.views.borrow().is_empty(), "nobody opened it");
    window.click("tree-0001");
    window.model.set("tree-0002");
    window.rest();
    assert_eq!(window.view().model, "tree-0002");
    window.folder = "other";
    window.rest();
    assert!(window.library.views.borrow().is_empty());
}

#[test]
fn a_model_can_be_dragged_out_of_the_panel() {
    let mut window = Window::showing("Models", WIDE, fake());
    let from = window.place("tree-0002");
    window.drag(from, from + vec2(0.0, 100.0));
    let dragged = DragAndDrop::payload::<Dragged>(&window.context);
    assert_eq!(
        dragged.as_deref(),
        Some(&Dragged::Model("tree-0002".into()))
    );
    assert_eq!(window.model.get(), "", "that was no click");
}

#[test]
fn a_model_shows_what_moves_it() {
    let mut library = fake();
    library.parts.animations = vec![("wave".into(), 1.5)];
    let mut window = Window::showing("Models", WIDE, library);
    window.click("tree-0001");
    window.click("Hitboxes");
    window.click("At rest");
    window.click("wave");
    let view = window.view();
    assert!(view.has_hitboxes && view.animation.as_deref() == Some("wave"));
    // Its file changes.
    window.library.parts.animations.clear();
    window.rest();
    assert_eq!(window.view().animation, None);
}

#[test]
fn a_heavy_model_is_shown_beside_a_lighter_copy() {
    for size in [NARROW, WIDE] {
        let mut library = fake();
        library.limits.now = weight(1498);
        library.limits.lighter = Some(Ok(weight(499)));
        // Someone has saved one before.
        library.models[2].file = "models/tree-0001-light.glb".into();
        let mut window = Window::showing("Models", size, library);
        window.click("tree-0001");
        let lighter = window
            .library
            .views
            .borrow()
            .iter()
            .map(|view| view.is_lighter)
            .collect::<Vec<_>>();
        assert_eq!(lighter, [false, true]);
        for text in [
            "1498 of 500 triangles",
            "499 of 500 triangles",
            "512 of 512 pixels",
        ] {
            assert!(window.shows(text), "{text}: {:?}", window.texts);
        }
        // People may have to scroll for it.
        window.wheel(pos2(100.0, 30.0), -300.0);
        assert!(window.shows("made lighter from 1498 triangles"));
        window.click("Save a lighter copy");
        let [request] = &window.requests[..] else {
            panic!("{} requests", window.requests.len());
        };
        assert_eq!(request.command, "reduce-model");
        let expected = json!({
            "folder": "game",
            "model": "models/tree-0001.glb",
            "output": "game/models/tree-0001-light-2.glb",
        });
        assert_eq!(request.input, expected);
    }
}

#[test]
fn a_model_says_why_nothing_can_be_done() {
    let mut library = fake();
    library.limits.is_named = false;
    library.limits.before = Some(weight(20000));
    library.limits.now.bones = 70;
    library.limits.limit.bones = 64;
    library.limits.lighter = Some(Err("it has too many bones".into()));
    let mut window = Window::showing("Models", WIDE, library);
    window.click("tree-0001");
    window.wheel(window.place("Hitboxes"), -300.0);
    for text in [
        "70 of 64 bones",
        "There can't be a lighter copy: it has too many bones",
        "Made lighter from 20000 triangles",
        "Type small_prop, assumed",
        "1 x 2 x 0.5 m",
    ] {
        assert!(window.shows(text), "{text}: {:?}", window.texts);
    }
    assert!(!window.shows("Save a lighter copy"));
    window.library.details.problem = Some("no triangles".into());
    window.rest();
    assert!(window.shows("no triangles"));
    assert!(window.library.views.borrow().is_empty());
}

#[test]
fn sounds_play_until_people_stop_them() {
    for (kind, name) in [("Sounds", "bang-0000"), ("Music", "song-0000")] {
        let mut window = Window::showing(kind, NARROW, fake());
        assert!(window.shows(name) && window.shows("1.2 s"));
        let asked = window.library.sounds.borrow().len();
        assert!((3..=20).contains(&asked), "{asked} files");
        assert!(window.library.is_heard.get());
        window.click("Play");
        let playing = window.library.playing.borrow().clone();
        assert_eq!(playing.unwrap().1, name);
        window.click("Stop");
        assert!(window.library.playing.borrow().is_none());
        window.click("Play");
        window.click("Unused (2)");
        assert!(window.library.is_heard.get(), "it ends with the filter");
        window.click("Materials");
        assert!(window.library.playing.borrow().is_none());
        assert!(!window.library.is_heard.get());
    }
}

#[test]
fn a_broken_sound_cannot_be_played() {
    let mut library = fake();
    library.sound.problem = Some("not a sound".into());
    let mut window = Window::showing("Sounds", NARROW, library);
    assert!(window.shows("broken"));
    window.click("Play");
    assert!(window.library.playing.borrow().is_none());
}

#[test]
fn what_is_unused_or_missing_can_be_listed() {
    for (kind, name) in [
        ("Materials", "stone"),
        ("Models", "tree"),
        ("Sounds", "bang"),
    ] {
        let mut window = Window::showing(kind, NARROW, fake());
        window.click("Unused (2)");
        let names = window
            .texts
            .iter()
            .filter(|(text, _)| text.starts_with(name));
        let names: Vec<_> = names.map(|(text, _)| text.as_str()).collect();
        assert_eq!(names, [format!("{name}-2998"), format!("{name}-2999")]);
    }
    let mut window = Window::showing("Models", NARROW, fake());
    window.click("Missing (1)");
    assert!(window.shows("models/lost.glb"));
    assert!(window.shows("named in maps/start.map, line 7"));
    assert!(!window.shows("sounds/gone.ogg"));
    window.write("nowhere");
    assert!(!window.shows("models/lost.glb"));
}

#[test]
fn nothing_is_called_unused_before_that_is_known() {
    let mut library = fake();
    library.missing.clear();
    for asset in &mut library.assets {
        asset.is_used = None;
    }
    let mut window = Window::showing("Models", NARROW, library);
    window.click("Unused");
    assert!(window.shows("Reading the files...") && !window.shows("tree-"));
    window.click("Missing");
    assert!(window.shows("Reading the files..."));
    for asset in &mut window.library.assets {
        asset.is_used = Some(true);
    }
    window.rest();
    assert!(window.shows("Nothing is missing here."));
    window.click("Unused");
    assert!(window.shows("Everything is used."));
}
