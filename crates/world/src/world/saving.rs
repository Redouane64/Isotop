// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Turns a world into what the file of a saved game has for it. [`super::restoring`] does
//! the opposite.

use super::{Entity, World};
use crate::messages::Messages;
use crate::{
    Body, Carrier, Control, Detail, EntityId, Flying, Follows, Message, Owner, PlayerId,
    ScreenPlace, Shining, Sounding, Value,
};
use glam::Quat;
use paths::Paths;
use physics_api::{Faces, Motion, Pose, Way};
use save_format::{self as file, Apart, Ref, Who};
use std::collections::{BTreeMap, HashMap};

impl World {
    /// Everything that the world needs to go on later, for [`restore`](Self::restore).
    /// Call it between steps.
    ///
    /// Left out is what only counts for one step, such as sounds that are heard once, flashes,
    /// the lights and sounds of what flies, what [`keep`](Self::keep) keeps, and everything
    /// about players. To the entities they have left: they let go of what they used and
    /// carried. Who has [fallen](Self::fallen) is up to the program that runs the world, and
    /// so is what tells maps apart: the checksum and the number for saves.
    pub fn save(&self) -> file::State {
        self.save_with(&[])
    }

    /// The same, but these players stay. Each comes with what they use: what they have
    /// pressed and not released. Where they are, and the numbers of their items, are up to
    /// the program that runs the world.
    pub fn save_with(&self, players: &[(PlayerId, Option<EntityId>)]) -> file::State {
        let mut saver = Saver::new(self, players.iter().map(|(id, _)| *id).collect());
        saver.state(players)
    }

    fn entities(&self) -> impl Iterator<Item = (EntityId, &Entity)> {
        self.ids()
            .filter_map(|id| Some((id, self.entity(id).ok()?)))
    }

    /// Whether an entity has this id or had it once, so that no later one gets it.
    fn was_given(&self, id: EntityId) -> bool {
        let slot = self.slots.get(id.index as usize);
        slot.is_some_and(|slot| {
            id.generation < slot.generation
                || id.generation == slot.generation && slot.entity.is_some()
        })
    }
}

struct Saver<'a> {
    world: &'a World,
    players: Vec<PlayerId>,
    /// The position of each entity in the file, by its slot.
    places: Vec<u32>,
    /// The numbers of those that were removed.
    gone: HashMap<EntityId, u32>,
}

impl<'a> Saver<'a> {
    fn new(world: &'a World, players: Vec<PlayerId>) -> Self {
        let mut places = vec![0; world.slots.len()];
        for (place, id) in world.ids().enumerate() {
            places[id.index as usize] = place as u32;
        }
        Self {
            world,
            players,
            places,
            gone: HashMap::new(),
        }
    }

    fn state(&mut self, players: &[(PlayerId, Option<EntityId>)]) -> file::State {
        let world = self.world;
        let waiting = |entity: &Entity| world.messages.waiting(entity.messages_heard);
        // Without logic, nobody hears them.
        let listeners = world.entities().filter(|(_, entity)| {
            let entity_type = &world.types.list[entity.type_index];
            entity_type.logic.is_some()
        });
        let messages = listeners.map(|(_, entity)| waiting(entity)).max();
        let messages = messages.unwrap_or(0);

        // The position of each type in the file.
        let used = world.entities().map(|(_, entity)| entity.type_index);
        let used = used.chain(world.from_map.iter().map(|one| one.type_index));
        let mut types: BTreeMap<usize, u32> = used.map(|index| (index, 0)).collect();
        for (place, saved) in types.values_mut().enumerate() {
            *saved = place as u32;
        }

        let entities = world.entities().map(|(id, entity)| {
            let is_held = players.iter().any(|(_, using)| *using == Some(id));
            file::Entity {
                released: entity.released || entity.holders > 0 && !is_held,
                unheard: waiting(entity).min(messages) as u32,
                ..self.entity(types[&entity.type_index], entity)
            }
        });
        let entities = entities.collect();
        let from_map = world.from_map.iter().map(|one| file::MapEntity {
            kind: types[&one.type_index],
            name: one.name.clone(),
            checksum: if one.name.is_empty() { one.checksum } else { 0 },
            entity: self.known(one.id),
        });
        let from_map = from_map.collect();
        file::State {
            map: file::Map {
                checksum: 0,
                saves: 0,
                entities: from_map,
            },
            types: types.keys().map(|index| self.entity_type(*index)).collect(),
            entities,
            world: self.world(messages),
            players: (players.iter())
                .map(|(id, using)| self.player(*id, *using))
                .collect(),
            bodies: Apart(Vec::new()),
        }
    }

