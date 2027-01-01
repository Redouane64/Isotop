// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Players, a server, and someone between them who reads, changes, repeats and
//! forges packets: the test itself, which carries every packet by hand.

use net_api::ask::{MAX_ABOUT, question, read_answer};
use net_api::{MAX_DATAGRAM, MAX_PACKET, Server, Transport, Untrusted};
use net_noise::{Guest, Host, Message, ServerKey};
use std::cell::{Cell, RefCell};
use std::collections::{HashSet, VecDeque};
use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

const SECOND: Duration = Duration::from_secs(1);
const SERVER: SocketAddr = address(1, 27500);

const fn address(host: u8, port: u16) -> SocketAddr {
    let ip = std::net::Ipv4Addr::new(192, 0, 2, host);
    SocketAddr::new(std::net::IpAddr::V4(ip), port)
}

/// Packets with the address they come from or go to.
type Queue = Rc<RefCell<VecDeque<(SocketAddr, Vec<u8>)>>>;

#[derive(Clone, Default)]
struct Wire {
    arriving: Queue,
    leaving: Queue,
}

impl Wire {
    fn deliver(&self, from: SocketAddr, packet: &[u8]) {
        self.arriving.borrow_mut().push_back((from, packet.into()));
    }

    fn intercept(&self) -> Vec<(SocketAddr, Vec<u8>)> {
        self.leaving.borrow_mut().drain(..).collect()
    }
}

impl Transport for Wire {
    fn send(&mut self, to: SocketAddr, packet: &[u8]) -> io::Result<()> {
        self.leaving.borrow_mut().push_back((to, packet.into()));
        Ok(())
    }

    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>> {
        let packet = self.arriving.borrow_mut().pop_front();
        Ok(packet.map(|(from, packet)| {
            let size = packet.len().min(buffer.len());
            buffer[..size].copy_from_slice(&packet[..size]);
            (size, from)
        }))
    }

    fn address(&self) -> io::Result<SocketAddr> {
        Ok(SERVER)
    }
}

/// What the game gets, and how many packets were refused or not for the game.
fn receive(transport: &mut dyn Transport) -> io::Result<(Vec<Vec<u8>>, usize)> {
    let mut buffer = [0; MAX_PACKET + 1];
    let (mut packets, mut others) = (Vec::new(), 0);
    while let Some((size, _)) = transport.receive(&mut buffer)? {
        match size {
            0 => others += 1,
            _ => packets.push(buffer[..size].to_vec()),
        }
    }
    Ok((packets, others))
}

struct Game {
    host: Host,
    wire: Wire,
    now: Rc<Cell<Duration>>,
}

impl Game {
    fn new(key: ServerKey) -> Self {
        let (wire, now) = (Wire::default(), Rc::new(Cell::new(100 * SECOND)));
        let clock = now.clone();
        let clock = Box::new(move || clock.get());
        Self {
            host: Host::new(Box::new(wire.clone()), key, clock).unwrap(),
            wire,
            now,
        }
    }

    fn wait(&self, time: Duration) {
        self.now.set(self.now.get() + time);
    }

    fn receive(&mut self) -> (Vec<Vec<u8>>, usize) {
        receive(&mut self.host).unwrap()
    }

    /// Gives the server one packet and returns its answers.
    fn answers(&mut self, from: SocketAddr, packet: &[u8]) -> Vec<Vec<u8>> {
        self.wire.deliver(from, packet);
        self.receive();
        self.wire.intercept().into_iter().map(|(_, p)| p).collect()
    }
}

struct Player {
    guest: Guest,
    wire: Wire,
    address: SocketAddr,
}

impl Player {
    fn new(address: SocketAddr, fingerprint: Option<&str>, folder: Option<&Path>) -> Self {
        let wire = Wire::default();
        let server = Server {
            address: SERVER,
            name: "example.org:27500",
            fingerprint,
            folder,
            must_be_known: false,
        };
        Self {
            guest: Guest::new(Box::new(wire.clone()), server).unwrap(),
            wire,
            address,
        }
    }

    fn send(&mut self, packet: &[u8]) -> Vec<Vec<u8>> {
        self.guest.send(SERVER, packet).unwrap();
        self.leaving()
    }

