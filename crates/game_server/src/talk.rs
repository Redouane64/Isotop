// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What players are called, what they write, and what logic sends to them. The engine
//! doesn't decide who gets a text: without logic that sends it on, nobody does.

use crate::abuse::Dropped;
use crate::mutes::Someone;
use crate::replaying::WATCHER;
use crate::{Player, Server};
use game_shared::TICKS_PER_SECOND;
use game_shared::protocol::*;
use net_api::MAX_PACKET;
use net_api::limit::{Allowance, Rate};
use recordings::Event;
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::time::Duration;
use world::{Listed, PlayerId, PlayerName, Said};

/// Ticks after which something comes again that the client has not confirmed.
pub const REPEAT: u32 = TICKS_PER_SECOND / 5;
/// Bytes of `ToClient::Talked` and `ToClient::Rows` before the first text or row.
pub const HEAD: usize = 22;
/// Texts that wait for one player. After that, the oldest is lost.
const MAX_WAITING: usize = 64;
/// How often logic learns how long packets take.
const LISTED: u32 = TICKS_PER_SECOND / 4;
/// Packets of one player. A real client sends 5 per second, and one for what arrives.
const PACKETS: Rate = Rate {
    burst: 60.0,
    per_second: 40.0,
};
/// Texts of one player. Those above it are not lost: the client repeats them. Whoever joins
/// can only write one at first, or joining again and again would allow more.
const TEXTS: Rate = Rate {
    burst: 5.0,
    per_second: 1.0,
};

/// The texts from and for one player.
#[derive(Clone)]
pub struct Talk {
    /// Of the last thing that the player asked for. Those with a lower number are old.
    asked: u32,
    packets: Allowance,
    texts: Allowance,
    /// Not confirmed, oldest first.
    waiting: VecDeque<TalkLine>,
    /// The number of the last one that was ever added.
    last: u32,
    /// The number of the last one that was sent, and at which tick.
    sent: (u32, u32),
}

impl Talk {
    pub fn new(now: Duration) -> Self {
        let mut texts = Allowance::new(TEXTS, now);
        texts.spend(TEXTS.burst - 1.0);
        Self {
            asked: 0,
            packets: Allowance::new(PACKETS, now),
            texts,
            waiting: VecDeque::new(),
            last: 0,
            sent: (0, 0),
        }
    }

    pub fn asked(&self) -> u32 {
        self.asked
    }

    /// Goes on with the same texts on another map, where ticks start anew.
    pub fn unpack(self) -> Self {
        Self {
            sent: (0, 0),
            ..self
        }
    }

    fn add(&mut self, line: TalkLine) {
        if self.waiting.len() == MAX_WAITING {
            self.waiting.pop_front();
        }
        self.waiting.push_back(line);
        self.last += 1;
    }

    /// The number of the oldest that waits, or of the next one.
    fn first(&self) -> u32 {
        self.last + 1 - self.waiting.len() as u32
    }

    /// The client got all up to this one. It can say any number.
    fn confirm(&mut self, heard: u32) {
        if heard <= self.last {
            let count = (heard + 1).saturating_sub(self.first());
            self.waiting.drain(..count as usize);
        }
    }

    /// The number of the first and the texts to send at this tick: those that nobody sent
    /// yet at once, and all again after a while. It always begins with the oldest, or the
    /// client would take it for lost.
    pub fn news(&self, tick: u32) -> Option<(u32, Vec<TalkLine>)> {
        let mut room = MAX_PACKET - HEAD;
        let fits = |line: &&TalkLine| {
            let left = room.checked_sub(line.size());
            room = left.unwrap_or(0);
            left.is_some()
        };
        let lines = self.waiting.iter().take(MAX_TALK_TEXTS);
        let count = lines.take_while(fits).count();
        let (sent, at) = self.sent;
        let first = self.first();
        let is_due = first + count as u32 > sent + 1 || tick.wrapping_sub(at) >= REPEAT;
        let lines = self.waiting.iter().take(count).cloned();
        (count > 0 && is_due).then(|| (first, lines.collect()))
    }

    pub fn sent(&mut self, first: u32, count: usize, tick: u32) {
        self.sent = (first + count as u32 - 1, tick);
    }
}

