// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Saves the pictures in `docs/screenshots` that `isotope-editor screenshot`
//! can't take, because they need the real game: `chat.png`, `chat-menu.png`,
//! `chat-fading.png`, `console.png`,
//! `crash-question.png`, `loading.png`, `multiplayer.png`, where six players are on one
//! server, `players.png` and
//! `performance-view.png`.
//!
//!     cargo run -p isotope_game --example screenshots -- \
//!         examples/showcase examples/test-level examples/menus FOLDER

use assets::Assets;
use content::Maps;
use game_client::scene::{Scene, camera};
use game_client::session::{Contact, Session};
use game_client::{Client, Config, Connection, LoadMap};
use game_shared::TICKS_PER_SECOND;
use glam::{Vec2, vec2, vec3};
use isotope_game::{MODULES, Options, Shell, UntoldCrash, load_map, local_server};
use net_api::OnlineNetwork;
use net_memory::Network;
use physics_api::Command;
use platform_api::{App, Event, Key, Window};
use render_api::{Frame, Image, Overlay, Renderers, Target};
use std::error::Error;
use std::fs::File;
use std::net::SocketAddr;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;
use world::{Channel, PlayerName, TalkText};

/// What the other players do before the picture: seconds they walk, and in which
/// direction, in degrees.
const OTHERS: [(f32, f32); 5] = [
    (0.3, -40.0),
    (0.25, 160.0),
    (0.0, 185.0),
    (0.45, 10.0),
    (0.0, 160.0),
];

/// At which tick, which of the other players, in which channel, and what.
type Says = (u32, usize, &'static str, &'static str);

const SAYS: [Says; 4] = [
    (60, 0, "", "Who takes the gate?"),
    (80, 1, "", "We do. Hold the yard!"),
    (100, 1, "team", "I am on the walkway"),
    (120, 2, "team", "Cover me"),
];

/// Remembers its title.
struct NoWindow {
    title: String,
    scale: f32,
}

impl Default for NoWindow {
    fn default() -> Self {
        Self {
            title: String::new(),
            scale: 2.0,
        }
    }
}

impl Window for NoWindow {
    fn target(&self) -> Target {
        Target::Offscreen {
            width: 1280,
            height: 720,
        }
    }
    fn scale(&self) -> f32 {
        self.scale
    }
    fn set_title(&mut self, title: &str) {
        self.title = title.into();
    }
    fn capture_mouse(&mut self, _: bool) {}
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(1);
    let mut folder = || arguments.next().ok_or("name three projects and a folder");
    let (showcase, test_level, menus) = (folder()?, folder()?, folder()?);
    let folder = folder()?;
    let folder = Path::new(&folder);
    players(&test_level, folder)?;
    performance_view(&test_level, folder)?;
    chat(&test_level, folder)?;
    chat_menu(&menus, folder)?;
    network_view(&test_level, folder)?;
    console(&test_level, folder)?;
    crash_question(&test_level, folder)?;

    let project = project::open(showcase.as_ref(), &modules::names(MODULES))?;

    let mut registry = modules::assemble(MODULES)?;
    let (format, physics) = (registry.take()?, registry.take()?);
    let renderers: Renderers = registry.take()?;
    let network = Network::default();
    // Without a cache, so that there is something to wait for.
    let assets = Assets::new(
        vec![Box::new(project.files().clone())],
        registry.take()?,
        None,
    );
    let maps = Rc::new(Maps {
        project: Some(project),
    });
    let shared = assets.share();
    let load = || -> LoadMap { load_map(format, physics, maps.clone(), shared.share()) };
    let (name, types) = (maps.start(), registry.take()?);
    let map = load()(name)?;
    let players = OTHERS.len() + 1;
    let (mut server, address) = local_server(&network, physics, types, name, map, players)?;
    let mut client = Client::new(Config {
        views: Default::default(),
        title: "Isotope".into(),
        physics,
        load_map: load(),
        assets,
        open_renderer: Box::new(move |target| renderers.open(None, target)),
        audio: Box::new(audio_silent::Silent::default()),
        music: Default::default(),
        settings: Default::default(),
        load_view_scripts: Box::new(|_| Default::default()),
        load_controls: Box::new(|_| Default::default()),
        load_menus: Box::new(Default::default),
        load_texts: Box::new(Default::default),
        start_menu: None,
        load_play: Box::new(|_| Default::default()),
        save_report: None,
        console: None,
        list_maps: Box::new(Vec::new),
        cameras: Default::default(),
    })?;
    client.join(Connection {
        password: String::new(),
        contact: Contact::new(Box::new(network.endpoint()), address),
        companion: None,
        item_scripts: Default::default(),
    })?;
    let mut others = Vec::new();
    let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
    let mut now = Duration::ZERO;
    let mut window = NoWindow::default();
    client.start(&mut window)?;

