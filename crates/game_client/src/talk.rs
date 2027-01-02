// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What players write to each other and who plays, as the server tells of them. Packets get
//! lost, so the server repeats its part until this client says that it got it, and this
//! client repeats what its player asks for.

use game_shared::protocol::*;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;
use world::{HeardText, ListedPlayer};

/// How many texts to keep for the scripts and menus of the game.
const KEPT: usize = 200;
/// What the player asked for and the server has not taken yet.
const MAX_ASKS: usize = 8;
/// How long to wait for the server to take it before asking again.
const REPEAT_ASK: Duration = Duration::from_millis(200);

#[derive(Clone, Default)]
pub struct Talk {
    /// Scripts read both in every frame, and can keep them for a while.
    heard: Arc<Vec<HeardText>>,
    /// How many came before those in `heard`.
    forgotten: u64,
    /// The numbers of everyone who is muted, also of those who left and whose texts are
    /// still in `heard`.
    muted: Arc<Vec<u32>>,
    players: Arc<Vec<ListedPlayer>>,
    /// The number of the last text that arrived.
    last_text: u32,
    /// By place. The protocol has no more than [`MAX_PLAYERS`] places.
    rows: BTreeMap<u8, Row>,
    /// Up to which change `rows` is known.
    listed: u32,
    /// By place, in milliseconds. They can arrive before the row of a new player.
    delays: BTreeMap<u8, u16>,
    /// The tick of `delays`.
    delays_from: u32,
    /// `players` is older than what it is made of.
    is_old: bool,
    /// The server waits to hear what arrived.
    must_confirm: bool,
    /// Oldest first. The next one is sent once the server took the first one.
    asks: VecDeque<TalkAsk>,
    /// How many of them the server took.
    taken: u32,
    next_send: Duration,
}

/// What a player takes along when they join the same server again for its next map.
#[derive(Clone)]
pub struct Past {
    /// By this, the server knows them again.
    pub(crate) session: u64,
    pub(crate) talk: Talk,
}

impl Talk {
    /// On the next map, if the server still knows what this player heard and asked for. Who
    /// plays there comes anew.
    pub fn go_on(self) -> Self {
        Self {
            heard: self.heard,
            forgotten: self.forgotten,
            muted: self.muted,
            last_text: self.last_text,
            asks: self.asks,
            taken: self.taken,
            ..Self::default()
        }
    }

    /// Each text has the next number after the one before. The server drops the oldest if
    /// there are too many, so some numbers may never come.
    pub fn hear(&mut self, now: Duration, asked: u32, first: u32, lines: Vec<TalkLine>) {
        if asked > self.taken && self.asks.pop_front().is_some() {
            self.taken += 1;
            self.next_send = now;
        }
        // Without texts, the packet only answers what was asked. An answer to that would
        // never end.
        self.must_confirm |= !lines.is_empty();
        let numbers = (0..).map_while(|i| first.checked_add(i));
        let last = self.last_text;
        let mut news = numbers
            .zip(lines)
            .filter(|(number, _)| *number > last)
            .peekable();
        if news.peek().is_none() {
            return;
        }
        let heard = Arc::make_mut(&mut self.heard);
        for (number, line) in news {
            self.last_text = number;
            heard.push(HeardText {
                from: line.from.map(|author| (author.number, author.name)),
                channel: line.channel,
                text: line.text,
                at: now,
            });
        }
        let old = heard.len().saturating_sub(KEPT);
        heard.drain(..old);
        self.forgotten += old as u64;
    }

    /// What changed about those who play since `after`.
    pub fn list(&mut self, after: u32, upto: u32, rows: Vec<(u8, Option<Row>)>) {
        // Also if nothing is new: the server may not know that, or what is missing.
        self.must_confirm = true;
        if after > self.listed || upto <= self.listed {
            return;
        }
        self.listed = upto;
        self.is_old = true;
        for (place, row) in rows {
            let number = row.as_ref().map(|row| row.number);
            if let Some(row) = &row {
                self.set_muted(row.number, row.is_muted);
            }
            let before = match row {
                Some(row) => self.rows.insert(place, row),
                None => self.rows.remove(&place),
            };
            if before.is_some_and(|before| Some(before.number) != number) {
                // It was that of someone else.
                self.delays.remove(&place);
            }
        }
    }

