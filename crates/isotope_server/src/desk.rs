// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The commands for whoever runs the server, from its terminal or from elsewhere.
//! `docs/servers.md` lists them.

use crate::bans::Entry;
use crate::host::{Change, Host, Origin};
use commands::{Call, Command, CommandInfo, Commands, Context, Error, RegisterError, line};
use game_server::{Ban, PlayerInfo};
use game_shared::health::{Health, kilobytes};
use net_api::limit::owner;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use std::time::{Duration, SystemTime};
use world::Value;

/// Bytes.
const MAX_REASON: usize = 200;
/// Ten years.
const MAX_MINUTES: u32 = 5_256_000;
/// A player who is silent for less than this only has a bad connection.
const SILENT: Duration = Duration::from_secs(3);

/// Runs the commands.
pub struct Desk {
    commands: Commands,
    /// Holds the [`Host`].
    context: Context,
}

/// What `help` shows.
struct Help(Vec<CommandInfo>);

#[derive(Serialize, JsonSchema)]
struct Answer {
    /// For people.
    text: String,
}

type Done = Result<Answer, Error>;

fn answer(text: impl Into<String>) -> Done {
    Ok(Answer { text: text.into() })
}

#[derive(Deserialize, JsonSchema)]
struct Nothing {}

#[derive(Deserialize, JsonSchema)]
struct About {
    /// The command. Without it, all of them.
    command: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct Player {
    /// The number of the player, as `players` shows it.
    player: usize,
}

#[derive(Deserialize, JsonSchema)]
struct Someone {
    /// The number of a player, as `players` shows it. Without it, all of them in short.
    player: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
struct NewBan {
    /// The number of a player, or an address.
    who: String,
    /// How long. Without it, forever.
    #[schemars(range(min = 1, max = MAX_MINUTES))]
    minutes: Option<u32>,
    /// Why, for you. Players don't see it.
    reason: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct Banned {
    /// As `bans` shows it.
    address: String,
}

#[derive(Deserialize, JsonSchema)]
struct Words {
    /// One line.
    text: String,
}

#[derive(Deserialize, JsonSchema)]
struct Map {
    /// The map, such as maps/start.map.
    map: String,
}

#[derive(Deserialize, JsonSchema)]
struct Rule {
    /// The name that the game gives it.
    name: String,
    /// A number, true or false. Anything else is a text.
    value: String,
}

impl Desk {
    pub fn new(host: Host) -> Result<Self, RegisterError> {
        let mut commands = Commands::empty();
        for command in [
            Command::read_only("help", "Lists all commands, or explains one.", help),
            Command::read_only("status", "Shows what the server does.", status),
            Command::read_only("players", "Lists who plays.", players),
            Command::read_only(
                "network",
                "Shows how good the connections are, or all about one.",
                network,
            ),
            Command::changes_project(
                "kick",
                "Ends the game of a player, who can join again.",
                kick,
            ),
            Command::changes_project("ban", "Keeps an address out.", ban),
            Command::changes_project("unban", "Lets a banned address play again.", unban),
            Command::changes_project(
                "mute",
                "Keeps what a player writes from everyone, also after they join again.",
                |context, Player { player }| mute(context, player, true),
            ),
            Command::changes_project(
                "unmute",
                "Lets others read again what a muted player writes.",
                |context, Player { player }| mute(context, player, false),
            ),
            Command::read_only("bans", "Lists the addresses that are kept out.", bans),
            Command::changes_project("say", "Shows a text to everyone for 10 seconds.", say),
            Command::read_only("maps", "Lists the maps that next-map goes through.", maps),
            Command::changes_project(
                "change-map",
                "Goes on with this map, for the same players.",
                |context, Map { map }| change_map(context, &map),
            ),
            Command::changes_project(
                "next-map",
                "Goes on with the next map of the list.",
                next_map,
            ),
            Command::read_only("rules", "Lists the rules of the game.", rules),
            Command::changes_project(
                "set-rule",
                "Changes a rule of the game until the server stops.",
                set_rule,
            ),
            Command::changes_project("stop", "Stops the server.", |context, Nothing {}| {
                context.get_mut::<Host>()?.stop();
                answer("the server stops")
            }),
        ] {
            commands.register(command)?;
        }
        let mut context = Context::default();
        context.insert(Help(commands.list().cloned().collect()));
        context.insert(host);
        Ok(Self { commands, context })
    }

    pub fn host(&mut self) -> &mut Host {
        self.context.get_mut().expect("`new` has put it there")
    }