    let mut is_loading_saved = false;
    let mut played = 0.0;
    while played < 2.0 {
        // Loading takes no time in the game, so that the pictures are the same
        // on every computer.
        if !client.is_loading() {
            now += tick;
            server.update(now);
        }
        client.frame(&mut window, now)?;
        // The others join one after the other, for the order of the spawns.
        if !client.is_loading()
            && client.session().unwrap().player().is_some()
            && others.len() < OTHERS.len()
        {
            let transport = Box::new(network.endpoint());
            let mut other = Session::new(transport, address, physics, load())?;
            while other.player().is_none() {
                now += tick;
                server.update(now);
                other.update(now, Command::default())?;
            }
            others.push(other);
        }
        for (other, (seconds, facing)) in others.iter_mut().zip(OTHERS) {
            let command = Command {
                forward: if played < seconds { 127 } else { 0 },
                yaw: facing.to_radians(),
                ..Default::default()
            };
            other.update(now, command)?;
        }
        if client.is_loading() {
            let percent = window.title.strip_prefix("Isotope - loading ");
            let percent = percent.and_then(|text| text.strip_suffix('%')?.parse().ok());
            if !is_loading_saved && percent.is_some_and(|percent: u32| percent >= 50) {
                save(&folder.join("loading.png"), &capture(&mut client)?)?;
                is_loading_saved = true;
            }
        } else if others.len() == OTHERS.len() {
            played += tick.as_secs_f32();
        }
    }
    save(&folder.join("multiplayer.png"), &capture(&mut client)?)?;
    let missed = "the map was ready before a picture of loading it could be taken";
    is_loading_saved.then_some(()).ok_or(missed.into())
}

/// What the players of `players.png` do. Each walks from place to place.
struct Actor {
    /// Which spawn it starts at.
    spawn: usize,
    way: &'static [Vec2],
    /// In the end, for this many seconds.
    last: (f32, Command),
}

const NOTHING: Command = Command {
    forward: 0,
    side: 0,
    yaw: 0.0,
    pitch: 0.0,
    jump: false,
    duck: false,
    use_key: false,
};

const ACTORS: [Actor; 3] = [
    // Climbs the ladder to the walkway.
    Actor {
        spawn: 1,
        way: &[vec2(11.5, 6.6), vec2(11.5, 5.1), vec2(13.0, 5.0)],
        last: (
            0.45,
            Command {
                forward: 127,
                yaw: 1.57,
                pitch: 0.4,
                ..NOTHING
            },
        ),
    },
    // Jumps.
    Actor {
        spawn: 2,
        way: &[
            vec2(0.0, -10.4),
            vec2(0.0, -4.2),
            vec2(3.9, -0.6),
            vec2(8.0, 0.8),
            vec2(11.0, 1.1),
        ],
        last: (
            0.3,
            Command {
                yaw: 3.6,
                jump: true,
                ..NOTHING
            },
        ),
    },
    // Runs out of the store.
    Actor {
        spawn: 5,
        way: &[vec2(17.5, 0.0), vec2(14.4, -0.6)],
        last: (
            0.4,
            Command {
                forward: 127,
                yaw: 3.2,
                ..NOTHING
            },
        ),
    },
];

