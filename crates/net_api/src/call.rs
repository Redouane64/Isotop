// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Reaches a server by the address that a person writes.

use crate::{Network, Secure, Server, Transport};
use std::error::Error;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};
use std::path::Path;

/// A connection to a server that nobody has used yet.
pub struct Line {
    pub transport: Box<dyn Transport>,
    pub address: SocketAddr,
    /// The same however the person wrote it.
    pub name: String,
}

pub struct Call<'a> {
    /// Perhaps with a port, and with `#` and the fingerprint of the server's key.
    pub server: &'a str,
    /// For an address without one.
    pub port: u16,
    /// As in [`Server::folder`].
    pub folder: Option<&'a Path>,
    /// As in [`Server::must_be_known`].
    pub must_be_known: bool,
}

/// Prepares to talk to a server.
pub fn call(
    network: &dyn Network,
    secure: &dyn Secure,
    call: Call,
) -> Result<Line, Box<dyn Error>> {
    let (host, fingerprint) = match call.server.split_once('#') {
        Some((host, fingerprint)) => (host, Some(fingerprint)),
        None => (call.server, None),
    };
    let (address, name) = resolve(host, call.port)?;
    let any = match address {
        SocketAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
        SocketAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
    };
    let transport = network.open(SocketAddr::new(any, 0));
    let transport = transport
        .map_err(|error| format!("this computer can't connect to the server {host:?}: {error}"))?;
    let wanted = Server {
        address,
        name: &name,
        fingerprint,
        folder: call.folder,
        must_be_known: call.must_be_known,
    };
    Ok(Line {
        transport: secure.join(transport, wanted)?,
        address,
        name,
    })
}

/// Where a server is. This can take many seconds.
pub fn find(server: &str, port: u16) -> Option<SocketAddr> {
    resolve(without_fingerprint(server), port)
        .ok()
        .map(|(address, _)| address)
}

/// What [`Line::name`] is for this address, without looking for the server.
pub fn full_name(server: &str, port: u16) -> String {
    let host = without_fingerprint(server);
    let is_ip = |host: &str| host.parse::<IpAddr>().is_ok();
    let has_port = host.rsplit_once(':').is_some_and(|(name, port)| {
        let is_whole = !name.contains(':') || name.ends_with(']') || is_ip(name);
        is_whole && port.parse::<u16>().is_ok()
    });
    let name = match has_port {
        true => host.into(),
        false if host.contains(':') => format!("[{host}]:{port}"),
        false => format!("{host}:{port}"),
    };
    name.to_lowercase()
}

fn without_fingerprint(server: &str) -> &str {
    server.split_once('#').map_or(server, |(host, _)| host)
}

/// Accepts `name`, `name:port`, `1.2.3.4:port`, `::1` and `[::1]:port`. Also
/// returns the name with its port, which is the same however it was written.
fn resolve(host: &str, port: u16) -> Result<(SocketAddr, String), Box<dyn Error>> {
    let (found, name) = match host.to_socket_addrs() {
        Ok(found) => (Ok(found), host.to_lowercase()),
        Err(_) => {
            let name = match host.contains(':') {
                true => format!("[{host}]:{port}"),
                false => format!("{host}:{port}"),
            };
            ((host, port).to_socket_addrs(), name.to_lowercase())
        }
    };
    let first = found.ok().and_then(|mut addresses| addresses.next());
    let first = first.ok_or_else(|| {
        format!(
            "cannot find the server {host:?}. Check its address, and whether this computer is \
             online"
        )
    })?;
    Ok((first, name))
}

#[cfg(test)]
mod tests {
    use super::{full_name, resolve};

    /// Otherwise the key would be new again.
    #[test]
    fn a_server_has_one_name_however_it_was_written() {
        for (written, name) in [
            ("127.0.0.1", "127.0.0.1:27500"),
            ("127.0.0.1:27500", "127.0.0.1:27500"),
            ("127.0.0.1:5", "127.0.0.1:5"),
            ("::1", "[::1]:27500"),
            ("[::1]:27500", "[::1]:27500"),
            ("[0:0::1]:5", "[0:0::1]:5"),
            ("LocalHost", "localhost:27500"),
        ] {
            assert_eq!(full_name(&format!("{written}#ab"), 27500), name);
            assert_eq!(resolve(written, 27500).unwrap().1, name);
        }
    }

    #[test]
    fn a_wrong_address_is_explained() {
        let error = resolve("127.0.0.1:99999", 27500).unwrap_err();
        assert_eq!(
            error.to_string(),
            "cannot find the server \"127.0.0.1:99999\". Check its address, and whether this \
             computer is online"
        );
    }
}
