// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The examples in `docs/view-functions.md`, one for each function. All of them
//! run here, and the list is written from here.

mod common;
mod people;

use common::{LONG, logged, scripts, with_errors};
use glam::vec3;
use people::{heard, player};
use std::sync::Arc;
use std::time::Duration;
use texts::{Translation, TranslationFile};
use view_scripts::{Action, Back, Form, HeldItem, Known, Pressed, Shape, TextBlock};
use world::{ListedPlayer, ScreenPlace, ScreenText};

struct Example {
    function: &'static str,
    code: &'static str,
    /// Whether it did what it should after its first call.
    works: fn(&After) -> bool,
}

struct After {
    shapes: Vec<Shape>,
    sprites: Vec<view_scripts::WorldSprite>,
    sounds: Vec<String>,
    requests: Vec<String>,
    log: String,
}

impl After {
    /// The only thing that was drawn.
    fn block(&self) -> &TextBlock {
        match &self.shapes[..] {
            [
                Shape {
                    form: Form::Block(block),
                    ..
                },
            ] => block,
            other => panic!("{other:?}"),
        }
    }

    /// What is written, in the order it was drawn in.
    fn texts(&self) -> Vec<&str> {
        let forms = self.shapes.iter().map(|shape| &shape.form);
        let texts = forms.filter_map(|form| match form {
            Form::Text { text, .. } => Some(text.as_str()),
            Form::Box { .. } | Form::Block(_) => None,
        });
        texts.collect()
    }
}

