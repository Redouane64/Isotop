// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What strangers and dishonest players can send, against a real server on a
//! network inside this test. Nothing leaves the program.

use game_server::{Config, Server};
use game_shared::protocol::*;
use game_shared::{TICK_SECONDS, TICKS_PER_SECOND};
use map_api::Map;
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use physics_api::{Command, PlayerState};
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use world::Actions;

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
/// These addresses are set aside for examples, so they belong to nobody.
const ATTACKER: IpAddr = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 9));

struct Game {
    network: Network,
    server: Server,
    address: SocketAddr,
    now: Duration,
}

impl Game {
    fn new(max_players: usize) -> Self {
        let map: Map = map_text::parse(
            b"isotope-map 1\nbox min -90 -90 -1 max 90 90 0 texture a\nspawn at 0 0 0",
        )
        .unwrap();
        let network = Network::default();
        let endpoint = network.endpoint();
        let address = endpoint.address();
        let config = Config {
            map: &map,
            map_name: "test".into(),
            map_checksum: 0,
            max_players,
            entity_types: Default::default(),
        };
        let server = Server::new(Box::new(endpoint), physics_classic::BACKEND, config).unwrap();
        Self {
            network,
            server,
            address,
            now: Duration::ZERO,
        }
    }

    fn step(&mut self) {
        self.now += TICK;
        self.server.update(self.now);
    }

    fn client(&self, ip: IpAddr) -> Client {
        let endpoint = self.network.endpoint();
        Client {
            address: (ip, endpoint.address().port()).into(),
            network: self.network.clone(),
            server: self.address,
            endpoint,
            session: 0,
            last: 0,
            history: Vec::new(),
        }
    }

    /// A player who has joined.
    fn player(&mut self, ip: IpAddr) -> Client {
        let mut client = self.client(ip);
        let token = client.token(self).unwrap();
        client.send(&ToServer::Join {
            nonce: 1,
            token,
            password: String::new(),
            name: None,
            previous: None,
        });
        self.server.update(self.now);
        client.session = client.welcome().unwrap();
        client
    }
}

/// Speaks the protocol by hand, from an address of its choice.
struct Client {
    network: Network,
    endpoint: Endpoint,
    address: SocketAddr,
    server: SocketAddr,
    session: u64,
    last: u32,
    history: Vec<ToServer>,
}

impl Client {
    fn send(&self, message: &ToServer) {
        self.send_bytes(&message.encode());
    }

    fn send_bytes(&self, packet: &[u8]) {
        self.network.send_from(self.address, self.server, packet);
    }

    fn receive_bytes(&mut self) -> Vec<Vec<u8>> {
        let mut buffer = [0; MAX_PACKET];
        let mut packets = Vec::new();
        while let Some((size, _)) = self.endpoint.receive(&mut buffer).unwrap() {
            packets.push(buffer[..size].to_vec());
        }
        packets
    }

    fn receive(&mut self) -> Vec<ToClient> {
        let packets = self.receive_bytes();
        let decoded = packets.iter().map(|p| ToClient::decode(p).unwrap());
        decoded.collect()
    }

    fn snapshots(&mut self) -> Vec<Snapshot> {
        let messages = self.receive().into_iter();
        let snapshots = messages.filter_map(|m| match m {
            ToClient::Snapshot { snapshot, .. } => Some(snapshot),
            _ => None,
        });
        snapshots.collect()
    }

    fn token(&mut self, game: &mut Game) -> Option<u64> {
        self.send(&ToServer::Hello { nonce: 1 });
        game.server.update(game.now);
        self.receive().into_iter().find_map(|m| match m {
            ToClient::Challenge { token, .. } => Some(token),
            _ => None,
        })
    }

    fn welcome(&mut self) -> Option<u64> {
        self.receive().into_iter().find_map(|m| match m {
            ToClient::Welcome { session, .. } => Some(session),
            _ => None,
        })
    }

