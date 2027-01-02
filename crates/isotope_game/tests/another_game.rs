// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! One window plays one game after another, and is open without a game.
#![cfg(feature = "luau")]

use assets::Embedded;
use audio_api::*;
use content::Maps;
use game_client::session::{Contact, SessionError};
use game_client::{Client, Connection};
use glam::Vec3;
use isotope_game::{Games, Options, prepare};
use modules::{Info, Module, Provides, RegisterError, Registry};
use platform_api::*;
use platform_test::Scripted;
use render_api::*;
use std::cell::Cell;
use std::collections::BTreeSet;
use std::time::Duration;

/// In both maps, the player looks at a wall behind glass. In each, another view script
/// draws a box in the middle.
const FILES: &[(&str, &[u8])] = &[
    (
        "isotope.toml",
        b"format = 1\nname = 'Two games'\nversion = '1.0.0'\nauthor = 'a'\nlicense = 'a'\n\
        start_map = 'maps/a.map'\n\
        [play]\nview_scripts = ['red']\n\
        [maps.'maps/b.map']\nview_scripts = ['green']\n",
    ),
    (
        "maps/a.map",
        b"isotope-map 1\nambient 255 255 255\nsky color 90 120 200\nspawn at 0 0 0\n\
        entity music  name m  track theme  on true\n\
        box min -9 -9 -1 max 9 9 0 texture planks\n\
        box min 5 -9 0 max 6 9 3 texture bricks\n\
        box min 3 -1 0 max 3.1 1 2 texture glass\n",
    ),
    (
        "maps/b.map",
        b"isotope-map 1\nambient 255 255 255\nspawn at 0 0 0\n\
        box min -9 -9 -1 max 9 9 0 texture tiles\n\
        box min 5 -9 0 max 6 9 9 texture metal\n",
    ),
    ("materials/glass.toml", b"transparency = 'blended'\n"),
    (
        "view-scripts/red.luau",
        b"function draw() draw_box('middle', 20, 20, 0, 0, vector.create(255, 0, 0)) end",
    ),
    (
        "view-scripts/green.luau",
        b"function draw() draw_box('middle', 20, 20, 0, 0, vector.create(0, 255, 0)) end",
    ),
    (
        "models/player.glb",
        include_bytes!("../../../test-files/models/player.glb"),
    ),
    (
        "music/theme.ogg",
        include_bytes!("../../music_ogg/tests/beep.ogg"),
    ),
];
const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];

thread_local! {
    /// Meshes and textures that the renderer keeps, and music that plays.
    static ALIVE: Cell<[i32; 3]> = const { Cell::new([0; 3]) };
}

fn count(which: usize, change: i32) {
    let mut alive = ALIVE.get();
    alive[which] += change;
    ALIVE.set(alive);
}

/// Counts what another renderer keeps.
struct Counted(Box<dyn Renderer>);

impl Renderer for Counted {
    fn info(&self) -> render_api::Info {
        self.0.info()
    }
    fn create_mesh(&mut self, data: &MeshData) -> Result<MeshId, RenderError> {
        count(0, 1);
        self.0.create_mesh(data)
    }
    fn create_model_mesh(&mut self, data: &ModelMeshData) -> Result<MeshId, RenderError> {
        count(0, 1);
        self.0.create_model_mesh(data)
    }
    fn create_texture(&mut self, data: &TextureData) -> Result<TextureId, RenderError> {
        count(1, 1);
        self.0.create_texture(data)
    }
    fn update_texture_rows(
        &mut self,
        id: TextureId,
        first_row: u32,
        rgba: &[u8],
    ) -> Result<(), RenderError> {
        self.0.update_texture_rows(id, first_row, rgba)
    }
    fn destroy_mesh(&mut self, id: MeshId) {
        count(0, -1);
        self.0.destroy_mesh(id);
    }
    fn destroy_texture(&mut self, id: TextureId) {
        count(1, -1);
        self.0.destroy_texture(id);
    }
    fn render(&mut self, frame: &Frame) -> Result<(), RenderError> {
        self.0.render(frame)
    }
    fn present(&mut self) -> Result<(), RenderError> {
        self.0.present()
    }
    fn resize(&mut self, width: u32, height: u32) -> Result<(), RenderError> {
        self.0.resize(width, height)
    }
    fn capture(&mut self) -> Result<Image, RenderError> {
        self.0.capture()
    }
}