/// Someone who has left, but whose texts may still arrive.
pub struct Gone {
    pub who: Someone,
    /// As logic knew them, if that was on this map.
    pub id: Option<PlayerId>,
    pub name: PlayerName,
    /// The last number that anyone had then. Whoever came after them can be the same person.
    pub numbered: u32,
}

/// The wanted name, or almost if it is taken. Small and capital letters don't make a
/// difference that people would see.
pub fn free_name(wanted: Option<PlayerName>, taken: &[&PlayerName]) -> PlayerName {
    let taken: Vec<String> = taken.iter().map(|n| n.as_str().to_lowercase()).collect();
    let is_free = |name: &PlayerName| !taken.contains(&name.as_str().to_lowercase());
    let base = wanted.as_ref().map_or("Player", PlayerName::as_str);
    let mut number = if wanted.is_some() { 2 } else { 1 };
    if let Some(name) = wanted.clone().filter(is_free) {
        return name;
    }
    loop {
        let end = format!(" {number}");
        let start = base.floor_char_boundary(PlayerName::MAX_BYTES - end.len());
        let name = PlayerName::new(&format!("{}{end}", &base[..start]));
        if let Some(name) = name.filter(is_free) {
            return name;
        }
        number += 1;
    }
}

impl Player {
    pub(crate) fn someone(&self) -> Someone {
        Someone {
            number: self.number,
            address: self.address,
        }
    }
}

impl Server {
    /// Everyone who plays, or is on the way to this map.
    pub(crate) fn present(&self) -> Vec<Someone> {
        let players = self.players.iter().flatten().map(Player::someone);
        let coming = self.luggage.iter().map(|luggage| luggage.owner.who);
        players.chain(coming).collect()
    }

    /// As [`free_name`], among those who play or are on the way to this map.
    pub(crate) fn free_name(&self, wanted: Option<PlayerName>) -> PlayerName {
        let players = self.players.iter().flatten().map(|player| &player.name);
        let coming = self.luggage.iter().map(|luggage| &luggage.owner.name);
        let taken: Vec<&PlayerName> = players.chain(coming).collect();
        free_name(wanted, &taken)
    }

    /// What a player writes, and what they say that they got.
    pub(crate) fn talk(
        &mut self,
        from: SocketAddr,
        session: u64,
        [heard, listed]: [u32; 2],
        ask: Option<(u32, TalkAsk)>,
    ) -> Result<(), Dropped> {
        let index = self.find(from, session)?;
        let Some(player) = &mut self.players[index] else {
            return Err(Dropped::Unknown);
        };
        if !player.talk.packets.take(PACKETS, self.now) {
            return Err(Dropped::Excessive);
        }
        player.talk.confirm(heard);
        player.rows.confirm(listed);
        let Some((number, ask)) = ask else {
            return Ok(());
        };
        if number < player.talk.asked {
            return Ok(()); // An old packet.
        }
        let who = player.someone();
        if number > player.talk.asked {
            if matches!(ask, TalkAsk::Say { .. }) && !player.talk.texts.take(TEXTS, self.now) {
                return Ok(()); // It comes again.
            }
            player.talk.asked = number;
            self.take_ask(who, ask);
        }
        self.confirm_ask(index);
        Ok(())
    }

    fn take_ask(&mut self, by: Someone, ask: TalkAsk) {
        match ask {
            TalkAsk::Say { channel, text } => {
                // Whoever is muted isn't told, or they would only try something else.
                if !self.moderation.mutes.is_muted(by) {
                    let players = self.players.iter().enumerate();
                    let mut players = players.filter_map(|(place, p)| Some((place, p.as_ref()?)));
                    let author = players.find(|(_, p)| p.number == by.number);
                    let Some((place, player)) = author.map(|(place, p)| (place, p.id)) else {
                        return;
                    };
                    self.recorder.say(Some(place), &channel, &text);
                    self.has_said = true;
                    self.world.add_said(Said {
                        player,
                        channel,
                        text,
                    });
                }
            }
            TalkAsk::Mute { player, is_muted } => {
                let mut players = self.players.iter().flatten().map(Player::someone);
                let here = players.find(|who| who.number == player);
                let gone = self.gone_ones().find(|gone| gone.who.number == player);
                let known = here.or(gone.map(|gone| gone.who));
                let Some(someone) = known.filter(|_| player != by.number) else {
                    return;
                };
                let mut present = self.present();
                if let Some(gone) = gone.filter(|_| here.is_none()) {
                    present.retain(|p| p.number <= gone.numbered || p.number == by.number);
                }
                let mutes = &mut self.moderation.mutes;
                mutes.set_by(by.address, someone, is_muted, &present);
            }
        }
    }