/// Players in the test level, as another one sees them.
fn players(project: &str, folder: &Path) -> Result<(), Box<dyn Error>> {
    let project = project::open(project.as_ref(), &modules::names(MODULES))?;
    let mut registry = modules::assemble(MODULES)?;
    let (format, physics) = (registry.take()?, registry.take()?);
    let network = Network::default();
    let maps = Rc::new(Maps {
        project: Some(project),
    });
    let assets = maps.assets(registry.take()?);
    let name = maps.start();
    let load = || load_map(format, physics, maps.clone(), assets.share());
    let map = load()(name)?;
    let mut renderer = registry
        .take::<Renderers>()?
        .open(None, NoWindow::default().target())?;
    let mut scene = Scene::load(renderer.as_mut(), &map.0, &assets)?;
    let spawns = 1 + ACTORS.iter().map(|actor| actor.spawn).max().unwrap_or(0);
    let types = registry.take()?;
    let (mut server, address) = local_server(&network, physics, types, name, map, spawns)?;

    let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
    let mut now = Duration::ZERO;
    let mut sessions = Vec::new();
    for _ in 0..spawns {
        let transport = Box::new(network.endpoint());
        let mut session = Session::new(transport, address, physics, load())?;
        while session.player().is_none() {
            now += tick;
            server.update(now);
            session.update(now, NOTHING)?;
        }
        sessions.push(session);
    }
    const END: f32 = 12.0;
    let mut reached = [0; ACTORS.len()];
    for step in 0..(END * TICKS_PER_SECOND as f32) as u32 {
        let left = END - step as f32 * tick.as_secs_f32();
        now += tick;
        server.update(now);
        for (spawn, session) in sessions.iter_mut().enumerate() {
            let actor = ACTORS.iter().position(|actor| actor.spawn == spawn);
            let at = session.player().map(|player| player.position.truncate());
            let command = match actor.zip(at) {
                Some((i, at)) => {
                    let Actor { way, last, .. } = &ACTORS[i];
                    if way.get(reached[i]).is_some_and(|to| to.distance(at) < 0.25) {
                        reached[i] += 1;
                    }
                    match way.get(reached[i]) {
                        _ if left <= last.0 => last.1,
                        Some(to) => Command {
                            forward: (to.distance(at) * 40.0).clamp(15.0, 127.0) as i8,
                            yaw: (*to - at).to_angle(),
                            ..NOTHING
                        },
                        None => NOTHING,
                    }
                }
                None => NOTHING,
            };
            session.update(now, command)?;
        }
    }
    for (actor, reached) in ACTORS.iter().zip(reached) {
        if reached < actor.way.len() {
            return Err(format!("the player from spawn {} is stuck", actor.spawn).into());
        }
    }
    let movers = sessions[0].shown_movers(now);
    scene.set_time(now);
    let posed = scene.pose(&sessions[0].figures(now), None);
    renderer.render(&Frame {
        camera: camera(vec3(8.3, -0.3, 1.75), 0.55, -0.02),
        area: None,
        clear: [0.0; 3],
        sky: scene.sky,
        fog: None,
        draws: &scene.draws(None, &posed, &movers, now),
        overlay: &Overlay::default(),
        lights: &[],
    })?;
    save(&folder.join("players.png"), &renderer.capture()?)
}

/// Someone who plays alone and has pressed F3 twice.
fn performance_view(project: &str, folder: &Path) -> Result<(), Box<dyn Error>> {
    let picture = play(project, None, 200, |seen| match seen {
        30 | 31 => press(Key::Function(3)),
        _ => Vec::new(),
    })?;
    save(&folder.join("performance-view.png"), &picture)
}

/// Someone who writes to their team and looks at the scores.
fn chat(project: &str, folder: &Path) -> Result<(), Box<dyn Error>> {
    let picture = play_with_others(project, &SAYS, 260, |seen| match seen {
        180 => vec![Event::Key {
            key: Key::Tab,
            pressed: true,
        }],
        _ => Vec::new(),
    })?;
    save(&folder.join("chat.png"), &picture)
}

