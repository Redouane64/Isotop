// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Scripts of a game or a map, which can come from a stranger.

use crate::{Shape, Target};
use game_scripts::{File, register};
use item_scripts::{Input, ItemScripts};
use modules::{Module, assemble};
use script_api::{Error, Function, Functions, Kind, Languages, Limits, Parameter, Problem, Value};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use view_scripts::{Action, Form, HeldItem, Known, Pressed, Times, ViewScripts};
use world::{
    Body, Channel, EntityTypes, HeardText, MAX_SOUNDS, MapEntity, Player, PlayerId, PlayerName,
    ScreenPlace, ScreenText, TalkText, World,
};

const LIMITS: Limits = Limits {
    time: Duration::from_millis(20),
    memory: 4 << 20,
};

const VALUES: &str = r##"local count , names = 0 , { "a" , "b" }
type Point = { x : number , y : number ? }
local function add ( a : number , ... ) : number
return a + select ( "#" , ... )
end
function run ( text , number )
count += add ( number , 1 , 2 )
local place = vector.create ( 1 , count , -3 ) * 2
names [ # names + 1 ] = echo ( text ) or `{ count } things`
for i , name in names do
if i % 2 == 0 and name ~= "b" then continue end
count = math.max ( count , # name )
end
return table.concat ( names , "," ) , place , count , nil , true
end
"##;

const CONTROL: &str = r##"--[[ Everything that waits , fails or repeats ]]
local seen = setmetatable ( { } , { __index = function ( t , k ) return k end , __lt = rawequal } )
local wait = coroutine.wrap ( function ( ... )
while true do pcall ( coroutine.yield , ... ) end
end )
function run ( text )
wait ( text )
local ok , why = pcall ( error , { text } )
local fixed = xpcall ( echo , function ( e ) return tostring ( e ) end , 5 )
repeat ok = not ok until ok
table.sort ( { 3 , 1 , 2 } , function ( a , b ) return a > b end )
return ( string.gsub ( text , "%w+" , seen ) ) , string.format ( "%5.1f %q" , 1.5 , text )
end
"##;

pub const SCRIPT: Target = Target {
    name: "script",
    // The interface takes text, which `tests/readers.rs` does not look for.
    readers: &[],
    shape: Shape::Text(&[
        "(",
        ")",
        "{",
        "}",
        "[[",
        "]]",
        "..",
        "...",
        "=",
        "==",
        "<",
        "#",
        "`{",
        "::",
        "?",
        "end",
        "function",
        "function(...)",
        "while true do",
        "for _ in",
        "do",
        "then",
        "return",
        "local",
        "type",
        "echo",
        "echo(",
        "run",
        "run(...)",
        "self",
        "nil",
        "0/0",
        "1e308",
        "2^53",
        "\"\\xff\"",
        "\"[%a\"",
        "\"%f[%w]%b()(.-)%1\"",
        "string.rep(\"a\",1e6)",
        "string.rep",
        "string.find",
        "string.split",
        "string.format",
        "table.create(1e5,1)",
        "table.create",
        "table.move",
        "table.unpack",
        "table.clone",
        "table.freeze",
        "table.sort",
        "table.find",
        "coroutine.create",
        "coroutine.resume",
        "coroutine.close",
        "coroutine.running()",
        "setmetatable",
        "getmetatable(\"\")",
        "rawset",
        "utf8.codes",
        "vector.zero",
        "pcall",
        "xpcall",
        "error",
        "@native",
        "\u{1b}",
        "\0",
    ]),
    seeds: || vec![VALUES.into(), CONTROL.into()],
    max_len: 64 << 10,
    // Also what waits to be given to the engine, and the texts of errors.
    max_memory: 32 << 20,
    max_time: Duration::from_secs(10),
    run,
};

fn file_name() -> String {
    let name = script_luau::LuauModule.info().name;
    format!("a.{}", name.trim_start_matches("script_"))
}

fn run(input: &[u8]) -> bool {
    let languages: Languages = assemble(&[&script_luau::LuauModule])
        .unwrap()
        .take()
        .unwrap();
    let file = file_name();

    let mut functions = Functions::default();
    let value = Parameter::new("value", Kind::Text, "Any text").optional();
    let echo = Function {
        name: "echo",
        description: "Returns its input",
        inputs: vec![value.clone()],
        results: vec![value],
    };
    let logic = |(): &mut (), inputs: &[Value]| Ok(inputs.to_vec());
    functions.register(echo, logic).unwrap();

    let source = String::from_utf8_lossy(input);
    let lines = source.split('\n').count();
    let check = |error: Error| {
        assert!(error.line.is_none_or(|line| (1..=lines).contains(&line)));
        if let Problem::Failed(message) = &error.problem {
            assert!(!message.contains(".rs"), "{message}");
        }
    };
    let calls = languages.calls(&file, &source);
    for call in &calls {
        assert!((1..=lines).contains(&call.line));
        let line = source.split('\n').nth(call.line - 1);
        assert!(line.is_some_and(|line| line.contains(&call.function)));
    }
    let mut script = match languages.load(&file, &source, LIMITS, &mut functions.on(&mut ())) {
        Ok(script) => script,
        Err(error) => {
            check(error);
            return false;
        }
    };
    // What the script defines itself is no mistake.
    assert!(!calls.iter().any(|call| script.defines(&call.function)));
    let inputs = [Value::Text("two words".into()), Value::Number(2.0)];
    for _ in 0..2 {
        match script.call("run", &inputs, &mut functions.on(&mut ())) {
            Ok(results) => {
                let is_id = |value: &Value| matches!(value, Value::Entity(_) | Value::Player(_));
                let made = |value: &Value| match value {
                    Value::List(values) => values.iter().any(is_id),
                    value => is_id(value),
                };
                assert!(!results.iter().any(made), "a script made an id");
            }
            Err(error) => check(error),
        }
    }
    true
}

const TYPE: &str = r##"entity_type ( "thing" , "Does everything" )
needs_shapes ( )
property ( "speed" , 2 , "Metres per second" )
property ( "way" , vector.create ( 0 , 0 , 2 ) , "Where it goes" )
property ( "friend" , nil , "Another one" )
links ( "target" , "What it starts" )
state ( "count" , 0 , "How often" )
share ( "count" )
function activated ( self )
set ( self , "count" , get ( self , "count" ) + 1 )
set ( self , "friend" , create ( "thing" , "new" ) )
set_timer ( self , random ( 0 , 0.05 ) )
activate_links ( self , "target" )
end
function used ( self )
move_to ( self , offset ( self ) + get ( self , "way" ) , get ( self , "speed" ) , 0.25 )
log ( `{ name ( self ) } at { time ( ) }` )
end
function timer ( self )
local other = find ( "new" )
if other and exists ( other ) then shatter ( other ) end
activate ( self , user ( self ) )
end
function released ( self )
take_sound ( self )
for i , one in find_all ( "a" ) do activate ( one ) end
end
function blocked ( self )
follow_path ( self , "rails" , 3 , path_distance ( self , "rails" ) + 2 )
follow_path ( self , path_shared ( self , "siding" ) and "siding" or "rails" , 3 )
local place = path_place ( "rails" , path_nearest ( "rails" , vector.zero ) )
play_sound ( "alarm" , self , 5 )
set_sound ( self , "hum" , 5 , 0.5 , 1 )
end
function started ( self )
move_to ( self , vector.zero , 5 )
end
function arrived ( self )
for i , one in find_all ( "a" ) do set ( one , "speed" , i ) end
end
function changed ( self )
log ( "changed" )
end
function touched ( self , player )
push ( player , vector.zero )
end
function stepped_on ( self , player )
if riders ( self ) [ 1 ] == player then log ( "on it" ) end
end
function tick ( self )
set ( self , "target" , "a new" )
for i , player in players ( place ( self ) , 100 ) do
local feet , eyes = player_place ( player )
local hit , surface , entity , other = trace ( place ( self ) , eyes )
if is_playing ( player ) then push ( player , player_speed ( player ) + player_look ( player ) ) end
play_sound ( "step-1" , feet )
flash_screen ( vector.create ( 255 , 0 , 0 ) , 1 , player )
if player_water ( player ) > 1 then flash_screen ( vector.create ( 0 , 0 , 255 ) , 1 , player ) end
shake_screen ( feet , 2 , 1 , 30 )
show_message ( "Run" , 3 , player )
end
end
"##;

pub const ENTITY_TYPE: Target = Target {
    name: "entity-type",
    readers: &[],
    shape: Shape::Text(&[
        "nil",
        "self",
        "1e308",
        "-1",
        "0/0",
        "\"\"",
        "\"a\"",
        "\"door\"",
        "\"thing\"",
        "\"timer\"",
        "\"use\"",
        "\"name\"",
        "\"count\"",
        "while true do",
        "end",
        "(",
        ")",
        "create",
        "remove",
        "shatter",
        "activate",
        "set",
        "get",
        "find",
        "find_all",
        "players",
        "players()[1]",
        "riders",
        "player_place",
        "push",
        "user",
        "place",
        "trace",
        "play_sound",
        "set_sound",
        "take_sound",
        "flash_screen",
        "shake_screen",
        "show_message",
        "{}",
        "set_timer",
        "move_to",
        "follow_path",
        "path_place",
        "path_distance",
        "path_shared",
        "\"siding\"",
        "\"rails\"",
        "state",
        "property",
        "links",
        "share",
        "entity_type",
        "vector.zero",
        "string.rep(\"a\",2000)",
    ]),
    seeds: || vec![TYPE.into()],
    max_len: 64 << 10,
    // What the language needs, and all the entities that the script can create.
    max_memory: 256 << 20,
    max_time: Duration::from_secs(10),
    run: run_in_world,
};

fn run_in_world(input: &[u8]) -> bool {
    let modules: [&dyn Module; 2] = [&script_luau::LuauModule, &mechanisms::MechanismsModule];
    let mut registry = assemble(&modules).unwrap();
    let mut types: EntityTypes = registry.take().unwrap();
    let own = types.iter().count();
    let file = File {
        name: file_name(),
        source: String::from_utf8_lossy(input).into(),
        is_replaceable: false,
    };
    let errors = register(
        vec![file],
        registry.take().unwrap(),
        Default::default(),
        &mut types,
    );
    assert_eq!(types.iter().count(), own + 1 - errors.len());

    let names: Vec<String> = types.iter().map(|t| t.name().into()).collect();
    let mut world = World::new(types, Duration::from_millis(10));
    let bounds = physics_api::Bounds {
        min: glam::Vec3::ZERO,
        max: glam::Vec3::ONE,
    };
    let entities = names.iter().enumerate().map(|(i, type_name)| MapEntity {
        type_name,
        properties: vec![("name", "a")],
        body: Some(Body::new(i, bounds)),
    });
    let map = b"isotope-map 1\nspawn at 0 0 0\nbox min -9 -9 -1 max 9 9 0 texture a
        path rails at 0 0 0 at 5 0 0 at 5 5 1
        path siding at 1 0 0 at 9 0 0";
    let map = map_text::parse(map).unwrap();
    world.set_paths(map.numbered_paths());
    world.create_from_map(&entities.collect::<Vec<_>>());
    let physics = (physics_classic::BACKEND.create)(&map);
    world.set_physics(Rc::new(RefCell::new(physics)));
    let player = PlayerId::from_bits(1);
    let state = physics_api::PlayerState::at(glam::Vec3::new(3.0, 0.0, 0.0));
    for id in world.ids().collect::<Vec<_>>() {
        world.activate(id).unwrap();
        world.press(id, player).unwrap();
        world.release(id).unwrap();
        if let Ok(body) = world.body_mut(id) {
            body.blocked = true;
        }
    }
    for _ in 0..10 {
        world.set_players(vec![Player::new(player, state, glam::Vec3::X)]);
        world.step();
        assert!(world.players()[0].push.is_finite());
        assert!(world.sounds().len() <= MAX_SOUNDS);
    }
    for id in world.ids() {
        for (_, value) in world.values(id).unwrap() {
            match value {
                world::Value::Text(text) => assert!(text.len() <= 1024),
                world::Value::Number(number) => assert!(number.is_finite()),
                world::Value::Vector(vector) => assert!(vector.is_finite()),
                _ => {}
            }
        }
        if let Ok(pose) = world.pose(id) {
            assert!(pose.place().is_finite());
        }
    }
    errors.is_empty()
}

const DISPLAY: &str = r##"local calls , before = 0 , nil
function draw ( )
calls += 1
local charge , ready = own_state ( "charge" ) , own_state ( "ready" )
if charge then
draw_box ( "bottom" , 124 , 14 , 0 , 0 , vector.zero , 0.5 )
draw_box ( "bottom right" , 12 * charge , ready or 1 , -5 , -2 , vector.create ( 217 , 153 , 51 ) )
end
if time ( ) % 1 < 0.5 then draw_text ( "middle" , own_item ( ) or "none" , 0 , 60 , 16 ) end
if charge then draw_text ( "bottom left" , `{ own_item ( ) } { charge }` ) end
local score = shown_text ( "top right" )
if shared_value ( "generator" , "charge" ) == 7 then log ( "low" ) end
if score then draw_text ( "top" , score , 0 , 40 , 48 , vector.create ( 255 , 220 , 0 ) ) end
draw_text ( "top" , "Goal" , 0 , 0 , 30 , nil , "title" )
draw_box ( "top" , 9 , 9 , 0 , 0 , nil , 1 , 4 )
start_block ( "bottom left" , 300 , 0 , -20 , 4 , 200 )
add_box ( vector.zero , 0.5 , 6 , 8 )
for place = 2 , 1 , -1 do
local text , from , name = heard_text ( place )
if text then
add_text ( name or "" , 14 , vector.create ( 255 , 220 , 0 ) , "bold" , 0.8 )
add_part ( text )
add_box ( )
end
end
local speed = vector.magnitude ( own_speed ( ) + own_place ( ) )
if before ~= charge then play_sound ( "few-left" ) end
before = charge
log ( `{ speed } in { calls }` )
end
"##;

pub const VIEW: Target = Target {
    name: "view-script",
    readers: &[],
    shape: Shape::Text(&[
        "nil",
        "1e308",
        "-1",
        "0/0",
        "\"\"",
        "\"a\"",
        "\"top\"",
        "\"middle\"",
        "while true do",
        "for i = 1 , 1000 do",
        "end",
        "(",
        ")",
        "draw",
        "draw_text",
        "draw_box",
        "start_block",
        "start_block ( \"bottom\" , 300 )",
        "add_text",
        "add_part",
        "add_box ( )",
        "heard_text ( 1 )",
        "\"bold\"",
        "own_item ( )",
        "own_state ( \"charge\" )",
        "own_place ( )",
        "was_pressed ( \"flare\" )",
        "key_of ( \"flare\" )",
        "setting ( \"volume\" )",
        "request ( \"open map\" )",
        "shown_text",
        "shared_value ( \"generator\" , \"charge\" )",
        "play_sound",
        "log",
        "vector.zero",
        "string.rep(\"a\",150)",
        "string.rep(\"\\n\",5)",
    ]),
    seeds: || vec![DISPLAY.into()],
    max_len: 64 << 10,
    max_memory: 32 << 20,
    max_time: Duration::from_secs(10),
    run: run_beside_the_picture,
};

fn run_beside_the_picture(input: &[u8]) -> bool {
    let mut registry = assemble(&[&script_luau::LuauModule]).unwrap();
    let source = String::from_utf8_lossy(input).into();
    let files = vec![(file_name(), source)];
    let (mut scripts, errors) = ViewScripts::new(files, registry.slot(), Times::default());
    let flare = Action {
        key: None,
        own: Some(Pressed::default()),
    };
    let shared = [("charge".into(), 7.0.into())];
    let known = Known {
        item: Some(HeldItem {
            name: "torch".into(),
            values: vec![("charge".into(), 7.0), ("ready".into(), 21.0)],
        }),
        texts: vec![(ScreenPlace::TopRight, ScreenText::new("3 : 2").unwrap())],
        shared: Arc::new([("generator".into(), shared.into())].into()),
        actions: [("flare".into(), flare)].into(),
        heard: Arc::new(vec![HeardText {
            from: PlayerName::new("Zoë").map(|name| (1, name)),
            channel: Channel::default(),
            text: TalkText::new("مرحبا {a} hello").unwrap(),
            at: Duration::ZERO,
        }]),
        settings: [("volume".into(), settings::Value::Number(1.0))].into(),
        ..Default::default()
    };
    for second in 0..3 {
        scripts.run(known.clone(), Duration::from_secs(second));
        assert!(scripts.take_sounds().len() <= 4);
        assert!(scripts.take_requests().len() <= 4);
        assert!(scripts.shapes().count() <= 256);
        for shape in scripts.shapes() {
            assert!(shape.offset.is_finite());
            match &shape.form {
                Form::Text { size, .. } => assert!((8.0..=64.0).contains(size)),
                Form::Box { size, corner } => {
                    assert!(size.is_finite() && size.min_element() >= 0.0);
                    assert!((0.0..=10_000.0).contains(corner));
                }
                Form::Block(block) => {
                    let parts: Vec<_> = block.texts.iter().flat_map(|t| &t.parts).collect();
                    assert!(parts.len() < 256);
                    assert!(parts.iter().map(|part| part.text.len()).sum::<usize>() <= 8192);
                    assert!(parts.iter().all(|part| (8.0..=64.0).contains(&part.size)));
                    assert!(block.texts.iter().all(|text| !text.parts.is_empty()));
                }
            }
        }
        let mut ui = ui::Ui::new();
        let screen = ui.begin([480, 270], 1.0);
        game_client::views::shapes(&mut ui, screen, scripts.shapes(), &known.translation);
    }
    errors.is_empty()
}

const HELD_ITEM: &str = r##"state ( "charge" , 60 )
state ( "ready" , 0 )
function step ( now )
if pressed ( "light" ) and now >= get ( "ready" ) then
set ( "ready" , now + 2 )
set ( "charge" , get ( "charge" ) - 1.5 )
play_sound ( "click" , 5 )
play_sound ( "hum" )
act ( "raise" )
kick ( 2 , -1 , 0.15 )
tell ( "light" , get ( "charge" ) , nil , true , "on" , vector.one )
end
if held ( "zoom" ) then tilt ( -25 , 10 ) else tilt ( 0 , 0 ) act ( ) end
end
"##;

pub const ITEM: Target = Target {
    name: "item-script",
    readers: &[],
    shape: Shape::Text(&[
        "nil",
        "1e308",
        "1e39",
        "-1",
        "0/0",
        "\"\"",
        "\"charge\"",
        "\"light\"",
        "while true do",
        "for i = 1 , 1000 do",
        "end",
        "(",
        ")",
        "step",
        "state",
        "get",
        "set",
        "held",
        "pressed",
        "play_sound",
        "act",
        "kick",
        "tilt",
        "tell",
        "pcall",
        "{}",
        "string.rep(\"a\",65)",
    ]),
    seeds: || vec![HELD_ITEM.into()],
    max_len: 64 << 10,
    max_memory: 32 << 20,
    max_time: Duration::from_secs(10),
    run: run_in_a_hand,
};

/// The same script for each of these items.
pub fn item_scripts(items: &[&str], source: &str, actions: &[String]) -> ItemScripts {
    let mut registry = assemble(&[&script_luau::LuauModule]).unwrap();
    let files = items.iter().map(|item| {
        let file = file_name().replacen('a', item, 1);
        (file, source.to_string())
    });
    let (scripts, errors) = ItemScripts::new(
        files.collect(),
        registry.slot(),
        actions,
        Default::default(),
    );
    assert!(errors.is_empty(), "{errors:?}");
    scripts
}

fn run_in_a_hand(input: &[u8]) -> bool {
    let mut registry = assemble(&[&script_luau::LuauModule]).unwrap();
    let source = String::from_utf8_lossy(input).into();
    let files = vec![(file_name(), source)];
    let actions = ["light", "zoom"].map(String::from);
    let (mut scripts, errors) =
        ItemScripts::new(files, registry.slot(), &actions, Default::default());
    let Some(mut state) = scripts.start("a", u32::MAX, 0) else {
        assert_eq!(errors.len(), 1);
        return false;
    };
    for i in 0..8 {
        scripts.begin(Duration::from_secs(1) * i);
        let input = Input {
            tick: i.wrapping_sub(1),
            held: [0, 1, 3, u16::MAX][i as usize % 4],
            hands_free: i != 5,
        };
        let outcome = scripts.step("a", &mut state, input);
        assert_eq!(state.tick, input.tick);
        assert!(state.values.iter().all(|value| value.is_finite()));
        let is_turn = |turn: item_scripts::Turn| turn.up.abs() <= 90.0 && turn.left.abs() <= 90.0;
        assert!(is_turn(state.tilt) && outcome.kick.is_none_or(|kick| is_turn(kick.turn)));
        assert!((outcome.kick).is_none_or(|kick| (0.0..=2.0).contains(&kick.seconds)));
        if let Some(item_scripts::Act::Begin(name)) = &outcome.act {
            assert!(world::is_name(name, 32));
        }
        assert!(outcome.sounds.len() <= 4 && outcome.messages.len() <= 8);
        for sound in outcome.sounds {
            world::Sound::new(&sound.name, glam::Vec3::ZERO, sound.distance).unwrap();
        }
        for message in outcome.messages {
            assert!(world::is_name(&message.name, 32) && message.values.len() <= 8);
            let is_finite = |value: &Value| match value {
                Value::Number(number) => number.is_finite(),
                Value::Vector(vector) => vector.is_finite(),
                _ => true,
            };
            assert!(message.values.iter().all(is_finite));
            let is_short = |value: &Value| !matches!(value, Value::Text(text) if text.len() > 64);
            assert!(message.values.iter().all(is_short));
        }
    }
    true
}