    fn entity_type(&self, index: usize) -> file::Type {
        let entity_type = &self.world.types.list[index];
        let properties = entity_type.properties().iter();
        file::Type {
            name: entity_type.name().into(),
            properties: properties.map(|property| property.name.clone()).collect(),
        }
    }

    fn world(&mut self, messages: usize) -> file::World {
        let world = self.world;
        let music = world.music.iter().map(|(id, track)| file::Music {
            entity: self.known(*id),
            track: track.name().into(),
        });
        let music = music.collect();
        let shines = world.shines.iter().map(|(id, shine)| file::Shine {
            entity: self.known(*id),
            letters: shine.letters().into(),
        });
        let shines = shines.collect();
        let strengths = world.strengths.iter().map(|(id, strength)| file::Strength {
            entity: self.known(*id),
            from: strength.from(),
            to: strength.to(),
            start: strength.start(),
            ticks: strength.ticks(),
        });
        let strengths = strengths.collect();
        let lights = world.lights.steady.iter();
        let lights = lights.filter_map(|(owner, shining)| self.light(*owner, shining));
        let lights = lights.collect();
        let sounds = world.ongoing.sounds.iter();
        let sounds = sounds.filter_map(|(owner, sounding)| self.sound(*owner, sounding));
        let sounds = sounds.collect();
        let areas = world.ongoing.areas.iter();
        let areas = areas.map(|(id, (_, area))| file::Area {
            entity: self.known(*id),
            corners: area.corners().map(|corner| corner.to_array()),
            sound: area.sound().map(Into::into),
            volume: area.volume(),
            echo: area.echo(),
            fade: area.fade(),
        });
        let areas = areas.collect();
        let Messages { last, .. } = &world.messages;
        let last = last.iter().skip(last.len() - messages);
        let messages = last.map(|message| self.message(message)).collect();
        let flights = world.projectiles.list.iter();
        let flights = flights.map(|flying| self.flight(flying)).collect();
        file::World {
            ticks: world.steps,
            random: world.random,
            music,
            shines,
            strengths,
            lights: Apart(lights),
            sounds: Apart(sounds),
            areas: Apart(areas),
            texts: self.texts(None),
            messages,
            flights,
            next_flight: world.projectiles.next,
        }
    }

    /// One that was given at some time.
    fn known(&mut self, id: EntityId) -> Ref {
        if self.world.contains(id) {
            return Ref(self.places[id.index as usize]);
        }
        let next = (self.world.count() + self.gone.len()) as u32;
        Ref(*self.gone.entry(id).or_insert(next))
    }

    fn there(&mut self, id: EntityId) -> Option<Ref> {
        self.world.contains(id).then(|| self.known(id))
    }

    fn who(&self, id: PlayerId) -> Who {
        let place = self.players.iter().position(|other| *other == id);
        place.map_or(Who::Left, |place| Who::Player(place as u32))
    }

    /// Only those who have not left.
    fn present(&self, players: &[PlayerId]) -> Vec<Who> {
        let players = players.iter().map(|id| self.who(*id));
        players.filter(|who| *who != Who::Left).collect()
    }

    fn value(&mut self, value: &Value) -> file::Value {
        match value {
            Value::Bool(value) => file::Value::Bool(*value),
            Value::Number(value) => file::Value::Number(*value),
            Value::Text(value) => file::Value::Text(value.clone()),
            Value::Vector(value) => file::Value::Vector(value.to_array()),
            Value::Entity(id) => {
                let id = id.filter(|id| self.world.was_given(*id));
                file::Value::Entity(id.map(|id| self.known(id)))
            }
        }
    }

    fn message(&mut self, message: &Message) -> file::Message {
        let values = message.values().iter().map(|value| match value {
            Detail::Value(value) => file::Detail::Value(self.value(value)),
            Detail::Player(player) => file::Detail::Player(self.who(*player)),
        });
        file::Message {
            values: values.collect(),
            name: message.name().into(),
        }
    }

    /// What someone has on the screen, or everyone.
    fn texts(&self, player: Option<PlayerId>) -> Apart<Vec<file::Text>> {
        let texts = ScreenPlace::ALL.into_iter().filter_map(|place| {
            let text = self.world.screens.0.get(&(player, place))?;
            Some(file::Text {
                place: screen_place(place),
                text: text.as_str().into(),
            })
        });
        Apart(texts.collect())
    }