    /// The next input, which repeats the ones before as the real client does.
    fn walk(&mut self) -> ToServer {
        self.last += 1;
        // Turning shows whether every command ran once and in order.
        let first = self.last.saturating_sub(MAX_COMMANDS as u32 - 1).max(1);
        let commands = (first..=self.last).map(|number| {
            given(Command {
                forward: 127,
                yaw: number as f32 * 0.05,
                ..Command::default()
            })
        });
        let input = ToServer::Input {
            session: self.session,
            seen: 0,
            last: self.last,
            commands: commands.collect(),
        };
        self.history.push(input.clone());
        input
    }
}

fn given(command: Command) -> Given {
    let view = Moment::default();
    Given {
        command,
        view,
        actions: 0,
    }
}

/// Several commands in one packet run between two steps of the world.
#[test]
fn a_short_press_of_an_own_action_counts_once_and_unknown_ones_never() {
    let mut game = Game::new(1);
    let names = ["boost", "flare"];
    game.server.set_actions(names.map(String::from));
    let mut client = game.player(ATTACKER);
    // Saves up time for commands.
    for _ in 0..10 {
        game.step();
    }
    let mut give = |game: &mut Game, actions: &[u16]| {
        client.last += actions.len() as u32;
        let commands = actions.iter().map(|actions| Given {
            actions: *actions,
            ..given(Command::default())
        });
        client.send(&ToServer::Input {
            session: client.session,
            seen: 0,
            last: client.last,
            commands: commands.collect(),
        });
        // The first runs the commands, and logic hears of them in the second.
        game.step();
        game.step();
        let Actions { held, pressed } = game.server.world().players()[0].actions;
        [held, pressed]
    };
    assert_eq!(give(&mut game, &[0, 2, 0]), [2, 2]);
    assert_eq!(give(&mut game, &[0]), [0, 0]);
    assert_eq!(give(&mut game, &[1]), [1, 1]);
    // Held on, also while no command arrives.
    assert_eq!(give(&mut game, &[1, 1]), [1, 0]);
    assert_eq!(give(&mut game, &[]), [1, 0]);
    // Released and pressed again.
    assert_eq!(give(&mut game, &[0, 1]), [1, 1]);
    // Nothing has the other bits.
    assert_eq!(give(&mut game, &[0xfffc]), [0, 0]);
    assert_eq!(give(&mut game, &[u16::MAX]), [3, 3]);
}

#[test]
fn forged_greetings_cannot_flood_someone_else() {
    let mut game = Game::new(4);
    let mut victim = game.client("198.51.100.7".parse().unwrap());
    let mut other_version = ToServer::Hello { nonce: 5 }.encode();
    other_version[2] ^= 1;
    let kinds = [
        ToServer::Hello { nonce: 5 }.encode(),
        other_version,
        ToServer::Join {
            nonce: 5,
            token: 5,
            password: String::new(),
            name: None,
            previous: None,
        }
        .encode(),
        vec![0; MAX_PACKET],
    ];
    let mut received = Vec::new();
    for _ in 0..2 * TICKS_PER_SECOND {
        for packet in kinds.iter().cycle().take(200) {
            victim.send_bytes(packet);
        }
        game.step();
        received.extend(victim.receive_bytes());
    }
    // Of 12,000 greetings: a burst of 32, and then 10 per second.
    assert!((32..=52).contains(&received.len()), "{}", received.len());
    assert!(received.iter().all(|p| p.len() <= HELLO_SIZE));
    assert_eq!(game.server.player_count(), 0);
}

