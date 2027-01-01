// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Commands that whoever runs the server sends from elsewhere. They need no place in the
//! game, only a token and a password. The program that contains the server runs them.

use crate::Server;
use crate::abuse::Dropped;
use crate::passwords::{Checked, Password};
use game_shared::protocol::{
    Administered, MAX_ANSWER_PART, MAX_ANSWER_PARTS, NoAdministration, ToClient,
};
use std::net::SocketAddr;
use std::time::Duration;

/// The server remembers the last order and answer of so many.
const MAX_ADMINISTRATORS: usize = 16;
/// A repeated order within this time is still about the same lost packet.
const REPEAT: Duration = Duration::from_millis(200);
/// Bytes. Every text of this length fits, because a character can leave at most three
/// bytes of a part empty.
const MAX_ANSWER: usize = MAX_ANSWER_PARTS * (MAX_ANSWER_PART - 3);
const CUT: &str = "\n(The rest of this answer is missing, because it is too long.)";

/// A command for the program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    /// For [`Server::answer_order`].
    pub id: u64,
    pub text: String,
}

struct Administrator {
    /// The address, and the number that stands for one conversation.
    who: (SocketAddr, u64),
    heard: Duration,
    /// Of the last order, as the administrator counts and as [`Order::id`].
    number: u32,
    id: u64,
    /// `None` until the program has answered.
    answer: Option<Answer>,
}

struct Answer {
    parts: Vec<String>,
    sent: Duration,
}

pub(crate) struct Orders {
    password: Password,
    administrators: Vec<Administrator>,
    /// For the program. Each administrator has at most one here.
    waiting: Vec<Order>,
    last_id: u64,
}

impl Orders {
    /// Nobody else must know the key.
    pub fn new(key: [u8; 16]) -> Self {
        Self {
            password: Password::new("administration", key),
            administrators: Vec::new(),
            waiting: Vec::new(),
            last_id: 0,
        }
    }

    /// Makes room for an order of this administrator. Returns whether there is some: those
    /// who still wait for an answer keep their place.
    fn make_room(&mut self, known: Option<usize>) -> bool {
        let all = &mut self.administrators;
        let old = known.or_else(|| {
            let idle = all.iter().enumerate().filter(|(_, a)| a.answer.is_some());
            let oldest = idle.min_by_key(|(_, a)| a.heard).map(|(index, _)| index);
            oldest.filter(|_| all.len() >= MAX_ADMINISTRATORS)
        });
        if let Some(old) = old {
            all.swap_remove(old);
        }
        all.len() < MAX_ADMINISTRATORS
    }
}

impl Server {
    /// Lets whoever knows this password send orders: see
    /// [`take_orders`](Self::take_orders). By default, and with an empty password, nobody
    /// can. Give the server a password only if its transport comes from
    /// `net_api::Secure`, because the packets of the game don't hide it.
    pub fn set_administration_password(&mut self, password: Option<&str>) {
        let password = password.filter(|password| !password.is_empty());
        self.orders.password.set(password);
    }

    /// The commands that have arrived. Call it after each [`update`](Self::update), and
    /// [`answer_order`](Self::answer_order) for every one of them, in any order.
    pub fn take_orders(&mut self) -> Vec<Order> {
        std::mem::take(&mut self.orders.waiting)
    }

    /// Sends the answer to an order. One of more than about 32,000 bytes is cut, and says
    /// so.
    pub fn answer_order(&mut self, id: u64, answer: &str) {
        let mut waiting = self.orders.administrators.iter_mut();
        let Some(index) = waiting.position(|a| a.id == id && a.answer.is_none()) else {
            return;
        };
        self.orders.administrators[index].answer = Some(Answer {
            parts: parts(answer),
            sent: self.now,
        });
        self.send_answer(index);
    }

    /// Takes an order from an address that is confirmed.
    pub(crate) fn administer(
        &mut self,
        who: (SocketAddr, u64),
        number: u32,
        password: &str,
        order: String,
    ) -> Result<(), Dropped> {
        let now = self.now;
        if number == 0 {
            return Err(Dropped::Impossible);
        }
        let known = self.orders.administrators.iter().position(|a| a.who == who);
        if let Some(index) = known {
            let administrator = &mut self.orders.administrators[index];
            administrator.heard = now;
            let is_last = number == administrator.number;
            match &mut administrator.answer {
                // It was late.
                _ if number < administrator.number => return Ok(()),
                Some(answer) if is_last => {
                    if now.saturating_sub(answer.sent) >= REPEAT {
                        answer.sent = now;
                        self.send_answer(index);
                    }
                    return Ok(());
                }
                None if is_last => return Ok(()),
                None => return Err(Dropped::Excessive),
                Some(_) => {}
            }
        }
        let refused = match self.orders.password.is_set() {
            false => Some(NoAdministration::Off),
            true => match self.orders.password.check(password, who.0.ip(), now) {
                Checked::Right => None,
                Checked::Wrong => Some(NoAdministration::WrongPassword),
                Checked::Wait => Some(NoAdministration::Wait),
            },
        };
        if let Some(why) = refused {
            let answer = ToClient::Administered {
                nonce: who.1,
                number,
                answer: Administered::Refused(why),
            };
            return self.greet(who.0, &answer);
        }
        if !self.orders.make_room(known) {
            return Err(Dropped::Excessive);
        }
        self.orders.last_id += 1;
        let id = self.orders.last_id;
        self.orders.administrators.push(Administrator {
            who,
            heard: now,
            number,
            id,
            answer: None,
        });
        self.orders.waiting.push(Order { id, text: order });
        Ok(())
    }

    fn send_answer(&mut self, index: usize) {
        let administrator = &self.orders.administrators[index];
        let (who, number) = (administrator.who, administrator.number);
        let parts = administrator.answer.as_ref().map(|a| a.parts.clone());
        let parts = parts.unwrap_or_default();
        let count = parts.len() as u8;
        for (part, text) in (0..count).zip(parts) {
            let answer = Administered::Part {
                part,
                parts: count,
                text,
            };
            let message = ToClient::Administered {
                nonce: who.1,
                number,
                answer,
            };
            self.send(who.0, &message);
        }
    }
}

/// At least one, and at most [`MAX_ANSWER_PARTS`].
fn parts(answer: &str) -> Vec<String> {
    let cut;
    let mut rest = answer;
    if answer.len() > MAX_ANSWER {
        let end = answer.floor_char_boundary(MAX_ANSWER - CUT.len());
        cut = format!("{}{CUT}", &answer[..end]);
        rest = &cut;
    }
    let mut parts = Vec::new();
    while parts.is_empty() || !rest.is_empty() {
        let (part, others) = rest.split_at(rest.floor_char_boundary(MAX_ANSWER_PART));
        parts.push(part.into());
        rest = others;
    }
    parts
}
