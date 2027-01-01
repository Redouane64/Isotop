// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The commands that every game has.

use commands::{Command, Context, Error, RegisterError};
use game_shared::health::kilobytes;
use game_shared::protocol::Cheat;
use glam::Vec3;
use net_api::slow::Faults;
use project::{Checked, MapPath, Rule, ShortName};
use requests::Request;
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use settings::{Setting, Value};
use tracing::Level;

use crate::game::{Ask, Done, Game, Own};
use crate::{GameCommands, line};

/// Those about the console itself. No game has to allow them.
pub const OWN: [&str; 3] = ["clear", "help", "log"];

#[derive(Deserialize, JsonSchema)]
struct Nothing {}

#[derive(Deserialize, JsonSchema)]
struct Menu {
    /// The menu, without its folder and ending.
    menu: String,
}

#[derive(Deserialize, JsonSchema)]
struct Map {
    /// The map, such as maps/start.map. Without it, the one that opens first.
    map: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct Address {
    /// The server, perhaps with its port and fingerprint.
    address: String,
}

#[derive(Deserialize, JsonSchema)]
struct Saved {
    /// The saved game.
    name: String,
}

#[derive(Deserialize, JsonSchema)]
struct Newest {
    /// The saved game. Without it, the newest.
    name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct Action {
    /// The action of the game, such as jump.
    action: String,
}

#[derive(Deserialize, JsonSchema)]
struct Search {
    /// Only what has this in it.
    search: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct Set {
    /// The setting.
    name: String,
    /// The new value: on or off, a number, a text or one of its choices.
    value: String,
}

#[derive(Deserialize, JsonSchema)]
struct Reset {
    /// The setting. Without it, all that the menus show.
    name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct Place {
    /// Metres along the axes of the map, to between the feet.
    x: f32,
    /// The second axis.
    y: f32,
    /// How high.
    z: f32,
}

#[derive(Deserialize, JsonSchema)]
struct Entity {
    /// The name of the entity in the map.
    name: String,
}

#[derive(Deserialize, JsonSchema)]
struct About {
    /// The command. Without it, all of them.
    command: Option<String>,
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Least {
    Off,
    Error,
    Warn,
    Info,
    Debug,
}

#[derive(Deserialize, JsonSchema)]
struct Log {
    /// The least important messages to show.
    level: Least,
    /// Only messages with this in them, such as the name of a module.
    search: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct Simulate {
    /// Milliseconds that packets need longer, there and back. 0 unless given.
    #[serde(default)]
    #[schemars(range(min = 0, max = Faults::MAX_DELAY))]
    delay: u32,
    /// Percent of the packets that get lost each way. 0 unless given.
    #[serde(default)]
    #[schemars(range(min = 0, max = Faults::MAX_LOSS))]
    loss: u32,
}

#[derive(Serialize, JsonSchema)]
struct Simulated {
    /// What is simulated from now on.
    simulated: String,
}

#[derive(Serialize, JsonSchema)]
struct Network {
    /// Each value with what it is.
    connection: Vec<String>,
    /// What the traffic to the player is for, the largest part first.
    traffic: Vec<String>,
    /// What simulate-network adds.
    simulated: String,
}

#[derive(Deserialize, JsonSchema)]
struct View {
    /// The view to show or hide. Without it, all are hidden.
    view: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct Shown {
    /// The views that are on now.
    shown: String,
}

#[derive(Serialize, JsonSchema)]
struct Views {
    /// Each view with what it shows, and whether it is on.
    views: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
struct Settings {
    /// Each setting with its value, and the values that it can have.
    settings: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
struct Status {
    /// The open map.
    map: Option<String>,
    /// The name of the server.
    #[serde(skip_serializing_if = "Option::is_none")]
    server: Option<String>,
    /// Where the player stands, in metres. As input of go-to, it leads back here.
    place: Option<String>,
    /// Where they look, in degrees: around, and how far up.
    look: [f32; 2],
    /// The camera.
    camera: String,
    /// On a server instead of alone.
    online: bool,
    /// Whether the server allows cheats.
    cheats: bool,
}

fn command<I, O>(
    name: &str,
    description: &str,
    run: impl Fn(&mut Game, I) -> Result<O, Error> + Send + Sync + 'static,
) -> Command
where
    I: DeserializeOwned + JsonSchema,
    O: Serialize + JsonSchema,
{
    Command::changes_project(name, description, move |context: &mut Context, input| {
        run(context.get_mut::<Game>()?, input)
    })
}

/// Asks for the same as a button in a menu can.
fn asks<I: DeserializeOwned + JsonSchema>(
    name: &str,
    description: &str,
    request: impl Fn(I) -> Result<Request, Error> + Send + Sync + 'static,
) -> Command {
    command(name, description, move |game, input| {
        game.ask(request(input)?);
        Ok(Done {})
    })
}

/// Does something with the console itself.
fn own<I: DeserializeOwned + JsonSchema>(
    name: &str,
    description: &str,
    own: impl Fn(I) -> Own + Send + Sync + 'static,
) -> Command {
    Command::changes_project(name, description, move |context: &mut Context, input| {
        context.get_mut::<Vec<Own>>()?.push(own(input));
        Ok(Done {})
    })
}

fn checked<R: Rule>(text: &str) -> Result<Checked<R>, Error> {
    let expected = || Error::failed(format!("{text:?} is not {}", R::EXPECTED));
    Checked::new(text).ok_or_else(expected)
}

fn join(Address { address }: Address) -> Result<Request, Error> {
    let request = format!("join {address}").parse();
    request.map_err(|_| Error::failed("an address is one word, such as 127.0.0.1:27500"))
}

fn setting_names(game: &Game) -> Vec<String> {
    let names = game.settings.iter().map(|known| known.name.clone());
    names.collect()
}

fn values(setting: &Setting) -> Vec<String> {
    match setting {
        Setting::Switch(_) => vec!["on".into(), "off".into()],
        Setting::Choice { choices, .. } => choices.iter().map(|(name, _)| name.clone()).collect(),
        Setting::Number { .. } | Setting::Text { .. } => Vec::new(),
    }
}

fn to_value(setting: &Setting, text: String) -> Result<Value, Error> {
    Ok(match setting {
        Setting::Switch(_) => Value::Switch(match &*text {
            "on" | "yes" | "true" | "1" => true,
            "off" | "no" | "false" | "0" => false,
            _ => return Err(Error::failed("the setting needs on or off")),
        }),
        Setting::Number { .. } => {
            let number = text.parse();
            Value::Number(number.map_err(|_| Error::failed("the setting needs a number"))?)
        }
        Setting::Choice { .. } | Setting::Text { .. } => Value::Text(text),
    })
}

fn describe(name: &str, setting: &Setting) -> String {
    match setting {
        Setting::Switch(is_on) => format!("{name}: {}", if *is_on { "on" } else { "off" }),
        Setting::Number {
            value, min, max, ..
        } => format!("{name}: {value} (from {min} to {max})"),
        Setting::Choice { value, .. } => {
            format!("{name}: {value} ({})", values(setting).join(", "))
        }
        Setting::Text { value, .. } => format!("{name}: {value:?}"),
    }
}

fn settings(game: &mut Game, Search { search }: Search) -> Result<Settings, Error> {
    let search = search.unwrap_or_default();
    let found = game.settings.iter();
    let found = found.filter(|known| line::contains(&known.name, &search));
    Ok(Settings {
        settings: found
            .map(|known| describe(&known.name, &known.setting))
            .collect(),
    })
}

fn status(game: &mut Game, _: Nothing) -> Result<Status, Error> {
    let rounded = |degrees: f32| (degrees * 10.0).round() / 10.0;
    Ok(Status {
        map: game.map.clone(),
        server: game.server.clone(),
        place: game
            .place
            .map(|Vec3 { x, y, z }| format!("{x:.2} {y:.2} {z:.2}")),
        look: game.look.map(|angle| rounded(angle.to_degrees())),
        camera: game.camera.clone(),
        online: game.is_online,
        cheats: game.allows_cheats,
    })
}

fn network(game: &mut Game, _: Nothing) -> Result<Network, Error> {
    let Some(health) = &game.health else {
        return Err(Error::failed(match game.map {
            Some(_) => "nothing is known about the connection yet",
            None => "no map is open",
        }));
    };
    let lines = health.lines().into_iter();
    let kinds = health.kinds.iter();
    Ok(Network {
        connection: lines
            .map(|(name, value)| format!("{name}: {value}"))
            .collect(),
        traffic: kinds
            .map(|(kind, size)| format!("{kind}: {}", kilobytes(*size)))
            .collect(),
        simulated: game.faults.to_string(),
    })
}

fn simulate(game: &mut Game, Simulate { delay, loss }: Simulate) -> Result<Simulated, Error> {
    let faults = Faults::new(delay, loss);
    game.asks.push(Ask::Simulate(faults));
    Ok(Simulated {
        simulated: faults.to_string(),
    })
}

fn show_shapes(game: &mut Game, View { view }: View) -> Result<Shown, Error> {
    game.need_cheats()?;
    let mut views = std::mem::take(&mut game.views);
    match view {
        Some(name) => {
            let Some((_, is_on)) = views.iter_mut().find(|(view, _)| view.name == name) else {
                let known: Vec<_> = views.iter().map(|(view, _)| view.name).collect();
                let known = known.join(", ");
                let why = format!("there is no view {name:?}; there are {known}");
                return Err(Error::failed(why));
            };
            *is_on = !*is_on;
            game.ask(Request::ShowShapes(checked(&name)?));
        }
        None => {
            for (view, is_on) in &mut views {
                if std::mem::take(is_on) {
                    game.ask(Request::ShowShapes(checked(view.name)?));
                }
            }
        }
    }
    let on = views.iter().filter(|(_, is_on)| *is_on);
    let on: Vec<_> = on.map(|(view, _)| view.name).collect();
    if on.len() > debug_shapes::MAX_VIEWS {
        let most = debug_shapes::MAX_VIEWS;
        return Err(Error::failed(format!("only {most} views can be on")));
    }
    Ok(Shown {
        shown: match on.is_empty() {
            true => "nothing".into(),
            false => on.join(", "),
        },
    })
}

fn shapes(game: &mut Game, _: Nothing) -> Result<Views, Error> {
    let describe = |(view, is_on): &(debug_shapes::View, bool)| {
        let on = if *is_on { " (on)" } else { "" };
        format!("{}{on}: {}", view.name, view.description)
    };
    Ok(Views {
        views: game.views.iter().map(describe).collect(),
    })
}

pub fn add(commands: &mut GameCommands) -> Result<(), RegisterError> {
    for (name, description, request) in [
        ("back", "Closes the menu on top.", Request::Back),
        ("close", "Closes all menus.", Request::Close),
        (
            "leave",
            "Ends the running game but not the program.",
            Request::Leave,
        ),
        ("quit", "Ends the program.", Request::Quit),
        (
            "reset-controls",
            "Gives all actions the keys that the game chose.",
            Request::ResetControls,
        ),
        (
            "keep-settings",
            "Keeps the setting that is only being tried out.",
            Request::KeepSettings,
        ),
        (
            "show-performance",
            "Shows or hides where the time of the last frames went.",
            Request::ShowPerformance,
        ),
        (
            "show-network",
            "Shows or hides how good the connection to the server is.",
            Request::ShowNetwork,
        ),
    ] {
        let request = move |_: Nothing| Ok(request.clone());
        commands.add(asks(name, description, request))?;
    }
    commands.add(asks("open", "Opens a menu of the game.", |input: Menu| {
        Ok(Request::Open(checked(&input.menu)?))
    }))?;
    commands.add(asks("join", "Joins a server.", join))?;
    commands.add(asks(
        "save",
        "Saves the running game, in place of an older one with this name.",
        |input: Saved| Ok(Request::Save(checked(&input.name)?)),
    ))?;
    commands.add(asks(
        "load",
        "Goes on from a saved game.",
        |input: Newest| {
            let name: Option<ShortName> = input.name.as_deref().map(checked).transpose()?;
            Ok(Request::Load(name))
        },
    ))?;
    commands.add(asks("delete", "Deletes a saved game.", |input: Saved| {
        Ok(Request::Delete(checked(&input.name)?))
    }))?;
    let play = asks("play", "Starts anew in a map.", |input: Map| {
        let map: Option<MapPath> = input.map.as_deref().map(checked).transpose()?;
        Ok(Request::Play(map))
    });
    commands.add(play)?;
    commands.complete("play", |game, _, _| game.maps.clone());
    let press = command(
        "press",
        "Presses and releases the key of an action, whether or not it has one.",
        |game: &mut Game, Action { action }| {
            if !game.actions.contains(&action) {
                return Err(Error::failed(format!("the game has no action {action:?}")));
            }
            game.ask(Request::Press(checked(&action)?));
            Ok(Done {})
        },
    );
    commands.add(press)?;
    commands.complete("press", |game, _, _| game.actions.clone());

    commands.add(command(
        "settings",
        "Lists the settings of the player with their values.",
        settings,
    ))?;
    let set = command(
        "set",
        "Changes a setting of the player.",
        |game: &mut Game, Set { name, value }| {
            let value = to_value(game.setting(&name)?, value)?;
            game.asks.push(Ask::Set(name, value));
            Ok(Done {})
        },
    );
    commands.add(set)?;
    commands.complete("set", |game, _, given| match given {
        [name, ..] => game.setting(name).map(values).unwrap_or_default(),
        [] => setting_names(game),
    });
    let reset = command(
        "reset-settings",
        "Gives a setting the value that the game chose.",
        |game: &mut Game, Reset { name }| {
            match name {
                Some(name) => {
                    game.setting(&name)?;
                    game.asks.push(Ask::Reset(name));
                }
                None => game.ask(Request::ResetSettings),
            }
            Ok(Done {})
        },
    );
    commands.add(reset)?;
    commands.complete("reset-settings", |game, _, _| setting_names(game));
    commands.add(command(
        "status",
        "Says which map is open, where the player is and who decides.",
        status,
    ))?;
    commands.add(command(
        "network",
        "Says how good the connection to the server is, and what the traffic is for.",
        network,
    ))?;
    commands.add(command(
        "simulate-network",
        "Makes your own connection worse, to test with. Without inputs, it ends that.",
        simulate,
    ))?;
    commands.add(command(
        "show-shapes",
        "Shows or hides what is invisible, such as collision. The server has to allow cheats.",
        show_shapes,
    ))?;
    commands.complete("show-shapes", |game, _, _| {
        let names = game.views.iter().map(|(view, _)| view.name.into());
        names.collect()
    });
    commands.add(command(
        "shapes",
        "Lists what show-shapes can show.",
        shapes,
    ))?;

    commands.add(command(
        "go-to",
        "Puts the player at a place. This is a cheat, so the server has to allow it.",
        |game: &mut Game, Place { x, y, z }| {
            game.cheat(Cheat::GoTo(Vec3::new(x, y, z)))?;
            Ok(Done {})
        },
    ))?;
    commands.add(command(
        "activate",
        "Starts what has this name in the map, such as a door, as a button does. This is a \
         cheat, so the server has to allow it.",
        |game: &mut Game, Entity { name }| {
            game.cheat(Cheat::Activate(name))?;
            Ok(Done {})
        },
    ))?;

    commands.add(own(
        "help",
        "Explains a command, or lists them all.",
        |input: About| Own::Help(input.command),
    ))?;
    commands.add(own("clear", "Empties the console.", |_: Nothing| {
        Own::Clear
    }))?;
    commands.add(own(
        "log",
        "Chooses which messages the console shows, also of those that came before.",
        |Log { level, search }| Own::Log {
            level: match level {
                Least::Off => None,
                Least::Error => Some(Level::ERROR),
                Least::Warn => Some(Level::WARN),
                Least::Info => Some(Level::INFO),
                Least::Debug => Some(Level::DEBUG),
            },
            search: search.unwrap_or_default(),
        },
    ))
}
