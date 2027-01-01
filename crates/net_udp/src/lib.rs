// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Packets over the internet or a local network.

mod nearby;

use modules::{Module, Provides, RegisterError, Registry};
use net_api::{Nearby, Network, OnlineNetwork, Transport};
use std::io::{self, ErrorKind};
use std::net::{SocketAddr, UdpSocket};

pub struct Udp {
    socket: UdpSocket,
    /// Whether a packet that can't be sent is only a lost one, so that one network that
    /// doesn't work stops nothing for the others.
    may_fail: bool,
}

impl Udp {
    /// Port 0 picks a free one.
    pub fn bind(address: SocketAddr) -> io::Result<Self> {
        let socket = UdpSocket::bind(address)?;
        socket.set_nonblocking(true)?;
        Ok(Self {
            socket,
            may_fail: false,
        })
    }
}

struct UdpNetwork;

impl Network for UdpNetwork {
    fn open(&self, address: SocketAddr) -> io::Result<Box<dyn Transport>> {
        Ok(Box::new(Udp::bind(address)?))
    }

    fn open_nearby(&self) -> io::Result<Option<Nearby>> {
        nearby::open().map(Some)
    }
}

pub struct UdpModule;

impl Module for UdpModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "net_udp",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Only("online network")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.provide(OnlineNetwork(Box::new(UdpNetwork)))
    }
}

impl Transport for Udp {
    fn send(&mut self, to: SocketAddr, packet: &[u8]) -> io::Result<()> {
        match self.socket.send_to(packet, to) {
            // The system's own queue is full, which is a lost packet.
            Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(()),
            Err(_) if self.may_fail => Ok(()),
            result => result.map(|_| ()),
        }
    }

    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>> {
        // Skip a few failures that only concern one packet, but not forever.
        for _ in 0..64 {
            match self.socket.recv_from(buffer) {
                Ok(received) => return Ok(Some(received)),
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(None),
                // Windows reports here that an earlier packet reached nobody
                // (also 10052), and that a packet was longer than the buffer (10040).
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::ConnectionReset
                            | ErrorKind::ConnectionRefused
                            | ErrorKind::Interrupted
                    ) || (cfg!(windows) && matches!(e.raw_os_error(), Some(10040 | 10052))) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }

    fn address(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }
}
