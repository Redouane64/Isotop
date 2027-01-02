// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the entities of a map do while `run-game` plays it.

use crate::maps::rounded;
use game_shared::TICKS_PER_SECOND;
use map_api::Map;
use physics_api::Pose;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use world::{EntityId, Owner, PlayerId, Shine, World};

/// Those that come back unless the input says how many.
const EVENTS: usize = 100;
/// Lines that scripts write, of one entity and of all together, so that those that write
/// at every tick leave room for everything else.
const MAX_LINES_OF_ONE: usize = 10;
const MAX_LINES: usize = 50;
/// Those kept until they are sorted. An entity that comes to rest is only noticed later.
/// Nobody can ask for more.
const MAX_KEPT: usize = 1000;
/// Entities in a row that the world may have left out, so that a hostile map can't make
/// the search long.
const MAX_SKIPPED: usize = 1000;
/// How far something has to go to count as moved, in metres.
const MOVED: f32 = 0.01;
/// It rests once it has gone less than this for so many ticks.
const RESTS: f32 = 0.001;
const REST_TICKS: u32 = TICKS_PER_SECOND / 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum What {
    /// A link or a script started it.
    Activated,
    /// It worked as a button.
    Pressed,
    /// It began to move.
    Moved,
    /// It stopped moving.
    Rested,
    /// It broke.
    Broke,
    /// Its logic began to fail, such as a script with a mistake.
    Failed,
    /// Its script wrote a line with `log`.
    Logged,
    /// Something took it out of the game, such as a script.
    Removed,
    /// Its lights went on, or shine in another way.
    Lit,
    /// Its lights went out.
    Dark,
    /// A sound of it that goes on began or changed.
    Sounding,
    /// Its sound that went on ended.
    Silent,
}

impl What {
    /// After "has not".
    pub fn done(self) -> &'static str {
        match self {
            Self::Activated => "been activated",
            Self::Pressed => "been pressed",
            Self::Moved => "moved",
            Self::Rested => "come to rest",
            Self::Broke => "broken",
            Self::Failed => "failed",
            Self::Logged => "written anything with log",
            Self::Removed => "been removed",
            Self::Lit => "been lit",
            Self::Dark => "gone dark",
            Self::Sounding => "begun to sound",
            Self::Silent => "gone silent",
        }
    }
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Event {
    /// How long after the player appeared. 0 for what happened before.
    seconds: f64,
    /// What the entity did.
    what: What,
    /// Its name, if it has one.
    name: Option<String>,
    /// Its type.
    #[serde(rename = "type")]
    type_name: String,
    /// Its line in the map. Not known for what a script made.
    line: Option<usize>,
    /// How far it is from where the map puts it, in metres, when it began to move or
    /// came to rest.
    #[serde(skip_serializing_if = "Option::is_none")]
    offset: Option<[f64; 3]>,
    /// Why it failed, what its script wrote, how its lights shine if they flicker, or what
    /// sounds and how loud, from 0 to 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    /// Who used, touched, struck or started it last, themselves or through a link. Only
    /// with several players.
    #[serde(skip_serializing_if = "Option::is_none")]
    player: Option<String>,
}

/// Which events of a game come back.
#[derive(Default, Deserialize, JsonSchema)]
pub struct Chosen {
    /// Only what these entities did, by their names, or by their types for all of a type.
    /// Everything unless given.
    #[serde(default)]
    #[schemars(length(max = 32))]
    of: Vec<String>,
    /// Only these kinds, as in `what`. All unless given.
    #[serde(default)]
    what: Vec<What>,
    /// How many at most. 100 unless given.
    #[serde(default)]
    #[schemars(range(min = 0, max = MAX_KEPT))]
    limit: Option<usize>,
    /// The last ones instead of the first.
    #[serde(default)]
    newest: bool,
}

impl Chosen {
    fn has(&self, watched: &Watched, what: What) -> bool {
        let is_named =
            |name: &String| watched.name.as_ref() == Some(name) || watched.type_name == *name;
        (self.of.is_empty() || self.of.iter().any(is_named))
            && (self.what.is_empty() || self.what.contains(&what))
    }
}

/// The events that were asked for, and how many there were.
#[derive(Default)]
pub struct Events {
    pub listed: Vec<Event>,
    /// All, also those that nobody asked for.
    pub count: usize,
    /// Those that were asked for and are not listed.
    pub left_out: usize,
}

struct Watched {
    name: Option<String>,
    type_name: String,
    line: Option<usize>,
    /// Where it last rested.
    rested: Pose,
    is_moving: bool,
    /// Where it was, and since when it has been close to there.
    near: (Pose, u32),
    pressed: Option<u32>,
    /// The last tick at which something started it.
    activated: Option<u32>,
    /// How many lines its script wrote.
    lines: usize,
    shine: Shine,
    /// What goes on, as an event tells it.
    sounds: Option<String>,
}

