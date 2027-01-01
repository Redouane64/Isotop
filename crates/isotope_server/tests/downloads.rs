// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A player joins the real server program without having its game, downloads it, plays and
//! goes back to their own.
//!
//! Cargo does not run these functions itself, because this program is also the restricted
//! process for the scripts of the server, which has to begin in `main`.

#[allow(dead_code)]
mod running;

use content::Maps;
use game_client::{Client, pressed_key};
use game_start::{Options, Shell, Visits};
use modules::{Module, Registry};
use net_noise::ServerKey;
use packages::Downloads;
use platform_api::{App, Event, Flow, Key, Window};
use project::{FolderName, Line, NewProject, ShortName};
use render_api::Target;
use running::{Running, start};
use settings::Settings;
use std::cell::Cell;
use std::error::Error;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

const SERVER: &str = env!("CARGO_BIN_EXE_isotope-server");
/// Far more than it takes, for slow computers.
const DEADLINE: Duration = Duration::from_secs(60);
const SECRET: &str = "-- a secret of the server";
const KEPT: &str = "volume = 30\n";
const MODULES: &[&dyn Module] = &[
    &render_soft::SoftModule,
    &audio_silent::SilentModule,
    &net_udp::UdpModule,
    &net_noise::NoiseModule,
    &net_memory::MemoryModule,
    &physics_classic::ClassicModule,
    &map_text::TextModule,
    &material_toml::MaterialModule,
    &texture_png::PngModule,
    &model_gltf::GltfModule,
    &mechanisms::MechanismsModule,
    &cameras::CamerasModule,
    &script_process::ProcessModule,
    &script_luau::LuauModule,
];

const TESTS: &[(&str, fn())] = &[
    (
        "a_player_downloads_an_unknown_map_plays_it_and_goes_home",
        a_player_downloads_an_unknown_map_plays_it_and_goes_home,
    ),
    ("a_server_can_keep_its_game", a_server_can_keep_its_game),
];

fn main() -> ExitCode {
    if let Some(code) = script_process::serve(MODULES) {
        return code;
    }
    let wanted = std::env::args().skip(1).find(|word| !word.starts_with('-'));
    for (name, test) in TESTS {
        if wanted.as_ref().is_none_or(|wanted| name.contains(wanted)) {
            println!("{name}");
            test();
        }
    }
    ExitCode::SUCCESS
}

fn assemble() -> Result<Registry, Box<dyn Error>> {
    Ok(modules::assemble(MODULES)?)
}

thread_local! {
    static IS_FULL_SCREEN: Cell<bool> = const { Cell::new(false) };
}

struct Small;

impl Window for Small {
    fn target(&self) -> Target {
        Target::Offscreen {
            width: 64,
            height: 36,
        }
    }
    fn scale(&self) -> f32 {
        1.0
    }
    fn set_title(&mut self, _: &str) {}
    fn capture_mouse(&mut self, _: bool) {}
    fn is_full_screen(&self) -> bool {
        IS_FULL_SCREEN.get()
    }
    fn set_full_screen(&mut self, is_full: bool) {
        IS_FULL_SCREEN.set(is_full);
    }
}

