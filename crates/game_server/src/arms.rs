// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The weapons of the players: when they fire, and what they hit.

use crate::{Player, Server};
use game_shared::protocol::OwnGun;
use glam::Vec3;
use hitboxes::BodyPart;
use physics_api::Command;
use std::collections::BTreeMap;
use std::rc::Rc;
use weapons::{Attack, Event, Flight, Gun, Weapon, directions};
use world::{Explosion, PlayerHit, PlayerId, Projectile, Sound};

/// The speed that a hit gives to things for each point of damage, in metres a second.
const PUSH: f32 = 0.05;

/// The weapon that a player has.
pub struct Armed {
    weapon: Rc<Weapon>,
    pub own: OwnGun,
}

/// A weapon that goes along to another server, where the ticks have other numbers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Luggage {
    pub weapon: String,
    /// Rounds in the magazine.
    pub magazine: u16,
    pub spare: u16,
    /// Ticks until it can fire again.
    pub ready: u32,
    /// Ticks until a reload ends.
    pub reloaded: Option<u32>,
    /// See [`Gun::released`].
    pub released: bool,
    /// See [`OwnGun::threw`].
    pub threw: bool,
    /// How many ticks it is behind those of the server, because the player's commands
    /// come late.
    pub late: u8,
}

impl Luggage {
    /// Being later makes no difference: see `game_shared::protocol::next_gun_tick`.
    const MAX_LATE: u32 = 8;

    pub(crate) fn pack(name: &str, own: &OwnGun, tick: u32) -> Self {
        let left = |moment: u32| (moment.wrapping_sub(own.tick) as i32).max(0) as u32;
        let gun = &own.gun;
        Self {
            weapon: name.into(),
            magazine: gun.magazine,
            spare: gun.spare,
            ready: left(gun.ready),
            reloaded: gun.reloaded.map(left),
            released: gun.released,
            threw: own.threw,
            late: tick.wrapping_sub(own.tick).min(Self::MAX_LATE) as u8,
        }
    }

    /// The numbers can come from a stranger, and the weapon may have changed.
    fn unpack(&self, weapon: &Weapon, tick: u32) -> (Gun, u32, bool) {
        let own_tick = tick.wrapping_sub(u32::from(self.late).min(Self::MAX_LATE));
        let ready = self.ready.min(weapon.ticks_between_shots);
        let mut gun = Gun {
            ready: own_tick.wrapping_add(ready),
            released: self.released,
            ..Gun::new(weapon, own_tick)
        };
        if let Some(ammunition) = &weapon.ammunition {
            gun.magazine = self.magazine.min(ammunition.magazine);
            gun.spare = self.spare;
            let reloaded = self.reloaded.map(|left| left.min(ammunition.reload_ticks));
            gun.reloaded = reloaded.map(|left| own_tick.wrapping_add(left));
        }
        (gun, own_tick, self.threw)
    }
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

    /// Tells the world of a weapon that comes along, before its player joins. Returns
    /// nothing if there is no such weapon here any more.
    pub(crate) fn expect_weapon(
        &mut self,
        player: PlayerId,
        luggage: Option<Luggage>,
    ) -> Option<Luggage> {
        let luggage = luggage?;
        if let Err(error) = self.world.arm(player, Some(&luggage.weapon)) {
            tracing::warn!(%error, "a player's weapon is gone");
            return None;
        }
        Some(luggage)
    }

    /// What someone who joins with this in their luggage has.
    pub(crate) fn unpack(&self, luggage: &Luggage, number: u8) -> Option<Armed> {
        let weapon = Rc::clone(self.arms.weapons.get(&luggage.weapon)?);
        let (gun, tick, threw) = luggage.unpack(&weapon, self.tick);
        let own = OwnGun {
            gun,
            tick,
            player: number,
            arming: 0,
            threw,
        };
        Some(Armed { weapon, own })
    }

    /// Gives players the weapons that logic chose in the last step of the world.
    pub(crate) fn hand_out_weapons(&mut self) {
        for player in self.players.iter_mut().flatten() {
            if !self.world.armings().contains(&player.id) {
                continue;
            }
            player.armings = player.armings.wrapping_add(1);
            let name = self.world.weapon(player.id);
            player.armed = name.and_then(|name| {
                let weapon = Rc::clone(self.arms.weapons.get(name)?);
                // The first command gets the tick of the server.
                let tick = self.tick.wrapping_sub(1);
                let mut gun = Gun::new(&weapon, tick);
                gun.released = !player.fire_held;
                let own = OwnGun {
                    gun,
                    tick,
                    player: player.number,
                    arming: player.armings,
                    threw: false,
                };
                Some(Armed { weapon, own })
            });
        }
    }

    /// Goes on by one command that the player has just run.
    pub(crate) fn use_weapon(&mut self, player: &mut Player, command: &Command) {
        let carries = player.armed.is_some() && self.carried(player.id).is_some();
        let Some(Armed { weapon, own }) = &mut player.armed else {
            return;
        };
        let Some(event) = own.step(weapon, self.tick, command, carries) else {
            return;
        };
        let (weapon, tick) = (Rc::clone(weapon), own.tick);
        if event == Event::Fired {
            self.fire(player, command, &weapon, tick);
        }
        let signs = weapon.signs(event);
        // Nobody hears someone who fell out of the map.
        if let Some(name) = signs.sound
            && let Ok(sound) = Sound::new(name, player.state.eye(), signs.range)
        {
            let by = (player.id, player.last_run);
            self.sounds.add(self.tick, by, sound);
        }
        if let Some(name) = signs.action {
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
        let targets = self.targets_as_seen(player.id, player.view);
        // Of all pellets together.
        let mut hits: Vec<PlayerHit> = Vec::new();
        for direction in ways {
            let by = direction * range;
            let wall = self.physics.borrow().trace(from, by);
            let free = wall.map_or(1.0, |wall| wall.share);
            let hit = self.trace_targets(&targets, from, from + by);
            if let Some(found) = hit.filter(|found| found.hit.share < free) {
                let (victim, part) = (found.player, part_name(found.hit.part));
                match (hits.iter_mut()).find(|hit| (hit.victim, hit.part) == (victim, part)) {
                    Some(hit) => hit.damage += damage,
                    None => hits.push(PlayerHit {
                        victim,
                        shooter: Some(player.id),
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
