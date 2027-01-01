// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Runs the real server as its owner does: with a file of settings, and with commands from
//! its terminal and from elsewhere.

mod running;

use game_client::session::{Contact, Session, SessionError};
use game_shared::protocol::Refusal;
use physics_api::Command as Input;
use running::{Running, command, connect};
use std::io::{BufRead, BufReader, Write};
use std::net::SocketAddr;
use std::path::PathBuf;
#[cfg(unix)]
use std::process::Command;
use std::process::{ChildStdin, Stdio};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

const SERVER: &str = env!("CARGO_BIN_EXE_isotope-server");
/// Far more than anything takes, for slow computers.
const DEADLINE: Duration = Duration::from_secs(60);
/// For all games.
static CLOCK: LazyLock<Instant> = LazyLock::new(Instant::now);
const MAP: &str = "isotope-map 1\nspawn at 0 0 0\nbox min -2 -2 -1 max 2 2 0 texture a\n";

struct Folder(PathBuf);

impl Folder {
    /// With a game and the settings of a server for it.
    fn new(name: &str, settings: &str) -> Self {
        let name = format!("isotope-administration-{name}-{}", std::process::id());
        let folder = Self(std::env::temp_dir().join(name));
        folder.write(
            "game/isotope.toml",
            "format = 1\nname = 'a'\nversion = '1.0.0'\nauthor = 'a'\nlicense = 'a'\n\
             start_map = 'maps/a.map'\n",
        );
        folder.write("game/maps/a.map", MAP);
        folder.write("game/maps/b.map", &format!("{MAP}# Another\n"));
        folder.write("password", "open sesame");
        folder.write("wrong", "open says me");
        let usual = "listen = '127.0.0.1:0'\nproject = 'game'\nkey-folder = '.'\ndownloads = 0\n";
        folder.write("server.toml", &format!("{usual}{settings}"));
        folder
    }

