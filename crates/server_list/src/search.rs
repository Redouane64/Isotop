// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Asks for servers on the network, and those that the person knows.

use game_shared::DEFAULT_PORT;
use game_shared::about::About;
use net_api::{MAX_DATAGRAM, Nearby, Network, Transport, ask};
use std::collections::{BTreeMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

/// Where to look for servers on each computer nearby. The next one on the same computer
/// needs another port.
const PORTS: std::ops::Range<u16> = DEFAULT_PORT..DEFAULT_PORT + 4;
/// Between the questions to all.
const PAUSE: Duration = Duration::from_secs(2);
/// Without an answer for so long, a server is gone.
const TIMEOUT: Duration = Duration::from_secs(7);
/// Of those that the person doesn't know. Someone on the network could invent more.
const MAX_NEARBY: usize = 64;
/// In one update, so that a flood can't stop the game.
const MAX_PACKETS: usize = 256;
/// The last times that are compared for the delay.
const DELAYS: usize = 4;

/// What a server said last.
pub struct Answer {
    pub about: About,
    /// Newest first, at most [`DELAYS`].
    delays: VecDeque<Duration>,
    heard: Duration,
    /// The last question that it answered.
    number: u64,
    is_nearby: bool,
}

impl Answer {
    /// The shortest of the last ones, because both programs look for packets only now and
    /// then.
    pub fn delay(&self) -> Duration {
        self.delays.iter().min().copied().unwrap_or_default()
    }
}

struct Question {
    number: u64,
    /// `None` if it went to everyone nearby.
    to: Option<SocketAddr>,
    sent: Duration,
}

pub struct Search {
    /// For IPv4.
    near: Option<Nearby>,
    /// Opened when a server needs it, if that works.
    far: Option<Option<Box<dyn Transport>>>,
    start: Duration,
    now: Duration,
    next: Duration,
    asked: Vec<Question>,
    answers: BTreeMap<SocketAddr, Answer>,
    /// Of the servers that the person knows. `None` while an address is looked up, or if it
    /// can't be found.
    places: BTreeMap<String, Option<SocketAddr>>,
    lookups: Vec<Receiver<(String, SocketAddr)>>,
}

impl Search {
    pub fn new(network: &dyn Network, now: Duration) -> Self {
        let near = network.open_nearby();
        let near = near.inspect_err(|error| {
            tracing::warn!(%error, "can't look for servers nearby");
        });
        // Those that the person knows can still be asked.
        let near = near.ok().flatten().or_else(|| {
            let any = SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0);
            Some(Nearby {
                transport: network.open(any).ok()?,
                everyone: Vec::new(),
                own: Vec::new(),
            })
        });
        Self {
            near,
            far: None,
            start: now,
            now,
            next: now,
            asked: Vec::new(),
            answers: BTreeMap::new(),
            places: BTreeMap::new(),
            lookups: Vec::new(),
        }
    }

    /// Whether a server had enough time to answer.
    pub fn has_waited(&self) -> bool {
        self.now.saturating_sub(self.start) >= PAUSE
    }

    /// Where a server is that the person knows by this address.
    pub fn place(&self, address: &str) -> Option<SocketAddr> {
        *self.places.get(address)?
    }

    pub fn answer(&self, place: SocketAddr) -> Option<&Answer> {
        self.answers.get(&place)
    }

    /// Always in the same order.
    pub fn nearby(&self) -> Vec<(SocketAddr, &Answer)> {
        let answers = self.answers.iter().filter(|(_, answer)| answer.is_nearby);
        answers.map(|(place, answer)| (*place, answer)).collect()
    }

    pub fn update<'a>(
        &mut self,
        network: &dyn Network,
        known: impl Iterator<Item = &'a str>,
        now: Duration,
    ) {
        self.now = now;
        self.look_up(known);
        self.receive();
        self.answers
            .retain(|_, answer| now.saturating_sub(answer.heard) < TIMEOUT);
        if now >= self.next {
            self.next = now + PAUSE;
            self.ask(network);
        }
    }

    /// Finding the address for a name can take many seconds, so it happens beside the game.
    fn look_up<'a>(&mut self, known: impl Iterator<Item = &'a str>) {
        let mut names = Vec::new();
        for name in known
            .filter(|name| !self.places.contains_key(*name))
            .collect::<Vec<_>>()
        {
            let place = name.parse().ok();
            self.places
                .insert(name.into(), place.map(|place| self.same(place)));
            if place.is_none() {
                names.push(name.to_string());
            }
        }
        if !names.is_empty() {
            let (sender, receiver) = channel();
            self.lookups.push(receiver);
            std::thread::spawn(move || {
                for name in names {
                    let found = name.to_socket_addrs().ok();
                    let Some(place) = found.and_then(|mut all| all.next()) else {
                        continue;
                    };
                    if sender.send((name, place)).is_err() {
                        break;
                    }
                }
            });
        }
        let found: Vec<_> = self.lookups.iter().flat_map(Receiver::try_iter).collect();
        for (name, place) in found {
            self.places.insert(name, Some(self.same(place)));
            // Without waiting for the next time.
            self.next = self.now;
        }
    }

    /// A server on this computer answers from several addresses. This is the same for all.
    fn same(&self, place: SocketAddr) -> SocketAddr {
        let ip = place.ip().to_canonical();
        let is_own = self
            .near
            .as_ref()
            .is_some_and(|near| near.own.contains(&ip));
        match (is_own, ip) {
            (true, IpAddr::V4(_)) => SocketAddr::new(Ipv4Addr::LOCALHOST.into(), place.port()),
            _ => {
                let mut place = place;
                place.set_ip(ip);
                place
            }
        }
    }

    fn ask(&mut self, network: &dyn Network) {
        // Answers to older ones are of no use.
        let now = self.now;
        self.asked
            .retain(|question| now.saturating_sub(question.sent) < TIMEOUT);
        let everyone = self.near.as_ref().map(|near| near.everyone.clone());
        let everyone = everyone.unwrap_or_default();
        if !everyone.is_empty()
            && let Some(number) = self.new_question(None)
        {
            for ip in everyone {
                for port in PORTS {
                    self.send(network, SocketAddr::new(ip, port), number);
                }
            }
        }
        let mut places: Vec<_> = self.places.values().copied().flatten().collect();
        places.sort_unstable();
        places.dedup();
        for place in places {
            if let Some(number) = self.new_question(Some(place)) {
                self.send(network, place, number);
            }
        }
    }

    fn new_question(&mut self, to: Option<SocketAddr>) -> Option<u64> {
        // Without random numbers, strangers could answer for others.
        let number = getrandom::u64().ok()?;
        let sent = self.now;
        self.asked.push(Question { number, to, sent });
        Some(number)
    }

    /// What can't be sent is a lost packet.
    fn send(&mut self, network: &dyn Network, to: SocketAddr, number: u64) {
        let packet = ask::question(number);
        let transport = match to {
            SocketAddr::V4(_) => self.near.as_mut().map(|near| &mut near.transport),
            SocketAddr::V6(_) => {
                let any = SocketAddr::new(Ipv6Addr::UNSPECIFIED.into(), 0);
                let far = self.far.get_or_insert_with(|| network.open(any).ok());
                far.as_mut()
            }
        };
        if let Some(transport) = transport {
            let _ = transport.send(to, &packet);
        }
    }

    fn receive(&mut self) {
        let mut buffer = [0; MAX_DATAGRAM + 1];
        for is_far in [false, true] {
            for _ in 0..MAX_PACKETS {
                let transport = match is_far {
                    false => self.near.as_mut().map(|near| &mut near.transport),
                    true => self.far.as_mut().and_then(Option::as_mut),
                };
                let received = transport.map(|transport| transport.receive(&mut buffer));
                let Some(Ok(Some((size, from)))) = received else {
                    break;
                };
                self.take(from, &buffer[..size]);
            }
        }
    }

    /// Anyone can have sent this.
    fn take(&mut self, from: SocketAddr, packet: &[u8]) {
        let Some((number, about)) = ask::read_answer(packet) else {
            return;
        };
        let asked = self.asked.iter().find(|asked| asked.number == number);
        let (Some(asked), Some(about)) = (asked, About::decode(about)) else {
            return;
        };
        let (place, sent) = (self.same(from), asked.sent);
        let is_nearby = match asked.to {
            Some(to) if to == place => false,
            Some(_) => return,
            None if PORTS.contains(&place.port()) => true,
            None => return,
        };
        // Everyone nearby got this number, so someone else could answer for a server that
        // the person knows. That one has to answer its own.
        let is_known = self.places.values().any(|known| *known == Some(place));
        let answer = self.answers.get_mut(&place);
        if is_nearby && is_known {
            if let Some(answer) = answer {
                answer.is_nearby = true;
            }
            return;
        }
        let delay = self.now.saturating_sub(sent);
        match answer {
            Some(answer) if answer.number == number => {}
            Some(answer) => {
                answer.about = about;
                answer.delays.truncate(DELAYS - 1);
                answer.delays.push_front(delay);
                answer.heard = self.now;
                answer.number = number;
            }
            None => {
                let count = self.answers.values().filter(|a| a.is_nearby).count();
                if is_nearby && count >= MAX_NEARBY {
                    return;
                }
                let answer = Answer {
                    about,
                    delays: [delay].into(),
                    heard: self.now,
                    number,
                    is_nearby,
                };
                self.answers.insert(place, answer);
            }
        }
    }
}
