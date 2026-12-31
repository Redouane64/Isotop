// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes a good connection as bad as people want to test with.

use crate::{MAX_DATAGRAM, Network, Transport};
use std::collections::VecDeque;
use std::io;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

/// More packets than this on their way are dropped.
const MAX_WAITING: usize = 4096;

/// Delays and loses the packets of another network, in both directions.
pub struct Slow {
    pub network: Box<dyn Network>,
    /// One way. A packet can take longer, because it only goes on when the endpoint
    /// is asked for what it received.
    pub delay: Duration,
    /// This share is lost each way.
    pub loss_percent: u64,
}

impl Network for Slow {
    fn open(&self, address: SocketAddr) -> io::Result<Box<dyn Transport>> {
        let way = || Way {
            delay: self.delay,
            loss_percent: self.loss_percent,
            random: 0,
            packets: VecDeque::new(),
        };
        Ok(Box::new(Endpoint {
            transport: self.network.open(address)?,
            arriving: way(),
            leaving: way(),
        }))
    }
}

struct Endpoint {
    transport: Box<dyn Transport>,
    arriving: Way,
    leaving: Way,
}

struct Way {
    delay: Duration,
    loss_percent: u64,
    random: u64,
    packets: VecDeque<Packet>,
}

struct Packet {
    due: Instant,
    /// Whoever is at the other end.
    peer: SocketAddr,
    bytes: Vec<u8>,
}

impl Way {
    fn enter(&mut self, peer: SocketAddr, packet: &[u8]) {
        self.random = self
            .random
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let is_lost = (self.random >> 33) % 100 < self.loss_percent;
        if !is_lost && self.packets.len() < MAX_WAITING {
            self.packets.push_back(Packet {
                due: Instant::now() + self.delay,
                peer,
                bytes: packet.to_vec(),
            });
        }
    }

    fn leave(&mut self) -> Option<Packet> {
        let now = Instant::now();
        self.packets.pop_front_if(|packet| packet.due <= now)
    }
}

impl Transport for Endpoint {
    fn send(&mut self, to: SocketAddr, packet: &[u8]) -> io::Result<()> {
        self.leaving.enter(to, packet);
        Ok(())
    }

    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>> {
        while let Some(packet) = self.leaving.leave() {
            self.transport.send(packet.peer, &packet.bytes)?;
        }
        let mut arrived = [0; MAX_DATAGRAM];
        // Whoever sends faster than this loop runs can't keep it busy forever.
        for _ in 0..MAX_WAITING {
            let Some((size, from)) = self.transport.receive(&mut arrived)? else {
                break;
            };
            self.arriving.enter(from, &arrived[..size]);
        }
        Ok(self.arriving.leave().map(|packet| {
            let size = packet.bytes.len().min(buffer.len());
            buffer[..size].copy_from_slice(&packet.bytes[..size]);
            (size, packet.peer)
        }))
    }

    fn address(&self) -> io::Result<SocketAddr> {
        self.transport.address()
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
        let slow = Slow {
            network,
            delay,
            loss_percent,
        };
        slow.open(ADDRESS).unwrap()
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
}
