// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What one player knows about those who play, themselves included. Every change has a
//! number, so that only what came after the last one that arrived is sent.

use crate::talk::{HEAD, REPEAT};
use game_shared::protocol::{MAX_PLAYERS, Row};
use net_api::MAX_PACKET;

#[derive(Default)]
struct Place {
    row: Option<Row>,
    /// The number of its last change. 0 if nobody ever had it.
    revision: u32,
}

#[derive(Default)]
pub struct Rows {
    /// As in `Server::players`.
    places: [Place; MAX_PLAYERS],
    /// Of the last change.
    revision: u32,
    /// The client knows everything up to this one.
    known: u32,
    /// The last one that was ever sent, and the tick of the last packet. That one can end
    /// earlier, if rows have grown since.
    sent: (u32, u32),
    /// It can go on at once, because the last packet had no room for the rest and arrived.
    goes_on: bool,
}

/// As in `ToClient::Rows`.
#[derive(Debug, PartialEq)]
pub struct RowNews {
    pub after: u32,
    pub upto: u32,
    pub rows: Vec<(u8, Option<Row>)>,
}

impl Rows {
    /// Says who has a place now, for everyone: without what differs for this player.
    pub fn set(&mut self, place: usize, row: Option<&Row>, is_you: bool, is_muted: bool) {
        let Some(place) = self.places.get_mut(place) else {
            return;
        };
        let is_same = match (&place.row, row) {
            (None, None) => true,
            (Some(old), Some(new)) => {
                (old.is_you, old.is_muted) == (is_you, is_muted)
                    && old.number == new.number
                    && old.name == new.name
                    && old.columns == new.columns
            }
            _ => false,
        };
        if !is_same {
            self.revision += 1;
            place.revision = self.revision;
            place.row = row.cloned().map(|row| Row {
                is_you,
                is_muted,
                ..row
            });
        }
    }

    /// The client knows everything up to this change. It can say any number.
    pub fn confirm(&mut self, known: u32) {
        let (sent, _) = self.sent;
        if known > self.known && known <= sent {
            self.known = known;
            self.goes_on = known == sent && sent < self.revision;
        }
    }

    /// What to tell the client at this tick.
    pub fn news(&self, tick: u32) -> Option<RowNews> {
        let (sent, at) = self.sent;
        let waits = tick.wrapping_sub(at) < REPEAT && sent != 0 && !self.goes_on;
        if self.known == self.revision || waits {
            return None;
        }
        let places = self.places.iter().enumerate();
        let mut changed: Vec<_> = places.filter(|(_, p)| p.revision > self.known).collect();
        changed.sort_by_key(|(_, place)| place.revision);
        let mut news = RowNews {
            after: self.known,
            upto: self.known,
            rows: Vec::new(),
        };
        let mut room = MAX_PACKET - HEAD;
        for (index, place) in changed {
            let size = place.row.as_ref().map_or(2, Row::size);
            let Some(left) = room.checked_sub(size) else {
                break;
            };
            room = left;
            news.upto = place.revision;
            news.rows.push((index as u8, place.row.clone()));
        }
        Some(news)
    }

    pub fn sent(&mut self, upto: u32, tick: u32) {
        self.sent = (upto.max(self.sent.0), tick);
        self.goes_on = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_shared::protocol::ToClient;
    use world::{Columns, PlayerName, World};

    /// As large as a row can be.
    fn row(number: u32) -> Row {
        let value = "x".repeat(World::MAX_COLUMN_TEXT);
        let name = |i| format!("{i}{}", "y".repeat(World::MAX_COLUMN_NAME - 1));
        let columns = (0..World::MAX_COLUMNS).map(|i| (name(i), value.clone().into()));
        Row {
            number,
            name: PlayerName::new(&"z".repeat(PlayerName::MAX_BYTES)).unwrap(),
            is_you: false,
            is_muted: false,
            columns: columns.collect::<Columns>(),
        }
    }

    #[test]
    fn the_largest_rows_arrive_in_several_packets() {
        let mut rows = Rows::default();
        for place in 0..MAX_PLAYERS {
            rows.set(place, Some(&row(place as u32)), place == 3, false);
        }
        let (mut known, mut tick, mut got) = (0, 1, Vec::new());
        while let Some(news) = rows.news(tick) {
            assert_eq!(news.after, known);
            known = news.upto;
            rows.sent(news.upto, tick);
            assert_eq!(rows.news(tick + 1), None, "not before it arrived");
            rows.confirm(known);
            let message = ToClient::Rows {
                session: 1,
                after: news.after,
                upto: news.upto,
                rows: news.rows.clone(),
            };
            let bytes = message.encode();
            assert!(bytes.len() <= MAX_PACKET && ToClient::decode(&bytes).is_ok());
            got.extend(news.rows);
            tick += 2;
        }
        assert_eq!(got.len(), MAX_PLAYERS);
        assert!(got.iter().all(|(place, row)| {
            row.as_ref()
                .is_some_and(|row| row.number == u32::from(*place) && row.is_you == (*place == 3))
        }));
    }

    #[test]
    fn only_what_changed_since_is_told() {
        let mut rows = Rows::default();
        rows.set(0, Some(&row(1)), false, false);
        rows.set(1, Some(&row(2)), false, false);
        rows.set(2, None, false, false);
        let news = rows.news(1).unwrap();
        rows.sent(news.upto, 1);
        // A client can't know what it was not sent.
        rows.confirm(99);
        assert!(rows.news(1 + REPEAT).is_some());
        rows.confirm(news.upto);
        assert_eq!(rows.news(100), None);
        rows.set(0, None, false, false);
        rows.set(1, Some(&row(2)), false, true);
        rows.set(0, Some(&row(3)), false, false);
        let news = rows.news(100).unwrap();
        let numbers = news.rows.iter();
        let numbers: Vec<_> = numbers
            .map(|(place, row)| (*place, row.as_ref().unwrap().number))
            .collect();
        assert_eq!(numbers, [(1, 2), (0, 3)]);
        assert!(news.rows[0].1.as_ref().unwrap().is_muted);
    }

    #[test]
    fn a_late_answer_counts_although_less_had_room_since() {
        let mut rows = Rows::default();
        let small = |number| Row {
            columns: Columns::new(),
            ..row(number)
        };
        rows.set(0, Some(&row(1)), false, false);
        rows.set(1, Some(&small(2)), false, false);
        rows.set(2, Some(&small(3)), false, false);
        let all = rows.news(1).unwrap();
        assert_eq!(all.upto, 3);
        rows.sent(all.upto, 1);
        // One grows before the answer comes.
        rows.set(2, Some(&row(3)), false, false);
        let fewer = rows.news(1 + REPEAT).unwrap();
        assert_eq!(fewer.upto, 2);
        rows.sent(fewer.upto, 1 + REPEAT);
        rows.confirm(all.upto);
        let rest = rows.news(1 + 2 * REPEAT).unwrap();
        assert_eq!(rest.after, 3, "the client ignores what it knows");
    }
}
