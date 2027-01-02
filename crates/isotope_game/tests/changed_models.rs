// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Models that change on disk while someone plays: the players, what they hold, and the
//! files beside them.

use assets::{Assets, Folder, Model, Skin};
use content::Maps;
use game_client::hands::Hands;
use game_client::scene::{Figure, Scene, camera};
use game_client::session::Session;
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use glam::{Vec3, vec3};
use hitboxes::Player;
use isotope_game::{MODULES, Options, local_server, start};
use modules::Module;
use net_memory::Network;
use physics_api::Command;
use platform_api::{App, Window};
use render_api::*;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use world::{EntityType, EntityTypes, Item};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
/// A busy computer can be this late.
const LATE: Duration = Duration::from_secs(20);

const FILES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-files");

const YARD: &str = "isotope-map 1
ambient 255 255 255
spawn at 0 0 0
spawn at 3 0 0
box min -20 -20 -1 max 20 20 0 texture a
entity giver";

/// A project of its own, which is deleted at the end.
struct Project(PathBuf);

impl Project {
    fn new(name: &str) -> Self {
        let name = format!("isotope-changed-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(folder.join("models")).unwrap();
        Self(folder)
    }

    fn write(&self, name: &str, bytes: impl AsRef<[u8]>) {
        std::fs::write(self.0.join(name), bytes).unwrap();
    }

    fn remove(&self, name: &str) {
        std::fs::remove_file(self.0.join(name)).unwrap();
    }

    /// From `test-files`.
    fn copy(&self, name: &str) {
        self.write(name, std::fs::read(Path::new(FILES).join(name)).unwrap());
    }

    fn assets(&self) -> Assets {
        assets_in(&self.0)
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn assets_in(folder: &Path) -> Assets {
    let importers = modules::assemble(MODULES).unwrap().take().unwrap();
    let folder = Folder::open(folder).unwrap();
    Assets::new(vec![Box::new(folder)], importers, None)
}

/// The default player, half as high and all in one color. It has only the first
/// three of its bones, and of its animations only one.
fn small(color: [u8; 4]) -> Vec<u8> {
    let files = assets_in(Path::new(FILES));
    let mut model = Model::clone(&files.load("models/player.glb").get());
    let skeleton = model.skeleton.as_mut().unwrap();
    skeleton.bones.truncate(3);
    skeleton.attachments.clear();
    skeleton.animations.retain(|a| a.name == "hold");
    let tracks = &mut skeleton.animations[0].tracks;
    tracks.iter_mut().for_each(|track| track.bone %= 3);
    let mut found = Vec::new();
    tracks.retain(|track| {
        let part = (track.bone, std::mem::discriminant(&track.values));
        let is_new = !found.contains(&part);
        found.push(part);
        is_new
    });
    for mesh in &mut model.meshes {
        mesh.skins.fill(Skin::one(0));
        for point in &mut mesh.points {
            point.position[2] *= 0.5;
        }
    }
    for pixel in model
        .textures
        .iter_mut()
        .flat_map(|t| t.rgba.as_chunks_mut().0)
    {
        *pixel = color;
    }
    model_gltf::write(&model, None)
}

struct NoWindow;

impl Window for NoWindow {
    fn target(&self) -> Target {
        Target::Offscreen {
            width: 160,
            height: 90,
        }
    }
    fn scale(&self) -> f32 {
        1.0
    }
    fn set_title(&mut self, _: &str) {}
    fn capture_mouse(&mut self, _: bool) {}
}

/// The whole game, as `isotope-game --project` plays it.
#[test]
fn someone_who_plays_sees_each_new_model() {
    let project = Project::new("play");
    let settings = "format = 1
name = \"Play\"
version = \"1.0.0\"
author = \"Ada\"
license = \"MIT\"
start_map = \"maps/start.map\"
cameras = [\"follow\"]";
    project.write("isotope.toml", settings);
    std::fs::create_dir(project.0.join("maps")).unwrap();
    let map = YARD.replace("\nentity giver", "");
    project.write("maps/start.map", map);
    let modules: [&dyn Module; 8] = [
        &render_soft::SoftModule,
        &net_memory::MemoryModule,
        &physics_classic::ClassicModule,
        &map_text::TextModule,
        &audio_silent::SilentModule,
        &cameras::CamerasModule,
        &model_gltf::GltfModule,
        &texture_png::PngModule,
    ];
    let mut registry = modules::assemble(&modules).unwrap();
    let maps = Maps {
        project: Some(packages::open(&project.0, &[], &[]).unwrap()),
    };
    let options = Options {
        maps,
        ..Options::default()
    };
    let mut client = start(&mut registry, options, |_| {}).unwrap();
    client.start(&mut NoWindow).unwrap();
    let begun = Instant::now();
    // Until the player is red, green or neither, and how long that took.
    let mut wait_for = |expected: Option<usize>| {
        let start = Instant::now();
        loop {
            client.frame(&mut NoWindow, begun.elapsed()).unwrap();
            let picture = client.capture().unwrap().unwrap();
            let pixels = picture.rgba.as_chunks::<4>().0.iter();
            let shows = |color: usize| {
                let others = [0, 1, 2].into_iter().filter(move |other| *other != color);
                let mut pixels = pixels.clone();
                pixels.any(|p| p[color] > 60 && others.clone().all(|other| p[other] == 0))
            };
            let seen = [0, 1].into_iter().find(|color| shows(*color));
            if seen == expected && client.placement().is_some() {
                return start.elapsed();
            }
            assert!(start.elapsed() < LATE, "{expected:?}: {seen:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    let (red, green) = (small([255, 0, 0, 255]), small([0, 255, 0, 255]));
    let player = "models/player.glb";
    wait_for(None);
    let mut times = Vec::new();
    for (color, model) in [(0, &red), (1, &green), (0, &red)] {
        project.write(player, model);
        times.push(wait_for(Some(color)));
    }
    let fastest = times.iter().min().unwrap();
    assert!(*fastest < Duration::from_secs(1), "{times:?}");
    project.write(player, &green[..green.len() / 2]);
    wait_for(None);
    project.write(player, &green);
    wait_for(Some(1));
    project.remove(player);
    wait_for(None);
}

/// Counts what is not freed.
struct Counted {
    renderer: Box<dyn Renderer>,
    kept: Rc<Cell<[i32; 2]>>,
}

impl Counted {
    fn count(&self, index: usize, by: i32) {
        let mut kept = self.kept.get();
        kept[index] += by;
        self.kept.set(kept);
    }
}

impl Renderer for Counted {
    fn info(&self) -> Info {
        self.renderer.info()
    }
    fn create_mesh(&mut self, data: &MeshData) -> Result<MeshId, RenderError> {
        self.count(0, 1);
        self.renderer.create_mesh(data)
    }
    fn create_model_mesh(&mut self, data: &ModelMeshData) -> Result<MeshId, RenderError> {
        self.count(0, 1);
        self.renderer.create_model_mesh(data)
    }
    fn create_texture(&mut self, data: &TextureData) -> Result<TextureId, RenderError> {
        self.count(1, 1);
        self.renderer.create_texture(data)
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
        self.count(0, -1);
        self.renderer.destroy_mesh(id);
    }
    fn destroy_texture(&mut self, id: TextureId) {
        self.count(1, -1);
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

/// Everyone holds a wrench, and does something else now and then.
fn giver() -> EntityType {
    EntityType::new("giver", "").logic(|world, _| {
        let players: Vec<_> = world.players().iter().map(|player| player.id).collect();
        for player in players {
            if world.held(player).is_none() {
                world.hold(player, Some(Item::new("wrench").unwrap()));
            }
            if world.tick() % 50 == 0 {
                world.animate(player, Some("throw"));
            }
            if world.tick() == 60 {
                world.animate(player, Some("saw"));
            }
        }
        Ok(())
    })
}

/// The first player watches the second. Both walk around.
struct Game {
    assets: Assets,
    network: Network,
    server: Server,
    players: [Session; 2],
    renderer: Counted,
    scene: Scene,
    now: Duration,
}

impl Game {
    fn new(project: &Project) -> Self {
        let map = || map_text::parse(YARD.as_bytes()).unwrap();
        let mut assets = project.assets();
        assets.watch().unwrap();
        let network = Network::default();
        let physics = physics_classic::BACKEND;
        let mut types = EntityTypes::default();
        types.register(giver()).unwrap();
        let (mut server, address) =
            local_server(&network, physics, types, "yard", (map(), 1), 2).unwrap();
        server.follow_player(Player::follow(&assets));
        let session = || {
            let load = move |_: &str| Ok((map(), 1));
            let transport = Box::new(network.endpoint());
            Session::new(transport, address, physics, Box::new(load)).unwrap()
        };
        let players = [session(), session()];
        let target = Target::Offscreen {
            width: 32,
            height: 32,
        };
        let mut renderer = Counted {
            renderer: (render_soft::BACKEND.create)(target).unwrap(),
            kept: Rc::default(),
        };
        let scene = Scene::load(&mut renderer, &map(), &assets).unwrap();
        Self {
            assets,
            network,
            server,
            players,
            renderer,
            scene,
            now: Duration::ZERO,
        }
    }

    /// Also draws what the first player sees. Returns how many meshes the other player
    /// has: one, and two of the wrench.
    fn tick(&mut self) -> usize {
        self.now += TICK;
        self.network.advance(TICK);
        self.server.update(self.now);
        let command = Command {
            forward: 50,
            yaw: self.now.as_secs_f32() * 3.0,
            ..Command::default()
        };
        let renderer = &mut self.renderer;
        self.scene.refresh(renderer, &self.assets).unwrap();
        for player in &mut self.players {
            player.set_animations(self.scene.animations());
            player.update(self.now, command).unwrap();
        }
        let figures = self.players[0].figures(self.now);
        (self.scene.load_items(renderer, &self.assets, &figures)).unwrap();
        let posed = self.scene.pose(&figures, None);
        let map = self.scene.draws(None, &[], &[], Duration::ZERO).len();
        let draws = self.scene.draws(None, &posed, &[], Duration::ZERO);
        let frame = Frame {
            camera: camera(vec3(-4.0, 0.0, 1.0), 0.0, 0.0),
            area: None,
            clear: [0.0; 3],
            sky: None,
            fog: None,
            draws: &draws,
            sprites: &[],
            overlay: &Overlay::default(),
            lights: &[],
        };
        renderer.render(&frame).unwrap();
        // The server finds out how everyone stands.
        self.hit(1.0);
        draws.len() - map
    }

    fn other(&self) -> Figure {
        self.server.figures().nth(1).unwrap().1
    }

    /// Whether a shot at this height hits the second player, for the server.
    fn hit(&self, height: f32) -> bool {
        let mut figures = self.server.figures();
        let (Some((first, _)), Some((_, other))) = (figures.next(), figures.next()) else {
            return false;
        };
        // From above, which finds how high they are at the middle.
        let from = other.position + Vec3::Z * 3.0;
        let to = other.position + Vec3::Z * height;
        (self.server.trace_players(from, to, Some(first))).is_some()
    }

    /// Plays on until this is so, and then for a second.
    fn play_until(&mut self, what: &str, is_so: impl Fn(&Self, usize) -> bool) {
        let start = Instant::now();
        loop {
            let meshes = self.tick();
            if is_so(self, meshes) {
                break;
            }
            assert!(start.elapsed() < LATE, "{what}: {meshes} meshes");
            std::thread::sleep(Duration::from_millis(1));
        }
        for _ in 0..TICKS_PER_SECOND {
            self.tick();
        }
        // Everyone means the same by the numbers.
        let set = self.scene.animations();
        let does = |figure: &Figure, name: &str| {
            let number = set.action_number(name);
            let acting = figure.acting.iter();
            number.is_some() && acting.last().map(|acting| acting.action) == number
        };
        while set.action_number("hold").is_some() {
            self.tick();
            let seen = self.players[0].figures(self.now).remove(0);
            let own = self.players[1].own_figure(self.now, 0.0, 0.0).unwrap();
            if [&seen, &own, &self.other()].iter().all(|f| does(f, "hold")) {
                break;
            }
            assert!(start.elapsed() < LATE, "{what}: nobody holds the wrench");
        }
    }
}

#[test]
fn server_and_players_change_to_the_same_model_in_the_middle_of_an_action() {
    let project = Project::new("both");
    let player = "models/player.glb";
    let animations = "models/player.animations.toml";
    for file in [player, animations, "models/wrench.glb"] {
        project.copy(file);
    }
    let mut game = Game::new(&project);
    game.play_until("the player", |_, meshes| meshes == 3);
    assert!(game.hit(1.6));
    let first = game.renderer.kept.get();
    let numbers = game.scene.animations().actions().len();
    assert!(numbers > 3);

    let small = small([255; 4]);
    for _ in 0..3 {
        // Fewer bones, animations and actions, and no hand to hold the wrench.
        project.write(player, &small);
        project.write(animations, "[actions.hold]\nrepeats = true");
        game.play_until("the small one", |game, _| {
            !game.hit(1.3) && game.scene.animations().actions().len() == 1
        });
        assert!(game.hit(0.3));
        project.copy(player);
        project.copy(animations);
        game.play_until("the large one", |game, meshes| {
            meshes == 3 && game.hit(1.6) && game.scene.animations().actions().len() == numbers
        });
        assert_eq!(game.renderer.kept.get(), first);
    }

    // The boxes alone.
    let head = "[head]\nskip = true\n[neck]\nskip = true";
    project.write("models/player.hitboxes.toml", head);
    game.play_until("no head", |game, _| !game.hit(1.6));
    project.remove("models/player.hitboxes.toml");
    game.play_until("a head", |game, _| game.hit(1.6));

    // The simple figure has four parts, and nothing to hold with.
    project.write(player, &small[..100]);
    game.play_until("the simple figure", |_, meshes| meshes == 4);
    assert!(game.hit(1.6) && game.scene.animations().actions().is_empty());
    project.remove(player);
    project.write(player, &small);
    game.play_until("the small one again", |game, _| !game.hit(1.3));

    let Game {
        scene,
        mut renderer,
        ..
    } = game;
    scene.destroy(&mut renderer);
    assert_eq!(renderer.kept.get(), [0; 2]);
}

#[test]
fn an_action_ends_instead_of_becoming_the_one_that_gets_its_number() {
    let project = Project::new("numbers");
    project.copy("models/player.glb");
    let animations = "models/player.animations.toml";
    let saw = "[actions.saw]\nanimation = \"run\"\nrepeats = true\n";
    project.write(animations, saw);
    let mut game = Game::new(&project);
    let acts = |game: &Game| {
        let seen = game.players[0].figures(game.now).remove(0);
        let own = game.players[1].own_figure(game.now, 0.0, 0.0).unwrap();
        let all = [seen, own, game.other()];
        all.map(|figure| figure.acting.last().map(|acting| acting.action))
    };
    game.play_until("the start", |_, meshes| meshes == 1);
    game.play_until("the saw", |game, _| acts(game) == [Some(1); 3]);
    project.write(animations, saw.replace("saw", "aim") + saw);
    game.play_until("two actions", |game, _| {
        game.scene.animations().actions().len() == 2
    });
    assert_eq!(acts(&game), [None; 3]);
}

#[test]
fn a_model_that_lends_its_animations_counts_too() {
    let project = Project::new("shared");
    project.copy("models/player.glb");
    project.write(
        "models/player.animations.toml",
        "share = [\"models/other.glb\"]\n[actions.hold]\nanimation = \"wave\"",
    );
    let mut game = Game::new(&project);
    let knows = |game: &Game| {
        let set = game.scene.animations();
        // Without the animation, it takes no time.
        set.actions()[0].ends_after() > Some(0.5)
    };
    game.play_until("nothing", |_, meshes| meshes == 1);
    assert!(!knows(&game));
    let mut lender = Model::clone(&project.assets().load("models/player.glb").get());
    let skeleton = lender.skeleton.as_mut().unwrap();
    skeleton.animations.retain(|a| a.name == "hold");
    skeleton.animations[0].name = "wave".into();
    project.write("models/other.glb", model_gltf::write(&lender, None));
    game.play_until("the lender", |game, _| knows(game));
    project.remove("models/other.glb");
    game.play_until("no lender", |game, _| !knows(game));
}

#[test]
fn what_players_hold_changes_with_its_files() {
    let project = Project::new("held");
    for file in ["models/player.glb", "models/wrench.glb"] {
        project.copy(file);
    }
    let mut game = Game::new(&project);
    game.play_until("the wrench", |_, meshes| meshes == 3);
    let kept = game.renderer.kept.get();
    let mut hands = Hands::default();
    let item = Item::new("wrench").unwrap();
    for second in 0..2 {
        hands.follow(Some(&item), 0.0, 0.0, Duration::from_secs(second));
    }
    let eye = vec3(0.0, 0.0, 1.7);
    // How far to the right it is in first person, for each metre ahead.
    let aside = |game: &Game| {
        let placement = camera_api::Placement {
            position: eye,
            yaw: 0.0,
            pitch: 0.0,
            shows_player: false,
        };
        let figure = Figure {
            animations: Vec::new(),
            acting: Vec::new(),
            ..game.other()
        };
        let view = camera(eye, 0.0, 0.0);
        let draws = (game.scene).held_draws(&hands, &figure, eye, &placement, &view);
        let away = draws[0].transform.w_axis.truncate() - eye;
        -away.y / away.x
    };
    assert!((aside(&game) - 0.28 / 0.5).abs() < 0.01);
    project.write("models/wrench.item.toml", "place = [0.28, 0.9, -0.33]");
    game.play_until("further away", |game, _| {
        (aside(game) - 0.28 / 0.9).abs() < 0.01
    });

    project.remove("models/wrench.glb");
    game.play_until("empty hands", |_, meshes| meshes == 1);
    let [meshes, textures] = game.renderer.kept.get();
    assert!(meshes == kept[0] - 2 && textures < kept[1]);
    project.write("models/wrench.glb", "not a model");
    game.play_until("still empty", |_, meshes| meshes == 1);
    project.copy("models/wrench.glb");
    game.play_until("the wrench again", |_, meshes| meshes == 3);
    assert_eq!(game.renderer.kept.get(), kept);
}
