// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The examples in `docs/script-functions.md`, one for each function. All of them
//! run here, and the list is written from here.

mod common;

use common::{LONG, log::logged};
use debug_shapes::{Board, SCRIPTS, Shape};
use game_scripts::Times;
use glam::Vec3;
use physics_api::PlayerState;
use std::cell::RefCell;
use std::fmt::Write;
use std::rc::Rc;
use std::time::Duration;
use world::{
    Allows, Ask, Burst, Carrier, Channel, EffectKind, EntityId, Fall, Light, Listed, Meaning,
    OngoingSound, Owner, Player, PlayerId, PlayerName, Said, ScreenPlace, ScreenText, Sent, Shine,
    Shining, TalkText, Value, World,
};

/// The entity `sample` of the script stands between a player who looks at the
/// gate and nothing. Another player stands beside them.
const MAP: &str = "isotope-map 1
spawn at 0 0 0
box min -9 -9 -1 max 9 9 0 texture a
box min 8 -9 0 max 9 9 4 texture a
water min -9 -9 0 max 9 9 0.5 texture a liquid slime
entity door name gate speed 2
box min 3 -1 0 max 3.2 1 2 texture a entity gate
path rails at -2.5 0 0 at 2 0 0 radius 2 at 2 6 0
path siding at -2.5 0 0 at 9 0 0";
const SAMPLE: &str = "box min -3 -0.5 0 max -2 0.5 2 texture a entity sample";
const PLAYER: PlayerId = PlayerId::from_bits(7);
const OTHER: PlayerId = PlayerId::from_bits(8);

/// The first line of every example but one.
const FIRST: &str = "entity_type(\"sample\", \"For an example\")\n";

struct Example {
    function: &'static str,
    code: &'static str,
    /// What the map says about the entity.
    properties: &'static str,
    /// Whether it did what it should after a second.
    works: fn(&After) -> bool,
}

struct After {
    world: World,
    log: String,
    /// The names of what was heard.
    sounds: Vec<String>,
    /// What was shown, and whether only to the player who uses the entity.
    effects: Vec<(EffectKind, bool)>,
    bursts: Vec<Burst>,
    marks: Vec<world::Mark>,
    /// What players were made to do.
    doings: Vec<Option<String>>,
    falls: Vec<Fall>,
    /// What players were sent.
    sent: Vec<Sent>,
    /// How many entities broke into pieces.
    broken: usize,
    /// The lights that moved after half of the time.
    lights: Vec<Shining>,
    /// What was drawn for whoever develops the game.
    shapes: Vec<Shape>,
}

impl After {
    fn find(&self, name: &str) -> EntityId {
        self.world.find(name).next().unwrap()
    }

    fn says(&self, text: &str) -> bool {
        self.log.contains(&format!("text=\"{text}\""))
    }

    fn offset(&self, name: &str) -> Vec3 {
        self.world.pose(self.find(name)).unwrap().place()
    }

    /// In whole degrees, seen from above.
    fn angle(&self, name: &str) -> f32 {
        let pose = self.world.pose(self.find(name)).unwrap();
        pose.yaw().to_degrees().round()
    }

    fn allows(&self, property: &str) -> &Allows {
        let sample = self.world.types().get("sample").unwrap();
        let mut properties = sample.properties().iter();
        &properties.find(|p| p.name == property).unwrap().allows
    }

    fn is_hidden(&self, name: &str) -> bool {
        self.world.body(self.find(name)).unwrap().hidden
    }
}

const fn example(function: &'static str, code: &'static str, works: fn(&After) -> bool) -> Example {
    Example {
        function,
        code,
        properties: "",
        works,
    }
}