#[test]
fn forged_packets_cannot_keep_the_real_owner_of_an_address_out() {
    let mut game = Game::new(4);
    let mut victim = game.client("198.51.100.7".parse().unwrap());
    let token = victim.token(&mut game).unwrap();
    let forge = |victim: &Client, session| {
        for token in 0..100 {
            victim.send(&ToServer::Hello { nonce: 1 });
            victim.send(&ToServer::Join {
                nonce: 1,
                token,
                password: String::new(),
                name: None,
                previous: None,
            });
            victim.send(&ToServer::Bye { session });
            victim.send(&ToServer::Input {
                session,
                seen: 0,
                last: 500,
                commands: vec![given(Command::default())],
            });
        }
    };
    forge(&victim, 0);
    victim.send(&ToServer::Join {
        nonce: 1,
        token,
        password: String::new(),
        name: None,
        previous: None,
    });
    game.step();
    victim.session = victim.welcome().expect("still let in");
    for _ in 0..TICKS_PER_SECOND {
        forge(&victim, victim.session ^ 1);
        let input = victim.walk();
        victim.send(&input);
        game.step();
    }
    game.step();
    let snapshots = victim.snapshots();
    assert_eq!(snapshots.last().unwrap().command, victim.last);
}

#[test]
fn a_flood_of_greetings_does_not_stop_others_from_joining() {
    let mut game = Game::new(4);
    let attacker = game.client(ATTACKER);
    let mut answered = 0;
    for i in 0..3 {
        for _ in 0..900 {
            attacker.send(&ToServer::Hello { nonce: 1 });
        }
        let mut newcomer = game.client(Ipv4Addr::new(198, 51, 100, i).into());
        answered += u32::from(newcomer.token(&mut game).is_some());
    }
    // One of them may share the attacker's place in the table by chance.
    assert!(answered >= 2, "{answered}");
}

#[test]
fn joining_over_and_over_is_limited() {
    let mut game = Game::new(4);
    let mut attacker = game.client(ATTACKER);
    let token = attacker.token(&mut game).unwrap();
    let mut joins = 0;
    for _ in 0..5 * TICKS_PER_SECOND {
        attacker.send(&ToServer::Join {
            nonce: 1,
            token,
            password: String::new(),
            name: None,
            previous: None,
        });
        game.step();
        if let Some(session) = attacker.welcome() {
            joins += 1;
            attacker.send(&ToServer::Bye { session });
        }
    }
    // A burst of 16, and then 1 per second.
    assert!((16..=21).contains(&joins), "{joins}");
}

#[test]
fn one_address_cannot_take_every_place() {
    let mut game = Game::new(10);
    let _taken: Vec<Client> = (0..5).map(|_| game.player(ATTACKER)).collect();
    let mut sixth = game.client(ATTACKER);
    let token = sixth.token(&mut game).unwrap();
    sixth.send(&ToServer::Join {
        nonce: 1,
        token,
        password: String::new(),
        name: None,
        previous: None,
    });
    game.step();
    let reason = Refusal::Full;
    assert_eq!(sixth.receive(), [ToClient::Refused { nonce: 1, reason }]);
    game.player("198.51.100.7".parse().unwrap());
    assert_eq!(game.server.player_count(), 6);
}

/// Where a player ends up after two seconds, if `send` delivers the inputs.
fn walk(send: impl Fn(&Client, usize)) -> (u32, PlayerState) {
    let mut game = Game::new(1);
    let mut player = game.player(ATTACKER);
    for i in 0..2 * TICKS_PER_SECOND as usize {
        player.walk();
        send(&player, i);
        game.step();
    }
    game.step(); // Snapshots come at every second tick.
    let last = player.snapshots().pop().unwrap();
    (last.command, last.you)
}

#[test]
fn repeated_and_reordered_inputs_change_nothing() {
    let expected = walk(|player, i| player.send(&player.history[i]));
    assert_eq!(expected.0, 2 * TICKS_PER_SECOND);
    let actual = walk(|player, i| {
        player.send(&player.history[i]);
        player.send(&player.history[i]);
        player.send(&player.history[i.saturating_sub(7)]);
        player.send(&player.history[0]);
    });
    assert_eq!(actual, expected);
    // Each pair of packets arrives in the wrong order.
    let (last, _) = walk(|player, i| {
        if i % 2 == 1 {
            player.send(&player.history[i]);
            player.send(&player.history[i - 1]);
        }
    });
    assert_eq!(last, 2 * TICKS_PER_SECOND);
}