/// The last messages during the game, and the whole history once someone pressed T and wrote
/// an answer.
fn chat_menu(project: &str, folder: &Path) -> Result<(), Box<dyn Error>> {
    let says = [
        (
            90,
            0,
            "",
            "Hello! Has anyone found the way into the old station?",
        ),
        (
            190,
            1,
            "",
            "There is a long way around the yard, past the wagons, and a short one \
            through the tunnel. For that one of us needs a lamp.",
        ),
        (
            280,
            2,
            "",
            "مرحبا، أنا في الطريق. انتظروني عند الباب من فضلكم.",
        ),
        (350, 1, "", "We wait for you."),
    ];
    // Away from the others, who stand close to where everyone starts.
    let turn = |seen| match seen {
        10 => vec![Event::MouseMoved {
            dx: -1400.0,
            dy: -250.0,
        }],
        _ => Vec::new(),
    };
    let picture = play_with_others(project, &says, 400, turn)?;
    save(&folder.join("chat-fading.png"), &picture)?;
    let picture = play_with_others(project, &says, 480, |seen| match seen {
        400 => press(Key::Letter('T')),
        // In different frames, as people type.
        410 => "I have a lamp!".chars().map(Event::Typed).collect(),
        420 => press(Key::Enter),
        // The field is empty again once the text was sent.
        430 => "See you".chars().map(Event::Typed).collect(),
        _ => turn(seen),
    })?;
    save(&folder.join("chat-menu.png"), &picture)
}

/// Someone whose connection gets worse.
fn network_view(project: &str, folder: &Path) -> Result<(), Box<dyn Error>> {
    let enter = |line: &str| {
        let typed = line.chars().map(Event::Typed);
        typed.chain(press(Key::Enter)).collect()
    };
    let picture = play_with_others(project, &SAYS, 1500, |seen| match seen {
        30..=32 => press(Key::Function(3)),
        40 | 960 => press(Key::Backquote),
        50 => enter("simulate-network 50 0"),
        950 => enter("simulate-network 130 4"),
        _ => Vec::new(),
    })?;
    save(&folder.join("network-view.png"), &picture)
}

/// Plays on a server with three others, who write something.
fn play_with_others(
    project: &str,
    says: &[Says],
    pictures: u32,
    events: impl FnMut(u32) -> Vec<Event>,
) -> Result<Image, Box<dyn Error>> {
    let opened = project::open(project.as_ref(), &modules::names(MODULES))?;
    let mut registry = modules::assemble(MODULES)?;
    let (format, physics) = (registry.take()?, registry.take()?);
    let OnlineNetwork(network) = registry.take()?;
    let maps = Rc::new(Maps {
        project: Some(opened),
    });
    let assets = maps.assets(registry.take()?);
    let name = maps.start();
    let load = || load_map(format, physics, maps.clone(), assets.share());
    let (types, languages) = (registry.take()?, registry.take()?);
    let (types, _) = maps.with_live_scripts(types, languages, None);
    let map = load()(name)?;
    let (mut server, address) = local_server(network.as_ref(), physics, types, name, map, 4)?;
    let mut others = Vec::new();
    for name in ["Ada", "Grace", "Linus"] {
        let transport = network.open(([127, 0, 0, 1], 0).into())?;
        let mut other = Session::new(transport, address, physics, load())?;
        other.set_name(PlayerName::new(name));
        others.push(other);
    }
    let mut frame = 0;
    let mut run = || {
        frame += 1;
        let now = Duration::from_secs(1) * frame / TICKS_PER_SECOND;
        server.update(now);
        for &(at, who, channel, text) in says {
            if at == frame {
                let (channel, text) = (Channel::new(channel), TalkText::new(text));
                let (channel, text) = (channel.expect("valid"), text.expect("not empty"));
                others[who].say(channel, text);
            }
        }
        for other in &mut others {
            // Whoever can't play any more is missing in the picture.
            let _ = other.update(now, NOTHING);
        }
    };
    play_with(project, None, Some(address), pictures, &mut run, events)
}

