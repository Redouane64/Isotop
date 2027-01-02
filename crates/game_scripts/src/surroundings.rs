// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What scripts can find out about players and the space around them, and how they
//! reach players.

use crate::functions::{Host, List, Results, steps, text, to_world, unexpected};
use glam::{Vec2, Vec3};
use script_api::{Kind, MAX_LIST, Parameter, Value};
use world::{
    Actions, Arrival, Burst, Detail, Effect, EntityId, Item, Mark, Message, Player, PlayerId,
    Projectile, Reached, ScreenPlace, ScreenText, Sound, Trace, World,
};

/// How far away a sound is heard unless the script says so, as for doors.
pub const SOUND_RANGE: f64 = 22.0;
/// How far from the middle of the map a line can go, on each axis. What was
/// removed is further away.
const MAX_LINE: f32 = map_api::MAX_COORDINATE;
/// How far `reach` can look, in metres.
const MAX_RADIUS: f32 = 50.0;
/// Of one call. All that hits an entity in a step is added up.
const MAX_STRENGTH: f64 = 1_000_000.0;

impl Host {
    pub(crate) fn player(&self, id: PlayerId) -> Result<&Player, String> {
        let player = self.world.player(id);
        player.ok_or_else(|| "this player has left".into())
    }

    /// The middle of the shapes of an entity.
    fn place(&self, id: EntityId) -> Result<Vec3, String> {
        let body = self.world.body(id).map_err(text)?;
        let middle = (body.bounds.min + body.bounds.max) / 2.0;
        let pose = self.world.pose(id).map_err(text)?;
        Ok(pose.apply(middle))
    }

    /// What the input `name` stands for: a place, or an entity that is there.
    fn place_of(&self, value: &Value, name: &str) -> Result<Vec3, String> {
        match value {
            Value::Vector(place) => Ok(*place),
            Value::Entity(id) => self.place(*id),
            _ => Err(format!("`{name}` must be: vector or entity")),
        }
    }
}

/// Whom something reached, and the shares they get of it.
fn lists<T>(reached: Vec<Reached<T>>, value: fn(T) -> Value) -> (Value, Value) {
    let reached = reached.into_iter().take(MAX_LIST);
    let shares = |reached: Reached<T>| (value(reached.who), Value::Number(reached.share.into()));
    let (who, shares) = reached.map(shares).unzip();
    (Value::List(who), Value::List(shares))
}

pub fn define(list: &mut List) {
    players(list);
    riders(list);
    space(list);
    each_other(list);
    flight(list);
    screen(list);
}