const EXAMPLES: &[Example] = &[
    Example {
        function: "add_box",
        code: r#"function draw()
	start_block("top right", 200)
	-- Behind everything.
	add_box(vector.zero, 0.6, 8, 10)
	add_text("Goals", 16, nil, "bold")
	add_text("Find the key", 14)
	-- Only behind the last one.
	add_box(vector.create(217, 153, 51), 1, 4)
end"#,
        works: |after| {
            let block = after.block();
            let back = |back: &Option<Back>| back.as_ref().map(|back| (back.color, back.padding));
            back(&block.back) == Some(([0, 0, 0, 153], 10.0))
                && back(&block.texts[0].back).is_none()
                && back(&block.texts[1].back) == Some(([217, 153, 51, 255], 6.0))
        },
    },
    Example {
        function: "add_part",
        code: r#"function draw()
	local text, from, name = heard_text(1)
	if text and from then
		start_block("bottom left", 300)
		add_text(name, 14, vector.create(255, 220, 0), "bold")
		add_part(" ")
		add_part(text)
	end
end"#,
        works: |after| {
            let parts = &after.block().texts[0].parts;
            let fonts = parts.iter().map(|part| part.font.as_deref());
            fonts.eq([Some("bold"), None, None])
                && parts.iter().all(|part| part.size == 14.0)
                && parts[0].text == "Ben"
                && parts[2].text.len() == 199
        },
    },
    Example {
        function: "add_text",
        code: r#"-- Each of the last texts fades out after 5 seconds.
function draw()
	start_block("bottom", 400)
	for place = 5, 1, -1 do
		local text, _, _, _, seconds = heard_text(place)
		if text then
			add_text(text, 16, nil, nil, math.clamp(6 - seconds, 0, 1))
		end
	end
end"#,
        works: |after| after.block().texts.len() == 1,
    },
    Example {
        function: "screen_size",
        code: r#"-- A bar below the crosshair, which lies lower in a high window.
function draw()
	local width, height = screen_size()
	draw_box("middle", width / 4, 4, 0, height / 8)
end"#,
        works: |after| match &after.shapes[..] {
            [shape] => {
                let size = glam::vec2(120.0, 4.0);
                shape.offset.y == 33.75
                    && matches!(shape.form, Form::Box { size: own, .. } if own == size)
            }
            _ => false,
        },
    },
    Example {
        function: "text_width",
        code: r#"-- The name of what the player holds, in a box that is just as wide.
function draw()
	local item = own_item()
	if item then
		local width = text_width(item, 16, "bold")
		draw_box("bottom right", width + 20, 28, 0, 0, vector.zero, 0.6, 6)
		draw_text("bottom right", item, -10, -4, 16, nil, "bold")
	end
end"#,
        works: |after| match &after.shapes[..] {
            [box_, _] => {
                matches!(box_.form, Form::Box { size, .. } if size.x > 50.0 && size.x < 80.0)
            }
            _ => false,
        },
    },
    Example {
        function: "start_block",
        code: r#"function draw()
	-- 260 units wide, and at most 120 high.
	start_block("top left", 260, 0, 40, 6, 120)
	add_text("The bridge is out. Find another way over the river before it gets dark.", 16)
	add_text("The ranger has a boat.", 16)
end"#,
        works: |after| {
            let block = after.block();
            (block.width, block.max_height, block.gap) == (260.0, Some(120.0), 6.0)
                && block.align == ui::Align::Start
                && after.shapes[0].offset.to_array() == [0.0, 40.0]
                && block.texts.len() == 2
        },
    },
    Example {
        function: "draw_box",
        code: r#"-- A bar that shows how full the battery of a torch is.
function draw()
	local charge = own_state("charge")
	if charge then
		draw_box("bottom", 124, 14, 0, 0, vector.zero, 0.5)
		draw_box("bottom", 2 * charge, 10, 0, -2, vector.create(217, 153, 51))
	end
end"#,
        works: |after| {
            let [back, bar] = &after.shapes[..] else {
                return false;
            };
            let size = |shape: &Shape| match shape.form {
                Form::Box { size, .. } => size.to_array(),
                _ => panic!("{shape:?}"),
            };
            back.color == [0, 0, 0, 128]
                && size(back) == [124.0, 14.0]
                && bar.color == [217, 153, 51, 255]
                && bar.offset.to_array() == [0.0, -2.0]
                && size(bar) == [85.0, 10.0]
                && bar.place == Some(ScreenPlace::Bottom)
        },
    },
    Example {
        function: "draw_text",
        code: r#"function draw()
	-- Below the crosshair, small and yellow.
	draw_text("middle", "Find the key", 0, 60, 16, vector.create(255, 220, 0))
end"#,
        works: |after| {
            let wanted = Shape {
                place: None,
                offset: (0.0, 60.0).into(),
                color: [255, 220, 0, 255],
                form: Form::Text {
                    text: ScreenText::new("Find the key").unwrap(),
                    size: 16.0,
                    font: None,
                },
            };
            after.shapes == [wanted]
        },
    },
    Example {
        function: "draw_sprite",
        code: r#"function draw()
	-- A soft additive glow hovering above the player.
	draw_sprite("glow", own_place() + vector.create(0, 0, 2), 0.8, nil, vector.create(255, 220, 160), 0.9, 1.5, "add")
end"#,
        works: |after| {
            let [sprite] = &after.sprites[..] else {
                return false;
            };
            sprite.picture == "glow"
                && sprite.size == [0.8, 0.8]
                && sprite.blend == view_scripts::SpriteBlend::Add
                && (sprite.brightness - 1.5).abs() < 1e-5
        },
    },
    Example {
        function: "is_held",
        code: r#"-- Fills a bar as long as the player holds the key.
local since

function draw()
	since = is_held("flare") and (since or time()) or nil
	if since then
		draw_box("bottom", 20 + 40 * (time() - since), 8)
	end
end"#,
        works: |after| after.shapes.len() == 1,
    },
    Example {
        function: "key_of",
        code: r#"function draw()
	local key = key_of("flare")
	if key then
		draw_text("bottom", `Throw a flare: {key}`)
	end
end"#,
        works: |after| after.texts() == ["Throw a flare: G"],
    },
    Example {
        function: "log",
        code: r#"local calls = 0

function draw()
	calls += 1
	if calls == 1 then
		log("the first call")
	end
end"#,
        works: |after| after.log.contains("line=6 text=\"the first call\""),
    },
    Example {
        function: "open_menu",
        code: r#"function draw()
	if not open_menu() then
		draw_text("bottom", "Press T to write")
	end
	if open_menu() == "map" then
		draw_text("bottom", "You are here")
	end
end"#,
        works: |after| after.texts() == ["You are here"],
    },
    Example {
        function: "own_item",
        code: r#"function draw()
	draw_text("bottom", own_item() or "empty hands")
end"#,
        works: |after| after.texts() == ["torch"],
    },
    Example {
        function: "own_place",
        code: r#"function draw()
	draw_text("top left", `{own_place().z // 1} metres up`)
end"#,
        works: |after| after.texts() == ["3 metres up"],
    },
    Example {
        function: "own_speed",
        code: r#"function draw()
	draw_text("bottom left", `{vector.magnitude(own_speed()) // 1} m/s`)
end"#,
        works: |after| after.texts() == ["5 m/s"],
    },
    Example {
        function: "own_state",
        code: r#"-- How long the battery of a torch lasts. Its script begins with `state("charge", 60)`.
function draw()
	local charge = own_state("charge")
	if charge then
		draw_text("bottom", `{charge // 1} seconds of light`)
	end
end"#,
        works: |after| after.texts() == ["42 seconds of light"],
    },
    Example {
        function: "play_sound",
        code: r#"local before

function draw()
	local on = own_state("on") == 1
	if on and not before then
		play_sound("hum")
	end
	before = on
end"#,
        works: |after| after.sounds == ["hum"],
    },
    Example {
        function: "request",
        code: r#"-- Opens the menu `score` as long as a round is over.
local is_open = false

function draw()
	local is_over = shown_text("top right") == "3 : 2"
	if is_over ~= is_open then
		request(if is_over then "open score" else "close")
		is_open = is_over
	end
end"#,
        works: |after| after.requests == ["open score"],
    },
    Example {
        function: "setting",
        code: r#"-- Larger letters for those who want them.
function draw()
	local size = if setting("large-score") then 40 else 20
	draw_text("top", "3 : 2", 0, 0, size)
end"#,
        works: |after| matches!(after.shapes[0].form, Form::Text { size: 40.0, .. }),
    },
    Example {
        function: "shared_value",
        code: r#"-- Shows how full the entity `generator` is, whose type calls `share("charge")`.
function draw()
	local charge = shared_value("generator", "charge")
	if charge then
		draw_box("top right", 2 * charge, 10, 0, 40)
	end
end"#,
        works: |after| {
            let size = (150.0, 10.0).into();
            after.shapes[0].form == Form::Box { size, corner: 0.0 }
        },
    },
    Example {
        function: "shown_text",
        code: r#"-- Shows the score of the server again, large.
function draw()
	local score = shown_text("top right")
	if score then
		draw_text("top", score, 0, 40, 48)
	end
end"#,
        works: |after| after.texts() == ["3 : 2"],
    },
    Example {
        function: "time",
        code: r#"-- Blinks once a second.
function draw()
	if time() % 1 < 0.5 then
		draw_text("top", "Hurry")
	end
end"#,
        works: |after| after.texts() == ["Hurry"],
    },
    Example {
        function: "translate",
        code: r#"-- The parts can have another order in the language of the player.
function draw()
	local charge = own_state("charge")
	if charge then
		draw_text("bottom", translate("{item}: {seconds} seconds left", { own_item(), charge // 1 }))
	end
end"#,
        works: |after| after.texts() == ["Noch 42 Sekunden: torch"],
    },
    Example {
        function: "was_pressed",
        code: r#"-- Says so for two seconds.
local until_then = 0

function draw()
	if was_pressed("flare") then
		until_then = time() + 2
	end
	if time() < until_then then
		draw_text("middle", "Look up", 0, 60)
	end
end"#,
        works: |after| after.texts() == ["Look up"],
    },
    Example {
        function: "heard_text",
        code: r#"-- The newest text, for 5 seconds.
function draw()
	local text, from, name, channel, seconds = heard_text(1)
	if text and seconds < 5 then
		-- At most 150 bytes, and no half letters.
		if #text > 150 then
			text = text:sub(1, utf8.offset(text, 0, 151) - 1)
		end
		draw_text("bottom left", text, 0, -40, 16)
		if name then
			draw_text("bottom left", name, 0, -60, 16, vector.create(255, 220, 0))
		end
	end
end"#,
        works: |after| {
            // The cut is before the letter that is half inside.
            after.texts() == [&format!("a{}", "é".repeat(74)), "Ben"]
        },
    },
    Example {
        function: "is_muted",
        code: r#"-- Names everyone whom this player doesn't want to hear.
function draw()
	local down = 0
	for _, number in players() do
		if is_muted(number) then
			draw_text("top left", player_name(number), 0, down, 14)
			down += 18
		end
	end
end"#,
        works: |after| after.texts() == ["Ben"],
    },
    Example {
        function: "own_number",
        code: r#"function draw()
	local own = own_number()
	if own then
		draw_text("bottom left", player_name(own))
	end
end"#,
        works: |after| after.texts() == ["Anna"],
    },
    Example {
        function: "player_column",
        code: r#"-- Who has the most points, if `set_column(player, "points", 3)` was called on the server.
function draw()
	local best, most = nil, 0
	for _, number in players() do
		local points = player_column(number, "points") or 0
		if points > most then
			best, most = number, points
		end
	end
	if best then
		draw_text("top", player_name(best))
	end
end"#,
        works: |after| after.texts() == ["Ben"],
    },
    Example {
        function: "player_delay",
        code: r#"function draw()
	local own = own_number()
	local delay = own and player_delay(own)
	if delay and delay > 0.2 then
		draw_text("top right", `Slow connection: {math.round(delay * 1000)} ms`)
	end
end"#,
        works: |after| after.texts() == ["Slow connection: 250 ms"],
    },
    Example {
        function: "player_name",
        code: r#"function draw()
	for i, number in players() do
		draw_text("top left", player_name(number), 0, 18 * i, 14)
	end
end"#,
        works: |after| after.texts() == ["Anna", "Ben"],
    },
    Example {
        function: "players",
        code: r#"function draw()
	draw_text("top right", `{#players()} players`)
end"#,
        works: |after| after.texts() == ["2 players"],
    },
];

fn translation() -> Translation {
    let file = "name = 'Deutsch'\n[texts]\n\
        '{item}: {seconds} seconds left' = 'Noch {seconds} Sekunden: {item}'";
    TranslationFile::read(file.as_bytes()).unwrap().translation
}

fn run(example: &Example) -> After {
    let flare = Action {
        key: controls::Key::new("G"),
        own: Some(Pressed {
            is_held: true,
            was_pressed: true,
        }),
    };
    let shared = [("charge".into(), 75.0.into())];
    let known = Known {
        place: vec3(1.0, 2.0, 3.5),
        speed: vec3(3.0, 4.0, 0.0),
        menu: Some("map".into()),
        item: Some(HeldItem {
            name: "torch".into(),
            values: vec![("on".into(), 1.0), ("charge".into(), 42.5)],
        }),
        texts: vec![(ScreenPlace::TopRight, ScreenText::new("3 : 2").unwrap())],
        shared: Arc::new([("generator".into(), shared.into())].into()),
        actions: [("flare".into(), flare)].into(),
        settings: [("large-score".into(), settings::Value::Switch(true))].into(),
        translation: translation().into(),
        screen: view_scripts::Screen::default(),
        players: Arc::new(vec![
            ListedPlayer {
                is_you: true,
                ..player(3, "Anna")
            },
            ListedPlayer {
                is_muted: true,
                columns: [("points".into(), 3.0.into())].into(),
                ..player(5, "Ben")
            },
        ]),
        heard: Arc::new(vec![heard(
            Some((5, "Ben")),
            &format!("a{}", "é".repeat(99)),
            1000,
        )]),
    };
    let (mut shapes, mut sprites, mut sounds, mut requests) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let log = logged(|| {
        let mut scripts = scripts(&[example.code]);
        scripts.run(known, Duration::from_millis(2100));
        shapes = scripts.shapes().cloned().collect();
        sprites = scripts.sprites().cloned().collect();
        sounds = scripts.take_sounds();
        requests = scripts.take_requests();
    });
    After {
        shapes,
        sprites,
        sounds,
        requests: requests.iter().map(ToString::to_string).collect(),
        log,
    }
}

#[test]
fn every_example_works() {
    for example in EXAMPLES {
        let after = run(example);
        let function = example.function;
        assert!(!after.log.contains("WARN"), "{function}: {}", after.log);
        assert!((example.works)(&after), "{function}: {:?}", after.shapes);
        let calls = format!("{function}(");
        assert!(example.code.contains(&calls), "{function} is not in it");
    }
}

#[test]
fn the_list_of_functions_is_up_to_date() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/view-functions.md");
    let start = "# Functions for view scripts\n\n\
        What a script in the game of each player can call. [View scripts](view-scripts.md) shows \
        how to use them. This list is made from the code: \
        `UPDATE_DOCS=1 cargo test -p view_scripts` writes it.\n\n\
        The examples are in Luau.\n\n";
    let example = |function: &str| {
        let mut examples = EXAMPLES.iter();
        let found = examples.find(|example| example.function == function);
        let code = found.unwrap_or_else(|| panic!("`{function}` needs an example"));
        format!("```luau\n{}\n```\n\n", code.code)
    };
    let list = view_scripts::functions().to_markdown(example);
    let list = start.to_string() + list.trim_end() + "\n";
    if std::env::var_os("UPDATE_DOCS").is_some() {
        std::fs::write(path, &list).unwrap();
    }
    let written = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    assert!(
        written == list,
        "run UPDATE_DOCS=1 cargo test -p view_scripts"
    );
}

#[test]
fn the_example_in_the_guide_works() {
    let guide = include_str!("../../../docs/view-scripts.md").replace("\r\n", "\n");
    let code = guide.split("```luau\n").nth(1).unwrap();
    let code = code.split("```").next().unwrap();
    let (mut scripts, errors) = with_errors(&[code], LONG);
    assert!(errors.is_empty(), "{errors:?}");
    scripts.run(Known::default(), Duration::ZERO);
    assert_eq!(scripts.shapes().count(), 0);
    for (second, charge, red) in [(1, 42.0, 217), (2, 9.5, 200)] {
        let item = Some(HeldItem {
            name: "torch".into(),
            values: vec![("charge".into(), charge)],
        });
        let known = Known {
            item,
            ..Default::default()
        };
        scripts.run(known, Duration::from_secs(second));
        let shapes: Vec<_> = scripts.shapes().collect();
        assert_eq!(shapes.len(), 2);
        assert_eq!(shapes[1].color[0], red);
        let size = (2.0 * charge, 10.0).into();
        assert_eq!(shapes[1].form, Form::Box { size, corner: 0.0 });
    }
}
