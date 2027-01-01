// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Finds servers on a network that exists only here, among false ones.

use game_shared::DEFAULT_PORT;
use game_shared::about::About;
use game_shared::protocol::VERSION;
use net_api::{Nearby, Network, Transport, ask};
use server_list::ServerList;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

const EVERYONE: [u8; 4] = [192, 168, 1, 255];
const OWN: [u8; 4] = [192, 168, 1, 2];

/// What was sent, and what will arrive.
#[derive(Clone, Default)]
struct Air(Rc<RefCell<Packets>>);

#[derive(Default)]
struct Packets {
    sent: Vec<(SocketAddr, u64)>,
    coming: VecDeque<(SocketAddr, Vec<u8>)>,
}

impl Transport for Air {
    fn send(&mut self, to: SocketAddr, packet: &[u8]) -> io::Result<()> {
        let number = ask::read_question(packet).unwrap();
        self.0.borrow_mut().sent.push((to, number));
        Ok(())
    }

    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>> {
        let coming = self.0.borrow_mut().coming.pop_front();
        Ok(coming.map(|(from, packet)| {
            buffer[..packet.len()].copy_from_slice(&packet);
            (packet.len(), from)
        }))
    }

    fn address(&self) -> io::Result<SocketAddr> {
        Ok(at(OWN, 5))
    }
}

impl Network for Air {
    fn open(&self, _: SocketAddr) -> io::Result<Box<dyn Transport>> {
        Ok(Box::new(self.clone()))
    }

    fn open_nearby(&self) -> io::Result<Option<Nearby>> {
        Ok(Some(Nearby {
            transport: Box::new(self.clone()),
            everyone: vec![EVERYONE.into()],
            own: vec![IpAddr::from([127, 0, 0, 1]), OWN.into()],
        }))
    }
}

impl Air {
    /// The number of the last question that was sent here.
    fn number(&self, to: SocketAddr) -> u64 {
        let packets = self.0.borrow();
        let mut sent = packets.sent.iter().rev();
        sent.find(|(other, _)| *other == to).unwrap().1
    }

    fn answer(&self, from: SocketAddr, number: u64, name: &str) {
        let packet = ask::answer(number, &about(name).encode());
        self.0.borrow_mut().coming.push_back((from, packet));
    }
}

fn at(ip: [u8; 4], port: u16) -> SocketAddr {
    (ip, port).into()
}

fn about(name: &str) -> About {
    About {
        version: VERSION,
        game: "Test".into(),
        name: name.into(),
        map: "maps/a.map".into(),
        players: 1,
        places: 4,
        has_password: false,
    }
}

fn ms(milliseconds: u64) -> Duration {
    Duration::from_millis(milliseconds)
}

fn names(list: &ServerList) -> Vec<String> {
    list.list().into_iter().map(|listed| listed.name).collect()
}

struct Temporary(PathBuf);

