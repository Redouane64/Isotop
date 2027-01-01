// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What whoever runs the server can do about players: see who they are, tell them
//! something, and keep them out.

use crate::mutes::Mutes;
use crate::passwords::{Checked, Password};
use crate::{ALL_JOINS, JOINS, Player, Server};
use game_shared::health::Health;
use game_shared::protocol::{Farewell, MAX_PASSWORD, MAX_PLAYERS, MAX_SERVER_NAME, Refusal};
use net_api::limit::{Limit, owner};
use std::collections::BTreeMap;
use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, SystemTime};
use world::{Effect, PlayerName};

/// How long a message for everyone can be read.
const SAID_SECONDS: f32 = 10.0;

/// This stays when the map changes.
pub(crate) struct Moderation {
    password: Password,
    /// By owner, and until when if not forever.
    bans: BTreeMap<IpAddr, Option<SystemTime>>,
    /// `None` for the usual number.
    pub places_per_address: Option<usize>,
    pub mutes: Mutes,
    /// For the next tick.
    said: Vec<Effect>,
}

/// Keeps everyone with this IPv4 address out, or with the same first half of an IPv6
/// address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ban {
    pub address: IpAddr,
    /// `None` is forever.
    pub until: Option<SystemTime>,
}

/// Programs on this computer can't be banned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BanError;

impl fmt::Display for BanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("this address is the server's own computer, which can't be banned")
    }
}

impl std::error::Error for BanError {}

/// Why something can't be the name or password of a server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextError {
    Empty,
    /// It can have only so many bytes.
    TooLong(usize),
    ControlCharacter,
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("it is empty"),
            Self::TooLong(max) => write!(f, "it is longer than {max} bytes"),
            Self::ControlCharacter => f.write_str("it has a control character, such as a tab"),
        }
    }
}

impl std::error::Error for TextError {}

fn check_text(text: &str, max: usize) -> Result<(), TextError> {
    if text.len() > max {
        return Err(TextError::TooLong(max));
    }
    match text.contains(char::is_control) {
        true => Err(TextError::ControlCharacter),
        false => Ok(()),
    }
}

/// A player, for whoever runs the server. The address and the name are personal data: never
/// log them.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerInfo {
    /// As in the log. Someone else can get it once this player has left.
    pub number: usize,
    pub address: SocketAddr,
    pub name: PlayerName,
    /// By [`Server::mute`].
    pub is_muted: bool,
    /// How long packets take to them and back. `None` until it is known.
    pub delay: Option<Duration>,
    /// How good their connection is, as they see it too.
    pub health: Health,
    /// How long they have been on this map.
    pub playing: Duration,
    /// How long nothing was heard from them.
    pub silent: Duration,
}

impl Moderation {
    /// Nobody else must know the key.
    pub fn new(key: [u8; 16]) -> Self {
        Self {
            password: Password::new("players", key),
            bans: BTreeMap::new(),
            places_per_address: None,
            mutes: Mutes::default(),
            said: Vec::new(),
        }
    }

    pub fn has_password(&self) -> bool {
        self.password.is_set()
    }
}

fn is_loopback(address: IpAddr) -> bool {
    address.to_canonical().is_loopback()
}

impl Server {
    /// What the server is called, for people. Players learn it when they join.
    pub fn set_name(&mut self, name: String) -> Result<(), TextError> {
        check_text(&name, MAX_SERVER_NAME)?;
        self.name = name;
        Ok(())
    }

    /// What players need to join from now on, or `None` if anyone can. Whoever is already
    /// in stays.
    pub fn set_password(&mut self, password: Option<&str>) -> Result<(), TextError> {
        if let Some(password) = password {
            check_text(password, MAX_PASSWORD)?;
            if password.is_empty() {
                return Err(TextError::Empty);
            }
        }
        self.moderation.password.set(password);
        Ok(())
    }

    /// How many players can join from one address, for a school or a party where all share
    /// one. `None` is half of the places, but at least 4. The limits on how often an
    /// address can join and connect grow with it.
    pub fn set_places_per_address(&mut self, places: Option<usize>) {
        let places = places.map(|places| places.clamp(1, MAX_PLAYERS));
        let more = places.unwrap_or(0);
        self.moderation.places_per_address = places;
        self.joins = Limit::new(JOINS.with_room_for(more), ALL_JOINS);
        self.transport.make_room(more);
    }

