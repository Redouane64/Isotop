// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Starts the real server program and joins it over UDP.

mod running;

use game_client::session::{Session, SessionError};
use game_shared::about::About;
use game_shared::protocol::{Given, MAX_COMMANDS, Moment, ToClient, ToServer};
use net_api::MAX_PACKET;
use net_api::ask::{question, read_answer};
use net_noise::ServerKey;
use physics_api::Command as Input;
use running::{Running, command, connect, connect_to, start};
use std::io::{BufRead, BufReader};
use std::net::{SocketAddr, UdpSocket};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

const SERVER: &str = env!("CARGO_BIN_EXE_isotope-server");
/// The key is where the test finds it.
const KEY_HERE: &[&str] = &["--key-folder", "."];

/// A player on the built-in map.
fn session(folder: &Path, address: SocketAddr) -> Session {
    let load_map = |name: &str| {
        let file = content::map(name).unwrap();
        Ok(((map_text::FORMAT.parse)(file)?, game_shared::checksum(file)))
    };
    Session::new(
        connect(folder, address),
        address,
        physics_classic::BACKEND,
        Box::new(load_map),
    )
    .unwrap()
}

#[test]
fn two_players_meet_on_the_dedicated_server() {
    let folder = std::env::temp_dir().join(format!("isotope-server-{}", std::process::id()));
    let (server, address) = start(SERVER.as_ref(), &folder, KEY_HERE);

    let (mut a, mut b) = (session(&folder, address), session(&folder, address));
    let start = Instant::now();
    let walk = Input {
        forward: 127,
        yaw: 0.3,
        ..Input::default()
    };
    let mut met = false;
    while !met && start.elapsed() < Duration::from_secs(20) {
        let now = start.elapsed();
        a.update(now, walk).unwrap();
        b.update(now, Input::default()).unwrap();
        let first = a.player().map(|p| p.position);
        met = first.is_some_and(|first| {
            let seen = b.figures(now);
            first.x > -4.0 && seen.iter().any(|f| f.position.x > -4.0)
        });
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(server);
    std::fs::remove_dir_all(folder).unwrap();
    assert!(met, "the second player never saw the first one walk");
}

#[cfg(unix)]
#[test]
fn a_server_that_is_stopped_tells_its_players() {
    /// Far more than it takes, for slow computers.
    const DEADLINE: Duration = Duration::from_secs(60);
    for signal in ["INT", "TERM"] {
        let name = format!("isotope-stopped-{signal}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let (mut server, address) = start(SERVER.as_ref(), &folder, KEY_HERE);
        let mut session = session(&folder, address);
        let start = Instant::now();
        let mut is_sent = false;
        let error = loop {
            if let Err(error) = session.update(start.elapsed(), Input::default()) {
                break error;
            }
            if session.player().is_some() && !is_sent {
                let kill = format!("kill -{signal} {}", server.0.id());
                let kill = Command::new("sh").args(["-c", &kill]).status().unwrap();
                assert!(kill.success());
                is_sent = true;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        // Without a word from the server, the connection would be lost.
        assert!(is_sent, "{error}");
        assert!(matches!(error, SessionError::Stopped), "{signal}: {error}");
        let status = loop {
            if let Some(status) = server.0.try_wait().unwrap() {
                break status;
            }
            assert!(start.elapsed() < DEADLINE, "{signal}: it still runs");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(status.success(), "{signal}: {status}");
        std::fs::remove_dir_all(folder).unwrap();
    }
}

#[test]
fn players_can_cheat_only_if_whoever_starts_the_server_says_so() {
    for (name, arguments) in [
        ("fair", KEY_HERE),
        ("cheats", &["--cheats", "--key-folder", "."]),
    ] {
        let folder = std::env::temp_dir().join(format!("isotope-{name}-{}", std::process::id()));
        let (server, address) = start(SERVER.as_ref(), &folder, arguments);
        let mut session = session(&folder, address);
        let start = Instant::now();
        while session.player().is_none() {
            assert!(start.elapsed() < Duration::from_secs(60), "nobody joined");
            session.update(start.elapsed(), Input::default()).unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(server);
        std::fs::remove_dir_all(folder).unwrap();
        assert_eq!(session.allows_cheats(), name == "cheats");
    }
}

#[test]
fn whoever_looks_for_servers_finds_those_that_want_it() {
    for visible in [true, false] {
        let name = format!("isotope-visible-{visible}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        let settings = format!("name = 'Friday'\nvisible = {visible}");
        std::fs::write(folder.join("server.toml"), settings).unwrap();
        let arguments = ["--settings", "server.toml", "--key-folder", "."];
        let (server, address) = start(SERVER.as_ref(), &folder, &arguments);
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let timeout = Duration::from_millis(100);
        socket.set_read_timeout(Some(timeout)).unwrap();
        let mut buffer = [0; MAX_PACKET];
        // The first questions can come before the server tells anything.
        let size = (0..if visible { 100 } else { 5 }).find_map(|_| {
            socket.send_to(&question(7), address).unwrap();
            socket.recv(&mut buffer).ok()
        });
        drop(server);
        std::fs::remove_dir_all(folder).unwrap();
        let about = size.map(|size| {
            let (_, about) = read_answer(&buffer[..size]).unwrap();
            About::decode(about).unwrap()
        });
        assert_eq!(about.is_some(), visible);
        if let Some(about) = about {
            assert_eq!((&*about.game, &*about.name), ("Isotope", "Friday"));
            assert_eq!((about.players, about.places), (0, 16));
        }
    }
}

/// The current folder can be a project from a stranger, who has a copy of the key in it.
#[test]
fn a_key_in_the_current_folder_is_not_used() {
    let folder = std::env::temp_dir().join(format!("isotope-key-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let planted = ServerKey::load(&folder).unwrap().fingerprint();
    let (server, address) = start(SERVER.as_ref(), &folder, &[]);
    let user_folder = folder.join(match () {
        _ if cfg!(target_os = "macos") => "settings/Library/Application Support/Isotope",
        _ if cfg!(windows) => "settings/Isotope",
        _ => "settings/isotope",
    });
    assert!(user_folder.join("server.key").exists());
    assert_ne!(
        ServerKey::load(&user_folder).unwrap().fingerprint(),
        planted
    );
    let mut session = session(&user_folder, address);
    let start = Instant::now();
    while session.player().is_none() {
        assert!(start.elapsed() < Duration::from_secs(60), "nobody joined");
        session.update(start.elapsed(), Input::default()).unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(server);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_player_does_not_join_a_server_with_another_key() {
    let folder = std::env::temp_dir().join(format!("isotope-false-{}", std::process::id()));
    let (server, address) = start(SERVER.as_ref(), &folder, KEY_HERE);
    let mut session = Session::new(
        connect_to(&ServerKey::random().unwrap(), address),
        address,
        physics_classic::BACKEND,
        Box::new(|_| panic!("it must not get this far")),
    )
    .unwrap();
    let start = Instant::now();
    let error = loop {
        if let Err(error) = session.update(start.elapsed(), Input::default()) {
            break error;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    drop(server);
    std::fs::remove_dir_all(folder).unwrap();
    assert!(matches!(error, SessionError::Untrusted(_)), "{error}");
}

/// `abuse.rs` in `game_server` checks more, and with a strict clock, but without
/// real sockets. How fast this one goes depends on the computer, so it ends when
/// enough has happened, and only fails if that takes much too long.
#[test]
fn a_flood_over_udp_does_not_interrupt_a_player() {
    const PER_SECOND: u32 = 100_000;
    /// Four seconds' worth.
    const JUNK: u32 = 4 * PER_SECOND;
    /// What the server sends in four seconds.
    const SNAPSHOTS: u32 = 120;
    /// Slower than this is not a flood: the system could keep it all for a tick.
    const DEADLINE: Duration = Duration::from_secs(20);
    let folder = std::env::temp_dir().join(format!("isotope-flood-{}", std::process::id()));
    let (server, address) = start(SERVER.as_ref(), &folder, KEY_HERE);
    let over = Arc::new(AtomicBool::new(false));
    let stop = over.clone();
    let flood = move || {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let start = Instant::now();
        let mut sent = 0u32;
        while start.elapsed() < DEADLINE && !(sent >= JUNK && stop.load(Relaxed)) {
            while f64::from(sent) < start.elapsed().as_secs_f64() * f64::from(PER_SECOND) {
                // Only packets that did not fit in the system's queue fail.
                let _ = socket.send_to(&[sent as u8; 64], address);
                sent += 1;
            }
            std::thread::sleep(Duration::from_micros(200));
        }
        sent
    };
    let flood = std::thread::spawn(flood);

    let mut player = connect(&folder, address);
    let (mut token, mut session, mut last) = (None, None, 0);
    let (mut snapshots, mut on_time) = (0, 0);
    while !flood.is_finished() {
        let mut buffer = [0; MAX_PACKET];
        while let Some((size, _)) = player.receive(&mut buffer).unwrap() {
            if size == 0 {
                continue; // A part of the handshake.
            }
            match ToClient::decode(&buffer[..size]).unwrap() {
                ToClient::Challenge { token: t, .. } => token = Some(t),
                ToClient::Welcome { session: s, .. } => session = Some(s),
                ToClient::Snapshot { snapshot, .. } => {
                    snapshots += 1;
                    // The commands arrive too, less than half a second late.
                    on_time += u32::from(snapshot.command > 0 && last - snapshot.command < 30);
                }
                ToClient::Rows { .. } | ToClient::Delays { .. } => {} // The list of players.
                other => panic!("{other:?}"),
            }
        }
        over.store(on_time >= SNAPSHOTS, Relaxed);
        let message = match (session, token) {
            (Some(session), _) => {
                last += 1;
                let commands = vec![
                    Given {
                        command: Input::default(),
                        view: Moment::default(),
                        actions: 0,
                    };
                    MAX_COMMANDS.min(last as usize)
                ];
                ToServer::Input {
                    session,
                    seen: 0,
                    last,
                    commands,
                }
            }
            (None, Some(token)) => ToServer::Join {
                nonce: 1,
                token,
                password: String::new(),
                name: None,
                previous: None,
            },
            (None, None) => ToServer::Hello { nonce: 1 },
        };
        player.send(address, &message.encode()).unwrap();
        std::thread::sleep(Duration::from_millis(17));
    }
    let sent = flood.join().unwrap();
    drop(server);
    std::fs::remove_dir_all(folder).unwrap();
    println!("{sent} junk packets, {on_time} of {snapshots} snapshots on time");
    assert!(sent >= JUNK, "too slow to test this: {sent}");
    assert!(on_time >= SNAPSHOTS, "{on_time} of {snapshots}");
}

/// The player's own files have the actions in another order.
#[test]
fn the_items_of_a_project_do_what_their_scripts_say() {
    let parent = std::env::temp_dir().join(format!("isotope-items-{}", std::process::id()));
    let write = |file: &str, text: &str| {
        let file = parent.join("game").join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    write(
        "isotope.toml",
        "format = 1\nname = 'Items'\nversion = '1.0.0'\nauthor = 'a'\nlicense = 'a'\n\
        start_map = 'maps/start.map'\n[play]\ncontrols = 'usual'\n",
    );
    write("controls/usual.toml", "[bark]\n[cast]\n");
    write(
        "maps/start.map",
        "isotope-map 1\nspawn at 0 0 0\nentity host\n\
        box min -9 -9 -1 max 9 9 0 texture a",
    );
    write(
        "item-scripts/wand.luau",
        "state('charges', 3)
        function step()
            if pressed('cast') then
                set('charges', get('charges') - 1)
                tell('cast', get('charges'))
            end
        end",
    );
    write(
        "scripts/host.luau",
        "entity_type('host', '')
        function tick(self)
            for _, player in players() do
                if player_holds(player) == nil then
                    player_hold(player, 'wand')
                    show_text('top', 'ready', player)
                end
            end
        end
        function told(self, message, player, charges)
            show_text('top', `{message} {charges}`, player)
        end",
    );
    let (server, address) = start(
        SERVER.as_ref(),
        &parent,
        &["--project", "game", "--key-folder", "."],
    );

    write("controls/usual.toml", "[cast]\n[bark]\n");
    let names = modules::names(isotope_editor::MODULES);
    let project = project::open(&parent.join("game"), &names).unwrap();
    let maps = content::Maps {
        project: Some(project),
    };
    let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
    let (scripts, mistakes) = maps.item_scripts(registry.slot(), &[]);
    assert!(mistakes.is_empty(), "{mistakes:?}");
    let assets = maps.assets(registry.take().unwrap_or_default());
    let load_map = move |name: &str| {
        let loaded = maps.load(map_text::FORMAT, physics_classic::BACKEND, &assets, name)?;
        Ok((loaded.map, loaded.checksum))
    };
    let mut player = Session::new(
        connect(&parent, address),
        address,
        physics_classic::BACKEND,
        Box::new(load_map),
    )
    .unwrap();
    player.set_item_scripts(scripts);
    let start = Instant::now();
    let mut hold_until = |held: &[&str], expected: &str| {
        loop {
            player.hold(held);
            player.update(start.elapsed(), Input::default()).unwrap();
            let text = player.texts().first().map(|(_, text)| text.as_str());
            if text == Some(expected) {
                break;
            }
            let is_late = start.elapsed() > Duration::from_secs(30);
            assert!(!is_late, "{text:?} instead of {expected:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
        // Long enough to let go.
        for _ in 0..40 {
            player.hold(&["bark"]);
            player.update(start.elapsed(), Input::default()).unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    hold_until(&["bark"], "ready");
    hold_until(&["cast"], "cast 2");
    hold_until(&["cast"], "cast 1");
    drop(server);
    std::fs::remove_dir_all(parent).unwrap();
}

/// A changed client could show others through walls, so it isn't told about them. Glass
/// hides nobody.
#[test]
fn players_behind_walls_are_kept_secret_but_not_behind_glass() {
    let parent = std::env::temp_dir().join(format!("isotope-walls-{}", std::process::id()));
    let write = |file: &str, text: &str| {
        let file = parent.join("game").join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    write(
        "isotope.toml",
        "format = 1\nname = 'Walls'\nversion = '1.0.0'\nauthor = 'a'\nlicense = 'a'\n\
        start_map = 'maps/start.map'\ncameras = ['first_person', 'follow']\n",
    );
    // Two closed rooms, with a wall between them.
    let map = "isotope-map 1
        spawn at 4 4 0
        spawn at 16 4 0
        box min -1 -1 -1 max 21 9 0 texture a
        box min -1 -1 4 max 21 9 5 texture a
        box min -1 -1 0 max 0 9 4 texture a
        box min 20 -1 0 max 21 9 4 texture a
        box min 0 -1 0 max 20 0 4 texture a
        box min 0 8 0 max 20 9 4 texture a
        box min 9.5 0 0 max 10.5 8 4 texture pane";
    write("maps/start.map", map);
    // The last one is a mistake.
    for (transparency, is_seen) in [("none", false), ("blended", true), ("glass", true)] {
        let material = format!("texture = 'a'\ntransparency = '{transparency}'\n");
        write("materials/pane.toml", &material);
        let arguments = ["--project", "game", "--key-folder", "."];
        let (server, address) = start(SERVER.as_ref(), &parent, &arguments);
        let [mut a, mut b] = [(); 2].map(|_| {
            let load_map = |_: &str| {
                let checksum = game_shared::checksum(map.as_bytes());
                Ok(((map_text::FORMAT.parse)(map.as_bytes())?, checksum))
            };
            let transport = connect(&parent, address);
            Session::new(
                transport,
                address,
                physics_classic::BACKEND,
                Box::new(load_map),
            )
            .unwrap()
        });
        let begin = Instant::now();
        let (mut met, mut saw) = (0, false);
        // A second after each knows that the other is there.
        while met < 200 {
            let now = begin.elapsed();
            assert!(now < Duration::from_secs(60), "they never met");
            for player in [&mut a, &mut b] {
                player.update(now, Input::default()).unwrap();
                saw |= !player.figures(now).is_empty();
            }
            met += u32::from(!a.is_alone() && !b.is_alone());
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(server);
        assert_eq!(saw, is_seen, "{transparency}");
    }
    std::fs::remove_dir_all(parent).unwrap();
}

#[test]
fn a_mistake_in_a_project_is_explained() {
    let parent = std::env::temp_dir().join(format!("isotope-wrong-{}", std::process::id()));
    std::fs::create_dir_all(&parent).unwrap();
    let new = project::NewProject {
        folder: project::FolderName::new("game").unwrap(),
        name: project::Line::new("Game").unwrap(),
        author: project::Line::new("Ada").unwrap(),
        license: project::Line::new("MIT").unwrap(),
    };
    project::create(&parent, &new).unwrap();
    for (map, message) in [
        ("isotope-map 1\n\nbax", "unknown statement \"bax\""),
        (
            "isotope-map 1\nbox min -1 -1 -1 max 1 1 0 texture a\nspawn at 0 0 -0.1",
            "a player who appears at this spawn is stuck in a shape",
        ),
    ] {
        std::fs::write(parent.join("game/maps/start.map"), map).unwrap();
        let output = command(SERVER.as_ref(), &parent)
            .args(["--project", "game", "--listen", "127.0.0.1:0"])
            .output()
            .unwrap();
        assert!(!output.status.success());
        let errors = String::from_utf8_lossy(&output.stderr);
        let expected = format!("maps/start.map, line 3: {message}");
        assert!(errors.lines().any(|line| line == expected), "{errors}");
    }
    // The folder can come from a stranger, so the log is elsewhere.
    assert!(parent.join("settings").exists() && !parent.join("logs").exists());
    std::fs::remove_dir_all(parent).unwrap();
}

/// What the server says before it stops, after its log.
fn refusal(folder: &str, arguments: &[&str]) -> Vec<String> {
    let folder = std::env::temp_dir().join(format!("isotope-{folder}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let output = running::command(SERVER.as_ref(), &folder)
        .args(arguments)
        .output()
        .unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    assert!(!output.status.success());
    let errors = String::from_utf8(output.stderr).unwrap();
    let is_log = |line: &&str| line.contains(" INFO ") || line.contains(" ERROR ");
    let said = errors.lines().filter(|line| !is_log(line));
    said.map(String::from).collect()
}

#[test]
fn a_port_in_use_is_explained() {
    let other = UdpSocket::bind("127.0.0.1:0").unwrap();
    let address = other.local_addr().unwrap().to_string();
    let said = refusal("port", &["--listen", &address]);
    let expected = format!(
        "cannot listen on {address}: another program already uses this port, perhaps another \
         server. Stop it, or choose another port with --listen"
    );
    assert_eq!(said, [expected]);
}

#[cfg(unix)]
#[test]
fn a_server_without_a_place_for_its_key_says_so() {
    let folder = std::env::temp_dir().join(format!("isotope-homeless-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let output = command(SERVER.as_ref(), &folder)
        .args(["--listen", "127.0.0.1:0"])
        .env_remove("HOME")
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .unwrap();
    let has_key = folder.join("server.key").exists();
    std::fs::remove_dir_all(folder).unwrap();
    assert!(!output.status.success() && !has_key);
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(
        errors
            .lines()
            .last()
            .unwrap()
            .ends_with("Choose one with --key-folder"),
        "{errors}"
    );
}

#[test]
fn wrong_options_are_explained() {
    assert_eq!(
        refusal("listen", &["--listen", "localhost"]),
        ["--listen needs an address and a port, such as 0.0.0.0:27500, not \"localhost\""]
    );
    assert_eq!(
        refusal("players", &["--players", "many"]),
        ["--players needs a whole number, not \"many\""]
    );
}

#[test]
fn a_wrong_project_comes_with_what_to_do() {
    let project = |folder| refusal("folder", &["--project", folder, "--listen", "127.0.0.1:0"]);
    assert_eq!(
        project("gone"),
        [
            "isotope.toml: the project folder does not exist",
            "fix: correct the name of the folder, or make a project with create-project"
        ]
    );
    assert_eq!(
        project("."),
        [
            "isotope.toml: does not exist",
            "fix: name the folder with this file, or make a project with create-project"
        ]
    );
}

#[test]
fn the_licenses_of_what_the_program_contains_are_shown() {
    let output = Command::new(env!("CARGO_BIN_EXE_isotope-server"))
        .arg("--licenses")
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    for part in ["curve25519-dalek", "Lua.org, PUC-Rio"] {
        assert!(text.contains(part), "{part}");
    }
}

#[test]
fn a_file_says_which_maps_and_rules_a_server_has() {
    let folder = std::env::temp_dir().join(format!("isotope-file-{}", std::process::id()));
    for name in ["game/maps", "game/scripts"] {
        std::fs::create_dir_all(folder.join(name)).unwrap();
    }
    let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
    write(
        "game/isotope.toml",
        "format = 1\nname = 'a'\nversion = '1.0.0'\nauthor = 'a'\nlicense = 'a'\n\
         start_map = 'maps/a.map'\n",
    );
    let map = "isotope-map 1\nspawn at 0 0 0\nbox min -2 -2 -1 max 2 2 0 texture a\n";
    write("game/maps/a.map", map);
    write("game/maps/b.map", &format!("{map}entity round\n"));
    write(
        "game/scripts/round.luau",
        "entity_type('round', 'x')
        function started(self) log(`it takes {server_rule('minutes')} minutes`) end",
    );
    let settings = |last: &str| {
        let text = "password = 'secret'\nlisten = '127.0.0.1:0'\nproject = 'game'\n\
            key-folder = 'keys'\n";
        let text = format!("{text}maps = ['maps/b.map', '{last}']\n[rules]\nminutes = 7\n");
        write("server.toml", &text);
    };
    // Its folder is not the current one.
    let here = folder.join("elsewhere");
    std::fs::create_dir_all(&here).unwrap();
    let server = || {
        let mut server = command(SERVER.as_ref(), &here);
        server.args(["--settings", "../server.toml"]);
        server
    };

    settings("maps/missing.map");
    let output = server().output().unwrap();
    let error = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(!output.status.success());
    assert!(
        error.contains("maps/missing.map: does not exist"),
        "{error}"
    );

    settings("maps/a.map");
    let child = server().stderr(Stdio::piped()).spawn();
    let mut running = Running(child.unwrap());
    let log = BufReader::new(running.0.stderr.take().unwrap()).lines();
    let mut before = String::new();
    let is_told = log.map(Result::unwrap).any(|line| {
        before += &line;
        line.contains("it takes 7 minutes")
    });
    drop(running);
    assert!(is_told, "{before}");
    #[cfg(unix)]
    assert!(before.contains("chmod 600"), "{before}");
    assert!(!before.contains("secret"), "{before}");
    assert!(folder.join("keys/server.key").exists());
    std::fs::remove_dir_all(folder).unwrap();
}