    fn leaving(&self) -> Vec<Vec<u8>> {
        self.wire.intercept().into_iter().map(|(_, p)| p).collect()
    }

    fn receive(&mut self, packet: &[u8]) -> io::Result<Vec<Vec<u8>>> {
        self.wire.deliver(SERVER, packet);
        Ok(receive(&mut self.guest)?.0)
    }

    /// Joins by sending this. Returns the packets of both sides, in turns.
    fn join(&mut self, game: &mut Game, first: &[u8]) -> io::Result<Vec<Vec<u8>>> {
        let hello = self.send(first).remove(0);
        let cookie = game.answers(self.address, &hello).remove(0);
        self.receive(&cookie)?;
        let start = self.leaving().remove(0);
        let reply = game.answers(self.address, &start).remove(0);
        self.receive(&reply)?;
        let data = self.leaving().remove(0);
        game.wire.deliver(self.address, &data);
        assert_eq!(game.receive(), (vec![first.to_vec()], 0));
        Ok(vec![hello, cookie, start, reply, data])
    }

    /// Tries to join, as a game does each time that it asks. A server that limits
    /// this address does not answer.
    fn try_to_join(&mut self, game: &mut Game, first: &[u8]) -> bool {
        let mut leaving = self.send(first);
        while let Some(packet) = leaving.pop() {
            game.wire.deliver(self.address, &packet);
            if game.receive().0 == [first] {
                return true;
            }
            for (_, answer) in game.wire.intercept() {
                self.receive(&answer).unwrap();
            }
            leaving = self.leaving();
        }
        false
    }
}

fn game() -> Game {
    Game::new(ServerKey::random().unwrap())
}

fn player() -> Player {
    Player::new(address(2, 5000), None, None)
}

#[test]
fn packets_arrive_both_ways_and_nobody_else_can_read_them() {
    let (mut game, mut player) = (game(), player());
    let secret = [0x5a; MAX_PACKET];
    let mut seen = player.join(&mut game, &secret).unwrap();
    game.host.send(player.address, &secret).unwrap();
    let news = game.wire.intercept().remove(0).1;
    assert_eq!(player.receive(&news).unwrap(), [secret]);
    seen.push(news);
    for packet in &seen {
        assert!(packet.len() <= MAX_DATAGRAM);
        assert!(!packet.windows(8).any(|part| part == [0x5a; 8]));
    }
    assert!(player.guest.send(SERVER, &[0; MAX_PACKET + 1]).is_err());
    assert!(
        game.host
            .send(player.address, &[0; MAX_PACKET + 1])
            .is_err()
    );
}

#[test]
fn repeated_changed_and_forged_packets_are_refused() {
    let (mut game, mut player) = (game(), player());
    player.join(&mut game, b"hello").unwrap();
    let (one, two) = (player.send(b"one").remove(0), player.send(b"two").remove(0));
    let mut bad = vec![b"not encrypted".to_vec()];
    bad.extend((0..one.len()).map(|cut| one[..cut].to_vec()));
    bad.extend((0..one.len()).map(|i| {
        let mut changed = one.clone();
        changed[i] ^= 1;
        changed
    }));
    for packet in &bad {
        game.wire.deliver(player.address, packet);
    }
    // The right packet from the wrong place.
    game.wire.deliver(address(3, 5000), &one);
    assert_eq!(game.receive(), (vec![], bad.len() + 1));
    // The real ones still arrive, in any order, but only once.
    for packet in [&two, &one, &two, &one] {
        game.wire.deliver(player.address, packet);
    }
    let expected = vec![b"two".to_vec(), b"one".to_vec()];
    assert_eq!(game.receive(), (expected, 2));

    // The same on the way back. The player's own packet is no news either.
    game.host.send(player.address, b"news").unwrap();
    let news = game.wire.intercept().remove(0).1;
    let own = player.send(b"three").remove(0);
    let mut changed = news.clone();
    *changed.last_mut().unwrap() ^= 1;
    for bad in [&own, &changed] {
        assert!(player.receive(bad).unwrap().is_empty());
    }
    assert_eq!(player.receive(&news).unwrap(), [b"news"]);
    assert!(player.receive(&news).unwrap().is_empty());
}