/// Looks at the world after every tick, and changes nothing in it.
pub struct Watcher {
    known: HashMap<EntityId, Watched>,
    chosen: Chosen,
    events: VecDeque<(u32, Event)>,
    count: usize,
    /// How many of them were asked for.
    wanted: usize,
    /// How many lines of scripts are among the events.
    lines: usize,
    /// When the player appeared.
    start: u32,
    /// How many ticks the maps before this one were played.
    before: u32,
    /// Whether events say which player was behind them.
    names_players: bool,
    /// What somebody waits for, by the name of the entity, and when it happened last.
    awaited: HashMap<(String, What), Option<u32>>,
}

impl Watcher {
    /// Before the first tick of a world that was made from this map.
    pub fn new(world: &World, map: &Map, chosen: Chosen) -> Self {
        let mut known = HashMap::new();
        // In the same order, without those that were skipped.
        let mut left = &map.entities[..];
        for id in world.ids() {
            let mut watched = Watched::new(world, id);
            let is_it = |entity: &map_api::Entity| {
                let mut names = entity.properties.iter().filter(|(key, _)| key == "name");
                let name = names.next_back().map(|(_, name)| &**name);
                entity.type_name == watched.type_name
                    && name.unwrap_or_default() == watched.name.as_deref().unwrap_or_default()
            };
            if let Some(i) = left.iter().take(MAX_SKIPPED).position(is_it) {
                watched.line = left[i].line;
                left = &left[i + 1..];
            }
            known.insert(id, watched);
        }
        Self {
            known,
            chosen,
            events: VecDeque::new(),
            count: 0,
            wanted: 0,
            lines: 0,
            start: u32::MAX,
            before: 0,
            names_players: false,
            awaited: HashMap::new(),
        }
    }

    /// The game goes on in another world, which was made from this map. The one before
    /// ended at the tick `ticks`.
    pub fn change_map(&mut self, ticks: u32, world: &World, map: &Map) {
        let chosen = std::mem::take(&mut self.chosen);
        let new = Self::new(world, map, chosen);
        self.known = new.known;
        self.chosen = new.chosen;
        self.before = self.before.saturating_add(ticks);
    }

    /// The tick of the world, counted over all maps of the game, as [`last`](Self::last)
    /// counts.
    pub fn tick(&self, world: &World) -> u32 {
        world.tick().saturating_add(self.before)
    }

    /// From now on, events say which player was behind them.
    pub fn name_players(&mut self) {
        self.names_players = true;
    }

    /// Remembers for [`last`](Self::last) when this happens to an entity with this name.
    pub fn wait_for(&mut self, name: &str, what: What) {
        self.awaited.insert((name.into(), what), None);
    }

    /// The last tick at which this happened, since the game began. It can be noticed a little
    /// later. `None` also if nobody [waits for it](Self::wait_for).
    pub fn last(&self, name: &str, what: What) -> Option<u32> {
        *self.awaited.get(&(name.into(), what))?
    }

    fn note(&mut self, tick: u32, id: EntityId, what: What) {
        let name = self.known.get(&id).and_then(|known| known.name.as_ref());
        // Most games have nobody who waits.
        if let Some(name) = name.filter(|_| !self.awaited.is_empty())
            && let Some(last) = self.awaited.get_mut(&(name.clone(), what))
        {
            *last = (*last).max(Some(tick.saturating_add(self.before)));
        }
    }

    /// The time counts from here.
    pub fn start(&mut self, world: &World) {
        self.start = world.tick();
    }

    /// One more that is not listed.
    fn count(&mut self, id: EntityId, what: What) {
        self.count += 1;
        let watched = self.known.get(&id);
        if watched.is_some_and(|watched| self.chosen.has(watched, what)) {
            self.wanted += 1;
        }
    }

