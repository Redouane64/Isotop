// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What players see of the thing that they hold themselves.

use assets::{Assets, Embedded};
use camera_api::{CameraType, FIRST_PERSON, Player};
use cameras::FOLLOW;
use game_client::hands::Hands;
use game_client::scene::{Figure, Scene, camera};
use game_shared::gait::IDLE;
use glam::Vec3;
use isotope_game::MODULES;
use physics_api::{Physics, PlayerState};
use render_api::{Backend, Draw, Frame, Image, Overlay, Renderer, Renderers, Target};
use std::collections::HashMap;
use std::time::Duration;
use world::Item;

const FILES: &[(&str, &[u8])] = &[
    (
        "models/player.glb",
        include_bytes!("../../../test-files/models/player.glb"),
    ),
    (
        "models/wrench.glb",
        include_bytes!("../../../test-files/models/wrench.glb"),
    ),
];

/// A wall in front of the player, and a ceiling as low as they can duck.
const CORNER: &[u8] = b"isotope-map 1
ambient 200 200 200
spawn at 0 0 0
box min -9 -9 -1 max 9 9 0 texture a
box min 0.41 -9 0 max 1 9 3 texture a
box min -9 -9 0.92 max 0.41 9 3 texture a";

/// On Windows, OpenGL only draws to windows, and tests have none.
fn backends() -> impl Iterator<Item = Backend> {
    let mut registry = modules::assemble(MODULES).unwrap();
    let renderers = registry.take::<Renderers>().unwrap().0;
    renderers
        .into_iter()
        .filter(|backend| backend.name != "gl" || !cfg!(windows))
}

struct Studio {
    renderer: Box<dyn Renderer>,
    scene: Scene,
    physics: Box<dyn Physics>,
    figure: Figure,
    hands: Hands,
}

impl Studio {
    /// The player ducks in the corner with a wrench.
    fn new(backend: &Backend) -> Self {
        let importers = modules::assemble(MODULES).unwrap().take().unwrap();
        let assets = Assets::new(vec![Box::new(Embedded(FILES))], importers, None);
        let (width, height) = (320, 180);
        let mut renderer = (backend.create)(Target::Offscreen { width, height }).unwrap();
        let map = map_text::parse(CORNER).unwrap();
        let mut scene = Scene::load(renderer.as_mut(), &map, &assets).unwrap();
        let item = Item::new("wrench").unwrap();
        let mut hands = Hands::default();
        for second in 0..2 {
            hands.follow(Some(&item), 0.0, 0.0, Duration::from_secs(second));
        }
        let figure = Figure {
            position: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            ducked: true,
            animations: vec![IDLE],
            acting: Vec::new(),
            item: Some(item),
            limp: None,
        };
        let figures = std::slice::from_ref(&figure);
        scene
            .load_items(renderer.as_mut(), &assets, figures)
            .unwrap();
        Self {
            renderer,
            scene,
            physics: (physics_classic::BACKEND.create)(&map),
            figure,
            hands,
        }
    }

    /// What the player's own hands add to the picture, and all the rest of it.
    fn draws(&self, mode: &CameraType, pitch: f32) -> [Vec<Draw<'static>>; 2] {
        let player = self.player(pitch);
        let placement = (mode.create)().place(&player, self.physics.as_ref(), 0.0);
        let camera = camera(placement.position, placement.yaw, placement.pitch);
        let held =
            (self.scene).held_draws(&self.hands, &self.figure, player.eye, &placement, &camera);
        let shown = placement.shows_player.then(|| self.figure.clone());
        let posed = self.scene.pose(shown.as_slice(), None);
        let others = self.scene.draws(None, &posed, &[], Duration::ZERO);
        // The bones and vertices are not compared.
        let others = others.into_iter().map(|draw| Draw {
            bones: &[],
            vertices: &[],
            ..draw
        });
        [held, others.collect()]
    }

    fn player(&self, pitch: f32) -> Player {
        let state = PlayerState {
            ducked: true,
            ..PlayerState::at(self.figure.position)
        };
        Player {
            feet: state.position,
            eye: state.eye(),
            yaw: 0.0,
            pitch,
        }
    }

    fn picture(&mut self, pitch: f32, draws: &[Draw]) -> Image {
        let frame = Frame {
            camera: camera(self.player(pitch).eye, 0.0, pitch),
            area: None,
            clear: [0.0; 3],
            sky: None,
            fog: None,
            draws,
            sprites: &[],
            overlay: &Overlay::default(),
            lights: &[],
        };
        self.renderer.render(&frame).unwrap();
        self.renderer.capture().unwrap()
    }
}

#[test]
fn it_is_drawn_once_with_every_camera() {
    let backend = backends().find(|backend| backend.name == "soft").unwrap();
    let mut studio = Studio::new(&backend);
    let [held, others] = studio.draws(&FIRST_PERSON, 0.0);
    assert!(!held.is_empty());
    let count = |draws: &[Draw]| {
        let mut count: HashMap<_, u32> = held.iter().map(|part| (part.mesh, 0)).collect();
        for draw in draws {
            count.entry(draw.mesh).and_modify(|n| *n += 1);
        }
        count.into_values().collect::<Vec<_>>()
    };
    assert_eq!(count(&held), vec![1; held.len()]);
    assert_eq!(count(&others), vec![0; held.len()]);
    let [behind, others] = studio.draws(&FOLLOW, 0.0);
    assert!(behind.is_empty());
    assert_eq!(count(&others), vec![1; held.len()]);

    let much_later = Duration::from_secs(9);
    studio.hands.follow(None, 0.0, 0.0, much_later);
    studio.hands.follow(None, 0.0, 0.0, much_later * 2);
    assert!(studio.draws(&FIRST_PERSON, 0.0)[0].is_empty());
}

#[test]
fn it_does_not_go_into_a_wall_or_a_ceiling() {
    for backend in backends() {
        let mut studio = Studio::new(&backend);
        for pitch in [0.0, 0.7, 1.5, -1.0] {
            let [held, others] = studio.draws(&FIRST_PERSON, pitch);
            let alone = studio.picture(pitch, &held);
            let together = studio.picture(pitch, &[held, others].concat());
            let pixels = |image: &Image| image.rgba.as_chunks::<4>().0.to_vec();
            let pairs = pixels(&alone).into_iter().zip(pixels(&together));
            let shown = pairs.filter(|(alone, _)| alone[..3] != [0; 3]);
            let (mut all, mut hidden) = (0, 0);
            for (alone, together) in shown {
                all += 1;
                hidden += usize::from((0..3).any(|i| alone[i].abs_diff(together[i]) > 2));
            }
            assert!(all > 1000, "{} at {pitch}: only {all}", backend.name);
            assert_eq!(hidden, 0, "{} at {pitch}: of {all}", backend.name);
        }
    }
}