const EXAMPLES: &[Example] = &[
    example(
        "choices",
        r#"property("pieces", "wood", "What it breaks into")
choices("pieces", "wood glass", { "Splinters and dust", "Sharp and clear shards" })
property("mode", "once", "How often it works")
choices("mode", "once always")"#,
        |after| {
            let choices = &after.allows("pieces").choices;
            choices.len() == 2 && choices[1].description == "Sharp and clear shards"
        },
    ),
    example(
        "follow_path",
        r#"function used(self)
	-- To the middle of the path and not further, without a jerk.
	follow_path(self, "rails", 2, path_length("rails") / 2, 4)
end"#,
        |after| after.offset("sample").x > 0.5,
    ),
    example(
        "path_closed",
        r#"function activated(self)
	-- Only on a closed one, `follow_path` can go on for ever.
	log(`the rails are closed: {path_closed("rails")}`)
end"#,
        |after| after.says("the rails are closed: false"),
    ),
    example(
        "path_distance",
        r#"function used(self)
	-- Two metres further, wherever it is.
	follow_path(self, "rails", 9, path_distance(self, "rails") + 2, 20)
end"#,
        |after| after.offset("sample").distance(Vec3::X * 2.0) < 0.01,
    ),
    example(
        "path_length",
        r#"function activated(self)
	log(`the rails are {path_length("rails") // 1} metres long`)
end"#,
        |after| after.says("the rails are 9 metres long"),
    ),
    example(
        "path_nearest",
        r#"function activated(self)
	local distance = path_nearest("rails", place(self))
	log(`it is {distance // 1} metres from the start of the rails`)
end"#,
        |after| after.says("it is 0 metres from the start of the rails"),
    ),
    example(
        "path_place",
        r#"function activated(self)
	-- Something without shapes can follow a path too, step by step.
	local place, direction = path_place("rails", 1)
	log(`one metre along the rails is {place}, and they lead to {direction}`)
end"#,
        |after| after.says("one metre along the rails is -1.5, 0, 0, and they lead to 1, 0, 0"),
    ),
    example(
        "path_shared",
        r#"function used(self)
	follow_path(self, "rails", 9, nil, 20)
	set_timer(self, 0.1)
end

function timer(self)
	-- On to the other track, if all of it is still before the points.
	if path_shared(self, "siding") then
		follow_path(self, "siding", 9, nil, 20)
	end
end"#,
        |after| after.offset("sample").x > 0.5 && after.offset("sample").y == 0.0,
    ),
    example(
        "path_speed",
        r#"function used(self)
	follow_path(self, "rails", 2, nil, 4)
	set_timer(self, 0.75)
end

function timer(self)
	log(`it goes at {math.round(path_speed(self))} metres per second`)
end"#,
        |after| after.says("it goes at 2 metres per second"),
    ),
    example(
        "put_on_path",
        r#"function used(self)
	-- Two metres along the rails at once, for example to begin a round anew.
	put_on_path(self, "rails", 2)
end"#,
        |after| after.offset("sample").distance(Vec3::X * 2.0) < 0.01,
    ),
    example(
        "range",
        r#"property("speed", 4, "How fast it goes")
range("speed", 0, 36)
property("weight", 10, "How heavy it is")
range("weight", 0.1)"#,
        |after| {
            let (speed, weight) = (after.allows("speed"), after.allows("weight"));
            (speed.min, speed.max) == (Some(0.0), Some(36.0))
                && (weight.min, weight.max) == (Some(0.1), None)
        },
    ),
    example(
        "unit",
        r#"property("speed", 4, "How fast it goes")
unit("speed", "m/s", 0.5)"#,
        |after| {
            let speed = after.allows("speed");
            (speed.unit.as_deref(), speed.step) == (Some("m/s"), Some(0.5))
        },
    ),
    example(
        "means",
        r#"property("way", vector.create(0, 0, 2), "Where it goes")
means("way", "way")
property("sound", "click", "What it plays")
means("sound", "sound")"#,
        |after| {
            after.allows("way").meaning == Some(Meaning::Way)
                && after.allows("sound").meaning == Some(Meaning::Sound)
        },
    ),
    example("icon", r#"icon("lightbulb")"#, |after| {
        after.world.types().get("sample").unwrap().icon() == Some("lightbulb")
    }),
    example(
        "save_game",
        r#"-- A checkpoint, which works once.
state("reached", false, "Whether someone was here")

function touched(self, player)
	if not get(self, "reached") then
		set(self, "reached", true)
		save_game("checkpoint")
	end
end

function used(self)
	save_game("by-hand")
end"#,
        |after| after.world.asks() == [Ask::Save("by-hand".into())],
    ),
    example(
        "load_game",
        r#"-- Whoever uses it goes on from the last saved game.
function used(self)
	load_game()
end"#,
        |after| after.world.asks() == [Ask::Load(None)],
    ),
    example(
        "change_map",
        r#"function used(self)
	change_map("maps/cellar.map", "stairs")
end"#,
        |after| {
            let (map, place) = ("maps/cellar.map".into(), Some("stairs".into()));
            after.world.asks() == [Ask::ChangeMap { map, place }]
        },
    ),
    example(
        "keep",
        r#"function used(self)
	keep("coins", (kept("coins") or 0) + 1)
	keep("last-coin", place(self))
end"#,
        |after| {
            let kept = after.world.kept();
            kept["coins"] == 1.0.into() && kept.contains_key("last-coin")
        },
    ),
    example(
        "kept",
        r#"function activated(self)
	if kept("has-key") then
		activate(find("gate"))
	else
		log("the gate stays closed")
	end
end"#,
        |after| after.says("the gate stays closed") && after.offset("gate") == Vec3::ZERO,
    ),
    example(
        "server_rule",
        r#"function activated(self)
	local minutes = server_rule("round-minutes") or 10
	set_timer(self, minutes * 60)
	log(`the round takes {minutes} minutes`)
end

function timer(self)
	log("the round is over")
end"#,
        |after| after.says("the round takes 10 minutes"),
    ),
    example(
        "activate",
        r#"function used(self)
	activate(find("gate"), user(self))
end"#,
        |after| {
            let user = after.world.user(after.find("gate")).unwrap();
            after.offset("gate").z > 1.0 && user == Some(PLAYER)
        },
    ),
    Example {
        properties: "target gate",
        ..example(
            "activate_links",
            r#"links("target", "What it opens")

function used(self)
	activate_links(self, "target")
end"#,
            |after| after.offset("gate").z > 1.0,
        )
    },
    example(
        "create",
        r#"function activated(self)
	local relay = create("relay", "helper")
	set(relay, "target", "gate")
	activate(relay)
end"#,
        |after| after.offset("gate").z > 1.0,
    ),
    example(
        "entity_type",
        r#"entity_type("torch", "Burns until someone uses it")"#,
        |after| after.world.types().get("torch").is_some(),
    ),
    example(
        "exists",
        r#"function activated(self)
	local gate = find("gate")
	remove(gate)
	if not exists(gate) then
		log("the gate is gone")
	end
end"#,
        |after| after.says("the gate is gone"),
    ),
    example(
        "find",
        r#"function activated(self)
	local gate = find("gate")
	if gate then
		activate(gate)
	end
end"#,
        |after| after.offset("gate").z > 1.0,
    ),
    example(
        "find_type",
        r#"function activated(self)
	for _, door in find_type("door") do
		activate(door)
	end
end"#,
        |after| after.offset("gate").z > 1.0,
    ),
    example(
        "type_of",
        r#"function activated(self)
	log(`this is a {type_of(self)} near a {type_of(find("gate"))}`)
end"#,
        |after| after.says("this is a sample near a door"),
    ),
    example(
        "size",
        r#"function used(self)
	-- Up by its own height, however high the map makes it.
	local box = size(self)
	move_to(self, vector.create(0, 0, box.z), 4)
end"#,
        |after| after.offset("sample") == Vec3::Z * 2.0,
    ),
    example(
        "carrier",
        r#"function used(self)
	local player = carrier(self)
	if player then
		log(`{player_name(player)} carries this`)
	end
end"#,
        |after| after.says("Anna carries this"),
    ),
    example(
        "player_carries",
        r#"function used(self)
	local player = user(self)
	if player and player_carries(player) == self then
		log("they have it in their hands")
	end
end"#,
        |after| after.says("they have it in their hands"),
    ),
    example(
        "player_let_go",
        r#"function activated(self)
	-- Nobody takes anything along from here.
	for _, player in players() do
		if player_let_go(player) then
			log(`{player_name(player)} let go`)
		end
	end
end"#,
        |after| {
            let sample = after.world.body(after.find("sample")).unwrap();
            after.says("Anna let go") && sample.carried_by.is_none()
        },
    ),
    example(
        "find_all",
        r#"function activated(self)
	for _, gate in find_all("gate") do
		activate(gate)
	end
end"#,
        |after| after.offset("gate").z > 1.0,
    ),
    example(
        "get",
        r#"function activated(self)
	log(`the gate moves {get(find("gate"), "speed")} metres per second`)
end"#,
        |after| after.says("the gate moves 2 metres per second"),
    ),
    example(
        "hide",
        r#"function used(self)
	hide(self)
	set_timer(self, 20)
end

function timer(self)
	show(self)
end"#,
        |after| after.is_hidden("sample"),
    ),
    example(
        "is_hidden",
        r#"-- A barrier that is there or not.
function activated(self)
	if is_hidden(self) then
		show(self)
	else
		hide(self)
	end
end"#,
        |after| after.is_hidden("sample"),
    ),
    example(
        "is_playing",
        r#"local first

function used(self)
	first = first or user(self)
end

function tick(self)
	if first and not is_playing(first) then
		log("the first visitor has left")
		first = nil
	end
end"#,
        |after| after.says("the first visitor has left"),
    ),
    Example {
        properties: "target gate",
        ..example(
            "links",
            r#"links("target", "What it opens")

function activated(self)
	log(`it opens {get(self, "target")}`)
end"#,
            |after| after.says("it opens gate"),
        )
    },
    example(
        "launch",
        r#"function used(self)
	local player = user(self)
	if player then
		-- A ball that bounces for half a second.
		local _, eyes = player_place(player)
		local speed = player_speed(player) + player_look(player) * 12
		launch("ball", eyes, speed, 0.5, true, true, player, self)
	end
end

function flight_hit(self, flight, place, entity, player)
	play_sound("bounce", place)
end

function flight_ended(self, flight, place)
	play_sound("pop", place)
end"#,
        |after| {
            let (pop, bounces) = after.sounds.split_last().unwrap();
            let is_right = pop == "pop" && !bounces.is_empty();
            is_right && bounces.iter().all(|sound| sound == "bounce")
        },
    ),
    example(
        "log",
        r#"function used(self)
	log("someone used it")
end"#,
        |after| after.log.contains("line=3 text=\"someone used it\""),
    ),
    example(
        "move_to",
        r#"function used(self)
	-- Below the floor at once, and up from there.
	move_to(self, vector.create(0, 0, -2))
	move_to(self, vector.zero, 4)
end"#,
        |after| after.offset("sample") == Vec3::ZERO,
    ),
    example(
        "name",
        r#"function activated(self)
	log(`this is {name(self)}`)
end"#,
        |after| after.says("this is sample"),
    ),
    example(
        "needs_shapes",
        r#"needs_shapes()

function used(self)
	move_to(self, vector.create(0, 0, 1), 2)
end"#,
        |after| {
            after
                .world
                .types()
                .get("sample")
                .unwrap()
                .does_need_shapes()
        },
    ),
    example(
        "offset",
        r#"function used(self)
	-- Half a metre higher each time.
	move_to(self, offset(self) + vector.create(0, 0, 0.5), 2)
end"#,
        |after| after.offset("sample") == Vec3::Z * 0.5,
    ),
    example(
        "place",
        r#"function activated(self)
	local way = place(find("gate")) - place(self)
	log(`the gate is {vector.magnitude(way) // 1} metres away`)
end"#,
        |after| after.says("the gate is 5 metres away"),
    ),
    example(
        "play_sound",
        r#"function used(self)
	play_sound("bell", self)
	-- The whole map hears this one.
	play_sound("thunder", vector.create(0, 0, 50), 1000)
end"#,
        |after| after.sounds == ["bell", "thunder"],
    ),
    example(
        "player_hold",
        r#"function used(self)
	local player = user(self)
	if player then
		player_hold(player, "wrench")
		log(`now they have a {player_holds(player)}`)
	end
end"#,
        |after| after.says("now they have a wrench"),
    ),
    example(
        "player_holds",
        r#"function used(self)
	local player = user(self)
	if player then
		player_hold(player, "key")
		if player_holds(player) == "key" then
			log("the door opens")
		end
	end
end"#,
        |after| after.says("the door opens"),
    ),
    example(
        "is_held",
        r#"state("steps", 0, "For how many steps anyone has held the key")

function tick(self)
	for _, player in players() do
		if is_held(player, "flare") then
			set(self, "steps", get(self, "steps") + 1)
		end
	end
end"#,
        |after| {
            let steps: f64 = after.world.get(after.find("sample"), "steps").unwrap();
            steps == 31.0
        },
    ),
    example(
        "was_pressed",
        r#"function tick(self)
	for _, player in players() do
		if was_pressed(player, "flare") then
			show_message("No flares left", 2, player)
		end
	end
end"#,
        |after| after.effects == [(EffectKind::Message("No flares left".into()), true)],
    ),
    example(
        "player_look",
        r#"function tick(self)
	for _, player in players() do
		local _, eyes = player_place(player)
		local way = vector.normalize(place(self) - eyes)
		if vector.dot(player_look(player), way) > 0.95 then
			log("someone looks here")
		end
	end
end"#,
        |after| after.says("someone looks here"),
    ),
    example(
        "player_place",
        r#"function used(self)
	local player = user(self)
	if player then
		local feet, eyes = player_place(player)
		log(`feet at {feet.z // 1}, eyes at {eyes.z // 1}`)
	end
end"#,
        |after| after.says("feet at 0, eyes at 1"),
    ),
    example(
        "player_control",
        r#"-- A camera that a player looks through, until they press the use key again.
function used(self)
	local player = user(self)
	if not player then
		return
	elseif player_controls(player) == self then
		player_control(player)
	else
		local facing = vector.create(0, -1, 0)
		local lens = place(self) + facing
		if player_control(player, self, lens, facing, 60, 30) then
			log("looks through the camera")
		end
	end
end"#,
        |after| after.says("looks through the camera"),
    ),
    example(
        "player_controls",
        r#"function used(self)
	local player = user(self)
	if player and not player_controls(player) then
		player_control(player, self)
		if player_controls(player) == self then
			log("has the controls")
		end
	end
end"#,
        |after| after.says("has the controls"),
    ),
    example(
        "controller",
        r#"function used(self)
	local player = controller(self)
	if player then
		show_message(`{player_name(player)} sits here`, 2, user(self))
	elseif player_control(assert(user(self)), self) then
		log("sits down")
	end
end"#,
        |after| after.says("sits down"),
    ),
    example(
        "player_fall",
        r#"-- Whoever uses this gets a blow to the legs.
function used(self)
	local player = user(self)
	if player then
		local feet = player_place(player)
		if player_fall(player, player_look(player) * -6, feet) then
			set_timer(self, 0.2)
		end
	end
end

function timer(self)
	-- They stand up as soon as there is room.
	local player = user(self)
	if player and player_fallen(player) and not player_rise(player) then
		set_timer(self, 0.2)
	end
end"#,
        |after| {
            let (push, at) = (Vec3::X * 6.0, Some(Vec3::ZERO));
            let player = PLAYER;
            let down = Fall::Down { player, push, at };
            after.falls == [down, Fall::Up { player }]
        },
    ),
    example(
        "player_rise",
        r#"-- Helps everyone near it back to their feet.
function used(self)
	for _, player in players() do
		local spot = player_fallen(player)
		if spot and vector.magnitude(spot - place(self)) < 3 and not player_rise(player) then
			show_message("There is no room to stand up", 2, player)
		end
	end
end"#,
        |after| after.falls == [Fall::Up { player: OTHER }],
    ),
    example(
        "player_fallen",
        r#"function used(self)
	local player = user(self)
	if player and not player_fallen(player) then
		player_fall(player)
		local middle = player_fallen(player)
		if middle then
			log(`falls from {middle.z // 0.01} centimetres`)
		end
	end
end"#,
        |after| after.says("falls from 91 centimetres"),
    ),
    example(
        "player_leave_body",
        r#"-- They start again somewhere else, and their body stays here for a while.
function used(self)
	local player = user(self)
	if player then
		player_leave_body(player, 20)
		teleport(player, vector.create(0, -6, 0))
	end
end"#,
        |after| {
            matches!(
                after.falls[..],
                [Fall::Left {
                    player: PLAYER,
                    seconds: 20.0,
                    ..
                }]
            )
        },
    ),
    example(
        "player_wish",
        r#"-- A crane that the keys for walking move.
function used(self)
	player_control(assert(user(self)), self)
end

function tick(self)
	local player = controller(self)
	if player then
		local forward, right = player_wish(player)
		log(`wants {forward} ahead and {right} aside`)
		move_to(self, offset(self) + vector.create(right, forward, 0), 2)
	end
end"#,
        |after| after.says("wants 0 ahead and 0 aside"),
    ),
    example(
        "player_water",
        r#"function tick(self)
	for _, player in players() do
		local feet, eyes, liquid = player_water(player)
		if liquid == "slime" and eyes == 0 then
			log(`{feet} metres deep, and can breathe`)
		end
	end
end"#,
        |after| after.says("0.5 metres deep, and can breathe"),
    ),
    example(
        "player_animate",
        r#"function used(self)
	local player = user(self)
	if player then
		player_animate(player, "reach")
	end
end"#,
        |after| after.doings == [Some("reach".into())],
    ),
    example(
        "player_speed",
        r#"function used(self)
	local player = user(self)
	if player and vector.magnitude(player_speed(player)) > 5 then
		log("someone used it while running")
	end
end"#,
        |after| after.says("someone used it while running"),
    ),
    example(
        "players",
        r#"function activated(self)
	local near = players(place(self), 3)
	log(`{#near} of {#players()} players are here`)
end"#,
        |after| after.says("1 of 2 players are here"),
    ),
    Example {
        properties: "power 100",
        ..example(
            "property",
            r#"property("power", 60, "How bright it is, in watts")

function activated(self)
	log(`it has {get(self, "power")} watts`)
end"#,
            |after| after.says("it has 100 watts"),
        )
    },
    example(
        "player_trace",
        r#"function used(self)
	-- What the player points at, if it is close.
	local player = user(self)
	if player then
		local hit, surface, entity, other, part, material =
			player_trace(player, player_look(player), 3)
		if other then
			show_message(`You can reach their {part}`, 2, player)
		elseif entity == self then
			show_message("You can reach it", 2, player)
		elseif hit then
			-- As the map calls it, such as `bricks`.
			play_sound("knock", hit, 10, material)
		end
	end
end"#,
        |after| {
            let text = EffectKind::Message("You can reach it".into());
            after.effects == [(text, true)]
        },
    ),
    example(
        "push",
        r#"function used(self)
	local player = user(self)
	if player then
		push(player, vector.create(0, 0, 8))
	end
end"#,
        |after| after.says("pushed [0, 0, 8]"),
    ),
    example(
        "teleport",
        r#"function used(self)
	local player = user(self)
	if player and not teleport(player, vector.create(0, -6, 0), vector.create(0, 1, 0)) then
		show_message("Somebody is in the way", 2, player)
	end
end"#,
        |after| after.effects.is_empty() && after.world.player(PLAYER).is_some(),
    ),
    example(
        "random",
        r#"function activated(self)
	set_timer(self, random(0.1, 0.5))
end

function timer(self)
	log("nobody knows when")
end"#,
        |after| after.says("nobody knows when"),
    ),
    example(
        "remove",
        r#"function used(self)
	remove(self)
end"#,
        |after| after.world.find("sample").next().is_none(),
    ),
    example(
        "riders",
        r#"-- A plate that a player keeps down by standing on it.
function stepped_on(self, player)
	log(`{#riders(self)} on it`)
	move_to(self, vector.create(0, 0, -0.1), 1)
	set_timer(self, 0.5)
end

function timer(self)
	if #riders(self) > 0 then
		set_timer(self, 0.5)
	else
		move_to(self, vector.zero, 1)
	end
end"#,
        |after| after.says("1 on it"),
    ),
    example(
        "set",
        r#"function activated(self)
	set(find("gate"), "speed", 5)
end"#,
        |after| after.world.get::<f64>(after.find("gate"), "speed").unwrap() == 5.0,
    ),
    example(
        "set_timer",
        r#"function used(self)
	set_timer(self, 0.5)
end

function timer(self)
	log("half a second is over")
end"#,
        |after| after.says("half a second is over"),
    ),
    example(
        "shatter",
        r#"function used(self)
	-- Comes back after 20 seconds. `shatter(self)` alone would be for good.
	shatter(self, true)
	set_timer(self, 20)
end

function timer(self)
	show(self)
end"#,
        |after| after.broken == 1 && after.is_hidden("sample"),
    ),
    example(
        "state",
        r#"state("uses", 0, "How often players have used it")

function used(self)
	set(self, "uses", get(self, "uses") + 1)
end"#,
        |after| {
            after
                .world
                .get::<f64>(after.find("sample"), "uses")
                .unwrap()
                == 1.0
        },
    ),
    example(
        "share",
        r#"state("charge", 100, "How full it is, in percent")
share("charge")

function activated(self)
	set(self, "charge", get(self, "charge") - 10)
end"#,
        |after| {
            let shared = after.world.shared();
            let [shared] = shared[..] else { return false };
            (shared.entity, shared.property) == ("sample", "charge") && shared.value == &90.0.into()
        },
    ),
    example(
        "set_shine",
        r#"-- Its lights flicker for two seconds, and then go out.
function used(self)
	set_shine(self, "zzzazzaz")
	set_timer(self, 2)
end

function timer(self)
	set_shine(self, "a")
end"#,
        |after| after.world.shine(after.find("sample")).letters() == "zzzazzaz",
    ),
    example(
        "shine",
        r#"-- A switch for its own lights.
function activated(self)
	set_shine(self, if shine(self) == "a" then "z" else "a")
end"#,
        |after| after.world.shine(after.find("sample")) == Shine::dark(),
    ),
    example(
        "set_strength",
        r#"-- A fan that slows down over three seconds.
function activated(self)
	set_strength(self, 0, 3)
end"#,
        |after| after.world.strength(after.find("sample")).to() == 0.0,
    ),
    example(
        "strength",
        r#"-- Turns a conveyor around.
function activated(self)
	set_strength(self, -strength(self))
end"#,
        |after| after.world.strength(after.find("sample")).to() == -1.0,
    ),
    example(
        "show",
        r#"-- Two lamps in the same place, one of them lit.
function activated(self)
	hide(self)
	show(find("gate"))
end"#,
        |after| after.is_hidden("sample") && !after.is_hidden("gate"),
    ),
    example(
        "time",
        r#"state("ready_at", 0, "When it works again")

function used(self)
	if time() >= get(self, "ready_at") then
		set(self, "ready_at", time() + 5)
		log("it works")
	end
end"#,
        |after| {
            let ready: f64 = after.world.get(after.find("sample"), "ready_at").unwrap();
            after.says("it works") && ready >= 5.0
        },
    ),
    example(
        "strike",
        r#"state("left", 3, "How much it can still take")

function used(self)
	strike(self, 2, vector.zero, user(self))
	strike(self, 1)
end

function struck(self, player, strength)
	set(self, "left", get(self, "left") - strength)
	if get(self, "left") <= 0 then
		shatter(self)
	end
end"#,
        |after| after.broken == 1,
    ),
    example(
        "tell",
        r#"function used(self)
	tell("goal", user(self), 3)
end

-- Every script can have this function, also in other files.
function told(self, message, player, points)
	if message == "goal" and player then
		show_message(`{points} points for you`, 4, player)
	end
end"#,
        |after| {
            let text = EffectKind::Message("3 points for you".into());
            after.effects == [(text, true)]
        },
    ),
    example(
        "trace",
        r#"function activated(self)
	local from = place(self)
	local hit, surface, entity, player, material = trace(from, from + vector.create(20, 0, 0))
	if player then
		log("a player is in the way")
	elseif entity then
		log(`{name(entity)} is in the way`)
	elseif hit then
		log(`the map is in the way, with its material {material}`)
	end
end"#,
        |after| after.says("a player is in the way"),
    ),
    example(
        "turn_to",
        r#"function used(self)
	-- A door that opens around one of its edges in half a second.
	turn_to(self, 90, 180, 0, vector.create(1, 0, 0))
end"#,
        |after| after.angle("sample") == 90.0,
    ),
    example(
        "turned",
        r#"function used(self)
	-- An eighth of a turn more each time.
	turn_to(self, turned(self) + 45, 360)
end"#,
        |after| after.angle("sample") == 45.0,
    ),
    example(
        "user",
        r#"function used(self)
	local player = user(self)
	if player then
		play_sound("welcome", (player_place(player)))
	end
end"#,
        |after| after.sounds == ["welcome"],
    ),
    example(
        "flash_screen",
        r#"function used(self)
	-- White for everyone, and red for whoever used it.
	flash_screen(vector.create(255, 255, 255), 2)
	flash_screen(vector.create(255, 0, 0), 0.5, user(self))
end"#,
        |after| {
            let [white, red] = [[255; 3], [255, 0, 0]].map(EffectKind::Flash);
            after.effects == [(white, false), (red, true)]
        },
    ),
    example(
        "cover_screen",
        r#"function used(self)
	-- The end: everyone's view turns black within 3 seconds and stays so.
	cover_screen(vector.zero, 3)
end"#,
        |after| after.effects == [(EffectKind::Cover([0; 3]), false)],
    ),
    example(
        "burst",
        r#"function used(self)
	-- Fireworks: one as usual, and a green one above.
	burst(place(self), 2)
	burst(place(self) + vector.create(0, 0, 3), 4, { vector.create(200, 255, 200), vector.create(0, 90, 0) })
end"#,
        |after| {
            let middle = Vec3::new(-2.5, 0.0, 1.0);
            let green = [[200, 255, 200], [0, 90, 0]];
            let green = Burst::new(middle + Vec3::Z * 3.0, 4.0, &green);
            after.bursts == [Burst::new(middle, 2.0, &[]).unwrap(), green.unwrap()]
        },
    ),
    example(
        "place_mark",
        r#"function used(self)
	-- Leaves a mark on the surface above this entity, and one that moves with it.
	place_mark("scorch", place(self) + vector.create(0, 0, 1), vector.create(0, 0, 1), 0.5)
	place_mark("badge", place(self), vector.create(1, 0, 0), 0.4, self, 90)
end"#,
        |after| {
            let middle = Vec3::new(-2.5, 0.0, 1.0);
            after.marks.len() == 2
                && after.marks[0]
                    == world::Mark::new("scorch", middle + Vec3::Z, Vec3::Z, 0.5, 0.0, None)
                        .unwrap()
                && after.marks[1].picture() == "badge"
                && after.marks[1].mover().is_some()
        },
    ),
    example(
        "set_light",
        r#"function tick(self)
	for _, player in players() do
		if was_pressed(player, "flare") then
			-- It shines where they look, from beside their head.
			set_light(player, 20, vector.create(255, 240, 200), 4, 50, nil, vector.create(0, -0.3, 0))
		end
	end
end"#,
        |after| {
            let light = Light::new([255, 240, 200], 4.0, 20.0).unwrap();
            let light = light.spot(50.0, Vec3::X).unwrap();
            let light = light.at(Vec3::Y * -0.3).unwrap();
            let [shining] = &after.lights[..] else {
                return false;
            };
            (shining.carrier, shining.light) == (Carrier::Player(PLAYER), light)
        },
    ),
    example(
        "take_light",
        r#"function used(self)
	-- It glows red for a while.
	set_light(self, 6, vector.create(255, 40, 20), 2)
	set_timer(self, 0.3)
end

function timer(self)
	take_light(self)
	log("dark again")
end"#,
        |after| after.says("dark again") && after.lights.is_empty(),
    ),
    example(
        "flash_light",
        r#"function used(self)
	-- As bright sparks would.
	local above = place(self) + vector.create(0, 0, 2)
	burst(above, 1)
	flash_light(above, 0.8, 10, vector.create(255, 220, 150), 5)
end"#,
        |after| {
            let [shining] = &after.lights[..] else {
                return false;
            };
            let above = Carrier::Place(Vec3::new(-2.5, 0.0, 3.0));
            (shining.carrier, shining.fades) == (above, Some(0.8))
                && after.world.lights().count() == 0
        },
    ),
    example(
        "set_sound",
        r#"function used(self)
	-- It hums for whoever is within 12 metres, and gets louder in two seconds.
	set_sound(self, "hum", 12, 0.25, 2)
	set_timer(self, 0.3)
end

function timer(self)
	set_sound(self, "hum", 12, 1, 2)
end"#,
        |after| {
            let sample = after.find("sample");
            let hum = OngoingSound::new("hum", 12.0, 1.0, 2.0).unwrap();
            let sounding = after.world.ongoing_of(Owner::Entity(sample)).unwrap();
            // Still the first one.
            sounding.number == 1
                && (sounding.carrier, &sounding.sound) == (Carrier::Entity(sample), &hum)
        },
    ),
    example(
        "take_sound",
        r#"function used(self)
	set_sound(self, "alarm")
	set_timer(self, 0.3)
end

function timer(self)
	take_sound(self)
	log("quiet again")
end"#,
        |after| after.says("quiet again") && after.world.ongoing().count() == 0,
    ),
    example(
        "debug_line",
        r#"function tick(self)
	-- Always from here to the gate.
	debug_line(place(self), place(find("gate")), vector.create(255, 200, 0))
end"#,
        |after| {
            let line = Shape::line(Vec3::new(-2.5, 0.0, 1.0), Vec3::new(3.1, 0.0, 1.0));
            after.shapes.len() > 1 && after.shapes[0] == line.color([255, 200, 0])
        },
    ),
    example(
        "debug_box",
        r#"function tick(self)
	-- Where this script looks for players.
	debug_box(place(self) - vector.one, place(self) + vector.one)
end"#,
        |after| {
            let middle = Vec3::new(-2.5, 0.0, 1.0);
            let area = Shape::cuboid(middle - Vec3::ONE, middle + Vec3::ONE);
            after.shapes.first() == Some(&area)
        },
    ),
    example(
        "debug_sphere",
        r#"function tick(self)
	-- How far `reach` gets from here.
	debug_sphere(place(self), 5)
end"#,
        |after| after.shapes.first() == Some(&Shape::sphere(Vec3::new(-2.5, 0.0, 1.0), 5.0)),
    ),
    example(
        "debug_label",
        r#"function used(self)
	-- Readable for two seconds, in green.
	debug_label(place(self), "used", vector.create(0, 255, 0), 2)
end"#,
        |after| {
            let label = Shape::label(Vec3::new(-2.5, 0.0, 1.0), "used");
            after.shapes.first() == Some(&label.color([0, 255, 0]))
        },
    ),
    example(
        "shake_screen",
        r#"function used(self)
	-- Felt up to 40 metres away.
	shake_screen(place(self), 2, 1.5, 40)
	play_sound("explosion", self, 60)
end"#,
        |after| {
            let shake = EffectKind::Shake {
                place: Vec3::new(-2.5, 0.0, 1.0),
                strength: 2.0,
                range: 40.0,
            };
            after.effects == [(shake, false)]
        },
    ),
    example(
        "reach",
        r#"function used(self)
	-- A gust pushes everyone near, more the closer they are.
	local _, _, near, shares = reach(self, 5)
	for i, player in near do
		push(player, vector.create(0, 0, 8 * shares[i]))
	end
	log(`it lifted {#near}`)
end"#,
        |after| after.says("it lifted 1"),
    ),
    example(
        "show_message",
        r#"function used(self)
	show_message("The gate opens in 10 seconds", 4)
	show_message("You pressed the button", 4, user(self))
end"#,
        |after| {
            let all = "The gate opens in 10 seconds";
            let [all, one] =
                [all, "You pressed the button"].map(|text| EffectKind::Message(text.into()));
            after.effects == [(all, false), (one, true)]
        },
    ),
    example(
        "show_text",
        r#"state("uses", 0, "How often anyone used it")

function used(self)
	set(self, "uses", get(self, "uses") + 1)
	show_text("top", `Uses: {get(self, "uses")}`)
	show_text("bottom", "Press E again", user(self))
	set_timer(self, 0.2)
end

function timer(self)
	show_text("bottom", nil, user(self))
end"#,
        |after| {
            let text = ScreenText::new("Uses: 1").unwrap();
            after.world.written(PLAYER) == [(ScreenPlace::Top, text)]
        },
    ),
    example(
        "player_name",
        r#"function used(self)
	local player = user(self)
	if player then
		-- Nobody reads it without a view script or a menu that shows it.
		send_text(`{player_name(player)} has found the way out`)
	end
end"#,
        |after| after.sent == [sent(None, "Anna has found the way out", None)],
    ),
    example(
        "player_delay",
        r#"function activated(self)
	for _, player in players() do
		if player_delay(player) > 0.2 then
			log("someone has a slow connection")
		end
	end
end"#,
        |after| after.says("someone has a slow connection"),
    ),
    example(
        "send_text",
        r#"-- Players only hear those who are at most 20 metres away.
function said(self, player, channel, text)
	if is_playing(player) then
		local near = players((player_place(player)), 20)
		send_text(text, player, near)
	end
end"#,
        |after| after.sent == [sent(Some(PLAYER), "hello", Some(&[PLAYER, OTHER]))],
    ),
    example(
        "set_column",
        r#"-- Goals of each player.
local goals = {}

function touched(self, player)
	goals[player] = (goals[player] or 0) + 1
end

function tick(self)
	for _, player in players() do
		set_column(player, "goals", goals[player] or 0)
	end
end"#,
        |after| {
            let columns = after.world.columns(OTHER);
            columns.and_then(|columns| columns.get("goals")) == Some(&Value::Number(0.0))
        },
    ),
];

