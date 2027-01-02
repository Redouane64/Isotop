// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What scripts on the server can call.

use crate::definition::{Definition, NEVER, TIMER};
use crate::{
    allowed, carrying, control, drawing, falling, lights, paths, saving, surroundings, talk,
};
use physics_api::{Motion, Turn};
use script_api::{Function, Functions, Kind, MAX_LIST, Parameter, Value};
use std::mem;
use std::time::Duration;
use world::{EntityId, EntityTypes, Role, Shine, Strength, Vec3, World};

/// Bytes of a text that an entity keeps or the log gets. Together with the
/// limits for properties and entities, it bounds what scripts can store: about 512 MB.
pub const MAX_TEXT: usize = 1024;
/// Scripts can't create more when the world has this many.
const MAX_ENTITIES: usize = 4096;
/// Lines in the log for all scripts together, in this many steps: about a minute.
const MAX_LINES: usize = 100;
const LOG_STEPS: u64 = 3600;

/// What the functions work on: either the definition of a type while a script is
/// loaded, or the world while it runs.
pub struct Host {
    /// Only while a script is loaded.
    pub(crate) definition: Option<Definition>,
    /// Empty while a script is loaded.
    pub(crate) world: World,
    log: Log,
    /// The one that the script runs for.
    entity: Option<EntityId>,
    /// The type and the file of the script.
    type_name: String,
    file: String,
}

/// How many lines scripts have written lately.
#[derive(Default)]
pub struct Log {
    period: u64,
    lines: usize,
}

impl Host {
    pub(crate) fn loading() -> Self {
        Self {
            definition: Some(Definition::default()),
            world: no_world(),
            log: Log::default(),
            entity: None,
            type_name: String::new(),
            file: String::new(),
        }
    }

    /// Takes the world for one call. [`Self::give_back`] returns it.
    pub(crate) fn running(
        world: &mut World,
        log: &mut Log,
        entity: EntityId,
        type_name: &str,
        file: &str,
    ) -> Self {
        Self {
            definition: None,
            world: mem::replace(world, no_world()),
            log: mem::take(log),
            entity: Some(entity),
            type_name: type_name.into(),
            file: file.into(),
        }
    }

    pub(crate) fn give_back(self, world: &mut World, log: &mut Log) {
        *world = self.world;
        *log = self.log;
    }

    fn check_running(&self) -> Result<(), String> {
        match self.definition {
            Some(_) => Err("this only works in a function that the engine calls".into()),
            None => Ok(()),
        }
    }

    /// The logic of other types relies on what it remembers. `what` is what the script
    /// tried, and `instead` what works.
    fn check_own(&self, id: EntityId, what: &str, instead: &str) -> Result<(), String> {
        let other = self.world.type_of(id).map_err(text)?;
        let name = other.name();
        match (name == self.type_name, other.script()) {
            (true, _) => Ok(()),
            (false, Some(_)) => Err(format!("only the script of `{name}` can {what}: {instead}")),
            (false, None) => Err(format!(
                "only the engine can {what}, because `{name}` is a type of its own: \
                 `activate` the entity instead"
            )),
        }
    }

    fn write_log(&mut self, text: &str, line: Option<usize>) {
        if let Some(entity) = self.entity {
            self.world.add_logged(entity, text);
        }
        let period = self.world.steps() / LOG_STEPS;
        if period != self.log.period {
            self.log = Log { period, lines: 0 };
        }
        self.log.lines += 1;
        let script = &self.file;
        if self.log.lines <= MAX_LINES {
            tracing::info!(script, line, text, "a script says");
        } else if self.log.lines == MAX_LINES + 1 {
            tracing::warn!(
                script,
                "scripts say too much, so the rest of this minute is left out"
            );
        }
    }
}

fn no_world() -> World {
    World::new(EntityTypes::default(), Duration::ZERO)
}

pub(crate) fn text(error: world::Error) -> String {
    error.to_string()
}

