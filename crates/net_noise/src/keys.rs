// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The server's key, and which keys a player trusts.

use crate::random;
use net_api::{Server, Untrusted};
use sha2::{Digest, Sha256};
use snow::params::DHChoice;
use snow::resolvers::{CryptoResolver, DefaultResolver};
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

const KEY_FILE: &str = "server.key";
const KNOWN_FILE: &str = "known-servers";
/// Bytes. Finding another key with the same start takes 2^128 attempts.
const FINGERPRINT_SIZE: usize = 16;

/// Whoever has it can pretend to be this server. It has no `Debug`, so that it
/// cannot end up in a log.
pub struct ServerKey([u8; 32]);

impl ServerKey {
    pub fn random() -> io::Result<Self> {
        Ok(Self(random()?))
    }

    /// Reads the key in this folder, or makes one if there is none.
    pub fn load(folder: &Path) -> io::Result<Self> {
        let path = folder.join(KEY_FILE);
        let explain = |e: io::Error| {
            let message = format!("cannot use the server's key in {}: {e}", path.display());
            io::Error::new(e.kind(), message)
        };
        match fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text).ok_or_else(|| {
                explain(io::Error::new(
                    ErrorKind::InvalidData,
                    "it is damaged. Without the file, the server makes a new key, \
                     and players are warned about that",
                ))
            }),
            Err(e) if e.kind() == ErrorKind::NotFound => {
                let key = Self::random()?;
                key.save(&path).map_err(explain)?;
                Ok(key)
            }
            Err(e) => Err(explain(e)),
        }
    }

    fn parse(text: &str) -> Option<Self> {
        let (pairs, []) = text.trim_end().as_bytes().as_chunks::<2>() else {
            return None;
        };
        let mut key = [0; 32];
        if pairs.len() != key.len() {
            return None;
        }
        for (byte, pair) in key.iter_mut().zip(pairs) {
            let [high, low] = pair.map(|d| char::from(d).to_digit(16));
            *byte = (high? << 4 | low?) as u8;
        }
        Some(Self(key))
    }

    fn save(&self, path: &Path) -> io::Result<()> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(path)?;
        file.write_all(format!("{}\n", hex(&self.0)).as_bytes())?;
        file.sync_all()
    }

    pub(crate) fn private(&self) -> &[u8] {
        &self.0
    }

    /// Recognises the public half of the key.
    pub fn fingerprint(&self) -> String {
        let curve = DefaultResolver.resolve_dh(&DHChoice::Curve25519);
        let mut curve = curve.expect("the feature is on");
        curve.set(&self.0);
        fingerprint(curve.pubkey())
    }
}

pub fn fingerprint(public_key: &[u8]) -> String {
    hex(&Sha256::digest(public_key)[..FINGERPRINT_SIZE])
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Decides whether a key is that of the server the player wants.
pub struct Trust {
    name: String,
    /// From the address.
    expected: Option<String>,
    /// From the last time.
    remembered: Option<String>,
    file: Option<PathBuf>,
}

impl Trust {
    pub fn new(server: &Server) -> io::Result<Self> {
        let expected = server.fingerprint.map(str::to_ascii_lowercase);
        let is_valid = |f: &String| {
            f.len() == 2 * FINGERPRINT_SIZE && f.bytes().all(|b| b.is_ascii_hexdigit())
        };
        if !expected.iter().all(is_valid) {
            let digits = 2 * FINGERPRINT_SIZE;
            let message = format!("a server's fingerprint has {digits} characters, 0-9 and a-f");
            return Err(io::Error::new(ErrorKind::InvalidInput, message));
        }
        let file = server.folder.map(|folder| folder.join(KNOWN_FILE));
        let known = file.as_deref().map(read_known).transpose()?;
        let known = known.unwrap_or_default();
        let remembered = known
            .lines()
            .find_map(|line| fingerprint_of(line, server.name));
        Ok(Self {
            name: server.name.into(),
            expected,
            remembered: remembered.map(String::from),
            file,
        })
    }

    /// Remembers the key if it is the right one, or the first.
    pub fn check(&self, shown: &str) -> io::Result<()> {
        let refuse = |why: String| Err(io::Error::other(Untrusted(why)));
        match (&self.expected, &self.remembered) {
            (Some(expected), _) if expected != shown => {
                return refuse(format!(
                    "this may be a false server: the fingerprint of its key is {shown}, \
                     not the one in the address"
                ));
            }
            (None, Some(remembered)) if remembered != shown => {
                return refuse(format!(
                    "this may be a false server: its key is not the same as last time. \
                     If whoever runs it says that they changed the key, and that its \
                     fingerprint is {shown}, add #{shown} to the address"
                ));
            }
            _ => {}
        }
        if self.remembered.as_deref() == Some(shown) {
            return Ok(());
        }
        let Some(file) = &self.file else {
            tracing::warn!("the server's key cannot be remembered without a user folder");
            return Ok(());
        };
        if self.expected.is_none() {
            tracing::info!(fingerprint = shown, "first time on this server");
        }
        if let Err(error) = self.remember(file, shown) {
            tracing::warn!(%error, "the server's key could not be remembered");
        }
        Ok(())
    }

    fn remember(&self, file: &Path, shown: &str) -> io::Result<()> {
        // Another game may have added a server since.
        let known = read_known(file)?;
        let others = known
            .lines()
            .filter(|l| fingerprint_of(l, &self.name).is_none());
        let mut text: String = others.map(|line| format!("{line}\n")).collect();
        text += &format!("{shown} {}\n", self.name);
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        // In one step, or a crash could lose all of them.
        let new = file.with_extension(format!("new-{}", std::process::id()));
        fs::write(&new, text)?;
        fs::rename(new, file)
    }
}

/// Each line has a fingerprint, a space and the name of a server.
fn read_known(file: &Path) -> io::Result<String> {
    match fs::read_to_string(file) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(String::new()),
        result => result.map_err(|e| {
            let message = format!("cannot read the known servers in {}: {e}", file.display());
            io::Error::new(e.kind(), message)
        }),
    }
}

fn fingerprint_of<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let (fingerprint, server) = line.split_once(' ')?;
    (server == name).then_some(fingerprint)
}