fn sent(from: Option<PlayerId>, text: &str, to: Option<&[PlayerId]>) -> Sent {
    Sent {
        from,
        channel: Channel::default(),
        text: TalkText::new(text).unwrap(),
        to: to.map(<[_]>::to_vec),
    }
}

/// Runs an example for a second. The player who uses it leaves after half of it.
fn run(example: &Example) -> After {
    const STEPS: u32 = 60;
    let source = match example.function {
        "entity_type" => example.code.to_string(),
        _ => format!("{FIRST}{}", example.code),
    };
    let times = Times {
        step: LONG,
        call: LONG,
    };
    let (types, errors) = common::types(&[("scripts/example.luau", &source)], times);
    assert!(errors.is_empty(), "{}: {errors:?}", example.function);
    let has_sample = types.get("sample").is_some();
    let mut world = World::new(types, Duration::from_secs(1) / STEPS);

    let mut map = MAP.to_string();
    if has_sample {
        let properties = example.properties;
        write!(map, "\nentity sample name sample {properties}\n{SAMPLE}").unwrap();
    }
    let map = map_text::parse(map.as_bytes()).unwrap();
    let warnings = game_server::create_entities(&mut world, &map);
    assert_eq!(warnings.total, 0, "{}: {warnings:?}", example.function);
    let physics = (physics_classic::BACKEND.create)(&map);
    world.set_physics(Rc::new(RefCell::new(physics)));

    let player = |id, x, y, look| {
        let mut state = PlayerState::at(Vec3::new(x, y, 0.0));
        state.velocity = Vec3::Y * 6.0;
        Player::new(id, state, look)
    };
    let mut user = player(PLAYER, 0.0, 0.0, Vec3::NEG_X);
    let mut other = player(OTHER, 0.0, 5.0, Vec3::X);
    if example.function == "riders" {
        other.state = PlayerState::at(Vec3::new(-2.5, 0.0, 2.0));
        other.state.on_ground = true;
    }
    if example.function == "player_rise" {
        world.set_fallen([(OTHER, Vec3::new(-1.0, 1.0, 0.2))].into());
    }
    // Holds the key for half a second.
    (user.actions.held, user.actions.pressed) = (1, 1);
    world.set_players(vec![user, other]);
    world.set_actions(vec!["flare".into()]);
    world.set_falling(true);
    for (id, name, delay) in [(PLAYER, "Anna", 0.05), (OTHER, "Ben", 0.25)] {
        let name = PlayerName::new(name).unwrap();
        world.set_listed(id, Listed { name, delay });
    }
    world.add_said(Said {
        player: PLAYER,
        channel: Channel::default(),
        text: TalkText::new("hello").unwrap(),
    });
    let sample = world.find("sample").next();
    if let Some(sample) = sample {
        if ["carrier", "player_carries", "player_let_go"].contains(&example.function) {
            world.body_mut(sample).unwrap().carried_by = Some(PLAYER);
        }
        world.activate(sample).unwrap();
        world.press(sample, PLAYER).unwrap();
    }
    let (mut doings, mut falls) = (Vec::new(), Vec::new());
    let (mut sounds, mut effects, mut broken) = (Vec::new(), Vec::new(), 0);
    let (mut bursts, mut marks, mut sent) = (Vec::new(), Vec::new(), Vec::new());
    let (mut shapes, mut lights) = (Vec::new(), Vec::new());
    let mut board = Board::default();
    board.show([SCRIPTS.into()]);
    let log = logged(|| {
        for step in 0..STEPS {
            board.begin(Duration::ZERO);
            board.collect(|| world.step());
            shapes.extend(board.shapes().map(|(_, shape)| shape.clone()));
            if step == 0 {
                let mut players = world.players().to_vec();
                players[0].actions.pressed = 0;
                world.set_players(players);
            }
            broken += world.broken().len();
            sounds.extend(world.sounds().iter().map(|sound| sound.name().to_string()));
            doings.extend(world.doings().iter().map(|(_, action)| action.clone()));
            falls.extend(world.falls());
            bursts.extend(world.bursts());
            marks.extend(world.marks().iter().cloned());
            sent.extend(world.take_sent());
            for (effect, player) in world.effects() {
                let is_theirs = *player == Some(PLAYER);
                effects.push((effect.kind().clone(), is_theirs));
            }
            if step == STEPS / 2 {
                lights.extend(world.lights().copied());
                if let Some(user) = world.player(PLAYER).filter(|user| user.push != Vec3::ZERO) {
                    let text = format!("pushed {}", user.push);
                    tracing::info!(text);
                }
                world.set_players(vec![other]);
            }
        }
    });
    // For questions about who used something.
    world.set_players(vec![user, other]);
    After {
        world,
        log,
        sounds,
        effects,
        bursts,
        marks,
        doings,
        falls,
        sent,
        broken,
        lights,
        shapes,
    }
}