/// The thief reads everything and can send with the player's address.
#[test]
fn a_connection_cannot_be_taken_over() {
    let (mut game, mut player) = (game(), player());
    let old = player.join(&mut game, b"hello").unwrap();
    for i in [2, 4] {
        assert!(game.answers(player.address, &old[i]).is_empty());
    }
    let mut thief = Player::new(player.address, None, None);
    for _ in 0..15 {
        game.wait(SECOND);
        for question in thief.send(b"steal") {
            for answer in game.answers(player.address, &question) {
                thief.receive(&answer).unwrap();
            }
        }
    }
    // The thief got a cookie, but no connection, even while the player was silent.
    let start = thief.send(b"steal").remove(0);
    assert!(matches!(
        Message::decode(&start),
        Some(Message::Start { .. })
    ));
    let packet = player.send(b"still here").remove(0);
    game.wire.deliver(player.address, &packet);
    assert_eq!(game.receive().0, [b"still here"]);
    game.host.send(player.address, b"news").unwrap();
    let news = game.wire.intercept().remove(0).1;
    assert!(thief.receive(&news).unwrap().is_empty());
    assert_eq!(player.receive(&news).unwrap(), [b"news"]);
}

#[test]
fn a_silent_connection_is_forgotten() {
    let (mut game, mut old) = (game(), player());
    old.join(&mut game, b"hello").unwrap();
    game.wait(21 * SECOND);
    let mut new = player();
    new.join(&mut game, b"hello again").unwrap();
    let late = old.send(b"late").remove(0);
    game.wire.deliver(old.address, &late);
    assert_eq!(game.receive(), (vec![], 1));
}

#[test]
fn every_packet_of_the_handshake_may_get_lost() {
    let (mut game, mut player) = (game(), player());
    player.send(b"lost");
    let hello = player.send(b"lost too").remove(0);
    game.answers(player.address, &hello);
    let hello = player.send(b"hello").remove(0);
    let cookie = game.answers(player.address, &hello).remove(0);
    player.receive(&cookie).unwrap();
    player.leaving();
    let start = player.send(b"hello").remove(0);
    let lost = game.answers(player.address, &start);
    let start = player.send(b"hello").remove(0);
    let reply = game.answers(player.address, &start);
    assert_eq!(lost, reply, "the same answer, without another handshake");
    player.receive(&reply[0]).unwrap();
    let data = player.leaving().remove(0);
    game.wire.deliver(player.address, &data);
    assert_eq!(game.receive().0, [b"hello"]);
}

#[test]
fn a_forged_answer_does_not_stop_the_real_one() {
    let (mut game, mut player) = (game(), player());
    let hello = player.send(b"hello").remove(0);
    let cookie = game.answers(player.address, &hello).remove(0);
    let mut other = cookie.clone();
    other[1] ^= 1; // The id.
    player.receive(&other).unwrap();
    assert!(player.leaving().is_empty());
    player.receive(&cookie).unwrap();
    let start = player.leaving().remove(0);
    let reply = game.answers(player.address, &start).remove(0);
    for i in 0..reply.len() {
        let mut forged = reply.clone();
        forged[i] ^= 1;
        player.receive(&forged).unwrap();
        assert!(player.leaving().is_empty(), "byte {i}");
    }
    player.receive(&reply).unwrap();
    assert_eq!(player.leaving().len(), 1);
}

/// Nothing happens for an address that is not confirmed, and little for others.
#[test]
fn handshakes_are_limited() {
    let mut game = game();
    let start = |game: &mut Game, from: SocketAddr| {
        let mut player = Player::new(from, None, None);
        let hello = player.send(b"hello").remove(0);
        let cookie = game.answers(from, &hello).pop()?;
        assert!(cookie.len() <= hello.len());
        player.receive(&cookie).unwrap();
        Some(player.leaving().remove(0))
    };
    let question = start(&mut game, address(2, 1)).unwrap();
    assert!(
        game.answers(address(3, 1), &question).is_empty(),
        "another address"
    );
    game.wait(21 * SECOND);
    assert!(
        game.answers(address(2, 1), &question).is_empty(),
        "an old cookie"
    );

    // One address with many ports.
    let count = |game: &mut Game, host| {
        let ports = 1..=20;
        let answered = ports.filter(|&port| {
            let from = address(host, port);
            start(game, from).is_some_and(|question| {
                let answers = game.answers(from, &question);
                assert!(answers.iter().all(|a| a.len() <= question.len()));
                !answers.is_empty()
            })
        });
        answered.count()
    };
    assert_eq!(count(&mut game, 4), 16);
    let all: usize = (5..20).map(|host| count(&mut game, host)).sum();
    assert_eq!(all, 64 - 16, "all addresses together");
}