fn console(project: &str, folder: &Path) -> Result<(), Box<dyn Error>> {
    let diagnostics = diagnostics::init(diagnostics::Config {
        program: "screenshots",
        version: env!("CARGO_PKG_VERSION"),
        user_folder: Some(std::env::temp_dir()),
        console: "warn",
    })?;
    let enter = |line: &str| {
        let typed = line.chars().map(Event::Typed);
        typed.chain(press(Key::Enter)).collect()
    };
    let picture = play(
        project,
        Some(diagnostics.messages()),
        90,
        |seen| match seen {
            30 => press(Key::Backquote),
            40 => enter("log info"),
            50 => enter("go-to 3 -4 -9"),
            60 => enter("status"),
            70 => "set vol".chars().map(Event::Typed).collect(),
            80 => press(Key::Tab),
            _ => Vec::new(),
        },
    )?;
    save(&folder.join("console.png"), &picture)
}

fn crash_question(project: &str, folder: &Path) -> Result<(), Box<dyn Error>> {
    let project = project::open(project.as_ref(), &modules::names(MODULES))?;
    let mut registry = modules::assemble(MODULES)?;
    let options = Options {
        maps: Maps {
            project: Some(project),
        },
        untold_crash: Some(UntoldCrash {
            report: "isotope-game-crash-1798780270446-17103.txt".into(),
            show_folder: Box::new(|| Ok(())),
        }),
        ..Default::default()
    };
    let mut shell = Shell::new(&mut registry, options, |_| {})?;
    let mut window = NoWindow {
        scale: 1.25,
        ..Default::default()
    };
    shell.start(&mut window)?;
    shell.frame(&mut window, Duration::ZERO)?;
    save(
        &folder.join("crash-question.png"),
        &capture(shell.client_mut())?,
    )
}

fn press(key: Key) -> Vec<Event> {
    let event = |pressed| Event::Key { key, pressed };
    vec![event(true), event(false)]
}

/// The same without a server and others.
fn play(
    project: &str,
    messages: Option<diagnostics::Messages>,
    pictures: u32,
    events: impl FnMut(u32) -> Vec<Event>,
) -> Result<Image, Box<dyn Error>> {
    play_with(project, messages, None, pictures, &mut || {}, events)
}

/// Plays until so many pictures of the map were drawn, and returns the last one. `events`
/// has what happens after each.
fn play_with(
    project: &str,
    messages: Option<diagnostics::Messages>,
    server: Option<SocketAddr>,
    pictures: u32,
    beside: &mut dyn FnMut(),
    mut events: impl FnMut(u32) -> Vec<Event>,
) -> Result<Image, Box<dyn Error>> {
    let project = project::open(project.as_ref(), &modules::names(MODULES))?;
    let mut registry = modules::assemble(MODULES)?;
    let _: Box<dyn audio_api::Audio> = registry.take()?;
    registry
        .provide::<Box<dyn audio_api::Audio>>(Box::new(audio_silent::Silent::default()))
        .map_err(|error| error.to_string())?;
    let options = Options {
        maps: Maps {
            project: Some(project),
        },
        is_trial: true,
        messages,
        local_server: server,
        ..Default::default()
    };
    let mut shell = Shell::new(&mut registry, options, |_| {})?;
    let mut window = NoWindow {
        scale: 1.25,
        ..Default::default()
    };
    shell.start(&mut window)?;
    let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
    let mut now = Duration::ZERO;
    let mut seen = 0;
    while seen < pictures {
        now += tick;
        beside();
        shell.frame(&mut window, now)?;
        // As a screen does it.
        std::thread::sleep(Duration::from_millis(4));
        if shell.client().placement().is_some() {
            seen += 1;
            for event in events(seen) {
                shell.event(&mut window, event)?;
            }
        }
    }
    capture(shell.client_mut())
}

fn capture(client: &mut Client) -> Result<Image, Box<dyn Error>> {
    Ok(client.capture().ok_or("nothing was drawn")??)
}

/// Never replaces a file.
fn save(path: &Path, image: &Image) -> Result<(), Box<dyn Error>> {
    let mut encoder = png::Encoder::new(File::create_new(path)?, image.width, image.height);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header()?;
    let rgb: Vec<u8> = (image.rgba.as_chunks::<4>().0.iter())
        .flat_map(|&[r, g, b, _]| [r, g, b])
        .collect();
    writer.write_image_data(&rgb)?;
    Ok(writer.finish()?)
}