    /// After each tick.
    pub fn look(&mut self, world: &World) {
        let tick = world.tick();
        let mut broken: Vec<_> = world.broken().iter().copied().collect();
        // So that the same game always gives the same answer.
        broken.sort_by_key(|id| id.to_bits());
        for id in broken {
            self.add(world, tick, id, What::Broke, None, None);
        }
        let known = self.known.keys().copied();
        let mut gone: Vec<_> = known.filter(|id| !world.contains(*id)).collect();
        gone.sort_by_key(|id| id.to_bits());
        for id in &gone {
            if !world.broken().contains(id) {
                self.add(world, tick, *id, What::Removed, None, None);
            }
        }
        for id in &world.happened().activated {
            if let Some(watched) = self.watched(world, *id) {
                // Something can start it again and again.
                let before = watched.activated.replace(tick);
                match before.is_none_or(|before| tick - before > REST_TICKS) {
                    true => self.add(world, tick, *id, What::Activated, None, None),
                    false => self.note(tick, *id, What::Activated),
                }
            }
        }
        for (id, text) in &world.happened().logged {
            let Some(watched) = self.watched(world, *id) else {
                continue;
            };
            watched.lines += 1;
            if watched.lines <= MAX_LINES_OF_ONE && self.lines < MAX_LINES {
                self.lines += 1;
                self.add(world, tick, *id, What::Logged, None, Some(text.clone()));
            } else {
                self.count(*id, What::Logged);
                self.note(tick, *id, What::Logged);
            }
        }
        for (id, why) in &world.happened().failed {
            if self.watched(world, *id).is_some() {
                self.add(world, tick, *id, What::Failed, None, Some(why.clone()));
            }
        }
        for id in gone {
            self.known.remove(&id);
        }
        for id in world.ids() {
            // Also those without shapes, to notice when they are removed.
            // Lights that the map switches off before the game begins are no events.
            let has_begun = self.start != u32::MAX;
            let Some(watched) = self.watched(world, id) else {
                continue;
            };
            let shine = world.shine(id);
            let is_new = shine != watched.shine;
            watched.shine = shine.clone();
            if is_new && has_begun {
                let (what, how) = match shine.letters() {
                    "z" => (What::Lit, None),
                    letters if letters.bytes().all(|letter| letter == b'a') => (What::Dark, None),
                    letters => (What::Lit, Some(letters.into())),
                };
                self.add(world, tick, id, what, None, how);
            }
            let sounds = sounds_of(world, id);
            if let Some(watched) = self.known.get_mut(&id)
                && watched.sounds != sounds
            {
                watched.sounds = sounds.clone();
                if has_begun {
                    let what = sounds.as_ref().map_or(What::Silent, |_| What::Sounding);
                    self.add(world, tick, id, what, None, sounds);
                }
            }
            let Some(watched) = self.known.get_mut(&id) else {
                continue;
            };
            let Ok(body) = world.body(id) else {
                continue;
            };
            let pose = body.motion.at(tick, world.paths());
            let was_pressed = body.pressed.is_some() && body.pressed != watched.pressed;
            watched.pressed = body.pressed;
            let (near, since) = watched.near;
            if apart(pose, near) > RESTS {
                watched.near = (pose, tick);
            }
            let mut moved = None;
            if !watched.is_moving && apart(pose, watched.rested) > MOVED {
                watched.is_moving = true;
                moved = Some((tick, What::Moved));
            } else if watched.is_moving && apart(pose, near) <= RESTS && tick - since >= REST_TICKS
            {
                watched.rest(pose);
                moved = Some((since, What::Rested));
            }
            if was_pressed {
                self.add(world, tick, id, What::Pressed, None, None);
            }
            if let Some((tick, what)) = moved {
                self.add(world, tick, id, what, Some(pose), None);
            }
        }
    }

    /// The events that were asked for, sorted by time.
    pub fn finish(mut self, world: &World) -> Events {
        // What has just arrived would only count as resting a little later.
        for id in world.ids() {
            let Ok(body) = world.body(id) else {
                continue;
            };
            let tick = world.tick();
            let Some(watched) = self.known.get(&id).filter(|watched| watched.is_moving) else {
                continue;
            };
            if !body.loose && body.motion.has_arrived(tick) {
                let (pose, since) = watched.near;
                self.add(world, since, id, What::Rested, Some(pose), None);
            }
        }
        let mut events = Vec::from(self.events);
        events.sort_by_key(|(tick, _)| *tick);
        let limit = self.chosen.limit.unwrap_or(EVENTS);
        if self.chosen.newest {
            events.drain(..events.len().saturating_sub(limit));
        }
        let listed = events.into_iter().take(limit);
        let listed: Vec<_> = listed.map(|(_, event)| event).collect();
        Events {
            left_out: self.wanted - listed.len(),
            listed,
            count: self.count,
        }
    }

    fn watched(&mut self, world: &World, id: EntityId) -> Option<&mut Watched> {
        if world.contains(id) {
            let new = || Watched::new(world, id);
            self.known.entry(id).or_insert_with(new);
        }
        self.known.get_mut(&id)
    }