/// Knows which music plays.
#[derive(Default)]
struct Listening {
    ids: u32,
    music: BTreeSet<u64>,
}

impl Audio for Listening {
    fn create_sound(&mut self, _: &SoundData) -> Result<SoundId, AudioError> {
        self.ids += 1;
        Ok(SoundId(self.ids))
    }
    fn play(&mut self, _: &Play) -> Result<PlayingId, AudioError> {
        Ok(PlayingId(0))
    }
    fn play_stream(
        &mut self,
        _: Box<dyn Stream>,
        _: Group,
        _: bool,
    ) -> Result<PlayingId, AudioError> {
        self.ids += 1;
        self.music.insert(self.ids.into());
        count(2, 1);
        Ok(PlayingId(self.ids.into()))
    }
    fn stop(&mut self, id: PlayingId) {
        if self.music.remove(&id.0) {
            count(2, -1);
        }
    }
    fn destroy_sound(&mut self, _: SoundId) {}
    fn is_playing(&self, _: PlayingId) -> bool {
        false
    }
    fn move_to(&mut self, _: PlayingId, _: Vec3) {}
    fn muffle(&mut self, _: PlayingId, _: f32) {}
    fn change_volume(&mut self, _: PlayingId, _: f32) {}
    fn set_listener(&mut self, _: Listener) {}
    fn set_volume(&mut self, _: Group, _: f32) {}
}

struct CountedModule;

impl Module for CountedModule {
    fn info(&self) -> Info {
        Info {
            name: "counted",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Only("renderer"), Provides::Only("audio")],
            needs: &[],
        }
    }
    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.slot::<Renderers>().0.push(Backend {
            name: "counted",
            create: |target| Ok(Box::new(Counted((render_soft::BACKEND.create)(target)?))),
        });
        registry.provide::<Box<dyn Audio>>(Box::new(Listening::default()))
    }
}

/// What the window was told last.
#[derive(Default)]
struct Told {
    title: String,
    has_mouse: bool,
}

struct Watched<'a>(&'a mut dyn Window, &'a mut Told);

impl Window for Watched<'_> {
    fn target(&self) -> Target {
        self.0.target()
    }
    fn scale(&self) -> f32 {
        self.0.scale()
    }
    fn set_title(&mut self, title: &str) {
        self.1.title = title.into();
    }
    fn capture_mouse(&mut self, captured: bool) {
        self.1.has_mouse = captured;
    }
}

const FRAME: Duration = Duration::from_millis(16);

/// A program around the client. Its script runs after the frames with these numbers.
struct Program<S> {
    client: Client,
    games: Games,
    told: Told,
    script: S,
    done: Option<u32>,
}

impl<S: FnMut(u32, &mut Client, &Games, &Told)> App for Program<S> {
    fn start(&mut self, window: &mut dyn Window) -> AppResult<()> {
        self.client.start(&mut Watched(window, &mut self.told))
    }
    fn event(&mut self, window: &mut dyn Window, event: Event) -> AppResult<Flow> {
        let mut window = Watched(window, &mut self.told);
        self.client.event(&mut window, event)
    }
    fn frame(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        let mut window = Watched(window, &mut self.told);
        if let Err(error) = self.client.frame(&mut window, now) {
            // Only the game has ended.
            error.downcast::<SessionError>()?;
            self.client.leave();
        }
        let frame = (now.as_millis() / FRAME.as_millis()) as u32;
        if !self.client.is_loading() && self.done != Some(frame) {
            self.done = Some(frame);
            (self.script)(frame, &mut self.client, &self.games, &self.told);
        }
        Ok(Flow::Continue)
    }
    fn is_loading(&self) -> bool {
        self.client.is_loading()
    }
}

