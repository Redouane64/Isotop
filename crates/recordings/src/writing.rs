// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{Event, Header, Lasts, MAGIC, NOTHING, USUAL_STEPS, VERSION, changed, kind, other};
use game_shared::protocol::{Cheat, Given, MAX_PLAYERS};
use glam::Vec3;
use world::Value;

/// Turns a game into the bytes of its file while it runs.
pub struct Writer {
    bytes: Vec<u8>,
    last: Lasts,
}

impl Writer {
    pub fn new(header: &Header) -> Self {
        let mut writer = Self {
            bytes: MAGIC.into(),
            last: [None; MAX_PLAYERS],
        };
        writer.add_bytes(&VERSION.to_le_bytes());
        writer.text(&header.engine);
        writer.add_bytes(&header.protocol.to_le_bytes());
        writer.text(&header.system);
        writer.text(&header.map);
        writer.add_bytes(&header.map_checksum.to_le_bytes());
        writer.add_bytes(&header.content.to_le_bytes());
        writer.bytes.push(header.max_players);
        writer.add_bytes(&header.seed.to_le_bytes());
        writer.bytes.push(header.has_talk.into());
        writer
    }

    /// What was added since the last call.
    pub fn take(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.bytes)
    }

    /// Entities can't be in a value, which `World` makes sure of.
    pub fn add(&mut self, event: &Event) {
        match event {
            Event::Tick(checksum) => {
                self.begin(kind::OTHER, other::TICK);
                self.add_bytes(&checksum.to_le_bytes());
            }
            Event::Check { world, players } => {
                self.begin(kind::OTHER, other::CHECK);
                self.add_bytes(&world.to_le_bytes());
                self.bytes.push(players.len() as u8);
                for (place, at) in players {
                    self.bytes.push(*place);
                    self.vec3(*at);
                }
            }
            Event::Joined { place, name } => {
                self.last[usize::from(*place)] = None;
                self.begin(kind::JOINED, *place);
                self.text(name.as_ref().map_or("", |name| name.as_str()));
            }
            Event::Left(place) => self.begin(kind::LEFT, *place),
            Event::Command {
                place,
                number,
                given,
            } => {
                self.begin(kind::COMMAND, *place);
                let last = self.last[usize::from(*place)].replace((*number, *given));
                self.command(last.unwrap_or(NOTHING), (*number, *given));
            }
            Event::Cheat { place, cheat } => {
                self.begin(kind::CHEAT, *place);
                match cheat {
                    Cheat::GoTo(at) => {
                        self.bytes.push(0);
                        self.vec3(*at);
                    }
                    Cheat::Activate(name) => {
                        self.bytes.push(1);
                        self.text(name);
                    }
                }
            }
            Event::Said {
                place,
                channel,
                text,
            } => {
                self.begin(kind::SAID, *place);
                self.text(channel.as_str());
                self.text(text.as_str());
            }
            Event::HadName => self.begin(kind::OTHER, other::HAD_NAME),
            Event::NextSpawn(number) => {
                self.begin(kind::OTHER, other::NEXT_SPAWN);
                self.add_bytes(&number.to_le_bytes());
            }
            Event::SaidSomething => self.begin(kind::OTHER, other::SAID_SOMETHING),
            Event::Delay { place, delay } => {
                self.begin(kind::DELAY, *place);
                self.add_bytes(&delay.to_le_bytes());
            }
            Event::KnowsPitch { place, number } => {
                self.begin(kind::KNOWS_PITCH, *place);
                self.add_bytes(&number.to_le_bytes());
            }
            Event::Rule { name, value } => {
                self.begin(kind::OTHER, other::RULE);
                self.text(name);
                self.bytes.push(value.is_some().into());
                if let Some(value) = value {
                    self.value(value);
                }
            }
            Event::Keep { name, value } => {
                self.begin(kind::OTHER, other::KEEP);
                self.text(name);
                self.value(value);
            }
            Event::AllowCheats(allowed) => {
                self.begin(kind::OTHER, other::ALLOW_CHEATS);
                self.bytes.push((*allowed).into());
            }
            Event::Start { eye, yaw, pitch } => {
                self.begin(kind::OTHER, other::START);
                self.vec3(*eye);
                self.add_bytes(&yaw.to_le_bytes());
                self.add_bytes(&pitch.to_le_bytes());
            }
            Event::Restored(saved) => {
                self.begin(kind::OTHER, other::RESTORED);
                self.add_bytes(&(saved.len() as u32).to_le_bytes());
                self.add_bytes(saved);
            }
        }
    }

    fn begin(&mut self, kind: u8, place: u8) {
        self.bytes.push(kind << 5 | place);
    }

    fn command(&mut self, (number, before): (u32, Given), (new_number, new): (u32, Given)) {
        let (a, b) = (&before.command, &new.command);
        let step = new.view.to_bits().wrapping_sub(before.view.to_bits());
        let keys = |given: &Given| {
            let command = &given.command;
            let keys = [command.jump, command.duck, command.use_key];
            u8::from(keys[0]) | u8::from(keys[1]) << 1 | u8::from(keys[2]) << 2
        };
        let changes = [
            (changed::WALK, [a.forward, a.side] != [b.forward, b.side]),
            // So that -0 comes back too.
            (changed::YAW, a.yaw.to_bits() != b.yaw.to_bits()),
            (changed::PITCH, a.pitch.to_bits() != b.pitch.to_bits()),
            (changed::KEYS, keys(&before) != keys(&new)),
            (changed::ACTIONS, before.actions != new.actions),
            (changed::NUMBER, number.checked_add(1) != Some(new_number)),
            (changed::LONG_STEP, step == USUAL_STEPS[1]),
            (changed::VIEW, !USUAL_STEPS.contains(&step)),
        ];
        let changes = changes.iter().filter(|(_, is_changed)| *is_changed);
        let changes = changes.fold(0, |all, (change, _)| all | change);
        self.bytes.push(changes);
        let has = |change| changes & change != 0;
        if has(changed::NUMBER) {
            self.add_bytes(&new_number.to_le_bytes());
        }
        if has(changed::WALK) {
            self.add_bytes(&[b.forward as u8, b.side as u8]);
        }
        if has(changed::YAW) {
            self.add_bytes(&b.yaw.to_le_bytes());
        }
        if has(changed::PITCH) {
            self.add_bytes(&b.pitch.to_le_bytes());
        }
        if has(changed::KEYS) {
            self.bytes.push(keys(&new));
        }
        if has(changed::ACTIONS) {
            self.add_bytes(&new.actions.to_le_bytes());
        }
        if has(changed::VIEW) {
            self.add_bytes(&new.view.to_bits().to_le_bytes());
        }
    }

    fn add_bytes(&mut self, bytes: &[u8]) {
        self.bytes.extend(bytes);
    }

    /// All texts here are short.
    fn text(&mut self, text: &str) {
        self.add_bytes(&(text.len() as u16).to_le_bytes());
        self.add_bytes(text.as_bytes());
    }

    fn vec3(&mut self, vector: Vec3) {
        for number in vector.to_array() {
            self.add_bytes(&number.to_le_bytes());
        }
    }

    fn value(&mut self, value: &Value) {
        match value {
            Value::Bool(value) => self.add_bytes(&[0, (*value).into()]),
            Value::Number(number) => {
                self.bytes.push(1);
                self.add_bytes(&number.to_le_bytes());
            }
            Value::Text(text) => {
                self.bytes.push(2);
                self.text(text);
            }
            Value::Vector(vector) => {
                self.bytes.push(3);
                self.vec3(*vector);
            }
            Value::Entity(_) => debug_assert!(false, "an entity belongs to one map"),
        }
    }
}