    fn player(&mut self, id: PlayerId, using: Option<EntityId>) -> file::Player {
        let control = self.world.controlled(id);
        file::Player {
            position: [0.0; 3],
            velocity: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            walk: [0; 2],
            on_ground: false,
            ducked: false,
            jump_held: false,
            off_ladder: false,
            use_held: false,
            uses: using.and_then(|id| self.there(id)),
            holds: self.world.held(id).map(|item| item.name().into()),
            item: None,
            controls: control.map(|control| self.control(*control)),
            texts: self.texts(Some(id)),
        }
    }

    fn control(&mut self, control: Control) -> file::Control {
        file::Control {
            entity: self.known(control.entity),
            camera: control.camera.map(|camera| camera.to_array()),
            limits: control.limits.map(|limits| file::Limits {
                yaw: limits.yaw,
                pitch: limits.pitch,
                aside: limits.aside,
                upward: limits.upward,
            }),
            before: control.before,
        }
    }

    fn entity(&mut self, kind: u32, entity: &Entity) -> file::Entity {
        let paths = &self.world.paths;
        let strikes = entity.strikes.iter().map(|(by, strength)| file::Strike {
            by: by.map(|by| self.who(by)),
            strength: strength.min(f32::MAX),
        });
        let strikes = strikes.collect();
        let news = &entity.flight_news;
        let hits = news.hits.iter().map(|hit| file::Hit {
            flight: hit.flight.0,
            place: hit.place.to_array(),
            entity: hit.entity.and_then(|id| self.there(id)),
            player: hit.player.map(|id| self.who(id)),
        });
        let hits = hits.collect();
        let ends = news.ends.iter().map(|(flight, place)| file::End {
            flight: flight.0,
            place: place.to_array(),
        });
        file::Entity {
            kind,
            name: entity.name.clone(),
            values: entity.values.iter().map(|v| self.value(v)).collect(),
            shapes: entity.body.as_ref().map(|body| self.shapes(body)),
            starts: !entity.noticed.start,
            activated: entity.activated,
            pressed: entity.pressed,
            released: entity.released,
            user: entity.user.map(|id| self.who(id)),
            blocked: entity.blocked,
            changed: entity.changed,
            arrived: entity.noticed.arrival.map(|motion| way(motion, paths)),
            touching: self.present(&entity.noticed.touching),
            riding: self.present(&entity.noticed.riding),
            strikes,
            blow_strength: entity.blow.strength,
            blow_push: entity.blow.push.to_array(),
            unheard: 0,
            hits,
            ends: ends.collect(),
        }
    }

    fn shapes(&mut self, body: &Body) -> file::Shapes {
        let follows = body.follows;
        let follows = follows.filter(|follows| self.world.was_given(follows.leader));
        file::Shapes {
            motion: way(body.motion, &self.world.paths),
            jumped: body.jumped,
            hidden: body.hidden,
            solid: body.is_there,
            blocked: body.blocked,
            loose: body.loose,
            carried_by: body.carried_by.map(|id| self.who(id)),
            free: body.free.map(|free| file::Free {
                velocity: free.velocity.to_array(),
                spin: free.spin.to_array(),
                floats: free.floats,
                rests: free.rests,
            }),
            pressed: body.pressed,
            follows: follows.map(|follows| self.follows(&follows)),
        }
    }

    fn follows(&mut self, follows: &Follows) -> file::Follows {
        let paths = &self.world.paths;
        file::Follows {
            leader: self.known(follows.leader),
            distance: follows.distance,
            axles: follows.axles,
            faces: follows.faces.map(faces),
            spot: follows.spot.map(|spot| file::Spot {
                path: paths.name(spot.path).into(),
                home: spot.home,
                home_path: other_path(paths, spot.path, spot.home_path),
                behind: spot.behind,
            }),
        }
    }

    fn flight(&mut self, flying: &Flying) -> file::Flight {
        let (launch, path) = (&flying.launch, &flying.path);
        file::Flight {
            number: flying.id.0,
            model: launch.model.name().into(),
            position: launch.position.to_array(),
            velocity: launch.velocity.to_array(),
            by: launch.by.map(|id| self.who(id)),
            owner: launch.owner.and_then(|id| self.there(id)),
            falls: launch.falls,
            bounces: launch.bounces,
            after_ticks: launch.after_ticks,
            from: path.from.to_array(),
            from_velocity: path.velocity.to_array(),
            fall: path.fall,
            start: path.start,
            part: path.part,
            since: flying.since,
            rests: flying.rests,
        }
    }

