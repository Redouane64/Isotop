// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A network inside one program: for playing alone, and for tests that need a
//! bad connection that is bad in the same way every time.

use modules::{Module, Provides, RegisterError, Registry};
use net_api::{LocalNetwork, Transport};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::rc::Rc;
use std::time::Duration;

/// More packets than this waiting for one endpoint are dropped.
const MAX_WAITING: usize = 1024;

#[derive(Clone, Default)]
pub struct Network(Rc<RefCell<State>>);

#[derive(Default)]
struct State {
    now: Duration,
    delay: Duration,
    loss_percent: u64,
    random: u64,
    inboxes: Vec<VecDeque<Packet>>,
}

struct Packet {
    due: Duration,
    from: SocketAddr,
    bytes: Vec<u8>,
}

impl Network {
    /// A connection with this one-way delay, losing this share of packets.
    pub fn with_faults(delay: Duration, loss_percent: u64) -> Self {
        let network = Self::default();
        {
            let mut state = network.0.borrow_mut();
            state.delay = delay;
            state.loss_percent = loss_percent;
        }
        network
    }

    /// Lets time pass, so that delayed packets arrive.
    pub fn advance(&self, by: Duration) {
        self.0.borrow_mut().now += by;
    }

    pub fn endpoint(&self) -> Endpoint {
        let mut state = self.0.borrow_mut();
        state.inboxes.push(VecDeque::new());
        Endpoint {
            network: self.clone(),
            index: state.inboxes.len() - 1,
        }
    }

    /// Sends with any sender, also a forged one. Only the port of an address
    /// says which endpoint it is, so an endpoint can have many addresses.
    pub fn send_from(&self, from: SocketAddr, to: SocketAddr, packet: &[u8]) {
        let mut state = self.0.borrow_mut();
        let state = &mut *state;
        state.random = state
            .random
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        if (state.random >> 33) % 100 < state.loss_percent {
            return;
        }
        let due = state.now + state.delay;
        let inbox = usize::from(to.port())
            .checked_sub(1)
            .and_then(|i| state.inboxes.get_mut(i));
        if let Some(inbox) = inbox
            && inbox.len() < MAX_WAITING
        {
            inbox.push_back(Packet {
                due,
                from,
                bytes: packet.to_vec(),
            });
        }
    }
}

impl net_api::Network for Network {
    fn open(&self, _: SocketAddr) -> io::Result<Box<dyn Transport>> {
        Ok(Box::new(self.endpoint()))
    }
}

pub struct MemoryModule;

impl Module for MemoryModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "net_memory",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Only("local network")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.provide(LocalNetwork(Box::new(Network::default())))
    }
}

pub struct Endpoint {
    network: Network,
    index: usize,
}

impl Endpoint {
    pub fn address(&self) -> SocketAddr {
        (Ipv4Addr::LOCALHOST, self.index as u16 + 1).into()
    }
}

impl Transport for Endpoint {
    fn send(&mut self, to: SocketAddr, packet: &[u8]) -> io::Result<()> {
        self.network.send_from(self.address(), to, packet);
        Ok(())
    }

    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>> {
        let mut state = self.network.0.borrow_mut();
        let now = state.now;
        let packet = state.inboxes[self.index].pop_front_if(|p| p.due <= now);
        Ok(packet.map(|p| {
            let size = p.bytes.len().min(buffer.len());
            buffer[..size].copy_from_slice(&p.bytes[..size]);
            (size, p.from)
        }))
    }

    fn address(&self) -> io::Result<SocketAddr> {
        Ok(Endpoint::address(self))
    }
}