    fn set_muted(&mut self, number: u32, is_muted: bool) {
        if self.muted.contains(&number) == is_muted {
            return;
        }
        let (heard, rows) = (&self.heard, &self.rows);
        let is_known = |number: &u32| {
            let mut authors = heard.iter().filter_map(|heard| heard.from.as_ref());
            rows.values().any(|row| row.number == *number)
                || authors.any(|(author, _)| author == number)
        };
        let muted = Arc::make_mut(&mut self.muted);
        // Whoever left without a text will never matter again.
        muted.retain(|other| *other != number && is_known(other));
        if is_muted {
            muted.push(number);
        }
    }

    pub fn set_delays(&mut self, tick: u32, delays: Vec<(u8, u16)>) {
        if tick >= self.delays_from {
            self.delays_from = tick;
            self.delays = delays.into_iter().collect();
            self.is_old = true;
        }
    }

    /// Returns `false` if too many still wait.
    pub fn ask(&mut self, ask: TalkAsk) -> bool {
        let has_room = self.asks.len() < MAX_ASKS;
        if has_room {
            // The server tells it only of those who are there.
            if let TalkAsk::Mute { player, is_muted } = ask
                && !self.rows.values().any(|row| row.number == player)
            {
                self.set_muted(player, is_muted);
            }
            self.asks.push_back(ask);
        }
        has_room
    }

    /// How many things the player asked for that the server has not taken yet.
    pub fn waiting(&self) -> usize {
        self.asks.len()
    }

    /// Call it after everything that arrived was heard. Returns what to tell the server, if
    /// anything.
    pub fn update(&mut self, now: Duration, session: u64) -> Option<ToServer> {
        if std::mem::take(&mut self.is_old) {
            self.players = Arc::new(self.sorted());
        }
        let ask = self.asks.front().filter(|_| now >= self.next_send);
        let ask = ask.map(|ask| (self.taken + 1, ask.clone()));
        if ask.is_some() {
            self.next_send = now + REPEAT_ASK;
        }
        let must_confirm = std::mem::take(&mut self.must_confirm);
        (must_confirm || ask.is_some()).then_some(ToServer::Talk {
            session,
            heard: self.last_text,
            listed: self.listed,
            ask,
        })
    }

    fn sorted(&self) -> Vec<ListedPlayer> {
        let players = self.rows.iter().map(|(place, row)| ListedPlayer {
            number: row.number,
            name: row.name.clone(),
            is_you: row.is_you,
            is_muted: row.is_muted,
            delay: self.delays.get(place).map(|ms| f32::from(*ms) / 1000.0),
            columns: row.columns.clone(),
        });
        let mut players: Vec<_> = players.collect();
        players.sort_by_key(|player| player.number);
        players
    }

    /// Everyone who plays, by number.
    pub fn players(&self) -> &Arc<Vec<ListedPlayer>> {
        &self.players
    }

    /// The last texts, the newest last.
    pub fn heard(&self) -> &Arc<Vec<HeardText>> {
        &self.heard
    }

    /// How many came before the first of [`Self::heard`] and are gone.
    pub fn forgotten(&self) -> u64 {
        self.forgotten
    }

