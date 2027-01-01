// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A player joins a server with a password and follows it to its next map, in their own
//! game or in the one that they download.

use content::Maps;
use game_server::Download;
use game_shared::protocol::*;
use game_start::{Hosted, Hosting, Options, Shell, Visits, host};
use modules::{Module, Registry};
use net_api::{OnlineNetwork, Secure, SecureConnections, Transport};
use net_memory::{Endpoint, Network};
use packages::Downloads;
use platform_api::{App, Event, Flow, Key, MouseButton, Window};
use project::{FolderName, Line, NewProject};
use render_api::Target;
use settings::Settings;
use std::cell::{Cell, RefCell};
use std::error::Error;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use std::{fs, io};

const FRAME: Duration = Duration::from_millis(16);
/// Far more than it takes, for slow computers.
const DEADLINE: Duration = Duration::from_secs(60);
const PASSWORD: &str = "open sesame";
const START: &str = "maps/start.map";
const NEXT: &str = "maps/next.map";
const MODULES: &[&dyn Module] = &[
    &render_soft::SoftModule,
    &audio_silent::SilentModule,
    &net_memory::MemoryModule,
    &physics_classic::ClassicModule,
    &map_text::TextModule,
    &material_toml::MaterialModule,
    &texture_png::PngModule,
    &model_gltf::GltfModule,
    &mechanisms::MechanismsModule,
    &cameras::CamerasModule,
    &script_luau::LuauModule,
];

#[derive(Default)]
struct Screen {
    is_captured: bool,
    clipboard: &'static str,
}

impl Window for Screen {
    fn target(&self) -> Target {
        Target::Offscreen {
            width: 480,
            height: 270,
        }
    }
    fn scale(&self) -> f32 {
        1.0
    }
    fn set_title(&mut self, _: &str) {}
    fn capture_mouse(&mut self, is_captured: bool) {
        self.is_captured = is_captured;
    }
    fn clipboard(&mut self) -> Option<String> {
        Some(self.clipboard.into())
    }
}

/// The network of the player, which counts their connections.
#[derive(Clone, Default)]
struct Online {
    network: Network,
    opened: Rc<Cell<usize>>,
}

impl net_api::Network for Online {
    fn open(&self, _: SocketAddr) -> io::Result<Box<dyn Transport>> {
        self.opened.update(|opened| opened + 1);
        Ok(Box::new(self.network.endpoint()))
    }
}

/// Only passes everything on.
struct Plain;

impl Secure for Plain {
    fn host(
        &self,
        transport: Box<dyn Transport>,
        _: &Path,
    ) -> io::Result<(Box<dyn Transport>, String)> {
        Ok((transport, String::new()))
    }
    fn join(
        &self,
        transport: Box<dyn Transport>,
        _: net_api::Server,
    ) -> io::Result<Box<dyn Transport>> {
        Ok(transport)
    }
}

/// In front of a server: lets nobody in without the password.
#[derive(Clone)]
struct Gate(Rc<RefCell<Door>>);

struct Door {
    endpoint: Endpoint,
    password: &'static str,
    /// What to answer instead of whether the password is right.
    refusal: Option<Refusal>,
    /// All passwords that came, without those that only repeat the last.
    heard: Vec<String>,
    /// Who was welcomed last.
    player: Option<(SocketAddr, u64)>,
    is_open: bool,
}

impl net_api::Network for Gate {
    fn open(&self, _: SocketAddr) -> io::Result<Box<dyn Transport>> {
        Ok(Box::new(self.clone()))
    }
}

impl Transport for Gate {
    fn send(&mut self, to: SocketAddr, packet: &[u8]) -> io::Result<()> {
        let mut door = self.0.borrow_mut();
        if let Ok(ToClient::Welcome { session, .. }) = ToClient::decode(packet) {
            door.player = Some((to, session));
        }
        match door.is_open {
            true => door.endpoint.send(to, packet),
            false => Ok(()),
        }
    }

    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>> {
        let door = &mut *self.0.borrow_mut();
        while let Some((size, from)) = door.endpoint.receive(buffer)? {
            let Ok(ToServer::Join {
                nonce, password, ..
            }) = ToServer::decode(&buffer[..size])
            else {
                return Ok(Some((size, from)));
            };
            let refusal = match door.refusal {
                Some(refusal) => Some(refusal),
                None if password == door.password => None,
                None if password.is_empty() => Some(Refusal::Password),
                None => Some(Refusal::WrongPassword),
            };
            if door.heard.last() != Some(&password) {
                door.heard.push(password);
            }
            let Some(reason) = refusal else {
                return Ok(Some((size, from)));
            };
            let answer = ToClient::Refused { nonce, reason }.encode();
            door.endpoint.send(from, &answer)?;
        }
        Ok(None)
    }