#[test]
fn a_question_gets_an_answer_once_there_is_something_to_tell() {
    let mut game = game();
    let from = address(2, 5000);
    let ask = |game: &mut Game| {
        game.wire.deliver(from, &question(7));
        let refused = game.receive().1;
        (game.wire.intercept(), refused)
    };
    assert_eq!(ask(&mut game), (vec![], 1));
    for about in [&b"Friday"[..], &[1; MAX_ABOUT]] {
        game.host.tell_about(about);
        let (answers, refused) = ask(&mut game);
        assert_eq!((answers.len(), refused), (1, 0));
        assert_eq!(answers[0].0, from);
        assert_eq!(read_answer(&answers[0].1), Some((7, about)));
        assert!(answers[0].1.len() <= question(7).len());
    }
    for about in [&[][..], &[1; MAX_ABOUT + 1]] {
        game.host.tell_about(about);
        assert_eq!(ask(&mut game), (vec![], 1));
    }
}

#[test]
fn questions_are_limited_and_players_keep_their_own_limits() {
    let mut game = game();
    game.host.tell_about(b"Friday");
    let count = |game: &mut Game, host| {
        for port in 1..=100 {
            game.wire.deliver(address(host, port), &question(7));
        }
        let refused = game.receive().1;
        let answered = game.wire.intercept().len();
        assert_eq!(answered + refused, 100);
        answered
    };
    assert_eq!(count(&mut game, 2), 32);
    player().join(&mut game, b"hello").unwrap();
    game.wait(SECOND);
    assert_eq!(count(&mut game, 2), 8);
    game.wait(10 * SECOND);
    let all: usize = (1..=100).map(|host| count(&mut game, host)).sum();
    assert_eq!(all, 1000, "all addresses together");
}

/// One real address repeats handshakes with valid cookies, and others are forged.
#[test]
fn a_flood_of_handshakes_changes_nothing_for_others() {
    let (mut game, mut player) = (game(), player());
    player.join(&mut game, b"hello").unwrap();
    // The flooder may share the player's place in the limits by chance, and
    // needs all of it.
    game.wait(SECOND);
    let flooder = 3;
    let mut starts = Vec::new();
    for port in 1..=32 {
        let from = address(flooder, port);
        let mut stranger = Player::new(from, None, None);
        let hello = stranger.send(b"flood").remove(0);
        let cookie = game.answers(from, &hello).remove(0);
        stranger.receive(&cookie).unwrap();
        starts.push((from, stranger.leaving().remove(0)));
    }
    let (mut asked, mut answered, mut replies) = (0, 0, HashSet::new());
    for round in 0..100u16 {
        game.wait(SECOND / 100);
        for (from, start) in &starts {
            game.wire.deliver(*from, start);
            asked += start.len();
        }
        for i in 0..100 {
            let id = u64::from(round * 100 + i).to_le_bytes();
            let hello = Message::Hello { id }.encode();
            game.wire.deliver(address(4 + i as u8, round), &hello);
            asked += hello.len();
        }
        let news = round.to_le_bytes();
        let packet = player.send(&news).remove(0);
        game.wire.deliver(player.address, &packet);
        assert_eq!(game.receive().0, [news]);
        for (to, answer) in game.wire.intercept() {
            assert_ne!(to, player.address);
            answered += answer.len();
            if let Some(Message::Reply { .. }) = Message::decode(&answer) {
                replies.insert(answer);
            }
        }
    }
    assert!(answered < asked / 4, "{answered} of {asked} bytes");
    // The burst, and one for the second that passed.
    assert!((16..=17).contains(&replies.len()), "{}", replies.len());
    // By chance, a newcomer may share the place of an address that used it up.
    // Several never all do, so some join at once. The rest ask again.
    let newcomers = (200..204).map(|host| Player::new(address(host, 1), None, None));
    let mut waiting: Vec<Player> = newcomers.collect();
    waiting.retain_mut(|newcomer| !newcomer.try_to_join(&mut game, b"hello"));
    assert!(waiting.len() < 4, "nobody could join");
    game.wait(SECOND);
    for newcomer in &mut waiting {
        assert!(newcomer.try_to_join(&mut game, b"hello"));
    }
}