pub fn short(text: &str) -> Result<(), String> {
    match text.len() <= MAX_TEXT {
        true => Ok(()),
        false => Err(format!("a text can have {MAX_TEXT} bytes")),
    }
}

pub(crate) fn to_world(value: &Value) -> Result<world::Value, String> {
    Ok(match value {
        Value::Nothing => world::Value::Entity(None),
        Value::Entity(id) => (*id).into(),
        Value::Bool(value) => (*value).into(),
        Value::Number(number) => (*number).into(),
        Value::Vector(vector) => (*vector).into(),
        Value::Text(text) => {
            short(text)?;
            text.as_str().into()
        }
        // The first is gone when a game is loaded, and the second has no size.
        Value::Player(_) => return Err("an entity can't remember a player".into()),
        Value::List(_) => return Err("an entity can't remember a list".into()),
    })
}

pub(crate) fn to_script(value: &world::Value) -> Value {
    match value {
        world::Value::Bool(value) => Value::Bool(*value),
        world::Value::Number(number) => Value::Number(*number),
        world::Value::Text(text) => Value::Text(text.clone()),
        world::Value::Vector(vector) => Value::Vector(*vector),
        world::Value::Entity(None) => Value::Nothing,
        world::Value::Entity(Some(id)) => Value::Entity(*id),
    }
}

/// `script_api` has checked the inputs, so this only happens if a description
/// does not fit its logic.
pub(crate) fn unexpected<T>() -> Result<T, String> {
    Err("the engine got other inputs than it describes".into())
}

pub(crate) type Results = Result<Vec<Value>, String>;

/// Everything that a script on the server can call.
pub fn functions() -> Functions<Host> {
    let mut list = List(Functions::default());
    define(&mut list);
    allowed::define(&mut list);
    entities(&mut list);
    hiding(&mut list);
    shining(&mut list);
    strengths(&mut list);
    engine(&mut list);
    paths::define(&mut list);
    surroundings::define(&mut list);
    control::define(&mut list);
    falling::define(&mut list);
    carrying::define(&mut list);
    lights::define(&mut list);
    saving::define(&mut list);
    talk::define(&mut list);
    drawing::define(&mut list);
    list.0
}

pub(crate) struct List(Functions<Host>);

impl List {
    fn add(
        &mut self,
        name: &'static str,
        description: &'static str,
        inputs: Vec<Parameter>,
        results: Vec<Parameter>,
        logic: impl Fn(&mut Host, &[Value]) -> Results + Send + Sync + 'static,
    ) {
        let function = Function {
            name,
            description,
            inputs,
            results,
        };
        let added = self.0.register(function, logic);
        added.expect("the functions of the engine are described well");
    }

    /// Only for the part of a script outside its functions.
    pub(crate) fn while_loading(
        &mut self,
        name: &'static str,
        description: &'static str,
        inputs: Vec<Parameter>,
        logic: impl Fn(&mut Definition, &[Value]) -> Result<(), String> + Send + Sync + 'static,
    ) {
        let logic = move |host: &mut Host, inputs: &[Value]| {
            let definition = host.definition.as_mut();
            let definition = definition.ok_or("this only works outside every function")?;
            logic(definition, inputs).map(|()| Vec::new())
        };
        self.add(name, description, inputs, Vec::new(), logic);
    }

    /// Only for the functions of a script.
    pub(crate) fn while_running(
        &mut self,
        name: &'static str,
        description: &'static str,
        inputs: Vec<Parameter>,
        results: Vec<Parameter>,
        logic: impl Fn(&mut Host, &[Value]) -> Results + Send + Sync + 'static,
    ) {
        let logic = move |host: &mut Host, inputs: &[Value]| {
            host.check_running()?;
            logic(host, inputs)
        };
        self.add(name, description, inputs, results, logic);
    }
}