    /// The numbers of everyone who is muted, also of those who have left.
    pub fn muted(&self) -> &Arc<Vec<u32>> {
        &self.muted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use world::{Channel, Columns, PlayerName, TalkText};

    const START: Duration = Duration::from_secs(9);

    fn lines(texts: &[&str]) -> Vec<TalkLine> {
        let line = |text: &&str| TalkLine {
            from: Some(Author {
                number: 3,
                name: PlayerName::new("Anna").unwrap(),
            }),
            channel: Channel::default(),
            text: TalkText::new(text).unwrap(),
        };
        texts.iter().map(line).collect()
    }

    fn row(number: u32) -> Option<Row> {
        Some(Row {
            number,
            name: PlayerName::new(&format!("Player {number}")).unwrap(),
            is_you: false,
            is_muted: false,
            columns: Columns::new(),
        })
    }

    fn say(text: &str) -> TalkAsk {
        TalkAsk::Say {
            channel: Channel::default(),
            text: TalkText::new(text).unwrap(),
        }
    }

    fn texts(talk: &Talk) -> Vec<&str> {
        talk.heard()
            .iter()
            .map(|heard| heard.text.as_str())
            .collect()
    }

    /// What the client says now: `heard`, `listed` and the number of what it asks for.
    fn told(talk: &mut Talk, now: Duration) -> Option<(u32, u32, Option<u32>)> {
        match talk.update(now, 7)? {
            ToServer::Talk {
                session: 7,
                heard,
                listed,
                ask,
            } => Some((heard, listed, ask.map(|(number, _)| number))),
            other => panic!("{other:?}"),
        }
    }

    fn numbers(talk: &Talk) -> Vec<(u32, Option<f32>)> {
        let players = talk.players().iter();
        players
            .map(|player| (player.number, player.delay))
            .collect()
    }

    #[test]
    fn each_text_arrives_once_and_in_order() {
        let mut talk = Talk::default();
        assert_eq!(told(&mut talk, START), None);
        talk.hear(START, 0, 1, lines(&["a", "b"]));
        talk.hear(START, 0, 1, lines(&["a", "b", "c"]));
        // One answer for both.
        assert_eq!(told(&mut talk, START), Some((3, 0, None)));
        assert_eq!(told(&mut talk, START), None);
        // The answer was lost.
        let before = Arc::clone(talk.heard());
        talk.hear(START, 0, 2, lines(&["b", "c"]));
        assert!(Arc::ptr_eq(&before, talk.heard()));
        assert_eq!(told(&mut talk, START), Some((3, 0, None)));
        // The server dropped some, and an old packet was late.
        talk.hear(START * 2, 0, 9, lines(&["i"]));
        talk.hear(START * 2, 0, 3, lines(&["c", "d"]));
        assert_eq!(texts(&talk), ["a", "b", "c", "i"]);
        assert_eq!(told(&mut talk, START), Some((9, 0, None)));
        let last = talk.heard().last().unwrap();
        assert_eq!(last.at, START * 2);
        assert_eq!(last.from.as_ref().unwrap().0, 3);
    }

    #[test]
    fn what_a_player_asks_for_is_repeated_until_the_server_took_it() {
        let mut talk = Talk::default();
        assert!(talk.ask(say("a")) && talk.ask(say("b")));
        assert_eq!(told(&mut talk, START), Some((0, 0, Some(1))));
        // What arrives meanwhile is confirmed without asking more often.
        talk.hear(START, 0, 1, lines(&["hello"]));
        assert_eq!(told(&mut talk, START), Some((1, 0, None)));
        let later = START + REPEAT_ASK;
        assert_eq!(told(&mut talk, later), Some((1, 0, Some(1))));
        talk.hear(later, 1, 0, Vec::new());
        assert_eq!(told(&mut talk, later), Some((1, 0, Some(2))));
        // The same answer again is not one to the second.
        talk.hear(later, 1, 0, Vec::new());
        assert_eq!(told(&mut talk, later), None);
        talk.hear(later, 2, 0, Vec::new());
        assert_eq!(told(&mut talk, later + START), None);

        let taken = (0..20).filter(|_| talk.ask(say("more"))).count();
        assert_eq!(taken, MAX_ASKS);
    }

    #[test]
    fn rows_only_build_on_what_is_known() {
        let mut talk = Talk::default();
        talk.list(0, 2, vec![(0, row(8)), (1, row(5))]);
        talk.set_delays(50, vec![(0, 20), (1, 250)]);
        assert_eq!(told(&mut talk, START), Some((0, 2, None)));
        assert_eq!(numbers(&talk), [(5, Some(0.25)), (8, Some(0.02))]);

        // A packet before this one is missing, one is late and one comes again.
        let before = Arc::clone(talk.players());
        talk.list(3, 4, vec![(2, row(9))]);
        talk.list(0, 1, vec![(0, None)]);
        talk.list(0, 2, vec![(0, row(8))]);
        talk.set_delays(40, vec![(0, 999)]);
        assert_eq!(told(&mut talk, START), Some((0, 2, None)));
        assert!(Arc::ptr_eq(&before, talk.players()));

        // Someone else gets a place, and not the delay of the one before.
        talk.list(1, 4, vec![(1, row(9)), (0, None)]);
        assert_eq!(told(&mut talk, START), Some((0, 4, None)));
        assert_eq!(numbers(&talk), [(9, None)]);
        talk.set_delays(80, vec![(1, 30), (0, 1)]);
        // Nobody has to confirm these.
        assert_eq!(told(&mut talk, START), None);
        assert_eq!(numbers(&talk), [(9, Some(0.03))]);
    }

    #[test]
    fn who_was_muted_stays_so_after_leaving() {
        let mut talk = Talk::default();
        let muted = |number| {
            let is_muted = true;
            row(number).map(|row| Row { is_muted, ..row })
        };
        talk.hear(START, 0, 1, lines(&["from 3"]));
        talk.list(0, 1, vec![(0, muted(3)), (1, muted(5)), (2, row(6))]);
        assert_eq!(**talk.muted(), [3, 5]);
        talk.list(1, 2, vec![(0, None), (1, None)]);
        let mut talk = talk.go_on();
        assert_eq!(**talk.muted(), [3, 5]);
        // Nothing is left of 5, so nobody has to remember them.
        talk.list(0, 1, vec![(0, muted(6))]);
        assert_eq!(**talk.muted(), [3, 6]);
        talk.list(1, 2, vec![(0, row(6))]);
        assert_eq!(**talk.muted(), [3]);
        let (player, is_muted) = (3, false);
        assert!(talk.ask(TalkAsk::Mute { player, is_muted }));
        assert!(talk.muted().is_empty());
    }

    #[test]
    fn a_hostile_server_fills_no_memory() {
        let mut talk = Talk::default();
        // It can't take what nobody asked for.
        talk.hear(START, u32::MAX, 0, Vec::new());
        assert!(talk.ask(say("a")));
        assert_eq!(told(&mut talk, START), Some((0, 0, Some(1))));
        for round in 0..1000 {
            talk.hear(START, u32::MAX, round * 16, lines(&["x"; 16]));
            let rows = (0..MAX_PLAYERS as u8).map(|place| (place, row(7)));
            talk.list(0, round, rows.collect());
            talk.set_delays(round, (0..MAX_PLAYERS as u8).map(|i| (i + 99, 1)).collect());
        }
        talk.hear(START, 0, u32::MAX - 1, lines(&["y"; 16]));
        talk.hear(START, 0, u32::MAX, lines(&["z"; 16]));
        talk.list(u32::MAX, u32::MAX, vec![(0, row(1))]);
        talk.list(0, u32::MAX, vec![(0, row(1))]);
        assert_eq!(told(&mut talk, START), Some((u32::MAX, u32::MAX, None)));
        assert_eq!(talk.heard().len(), KEPT);
        assert_eq!(talk.forgotten() as usize, 1000 * 16 + 1 - KEPT);
        assert_eq!(texts(&talk)[KEPT - 3..], ["x", "y", "y"]);
        assert_eq!(talk.players().len(), MAX_PLAYERS);
        assert_eq!(talk.delays.len(), MAX_PLAYERS);
        assert!(talk.ask(say("b")));
        assert_eq!(told(&mut talk, START), Some((u32::MAX, u32::MAX, Some(2))));
    }
}