    fn write(&self, file: &str, text: &str) {
        let file = self.0.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn start(&self) -> Server {
        let child = command(SERVER.as_ref(), &self.0)
            .args(["--settings", "server.toml"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        let mut program = Running(child.unwrap());
        let answers = Output::of(program.0.stdout.take().unwrap());
        let log = Output::of(program.0.stderr.take().unwrap());
        let listening = log.wait_for("listening port=");
        let (_, port) = listening.split_once("listening port=").unwrap();
        Server {
            terminal: program.0.stdin.take(),
            address: ([127, 0, 0, 1], port.trim().parse().unwrap()).into(),
            program,
            answers,
            log,
        }
    }

    /// What the server answers to a command from another program, or the problem.
    fn administer(&self, server: &Server, file: &str, words: &[&str]) -> Result<String, String> {
        let output = command(SERVER.as_ref(), &self.0)
            .args(["--administer", &self.known(server.address)])
            .args(["--password-file", file])
            .args(words)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        match output.status.success() {
            true => Ok(String::from_utf8(output.stdout).unwrap()),
            false => Err(String::from_utf8(output.stderr).unwrap()),
        }
    }

    fn known(&self, address: SocketAddr) -> String {
        let key = net_noise::ServerKey::load(&self.0).unwrap();
        format!("{address}#{}", key.fingerprint())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What a program has written so far.
#[derive(Clone, Default)]
struct Output(Arc<Mutex<String>>);

impl Output {
    fn of(pipe: impl std::io::Read + Send + 'static) -> Self {
        let output = Self::default();
        let Self(text) = output.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                *text.lock().unwrap() += &format!("{line}\n");
            }
        });
        output
    }

    fn text(&self) -> String {
        self.0.lock().unwrap().clone()
    }

    /// The first line with this in it.
    fn wait_for(&self, part: &str) -> String {
        self.wait_for_new(0, part)
    }

    /// The same, but not among the first bytes.
    fn wait_for_new(&self, old: usize, part: &str) -> String {
        let start = Instant::now();
        loop {
            let text = self.text();
            if let Some(line) = text[old..].lines().find(|line| line.contains(part)) {
                return line.into();
            }
            assert!(start.elapsed() < DEADLINE, "no {part:?} in:\n{text}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

struct Server {
    program: Running,
    terminal: Option<ChildStdin>,
    address: SocketAddr,
    answers: Output,
    log: Output,
}

impl Server {
    /// Types a line, and waits for an answer with this in it.
    fn tell(&mut self, line: &str, expected: &str) -> String {
        let old = self.answers.text().len();
        self.type_line(line);
        self.answers.wait_for_new(old, expected)
    }

    fn type_line(&mut self, line: &str) {
        writeln!(self.terminal.as_mut().unwrap(), "{line}").unwrap();
    }

    fn wait_for_end(&mut self) {
        let start = Instant::now();
        let status = loop {
            if let Some(status) = self.program.0.try_wait().unwrap() {
                break status;
            }
            assert!(start.elapsed() < DEADLINE, "it still runs");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(status.code(), Some(0));
    }
}

/// Plays until this is true, or until the game ends with an error.
fn play(
    session: &mut Session,
    mut is_over: impl FnMut(&mut Session) -> bool,
) -> Result<(), SessionError> {
    let start = Instant::now();
    while !is_over(session) {
        assert!(start.elapsed() < DEADLINE, "nothing happened");
        session.update(CLOCK.elapsed(), Input::default())?;
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

fn join(folder: &Folder, address: SocketAddr, password: &str) -> Result<Session, SessionError> {
    let contact = Contact::new(connect(&folder.0, address), address);
    join_through(contact, folder, password)
}

/// As the same player, if the contact comes from a session that the next map has ended.
fn join_through(
    contact: Contact,
    folder: &Folder,
    password: &str,
) -> Result<Session, SessionError> {
    let game = folder.0.join("game");
    let load_map = move |name: &str| {
        let file = std::fs::read(game.join(name))?;
        let map = (map_text::FORMAT.parse)(&file)?;
        Ok((map, game_shared::checksum(&file)))
    };
    let physics = physics_classic::BACKEND;
    let mut session = Session::with(contact, physics, Box::new(load_map)).unwrap();
    session.set_password(password.into());
    play(&mut session, |session| session.player().is_some())?;
    Ok(session)
}

const MAPS: &str = "maps = ['maps/a.map', 'maps/b.map']\n";
const ADMINISTRATION: &str = "[administration]\npassword = 'open sesame'\n";

#[test]
fn the_settings_say_who_can_join() {
    let settings = "name = 'Friday night'\npassword = 'secret'\nplayers-per-address = 2\n";
    let folder = Folder::new("join", settings);
    let mut server = folder.start();
    let refused = |password| join(&folder, server.address, password).err().unwrap();
    assert!(matches!(
        refused(""),
        SessionError::Refused(Refusal::Password)
    ));
    assert!(matches!(
        refused("sesame"),
        SessionError::Refused(Refusal::WrongPassword)
    ));
    let player = join(&folder, server.address, "secret").unwrap();
    assert_eq!(player.server_name(), Some("Friday night"));
    server.tell("status", "players: 1 of 16");
    server.tell("status", "name: Friday night");
    let problem = folder.administer(&server, "password", &["status"]);
    assert!(problem.unwrap_err().contains("administration"));
}

#[test]
fn whoever_starts_the_server_types_commands() {
    let folder = Folder::new("types", "[rules]\nround = 1\n");
    let mut server = folder.start();
    server.tell("help", "set-rule NAME VALUE: ");
    server.tell("help ban", "ban WHO [MINUTES] [REASON]");
    server.tell("dance", "there is no command \"dance\"");
    server.tell("players", "nobody plays");
    let mut player = join(&folder, server.address, "").unwrap();
    server.tell("players", "0: Player 1, 127.0.0.1, on this map for ");
    server.tell("say hello  all", "1 player can read it");
    let hears = |player: &mut Session| {
        let effects = player.take_effects();
        effects
            .iter()
            .any(|effect| format!("{effect:?}").contains("hello all"))
    };
    play(&mut player, hears).unwrap();

    server.tell("set-rule round ten minutes", "round = \"ten minutes\"");
    server.tell("set-rule friendly-fire false", "friendly-fire = false");
    server.tell("set-rule Round 1", "can't set this rule");
    server.tell("rules", "round = \"ten minutes\"");
    server.tell("next-map", "the server has no list of maps");

    server.tell("kick 5", "there is no player 5");
    server.tell("kick 0", "player 0 had to leave");
    let error = play(&mut player, |_| false).unwrap_err();
    assert!(matches!(error, SessionError::Kicked), "{error}");

    let mut player = join(&folder, server.address, "").unwrap();
    server.tell("stop now", "too much");
    server.tell("stop", "the server stops");
    let error = play(&mut player, |_| false).unwrap_err();
    assert!(matches!(error, SessionError::Stopped), "{error}");
    server.wait_for_end();
    server.log.wait_for("stopped");
}

#[test]
fn the_server_shows_how_good_connections_are() {
    let folder = Folder::new("network", "");
    let mut server = folder.start();
    server.tell("network", "nobody plays");
    server.tell("network 0", "there is no player 0");
    let mut player = join(&folder, server.address, "").unwrap();
    let start = CLOCK.elapsed();
    // Until there is a whole second to show.
    play(&mut player, |_| {
        CLOCK.elapsed() > start + Duration::from_millis(2500)
    })
    .unwrap();
    let line = server.tell("network", "0: Player 1, delay ");
    for part in [" ms, lost to them ", ", to them ", ", corrections "] {
        assert!(line.contains(part), "{line}");
    }
    let traffic = server.tell("network 0", "Traffic to the player: ");
    assert!(traffic.ends_with(" kB/s") && !traffic.contains(" 0.0 "));
    server.answers.wait_for("  this player: ");
}

#[test]
fn a_server_can_be_run_from_elsewhere() {
    let folder = Folder::new("elsewhere", &format!("{MAPS}{ADMINISTRATION}"));
    let mut server = folder.start();
    let ask = |words: &[&str]| folder.administer(&server, "password", words);
    assert!(ask(&["status"]).unwrap().contains("players: 0 of 16"));
    let answer = ask(&["ban", "192.0.2.77", "5", "a secret reason"]).unwrap();
    assert!(answer.starts_with("banned 192.0.2.77 for 5 minutes"));
    let wrong = folder.administer(&server, "wrong", &["stop"]);
    assert_eq!(wrong.unwrap_err(), "the password is wrong\n");

    // The answers come although the map changes and the server ends.
    assert_eq!(ask(&["next-map"]).unwrap(), "the map is maps/b.map now\n");
    assert_eq!(ask(&["maps"]).unwrap(), "maps/a.map\nmaps/b.map (now)\n");
    assert_eq!(ask(&["stop"]).unwrap(), "the server stops\n");
    server.wait_for_end();

    let log = server.log.text();
    assert!(log.contains("command=\"ban\""), "{log}");
    assert!(log.contains("is_from_elsewhere=true"), "{log}");
    for secret in ["192.0.2", "127.0.0.1", "secret reason", "sesame", "says me"] {
        assert!(!log.contains(secret), "{secret}: {log}");
    }
}

#[test]
fn a_ban_survives_a_restart() {
    let folder = Folder::new("ban", "");
    let mut server = folder.start();
    server.tell("ban 127.0.0.1", "can't be banned");
    server.tell(
        "ban 192.0.2.1 90 very rude",
        "banned 192.0.2.1 for 1 hour 30 minutes",
    );
    server.tell("ban 2001:db8::1", "banned 2001:db8::/64 forever");
    server.tell("ban 192.0.2.2 0", "a whole number from 1");
    server.tell("ban 3", "there is no player 3");
    server.tell("ban someone", "\"someone\" is not an address");
    // Not even time to end properly.
    drop(server);

    let mut server = folder.start();
    server.tell("bans", " more: very rude");
    server.tell("bans", "2001:db8::/64 forever");
    server.tell("unban 2001:db8::/64", "2001:db8::/64 can play again");
    server.tell("unban 192.0.2.1", "192.0.2.1 can play again");
    server.tell("unban 192.0.2.1", "192.0.2.1 is not banned");
    drop(server);

    let mut server = folder.start();
    server.tell("bans", "nobody is banned");
    drop(server);

    folder.write("bans.toml", "[[bans]]\naddress = 1\n");
    let output = command(SERVER.as_ref(), &folder.0)
        .args(["--settings", "server.toml"])
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(errors.contains("bans.toml, line 2: "), "{errors}");
}

#[test]
fn players_follow_to_the_next_map_unless_it_is_broken() {
    let folder = Folder::new("maps", MAPS);
    let mut server = folder.start();
    let mut player = join(&folder, server.address, "").unwrap();
    assert_eq!(player.map_name(), Some("maps/a.map"));

    let follow = |mut player: Session| {
        let error = play(&mut player, |_| false).unwrap_err();
        assert!(matches!(error, SessionError::NextMap), "{error}");
        join_through(player.into_contact(), &folder, "").unwrap()
    };
    server.type_line("next-map");
    player = follow(player);
    assert_eq!(player.map_name(), Some("maps/b.map"));
    // Around the end of the list.
    server.type_line("next-map");
    player = follow(player);
    assert_eq!(player.map_name(), Some("maps/a.map"));

    folder.write("game/maps/b.map", "isotope-map 1\n\nbax");
    server.tell("next-map", "the game goes on with maps/a.map");
    server
        .answers
        .wait_for("maps/b.map, line 3: unknown statement");
    server.tell("change-map maps/c.map", "maps/c.map: does not exist");
    server.tell("players", "0: Player 1, 127.0.0.1");
    let last = player.last_command();
    play(&mut player, |player| player.last_command() > last + 30).unwrap();
}

/// Many rooms of 8 metres with two doors each, so that it takes long to find out what
/// players see from where.
fn rooms(count: i32) -> String {
    let size = 8 * count;
    let mut map = format!(
        "isotope-map 1\nspawn at 4 4 0\n\
         box min -1 -1 -1 max {size} {size} 0 texture a\n\
         box min -1 -1 4 max {size} {size} 5 texture a\n"
    );
    for (i, j) in (0..count).flat_map(|i| (0..count).map(move |j| (i, j))) {
        // Each door is somewhere else.
        let door = f64::from(8 * j + 1 + (i * 7 + j * 5) % 6);
        let wall = f64::from(8 * i);
        for (from, to) in [(f64::from(8 * j), door), (door + 1.0, f64::from(8 * j + 8))] {
            for ([x1, x2], [y1, y2]) in [
                ([wall - 0.2, wall + 0.2], [from, to]),
                ([from, to], [wall - 0.2, wall + 0.2]),
            ] {
                map += &format!("box min {x1} {y1} 0 max {x2} {y2} 4 texture a\n");
            }
        }
    }
    map
}

/// Otherwise they would leave, because a server that doesn't answer for 10 seconds is gone.
#[test]
fn players_go_on_while_a_large_map_loads() {
    let folder = Folder::new("large", MAPS);
    let count = std::env::var("ROOMS").map_or(34, |n| n.parse().unwrap());
    folder.write("game/maps/b.map", &rooms(count));
    let mut server = folder.start();
    let mut player = join(&folder, server.address, "").unwrap();
    let last = player.last_command();
    let start = Instant::now();
    server.type_line("next-map");
    server.tell("change-map maps/a.map", "maps/b.map still loads");
    server.tell("status", "players: 1 of 16");
    let error = play(&mut player, |_| false).unwrap_err();
    assert!(matches!(error, SessionError::NextMap), "{error}");
    server.answers.wait_for("the map is maps/b.map now");
    let commands = player.last_command() - last;
    println!("{commands} commands in {:?}", start.elapsed());
    // A player without answers stops after 0.3 seconds, which are 18 commands.
    assert!(commands > 30, "{commands} commands");
}

/// It asks at every step, also for a map that isn't there.
#[test]
fn a_script_changes_the_map_for_everyone() {
    let folder = Folder::new("script", "");
    folder.write("game/maps/a.map", &format!("{MAP}entity exit\n"));
    folder.write("game/maps/b.map", &format!("{MAP}entity hall\n"));
    folder.write(
        "game/scripts/exit.luau",
        "entity_type('exit', 'x')
        local both = 0
        function tick(self)
            change_map('maps/gone.map')
            if #players() == 2 then both += 1 end
            -- The last one has to hear of this map first.
            -- The map goes on until the next one is ready, but what it keeps then is lost.
            if both >= 30 then
                keep('coins', both - 27)
                change_map('maps/b.map', 'anywhere')
            end
        end",
    );
    folder.write(
        "game/scripts/hall.luau",
        "entity_type('hall', 'x')
        function tick(self) show_text('top', `coins {kept('coins')}`) end",
    );
    let server = folder.start();
    let mut players = [(); 2].map(|()| join(&folder, server.address, "").unwrap());
    for player in &mut players {
        let error = play(player, |_| false).unwrap_err();
        assert!(matches!(error, SessionError::NextMap), "{error}");
        *player = join(&folder, server.address, "").unwrap();
        assert_eq!(player.map_name(), Some("maps/b.map"));
        let sees = |player: &mut Session| {
            let mut texts = player.texts().iter();
            texts.any(|(_, text)| text.as_str() == "coins 3")
        };
        play(player, sees).unwrap();
    }
    let log = server.log.text();
    assert_eq!(log.matches("can't change the map").count(), 1, "{log}");
}

#[test]
fn a_service_has_no_terminal() {
    let folder = Folder::new("service", "");
    let mut server = folder.start();
    server.terminal = None;
    let mut player = join(&folder, server.address, "").unwrap();
    let last = player.last_command();
    play(&mut player, |player| player.last_command() > last + 30).unwrap();
    assert!(server.program.0.try_wait().unwrap().is_none());
    assert!(!folder.0.join("bans.toml").exists());
}

/// `nohup` starts a program like this. Only the end of the terminal doesn't count.
#[cfg(unix)]
#[test]
fn a_server_can_outlive_its_terminal() {
    let folder = Folder::new("nohup", "");
    let server = command("sh".as_ref(), &folder.0)
        .args([
            "-c",
            "trap '' HUP; exec \"$0\" --settings server.toml",
            SERVER,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn();
    let mut server = Running(server.unwrap());
    let log = Output::of(server.0.stderr.take().unwrap());
    log.wait_for("listening port=");
    let send = |signal: &str| {
        let kill = format!("kill -{signal} {}", server.0.id());
        let kill = Command::new("sh").args(["-c", &kill]).status().unwrap();
        assert!(kill.success());
    };
    send("HUP");
    std::thread::sleep(Duration::from_millis(300));
    assert!(!log.text().contains("isotope_server: stopped"));
    send("TERM");
    log.wait_for("isotope_server: stopped");
    assert!(server.0.wait().unwrap().success());
}