    /// At once, because the client waits for it before it asks for the next thing.
    fn confirm_ask(&mut self, index: usize) {
        let Some(player) = &mut self.players[index] else {
            return;
        };
        let message = ToClient::Talked {
            session: player.session,
            asked: player.talk.asked,
            first: player.talk.first(),
            lines: Vec::new(),
        };
        player.outbox.count(&message, self.now);
        let (address, packet) = player.pack(message);
        self.send_packet(address, &packet);
    }

    /// Someone who plays, or has left lately.
    fn author(&self, id: PlayerId) -> Option<(Someone, &PlayerName)> {
        let mut present = self.players.iter().flatten();
        let mut gone = self.left.iter().filter(|gone| gone.id == Some(id));
        let present = present.find(|player| player.id == id);
        let present = present.map(|player| (player.someone(), &player.name));
        present.or_else(|| gone.next().map(|gone| (gone.who, &gone.name)))
    }

    /// Those who have left lately, or are on the way to this map.
    fn gone_ones(&self) -> impl Iterator<Item = &Gone> {
        let coming = self.luggage.iter().map(|luggage| &luggage.owner);
        self.left.iter().chain(coming)
    }

    /// Remembers who wrote what may still be on its way.
    pub(crate) fn remember(&mut self, gone: Gone) {
        if self.left.len() == MAX_PLAYERS {
            self.left.pop_front();
        }
        self.left.push_back(gone);
    }

    /// Tells logic what players are called, before it sees someone new.
    pub(crate) fn list_players(&mut self) {
        let is_time = self.tick.is_multiple_of(LISTED);
        for (place, player) in self.players.iter_mut().enumerate() {
            let Some(player) = player else { continue };
            if is_time || self.world.listed(player.id).is_none() {
                let delay = player.delay.seconds();
                // In a replay, the recording says it.
                let delay = (delay * 1000.0) as u16;
                if self.replay.is_none() && delay != player.listed_delay {
                    player.listed_delay = delay;
                    self.recorder.add(|| Event::Delay {
                        place: place as u8,
                        delay,
                    });
                }
                let listed = Listed {
                    name: player.name.clone(),
                    delay: f32::from(player.listed_delay) / 1000.0,
                };
                self.world.set_listed(player.id, listed);
            }
        }
    }

    /// Gives what logic sent in this tick to those whom it chose.
    pub(crate) fn hand_out_texts(&mut self) {
        for sent in self.world.take_sent() {
            let author = match sent.from.map(|id| self.author(id)) {
                // It must not look as if the game itself had said it.
                Some(None) => continue,
                Some(Some((who, name))) => Some((who, name.clone())),
                None => None,
            };
            let mutes = &self.moderation.mutes;
            if author.as_ref().is_some_and(|(who, _)| mutes.is_muted(*who)) {
                continue;
            }
            let line = TalkLine {
                from: author.as_ref().map(|(who, name)| Author {
                    number: who.number,
                    name: name.clone(),
                }),
                channel: sent.channel,
                text: sent.text,
            };
            let players = self.players.iter_mut().flatten();
            let players = players.map(|p| (Some(p.id), p.address, &mut p.talk));
            // Logic can't know of those who are still on the way to this map.
            let coming = self.luggage.iter_mut();
            let coming = coming.map(|l| (None, l.owner.who.address, &mut l.talk));
            for (id, by, talk) in players.chain(coming) {
                let is_meant = match &sent.to {
                    Some(to) => id.is_some_and(|id| to.contains(&id)),
                    None => true,
                };
                let is_muted = author
                    .as_ref()
                    .is_some_and(|(who, _)| mutes.is_muted_by(by, *who));
                if is_meant && !is_muted {
                    talk.add(line.clone());
                }
            }
        }
    }

