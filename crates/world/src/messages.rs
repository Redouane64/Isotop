// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, Error, PlayerId, Value, World};
use std::collections::VecDeque;

/// Messages that wait for logic. It bounds what they take, and what logic has to look
/// at.
pub(crate) const MAX_MESSAGES: usize = 1024;

/// What logic tells everyone who listens. Only the game knows what it means.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    name: String,
    values: Vec<Detail>,
}

/// One value of a [`Message`].
#[derive(Clone, Debug, PartialEq)]
pub enum Detail {
    Value(Value),
    /// They may have left.
    Player(PlayerId),
}

impl Message {
    /// Bytes.
    pub const MAX_NAME: usize = 64;
    /// Eight, and the player whom a message can be about.
    pub const MAX_VALUES: usize = 9;
    /// Bytes of each text in it.
    pub const MAX_TEXT: usize = 256;

    /// The name and the values can come from a stranger.
    pub fn new(name: &str, values: Vec<Detail>) -> Result<Self, String> {
        if name.is_empty() || name.len() > Self::MAX_NAME {
            let max = Self::MAX_NAME;
            return Err(format!("the name of a message needs 1 to {max} bytes"));
        }
        if values.len() > Self::MAX_VALUES {
            let max = Self::MAX_VALUES;
            return Err(format!("a message can have {max} values"));
        }
        for value in &values {
            let Detail::Value(value) = value else {
                continue;
            };
            if matches!(value, Value::Text(text) if text.len() > Self::MAX_TEXT) {
                let max = Self::MAX_TEXT;
                return Err(format!("a text in a message can have {max} bytes"));
            }
            if !value.is_finite() {
                return Err("a number in a message must be finite".into());
            }
        }
        let name = name.into();
        Ok(Self { name, values })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn values(&self) -> &[Detail] {
        &self.values
    }
}

/// The last messages. Each has a number, so that every entity can hear each once.
pub(crate) struct Messages<T> {
    pub last: VecDeque<T>,
    /// How many there have ever been.
    pub count: u64,
}

impl<T> Default for Messages<T> {
    fn default() -> Self {
        Self {
            last: VecDeque::new(),
            count: 0,
        }
    }
}

impl<T: Clone> Messages<T> {
    /// If more than `max` wait, the oldest is lost.
    pub fn push(&mut self, message: T, max: usize) {
        if self.last.len() == max {
            self.last.pop_front();
        }
        self.last.push_back(message);
        self.count += 1;
    }

    /// The next one for whoever has heard this many, and how many they have heard then.
    pub fn after(&self, heard: u64) -> (Option<T>, u64) {
        let next = self.next(heard);
        let place = self.last.len() - (self.count - next) as usize;
        let message = self.last.get(place).cloned();
        let heard = next + u64::from(message.is_some());
        (message, heard)
    }

    /// The number of the next one for whoever has heard this many.
    fn next(&self, heard: u64) -> u64 {
        heard.max(self.count - self.last.len() as u64)
    }

    /// How many wait for whoever has heard this many.
    pub fn waiting(&self, heard: u64) -> usize {
        (self.count - self.next(heard)) as usize
    }
}

impl World {
    /// Tells every entity whose logic asks with [`take_message`](Self::take_message),
    /// also the one that tells it. If more than 1024 wait, the oldest is lost. What
    /// is not logic can call it between steps.
    pub fn tell(&mut self, message: Message) {
        self.messages.push(message, MAX_MESSAGES);
    }

    /// The next message that this entity has not heard, among those since it was
    /// created.
    pub fn take_message(&mut self, id: EntityId) -> Result<Option<Message>, Error> {
        let (message, heard) = self.messages.after(self.entity(id)?.messages_heard);
        self.entity_mut(id)?.messages_heard = heard;
        Ok(message)
    }

    /// How many messages this entity has not heard. Logic that may tell something when
    /// it hears something must take no more than this in one step, or it could go on
    /// forever.
    pub fn messages_waiting(&self, id: EntityId) -> Result<usize, Error> {
        Ok(self.messages.waiting(self.entity(id)?.messages_heard))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EntityType, EntityTypes};
    use std::time::Duration;

    fn world() -> World {
        let mut types = EntityTypes::default();
        types.register(EntityType::new("listener", "")).unwrap();
        World::new(types, Duration::from_millis(10))
    }

    fn number(number: usize) -> Message {
        let value = Detail::Value(Value::Number(number as f64));
        Message::new("count", vec![value]).unwrap()
    }

    #[test]
    fn every_entity_hears_each_message_since_it_was_created() {
        let mut world = world();
        let old = world.create("listener").unwrap();
        world.tell(number(1));
        let new = world.create("listener").unwrap();
        world.tell(number(2));
        world.tell(number(3));
        for (id, expected) in [(old, &[1, 2, 3][..]), (new, &[2, 3])] {
            assert_eq!(world.messages_waiting(id), Ok(expected.len()));
            for expected in expected {
                assert_eq!(world.take_message(id), Ok(Some(number(*expected))));
            }
            assert_eq!(world.take_message(id), Ok(None));
            assert_eq!(world.messages_waiting(id), Ok(0));
        }
        world.remove(old).unwrap();
        assert!(world.take_message(old).is_err());
    }

    #[test]
    fn only_the_oldest_messages_are_lost() {
        let mut world = world();
        let id = world.create("listener").unwrap();
        for i in 0..MAX_MESSAGES + 3 {
            world.tell(number(i));
        }
        assert_eq!(world.messages_waiting(id), Ok(MAX_MESSAGES));
        for i in 3..MAX_MESSAGES + 3 {
            assert_eq!(world.take_message(id), Ok(Some(number(i))));
        }
        assert_eq!(world.take_message(id), Ok(None));
    }

    #[test]
    fn a_message_has_a_limited_size() {
        let text = |length| Detail::Value("a".repeat(length).into());
        let player = Detail::Player(PlayerId::from_bits(1));
        let most = vec![text(Message::MAX_TEXT); Message::MAX_VALUES - 1];
        let most = [vec![player.clone()], most].concat();
        let name = "é".repeat(Message::MAX_NAME / 2);
        let message = Message::new(&name, most.clone()).unwrap();
        assert_eq!((message.name(), message.values()), (&*name, &most[..]));
        let more = [most, vec![player]].concat();
        let infinite = Detail::Value(f64::INFINITY.into());
        for (name, values) in [
            ("", vec![]),
            (&*(name + "a"), vec![]),
            ("a", vec![text(Message::MAX_TEXT + 1)]),
            ("a", vec![infinite]),
            ("a", more),
        ] {
            assert!(Message::new(name, values).is_err());
        }
    }
}