fn players(list: &mut List) {
    let input = Parameter::new;
    let player = || input("player", Kind::Player, "Which one");
    list.while_running(
        "players",
        "Lists everyone who plays, or only those near a place.",
        vec![
            input(
                "near",
                Kind::Vector,
                "A place in the world. The list then begins with whoever is closest to it",
            )
            .optional(),
            input(
                "distance",
                Kind::Number,
                "How close their body has to be to `near`, in metres. Any distance unless given",
            )
            .optional(),
        ],
        vec![input(
            "players",
            Kind::List(&Kind::Player),
            "Empty if there are none",
        )],
        |host, inputs| {
            let distance = match inputs {
                [Value::Nothing, Value::Number(_)] => {
                    return Err("`distance` needs a place, `near`".into());
                }
                [_, Value::Number(distance)] => *distance,
                _ => f64::INFINITY,
            };
            let mut found: Vec<(f64, PlayerId)> = Vec::new();
            for player in host.world.players() {
                let away = match inputs {
                    [Value::Vector(near), _] => {
                        let body = player.state.bounds();
                        // Places can be so far away that a square is infinite.
                        let way = near.clamp(body.min, body.max).as_dvec3() - near.as_dvec3();
                        way.length()
                    }
                    _ => 0.0,
                };
                if away <= distance {
                    found.push((away, player.id));
                }
            }
            found.sort_by(|a, b| a.0.total_cmp(&b.0));
            let found = found.into_iter().map(|(_, id)| Value::Player(id));
            Ok(vec![Value::List(found.collect())])
        },
    );
    list.while_running(
        "is_playing",
        "Tells whether a player is still there. The other functions fail for one who has left.",
        vec![player()],
        vec![input(
            "is_playing",
            Kind::Bool,
            "False for good after they left",
        )],
        |host, inputs| match inputs {
            [Value::Player(id)] => Ok(vec![Value::Bool(host.world.player(*id).is_some())]),
            _ => unexpected(),
        },
    );
    list.while_running(
        "player_place",
        "Tells where a player is.",
        vec![player()],
        vec![
            input("feet", Kind::Vector, "The middle between their feet"),
            input("eyes", Kind::Vector, "Lower while they duck"),
        ],
        |host, inputs| match inputs {
            [Value::Player(id)] => {
                let state = &host.player(*id)?.state;
                let places = [state.position, state.eye()];
                Ok(places.map(Value::Vector).to_vec())
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "player_water",
        "Tells how deep a player is in water, slime or lava.",
        vec![player()],
        vec![
            input(
                "feet",
                Kind::Number,
                "How many metres the surface is above their feet. 0 for someone who is not in it",
            ),
            input(
                "eyes",
                Kind::Number,
                "How many metres it is above their eyes. 0 for someone who can breathe",
            ),
            input(
                "liquid",
                Kind::Text,
                "`water`, `slime` or `lava`. Nothing for someone who is not in any",
            )
            .optional(),
        ],
        |host, inputs| match inputs {
            [Value::Player(id)] => {
                let state = host.player(*id)?.state;
                Ok(match host.world.wet(&state) {
                    Some(wet) => vec![
                        Value::Number(wet.feet.into()),
                        Value::Number(wet.eyes.into()),
                        Value::Text(wet.liquid.name().into()),
                    ],
                    None => vec![Value::Number(0.0), Value::Number(0.0), Value::Nothing],
                })
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "player_animate",
        "Lets a player do something that others see, such as waving, on top of how they \
         move. It replaces the last one.",
        vec![
            player(),
            input(
                "action",
                Kind::Text,
                "One of the actions in the text file beside the model of the players. Nothing \
                 ends the last one",
            )
            .optional(),
        ],
        vec![],
        |host, inputs| {
            let (id, action) = match inputs {
                [Value::Player(id), Value::Text(action)] => (*id, Some(action.as_ref())),
                [Value::Player(id), ..] => (*id, None),
                _ => return unexpected(),
            };
            host.player(id)?;
            host.world.animate(id, action);
            Ok(vec![])
        },
    );
    list.while_running(
        "player_hold",
        "Puts something into the hand of a player, where others see it, instead of what was \
         there. If the item has a [script of its own](item-scripts.md), that begins with its \
         first values, also when the player already held the same one.",
        vec![
            player(),
            input(
                "item",
                Kind::Text,
                "`wrench` for the model `models/wrench.glb`: small letters, digits, `-` and \
                 `_`, at most 32. Nothing takes it away",
            )
            .optional(),
        ],
        vec![],
        |host, inputs| {
            let (id, item) = match inputs {
                [Value::Player(id), Value::Text(item)] => (*id, Some(Item::new(item)?)),
                [Value::Player(id), ..] => (*id, None),
                _ => return unexpected(),
            };
            host.player(id)?;
            host.world.hold(id, item);
            Ok(vec![])
        },
    );
    list.while_running(
        "player_holds",
        "Tells what a player holds.",
        vec![player()],
        vec![input("item", Kind::Text, "As in `player_hold`").optional()],
        |host, inputs| match inputs {
            [Value::Player(id)] => {
                host.player(*id)?;
                let item = host.world.held(*id);
                let item = item.map(|item| Value::Text(item.name().into()));
                Ok(vec![item.unwrap_or(Value::Nothing)])
            }
            _ => unexpected(),
        },
    );
    let action = || {
        let what = "Its name in the file of the game's controls. It has neither `does` nor \
                    `request` there";
        input("action", Kind::Text, what)
    };
    list.while_running(
        "is_held",
        "Tells whether a player holds the key of one of the game's own actions, also if that was \
         only for a moment since the last step.",
        vec![player(), action()],
        vec![input("held", Kind::Bool, "Whether they do")],
        |host, inputs| own_action(host, inputs, |actions| actions.held),
    );
    list.while_running(
        "was_pressed",
        "Tells whether a player pressed the key of one of the game's own actions since the last \
         step. Holding it down is one press.",
        vec![player(), action()],
        vec![input("pressed", Kind::Bool, "Whether they did")],
        |host, inputs| own_action(host, inputs, |actions| actions.pressed),
    );
    list.while_running(
        "player_look",
        "Tells where a player looks.",
        vec![player()],
        vec![input(
            "direction",
            Kind::Vector,
            "From their eyes, with a length of 1",
        )],
        |host, inputs| match inputs {
            [Value::Player(id)] => Ok(vec![Value::Vector(host.player(*id)?.direction)]),
            _ => unexpected(),
        },
    );
    list.while_running(
        "player_speed",
        "Tells how fast a player moves, and where to.",
        vec![player()],
        vec![input(
            "speed",
            Kind::Vector,
            "In metres per second. Without that of a lift under them",
        )],
        |host, inputs| match inputs {
            [Value::Player(id)] => Ok(vec![Value::Vector(host.player(*id)?.state.velocity)]),
            _ => unexpected(),
        },
    );
    list.while_running(
        "push",
        "Gives a player more speed at the end of this step, on top of their own. On the ground it \
         wears off within a second. To lift them off the ground takes more than 4.6 upwards. \
         If they have fallen, all parts of their body get it.",
        vec![
            player(),
            input("speed", Kind::Vector, "In metres per second"),
        ],
        vec![],
        |host, inputs| match inputs {
            [Value::Player(id), Value::Vector(speed)] => {
                host.player(*id)?;
                host.world.push_player(*id, *speed);
                Ok(vec![])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "teleport",
        "Puts a player somewhere at once, standing still. Use `push` afterwards to give them \
         speed. They need room there: without it, nothing happens, and the script can try again \
         in a later step. Other functions find them there from now on. If they have fallen, they stand up \
         there.",
        vec![
            player(),
            input("place", Kind::Vector, "Where their feet arrive"),
            input(
                "direction",
                Kind::Vector,
                "Where they look then, seen from above. As before unless given",
            )
            .optional(),
        ],
        vec![input(
            "had_room",
            Kind::Bool,
            "False if a shape or another player is in that place, or if it is not in the map",
        )],
        |host, inputs| {
            let [Value::Player(id), Value::Vector(place), direction] = inputs else {
                return unexpected();
            };
            host.player(*id)?;
            let yaw = match direction {
                Value::Vector(way) if way.truncate() == Vec2::ZERO => {
                    return Err("`direction` can't go straight up or down".into());
                }
                Value::Vector(way) => Some(way.y.atan2(way.x)),
                _ => None,
            };
            let arrival = Arrival {
                feet: *place,
                yaw,
                keeps_speed: false,
            };
            Ok(vec![Value::Bool(host.world.put_player(*id, arrival))])
        },
    );
    list.while_running(
        "user",
        "Tells which player used, touched, struck or activated an entity last, also through a button or \
         other entities in between.",
        vec![input("entity", Kind::Entity, "Which one")],
        vec![
            input(
                "player",
                Kind::Player,
                "Nothing if it was no player, or one who has left",
            )
            .optional(),
        ],
        |host, inputs| match inputs {
            [Value::Entity(id)] => {
                let user = host.world.user(*id).map_err(text)?;
                Ok(vec![user.map_or(Value::Nothing, Value::Player)])
            }
            _ => unexpected(),
        },
    );
}

fn riders(list: &mut List) {
    let input = Parameter::new;
    list.while_running(
        "riders",
        "Lists the players who stand on the shapes of an entity.",
        vec![input("entity", Kind::Entity, "One with shapes")],
        vec![input(
            "players",
            Kind::List(&Kind::Player),
            "Empty if there are none",
        )],
        |host, inputs| match inputs {
            [Value::Entity(id)] => {
                host.world.body(*id).map_err(text)?;
                let riders = host.world.riders(*id).into_iter();
                Ok(vec![Value::List(riders.map(Value::Player).collect())])
            }
            _ => unexpected(),
        },
    );
}

fn space(list: &mut List) {
    let input = Parameter::new;
    list.while_running(
        "place",
        "Tells where an entity with shapes is in the world.",
        vec![input("entity", Kind::Entity, "Which one")],
        vec![input(
            "place",
            Kind::Vector,
            "The middle of the box around its shapes, wherever they have moved",
        )],
        |host, inputs| match inputs {
            [Value::Entity(id)] => Ok(vec![Value::Vector(host.place(*id)?)]),
            _ => unexpected(),
        },
    );
    let place = |name, description| input(name, Kind::Vector, description);
    list.while_running(
        "trace",
        "Follows a straight line to the first thing it hits: a player, or shapes of the map or \
         an entity. It passes through whatever it starts in, so it can start at `place(self)` or \
         at the eyes of a player.",
        vec![
            place(
                "from",
                "Where it starts, at most 1000 metres from the middle of the map",
            ),
            place("to", "Where it ends, also at most 1000 metres from there"),
        ],
        vec![
            place("place", "Where it hits. Nothing if it gets to its end").optional(),
            place("surface", "Straight out of the surface, with a length of 1").optional(),
            input(
                "entity",
                Kind::Entity,
                "Whose shapes it hits, if they have one",
            )
            .optional(),
            input("player", Kind::Player, "Whom it hits").optional(),
            input(
                "material",
                Kind::Text,
                "What the map calls the texture or material there. Nothing for players and \
                 models",
            )
            .optional(),
        ],
        |host, inputs| {
            let [Value::Vector(from), Value::Vector(to)] = inputs else {
                return unexpected();
            };
            if from.abs().max(to.abs()).max_element() > MAX_LINE {
                return Err(format!("a line can't go further than {MAX_LINE} metres"));
            }
            let hit = host.world.trace(*from, *to);
            Ok([found(hit), vec![material(&host.world, hit)]].concat())
        },
    );
    list.while_running(
        "player_trace",
        "Follows a straight line from the eyes of a player to the first thing it hits, as `trace` \
         does. But the other players are where this player saw them, up to half a second ago, \
         because it takes time until news get to a player and back. So it hits whom they aimed \
         at. It never hits the player themselves.",
        vec![
            input("player", Kind::Player, "From whose eyes"),
            place(
                "direction",
                "Where to, with any length but 0, such as from `player_look`",
            ),
            input(
                "distance",
                Kind::Number,
                "How far in metres, more than 0 and up to 1000",
            ),
        ],
        vec![
            place("place", "Where it hits. Nothing if it gets to its end").optional(),
            place(
                "surface",
                "Straight out of the surface, with a length of 1. For a player, back along the \
                 line",
            )
            .optional(),
            input(
                "entity",
                Kind::Entity,
                "Whose shapes it hits, if they have one",
            )
            .optional(),
            input("player", Kind::Player, "Whom it hits").optional(),
            input(
                "part",
                Kind::Text,
                "What of the player's body: `head`, `chest`, `stomach`, `arms` or `legs`",
            )
            .optional(),
            input(
                "material",
                Kind::Text,
                "What the map calls the texture or material there. Nothing for players and \
                 models",
            )
            .optional(),
        ],
        |host, inputs| {
            let [
                Value::Player(player),
                Value::Vector(direction),
                Value::Number(distance),
            ] = inputs
            else {
                return unexpected();
            };
            host.player(*player)?;
            if !(*distance > 0.0 && *distance <= MAX_LINE.into()) {
                return Err(format!(
                    "`distance` must be more than 0 and up to {MAX_LINE} metres"
                ));
            }
            let direction = direction.try_normalize();
            let direction = direction.ok_or("`direction` points nowhere")?;
            let by = direction * *distance as f32;
            let hit = host.world.trace_as_seen_by(*player, by);
            let part = hit.and_then(|hit| hit.part);
            let part = part.map_or(Value::Nothing, |part| Value::Text(part.into()));
            Ok([found(hit), vec![part, material(&host.world, hit)]].concat())
        },
    );
    list.while_running(
        "reach",
        "Finds the players and entities near a place that nothing hides, the nearest first. All \
         scripts together can follow 1024 lines in a step to find out what is hidden, 1 to 4 for \
         most bodies, and then nothing else is found.",
        vec![
            input(
                "place",
                Kind::Any,
                "A place in the world, or an entity with shapes, for the middle of where it is \
                 now. Its own shapes then hide nothing",
            ),
            input(
                "radius",
                Kind::Number,
                "How close the nearest part of their body has to be, in metres, up to 50",
            ),
        ],
        vec![
            input(
                "entities",
                Kind::List(&Kind::Entity),
                "Those with shapes, at most 1000. Also the one given as `place`",
            ),
            input(
                "entity_shares",
                Kind::List(&Kind::Number),
                "One for each of them: from 1 right at the place to 0 at the radius",
            ),
            input("players", Kind::List(&Kind::Player), "At most 1000"),
            input(
                "player_shares",
                Kind::List(&Kind::Number),
                "One for each of them",
            ),
        ],
        |host, inputs| {
            let [at, Value::Number(radius)] = inputs else {
                return unexpected();
            };
            let place = host.place_of(at, "place")?;
            let radius = *radius as f32;
            if !(radius > 0.0 && radius <= MAX_RADIUS) {
                return Err(format!(
                    "`radius` is from more than 0 to {MAX_RADIUS} metres"
                ));
            }
            let through = match at {
                Value::Entity(id) => Some(*id),
                _ => None,
            };
            let players = host.world.reach_players(place, radius, through);
            let entities = host.world.reach_entities(place, radius, through);
            let (entities, entity_shares) = lists(entities, Value::Entity);
            let (players, player_shares) = lists(players, Value::Player);
            Ok(vec![entities, entity_shares, players, player_shares])
        },
    );
    list.while_running(
        "play_sound",
        "Plays a sound of the project once, for every player near it. All scripts together can \
         start 8 in a step, and more are left out.",
        vec![
            input(
                "sound",
                Kind::Text,
                "`alarm` for the file `sounds/alarm.wav`: small letters, digits, `-` and `_`, at \
                 most 32. Without the file there is silence",
            ),
            input(
                "at",
                Kind::Any,
                "A place in the world, or an entity with shapes, for where it is now",
            ),
            input(
                "distance",
                Kind::Number,
                "How many metres away it becomes silent, up to 1000. 22 unless given",
            )
            .optional(),
            input(
                "material",
                Kind::Text,
                "What it is heard on, as `trace` returns it: if the project has \
                 [another sound](materials.md#surfaces-for-sounds-and-effects) for that, it \
                 plays instead",
            )
            .optional(),
        ],
        vec![],
        |host, inputs| {
            let [Value::Text(sound), at, distance, material] = inputs else {
                return unexpected();
            };
            let place = host.place_of(at, "at")?;
            let distance = match distance {
                Value::Number(distance) => *distance,
                _ => SOUND_RANGE,
            };
            let mut sound = Sound::new(sound, place, distance as f32)?;
            if let Value::Text(material) = material {
                sound = sound.on(material)?;
            }
            host.world.play_sound(sound);
            Ok(vec![])
        },
    );
}

/// What the map calls the material there.
fn material(world: &World, hit: Option<Trace>) -> Value {
    let name = hit.and_then(|hit| world.texture(hit.texture?));
    name.map_or(Value::Nothing, |name| Value::Text(name.into()))
}

/// What both traces return first.
fn found(hit: Option<Trace>) -> Vec<Value> {
    let Some(hit) = hit else {
        return vec![Value::Nothing; 4];
    };
    vec![
        Value::Vector(hit.place),
        Value::Vector(hit.normal),
        hit.entity.map_or(Value::Nothing, Value::Entity),
        hit.player.map_or(Value::Nothing, Value::Player),
    ]
}

/// What entities do to each other, whatever their types.
fn each_other(list: &mut List) {
    let input = Parameter::new;
    let value = |name| {
        let what = "Any value but a list. A text can have 256 bytes";
        input(name, Kind::Any, what).optional()
    };
    list.while_running(
        "tell",
        "Tells something to every entity whose script has a function `told`, also to this one. \
         That gets the message and the values, once and in order, in this step or the next. The \
         last 1024 messages wait for whoever has not heard them.",
        vec![
            input(
                "message",
                Kind::Text,
                "What the scripts of the game call it, in 1 to 64 bytes",
            ),
            value("a"),
            value("b"),
            value("c"),
            value("d"),
            value("e"),
            value("f"),
            value("g"),
            value("h"),
        ],
        vec![],
        |host, inputs| {
            let [Value::Text(message), values @ ..] = inputs else {
                return unexpected();
            };
            let given = values.iter().rposition(|value| *value != Value::Nothing);
            let given = &values[..given.map_or(0, |last| last + 1)];
            let details = given.iter().map(|value| match value {
                Value::Player(player) => Ok(Detail::Player(*player)),
                Value::List(_) => Err("a message can't hold a list".to_string()),
                value => to_world(value).map(Detail::Value),
            });
            let details: Result<Vec<Detail>, String> = details.collect();
            host.world.tell(Message::new(message, details?)?);
            Ok(vec![])
        },
    );
    list.while_running(
        "strike",
        "Gives an entity a blow. Its script hears of it with `struck`, a `breakable` breaks, and a \
         `pushable` gets the push. 1024 blows count in a step.",
        vec![
            input("entity", Kind::Entity, "Which one"),
            input(
                "strength",
                Kind::Number,
                "What that means is up to the game, from 0 to 1000000. Nothing breaks from 0",
            ),
            input(
                "push",
                Kind::Vector,
                "Speed that it gets, in metres per second. None unless given",
            )
            .optional(),
            input("player", Kind::Player, "Who is behind it, if anyone").optional(),
        ],
        vec![],
        |host, inputs| {
            let [Value::Entity(id), Value::Number(strength), push, player] = inputs else {
                return unexpected();
            };
            host.world.type_of(*id).map_err(text)?;
            if !(0.0..=MAX_STRENGTH).contains(strength) {
                return Err(format!("`strength` must be from 0 to {MAX_STRENGTH}"));
            }
            let push = match push {
                Value::Vector(push) => *push,
                _ => Vec3::ZERO,
            };
            let player = host.optional_player(player)?;
            host.world.strike(*id, *strength as f32, push, player);
            Ok(vec![])
        },
    );
}

fn flight(list: &mut List) {
    let input = Parameter::new;
    list.while_running(
        "launch",
        "Lets something fly, such as a ball or a paper plane. The first thing that it hits ends \
         its flight, unless it bounces, and it ends after a minute at the latest. What it does \
         besides is up to its owner. 64 can fly at once, and then the oldest ends.",
        vec![
            input(
                "model",
                Kind::Text,
                "`ball` for the model `models/ball.glb`: small letters, digits, `-` and `_`, at \
                 most 32. Its front, -Y, points where it flies",
            ),
            input("from", Kind::Vector, "Where it starts, outside all shapes"),
            input(
                "speed",
                Kind::Vector,
                "In metres per second, at most 200 in all",
            ),
            input(
                "seconds",
                Kind::Number,
                "When its flight ends by itself. After a minute unless given",
            )
            .optional(),
            input(
                "bounces",
                Kind::Bool,
                "It bounces off whatever it hits, and comes to rest. No unless given",
            )
            .optional(),
            input("falls", Kind::Bool, "Yes unless given").optional(),
            input(
                "player",
                Kind::Player,
                "Whom it passes through for the first quarter of a second, because they launch it",
            )
            .optional(),
            input(
                "owner",
                Kind::Entity,
                "Whose script hears of it, with `flight_hit` and `flight_ended`",
            )
            .optional(),
        ],
        vec![input(
            "flight",
            Kind::Number,
            "Its number, which `flight_hit` and `flight_ended` get. No other flight has it",
        )],
        |host, inputs| {
            let [
                Value::Text(model),
                Value::Vector(position),
                Value::Vector(velocity),
                seconds,
                bounces,
                falls,
                player,
                owner,
            ] = inputs
            else {
                return unexpected();
            };
            let after_ticks = match seconds {
                Value::Number(seconds) => Some(steps(&host.world, *seconds)? as u32),
                _ => None,
            };
            let owner = match owner {
                Value::Entity(id) => {
                    host.world.name(*id).map_err(text)?;
                    Some(*id)
                }
                _ => None,
            };
            let flight = host.world.launch(Projectile {
                model: Item::new(model)?,
                position: *position,
                velocity: *velocity,
                by: host.optional_player(player)?,
                owner,
                falls: *falls != Value::Bool(false),
                bounces: *bounces == Value::Bool(true),
                after_ticks,
            })?;
            Ok(vec![Value::Number(flight.0.into())])
        },
    );
}

/// Red, green and blue as maps write them.
pub(crate) fn rgb(color: Vec3) -> Result<[u8; 3], String> {
    // False for what is not a number.
    let is_right = |part: &f32| (0.0..=255.0).contains(part);
    match color.to_array() {
        parts if parts.iter().all(is_right) => Ok(parts.map(|part| part.round() as u8)),
        _ => Err("a color has red, green and blue from 0 to 255".into()),
    }
}

/// Whether a player has the bit of the action that the script names.
fn own_action(host: &mut Host, inputs: &[Value], bits: fn(Actions) -> u16) -> Results {
    let [Value::Player(id), Value::Text(name)] = inputs else {
        return unexpected();
    };
    let action = host.world.action(name).map_err(text)?;
    let bits = bits(host.player(*id)?.actions);
    Ok(vec![Value::Bool(bits >> action & 1 != 0)])
}

/// What players see besides the world.
fn screen(list: &mut List) {
    let input = Parameter::new;
    let seconds = |what| input("seconds", Kind::Number, what);
    let player = || {
        let what = "Who sees it. Everyone unless given";
        input("player", Kind::Player, what).optional()
    };
    list.while_running(
        "flash_screen",
        "Fills the view with a color, which then fades out. No player sees more than 3 flashes in \
         a second, because that is dangerous for some.",
        vec![
            input(
                "color",
                Kind::Vector,
                "Red, green and blue from 0 to 255, as in maps",
            ),
            seconds("How long it takes to fade out, up to 60"),
            player(),
        ],
        vec![],
        |host, inputs| {
            let [Value::Vector(color), Value::Number(seconds), player] = inputs else {
                return unexpected();
            };
            host.show(Effect::flash(rgb(*color)?, *seconds as f32)?, player)
        },
    );
    list.while_running(
        "cover_screen",
        "Fades the view to a color, which then stays, as at the end of a game. View scripts \
         and menus draw over it. `flash_screen` with the same color lets the view come back, \
         and another `cover_screen` changes the color. Who joins later has not seen it.",
        vec![
            input(
                "color",
                Kind::Vector,
                "Red, green and blue from 0 to 255, as in maps",
            ),
            seconds("How long it takes until nothing else is seen, up to 60"),
            player(),
        ],
        vec![],
        |host, inputs| {
            let [Value::Vector(color), Value::Number(seconds), player] = inputs else {
                return unexpected();
            };
            host.show(Effect::cover(rgb(*color)?, *seconds as f32)?, player)
        },
    );
    list.while_running(
        "burst",
        "Shows glowing pieces that fly apart from a place and shrink, for less than a second. \
         Everyone sees them, but they touch nothing and make no sound. 64 can be seen at once.",
        vec![
            input("place", Kind::Vector, "Where in the world it begins"),
            input(
                "size",
                Kind::Number,
                "How far the pieces fly, in metres, up to 50",
            ),
            input(
                "colors",
                Kind::List(&Kind::Vector),
                "1 to 3, from the hottest in the middle to the coldest: red, green and blue from \
                 0 to 255. From light yellow to dark red unless given",
            )
            .optional(),
        ],
        vec![],
        |host, inputs| {
            let [Value::Vector(place), Value::Number(size), colors] = inputs else {
                return unexpected();
            };
            let colors = match colors {
                Value::List(colors) if !colors.is_empty() => colors.iter(),
                Value::List(_) => return Err("`colors` needs 1 to 3 colors".into()),
                _ => [].iter(),
            };
            let colors = colors.map(|color| match color {
                Value::Vector(color) => rgb(*color),
                _ => Err("a color must be: vector".into()),
            });
            let colors = colors.collect::<Result<Vec<_>, _>>()?;
            host.world.burst(Burst::new(*place, *size as f32, &colors)?);
            Ok(vec![])
        },
    );
    list.while_running(
        "place_mark",
        "Places a flat picture on a surface for every player to see, cut at its edges. If the \
         surface has a material surface name such as `metal`, the client first tries \
         `<picture>_<surface>` and otherwise uses `<picture>`. All scripts together can place 32 \
         in a step.",
        vec![
            input(
                "picture",
                Kind::Text,
                "Material or texture name, such as `scorch` or `spray`: small letters, digits, \
                 `-` and `_`, at most 32",
            ),
            input("at", Kind::Vector, "Where on the surface to place it"),
            input(
                "surface",
                Kind::Vector,
                "Straight out of the surface, as from `trace`",
            ),
            input(
                "size",
                Kind::Number,
                "Width and height in metres, from 0.02 to 20. 0.3 unless given",
            )
            .optional(),
            input(
                "entity",
                Kind::Entity,
                "Entity with shapes that the mark moves with, as from `trace`",
            )
            .optional(),
            input(
                "turn",
                Kind::Number,
                "Turns the mark around `surface`, in degrees. 0 unless given",
            )
            .optional(),
        ],
        vec![],
        |host, inputs| {
            let [
                Value::Text(picture),
                Value::Vector(at),
                Value::Vector(surface),
                size,
                entity,
                turn,
            ] = inputs
            else {
                return unexpected();
            };
            let size = match size {
                Value::Number(size) => *size as f32,
                _ => Mark::DEFAULT_SIZE,
            };
            let entity = match entity {
                Value::Entity(id) => Some(*id),
                _ => None,
            };
            let turn = match turn {
                Value::Number(turn) => (*turn as f32).to_radians(),
                _ => 0.0,
            };
            host.world
                .place_mark_on(picture, *at, *surface, size, turn, entity)?;
            Ok(vec![])
        },
    );
    list.while_running(
        "shake_screen",
        "Shakes the view of players near a place, less with the distance and the time. Where they \
         aim and walk stays the same.",
        vec![
            input("place", Kind::Vector, "Where in the world it is strongest"),
            input(
                "strength",
                Kind::Number,
                "How far the view turns there, in degrees, up to 10. 1 is a lot already",
            ),
            seconds("How long it takes to calm down, up to 60"),
            input(
                "distance",
                Kind::Number,
                "How many metres away nothing shakes, up to 1000. 22 unless given",
            )
            .optional(),
        ],
        vec![],
        |host, inputs| {
            let [
                Value::Vector(place),
                Value::Number(strength),
                Value::Number(seconds),
                distance,
            ] = inputs
            else {
                return unexpected();
            };
            let distance = match distance {
                Value::Number(distance) => *distance,
                _ => SOUND_RANGE,
            };
            let [strength, seconds, distance] = [*strength, *seconds, distance].map(|n| n as f32);
            let shake = Effect::shake(*place, strength, seconds, distance)?;
            host.show(shake, &Value::Nothing)
        },
    );
    list.while_running(
        "show_message",
        "Writes a line in the upper middle of the screen. The last 3 are shown. The same text \
         again only stays longer.",
        vec![
            input(
                "text",
                Kind::Text,
                "At most 200 bytes. Control characters are left out",
            ),
            seconds("How long it stays, up to 60"),
            player(),
        ],
        vec![],
        |host, inputs| {
            let [Value::Text(text), Value::Number(seconds), player] = inputs else {
                return unexpected();
            };
            host.show(Effect::message(text, *seconds as f32)?, player)
        },
    );
    list.while_running(
        "show_text",
        "Keeps a text on the screen, such as a score, until it is replaced or taken away. Players \
         who join later see it too.",
        vec![
            input(
                "place",
                Kind::Text,
                "`top left`, `top`, `top right`, `bottom left`, `bottom` or `bottom right`",
            ),
            input(
                "text",
                Kind::Text,
                "At most 150 bytes in 6 lines. Without one, the place is empty again",
            )
            .optional(),
            input(
                "player",
                Kind::Player,
                "Who sees it, instead of the text for everyone in this place. Everyone unless given",
            )
            .optional(),
        ],
        vec![],
        |host, inputs| {
            let [Value::Text(name), text, player] = inputs else {
                return unexpected();
            };
            let mut places = ScreenPlace::ALL.into_iter();
            let place = places.find(|place| place.name() == name);
            let place = place.ok_or_else(|| {
                let names = ScreenPlace::ALL.map(|place| format!("`{}`", place.name()));
                format!("`place` must be one of: {}", names.join(", "))
            })?;
            let text = match text {
                Value::Text(text) if !text.is_empty() => Some(ScreenText::new(text)?),
                _ => None,
            };
            let player = host.optional_player(player)?;
            host.world.write(place, text, player);
            Ok(vec![])
        },
    );
}

impl Host {
    /// Shows it to one player, or to everyone for `Nothing`.
    fn show(&mut self, effect: Effect, player: &Value) -> Result<Vec<Value>, String> {
        let player = self.optional_player(player)?;
        self.world.show(effect, player);
        Ok(vec![])
    }

    fn optional_player(&self, player: &Value) -> Result<Option<PlayerId>, String> {
        Ok(match player {
            Value::Player(id) => Some(self.player(*id)?.id),
            _ => None,
        })
    }
}
