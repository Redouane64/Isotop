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

/// The address of a server with its port, and without the fingerprint of its key. It is the
/// same however the person wrote it. Accepts `name`, `name:port`, `1.2.3.4:port`, `::1`
/// and `[::1]:port`. Anything else stays wrong.
pub fn full_name(server: &str, port: u16) -> String {
    let host = server.split_once('#').map_or(server, |(host, _)| host);
    if let Ok(address) = host.parse::<SocketAddr>() {
        return address.to_string();
    }
    match host.parse::<IpAddr>() {
        Ok(address) => SocketAddr::new(address, port).to_string(),
        Err(_) if host.contains(':') => host.to_lowercase(),
        Err(_) => format!("{host}:{port}").to_lowercase(),
    }
}

/// Where to reach it, and its [`full_name`].
fn resolve(host: &str, port: u16) -> Result<(SocketAddr, String), Box<dyn Error>> {
    let name = full_name(host, port);
    let found = name.to_socket_addrs();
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
    use super::resolve;

    /// Otherwise the key would be new again.
    #[test]
    fn a_server_has_one_name_however_it_was_written() {
        for (written, name) in [
            ("127.0.0.1", "127.0.0.1:27500"),
            ("127.0.0.1:27500", "127.0.0.1:27500"),
            ("127.0.0.1:5", "127.0.0.1:5"),
            ("::1", "[::1]:27500"),
            ("[::1]:27500", "[::1]:27500"),
            ("LocalHost", "localhost:27500"),
        ] {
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