/// Someone who sees everything sends with the addresses of both sides.
#[test]
fn a_flood_of_forged_packets_does_not_interrupt_a_player() {
    let (mut game, mut player) = (game(), player());
    let mut seen = player.join(&mut game, b"hello").unwrap();
    for round in 0..100u64 {
        game.wait(SECOND / 100);
        for i in 0..100 {
            let counter = [round, round + 1, i, u64::MAX - i][i as usize % 4];
            let encrypted = &[i as u8; 64];
            let data = Message::Data { counter, encrypted }.encode();
            game.wire.deliver(player.address, &data);
            player.wire.deliver(SERVER, &data);
        }
        for old in &seen {
            game.wire.deliver(player.address, old);
            player.wire.deliver(SERVER, old);
        }
        let news = round.to_le_bytes();
        let up = player.guest.send(SERVER, &news).map(|()| player.leaving());
        let up = up.unwrap().remove(0);
        game.wire.deliver(player.address, &up);
        assert_eq!(game.receive().0, [news]);
        // The answer to the old greeting, which the game's limit also covers.
        for (_, answer) in game.wire.intercept() {
            assert!(matches!(
                Message::decode(&answer),
                Some(Message::Cookie { .. })
            ));
        }
        game.host.send(player.address, &news).unwrap();
        let down = game.wire.intercept().remove(0).1;
        assert_eq!(player.receive(&down).unwrap(), [news]);
        assert!(player.leaving().is_empty());
        seen.extend([up, down]);
    }
}

#[test]
fn one_address_cannot_have_all_connections() {
    let mut game = game();
    let mut players: Vec<Player> = Vec::new();
    for port in 1..=60 {
        game.wait(SECOND);
        // Those who stay in touch are not forgotten.
        for player in &mut players {
            let packet = player.send(b"still here").remove(0);
            game.wire.deliver(player.address, &packet);
        }
        assert_eq!(game.receive().1, 0);
        let mut player = Player::new(address(2, port), None, None);
        let hello = player.send(b"hello").remove(0);
        let cookie = game.answers(player.address, &hello).remove(0);
        player.receive(&cookie).unwrap();
        let start = player.leaving().remove(0);
        if let Some(reply) = game.answers(player.address, &start).pop() {
            player.receive(&reply).unwrap();
            player.leaving();
            players.push(player);
        }
    }
    assert_eq!(players.len(), 32);
    let mut other = Player::new(address(3, 1), None, None);
    other.join(&mut game, b"hello").unwrap();
}