impl Temporary {
    fn new(name: &str) -> Self {
        let name = format!("isotope-servers-{name}-{}", std::process::id());
        Self(std::env::temp_dir().join(name))
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn servers_nearby_come_and_go() {
    let air = Air::default();
    let mut list = ServerList::default();
    list.update(&air, ms(0));
    let number = air.number(at(EVERYONE, DEFAULT_PORT));
    let other = at([192, 168, 1, 9], DEFAULT_PORT);
    air.answer(other, number, "Other");
    // This computer answers from two addresses.
    air.answer(at(OWN, DEFAULT_PORT), number, "Own");
    air.answer(at([127, 0, 0, 1], DEFAULT_PORT), number, "Own");
    list.update(&air, ms(40));
    let found = list.list();
    let addresses: Vec<_> = found.iter().map(|listed| &*listed.address).collect();
    assert_eq!(addresses, ["127.0.0.1:27500", "192.168.1.9:27500"]);
    assert_eq!(found[1].delay, Some(ms(40)));
    assert_eq!(found[1].about, Some(about("Other")));
    assert!(found[1].is_nearby);
    // A later answer may be faster or slower. The best counts.
    list.update(&air, ms(2000));
    let number = air.number(at(EVERYONE, DEFAULT_PORT));
    air.answer(other, number, "New");
    list.update(&air, ms(2090));
    assert_eq!(names(&list), ["Own", "New"]);
    assert_eq!(list.list()[1].delay, Some(ms(40)));
    list.update(&air, ms(8000));
    assert_eq!(names(&list), ["New"]);
    list.update(&air, ms(20_000));
    assert!(list.list().is_empty());
}

/// It listens only on one address of this computer, and not on the one for itself.
#[test]
fn an_own_server_is_asked_where_the_person_says() {
    let air = Air::default();
    let mut list = ServerList::default();
    let own = at(OWN, DEFAULT_PORT);
    list.update(&air, ms(0));
    air.answer(own, air.number(at(EVERYONE, DEFAULT_PORT)), "Own");
    list.update(&air, ms(10));
    assert_eq!(list.list()[0].address, own.to_string());
    list.set_favorite(&own.to_string(), true);
    list.update(&air, ms(2000));
    air.answer(own, air.number(at(EVERYONE, DEFAULT_PORT)), "Own");
    air.answer(own, air.number(own), "Own");
    list.update(&air, ms(2010));
    let found = list.list();
    assert_eq!((found.len(), &*found[0].address), (1, &*own.to_string()));
    assert!(found[0].is_nearby && found[0].about.is_some());
}

#[test]
fn false_answers_change_nothing() {
    let air = Air::default();
    let mut list = ServerList::default();
    let friend = at([203, 0, 113, 5], DEFAULT_PORT);
    list.set_favorite(&friend.to_string(), true);
    list.update(&air, ms(0));
    let everyone = air.number(at(EVERYONE, DEFAULT_PORT));
    let number = air.number(friend);
    let stranger = at([192, 168, 1, 66], DEFAULT_PORT);
    // Not asked, asked someone else, or from a port where nobody was asked.
    air.answer(stranger, everyone ^ 1, "False");
    air.answer(stranger, number, "False");
    air.answer(at([192, 168, 1, 66], 1000), everyone, "False");
    // With the address of the friend, but only what everyone could hear.
    air.answer(friend, everyone, "False");
    let packets = [
        &b""[..],
        b"I!",
        &[0xff; 1200],
        &ask::answer(everyone, b"nonsense"),
    ];
    for packet in packets {
        let coming = (stranger, packet.to_vec());
        air.0.borrow_mut().coming.push_back(coming);
    }
    list.update(&air, ms(10));
    assert_eq!(names(&list), [""]);
    assert_eq!(list.list()[0].about, None);
    air.answer(friend, number, "Friend");
    list.update(&air, ms(20));
    assert_eq!(names(&list), ["Friend"]);
}

#[test]
fn a_crowd_of_false_servers_has_an_end() {
    let air = Air::default();
    let mut list = ServerList::default();
    list.update(&air, ms(0));
    let number = air.number(at(EVERYONE, DEFAULT_PORT));
    for i in 0..1000_u16 {
        let [a, b] = i.to_be_bytes();
        air.answer(at([10, 0, a, b], DEFAULT_PORT), number, "False");
    }
    list.update(&air, ms(10));
    assert_eq!(list.list().len(), 64);
    // The rest waits, so that the game goes on.
    assert!(!air.0.borrow().coming.is_empty());
}

#[test]
fn favorites_and_recent_ones_last() {
    let folder = Temporary::new("last");
    let mut list = ServerList::open(Some(&folder.0));
    list.remember("192.0.2.1", "First");
    list.remember("192.0.2.2:27501#abcd", "Second");
    list.set_favorite("LocalHost", true);
    list.set_favorite("192.0.2.1:27500", true);
    drop(list);
    // Another program changes the file meanwhile.
    let mut list = ServerList::open(Some(&folder.0));
    ServerList::open(Some(&folder.0)).remember("192.0.2.3", "Third\n");
    list.set_favorite("localhost", false);
    let found = list.list();
    let found: Vec<_> = found
        .iter()
        .map(|l| (&*l.address, &*l.name, l.is_favorite, l.is_recent))
        .collect();
    let expected = [
        ("192.0.2.1:27500", "First", true, true),
        ("192.0.2.3:27500", "Third", false, true),
        ("192.0.2.2:27501", "Second", false, true),
    ];
    assert_eq!(found, expected);
    for i in 0..30 {
        list.remember(&format!("192.0.2.{}", 100 + i), "");
    }
    let found = list.list();
    assert_eq!(found.len(), 1 + 20);
    assert_eq!(found[1].address, "192.0.2.129:27500");
}

#[test]
fn a_damaged_file_is_kept_apart() {
    let folder = Temporary::new("damaged");
    fs::create_dir_all(&folder.0).unwrap();
    fs::write(folder.0.join("servers.toml"), "servers = 5").unwrap();
    let mut list = ServerList::open(Some(&folder.0));
    assert!(list.list().is_empty());
    list.remember("192.0.2.1", "First");
    assert_eq!(names(&ServerList::open(Some(&folder.0))), ["First"]);
    let damaged = fs::read_to_string(folder.0.join("servers-damaged.toml"));
    assert_eq!(damaged.unwrap(), "servers = 5");
}

#[test]
fn a_name_is_looked_up_beside_the_game() {
    let air = Air::default();
    let mut list = ServerList::default();
    list.set_favorite("localhost", true);
    let start = std::time::Instant::now();
    while air
        .0
        .borrow()
        .sent
        .iter()
        .all(|(to, _)| !to.ip().is_loopback())
    {
        assert!(start.elapsed() < Duration::from_secs(30));
        list.update(&air, ms(0));
        std::thread::sleep(ms(1));
    }
}