    /// Runs a command and returns what to answer, or `None` if the answer is one of
    /// [`Host::take_changes`]. The log only gets its name, because its inputs can be addresses.
    pub fn obey(&mut self, line: &str, origin: Origin) -> Option<String> {
        let (info, input) = match line::parse_sentence(&self.commands, line) {
            Ok(call) => call,
            Err(why) => return Some(why),
        };
        let is_from_elsewhere = matches!(origin, Origin::Order(_));
        let command = &info.name;
        let call = Call {
            command,
            input,
            // Writing it is what the person wants.
            confirmed: true,
        };
        let result = self.commands.run(&mut self.context, call);
        let worked = result.is_ok();
        tracing::info!(command, worked, is_from_elsewhere, "a command ran");
        match result {
            Ok(_) if self.host().answer_later(origin) => None,
            Ok(result) => Some(result["text"].as_str().unwrap_or_default().into()),
            Err(error) => Some(error.to_string()),
        }
    }

    /// The answer to a command that changed the map, or could not.
    pub fn tell(&mut self, change: &Change) -> String {
        let (now, _) = self.host().server.map();
        match &change.result {
            Ok(()) => format!("the map is {} now", change.map),
            Err(why) => Error::failed(format!("the game goes on with {now}:\n{why}")).to_string(),
        }
    }
}

fn help(context: &Context, About { command }: About) -> Done {
    let Help(all) = context.get()?;
    let Some(name) = command else {
        return answer(line::help_all(all));
    };
    let info = all.iter().find(|info| info.name == name);
    answer(line::help(
        info.ok_or_else(|| Error::failed(line::unknown(&name)))?,
    ))
}

/// Such as `3 hours 5 minutes`.
fn time(time: Duration) -> String {
    let seconds = time.as_secs();
    let units = [
        (seconds / 86400, "day"),
        (seconds / 3600 % 24, "hour"),
        (seconds / 60 % 60, "minute"),
        (seconds % 60, "second"),
    ];
    let first = units.iter().position(|(count, _)| *count > 0).unwrap_or(3);
    let shown = units[first..].iter().take(2).enumerate();
    let shown = shown.filter(|(place, (count, _))| *place == 0 || *count > 0);
    let shown = shown.map(|(_, (count, unit))| some(*count as usize, unit));
    shown.collect::<Vec<_>>().join(" ")
}

fn some(count: usize, thing: &str) -> String {
    match count {
        1 => format!("1 {thing}"),
        _ => format!("{count} {thing}s"),
    }
}

/// An address as people write it, for all that a ban of it covers.
fn banned(address: IpAddr) -> String {
    match owner(address) {
        IpAddr::V6(all) => format!("{all}/64"),
        one => one.to_string(),
    }
}

fn status(context: &Context, Nothing {}: Nothing) -> Done {
    let host: &Host = context.get()?;
    let mut text = match &*host.name {
        "" => String::new(),
        name => format!("name: {name}\n"),
    };
    let (map, _) = host.server.map();
    let (players, most) = (host.server.player_count(), host.stage.players);
    text += &format!(
        "map: {map}\nplayers: {players} of {most}\nruns: {}",
        time(host.age())
    );
    answer(text)
}

fn players(context: &Context, Nothing {}: Nothing) -> Done {
    let players = context.get::<Host>()?.server.player_list();
    if players.is_empty() {
        return answer("nobody plays");
    }
    let lines = players.iter().map(|player| {
        let address = player.address.ip().to_canonical();
        let silent = match player.silent {
            short if short < SILENT => String::new(),
            silent => format!(", silent for {}", time(silent)),
        };
        let playing = time(player.playing);
        let muted = if player.is_muted { ", muted" } else { "" };
        format!(
            "{}: {}, {address}, on this map for {playing}{silent}{muted}",
            player.number,
            player.name.as_str()
        )
    });
    answer(lines.collect::<Vec<_>>().join("\n"))
}

/// What [`Health::lines`] says, in the same order but short enough for one line.
const SHORT: [&str; 6] = [
    "delay",
    "lost to them",
    "lost from them",
    "to them",
    "from them",
    "corrections",
];

fn network(context: &Context, Someone { player }: Someone) -> Done {
    let players = context.get::<Host>()?.server.player_list();
    if let Some(number) = player {
        let player = players.iter().find(|player| player.number == number);
        return answer(connection(&player.ok_or_else(|| no_player(number))?.health));
    }
    if players.is_empty() {
        return answer("nobody plays");
    }
    let lines = players.iter().map(|player| {
        let values = SHORT.iter().zip(player.health.lines());
        let values = values.map(|(name, (_, value))| format!("{name} {value}"));
        let values = values.collect::<Vec<_>>().join(", ");
        format!("{}: {}, {values}", player.number, player.name.as_str())
    });
    answer(lines.collect::<Vec<_>>().join("\n"))
}

/// All about one connection.
fn connection(health: &Health) -> String {
    let lines = health.lines().into_iter();
    let mut lines: Vec<String> = lines.map(|(what, is)| format!("{what}: {is}")).collect();
    if !health.kinds.is_empty() {
        lines.push("Traffic to the player is for:".into());
    }
    let kinds = health.kinds.iter();
    lines.extend(kinds.map(|(kind, size)| format!("  {kind}: {}", kilobytes(*size))));
    lines.join("\n")
}

fn no_player(number: usize) -> Error {
    Error::failed(format!("there is no player {number}; players lists them"))
}

fn kick(context: &mut Context, Player { player }: Player) -> Done {
    match context.get_mut::<Host>()?.server.kick(player) {
        true => answer(format!("player {player} had to leave, and can join again")),
        false => Err(no_player(player)),
    }
}

fn mute(context: &mut Context, player: usize, is_muted: bool) -> Done {
    if !context.get_mut::<Host>()?.server.mute(player, is_muted) {
        return Err(no_player(player));
    }
    answer(match is_muted {
        true => format!("nobody can read what player {player} writes"),
        false => format!("others can read again what player {player} writes"),
    })
}

fn read_address(text: &str) -> Result<IpAddr, Error> {
    let address = text.strip_suffix("/64").unwrap_or(text).parse();
    address.map_err(|_| Error::failed(format!("{:?} is not an address", commands::shorten(text))))
}

/// The address of a player with this number, or the one that the text says.
fn find(players: &[PlayerInfo], who: &str) -> Result<IpAddr, Error> {
    let Ok(number) = who.parse() else {
        return read_address(who);
    };
    let player = players.iter().find(|player| player.number == number);
    let player = player.ok_or_else(|| no_player(number))?;
    Ok(player.address.ip())
}

fn ban(context: &mut Context, input: NewBan) -> Done {
    let host: &mut Host = context.get_mut()?;
    let reason = input.reason.unwrap_or_default();
    if reason.len() > MAX_REASON || reason.contains(char::is_control) {
        let why = format!("the reason can have {MAX_REASON} bytes and no control characters");
        return Err(Error::failed(why));
    }
    let address = find(&host.server.player_list(), &input.who)?;
    let length = input
        .minutes
        .map(|minutes| Duration::from_secs(60) * minutes);
    let until = length.map(|length| SystemTime::now() + length);
    let left = host.server.ban(Ban { address, until });
    let left = left.map_err(Error::failed)?;
    host.keep_ban(address, Some(Entry { until, reason }))?;
    let length = length.map_or("forever".into(), |length| format!("for {}", time(length)));
    let left = some(left, "player");
    answer(format!(
        "banned {} {length}; {left} had to leave",
        banned(address)
    ))
}

fn unban(context: &mut Context, Banned { address }: Banned) -> Done {
    let host: &mut Host = context.get_mut()?;
    let address = read_address(&address)?;
    let shown = banned(address);
    if !host.server.unban(address) {
        return Err(Error::failed(format!(
            "{shown} is not banned; bans lists them"
        )));
    }
    host.keep_ban(address, None)?;
    answer(format!("{shown} can play again"))
}

impl Host {
    /// Writes a change of the bans down, after the server knows it.
    fn keep_ban(&mut self, address: IpAddr, entry: Option<Entry>) -> Result<(), Error> {
        self.bans.change(address, entry).map_err(|error| {
            Error::failed(format!(
                "this may be over when the server stops, because {error}"
            ))
        })?;
        // Another server can have added some.
        let all = self.server.set_bans(self.bans.list());
        all.map_err(Error::failed)
    }
}

fn bans(context: &Context, Nothing {}: Nothing) -> Done {
    let host: &Host = context.get()?;
    let bans = host.server.bans();
    if bans.is_empty() {
        return answer("nobody is banned");
    }
    let lines = bans.iter().map(|ban| {
        let left = ban
            .until
            .map(|until| until.duration_since(SystemTime::now()));
        let left = left.map(|left| format!("for {} more", time(left.unwrap_or_default())));
        let reason = host.bans.get(ban.address).map(|entry| &*entry.reason);
        let reason = reason.filter(|reason| !reason.is_empty());
        let reason = reason.map_or(String::new(), |reason| format!(": {reason}"));
        let left = left.unwrap_or("forever".into());
        format!("{} {left}{reason}", banned(ban.address))
    });
    answer(lines.collect::<Vec<_>>().join("\n"))
}

fn say(context: &mut Context, Words { text }: Words) -> Done {
    let host: &mut Host = context.get_mut()?;
    host.server.say(&text).map_err(Error::failed)?;
    answer(format!(
        "{} can read it",
        some(host.server.player_count(), "player")
    ))
}

fn maps(context: &Context, Nothing {}: Nothing) -> Done {
    let host: &Host = context.get()?;
    let (now, _) = host.server.map();
    let (maps, place) = host.maps();
    let mut lines = maps.to_vec();
    let place = place.unwrap_or_else(|| {
        lines.push(now.into());
        maps.len()
    });
    lines[place] += " (now)";
    answer(lines.join("\n"))
}

fn change_map(context: &mut Context, map: &str) -> Done {
    let host: &mut Host = context.get_mut()?;
    host.change_map(map).map_err(Error::failed)?;
    // `Desk::tell` says more once the map is ready.
    answer("")
}

fn next_map(context: &mut Context, Nothing {}: Nothing) -> Done {
    let host: &Host = context.get()?;
    let Some(next) = host.next_map().cloned() else {
        return Err(Error::failed(
            "the server has no list of maps. Add maps = [...] to its settings, or name one with \
             change-map",
        ));
    };
    change_map(context, &next)
}

fn rules(context: &Context, Nothing {}: Nothing) -> Done {
    let rules = context.get::<Host>()?.server.world().rules();
    if rules.is_empty() {
        return answer("no rule is set, so the game decides");
    }
    let lines = rules
        .iter()
        .map(|(name, value)| format!("{name} = {}", shown(value)));
    answer(lines.collect::<Vec<_>>().join("\n"))
}

fn shown(value: &Value) -> String {
    match value {
        Value::Text(text) => format!("{text:?}"),
        Value::Number(number) => number.to_string(),
        Value::Bool(is) => is.to_string(),
        other => format!("{other:?}"),
    }
}

fn read_value(text: &str) -> Value {
    let number = text.parse().ok().filter(|number: &f64| number.is_finite());
    match (text, number) {
        ("true", _) => true.into(),
        ("false", _) => false.into(),
        (_, Some(number)) => number.into(),
        _ => text.into(),
    }
}

fn set_rule(context: &mut Context, Rule { name, value }: Rule) -> Done {
    let value = read_value(&value);
    let text = format!("{name} = {}", shown(&value));
    let server = &mut context.get_mut::<Host>()?.server;
    server.set_rule(&name, Some(value)).map_err(Error::failed)?;
    answer(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_shared::health::Kind;

    #[test]
    fn times_are_easy_to_read() {
        let times = [0, 1, 59, 60, 3605, 7500, 86400, 90000];
        let times = times.map(|seconds| time(Duration::from_secs(seconds)));
        let expected = [
            "0 seconds",
            "1 second",
            "59 seconds",
            "1 minute",
            "1 hour",
            "2 hours 5 minutes",
            "1 day",
            "1 day 1 hour",
        ];
        assert_eq!(times, expected);
    }

    #[test]
    fn all_about_a_connection_is_easy_to_read() {
        let health = Health {
            delay: Some(Duration::from_millis(52)),
            lost_to_player: Some(0.02),
            to_player: 9_000.0,
            kinds: vec![(Kind::Entity("door".into()), 6_000.0), (Kind::You, 3_000.0)],
            ..Health::default()
        };
        assert_eq!(health.lines().len(), SHORT.len());
        let text = connection(&health);
        let mut lines = text.lines();
        assert_eq!(lines.next(), Some("Delay there and back: 52 ms"));
        let end = "Traffic to the player is for:\n  door: 6.0 kB/s\n  this player: 3.0 kB/s";
        assert!(text.ends_with(end), "{text}");
    }

    #[test]
    fn a_rule_is_a_number_or_true_or_false_or_a_text() {
        for (text, value) in [
            ("-1.5", Value::from(-1.5)),
            ("false", false.into()),
            ("inf", "inf".into()),
            ("10 minutes", "10 minutes".into()),
        ] {
            assert_eq!(read_value(text), value);
        }
    }
}