fn define(list: &mut List) {
    let input = Parameter::new;
    let property = || input("property", Kind::Text, "Its name");
    let default = || {
        let what = "What it is at first, which also decides its kind. Nothing for an entity";
        input("default", Kind::Any, what).optional()
    };
    let about = || input("description", Kind::Text, "What it is for");
    list.while_loading(
        "entity_type",
        "Names the type of entity that this script defines. Comes before the other functions.",
        vec![
            input("name", Kind::Text, "What maps call it"),
            input("description", Kind::Text, "What it does"),
        ],
        |definition, inputs| match inputs {
            [Value::Text(name), Value::Text(about)] => definition.name(name, about),
            _ => unexpected(),
        },
    );
    list.while_loading(
        "property",
        "Adds a property that maps can set.",
        vec![property(), default(), about()],
        |definition, inputs| match inputs {
            [Value::Text(name), default, Value::Text(about)] => {
                let default = to_world(default)?;
                definition.check_property(name, &default, about)?;
                definition.change(|t| t.property(name, default, about))
            }
            _ => unexpected(),
        },
    );
    list.while_loading(
        "state",
        "Adds a property that maps can't set. Everything that an entity has to remember belongs \
         in one, because variables of the script are lost when it starts again.",
        vec![property(), default(), about()],
        |definition, inputs| match inputs {
            [Value::Text(name), default, Value::Text(about)] => {
                let default = to_world(default)?;
                definition.check_property(name, &default, about)?;
                definition.change(|t| t.state(name, default, about))
            }
            _ => unexpected(),
        },
    );
    list.while_loading(
        "links",
        "Adds a property with the names of entities that this one activates.",
        vec![property(), about()],
        |definition, inputs| match inputs {
            [Value::Text(name), Value::Text(about)] => {
                definition.check_property(name, &"".into(), about)?;
                definition.change(|t| t.links(name, about))
            }
            _ => unexpected(),
        },
    );
    list.while_loading(
        "share",
        "Lets the game of every player know a property added before, so that view scripts can \
         read it with `shared_value`. It only works for entities with a name, and not for \
         references to entities. Players get nothing in place of a text longer than 128 bytes.",
        vec![property()],
        |definition, inputs| match inputs {
            [Value::Text(name)] => {
                definition.check_shared(name)?;
                definition.change(|t| t.shares(name))
            }
            _ => unexpected(),
        },
    );
    list.while_loading(
        "needs_shapes",
        "Says that this type does nothing without shapes in the map, so that a map without them \
         gets a warning.",
        vec![],
        |definition, _| definition.change(|t| t.needs_shapes()),
    );
}

