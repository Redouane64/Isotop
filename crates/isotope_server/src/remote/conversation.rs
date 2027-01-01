// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Sends orders to a server and collects the answers, although packets get lost.

use game_shared::protocol::*;
use net_api::{MAX_PACKET, Transport, Untrusted};
use std::net::SocketAddr;
use std::time::Duration;
use std::{error, fmt};

const RESEND: Duration = Duration::from_millis(300);
/// A token is good for at least twice as long.
const RENEW: Duration = Duration::from_secs(5);
/// For the first sign of the server.
const FIRST_PATIENCE: Duration = Duration::from_secs(10);
/// For an answer. A server that loads a map is silent for a while.
const PATIENCE: Duration = Duration::from_secs(60);
/// In one update, so that a flood cannot stop the program.
const MAX_PACKETS: usize = 256;

#[derive(Debug)]
pub enum Problem {
    NoAnswer,
    Lost,
    OtherVersion,
    Refused(NoAdministration),
    Untrusted(Untrusted),
    /// The order or the password does not fit in a packet.
    Unsendable(&'static str),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAnswer => write!(f, "the server does not answer"),
            Self::Lost => write!(
                f,
                "the server has stopped answering. Perhaps it still ran the command"
            ),
            Self::OtherVersion => write!(f, "the server has another version than this program"),
            Self::Refused(why) => write!(f, "{why}"),
            Self::Untrusted(why) => write!(f, "{why}"),
            Self::Unsendable(why) => f.write_str(why),
        }
    }
}

impl error::Error for Problem {}

pub struct Conversation {
    transport: Box<dyn Transport>,
    server: SocketAddr,
    password: String,
    /// Marks the answers to this conversation.
    nonce: u64,
    /// The last one, and when it came.
    token: Option<(u64, Duration)>,
    next_hello: Duration,
    /// Of the last order.
    number: u32,
    waiting: Option<Waiting>,
}

/// An order without the whole answer.
struct Waiting {
    order: String,
    next_send: Duration,
    /// When the order, the server's first answer or a part arrived, whichever was last.
    since: Duration,
    /// `None` for those that are missing. Empty until the first one has arrived.
    parts: Vec<Option<String>>,
}

impl Conversation {
    pub fn new(
        transport: Box<dyn Transport>,
        server: SocketAddr,
        password: String,
    ) -> Result<Self, getrandom::Error> {
        Ok(Self {
            transport,
            server,
            password,
            nonce: getrandom::u64()?,
            token: None,
            next_hello: Duration::ZERO,
            number: 0,
            waiting: None,
        })
    }

    /// The next [`update`](Self::update) sends this order. Ask only when the last one has
    /// its answer. `now` counts from any fixed moment.
    pub fn order(&mut self, now: Duration, order: &str) -> Result<(), Problem> {
        if self.password.is_empty() || self.password.len() > MAX_PASSWORD {
            return Err(Problem::Unsendable("a password has from 1 to 64 bytes"));
        }
        if order.len() > MAX_ORDER || order.contains(char::is_control) {
            return Err(Problem::Unsendable(
                "a command has at most 512 bytes, and no control characters",
            ));
        }
        self.number += 1;
        self.waiting = Some(Waiting {
            order: order.into(),
            next_send: now,
            since: now,
            parts: Vec::new(),
        });
        Ok(())
    }

    /// Call it often. Returns the whole answer once it is there.
    pub fn update(&mut self, now: Duration) -> Result<Option<String>, Problem> {
        for message in self.receive()? {
            self.handle(now, message)?;
        }
        let Some(waiting) = &mut self.waiting else {
            return Ok(None);
        };
        let is_complete = !waiting.parts.is_empty() && waiting.parts.iter().all(Option::is_some);
        if is_complete {
            let parts = self.waiting.take().into_iter().flat_map(|w| w.parts);
            return Ok(Some(parts.flatten().collect()));
        }
        let (patience, problem) = match self.token {
            Some(_) => (PATIENCE, Problem::Lost),
            None => (FIRST_PATIENCE, Problem::NoAnswer),
        };
        if now.saturating_sub(waiting.since) > patience {
            return Err(problem);
        }
        let age = self.token.map(|(_, came)| now.saturating_sub(came));
        let hello = age.is_none_or(|age| age > RENEW) && now >= self.next_hello;
        // An old one is useless, and the password should not travel for nothing.
        let token = self
            .token
            .filter(|_| age.is_some_and(|age| age <= 2 * RENEW));
        let order = token
            .filter(|_| now >= waiting.next_send)
            .map(|(token, _)| {
                waiting.next_send = now + RESEND;
                ToServer::Administer {
                    nonce: self.nonce,
                    token,
                    number: self.number,
                    password: self.password.clone(),
                    order: waiting.order.clone(),
                }
            });
        if hello {
            self.next_hello = now + RESEND;
            self.send(&ToServer::Hello { nonce: self.nonce });
        }
        if let Some(order) = order {
            self.send(&order);
        }
        Ok(None)
    }