    /// `None` if one of them doesn't stay.
    fn carried(&mut self, owner: Owner, carrier: Carrier) -> Option<(file::Owner, file::Carrier)> {
        let player = |saver: &Self, id| Some(saver.who(id)).filter(|who| *who != Who::Left);
        let owner = match owner {
            Owner::Player(id) => file::Owner::Player(player(self, id)?),
            Owner::Entity(id) => file::Owner::Entity(self.there(id)?),
            Owner::Flight(_) => return None,
        };
        let carrier = match carrier {
            Carrier::Player(id) => file::Carrier::Player(player(self, id)?),
            Carrier::Entity(id) => {
                self.world.body(id).ok()?;
                file::Carrier::Entity(self.known(id))
            }
            Carrier::Place(place) => file::Carrier::Place(place.to_array()),
            Carrier::Flight(_) => return None,
        };
        Some((owner, carrier))
    }

    fn light(&mut self, owner: Owner, shining: &Shining) -> Option<file::Light> {
        let (owner, carrier) = self.carried(owner, shining.carrier)?;
        let light = &shining.light;
        Some(file::Light {
            owner,
            carrier,
            since: shining.since,
            color: light.color(),
            brightness: light.brightness(),
            radius: light.radius(),
            offset: light.offset().to_array(),
            beam: light.beam().map(|beam| file::Beam {
                angle: beam.angle,
                direction: beam.direction.to_array(),
            }),
        })
    }

    fn sound(&mut self, owner: Owner, sounding: &Sounding) -> Option<file::Sound> {
        let (owner, carrier) = self.carried(owner, sounding.carrier)?;
        let sound = &sounding.sound;
        Some(file::Sound {
            owner,
            carrier,
            name: sound.name().into(),
            range: sound.range(),
            volume: sound.volume(),
            fade: sound.fade(),
        })
    }
}

fn screen_place(place: ScreenPlace) -> file::ScreenPlace {
    match place {
        ScreenPlace::TopLeft => file::ScreenPlace::TopLeft,
        ScreenPlace::Top => file::ScreenPlace::Top,
        ScreenPlace::TopRight => file::ScreenPlace::TopRight,
        ScreenPlace::BottomLeft => file::ScreenPlace::BottomLeft,
        ScreenPlace::Bottom => file::ScreenPlace::Bottom,
        ScreenPlace::BottomRight => file::ScreenPlace::BottomRight,
    }
}

fn faces(faces: Faces) -> file::Faces {
    match faces {
        Faces::Nowhere => file::Faces::Nowhere,
        Faces::Sides => file::Faces::Sides,
        Faces::Everywhere => file::Faces::Everywhere,
    }
}

/// The name of the path that something was on first, if it is no longer there.
fn other_path(paths: &Paths, now: u16, first: u16) -> Option<String> {
    (now != first).then(|| paths.name(first).into())
}

fn pose(pose: Pose) -> file::Pose {
    file::Pose {
        place: pose.place().to_array(),
        turn: Quat::to_array(&pose.turn()),
        pivot: pose.pivot().to_array(),
    }
}

fn way(motion: Motion, paths: &Paths) -> file::Motion {
    match motion.way() {
        Way::Still(still) => file::Motion::Still(pose(still)),
        Way::Line(line) => file::Motion::Line(file::Line {
            from: pose(line.from),
            to: line.to.to_array(),
            start: line.start,
            ticks: line.ticks,
        }),
        Way::Turn(turn) => file::Motion::Turn(file::Turn {
            base: pose(turn.base),
            axis: turn.axis.to_array(),
            from: turn.from,
            to: turn.to,
            start: turn.start,
            speed: turn.speed,
        }),
        Way::Follow(follow) => file::Motion::Follow(file::Follow {
            path: paths.name(follow.path).into(),
            home: follow.home,
            home_path: other_path(paths, follow.path, follow.home_path),
            from: follow.from,
            to: follow.to,
            start: follow.start,
            enter: follow.enter,
            speed: follow.speed,
            gain: follow.gain,
            axles: follow.axles,
            faces: faces(follow.faces),
        }),
        Way::Tumble(tumble) => file::Motion::Tumble(file::Tumble {
            from: pose(tumble.from),
            to: tumble.to.to_array(),
            turn: tumble.turn.to_array(),
            start: tumble.start,
            ticks: tumble.ticks,
        }),
        Way::Broken { pose: at, tick } => file::Motion::Broken(file::Broken {
            pose: pose(at),
            tick,
        }),
    }
}