fn entities(list: &mut List) {
    let input = Parameter::new;
    let entity = || input("entity", Kind::Entity, "Which one");
    let property = || input("property", Kind::Text, "The name of the property");
    list.while_running(
        "get",
        "Reads a property of any entity.",
        vec![entity(), property()],
        vec![input("value", Kind::Any, "Nothing for an entity that is not set").optional()],
        |host, inputs| match inputs {
            [Value::Entity(id), Value::Text(property)] => {
                let value = host.world.value(*id, property).map_err(text)?;
                Ok(vec![to_script(value)])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "set",
        "Changes a property of any entity. It keeps its kind. Only the script of a type can \
         change what it added with `state`. For the state of another type, `tell` a message \
         that its script hears with `told`, or make it a `property` there.",
        vec![
            entity(),
            property(),
            input("value", Kind::Any, "Nothing for no entity").optional(),
        ],
        vec![],
        |host, inputs| match inputs {
            [Value::Entity(id), Value::Text(property), value] => {
                let entity_type = host.world.type_of(*id).map_err(text)?;
                let mut properties = entity_type.properties().iter();
                let found = properties.find(|p| p.name == *property);
                if found.is_some_and(|p| p.role == Role::State) {
                    host.check_own(
                        *id,
                        &format!("change its state `{property}`"),
                        "`tell` a message that it hears with `told`, or make it a `property` \
                         there, which any script can `set`",
                    )?;
                }
                let value = to_world(value)?;
                let by_other = host.world.type_of(*id).map_err(text)?.name() != host.type_name;
                let changes = host.world.value(*id, property).map_err(text)? != &value;
                host.world.set(*id, property, value).map_err(text)?;
                if by_other && changes {
                    host.world.mark_changed(*id).map_err(text)?;
                }
                Ok(vec![])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "offset",
        "Tells how far the shapes of an entity are from where the map puts them.",
        vec![entity()],
        vec![input("offset", Kind::Vector, "In metres")],
        |host, inputs| match inputs {
            [Value::Entity(id)] => {
                let pose = host.world.pose(*id).map_err(text)?;
                Ok(vec![Value::Vector(pose.place())])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "size",
        "Tells how large the shapes of an entity are, so that a script need not know the map.",
        vec![entity()],
        vec![
            input(
                "size",
                Kind::Vector,
                "Of the box around them, in metres along the axes of the map, as the map puts them",
            ),
            input(
                "middle",
                Kind::Vector,
                "Of that box, where the map puts them. `place` tells where it is now",
            ),
        ],
        |host, inputs| match inputs {
            [Value::Entity(id)] => {
                let bounds = host.world.body(*id).map_err(text)?.bounds;
                let size = Value::Vector(bounds.max - bounds.min);
                Ok(vec![size, Value::Vector((bounds.min + bounds.max) / 2.0)])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "move_to",
        "Moves the shapes of an entity in a straight line. They stop if something is in the way. \
         Without a speed they are there at the end of this step, without a sound and without \
         pushing or carrying anyone. If a player is in that place, they stay hidden until it is \
         free.",
        vec![
            entity(),
            input(
                "offset",
                Kind::Vector,
                "In metres from where the map puts them",
            ),
            input(
                "speed",
                Kind::Number,
                "Metres per second. At once unless given",
            )
            .optional(),
            input(
                "delay",
                Kind::Number,
                "Seconds until they start. With 0.25, distant players see even the start smoothly",
            )
            .optional(),
        ],
        vec![],
        |host, inputs| match inputs {
            [Value::Entity(id), Value::Vector(offset), speed, delay] => {
                let here = host.world.pose(*id).map_err(text)?;
                let speed = match (speed, delay) {
                    (Value::Number(speed), _) => *speed,
                    (_, Value::Number(_)) => return Err("`delay` needs a `speed`".into()),
                    _ => {
                        host.world
                            .body_mut(*id)
                            .map_err(text)?
                            .jump(here.moved_to(*offset));
                        return Ok(vec![]);
                    }
                };
                let delay = match delay {
                    Value::Number(seconds) => steps(&host.world, *seconds)? as u32,
                    _ => 0,
                };
                let now = host.world.tick();
                let per_step = speed * host.world.step_length().as_secs_f64();
                let body = host.world.body_mut(*id).map_err(text)?;
                let start = now.saturating_add(delay);
                body.motion = Motion::line(here, *offset, start, per_step as f32);
                Ok(vec![])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "turned",
        "Tells how far the shapes of an entity are turned from how the map puts them.",
        vec![entity(), axis()],
        vec![input(
            "degrees",
            Kind::Number,
            "Seen against the axis, to the left. Negative to the right",
        )],
        |host, inputs| match inputs {
            [Value::Entity(id), axis] => {
                let pivot = host.world.pose(*id).map_err(text)?.pivot();
                let turn = turned(&host.world, *id, pivot, axis)?;
                Ok(vec![Value::Number(turn.from.to_degrees().into())])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "turn_to",
        "Turns the shapes of an entity around a line. They stop if something is in the way. \
         Without a speed they are there at the end of this step, without a sound and without \
         pushing or carrying anyone. If a player is in that place, they stay hidden until it is \
         free.",
        vec![
            entity(),
            input(
                "degrees",
                Kind::Number,
                "From how the map puts them. Seen against the axis, to the left. Negative to the \
                 right. Can be more than a whole turn",
            ),
            input(
                "speed",
                Kind::Number,
                "Degrees per second. At once unless given. No part goes faster than 36 metres per \
                 second",
            )
            .optional(),
            input(
                "delay",
                Kind::Number,
                "Seconds until they start. With 0.25, distant players see even the start smoothly",
            )
            .optional(),
            input(
                "hinge",
                Kind::Vector,
                "A place on the line, where the map puts it. The middle of the shapes unless given",
            )
            .optional(),
            axis(),
        ],
        vec![],
        |host, inputs| match inputs {
            [
                Value::Entity(id),
                Value::Number(degrees),
                speed,
                delay,
                hinge,
                axis,
            ] => {
                let bounds = host.world.body(*id).map_err(text)?.bounds;
                let hinge = match hinge {
                    Value::Vector(hinge) => *hinge,
                    _ => (bounds.min + bounds.max) / 2.0,
                };
                let here = turned(&host.world, *id, hinge, axis)?;
                let per_step = match speed {
                    Value::Number(speed) => speed * host.world.step_length().as_secs_f64(),
                    _ if matches!(delay, Value::Number(_)) => {
                        return Err("`delay` needs a `speed`".into());
                    }
                    _ => 0.0,
                };
                let delay = match delay {
                    Value::Number(seconds) => steps(&host.world, *seconds)? as u32,
                    _ => 0,
                };
                let turn = Turn {
                    to: (*degrees as f32).to_radians(),
                    start: host.world.tick().saturating_add(delay),
                    speed: (per_step as f32).to_radians(),
                    ..here
                };
                host.world.turn_to(*id, turn).map_err(text)?;
                if let Value::Nothing = speed {
                    let motion = host.world.body(*id).map_err(text)?.motion;
                    let end = motion.end(host.world.paths());
                    host.world.body_mut(*id).map_err(text)?.jump(end);
                }
                Ok(vec![])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "exists",
        "Tells whether an entity is still in the world.",
        vec![entity()],
        vec![input("exists", Kind::Bool, "False after it was removed")],
        |host, inputs| match inputs {
            [Value::Entity(id)] => Ok(vec![Value::Bool(host.world.contains(*id))]),
            _ => unexpected(),
        },
    );
    list.while_running(
        "find",
        "Finds an entity by its name. If several have it, this is the oldest.",
        vec![input("name", Kind::Text, "The name in the map")],
        vec![input("entity", Kind::Entity, "Nothing if there is none").optional()],
        |host, inputs| {
            let [Value::Text(name)] = inputs else {
                return unexpected();
            };
            let found = host.world.find(name).next();
            Ok(vec![found.map_or(Value::Nothing, Value::Entity)])
        },
    );
    list.while_running(
        "find_all",
        "Finds every entity with a name, the oldest first. At most 1000.",
        vec![input("name", Kind::Text, "The name in the map")],
        vec![input(
            "entities",
            Kind::List(&Kind::Entity),
            "Empty if there are none",
        )],
        |host, inputs| {
            let [Value::Text(name)] = inputs else {
                return unexpected();
            };
            let found = host.world.find(name).take(MAX_LIST);
            Ok(vec![Value::List(found.map(Value::Entity).collect())])
        },
    );
    list.while_running(
        "find_type",
        "Finds every entity of a type, the oldest first. At most 1000.",
        vec![input("type", Kind::Text, "The name of the type")],
        vec![input(
            "entities",
            Kind::List(&Kind::Entity),
            "Empty if there are none",
        )],
        |host, inputs| {
            let [Value::Text(type_name)] = inputs else {
                return unexpected();
            };
            let world = &host.world;
            if world.types().get(type_name).is_none() {
                return Err(format!("there is no type `{type_name}`"));
            }
            let is_one = |id: &EntityId| world.type_of(*id).is_ok_and(|t| t.name() == type_name);
            let found = world.ids().filter(is_one).take(MAX_LIST);
            Ok(vec![Value::List(found.map(Value::Entity).collect())])
        },
    );
    list.while_running(
        "type_of",
        "Tells the type of an entity.",
        vec![entity()],
        vec![input("type", Kind::Text, "Its name, as maps write it")],
        |host, inputs| match inputs {
            [Value::Entity(id)] => {
                let name = host.world.type_of(*id).map_err(text)?.name();
                Ok(vec![Value::Text(name.into())])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "name",
        "Tells the name of an entity.",
        vec![entity()],
        vec![input("name", Kind::Text, "Empty if it has none")],
        |host, inputs| match inputs {
            [Value::Entity(id)] => {
                let name = host.world.name(*id).map_err(text)?;
                Ok(vec![Value::Text(name.into())])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "activate",
        "Starts an entity, such as a door. It reacts in this step or the next.",
        vec![
            entity(),
            input(
                "player",
                Kind::Player,
                "Who is behind it, for the function `user` of that entity",
            )
            .optional(),
        ],
        vec![],
        |host, inputs| match inputs {
            [Value::Entity(id), player] => {
                let entity_type = host.world.type_of(*id).map_err(text)?;
                if !entity_type.is_activatable() {
                    let name = entity_type.name();
                    return Err(format!("a `{name}` can't be activated"));
                }
                let player = match player {
                    Value::Player(player) => Some(*player),
                    _ => None,
                };
                host.world.activate_by(*id, player).map_err(text)?;
                Ok(vec![])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "activate_links",
        "Starts every entity that a property made with `links` names. The entity must still \
         exist, so call this before `remove` or `shatter`.",
        vec![entity(), property()],
        vec![],
        |host, inputs| match inputs {
            [Value::Entity(id), Value::Text(property)] => {
                if !host.world.contains(*id) {
                    let first = "call `activate_links` before `shatter` or `remove`";
                    return Err(format!("this entity no longer exists: {first}"));
                }
                host.world.activate_linked(*id, property).map_err(text)?;
                Ok(vec![])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "create",
        "Adds an entity of any type to the world. It has no shapes, and runs from the next step on.",
        vec![
            input("type", Kind::Text, "The name of the type"),
            input("name", Kind::Text, "Its own name, if it needs one").optional(),
        ],
        vec![input("entity", Kind::Entity, "The new one")],
        |host, inputs| {
            let [Value::Text(type_name), name] = inputs else {
                return unexpected();
            };
            if host.world.count() >= MAX_ENTITIES {
                return Err(format!("the world has {MAX_ENTITIES} entities already"));
            }
            let name = match name {
                Value::Text(name) => name,
                _ => "",
            };
            short(name)?;
            let id = host.world.create(type_name).map_err(text)?;
            host.world.set_name(id, name).map_err(text)?;
            Ok(vec![Value::Entity(id)])
        },
    );
    list.while_running(
        "remove",
        "Takes an entity and its shapes out of the world.",
        vec![entity()],
        vec![],
        |host, inputs| match inputs {
            [Value::Entity(id)] => {
                host.world.remove(*id).map_err(text)?;
                Ok(vec![])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "shatter",
        "Like `remove`, but players see and hear its shapes break into pieces. What comes back \
         later is only hidden, until `show`. Otherwise the entity is gone at once, so call \
         `activate_links` and read its properties first.",
        vec![
            entity(),
            input(
                "comes_back",
                Kind::Bool,
                "Hides its shapes as `hide` does, and keeps the entity. No unless given",
            )
            .optional(),
        ],
        vec![],
        |host, inputs| {
            let [Value::Entity(id), comes_back] = inputs else {
                return unexpected();
            };
            match comes_back {
                Value::Bool(true) => host.world.shatter_and_hide(*id),
                _ => host.world.shatter(*id),
            }
            .map_err(text)?;
            Ok(vec![])
        },
    );
}

fn hiding(list: &mut List) {
    let input = Parameter::new;
    let entity = || input("entity", Kind::Entity, "One with shapes");
    list.while_running(
        "hide",
        "Hides the shapes of an entity from the end of this step on. Players can't see, touch or \
         use them, and `trace` passes through. The entity itself goes on, and can still be \
         activated and moved.",
        vec![entity()],
        vec![],
        |host, inputs| set_hidden(host, inputs, true),
    );
    list.while_running(
        "show",
        "Shows the shapes of an entity again after `hide`. While a player is in their place they \
         stay away, so that nobody is trapped in them.",
        vec![entity()],
        vec![],
        |host, inputs| set_hidden(host, inputs, false),
    );
    list.while_running(
        "is_hidden",
        "Tells whether a script has hidden an entity.",
        vec![entity()],
        vec![input(
            "hidden",
            Kind::Bool,
            "False from `show` on, even while a player is still in the way",
        )],
        |host, inputs| match inputs {
            [Value::Entity(id)] => {
                let body = host.world.body(*id).map_err(text)?;
                Ok(vec![Value::Bool(body.hidden)])
            }
            _ => unexpected(),
        },
    );
}

fn set_hidden(host: &mut Host, inputs: &[Value], hidden: bool) -> Results {
    let [Value::Entity(id)] = inputs else {
        return unexpected();
    };
    host.world.body_mut(*id).map_err(text)?.hidden = hidden;
    Ok(vec![])
}

fn shining(list: &mut List) {
    let input = Parameter::new;
    let entity = || input("entity", Kind::Entity, "One that lights of the map name");
    list.while_running(
        "set_shine",
        "Changes how the lights that belong to an entity shine, from the end of this step on. A \
         `lamp` decides this itself: set its `on` and `pattern` instead.",
        vec![
            entity(),
            input(
                "pattern",
                Kind::Text,
                "1 to 32 letters, ten for each second, again and again: from `a` for dark to `z` \
                 for as bright as the map says. `z` is on, `a` is off, and `zzzazzaz` flickers",
            ),
        ],
        vec![],
        |host, inputs| match inputs {
            [Value::Entity(id), Value::Text(pattern)] => {
                let shine = Shine::new(pattern)?;
                host.world.set_shine(*id, shine).map_err(text)?;
                Ok(vec![])
            }
            _ => unexpected(),
        },
    );
    list.while_running(
        "shine",
        "Tells how the lights that belong to an entity shine.",
        vec![entity()],
        vec![input(
            "pattern",
            Kind::Text,
            "As for `set_shine`. `z` if nothing has changed it, also without any lights",
        )],
        |host, inputs| match inputs {
            [Value::Entity(id)] => {
                // Fails for one that is gone, as all functions do.
                host.world.type_of(*id).map_err(text)?;
                Ok(vec![Value::Text(host.world.shine(*id).letters().into())])
            }
            _ => unexpected(),
        },
    );
}

fn strengths(list: &mut List) {
    let input = Parameter::new;
    let entity = || {
        input(
            "entity",
            Kind::Entity,
            "One that forces or water of the map name",
        )
    };
    list.while_running(
        "set_strength",
        "Changes how strong the wind, conveyors, jump pads and currents are that an entity \
         switches. It begins a quarter of a second later, so that every player feels it at the \
         same moment as they see it. To change it slowly, say how long it takes instead of \
         calling this again and again. A `flow` and a `rotor` decide this themselves: activate \
         them, or set the `strength` of a flow.",
        vec![
            entity(),
            input(
                "strength",
                Kind::Number,
                "From -1 to 1: 1 is as strong as the map says, 0 is off, and less than 0 goes \
                 the other way",
            ),
            input(
                "seconds",
                Kind::Number,
                "How long the change takes, from 0 to 600. 0 by default",
            )
            .optional(),
        ],
        vec![],
        |host, inputs| {
            let (id, strength, seconds) = match inputs {
                [Value::Entity(id), Value::Number(strength), Value::Nothing] => {
                    (*id, *strength, 0.0)
                }
                [
                    Value::Entity(id),
                    Value::Number(strength),
                    Value::Number(seconds),
                ] => (*id, *strength, *seconds),
                _ => return unexpected(),
            };
            let world = &mut host.world;
            let changed = world.change_strength(id, strength as f32, seconds);
            changed.map_err(text)?;
            Ok(vec![])
        },
    );
    list.while_running(
        "strength",
        "Tells how strong the forces and currents that an entity switches are now.",
        vec![entity()],
        vec![input(
            "strength",
            Kind::Number,
            "As for `set_strength`. 1 if nothing has changed it, also without any",
        )],
        |host, inputs| match inputs {
            [Value::Entity(id)] => {
                // Fails for one that is gone, as all functions do.
                host.world.type_of(*id).map_err(text)?;
                let strength: Strength = host.world.strength(*id);
                let now = strength.at(host.world.tick());
                Ok(vec![Value::Number(now.into())])
            }
            _ => unexpected(),
        },
    );
}

fn engine(list: &mut List) {
    let input = Parameter::new;
    list.while_running(
        "time",
        "Tells how long the world has been running.",
        vec![],
        vec![input("seconds", Kind::Number, "Seconds of the game")],
        |host, _| {
            let seconds = host.world.steps() as f64 * host.world.step_length().as_secs_f64();
            Ok(vec![Value::Number(seconds)])
        },
    );
    list.while_running(
        "set_timer",
        "Calls the script's function `timer` once, after some time. Each entity has one timer, so \
         this replaces what was set before.",
        vec![
            input("entity", Kind::Entity, "One of the script's own type"),
            input(
                "seconds",
                Kind::Number,
                "How long. Stops the timer unless given",
            )
            .optional(),
        ],
        vec![],
        |host, inputs| {
            let [Value::Entity(id), seconds] = inputs else {
                return unexpected();
            };
            host.check_own(
                *id,
                "set its timer",
                "`tell` it a message, and let it call `set_timer`",
            )?;
            let due = match seconds {
                Value::Number(seconds) => {
                    host.world.steps() as f64 + steps(&host.world, *seconds)?.max(1.0)
                }
                _ => NEVER,
            };
            let set = host.world.set(*id, TIMER, due);
            set.map_err(|_| "the script has no function `timer`")?;
            Ok(vec![])
        },
    );
    list.while_running(
        "random",
        "Picks a random number.",
        vec![
            input("low", Kind::Number, "The smallest it can be"),
            input("high", Kind::Number, "It stays below this"),
        ],
        vec![input("number", Kind::Number, "Usually not a whole one")],
        |host, inputs| {
            let [Value::Number(low), Value::Number(high)] = inputs else {
                return unexpected();
            };
            let range = high - low;
            if range < 0.0 || !range.is_finite() {
                return Err("`high` must be above `low`, and not too far".into());
            }
            Ok(vec![Value::Number(low + range * host.world.random())])
        },
    );
    let log = Function {
        name: "log",
        description: "Writes a line to the log of the server, for whoever makes the game. The log \
                      also names the file and the line of the script.",
        inputs: vec![input("text", Kind::Text, "What to write")],
        results: vec![],
    };
    let added = list.0.register_with_line(log, |host, inputs, line| {
        host.check_running()?;
        let [Value::Text(text)] = inputs else {
            return unexpected();
        };
        short(text)?;
        host.write_log(text, line());
        Ok(vec![])
    });
    added.expect("the functions of the engine are described well");
}

fn axis() -> Parameter {
    let about = "The direction of the line that they turn around. Upright unless given";
    Parameter::new("axis", Kind::Vector, about).optional()
}

/// How an entity is turned now around a line.
fn turned(world: &World, id: EntityId, pivot: Vec3, axis: &Value) -> Result<Turn, String> {
    let axis = match axis {
        Value::Vector(axis) => *axis,
        _ => Vec3::Z,
    };
    let turn = world.turned(id, pivot, axis).map_err(text)?;
    turn.ok_or_else(|| "the axis can't be 0, and the hinge has to be near the map".into())
}

/// Seconds as a number of steps, which can be far too large to count to.
pub(crate) fn steps(world: &World, seconds: f64) -> Result<f64, String> {
    match seconds >= 0.0 {
        true => Ok((seconds / world.step_length().as_secs_f64())
            .round()
            .min(f64::MAX)),
        false => Err("a time can't be negative".into()),
    }
}