#[test]
fn every_example_works() {
    for example in EXAMPLES {
        let after = run(example);
        let function = example.function;
        assert!((example.works)(&after), "{function}: {}", after.log);
        assert!(!after.log.contains("WARN"), "{function}: {}", after.log);
        let calls = format!("{function}(");
        assert!(example.code.contains(&calls), "{function} is not in it");
    }
}

#[test]
fn the_list_of_functions_is_up_to_date() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/script-functions.md"
    );
    let start = "# Functions for scripts\n\n\
        What a script on the server can call. [Scripts](scripts.md) shows how to use them. This \
        list is made from the code: `UPDATE_DOCS=1 cargo test -p game_scripts` writes it.\n\n\
        The examples are in Luau. Each one needs a line with `entity_type` first.\n\n";
    let example = |function: &str| {
        let mut examples = EXAMPLES.iter();
        let found = examples.find(|example| example.function == function);
        let code = found.unwrap_or_else(|| panic!("`{function}` needs an example"));
        format!("```luau\n{}\n```\n\n", code.code)
    };
    let list = game_scripts::functions().to_markdown(example);
    let list = start.to_string() + list.trim_end() + "\n";
    if std::env::var_os("UPDATE_DOCS").is_some() {
        std::fs::write(path, &list).unwrap();
    }
    let written = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    assert!(
        written == list,
        "run UPDATE_DOCS=1 cargo test -p game_scripts"
    );
}

/// Those in `docs/saves.md` have to load.
#[test]
fn the_scripts_about_saved_games_work() {
    let text = include_str!("../../../docs/saves.md").replace('\r', "");
    let scripts = text.split("```luau\n").skip(1);
    let scripts: Vec<&str> = scripts.map(|s| s.split("```").next().unwrap()).collect();
    let names: Vec<String> = (0..scripts.len()).map(|i| format!("{i}.luau")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(String::as_str).zip(scripts).collect();
    let times = Times {
        step: LONG,
        call: LONG,
    };
    let (types, errors) = common::types(&files, times);
    assert!(errors.is_empty(), "{errors:?}");
    for name in ["checkpoint", "pit", "arrival"] {
        assert!(types.get(name).is_some(), "{name}");
    }
}
