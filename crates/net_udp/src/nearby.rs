// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Reaches all computers of the networks that this one is in.

use crate::Udp;
use if_addrs::{IfAddr, Interface};
use net_api::Nearby;
use std::io;
use std::net::{IpAddr, Ipv4Addr};

/// Virtual machines and the like can add many networks.
const MAX_NETWORKS: usize = 32;

pub fn open() -> io::Result<Nearby> {
    let mut udp = Udp::bind((Ipv4Addr::UNSPECIFIED, 0).into())?;
    // Only here. Otherwise a forged address could make a server send to everyone.
    udp.socket.set_broadcast(true)?;
    udp.may_fail = true;
    let (everyone, own) = match if_addrs::get_if_addrs() {
        Ok(interfaces) => (everyone(&interfaces), own(&interfaces)),
        Err(_) => (
            vec![Ipv4Addr::LOCALHOST.into(), Ipv4Addr::BROADCAST.into()],
            vec![Ipv4Addr::LOCALHOST.into()],
        ),
    };
    Ok(Nearby {
        transport: Box::new(udp),
        everyone,
        own,
    })
}

/// This computer comes first, so that it is never left out.
fn everyone(interfaces: &[Interface]) -> Vec<IpAddr> {
    let mut everyone = vec![Ipv4Addr::LOCALHOST.into()];
    for address in interfaces.iter().filter_map(broadcast) {
        if !everyone.contains(&address) && everyone.len() < MAX_NETWORKS {
            everyone.push(address);
        }
    }
    everyone
}

/// The address for all computers of this network. Calculated, because Linux doesn't know it
/// if whoever set up the network left it out.
fn broadcast(interface: &Interface) -> Option<IpAddr> {
    let IfAddr::V4(address) = &interface.addr else {
        return None;
    };
    // Networks of one or two computers have no such address.
    let has_one = !address.is_loopback() && !interface.is_p2p && address.prefixlen <= 30;
    // Windows can give the mask of something else that belongs to the adapter.
    let others = u32::MAX.checked_shr(address.prefixlen.into());
    has_one.then(|| Ipv4Addr::from_bits(address.ip.to_bits() | others.unwrap_or(0)).into())
}

fn own(interfaces: &[Interface]) -> Vec<IpAddr> {
    let mut own = vec![Ipv4Addr::LOCALHOST.into()];
    for address in interfaces.iter().map(Interface::ip) {
        if !own.contains(&address) {
            own.push(address);
        }
    }
    own
}

#[cfg(test)]
mod tests {
    use super::*;
    use if_addrs::{IfOperStatus, Ifv4Addr};
    use net_api::Transport;
    use std::net::SocketAddr;
    use std::time::{Duration, Instant};

    fn interface(ip: [u8; 4], prefixlen: u8) -> Interface {
        let netmask = u32::MAX.checked_shl(32 - u32::from(prefixlen)).unwrap_or(0);
        Interface {
            name: String::new(),
            addr: IfAddr::V4(Ifv4Addr {
                ip: ip.into(),
                netmask: netmask.into(),
                prefixlen,
                broadcast: None,
            }),
            index: None,
            oper_status: IfOperStatus::Up,
            is_p2p: false,
            mac_addr: None,
            #[cfg(windows)]
            adapter_name: String::new(),
        }
    }

    #[test]
    fn every_network_is_reached_once() {
        let tunnel = Interface {
            is_p2p: true,
            ..interface([10, 8, 0, 2], 24)
        };
        let interfaces = [
            interface([127, 0, 0, 1], 8),
            interface([192, 168, 1, 20], 24),
            interface([192, 168, 1, 21], 24),
            interface([172, 17, 5, 1], 16),
            interface([192, 0, 2, 1], 32),
            tunnel,
        ];
        let expected = [[127, 0, 0, 1], [192, 168, 1, 255], [172, 17, 255, 255]];
        assert_eq!(everyone(&interfaces), expected.map(IpAddr::from));
        assert_eq!(own(&interfaces).len(), interfaces.len());
        let many: Vec<_> = (0..100).map(|i| interface([10, 0, i, 1], 24)).collect();
        assert_eq!(everyone(&many).len(), MAX_NETWORKS);
    }

    fn receive(transport: &mut dyn Transport) -> (Vec<u8>, SocketAddr) {
        let mut buffer = [0; 64];
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            // Some systems cut a packet that is too long, and others drop it.
            if let Some((size, from)) = transport.receive(&mut buffer).unwrap()
                && size < buffer.len()
            {
                return (buffer[..size].to_vec(), from);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("nothing arrived");
    }

    #[test]
    fn what_goes_wrong_does_not_stop_the_rest() {
        let local = |port| (Ipv4Addr::LOCALHOST, port).into();
        let mut nearby = open().unwrap();
        assert!(nearby.everyone.contains(&Ipv4Addr::LOCALHOST.into()));
        assert!(nearby.own.contains(&Ipv4Addr::LOCALHOST.into()));
        let port = nearby.transport.address().unwrap().port();
        let mut server = Udp::bind(local(0)).unwrap();
        let server_address = server.address().unwrap();
        // Nobody listens there any more, which Windows reports later.
        let closed = Udp::bind(local(0)).unwrap().address().unwrap();
        nearby.transport.send(closed, b"lost").unwrap();
        // No system sends from an IPv4 socket to this.
        let wrong = "[2001:db8::1]:1".parse().unwrap();
        nearby.transport.send(wrong, b"lost").unwrap();
        assert!(server.send(wrong, b"lost").is_err());
        nearby.transport.send(server_address, b"question").unwrap();
        let (packet, from) = receive(&mut server);
        assert_eq!((&packet[..], from), (&b"question"[..], local(port)));
        server.send(from, &[7; 1000]).unwrap();
        server.send(from, b"answer").unwrap();
        let (packet, from) = receive(&mut *nearby.transport);
        assert_eq!((&packet[..], from), (&b"answer"[..], server_address));
    }

    #[test]
    fn only_this_socket_may_send_to_everyone() {
        assert!(
            !Udp::bind((Ipv4Addr::UNSPECIFIED, 0).into())
                .unwrap()
                .socket
                .broadcast()
                .unwrap()
        );
    }
}
