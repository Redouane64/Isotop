// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::collections::VecDeque;
use std::fmt::{Debug, Write};
use std::sync::{Arc, Mutex};

use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;

use crate::lock;

/// Messages that wait. Nobody reads more at once, and older ones are in the file.
const MAX_WAITING: usize = 1000;
/// Bytes of one message.
const MAX_BYTES: usize = 1000;

/// One message of the log.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub level: Level,
    /// The module that wrote it, such as `game_server::movers`.
    pub source: String,
    /// What happened, and its values. Can hold anything that a stranger wrote.
    pub text: String,
}

/// The newest messages of the log that nobody has taken. All copies are the same list.
#[derive(Clone, Debug, Default)]
pub struct Messages(Arc<Mutex<VecDeque<Message>>>);

impl Messages {
    pub fn add(&self, message: Message) {
        let mut waiting = lock(&self.0);
        if waiting.len() == MAX_WAITING {
            // Details can come many times a second, and must not push out what matters.
            let detail = waiting.iter().position(|old| old.level > Level::INFO);
            waiting.remove(detail.unwrap_or(0));
        }
        waiting.push_back(message);
    }

    /// Those that came since the last call, the oldest first.
    pub fn take(&self) -> Vec<Message> {
        lock(&self.0).drain(..).collect()
    }
}

impl<S: Subscriber> Layer<S> for Messages {
    fn on_event(&self, event: &Event, _: Context<S>) {
        let mut text = Text::default();
        event.record(&mut text);
        let Text { message, values } = text;
        let mut text = message + &values;
        text.truncate(text.floor_char_boundary(MAX_BYTES));
        self.add(Message {
            level: *event.metadata().level(),
            source: event.metadata().target().into(),
            text,
        });
    }
}

#[derive(Default)]
struct Text {
    message: String,
    values: String,
}

impl Visit for Text {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        // Writing into a text can't fail.
        let _ = match field.name() {
            "message" => write!(self.message, "{value:?}"),
            name => write!(self.values, " {name}={value:?}"),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing_subscriber::prelude::*;

    #[test]
    fn messages_have_their_level_source_and_values() {
        let messages = Messages::default();
        let subscriber = tracing_subscriber::registry().with(messages.clone());
        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!(map = "a.map", players = 2, "it is full");
            tracing::info!("{}", "é".repeat(MAX_BYTES));
        });
        let [full, long] = &messages.take()[..] else {
            panic!("there are two");
        };
        assert_eq!(full.level, Level::WARN);
        assert_eq!(full.source, "diagnostics::messages::tests");
        assert_eq!(full.text, "it is full map=\"a.map\" players=2");
        assert_eq!(long.text.len(), MAX_BYTES);
        assert_eq!(messages.take(), []);
    }

    #[test]
    fn only_the_newest_wait() {
        let messages = Messages::default();
        for number in 0..MAX_WAITING + 5 {
            messages.add(Message {
                level: Level::INFO,
                source: String::new(),
                text: number.to_string(),
            });
        }
        let waiting = messages.take();
        assert_eq!(waiting.len(), MAX_WAITING);
        assert_eq!(waiting[0].text, "5");
    }

    #[test]
    fn details_push_out_only_details() {
        let messages = Messages::default();
        let add = |level, text: &str| {
            messages.add(Message {
                level,
                source: String::new(),
                text: text.into(),
            });
        };
        add(Level::WARN, "a");
        for number in 0..MAX_WAITING + 5 {
            add(Level::DEBUG, &number.to_string());
        }
        let waiting = messages.take();
        let [first, second, ..] = &waiting[..] else {
            panic!("there are many");
        };
        assert_eq!([&*first.text, &*second.text], ["a", "6"]);
    }
}
