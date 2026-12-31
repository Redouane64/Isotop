// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The examples in `docs/view-functions.md`, one for each function. All of them
//! run here, and the list is written from here.

mod common;

use common::{LONG, logged, scripts, with_errors};
use glam::vec3;
use std::time::Duration;
use texts::{Translation, TranslationFile};
use view_scripts::{Action, Ammunition, Form, Known, Pressed, Shape};
use world::{ScreenPlace, ScreenText};

struct Example {
    function: &'static str,
    code: &'static str,
    /// Whether it did what it should after its first call.
    works: fn(&After) -> bool,
}

struct After {
    shapes: Vec<Shape>,
    sounds: Vec<String>,
    requests: Vec<String>,
    log: String,
}

impl After {
    /// What is written, in the order it was drawn in.
    fn texts(&self) -> Vec<&str> {
        let forms = self.shapes.iter().map(|shape| &shape.form);
        let texts = forms.filter_map(|form| match form {
            Form::Text { text, .. } => Some(text.as_str()),
            Form::Box { .. } => None,
        });
        texts.collect()
    }
}

const EXAMPLES: &[Example] = &[
    Example {
        function: "draw_box",
        code: r#"-- A bar that shows how full the magazine is.
function draw()
	local magazine = own_ammunition()
	if magazine then
		draw_box("bottom", 124, 14, 0, 0, vector.zero, 0.5)
		draw_box("bottom", 12 * magazine, 10, 0, -2, vector.create(217, 153, 51))
	end
end"#,
        works: |after| {
            let [back, bar] = &after.shapes[..] else {
                return false;
            };
            let size = |shape: &Shape| match shape.form {
                Form::Box { size } => size.to_array(),
                Form::Text { .. } => panic!("{shape:?}"),
            };
            back.color == [0, 0, 0, 128]
                && size(back) == [124.0, 14.0]
                && bar.color == [217, 153, 51, 255]
                && bar.offset.to_array() == [0.0, -2.0]
                && size(bar) == [84.0, 10.0]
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
                },
            };
            after.shapes == [wanted]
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
        function: "own_ammunition",
        code: r#"function draw()
	local magazine, spare, reloading = own_ammunition()
	if reloading then
		draw_text("bottom", "Reloading")
	elseif magazine then
		draw_text("bottom", `{magazine} shots, and {spare} more`)
	end
end"#,
        works: |after| after.texts() == ["7 shots, and 21 more"],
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
        function: "own_weapon",
        code: r#"function draw()
	draw_text("bottom", own_weapon() or "no weapon")
end"#,
        works: |after| after.texts() == ["pistol"],
    },
    Example {
        function: "play_sound",
        code: r#"local before

function draw()
	local magazine = own_ammunition()
	if magazine and magazine <= 7 and not before then
		play_sound("few-left")
		before = true
	end
end"#,
        works: |after| after.sounds == ["few-left"],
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
	local magazine, spare = own_ammunition()
	if magazine then
		draw_text("bottom", translate("{left} shots, {spare} spare", { magazine, spare }))
	end
end"#,
        works: |after| after.texts() == ["Reserve 21, Schuss 7"],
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
];

fn translation() -> Translation {
    let file = "name = 'Deutsch'\n[texts]\n\
        '{left} shots, {spare} spare' = 'Reserve {spare}, Schuss {left}'";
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
    let known = Known {
        place: vec3(1.0, 2.0, 3.5),
        speed: vec3(3.0, 4.0, 0.0),
        weapon: Some("pistol".into()),
        ammunition: Some(Ammunition {
            magazine: 7,
            spare: 21,
            is_reloading: false,
        }),
        texts: vec![(ScreenPlace::TopRight, ScreenText::new("3 : 2").unwrap())],
        actions: [("flare".into(), flare)].into(),
        settings: [("large-score".into(), settings::Value::Switch(true))].into(),
        translation: translation().into(),
    };
    let (mut shapes, mut sounds, mut requests) = (Vec::new(), Vec::new(), Vec::new());
    let log = logged(|| {
        let mut scripts = scripts(&[example.code]);
        scripts.run(known, Duration::from_millis(2100));
        shapes = scripts.shapes().cloned().collect();
        sounds = scripts.take_sounds();
        requests = scripts.take_requests();
    });
    After {
        shapes,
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
fn the_speed_of_the_test_level_is_shown() {
    let speed = include_str!("../../../examples/test-level/view-scripts/speed.luau");
    let mut scripts = scripts(&[speed]);
    let mut show = |second, speed| {
        let known = Known {
            speed,
            ..Default::default()
        };
        scripts.run(known, Duration::from_secs(second));
        let forms: Vec<_> = scripts.shapes().cloned().collect();
        let [_, Shape { form: bar, .. }, mark, Shape { form: text, .. }] = &forms[..] else {
            panic!("{forms:?}");
        };
        match (bar, text) {
            (Form::Box { size }, Form::Text { text, .. }) => {
                (size.x, mark.offset.x, text.as_str().to_string())
            }
            other => panic!("{other:?}"),
        }
    };
    // Falling does not count.
    assert_eq!(
        show(0, vec3(0.0, 6.0, -9.0)),
        (70.0, 70.0, "6.0 m/s".into())
    );
    assert_eq!(show(1, vec3(3.0, 0.0, 0.0)), (35.0, 70.0, "3.0 m/s".into()));
    assert_eq!(show(2, vec3(50.0, 0.0, 0.0)).0, 140.0);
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
    let ammunition = Some(Ammunition {
        magazine: 2,
        spare: 0,
        is_reloading: false,
    });
    let known = Known {
        ammunition,
        ..Default::default()
    };
    scripts.run(known, Duration::from_secs(1));
    assert_eq!(scripts.shapes().count(), 2);
}
