// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The weapons of the players: when they fire, and what they hit.

use crate::{Player, Server};
use game_shared::protocol::{OwnGun, next_gun_tick};
use glam::Vec3;
use hitboxes::BodyPart;
use physics_api::Command;
use std::collections::BTreeMap;
use std::rc::Rc;
use weapons::{Attack, Event, Flight, Gun, Weapon, directions};
use world::{Explosion, PlayerHit, Projectile, Sound};

/// How far away a shot is heard, and a click or a reload, in metres.
const SHOT_RANGE: f32 = 80.0;
const CLICK_RANGE: f32 = 15.0;
/// The speed that a hit gives to things for each point of damage, in metres a second.
const PUSH: f32 = 0.05;

/// The weapon that a player has.
pub struct Armed {
    weapon: Rc<Weapon>,
    gun: Gun,
    /// The tick that the gun got last.
    tick: u32,
    /// The button that is held threw something, so it doesn't fire.
    threw: bool,
}

/// The weapons that there are.
#[derive(Default)]
pub struct Arms {
    weapons: BTreeMap<String, Rc<Weapon>>,
}

impl Server {
    /// The weapons that players can get, by name. Until then, there are none.
    pub fn set_weapons(&mut self, weapons: BTreeMap<String, Weapon>) {
        let models = weapons.iter();
        let models = models.map(|(name, weapon)| (name.clone(), weapon.model.clone()));
        self.world.set_weapons(models.collect());
        let weapons = weapons.into_iter();
        let weapons = weapons.map(|(name, weapon)| (name, Rc::new(weapon)));
        self.arms.weapons = weapons.collect();
    }

    /// Gives players the weapons that logic chose in the last step of the world.
    pub(crate) fn hand_out_weapons(&mut self) {
        for player in self.players.iter_mut().flatten() {
            if !self.world.armings().contains(&player.id) {
                continue;
            }
            let name = self.world.weapon(player.id);
            player.armed = name.and_then(|name| {
                let weapon = Rc::clone(self.arms.weapons.get(name)?);
                // The first command gets the tick of the server.
                let tick = self.tick.wrapping_sub(1);
                let mut gun = Gun::new(&weapon, tick);
                gun.released = !player.fire_held;
                Some(Armed {
                    weapon,
                    gun,
                    tick,
                    threw: false,
                })
            });
        }
    }

    /// Goes on by one command that the player has just run.
    pub(crate) fn use_weapon(&mut self, player: &mut Player, command: &Command) {
        // Whoever carries something has no hand free.
        let carries = player.armed.is_some() && self.carried(player.id).is_some();
        let Some(armed) = &mut player.armed else {
            return;
        };
        armed.tick = next_gun_tick(armed.tick, self.tick);
        armed.threw = command.fire && (armed.threw || carries);
        let fires = command.fire && !armed.threw;
        let reloads = command.reload && !carries;
        let event = (armed.gun).step(&armed.weapon, armed.tick, fires, reloads);
        let (weapon, tick) = (Rc::clone(&armed.weapon), armed.tick);
        let (sound, range, action) = match event {
            Some(Event::Fired) => {
                self.fire(player, command, &weapon, tick);
                (&weapon.sounds.fire, SHOT_RANGE, &weapon.actions.fire)
            }
            Some(Event::Empty) => (&weapon.sounds.empty, CLICK_RANGE, &None),
            Some(Event::ReloadBegan) => {
                let (sounds, actions) = (&weapon.sounds, &weapon.actions);
                (&sounds.reload, CLICK_RANGE, &actions.reload)
            }
            Some(Event::ReloadEnded) | None => return,
        };
        // Nobody hears someone who fell out of the map.
        if let Some(name) = sound
            && let Ok(sound) = Sound::new(name, player.state.eye(), range)
        {
            self.sounds.add(self.tick, sound);
        }
        if let Some(name) = action {
            self.begin(player, name);
        }
    }

    fn fire(&mut self, player: &Player, command: &Command, weapon: &Weapon, tick: u32) {
        let from = player.state.eye();
        let look = (command.yaw, command.pitch);
        let ways = |pellets, spread| directions(pellets, spread, look, tick, player.number.into());
        let (damage, range, ways) = match &weapon.attack {
            Attack::Bullets {
                damage,
                range,
                pellets,
                spread,
            } => (*damage, *range, ways(*pellets, *spread)),
            Attack::Melee { damage, range } => (*damage, *range, ways(1, 0.0)),
            Attack::Projectile(flight) => {
                return self.launch(player, weapon, flight, false, ways(1, 0.0));
            }
            Attack::Thrown(flight) => {
                return self.launch(player, weapon, flight, true, ways(1, 0.0));
            }
        };
        // Of all pellets together.
        let mut hits: Vec<PlayerHit> = Vec::new();
        for direction in ways {
            let by = direction * range;
            let wall = self.physics.borrow().trace(from, by);
            let free = wall.map_or(1.0, |wall| wall.share);
            let hit = self.trace_as_seen(player.id, player.view, from, from + by);
            if let Some(found) = hit.filter(|found| found.hit.share < free) {
                let (victim, part) = (found.player, part_name(found.hit.part));
                match (hits.iter_mut()).find(|hit| (hit.victim, hit.part) == (victim, part)) {
                    Some(hit) => hit.damage += damage,
                    None => hits.push(PlayerHit {
                        victim,
                        shooter: player.id,
                        damage,
                        part,
                    }),
                }
            } else if let Some(id) = wall.and_then(|wall| self.world.entity_of(wall.mover?)) {
                let push = direction * damage * PUSH;
                self.world.strike(id, damage, push, Some(player.id));
            }
        }
        for hit in hits {
            self.world.hit_player(hit);
        }
    }

    /// `falls` is for what is thrown. The rest flies straight.
    fn launch(
        &mut self,
        player: &Player,
        weapon: &Weapon,
        flight: &Flight,
        falls: bool,
        ways: impl Iterator<Item = Vec3>,
    ) {
        for direction in ways {
            let explosion = flight.explosion.as_ref().map(|explosion| Explosion {
                after_ticks: explosion.after_ticks,
                radius: explosion.radius,
                damage: explosion.damage,
                sound: explosion.sound.clone(),
            });
            let launched = self.world.launch(Projectile {
                model: weapon.model.clone(),
                position: player.state.eye(),
                velocity: direction * flight.speed,
                by: Some(player.id),
                falls,
                bounces: flight.bounces,
                damage: flight.damage,
                explosion,
            });
            // Someone can fall out of the map while they throw.
            if let Err(error) = launched {
                tracing::debug!(%error, "nothing was launched");
            }
        }
    }
}

impl Armed {
    /// What the player `number` is told about it.
    pub fn own(&self, number: u8) -> OwnGun {
        OwnGun {
            gun: self.gun,
            tick: self.tick,
            player: number,
        }
    }
}

/// As scripts and `player.hitboxes.toml` call it.
fn part_name(part: BodyPart) -> &'static str {
    match part {
        BodyPart::Head => "head",
        BodyPart::Chest => "chest",
        BodyPart::Stomach => "stomach",
        BodyPart::Arms => "arms",
        BodyPart::Legs => "legs",
    }
}