    /// Finds out what changed for each player in what they know about the others.
    pub(crate) fn look_at_rows(&mut self) {
        let world = &self.world;
        let rows = self.players.iter().map(|player| {
            let player = player.as_ref().filter(|player| player.id != WATCHER)?;
            let row = Row {
                number: player.number,
                name: player.name.clone(),
                is_you: false,
                is_muted: false,
                columns: world.columns(player.id).cloned().unwrap_or_default(),
            };
            Some((player.someone(), row))
        });
        let rows: Vec<Option<(Someone, Row)>> = rows.collect();
        let mutes = &self.moderation.mutes;
        for player in self.players.iter_mut().flatten() {
            for (place, row) in rows.iter().enumerate() {
                let who = row.as_ref().map(|(who, _)| *who);
                let is_you = who.is_some_and(|who| who.number == player.number);
                let is_muted = who.is_some_and(|who| mutes.is_muted_by(player.address, who));
                let row = row.as_ref().map(|(_, row)| row);
                player.rows.set(place, row, is_you, is_muted);
            }
        }
    }

    /// As in `ToClient::Delays`.
    pub(crate) fn delays(&self) -> Vec<(u8, u16)> {
        let players = self.players.iter().enumerate();
        let delays = players.filter_map(|(place, player)| {
            let delay = player.as_ref()?.delay.get()?;
            Some((place as u8, delay.as_millis() as u16))
        });
        delays.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use world::{Channel, TalkText};

    fn name(text: &str) -> PlayerName {
        PlayerName::new(text).unwrap()
    }

    #[test]
    fn nobody_gets_a_name_that_is_taken() {
        let long = "é".repeat(PlayerName::MAX_BYTES / 2);
        for (wanted, taken, expected) in [
            (Some("Anna"), &["Ann"][..], "Anna"),
            (Some("ANNA"), &["Anna", "anna 2"], "ANNA 3"),
            (Some("ÉVA"), &["Éva"], "ÉVA 2"),
            (Some(&long), &[&long], &format!("{} 2", "é".repeat(15))),
            (None, &[], "Player 1"),
            (None, &["player 1", "Player 3"], "Player 2"),
            (Some("Player"), &[], "Player"),
        ] {
            let taken: Vec<PlayerName> = taken.iter().map(|n| name(n)).collect();
            let taken: Vec<&PlayerName> = taken.iter().collect();
            let free = free_name(wanted.map(name), &taken);
            assert_eq!(free.as_str(), expected);
        }
    }

    #[test]
    fn the_longest_texts_fit_and_the_oldest_is_lost() {
        let mut talk = Talk::new(Duration::ZERO);
        let line = TalkLine {
            from: Some(Author {
                number: 1,
                name: name(&"n".repeat(PlayerName::MAX_BYTES)),
            }),
            channel: Channel::new(&"c".repeat(Channel::MAX_BYTES)).unwrap(),
            text: TalkText::new(&"t".repeat(TalkText::MAX_BYTES)).unwrap(),
        };
        for _ in 0..MAX_WAITING + 6 {
            talk.add(line.clone());
        }
        assert_eq!(talk.waiting.len(), MAX_WAITING);
        let (first, lines) = talk.news(1).unwrap();
        assert_eq!(first, 7);
        talk.sent(first, lines.len(), 1);
        let size = |lines| {
            let message = ToClient::Talked {
                session: 1,
                asked: 1,
                first,
                lines,
            };
            message.encode().len()
        };
        assert_eq!(size(Vec::new()), HEAD);
        assert!(size(lines.clone()) <= MAX_PACKET && lines.len() == 4);
        assert!(talk.news(2).is_none() && talk.news(1 + REPEAT).is_some());
        // A client can say anything.
        talk.confirm(u32::MAX);
        talk.confirm(3);
        assert_eq!(talk.first(), 7);
        talk.confirm(10);
        assert_eq!(talk.news(2).unwrap().0, 11);
        talk.confirm(70);
        assert_eq!((talk.waiting.len(), talk.first()), (0, 71));
        assert!(talk.news(99).is_none());
    }
}