    /// Everyone who plays, by number.
    pub fn player_list(&self) -> Vec<PlayerInfo> {
        let players = self.players.iter().enumerate();
        let players = players.filter_map(|(number, player)| {
            let player = player.as_ref()?;
            Some(PlayerInfo {
                number,
                address: player.address,
                name: player.name.clone(),
                is_muted: self.moderation.mutes.is_muted(player.someone()),
                delay: player.delay.get(),
                health: player.health(),
                playing: self.now.saturating_sub(player.joined),
                silent: self.now.saturating_sub(player.last_heard),
            })
        });
        players.collect()
    }

    /// Ends the game of the player with this number. They can join again. Returns whether
    /// there was one.
    pub fn kick(&mut self, number: usize) -> bool {
        let is_there = self.players.get(number).is_some_and(Option::is_some);
        if is_there {
            self.dismiss(number, Farewell::Kicked);
        }
        is_there
    }

    /// Lets nobody hear what the player with this number writes, or everyone again. It also
    /// holds for those who join later from their address, and stays when they come back or the
    /// map changes, but not when the server stops. Returns whether there was such a player.
    pub fn mute(&mut self, number: usize, is_muted: bool) -> bool {
        let player = self.players.get(number).and_then(Option::as_ref);
        let Some(player) = player.map(Player::someone) else {
            return false;
        };
        let present = self.present();
        self.moderation.mutes.set(player, is_muted, &present);
        tracing::info!(player = number, is_muted, "muted a player");
        true
    }

    /// Keeps an address out, until a time if this is not forever. It takes the place of
    /// an earlier ban. Returns how many players had to leave.
    pub fn ban(&mut self, ban: Ban) -> Result<usize, BanError> {
        if is_loopback(ban.address) {
            return Err(BanError);
        }
        self.moderation.bans.insert(owner(ban.address), ban.until);
        let players = self.dismiss_banned();
        tracing::info!(players, "banned an address");
        Ok(players)
    }

    /// Returns whether the address was banned.
    pub fn unban(&mut self, address: IpAddr) -> bool {
        let was_banned = self.is_banned(address);
        self.moderation.bans.remove(&owner(address));
        was_banned
    }

    /// Takes the place of all bans, such as with those that the program kept in a file. If
    /// one is impossible, nothing changes.
    pub fn set_bans(&mut self, bans: Vec<Ban>) -> Result<(), BanError> {
        if bans.iter().any(|ban| is_loopback(ban.address)) {
            return Err(BanError);
        }
        let bans = bans.iter().map(|ban| (owner(ban.address), ban.until));
        self.moderation.bans = bans.collect();
        self.dismiss_banned();
        Ok(())
    }

    /// All bans that have not ended, with the first address of those that each keeps out.
    pub fn bans(&self) -> Vec<Ban> {
        let bans = self.moderation.bans.iter();
        let bans = bans.map(|(&address, &until)| Ban { address, until });
        bans.filter(Ban::is_on).collect()
    }

    /// Shows a line of text to everyone for some seconds.
    pub fn say(&mut self, text: &str) -> Result<(), String> {
        let message = Effect::message(text, SAID_SECONDS)?;
        self.moderation.said.push(message);
        Ok(())
    }

    /// Between two steps, the world would forget it at once.
    pub(crate) fn show_said(&mut self) {
        for message in self.moderation.said.drain(..) {
            self.world.show(message, None);
        }
    }

    /// Why someone with a confirmed address can't have a place, whether one is free or not.
    pub(crate) fn turns_away(&mut self, who: (SocketAddr, u64), password: &str) -> Option<Refusal> {
        if self.is_banned(who.0.ip()) {
            return Some(Refusal::Banned);
        }
        let needed = &mut self.moderation.password;
        if needed.is_set() && password.is_empty() {
            return Some(Refusal::Password);
        }
        match needed.check(password, who, self.now) {
            Checked::Right => None,
            Checked::Wrong => Some(Refusal::WrongPassword),
            Checked::Wait => Some(Refusal::Wait),
        }
    }

    pub(crate) fn is_banned(&self, address: IpAddr) -> bool {
        let address = address.to_canonical();
        // `::1` has the same first half as other addresses.
        let until = self.moderation.bans.get(&owner(address));
        let ban = until.map(|&until| Ban { address, until });
        ban.is_some_and(|ban| ban.is_on()) && !is_loopback(address)
    }

    fn dismiss_banned(&mut self) -> usize {
        let players = self.player_list().into_iter();
        let banned = players.filter(|player| self.is_banned(player.address.ip()));
        let banned: Vec<usize> = banned.map(|player| player.number).collect();
        for &number in &banned {
            self.dismiss(number, Farewell::Banned);
        }
        banned.len()
    }
}

impl Ban {
    fn is_on(&self) -> bool {
        self.until.is_none_or(|end| end > SystemTime::now())
    }
}