#[test]
fn a_repeated_join_neither_ends_a_game_nor_starts_a_stream() {
    let mut game = Game::new(4);
    let mut player = game.client(ATTACKER);
    let token = player.token(&mut game).unwrap();
    let old = ToServer::Join {
        nonce: 1,
        token,
        password: String::new(),
        name: None,
        previous: None,
    };
    // Joins again with another nonce, as after a restart.
    player.send(&ToServer::Hello { nonce: 2 });
    game.step();
    let [ToClient::Challenge { token, .. }] = player.receive()[..] else {
        panic!("no challenge");
    };
    let new = ToServer::Join {
        nonce: 2,
        token,
        password: String::new(),
        name: None,
        previous: None,
    };
    player.send(&new);
    game.step();
    player.session = player.welcome().unwrap();
    for _ in 0..30 {
        let input = player.walk();
        player.send(&input);
        player.send(&old);
        player.send(&new);
        game.step();
    }
    let answers = player.receive();
    assert!(answers.len() >= 14);
    for answer in answers {
        let is_usual = matches!(answer, ToClient::Snapshot { .. } | ToClient::Rows { .. });
        assert!(is_usual, "{answer:?}");
    }

    let session = player.session;
    player.send(&ToServer::Bye { session });
    game.step();
    player.receive();
    player.send(&new);
    for _ in 0..11 * TICKS_PER_SECOND {
        game.step();
    }
    let answers = player.receive();
    let Some(&ToClient::Welcome { session, .. }) = answers.first() else {
        panic!("no welcome: {answers:?}");
    };
    let bye = ToClient::Bye {
        session,
        reason: Farewell::Silent,
    };
    // Three times, because packets get lost.
    let (snapshots, byes) = answers[1..].split_at(answers.len() - 4);
    assert_eq!(byes, vec![bye; 3]);
    // Only for the first second, and not until the server gives up.
    let snapshots = snapshots.iter();
    let snapshots = snapshots.filter(|answer| matches!(answer, ToClient::Snapshot { .. }));
    let count = snapshots.count();
    assert!((27..=32).contains(&count), "{count}");
    assert_eq!(game.server.player_count(), 0);
}