    fn add(
        &mut self,
        world: &World,
        tick: u32,
        id: EntityId,
        what: What,
        pose: Option<Pose>,
        message: Option<String>,
    ) {
        self.note(tick, id, what);
        let Some(watched) = self.known.get(&id) else {
            return;
        };
        self.count += 1;
        if !self.chosen.has(watched, what) {
            return;
        }
        self.wanted += 1;
        if self.events.len() >= MAX_KEPT {
            match self.chosen.newest {
                true => self.events.pop_front(),
                false => return,
            };
        }
        let tick = tick.saturating_add(self.before);
        let seconds = f64::from(tick.saturating_sub(self.start)) / f64::from(TICKS_PER_SECOND);
        let player = user_of(world, id).filter(|_| self.names_players);
        let player = player.and_then(|player| world.listed(player));
        let event = Event {
            seconds: (seconds * 100.0).round() / 100.0,
            what,
            name: watched.name.clone(),
            type_name: watched.type_name.clone(),
            line: watched.line,
            offset: pose.map(|pose| rounded(pose.place())),
            message,
            player: player.map(|listed| listed.name.as_str().into()),
        };
        self.events.push_back((tick, event));
    }
}

/// Also of what the last step took out.
fn user_of(world: &World, id: EntityId) -> Option<PlayerId> {
    let mut removed = world.happened().removed.iter();
    let removed = removed.find(|(other, _)| *other == id);
    let user = removed.map(|(_, user)| *user);
    user.or_else(|| world.user(id).ok().flatten())
}

/// Its sound that goes on and that of its area, each with its volume, such as `hum 0.5`.
fn sounds_of(world: &World, id: EntityId) -> Option<String> {
    let own = world.ongoing_of(Owner::Entity(id)).map(|own| &own.sound);
    let own = own.map(|sound| (sound.name(), sound.volume()));
    let area = world.sound_area(id);
    let area = area.and_then(|area| Some((area.sound()?, area.volume())));
    let heard = own.into_iter().chain(area);
    let heard = heard.filter(|(_, volume)| *volume > 0.0);
    let texts: Vec<_> = heard
        .map(|(name, volume)| format!("{name} {volume}"))
        .collect();
    (!texts.is_empty()).then(|| texts.join(", "))
}

/// In metres, or in radians if something turned more than it moved.
fn apart(a: Pose, b: Pose) -> f32 {
    let b = b.around(a.pivot());
    let turn = match a.turn() == b.turn() {
        true => 0.0,
        false => a.turn().angle_between(b.turn()),
    };
    a.place().distance(b.place()).max(turn)
}

impl Watched {
    fn new(world: &World, id: EntityId) -> Self {
        let body = world.body(id).ok();
        let pose = world.pose(id).unwrap_or_default();
        let name = world.name(id).unwrap_or_default();
        Self {
            name: (!name.is_empty()).then(|| name.into()),
            type_name: world.type_of(id).map_or("", |known| known.name()).into(),
            line: None,
            rested: pose,
            is_moving: false,
            near: (pose, world.tick()),
            pressed: body.and_then(|body| body.pressed),
            activated: None,
            lines: 0,
            shine: world.shine(id),
            // What sounds from the start is an event too if the game has begun.
            sounds: None,
        }
    }

    fn rest(&mut self, pose: Pose) {
        self.is_moving = false;
        self.rested = pose;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use world::{Carrier, EntityType, EntityTypes, OngoingSound, SoundArea, Vec3};

    #[test]
    fn sounds_that_go_on_are_events_when_they_change() {
        let mut types = EntityTypes::default();
        types.register(EntityType::new("fan", "")).unwrap();
        let mut world = World::new(types, Duration::from_millis(10));
        let fan = world.create("fan").unwrap();
        let hum = |world: &mut World, volume| {
            let sound = OngoingSound::new("hum", 9.0, volume, 1.0).unwrap();
            let here = Carrier::Place(Vec3::ZERO);
            world.set_ongoing(Owner::Entity(fan), here, sound).unwrap();
        };
        let mut watcher = Watcher::new(&world, &Map::default(), Chosen::default());
        hum(&mut world, 1.0);
        watcher.look(&world);
        watcher.start(&world);
        watcher.look(&world);
        for volume in [0.5, 0.5, 0.0, 0.25] {
            hum(&mut world, volume);
            watcher.look(&world);
        }
        let corners = [Vec3::ZERO, Vec3::ONE];
        let area = SoundArea::new(corners, Some("rain"), 1.0, 0.0, 0.0).unwrap();
        world.set_sound_area(fan, Some(area)).unwrap();
        watcher.look(&world);
        world.take_ongoing(Owner::Entity(fan));
        world.set_sound_area(fan, None).unwrap();
        watcher.look(&world);
        let events = watcher.finish(&world).listed;
        let told = events.iter().map(|e| (e.what, e.message.as_deref()));
        let wanted = [
            (What::Sounding, Some("hum 0.5")),
            (What::Silent, None),
            (What::Sounding, Some("hum 0.25")),
            (What::Sounding, Some("hum 0.25, rain 1")),
            (What::Silent, None),
        ];
        assert_eq!(told.collect::<Vec<_>>(), wanted);
    }
}
