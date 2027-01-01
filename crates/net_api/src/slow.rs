// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes a good connection as bad as people want to test with.

use crate::{MAX_DATAGRAM, Network, Transport};
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::time::{Duration, Instant};
use std::{fmt, io};

/// More packets than this on their way are dropped.
const MAX_WAITING: usize = 4096;

/// What is wrong with a connection, besides its own problems. Usually nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Faults {
    /// One way. A packet can take longer, because it only goes on when the endpoint
    /// is asked for what it received.
    pub delay: Duration,
    /// This share is lost each way.
    pub loss_percent: u64,
}

impl Faults {
    /// The most that people can choose: milliseconds there and back.
    pub const MAX_DELAY: u32 = 1000;
    /// The most that people can choose: percent each way.
    pub const MAX_LOSS: u32 = 50;

    /// Takes the delay as people give it: in milliseconds, there and back.
    pub fn new(delay: u32, loss_percent: u32) -> Self {
        Self {
            delay: Duration::from_millis(delay.into()) / 2,
            loss_percent: loss_percent.into(),
        }
    }
}

/// For people, as part of a sentence.
impl fmt::Display for Faults {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if *self == Self::default() {
            return f.write_str("nothing");
        }
        let delay = (self.delay * 2).as_millis();
        let loss = self.loss_percent;
        write!(f, "{delay} ms there and back, {loss} % lost each way")
    }
}

/// Delays and loses the packets of another network, in both directions.
pub struct Slow {
    pub network: Box<dyn Network>,
    pub faults: Faults,
}

impl Network for Slow {
    fn open(&self, address: SocketAddr) -> io::Result<Box<dyn Transport>> {
        let mut endpoint = Endpoint::new(self.network.open(address)?);
        endpoint.faults = self.faults;
        Ok(Box::new(endpoint))
    }
}

/// Wraps another transport. Its faults can change at any time, also for packets that are
/// already on their way. Without any, everything passes at once.
pub struct Endpoint {
    transport: Box<dyn Transport>,
    pub faults: Faults,
    clock: Clock,
    arriving: Way,
    leaving: Way,
}

enum Clock {
    Real(Instant),
    /// See [`Endpoint::set_time`].
    Given(Duration),
}

#[derive(Default)]
struct Way {
    random: u64,
    /// The oldest first. They never overtake each other.
    packets: VecDeque<Packet>,
}

struct Packet {
    entered: Duration,
    /// Whoever is at the other end.
    peer: SocketAddr,
    bytes: Vec<u8>,
}

impl Way {
    fn enter(&mut self, faults: Faults, now: Duration, peer: SocketAddr, packet: &[u8]) {
        self.random = self
            .random
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let is_lost = (self.random >> 33) % 100 < faults.loss_percent;
        if !is_lost && self.packets.len() < MAX_WAITING {
            self.packets.push_back(Packet {
                entered: now,
                peer,
                bytes: packet.to_vec(),
            });
        }
    }

    fn leave(&mut self, faults: Faults, now: Duration) -> Option<Packet> {
        self.packets
            .pop_front_if(|packet| packet.entered + faults.delay <= now)
    }
}

impl Endpoint {
    pub fn new(transport: Box<dyn Transport>) -> Self {
        Self {
            transport,
            faults: Faults::default(),
            clock: Clock::Real(Instant::now()),
            arriving: Way::default(),
            leaving: Way::default(),
        }
    }

    /// From now on, delays follow the clock of the caller, who says what time it is. Call it
    /// before anything is sent, and then again and again. A game that is played faster or
    /// slower than in real time needs this.
    pub fn set_time(&mut self, now: Duration) {
        self.clock = Clock::Given(now);
    }

    /// The transport without faults. Packets that are still on their way are gone.
    pub fn into_inner(self) -> Box<dyn Transport> {
        self.transport
    }

    fn now(&self) -> Duration {
        match self.clock {
            Clock::Real(start) => start.elapsed(),
            Clock::Given(now) => now,
        }
    }

    fn send_waiting(&mut self) -> io::Result<()> {
        if self.leaving.packets.is_empty() {
            return Ok(());
        }
        let now = self.now();
        while let Some(packet) = self.leaving.leave(self.faults, now) {
            self.transport.send(packet.peer, &packet.bytes)?;
        }
        Ok(())
    }
}

impl Transport for Endpoint {
    fn send(&mut self, to: SocketAddr, packet: &[u8]) -> io::Result<()> {
        if self.faults == Faults::default() {
            self.send_waiting()?;
            return self.transport.send(to, packet);
        }
        let now = self.now();
        self.leaving.enter(self.faults, now, to, packet);
        Ok(())
    }

    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>> {
        self.send_waiting()?;
        if self.faults == Faults::default() && self.arriving.packets.is_empty() {
            return self.transport.receive(buffer);
        }
        let now = self.now();
        let mut arrived = [0; MAX_DATAGRAM];
        // Whoever sends faster than this loop runs can't keep it busy forever.
        for _ in 0..MAX_WAITING {
            let Some((size, from)) = self.transport.receive(&mut arrived)? else {
                break;
            };
            self.arriving
                .enter(self.faults, now, from, &arrived[..size]);
        }
        Ok(self.arriving.leave(self.faults, now).map(|packet| {
            let size = packet.bytes.len().min(buffer.len());
            buffer[..size].copy_from_slice(&packet.bytes[..size]);
            (size, packet.peer)
        }))
    }