#[test]
fn impossible_and_excessive_inputs_do_not_stop_the_player() {
    let mut game = Game::new(1);
    let mut player = game.player(ATTACKER);
    for _ in 0..TICKS_PER_SECOND {
        let input = player.walk();
        player.send(&input);
        player.send(&ToServer::Input {
            session: player.session,
            seen: 0,
            last: u32::MAX,
            commands: vec![given(Command::default()); MAX_COMMANDS],
        });
        game.step();
    }
    game.step();
    assert_eq!(player.snapshots().pop().unwrap().command, player.last);

    // All at once: only the first 120 are looked at.
    let (log, _guard) = Log::start();
    let before = player.last;
    for _ in 0..500 {
        let input = player.walk();
        player.send(&input);
    }
    for _ in 0..TICKS_PER_SECOND {
        game.step();
    }
    let reached = player.snapshots().pop().unwrap().command;
    assert!(reached <= before + 120 + 16, "{reached} after {before}");
    assert_eq!(game.server.player_count(), 1);
    game.server.close();
    let log = log.text();
    assert!(
        log.contains("impossible=60 unknown=0 excessive=380"),
        "{log}"
    );
}

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Log {
    /// Keeps what this thread logs, as much as a log file does.
    fn start() -> (Self, tracing::subscriber::DefaultGuard) {
        let log = Self::default();
        let writer = log.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .without_time()
            .with_max_level(tracing_subscriber::filter::LevelFilter::DEBUG)
            .with_writer(move || writer.clone())
            .finish();
        (log, tracing::subscriber::set_default(subscriber))
    }

    fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

impl io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Large packets fill the system's queue with only a few.
#[test]
fn a_flood_of_few_packets_makes_the_server_look_more_often_for_a_while() {
    let mut game = Game::new(4);
    let mut player = game.player(ATTACKER);
    let mut wait_after = |junk| {
        for _ in 0..junk {
            player.send_bytes(&[0xff; MAX_PACKET]);
        }
        let input = player.walk();
        player.send(&input);
        game.now += TICK;
        game.server.update(game.now)
    };
    let short = Duration::from_millis(1);
    assert!(wait_after(0) > short);
    assert!(wait_after(3) <= short);
    for _ in 0..TICKS_PER_SECOND - 2 {
        assert!(wait_after(0) <= short);
    }
    wait_after(0);
    wait_after(0);
    assert!(wait_after(0) > short, "it must rest again");
}

/// Twelve seconds, because a player is only dropped after ten silent ones. The
/// server is called when it asks to be, and its inbox holds 1024 packets, much
/// like a real one.
#[test]
fn a_hundred_thousand_junk_packets_a_second_do_not_disconnect_players() {
    let mut game = Game::new(4);
    let mut players = [1, 2].map(|i| game.player(Ipv4Addr::new(198, 51, 100, i).into()));
    let (log, _guard) = Log::start();
    let mut damaged = ToServer::Hello { nonce: 3 }.encode();
    damaged.truncate(40);
    let input = ToServer::Input {
        session: 12345,
        seen: 0,
        last: 9,
        commands: vec![given(Command::default()); 9],
    };
    let junk = [
        damaged,
        vec![0xff; 100],
        ToServer::Hello { nonce: 3 }.encode(),
        ToServer::Join {
            nonce: 3,
            token: 3,
            password: String::new(),
            name: None,
            previous: None,
        }
        .encode(),
        input.encode(),
    ];
    let start = game.now;
    let (mut sent, mut next_input) = (0u32, start);
    let mut answered = [start; 2];
    let mut longest = Duration::ZERO;
    while game.now < start + Duration::from_secs(12) {
        let wait = game.server.update(game.now).max(Duration::from_micros(100));
        // What arrives until the server looks again, with the inputs between.
        let end = game.now + wait;
        while game.now < end {
            game.now += Duration::from_micros(100);
            for _ in 0..10 {
                let from = Ipv4Addr::from_bits(0x0a00_0000 | sent.wrapping_mul(7919) & 0xff_ffff);
                let packet = &junk[sent as usize % junk.len()];
                // This port belongs to no endpoint.
                let from = (from, 60_000).into();
                game.network.send_from(from, game.address, packet);
                sent += 1;
            }
            if game.now >= next_input {
                next_input += TICK;
                for player in &mut players {
                    let input = player.walk();
                    player.send(&input);
                }
            }
        }
        for (player, answered) in players.iter_mut().zip(&mut answered) {
            if !player.snapshots().is_empty() {
                *answered = game.now;
            }
            longest = longest.max(game.now - *answered);
        }
    }
    assert!(sent >= 1_200_000, "{sent}");
    assert_eq!(game.server.player_count(), 2);
    assert!(longest < Duration::from_millis(200), "{longest:?}");
    // The commands were run too, and not only the connection kept.
    for player in &mut players {
        let input = player.walk();
        player.send(&input);
    }
    for _ in 0..4 {
        game.step();
    }
    for player in &mut players {
        let command = player.snapshots().pop().unwrap().command;
        let late = (player.last - command) as f32 * TICK_SECONDS;
        assert!(late < 0.2, "{late} seconds behind");
    }

    // Quiet again, so the wave gets its one event, without an address.
    for _ in 0..6 * TICKS_PER_SECOND {
        for player in &mut players {
            let input = player.walk();
            player.send(&input);
        }
        game.step();
    }
    let log = log.text();
    assert_eq!(log.lines().count(), 1, "{log}");
    assert!(log.contains("WARN") && log.contains("dropped packets seconds=1"));
    assert!(!log.contains("10."), "{log}");
}