    fn send(&mut self, message: &ToServer) {
        // It is repeated anyway.
        let _ = self.transport.send(self.server, &message.encode());
    }

    /// What has arrived, without what makes no sense.
    fn receive(&mut self) -> Result<Vec<ToClient>, Problem> {
        let mut messages = Vec::new();
        let mut buffer = [0; MAX_PACKET + 1];
        for _ in 0..MAX_PACKETS {
            match self.transport.receive(&mut buffer) {
                Ok(Some((size, from))) if from == self.server => {
                    messages.extend(ToClient::decode(&buffer[..size]));
                }
                Ok(Some(_)) => {}
                Ok(None) => break,
                // Others pass, such as that no program listens there yet.
                Err(error) => match error.downcast() {
                    Ok(untrusted) => return Err(Problem::Untrusted(untrusted)),
                    Err(_) => break,
                },
            }
        }
        Ok(messages)
    }

    fn handle(&mut self, now: Duration, message: ToClient) -> Result<(), Problem> {
        match message {
            ToClient::Challenge { nonce, token } if nonce == self.nonce => {
                let is_first = self.token.replace((token, now)).is_none();
                if let Some(waiting) = self.waiting.as_mut().filter(|_| is_first) {
                    waiting.since = now;
                }
            }
            ToClient::Refused {
                nonce,
                reason: Refusal::Version,
            } if nonce == self.nonce => return Err(Problem::OtherVersion),
            ToClient::Administered {
                nonce,
                number,
                answer,
            } if nonce == self.nonce && number == self.number => {
                let Some(waiting) = &mut self.waiting else {
                    return Ok(());
                };
                match answer {
                    Administered::Refused(why) => return Err(Problem::Refused(why)),
                    Administered::Part { part, parts, text } => {
                        if waiting.parts.is_empty() {
                            waiting.parts = vec![None; parts.into()];
                        }
                        if let Some(place) = waiting.parts.get_mut(usize::from(part)) {
                            *place = Some(text);
                            waiting.since = now;
                        }
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_server::{Config, Server};
    use net_memory::{Endpoint, Network};

    const PASSWORD: &str = "open sesame";
    const STEP: Duration = Duration::from_millis(10);

    struct Game {
        network: Network,
        server: Server,
        conversation: Conversation,
        now: Duration,
        /// Every order that the server ran.
        done: Vec<String>,
    }

    impl Game {
        fn new(network: Network, password: &str) -> Self {
            let map = b"isotope-map 1\nbox min -9 -9 -1 max 9 9 0 texture a\nspawn at 0 0 0";
            let map = map_text::parse(map).unwrap();
            let endpoint = network.endpoint();
            let address = endpoint.address();
            let config = Config {
                map: &map,
                map_name: "test".into(),
                map_checksum: 0,
                max_players: 1,
                entity_types: Default::default(),
            };
            let mut server =
                Server::new(Box::new(endpoint), physics_classic::BACKEND, config).unwrap();
            server.set_administration_password(Some(PASSWORD));
            let own = Box::new(network.endpoint());
            Self {
                conversation: Conversation::new(own, address, password.into()).unwrap(),
                network,
                server,
                now: Duration::ZERO,
                done: Vec::new(),
            }
        }

        fn pass(&mut self, time: Duration) {
            self.now += time;
            self.network.advance(time);
        }

        /// The server runs each order only after this time.
        fn ask(&mut self, order: &str, delay: Duration) -> Result<String, Problem> {
            self.conversation.order(self.now, order)?;
            let mut orders = Vec::new();
            loop {
                self.pass(STEP);
                self.server.update(self.now);
                let new = self.server.take_orders().into_iter();
                orders.extend(new.map(|order| (self.now + delay, order)));
                for (_, order) in orders.extract_if(.., |(due, _)| *due <= self.now) {
                    let answer = format!("{}!", order.text).repeat(1000);
                    self.server.answer_order(order.id, &answer);
                    self.done.push(order.text);
                }
                if let Some(answer) = self.conversation.update(self.now)? {
                    return Ok(answer);
                }
            }
        }
    }

    #[test]
    fn answers_arrive_over_a_bad_connection_and_orders_run_once() {
        let network = Network::with_faults(Duration::from_millis(180), 30);
        let mut game = Game::new(network, PASSWORD);
        let orders: Vec<String> = (0..20).map(|i| format!("order {i}")).collect();
        for order in &orders {
            let answer = game.ask(order, Duration::ZERO).unwrap();
            assert_eq!(answer, format!("{order}!").repeat(1000));
            // So that tokens get too old, also while nobody asks anything.
            game.pass(Duration::from_secs(3));
        }
        game.pass(Duration::from_secs(300));
        game.ask("last", Duration::ZERO).unwrap();
        assert_eq!(game.done[..20], orders);
        assert_eq!(game.done[20..], ["last"]);
    }

    #[test]
    fn a_slow_command_gets_its_time() {
        let mut game = Game::new(Network::default(), PASSWORD);
        game.ask("slow", Duration::from_secs(50)).unwrap();
        assert_eq!(game.done, ["slow"]);
        let problem = game.ask("endless", Duration::MAX / 2).unwrap_err();
        assert!(matches!(problem, Problem::Lost), "{problem}");
    }

    #[test]
    fn a_wrong_password_ends_it() {
        let mut game = Game::new(Network::default(), "wrong");
        let problem = game.ask("stop", Duration::ZERO).unwrap_err();
        let wrong = NoAdministration::WrongPassword;
        assert!(matches!(problem, Problem::Refused(why) if why == wrong));
        assert!(game.done.is_empty());
    }

    #[test]
    fn what_fits_in_no_packet_is_refused() {
        let mut game = Game::new(Network::default(), PASSWORD);
        for order in ["a\nb", &"a".repeat(MAX_ORDER + 1)] {
            let problem = game.ask(order, Duration::ZERO).unwrap_err();
            assert!(matches!(problem, Problem::Unsendable(_)), "{problem}");
        }
        let long = "a".repeat(MAX_PASSWORD + 1);
        for password in ["", &long] {
            let mut game = Game::new(Network::default(), password);
            let problem = game.ask("a", Duration::ZERO).unwrap_err();
            assert!(matches!(problem, Problem::Unsendable(_)), "{problem}");
        }
    }

    /// What the conversation sends to a server that the test plays.
    fn sent(server: &mut Endpoint) -> Vec<ToServer> {
        let mut buffer = [0; MAX_PACKET + 1];
        let mut messages = Vec::new();
        while let Some((size, _)) = server.receive(&mut buffer).unwrap() {
            messages.push(ToServer::decode(&buffer[..size]).unwrap());
        }
        messages
    }

    #[test]
    fn a_silent_server_never_sees_the_password() {
        let network = Network::default();
        let mut server = network.endpoint();
        let own = Box::new(network.endpoint());
        let mut conversation = Conversation::new(own, server.address(), PASSWORD.into()).unwrap();
        conversation.order(Duration::ZERO, "stop").unwrap();
        let ended = (0..).map(|i| STEP * i).find_map(|now| {
            let result = conversation.update(now);
            let problem = result.err().map(|problem| (now, problem))?;
            Some(problem)
        });
        let (now, problem) = ended.unwrap();
        assert!(matches!(problem, Problem::NoAnswer), "{problem}");
        assert_eq!(now.as_secs(), 10);
        let messages = sent(&mut server);
        assert!(messages.len() > 10);
        assert!(messages.iter().all(|m| matches!(m, ToServer::Hello { .. })));
    }

    #[test]
    fn a_hostile_server_cannot_confuse_the_parts() {
        let network = Network::default();
        let mut server = network.endpoint();
        let own = network.endpoint();
        let (client, to) = (own.address(), server.address());
        let mut conversation = Conversation::new(Box::new(own), to, PASSWORD.into()).unwrap();
        conversation.order(Duration::ZERO, "status").unwrap();
        assert_eq!(conversation.update(Duration::ZERO).unwrap(), None);
        let [ToServer::Hello { nonce }] = sent(&mut server)[..] else {
            panic!("a conversation starts with a greeting");
        };
        let mut answer = |nonce, number, part, parts, text: &str| {
            let text = text.into();
            let message = ToClient::Administered {
                nonce,
                number,
                answer: Administered::Part { part, parts, text },
            };
            server.send(client, &message.encode()).unwrap();
            conversation.update(STEP).unwrap()
        };
        assert_eq!(answer(nonce ^ 1, 1, 0, 1, "another conversation"), None);
        assert_eq!(answer(nonce, 2, 0, 1, "another order"), None);
        assert_eq!(answer(nonce, 1, 1, 2, "b"), None);
        assert_eq!(answer(nonce, 1, 31, 32, "far too many"), None);
        assert_eq!(answer(nonce, 1, 0, 1, "a"), Some("ab".into()));
        assert_eq!(answer(nonce, 1, 0, 1, "again"), None);
    }
}
