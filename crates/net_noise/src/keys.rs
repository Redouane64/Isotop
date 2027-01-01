// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The server's key, and which keys a player trusts.

use crate::random;
use net_api::{Server, Untrusted};
use sha2::{Digest, Sha256};
use snow::params::DHChoice;
use snow::resolvers::{CryptoResolver, DefaultResolver};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

const KEY_FILE: &str = "server.key";
const KNOWN_FILE: &str = "known-servers";
/// Bytes, enough for thousands of known servers.
const MAX_FILE: u64 = 1 << 20;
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
        let text = match File::open(&path).and_then(read) {
            Ok(text) if !text.is_empty() => text,
            // Also if another server is just writing it.
            _ => Self::create(&path).map_err(explain)?,
        };
        #[cfg(unix)]
        if fs::metadata(&path)
            .is_ok_and(|m| std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o077 != 0)
        {
            tracing::warn!("other users of this computer may read server.key, try chmod 600");
        }
        Self::parse(&text).ok_or_else(|| {
            explain(io::Error::new(
                ErrorKind::InvalidData,
                "it is damaged. Without the file, the server makes a new key, \
                 and players are warned about that",
            ))
        })
    }

    /// Writes a new key, unless there is one, perhaps from another server that
    /// starts at the same time. Returns what the file then holds.
    fn create(path: &Path) -> io::Result<String> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(path)?;
        // Not every file system has locks, and the server can do without.
        let _ = file.lock();
        let mut text = read(&file)?;
        if text.is_empty() {
            text = format!("{}\n", hex(&Self::random()?.0));
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            tracing::info!("made a new key for this server");
        }
        Ok(text)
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
        if server.must_be_known && expected.is_none() && remembered.is_none() {
            return Err(io::Error::other(Untrusted(format!(
                "{} is not a known server, so it may be a false one. Add # and the \
                 fingerprint of its key to the address. The server logs the fingerprint \
                 when it starts",
                server.name
            ))));
        }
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

/// Refuses a file that cannot be one of these, before it fills the memory.
fn read(file: impl Read) -> io::Result<String> {
    let mut text = String::new();
    let size = file.take(MAX_FILE + 1).read_to_string(&mut text)?;
    match size as u64 > MAX_FILE {
        true => Err(io::Error::other("it is too large")),
        false => Ok(text),
    }
}

/// Each line has a fingerprint, a space and the name of a server.
fn read_known(file: &Path) -> io::Result<String> {
    match File::open(file).and_then(read) {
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