    fn address(&self) -> io::Result<SocketAddr> {
        Ok(self.0.borrow().endpoint.address())
    }
}

/// The project of the server, and that of the player, which has only the first map. Gone
/// after the test.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let folder = format!("isotope-next-map-{name}-{}", std::process::id());
        let temp = Self(std::env::temp_dir().join(folder));
        for side in ["server", "player"] {
            let workspace = temp.0.join(side);
            fs::create_dir_all(&workspace).unwrap();
            let new = NewProject {
                folder: FolderName::new("game").unwrap(),
                name: Line::new("Game").unwrap(),
                author: Line::new(side).unwrap(),
                license: Line::new("MIT").unwrap(),
            };
            project::create(&workspace, &new).unwrap();
        }
        temp.write("player", START, &map(1));
        temp.write("server", START, &map(1));
        temp.write("server", NEXT, &map(5));
        let menu = "[[panels]]\nparts = [{ kind = 'button', text = 'Quit', does = 'quit' }]";
        temp.write("player", "menus/main.toml", menu);
        let settings = temp.game("player").join("isotope.toml");
        let text = fs::read_to_string(&settings).unwrap();
        fs::write(settings, format!("start_menu = 'main'\n{text}")).unwrap();
        temp
    }

    fn game(&self, side: &str) -> PathBuf {
        self.0.join(side).join("game")
    }

    fn write(&self, side: &str, name: &str, text: &str) {
        let path = self.game(side).join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn map(spawn: u32) -> String {
    format!("isotope-map 1\nspawn at {spawn} 2 0\nbox min -9 -9 -1 max 9 9 0 texture tiles")
}

fn assemble(online: &Online) -> Result<Registry, Box<dyn Error>> {
    let mut registry = modules::assemble(MODULES)?;
    registry
        .provide(OnlineNetwork(Box::new(online.clone())))
        .unwrap();
    registry
        .provide(SecureConnections(Box::new(Plain)))
        .unwrap();
    Ok(registry)
}

fn options(user: &Path, game: &Path) -> Result<Options, Box<dyn Error>> {
    let project = project::open(game, &modules::names(MODULES))?;
    Ok(Options {
        settings: Settings::open(Some(user), Some(&project))?,
        user_folder: Some(user.into()),
        maps: Maps {
            project: Some(project),
        },
        ..Options::default()
    })
}

struct Played {
    temp: Temp,
    online: Online,
    gate: Gate,
    server: Option<Hosting>,
    shell: Shell,
    screen: Screen,
    now: Duration,
}

impl Played {
    fn new(name: &str) -> Self {
        let temp = Temp::new(name);
        let online = Online::default();
        let gate = gate(&online);
        let server = serve(&temp, &gate, START);
        let (user, game) = (temp.0.join("user"), temp.game("player"));
        let options = Options {
            connect: Some(server.address.to_string()),
            visits: Some(Visits {
                downloads: Downloads::new(temp.0.join("downloads")),
                assemble: Box::new({
                    let online = online.clone();
                    move || assemble(&online)
                }),
                modules: modules::names(MODULES),
                home: Box::new({
                    let (user, game) = (user.clone(), game.clone());
                    move || options(&user, &game)
                }),
                has_menu: true,
                renderer: None,
            }),
            ..options(&user, &game).unwrap()
        };
        let mut shell = Shell::new(&mut assemble(&online).unwrap(), options, |_| {}).unwrap();
        let mut screen = Screen::default();
        shell.start(&mut screen).unwrap();
        Self {
            temp,
            online,
            gate,
            server: Some(server),
            shell,
            screen,
            now: Duration::ZERO,
        }
    }

    /// As a server does it, before it goes on with the same connections.
    fn change_map(&mut self, map: &str) {
        self.gate.0.borrow_mut().is_open = false;
        self.server = None;
        let mut door = self.gate.0.borrow_mut();
        door.is_open = true;
        let (player, session) = door.player.unwrap();
        let reason = Farewell::NextMap;
        let bye = ToClient::Bye { session, reason }.encode();
        door.endpoint.send(player, &bye).unwrap();
        drop(door);
        self.server = Some(serve(&self.temp, &self.gate, map));
    }

    fn frame(&mut self) {
        self.now += FRAME;
        if let Some(server) = &mut self.server {
            server.server.update(self.now);
        }
        let flow = self.shell.frame(&mut self.screen, self.now).unwrap();
        assert_eq!(flow, Flow::Continue);
    }

    fn until(&mut self, is_so: impl Fn(&Shell) -> bool) {
        let deadline = Instant::now() + DEADLINE;
        while !is_so(&self.shell) {
            assert!(Instant::now() < deadline, "{:?}", self.shell.take_told());
            self.frame();
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Goes on until the player sees this map.
    fn until_in(&mut self, map: &str, spawn: f32) {
        self.until(|shell| {
            assert_eq!(shell.question(), None);
            let client = shell.client();
            let session = client.session();
            let player = session.and_then(|session| session.player());
            session.and_then(|session| session.map_name()) == Some(map)
                && player.is_some_and(|player| player.position.x == spawn)
                && client.placement().is_some()
        });
    }

    fn until_asked(&mut self) -> String {
        self.until(|shell| shell.question().is_some());
        self.frame();
        self.shell.question().unwrap()
    }

    fn event(&mut self, event: Event) {
        let flow = self.shell.event(&mut self.screen, event).unwrap();
        assert_eq!(flow, Flow::Continue);
    }

    fn press(&mut self, key: Key) {
        self.event(Event::Key { key, pressed: true });
        self.frame();
    }

    fn type_in(&mut self, text: &str) {
        text.chars().for_each(|c| self.event(Event::Typed(c)));
    }

    fn picture(&mut self) -> Vec<u8> {
        // What an event changed shows in the picture after the next.
        self.frame();
        self.frame();
        self.shell.client_mut().capture().unwrap().unwrap().rgba
    }

    fn heard(&self) -> Vec<String> {
        self.gate.0.borrow().heard.clone()
    }
}

fn gate(online: &Online) -> Gate {
    Gate(Rc::new(RefCell::new(Door {
        endpoint: online.network.endpoint(),
        password: PASSWORD,
        refusal: None,
        heard: Vec::new(),
        player: None,
        is_open: true,
    })))
}

fn serve(temp: &Temp, gate: &Gate, map: &str) -> Hosting {
    let folder = temp.game("server");
    let project = project::open(&folder, &modules::names(MODULES)).unwrap();
    let maps = Maps {
        project: Some(project),
    };
    let game = Hosted {
        map: Some(map),
        place: None,
        max_players: 2,
    };
    let mut registry = modules::assemble(MODULES).unwrap();
    let mut hosting = host(&mut registry, gate, &maps, game).unwrap();
    let built = packages::build_download(&folder, &["luau"]).unwrap();
    let offer = Offer {
        sha256: built.sha256,
        size: built.bytes.len() as u64,
        name: "Game".into(),
        version: "1".into(),
        author: "server".into(),
        license: "MIT".into(),
    };
    let bytes = built.bytes.into();
    hosting.server.offer(Download { offer, bytes }, 1_000_000);
    hosting
}

#[test]
fn the_player_is_asked_for_the_password_until_it_is_right() {
    let mut game = Played::new("password");
    let question = game.until_asked();
    assert!(question.contains("127.0.0.1"), "{question}");
    assert!(!question.contains("wrong"), "{question}");

    // Nobody who looks at the screen can read it.
    let empty = game.picture();
    game.type_in("ab");
    let two = game.picture();
    game.type_in("\u{8}\u{8}cd");
    assert!(two != empty && two == game.picture());
    assert!(!game.shell.question().unwrap().contains("cd"));
    game.press(Key::Enter);
    let question = game.until_asked();
    assert!(question.contains("wrong"), "{question}");

    game.press(Key::Enter);
    assert!(game.shell.question().is_some(), "nothing was typed");
    game.type_in("openx\u{8}");
    game.screen.clipboard = " sesame\n";
    game.event(Event::Shortcut('V'));
    game.press(Key::Enter);
    game.until_in(START, 1.0);
    assert_eq!(game.heard(), ["", "cd", PASSWORD]);
    assert_eq!(game.online.opened.get(), 1, "the same connection");
}

#[test]
fn a_password_has_an_end() {
    let mut game = Played::new("long");
    game.until_asked();
    game.screen.clipboard = "äöüäöüäöüäöüäöüäöüäöüäöüäöüäöüäöüäöüäöüäöüäöü";
    game.event(Event::Shortcut('V'));
    game.type_in("x");
    game.press(Key::Enter);
    game.until_asked();
    let heard = game.heard();
    assert_eq!(heard[1].len(), MAX_PASSWORD, "{heard:?}");
}

#[test]
fn a_slow_answer_gets_a_new_connection() {
    let mut game = Played::new("slow");
    game.until_asked();
    game.type_in(PASSWORD);
    // The server has forgotten the old one by now.
    game.now += Duration::from_secs(25);
    game.press(Key::Enter);
    game.until_in(START, 1.0);
    assert_eq!(game.online.opened.get(), 2);
}

#[test]
fn escape_leads_back_from_the_question() {
    let mut game = Played::new("escape");
    game.until_asked();
    game.type_in("secret");
    game.press(Key::Escape);
    assert_eq!(game.shell.question(), None);
    let client = game.shell.client();
    assert!(client.has_menu() && client.session().is_none());
    assert_eq!(game.heard(), [""]);
}

#[test]
fn too_many_wrong_passwords_end_the_game() {
    let mut game = Played::new("wait");
    game.gate.0.borrow_mut().refusal = Some(Refusal::Wait);
    game.until(|shell| shell.client().has_menu());
    let told = game.shell.take_told().unwrap();
    assert!(told.contains("too many wrong passwords"), "{told}");
}

#[test]
fn a_player_follows_the_server_to_its_next_map() {
    let mut game = Played::new("follow");
    game.temp.write("player", NEXT, &map(5));
    game.until_asked();
    game.type_in(PASSWORD);
    game.press(Key::Enter);
    game.until_in(START, 1.0);
    game.event(Event::MouseButton {
        button: MouseButton::Left,
        pressed: true,
    });
    for (map, spawn) in [(NEXT, 5.0), (START, 1.0)] {
        game.change_map(map);
        game.until_in(map, spawn);
        assert!(game.screen.is_captured, "they go on without a click");
    }
    assert_eq!(game.heard(), ["", PASSWORD]);
    assert_eq!(game.online.opened.get(), 1);

    // Another password came with the next map.
    game.gate.0.borrow_mut().password = "another";
    game.change_map(NEXT);
    let question = game.until_asked();
    assert!(question.contains("wrong"), "{question}");
    game.type_in("another");
    game.press(Key::Enter);
    game.until_in(NEXT, 5.0);

    // No other server hears it.
    let other = gate(&game.online);
    let mut hosting = serve(&game.temp, &other, START);
    let address = Transport::address(&other).unwrap();
    let client = game.shell.client_mut();
    client.ask(format!("join {address}").parse().unwrap());
    for _ in 0..30 {
        hosting.server.update(game.now);
        game.frame();
    }
    assert_eq!(other.0.borrow().heard, [""]);
}

#[test]
fn the_game_ends_if_the_server_does_not_come_back() {
    let mut game = Played::new("gone");
    game.gate.0.borrow_mut().password = "";
    game.until_in(START, 1.0);
    game.change_map(NEXT);
    game.server = None;
    game.until(|shell| shell.client().has_menu());
    let told = game.shell.take_told().unwrap();
    assert!(told.contains("does not answer"), "{told}");
}

#[test]
fn whoever_lacks_the_next_map_downloads_it_and_follows_further() {
    let mut game = Played::new("download");
    game.until_asked();
    game.type_in(PASSWORD);
    game.press(Key::Enter);
    game.until_in(START, 1.0);
    game.change_map(NEXT);
    let question = game.until_asked();
    assert!(question.contains("Download"), "{question}");
    for _ in 0..40 {
        game.frame();
    }
    game.press(Key::Enter);
    game.until_in(NEXT, 5.0);
    for (map, spawn) in [(START, 1.0), (NEXT, 5.0)] {
        let opened = game.online.opened.get();
        game.change_map(map);
        game.until_in(map, spawn);
        assert_eq!(game.online.opened.get(), opened);
    }
    assert_eq!(game.heard(), ["", PASSWORD], "they said it once");
}
