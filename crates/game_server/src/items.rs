// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The scripts of what players hold. What an item does is up to its script.

use crate::{Player, Server};
use item_scripts::{Act, Input, ItemScripts, ItemState, Turn};
use script_api::{Error, Value};
use world::{Detail, Message, PlayerId, Sound};

/// The state of an item that goes along to another server, where the ticks have other
/// numbers and the script may have others too.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemLuggage {
    /// The item that it belongs to. It counts for no other one.
    pub item: String,
    /// The numbers of the script, by their names.
    pub values: Vec<(String, f32)>,
    pub tilt: Turn,
    /// Ticks since the player took it.
    pub age: u32,
    /// How many ticks it is behind those of the server, because the player's commands
    /// come late.
    pub late: u8,
    /// See [`ItemState::held`] and [`ItemState::blocked`].
    pub held: u16,
    pub blocked: u16,
}

impl ItemLuggage {
    /// Being later makes no difference to [`ItemScripts::step`].
    const MAX_LATE: u32 = 8;

    pub(crate) fn pack(server: &Server, player: &Player) -> Option<Self> {
        let state = player.item?;
        let item = server.world.held(player.id)?.name();
        let names = server.item_scripts.state_names(item).iter();
        Some(Self {
            item: item.into(),
            values: names.cloned().zip(state.values).collect(),
            tilt: state.tilt,
            age: state.tick.wrapping_sub(state.start),
            late: server.tick.wrapping_sub(state.tick).min(Self::MAX_LATE) as u8,
            held: state.held,
            blocked: state.blocked,
        })
    }
}

impl Server {
    /// The scripts of the items that players can hold. Until then, there are none. They
    /// need the same actions, in the same order, as [`set_actions`](Self::set_actions).
    /// Whoever already holds something begins anew with it.
    pub fn set_item_scripts(&mut self, scripts: ItemScripts) {
        self.item_scripts = scripts;
        for player in self.players.iter_mut().flatten() {
            let item = self.world.held(player.id);
            let next = self.tick.wrapping_add(1);
            player.take(item.and_then(|item| {
                self.item_scripts
                    .start(item.name(), next, player.actions_held)
            }));
        }
    }

    /// Takes over what changed in the files of the item scripts while the game runs, as
    /// [`ItemScripts::reload`] does. What players hold goes on. If its script has other
    /// states now, they get it anew, with the numbers whose names are still there.
    pub fn reload_item_scripts(&mut self, files: Vec<(String, String)>) -> Vec<Error> {
        self.stop_recording_changed();
        let pack = |player: &Option<Player>| ItemLuggage::pack(self, player.as_ref()?);
        let before: Vec<_> = self.players.iter().map(pack).collect();
        let errors = self.item_scripts.reload(files);
        for (place, luggage) in before.into_iter().enumerate() {
            let state = self.players[place].as_ref().and_then(|player| {
                let item = self.world.held(player.id)?.name();
                let Some(luggage) = &luggage else {
                    let next = self.tick.wrapping_add(1);
                    return self.item_scripts.start(item, next, player.actions_held);
                };
                let old = luggage.values.iter().map(|(name, _)| name);
                let is_same = old.eq(self.item_scripts.state_names(item));
                (!is_same).then(|| self.unpack_item(player.id, Some(luggage)))?
            });
            if let (Some(state), Some(player)) = (state, &mut self.players[place]) {
                player.take(Some(state));
            }
        }
        errors
    }

    /// The item of someone who joins and already holds one, perhaps with numbers from
    /// before. What the script no longer has is left out.
    pub(crate) fn unpack_item(
        &self,
        player: PlayerId,
        luggage: Option<&ItemLuggage>,
    ) -> Option<ItemState> {
        let item = self.world.held(player)?.name();
        let next = self.tick.wrapping_add(1);
        let mut state = self.item_scripts.start(item, next, 0)?;
        let Some(luggage) = luggage.filter(|luggage| luggage.item == item) else {
            return Some(state);
        };
        let names = self.item_scripts.state_names(item);
        for (name, value) in names.iter().zip(&mut state.values) {
            let mut old = luggage.values.iter();
            if let Some((_, old)) = old.find(|(old, _)| old == name) {
                *value = *old;
            }
        }
        let late = u32::from(luggage.late).min(ItemLuggage::MAX_LATE);
        state.tick = self.tick.wrapping_sub(late);
        state.start = state.tick.wrapping_sub(luggage.age);
        state.tilt = luggage.tilt;
        (state.held, state.blocked) = (luggage.held, luggage.blocked);
        Some(state)
    }

    /// Begins the scripts of what players got in the last step of the world.
    pub(crate) fn hand_out_items(&mut self) {
        for player in self.players.iter_mut().flatten() {
            if self.world.holdings().contains(&player.id) {
                let item = self.world.held(player.id);
                player.take(item.and_then(|item| {
                    // The first command can still run in this tick.
                    self.item_scripts
                        .start(item.name(), self.tick, player.actions_held)
                }));
            }
        }
    }

    /// Goes on by one command that the player has just run, with these actions held.
    pub(crate) fn use_item(&mut self, player: &mut Player, actions: u16) {
        if player.item.is_none() {
            return;
        }
        // They are busy too with what the player controls, and limp after a fall.
        let hands_free = self.carried(player.id).is_none()
            && self.world.controlled(player.id).is_none()
            && !self.falling.is_fallen(player.id);
        let (Some(state), Some(item)) = (&mut player.item, self.world.held(player.id)) else {
            return;
        };
        let input = Input {
            tick: self.tick,
            held: actions,
            hands_free,
        };
        let outcome = self.item_scripts.step(item.name(), state, input);
        for sound in outcome.sounds {
            // Nobody hears someone who fell out of the map.
            if let Ok(sound) = Sound::new(&sound.name, player.state.eye(), sound.distance) {
                let by = (player.id, player.last_run);
                self.sounds.add(self.tick, by, sound);
            }
        }
        match outcome.act {
            Some(Act::Begin(name)) => self.begin(player, &name),
            Some(Act::End) => player.begin(0, self.next_snapshot()),
            None => {}
        }
        for message in outcome.messages {
            let mut details = vec![Detail::Player(player.id)];
            details.extend(message.values.into_iter().map(detail));
            match Message::new(&message.name, details) {
                Ok(message) => self.world.tell(message),
                Err(error) => tracing::debug!(error, "an item script told nothing"),
            }
        }
    }
}

fn detail(value: Value) -> Detail {
    Detail::Value(match value {
        Value::Bool(value) => value.into(),
        Value::Number(number) => number.into(),
        Value::Text(text) => text.as_str().into(),
        Value::Vector(vector) => vector.into(),
        Value::Entity(id) => id.into(),
        // Item scripts can't tell the last two.
        Value::Nothing | Value::Player(_) | Value::List(_) => world::Value::Entity(None),
    })
}

impl Player {
    fn take(&mut self, item: Option<ItemState>) {
        self.takings = self.takings.wrapping_add(1);
        self.item = item;
    }
}