/// A folder that is removed again.
struct Folder(std::path::PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("isotope-noise-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir(&folder).unwrap();
        Self(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_player_notices_a_false_server() {
    let folder = Folder::new("known");
    let real = ServerKey::random().unwrap();
    let fingerprint = real.fingerprint();
    let (mut game, mut false_game) = (Game::new(real), game());
    let visit = |game: &mut Game, fingerprint: Option<&str>, folder: Option<&Path>| {
        game.wait(30 * SECOND);
        let mut player = Player::new(address(2, 5000), fingerprint, folder);
        let result = player.join(game, b"hello").map(|_| ());
        if result.is_err() {
            assert!(
                player
                    .send(b"secret")
                    .iter()
                    .all(|p| { !matches!(Message::decode(p), Some(Message::Data { .. })) })
            );
        }
        result.map_err(|e| e.downcast::<Untrusted>().unwrap().0)
    };
    // By its address, even the first time.
    visit(&mut game, Some(&fingerprint), None).unwrap();
    visit(&mut game, Some(&fingerprint.to_uppercase()), None).unwrap();
    let warning = visit(&mut false_game, Some(&fingerprint), None).unwrap_err();
    assert!(warning.contains("not the one in the address"), "{warning}");
    // By its key from the last time.
    let known = Some(folder.0.as_path());
    visit(&mut game, None, known).unwrap();
    visit(&mut game, None, known).unwrap();
    let warning = visit(&mut false_game, None, known).unwrap_err();
    assert!(warning.contains("not the same as last time"), "{warning}");
    visit(&mut game, None, known).unwrap();
    // The warning says how to accept a new key, and the old one is then refused.
    let new = warning.split_once("add #").unwrap().1;
    let new = new.split_once(' ').unwrap().0;
    visit(&mut false_game, Some(new), known).unwrap();
    visit(&mut false_game, None, known).unwrap();
    assert!(visit(&mut game, None, known).is_err());
    let file = std::fs::read_to_string(folder.0.join("known-servers")).unwrap();
    assert_eq!(file, format!("{new} example.org:27500\n"));
}

#[test]
fn a_server_that_must_be_known_gets_nothing_before_it_is() {
    let folder = Folder::new("must-be-known");
    let key = ServerKey::random().unwrap();
    let fingerprint = key.fingerprint();
    let mut game = Game::new(key);
    let server = |fingerprint| Server {
        address: SERVER,
        name: "example.org:27500",
        fingerprint,
        folder: Some(&folder.0),
        must_be_known: true,
    };
    let refused = Guest::new(Box::new(Wire::default()), server(None));
    let refused = refused.err().unwrap().downcast::<Untrusted>().unwrap().0;
    assert!(refused.contains("Add # and the fingerprint"), "{refused}");
    // Anyone who visits it makes it known.
    let mut player = Player::new(address(2, 5000), Some(&fingerprint), Some(&folder.0));
    player.join(&mut game, b"first").unwrap();
    assert!(Guest::new(Box::new(Wire::default()), server(None)).is_ok());
}

#[test]
fn a_fingerprint_with_a_mistake_is_refused() {
    for wrong in ["", "12", &"g".repeat(32), &"1".repeat(33)] {
        let server = Server {
            address: SERVER,
            name: "a",
            fingerprint: Some(wrong),
            folder: None,
            must_be_known: false,
        };
        assert!(Guest::new(Box::new(Wire::default()), server).is_err());
    }
}

#[test]
fn the_servers_key_stays_the_same() {
    let folder = Folder::new("key");
    let first = ServerKey::load(&folder.0).unwrap().fingerprint();
    assert_eq!(ServerKey::load(&folder.0).unwrap().fingerprint(), first);
    let path = folder.0.join("server.key");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    // What a server leaves that stopped before it wrote the key.
    std::fs::write(&path, "").unwrap();
    let second = ServerKey::load(&folder.0).unwrap().fingerprint();
    assert_ne!(second, first);
    assert_eq!(ServerKey::load(&folder.0).unwrap().fingerprint(), second);
    // A damaged key is not replaced without asking.
    std::fs::write(&path, "12").unwrap();
    let error = ServerKey::load(&folder.0).err().unwrap().to_string();
    assert!(error.contains("damaged"), "{error}");
    assert_eq!(std::fs::read_to_string(path).unwrap(), "12");
}

#[test]
fn servers_that_start_together_have_the_same_key() {
    // Often, because they seldom meet at the worst moment.
    for _ in 0..50 {
        let folder = Folder::new("together");
        let load = || ServerKey::load(&folder.0).unwrap().fingerprint();
        let fingerprints: HashSet<String> = std::thread::scope(|scope| {
            let servers: Vec<_> = (0..8).map(|_| scope.spawn(load)).collect();
            servers.into_iter().map(|s| s.join().unwrap()).collect()
        });
        assert_eq!(fingerprints.len(), 1);
    }
}

#[test]
fn huge_files_are_not_read() {
    let folder = Folder::new("huge");
    for name in ["server.key", "known-servers"] {
        std::fs::write(folder.0.join(name), vec![0; 2 << 20]).unwrap();
    }
    let error = ServerKey::load(&folder.0).err().unwrap().to_string();
    assert!(error.contains("too large"), "{error}");
    let server = Server {
        address: SERVER,
        name: "a",
        fingerprint: None,
        folder: Some(&folder.0),
        must_be_known: false,
    };
    let error = Guest::new(Box::new(Wire::default()), server).err().unwrap();
    assert!(error.to_string().contains("too large"), "{error}");
}