    fn address(&self) -> io::Result<SocketAddr> {
        self.transport.address()
    }

    fn make_room(&mut self, per_address: usize) {
        self.transport.make_room(per_address);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// Whatever is sent arrives at once, at the sender.
    #[derive(Clone, Default)]
    struct Echo(Rc<RefCell<VecDeque<Vec<u8>>>>);

    const ADDRESS: SocketAddr =
        SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), 1);

    impl Network for Echo {
        fn open(&self, _: SocketAddr) -> io::Result<Box<dyn Transport>> {
            Ok(Box::new(self.clone()))
        }
    }

    impl Transport for Echo {
        fn send(&mut self, _: SocketAddr, packet: &[u8]) -> io::Result<()> {
            self.0.borrow_mut().push_back(packet.to_vec());
            Ok(())
        }

        fn receive(&mut self, buffer: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>> {
            Ok(self.0.borrow_mut().pop_front().map(|packet| {
                buffer[..packet.len()].copy_from_slice(&packet);
                (packet.len(), ADDRESS)
            }))
        }

        fn address(&self) -> io::Result<SocketAddr> {
            Ok(ADDRESS)
        }
    }

    fn open(delay: Duration, loss_percent: u64) -> Box<dyn Transport> {
        let network = Box::new(Echo::default());
        let faults = Faults {
            delay,
            loss_percent,
        };
        Slow { network, faults }.open(ADDRESS).unwrap()
    }

    fn received(transport: &mut dyn Transport) -> Vec<u8> {
        let mut buffer = [0; 8];
        std::iter::from_fn(|| transport.receive(&mut buffer).unwrap().map(|_| buffer[0])).collect()
    }

    #[test]
    fn packets_take_their_time_each_way_and_keep_their_order() {
        let delay = Duration::from_millis(30);
        let mut transport = open(delay, 0);
        let sent = Instant::now();
        transport.send(ADDRESS, b"one").unwrap();
        transport.send(ADDRESS, b"two").unwrap();
        for expected in [b"one", b"two"] {
            let mut buffer = [0; 8];
            let size = loop {
                if let Some((size, from)) = transport.receive(&mut buffer).unwrap() {
                    assert_eq!(from, ADDRESS);
                    break size;
                }
                std::thread::sleep(Duration::from_millis(1));
            };
            assert_eq!(&buffer[..size], expected);
            assert!(sent.elapsed() >= delay * 2);
        }
    }

    #[test]
    fn some_packets_are_lost() {
        let mut transport = open(Duration::ZERO, 20);
        for _ in 0..1000 {
            transport.send(ADDRESS, b"packet").unwrap();
        }
        let mut buffer = [0; 8];
        let arrived = std::iter::from_fn(|| transport.receive(&mut buffer).unwrap()).count();
        // Of 100, 80 get there and 64 also back.
        assert!((580..700).contains(&arrived), "{arrived}");
    }

    #[test]
    fn faults_change_while_packets_are_on_their_way() {
        let echo = Echo::default();
        let mut endpoint = Endpoint::new(Box::new(echo.clone()));
        let time = Duration::from_millis;
        endpoint.set_time(time(0));
        endpoint.send(ADDRESS, &[1]).unwrap();
        assert_eq!(echo.0.borrow().len(), 1, "it doesn't wait for anything");
        assert_eq!(received(&mut endpoint), [1]);

        endpoint.faults = Faults::new(200, 0);
        endpoint.send(ADDRESS, &[2]).unwrap();
        endpoint.set_time(time(90));
        endpoint.send(ADDRESS, &[3]).unwrap();
        assert_eq!(received(&mut endpoint), []);
        // The second one has waited long enough to leave now, and the others follow it.
        endpoint.faults = Faults::new(20, 0);
        endpoint.send(ADDRESS, &[4]).unwrap();
        assert_eq!(received(&mut endpoint), []);
        endpoint.set_time(time(100));
        assert_eq!(received(&mut endpoint), [2]);
        endpoint.set_time(time(110));
        assert_eq!(received(&mut endpoint), [3, 4]);

        endpoint.faults = Faults::new(1000, 0);
        endpoint.send(ADDRESS, &[5]).unwrap();
        endpoint.faults = Faults::default();
        endpoint.send(ADDRESS, &[6]).unwrap();
        assert_eq!(echo.0.borrow().len(), 2, "both left at once");
        assert_eq!(received(&mut endpoint), [5, 6]);

        endpoint.faults = Faults::new(0, 100);
        endpoint.send(ADDRESS, &[7]).unwrap();
        assert_eq!(received(&mut endpoint), []);
    }

    #[test]
    fn faults_are_told_as_people_give_them() {
        assert_eq!(Faults::default().to_string(), "nothing");
        let said = Faults::new(101, 2).to_string();
        assert_eq!(said, "101 ms there and back, 2 % lost each way");
    }
}