fn run(
    frames: u32,
    events: Vec<(u32, Event)>,
    script: impl FnMut(u32, &mut Client, &Games, &Told),
) {
    ALIVE.set([0; 3]);
    let platform = Scripted {
        frame_time: FRAME,
        frames,
        events,
        scale: 1.0,
    };
    let modules: [&dyn Module; 10] = [
        &CountedModule,
        &platform,
        &net_memory::MemoryModule,
        &physics_classic::ClassicModule,
        &map_text::TextModule,
        &material_toml::MaterialModule,
        &model_gltf::GltfModule,
        &music_ogg::OggModule,
        &mechanisms::MechanismsModule,
        &script_luau::LuauModule,
    ];
    let mut registry = modules::assemble(&modules).unwrap();
    let source = Box::new(Embedded(FILES));
    let project = project::open_from(source, vec![], &modules::names(&modules)).unwrap();
    let options = Options {
        maps: Maps {
            project: Some(project),
        },
        ..Options::default()
    };
    let (client, games) = prepare(&mut registry, options, |_| {}).unwrap();
    let mut program = Program {
        client,
        games,
        told: Told::default(),
        script,
        done: None,
    };
    let platform: Box<dyn Platform> = registry.take().unwrap();
    let window = WindowOptions {
        title: String::new(),
        width: 160,
        height: 90,
        icon: None,
    };
    platform.run(window, &mut program).unwrap();
}

fn picture(client: &mut Client) -> Image {
    client.capture().unwrap().unwrap()
}

fn middle(picture: &Image) -> [u8; 4] {
    let pixel = (picture.height / 2 * picture.width + picture.width / 2) as usize;
    picture.rgba.as_chunks().0[pixel]
}

#[test]
fn one_window_plays_one_game_after_another() {
    let click = Event::MouseButton {
        button: MouseButton::Left,
        pressed: true,
    };
    let walk = Event::Key {
        key: Key::Letter('W'),
        pressed: true,
    };
    let mut first = None;
    let mut done = false;
    // The click without a game does nothing, and nobody walks after the walk key.
    let events = vec![(30, click), (195, click), (195, walk)];
    run(300, events, |frame, client, games, told| match frame {
        5 => {
            assert!(client.session().is_none());
            assert_eq!(told.title, "Two games");
            games.play(client, None, None).unwrap();
        }
        // The same number of frames after its start as below.
        85 => {
            assert_eq!(told.title, "Two games - Esc frees the mouse");
            let shown = picture(client);
            assert_eq!(middle(&shown), RED);
            assert_eq!(ALIVE.get()[2], 1, "the music plays");
            first = Some((shown, ALIVE.get()));
            games.play(client, Some("maps/b.map"), None).unwrap();
        }
        165 => {
            assert!(told.has_mouse, "the next level takes nothing away");
            let shown = picture(client);
            assert_eq!(middle(&shown), GREEN);
            assert_eq!(ALIVE.get()[2], 0, "the music has ended");
            let error = games.play(client, Some("maps/none.map"), None);
            assert!(error.err().unwrap().to_string().contains("none.map"));
        }
        190 => {
            let session = client.session().unwrap();
            assert_eq!(session.map_name(), Some("maps/b.map"));
            assert_eq!(middle(&picture(client)), GREEN);
            client.leave();
            assert_eq!(ALIVE.get()[0], 0, "no mesh stays");
        }
        200 => {
            assert!(client.session().is_none() && !told.has_mouse);
            assert_eq!(told.title, "Two games");
            let shown = picture(client);
            assert!(shown.rgba.as_chunks().0.iter().all(|p| *p == BLACK));
            games.play(client, Some("maps/a.map"), None).unwrap();
        }
        280 => {
            let (picture_before, alive) = first.take().unwrap();
            let same = picture(client).rgba == picture_before.rgba;
            assert!(same, "the picture differs");
            assert_eq!(ALIVE.get(), alive);
            client.leave();
            let [meshes, _, music] = ALIVE.get();
            assert_eq!([meshes, music], [0; 2]);
            done = true;
        }
        _ => {}
    });
    assert!(done);
}

#[test]
fn a_server_that_does_not_answer_ends_only_its_game() {
    let network = net_memory::Network::default();
    let mut done = false;
    run(900, Vec::new(), |frame, client, games, _| match frame {
        0 => {
            let nowhere = network.endpoint().address();
            let connection = Connection {
                password: String::new(),
                contact: Contact::new(Box::new(network.endpoint()), nowhere),
                companion: None,
                item_scripts: Default::default(),
            };
            client.join(connection).unwrap();
            assert!(client.session().is_some());
        }
        800 => {
            assert!(client.session().is_none());
            // This program has no way to other computers.
            assert!(games.join(client, "127.0.0.1").is_err());
            games.play(client, None, None).unwrap();
        }
        890 => {
            assert!(client.session().unwrap().player().is_some());
            done = true;
        }
        _ => {}
    });
    assert!(done);
}