/// Two projects with the same name, and what the player has. Gone after the test.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let temp = format!("isotope-downloads-{name}-{}", std::process::id());
        let temp = Self(std::env::temp_dir().join(temp));
        let line = |text| Line::new(text).unwrap();
        for side in ["server", "player"] {
            let workspace = temp.0.join(side);
            fs::create_dir_all(&workspace).unwrap();
            let new = NewProject {
                folder: FolderName::new("game").unwrap(),
                name: line("Game"),
                author: line(side),
                license: line("MIT"),
            };
            project::create(&workspace, &new).unwrap();
        }
        let map = "isotope-map 1\nspawn at 1 2 0\nbox min -9 -9 -1 max 9 9 0 texture tiles";
        temp.write("server/game/maps/start.map", map.as_bytes());
        temp.write("server/game/scripts/a.luau", SECRET.as_bytes());
        let quits = "function draw()\n\tif was_pressed('wave') then request('quit') end\nend";
        temp.write("server/game/view-scripts/a.luau", quits.as_bytes());
        let wave = "\n[wave]\nlabel = 'Wave'\nkeys = ['G']\n";
        let controls = include_str!("../../controls/src/default.toml").to_string() + wave;
        temp.write("server/game/controls/play.toml", controls.as_bytes());
        let settings = temp.0.join("server/game/isotope.toml");
        let text = fs::read_to_string(&settings).unwrap();
        assert!(!text.contains("[play]"), "{text}");
        fs::write(settings, format!("{text}\n[play]\ncontrols = 'play'\n")).unwrap();
        // Nothing in the map uses it.
        let noise: Vec<u8> = (0..1_500_000_u32)
            .map(|i| (i.wrapping_mul(i) >> 7) as u8)
            .collect();
        temp.write("server/game/textures/noise.png", &noise);

        let menu = "[[panels]]\nparts = [{ kind = 'button', text = 'Quit', does = 'quit' }]";
        temp.write("player/game/menus/main.toml", menu.as_bytes());
        let settings = temp.0.join("player/game/isotope.toml");
        let text = fs::read_to_string(&settings).unwrap();
        fs::write(settings, format!("start_menu = 'main'\n{text}")).unwrap();
        // The game of the server could overwrite this one.
        fs::create_dir_all(temp.own_folder()).unwrap();
        fs::write(temp.own_folder().join("settings.toml"), KEPT).unwrap();
        fs::create_dir_all(temp.save().parent().unwrap()).unwrap();
        fs::write(temp.save(), "a saved game").unwrap();
        temp
    }

    fn write(&self, name: &str, file: &[u8]) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, file).unwrap();
    }

    fn user(&self) -> PathBuf {
        self.0.join("user")
    }

    /// Of the player's own game.
    fn own_folder(&self) -> PathBuf {
        project::game_folder(&self.user(), &Line::new("Game").unwrap())
    }

    /// Of the player's own game.
    fn save(&self) -> PathBuf {
        self.own_folder().join("saves/quick.save")
    }

    fn serve(&self, more: &[&str]) -> (Running, SocketAddr) {
        let folder = self.0.join("server");
        let arguments = [&["--project", "game", "--key-folder", "."], more].concat();
        start(SERVER.as_ref(), &folder, &arguments)
    }

    fn join(&self, server: SocketAddr) -> Shell {
        let key = ServerKey::load(&self.0.join("server")).unwrap();
        let (user, game) = (self.user(), self.0.join("player/game"));
        let home = move || options(&user, &game);
        let options = Options {
            connect: Some(format!("{server}#{}", key.fingerprint())),
            visits: Some(Visits {
                downloads: Downloads::new(self.0.join("downloads")),
                assemble: Box::new(assemble),
                modules: modules::names(MODULES),
                home: Box::new(home),
                has_menu: true,
                renderer: None,
            }),
            ..options(&self.user(), &self.0.join("player/game")).unwrap()
        };
        let mut shell = Shell::new(&mut assemble().unwrap(), options, |_| {}).unwrap();
        shell.start(&mut Small).unwrap();
        shell
    }

    /// How much is there of a download that is not complete.
    fn part(&self) -> Option<u64> {
        let files = fs::read_dir(self.0.join("downloads")).ok()?;
        let mut files = files.map(|file| file.unwrap());
        let part = files.find(|file| file.path().extension().is_some_and(|e| e == "part"))?;
        // Windows keeps an old size in the list of files while somebody writes to one.
        Some(fs::metadata(part.path()).ok()?.len())
    }

    /// The only file that was downloaded.
    fn downloaded(&self) -> Vec<u8> {
        let files = fs::read_dir(self.0.join("downloads")).unwrap();
        let files: Vec<_> = files.map(|file| file.unwrap().path()).collect();
        assert_eq!(files.len(), 1, "{files:?}");
        fs::read(&files[0]).unwrap()
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn options(user: &Path, game: &Path) -> Result<Options, Box<dyn Error>> {
    let project = project::open(game, &modules::names(MODULES))?;
    Ok(Options {
        settings: Settings::open(Some(user), Some(&project))?,
        user_folder: Some(user.into()),
        saves: Some(saves::Folder::for_project(user, &project.settings.name)),
        maps: Maps {
            project: Some(project),
        },
        ..Options::default()
    })
}

fn press(shell: &mut Shell, key: Key) -> Flow {
    let event = Event::Key { key, pressed: true };
    shell.event(&mut Small, event).unwrap()
}

/// Goes on until this is so, and says where if it never is. Times count from `start`, for all of one shell.
#[track_caller]
fn play(shell: &mut Shell, start: Instant, is_so: impl Fn(&mut Shell) -> bool) {
    let deadline = Instant::now() + DEADLINE;
    while !is_so(shell) {
        assert!(Instant::now() < deadline, "{:?}", shell.take_told());
        let flow = shell.frame(&mut Small, start.elapsed()).unwrap();
        assert_eq!(flow, Flow::Continue, "nobody asked for the end");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Once the question has shown long enough to be read.
fn agree(shell: &mut Shell, start: Instant) {
    let question = shell.question();
    press(shell, Key::Enter);
    assert!(question == shell.question(), "a key for something else");
    let ready = Instant::now() + Duration::from_millis(600);
    play(shell, start, |_| Instant::now() > ready);
    press(shell, Key::Enter);
}

fn is_there(client: &Client) -> bool {
    let player = client.session().and_then(|session| session.player());
    // The player's own map has its spawn elsewhere.
    player.is_some_and(|player| player.position.truncate().to_array() == [1.0, 2.0])
        && client.placement().is_some()
}

fn a_player_downloads_an_unknown_map_plays_it_and_goes_home() {
    let temp = Temp::new("whole");
    let (server, address) = temp.serve(&[]);
    let start = Instant::now();

    // They see who made the game before anything is downloaded, and stop in the middle.
    let mut shell = temp.join(address);
    play(&mut shell, start, |shell| shell.question().is_some());
    let question = shell.question().unwrap();
    for part in [
        "\"Game\"",
        "By server",
        "License: MIT",
        "1.5 MB",
        "127.0.0.1",
    ] {
        assert!(question.contains(part), "{part}: {question}");
    }
    assert_eq!(temp.part(), None);
    agree(&mut shell, start);
    play(&mut shell, start, |_| temp.part() > Some(200_000));
    assert_eq!(press(&mut shell, Key::Escape), Flow::Continue);
    assert!(shell.client().has_menu(), "back in the own menu");
    drop(shell);
    let before = temp.part().unwrap();

    // Another time, it goes on from there.
    let start = Instant::now();
    let mut shell = temp.join(address);
    play(&mut shell, start, |shell| shell.question().is_some());
    agree(&mut shell, start);
    play(&mut shell, start, |shell| {
        assert!(temp.part().is_none_or(|part| part >= before));
        is_there(shell.client())
    });
    let file = temp.downloaded();
    let has = |text: &str| file.windows(text.len()).any(|part| part == text.as_bytes());
    assert!(has("maps/start.map") && !has(SECRET) && has("view-scripts/a.luau"));

    // What they choose here stays apart from their own game of the same name.
    let jump = ShortName::new("jump").unwrap();
    let key = Event::Key {
        key: Key::Letter('P'),
        pressed: true,
    };
    IS_FULL_SCREEN.set(true);
    for _ in 0..30 {
        let flow = shell.frame(&mut Small, start.elapsed()).unwrap();
        assert_eq!(flow, Flow::Continue, "nobody asked for the end");
        std::thread::sleep(Duration::from_millis(5));
    }
    let key = pressed_key(&key).unwrap();
    shell.client_mut().change_key(&jump, key).unwrap();
    assert!(temp.user().join("servers").exists());
    let own = fs::read_dir(temp.own_folder()).unwrap();
    let mut own: Vec<_> = own.map(|entry| entry.unwrap().file_name()).collect();
    own.sort();
    // The list of servers belongs to the player, also while they visit one.
    assert_eq!(own, [".lock", "saves", "servers.toml", "settings.toml"]);

    // The end of the server leads to their own menu.
    drop(server);
    play(&mut shell, start, |shell| shell.client().has_menu());
    assert!(shell.take_told().unwrap().contains("lost"));
    shell.frame(&mut Small, start.elapsed()).unwrap();
    assert!(!IS_FULL_SCREEN.get(), "as the player had it at home");
    assert!(!temp.user().join("machine.toml").exists());
    assert!(temp.save().exists());
    let kept = fs::read_to_string(temp.own_folder().join("settings.toml")).unwrap();
    assert_eq!(kept, KEPT);

    // Once it was downloaded, nobody is asked again.
    let (_server, address) = temp.serve(&[]);
    let start = Instant::now();
    let mut shell = temp.join(address);
    play(&mut shell, start, |shell| {
        assert_eq!(shell.question(), None);
        is_there(shell.client())
    });

    // Its view script runs here, in the other process. When it ends the program, the player
    // only leaves the game of the server.
    assert!(!shell.client().has_menu());
    let wave = ShortName::new("wave").unwrap();
    // Again and again, because a script may rest for a moment on a busy computer.
    play(&mut shell, start, |shell| {
        shell.client_mut().press(&wave).unwrap();
        shell.client().has_menu()
    });
    assert!(shell.client().session().is_none());
    drop(shell);

    let start = Instant::now();
    let mut shell = temp.join(address);
    play(&mut shell, start, |shell| is_there(shell.client()));

    // What its menus and scripts ask for after leaving does not reach the own game.
    for request in ["leave", "delete quick", "join 127.0.0.1:9"] {
        let request = request.parse().unwrap();
        shell.client_mut().ask(request);
    }
    play(&mut shell, start, |shell| shell.client().has_menu());
    for _ in 0..5 {
        shell.frame(&mut Small, start.elapsed()).unwrap();
    }
    assert!(temp.save().exists());
    assert!(shell.client().has_menu() && shell.client().session().is_none());
}

fn a_server_can_keep_its_game() {
    let temp = Temp::new("kept");
    let (_server, address) = temp.serve(&["--downloads", "0"]);
    let mut shell = temp.join(address);
    play(&mut shell, Instant::now(), |shell| {
        shell.client().has_menu()
    });
    let told = shell.take_told().unwrap();
    assert!(told.contains("another version of the map"), "{told}");
}
