// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What view scripts can't do, and what happens to those that try.

mod common;

use common::{LONG, logged, scripts, with_errors};
use glam::vec2;
use std::sync::Arc;
use std::time::{Duration, Instant};
use texts::TranslationFile;
use view_scripts::{Action, Form, HeldItem, Known, Pressed, Screen, Times, ViewScripts};

const GOOD: &str = "function draw() draw_text('top', 'good') end";
const STEP: Duration = Duration::from_millis(17);

/// Runs so many steps.
fn run(scripts: &mut ViewScripts, steps: u32) {
    run_from(scripts, 0, steps);
}

fn run_from(scripts: &mut ViewScripts, first: u32, steps: u32) {
    for step in first..first + steps {
        scripts.run(Known::default(), STEP * step);
    }
}

fn texts(scripts: &ViewScripts) -> Vec<&str> {
    let texts = scripts.shapes().filter_map(|shape| match &shape.form {
        Form::Text { text, .. } => Some(text.as_str()),
        _ => None,
    });
    texts.collect()
}

#[test]
fn a_script_with_a_mistake_rests_and_the_others_go_on() {
    let bad = "local calls = 0
    function draw()
        calls += 1
        draw_text('top', 'bad ' .. calls)
        if time() > 0.02 and time() < 5 then
            draw_text('up', 'x')
        end
    end";
    let mut scripts = scripts(&[bad, GOOD]);
    let log = logged(|| {
        run(&mut scripts, 2);
        assert_eq!(texts(&scripts), ["bad 2", "good"]);
        // What it drew stays for the first rest, which is too short to see.
        run_from(&mut scripts, 2, 1);
        assert_eq!(texts(&scripts), ["bad 2", "good"]);
        run_from(&mut scripts, 3, 20);
        assert_eq!(texts(&scripts), ["good"]);
        run_from(&mut scripts, 23, 1000);
    });
    // Afterwards it goes on, and still knows what it counted.
    let calls: u32 = texts(&scripts)[0][4..].parse().unwrap();
    assert!((400..990).contains(&calls), "{calls}");
    // The first, second, fourth and eighth time.
    assert_eq!(log.matches("WARN").count(), 4, "{log}");
    assert!(
        log.contains("0.luau:6: `draw_text`: `place` must be"),
        "{log}"
    );
}

#[test]
fn a_script_over_its_limits_works_again_after_a_rest() {
    let limits = Times {
        call: Duration::from_millis(100),
        ..LONG
    };
    for (code, times) in [("while true do end", limits), ("('a'):rep(1e8)", LONG)] {
        let bad = format!(
            "function draw() if time() < 0.05 then local x = {code} end draw_text('top', 'back') end"
        );
        let bad = bad.replace("local x = while true do end", "while true do end");
        let (mut scripts, errors) = with_errors(&[&bad, GOOD], times);
        assert!(errors.is_empty(), "{errors:?}");
        let log = logged(|| {
            run(&mut scripts, 3);
            assert_eq!(texts(&scripts), ["good"]);
            run_from(&mut scripts, 3, 100);
        });
        assert_eq!(texts(&scripts), ["back", "good"], "{log}");
        assert!(log.contains("stopped, because it"), "{log}");
    }
}

#[test]
fn a_script_that_loads_forever_leaves_time_for_the_others() {
    let endless = "function draw() end while true do end";
    let (mut scripts, errors) = with_errors(&[endless, GOOD], LONG);
    assert_eq!(errors.len(), 1, "{errors:?}");
    run(&mut scripts, 1);
    assert_eq!(texts(&scripts), ["good"]);
}

#[test]
fn a_script_that_never_ends_hardly_delays_the_picture() {
    let endless = "function draw() while true do pcall(error) end end";
    let times = Times {
        call: Duration::from_millis(4),
        ..LONG
    };
    let (mut scripts, errors) = with_errors(&[endless, GOOD], times);
    assert!(errors.is_empty(), "{errors:?}");
    let log = logged(|| {
        let start = Instant::now();
        run(&mut scripts, 100);
        // A hundred calls would take longer than this, however fast the computer.
        assert!(start.elapsed() < Duration::from_millis(390));
    });
    assert_eq!(texts(&scripts), ["good"]);
    // The first, second and fourth time. By then its rests are longer than this test.
    let times = log.matches("it took too long").count();
    assert!((1..=3).contains(&times), "{log}");
}

#[test]
fn too_much_memory_stops_a_script() {
    let greedy = "local all = {} function draw() while true do table.insert(all, table.create(1000, 1)) end end";
    let mut scripts = scripts(&[greedy, GOOD]);
    let log = logged(|| run(&mut scripts, 2));
    assert_eq!(texts(&scripts), ["good"]);
    assert!(log.contains("too much memory"), "{log}");
}

#[test]
fn scripts_take_turns_when_there_is_no_time() {
    let count = "local n = 0 function draw() n += 1 draw_text('top', tostring(n)) end";
    // One call always begins, and uses all the time.
    let times = Times {
        step: Duration::from_nanos(1),
        ..LONG
    };
    let (mut scripts, _) = with_errors(&[count, count], times);
    run(&mut scripts, 5);
    // What was drawn stays while the other has its turn.
    assert_eq!(texts(&scripts), ["3", "2"]);
}

#[test]
fn faster_pictures_do_not_call_more_often() {
    let mut scripts =
        scripts(&["local n = 0 function draw() n += 1 draw_text('top', tostring(n)) end"]);
    for picture in 0..=240 {
        scripts.run(Known::default(), Duration::from_secs(1) * picture / 240);
    }
    let calls: u32 = texts(&scripts)[0].parse().unwrap();
    assert!((59..=61).contains(&calls), "{calls}");
}

#[test]
fn functions_of_the_server_do_not_exist() {
    let own = view_scripts::functions();
    let names = |json: serde_json::Value| -> Vec<String> {
        let list = json.as_array().unwrap().iter();
        list.map(|f| f["name"].as_str().unwrap().into()).collect()
    };
    let own = names(serde_json::to_value(own).unwrap());
    let mut only_there = names(serde_json::to_value(game_scripts::functions()).unwrap());
    only_there.retain(|name| !own.contains(name));
    assert!(only_there.len() > 30, "{only_there:?}");
    let checks = only_there.iter().map(|name| format!("{name} == nil"));
    let checks = checks.collect::<Vec<_>>().join(" and ");
    let source = format!("function draw() if {checks} then draw_text('top', 'none') end end");
    let mut scripts = scripts(&[&source]);
    run(&mut scripts, 1);
    assert_eq!(texts(&scripts), ["none"]);
}

#[test]
fn functions_for_the_view_do_not_exist_on_the_server() {
    let names = |json: serde_json::Value| -> Vec<String> {
        let list = json.as_array().unwrap().iter();
        list.map(|f| f["name"].as_str().unwrap().into()).collect()
    };
    let there = names(serde_json::to_value(game_scripts::functions()).unwrap());
    let mut only_here = names(serde_json::to_value(view_scripts::functions()).unwrap());
    only_here.retain(|name| !there.contains(name));
    assert!(only_here.contains(&"draw_text".into()), "{only_here:?}");
    assert!(only_here.len() >= 7, "{only_here:?}");

    // `move_to` shows that this would find one.
    for (name, is_there) in
        (only_here.iter().map(|name| (&**name, false))).chain([("move_to", true)])
    {
        let source = format!("entity_type('a', 'b') assert({name} == nil, 'it is there')");
        let file = game_scripts::File {
            name: "a.luau".into(),
            source,
            is_replaceable: false,
        };
        let mut registry = modules::assemble(&[&script_luau::LuauModule]).unwrap();
        let times = game_scripts::Times {
            step: LONG.step,
            call: LONG.call,
        };
        let languages = registry.take().unwrap();
        let errors = game_scripts::register(vec![file], languages, times, &mut Default::default());
        assert_eq!(!errors.is_empty(), is_there, "{name}: {errors:?}");
    }
}

#[test]
fn scripts_that_cannot_work_are_left_out() {
    let (mut scripts, errors) = with_errors(
        &[
            "draw_text('top', 'early') function draw() end",
            "local a = 1",
            "function draw(",
            "entity_type('a', 'b')",
            GOOD,
        ],
        LONG,
    );
    let expected = [
        "0.luau:1: `draw_text`: this only works in a function that the engine calls",
        "1.luau: it needs a function `draw`",
        "2.luau:1: ",
        "3.luau:1: attempt to call a nil value",
    ];
    assert_eq!(errors.len(), expected.len(), "{errors:?}");
    for (error, start) in errors.iter().zip(expected) {
        assert!(error.starts_with(start), "{error}");
    }
    run(&mut scripts, 1);
    assert_eq!(texts(&scripts), ["good"]);
}

#[test]
fn drawings_sounds_and_lines_have_limits() {
    let much = "function draw()
        for i = 1, 1000 do
            draw_box('middle', i, 1)
            play_sound('a')
            log('much')
        end
    end";
    let mut scripts = scripts(&[much, GOOD]);
    let log = logged(|| run(&mut scripts, 3));
    assert_eq!(scripts.shapes().count(), 128 + 1);
    assert_eq!(scripts.take_sounds().len(), 4);
    assert_eq!(scripts.take_sounds().len(), 0);
    assert_eq!(log.matches("a script says").count(), 100);
    assert_eq!(log.matches("scripts say too much").count(), 1);
}

#[test]
fn wrong_inputs_are_mistakes() {
    for (call, why) in [
        ("draw_text('top', 'a', 1e300)", "`right` must be from"),
        (
            "draw_text('top', 'a', 0, 0, 7)",
            "`size` must be from 8 to 64",
        ),
        ("draw_text('top', ('a'):rep(151))", "150 bytes"),
        (
            "draw_text('top', 'a', 0, 0, 20, vector.create(256, 0, 0))",
            "a color has",
        ),
        ("draw_box('top', -1, 1)", "`width` must be from 0"),
        (
            "draw_box('top', 1, 1, 0, 0, vector.zero, 2)",
            "`opacity` must be from 0 to 1",
        ),
        ("play_sound('../a')", "the name of a sound"),
        ("shown_text('left')", "`place` must be one of"),
        ("log(('a'):rep(1025))", "1024 bytes"),
        ("is_held('flair')", "\"flair\", only flare"),
        ("was_pressed('jump')", "\"jump\", only flare"),
        ("key_of('flair')", "\"flair\", only flare, jump"),
        ("setting('volumes')", "\"volumes\", only volume"),
        ("request('explode')", "a request is `open MENU`"),
        ("text_width('a', 65)", "`size` must be from 8 to 64"),
        ("text_width('a', 20, 'My Font')", "`font` needs"),
    ] {
        let mut scripts = scripts(&[&format!("function draw() {call} end")]);
        let log = logged(|| scripts.run(known(), Duration::ZERO));
        assert!(log.contains(why), "{call}: {log}");
    }
    // Nothing to write is no mistake.
    let mut scripts = scripts(&["function draw() draw_text('top', ' ') end"]);
    assert_eq!(logged(|| run(&mut scripts, 2)), "");
}

/// A game with two actions, one of them its own, and a setting.
fn known() -> Known {
    let flare = Action {
        key: None,
        own: Some(Pressed::default()),
    };
    let actions = [("flare", flare), ("jump", Action::default())];
    Known {
        actions: actions.map(|(name, action)| (name.into(), action)).into(),
        settings: [("volume".into(), settings::Value::Number(1.0))].into(),
        ..Known::default()
    }
}

#[test]
fn hands_can_be_empty_and_items_without_a_number() {
    let mut scripts = scripts(&["function draw()
        draw_text('top', `{own_item()} {own_state('charge')}`)
    end"]);
    let mut now = Duration::ZERO;
    let mut shown = |item: Option<(&str, &[(&str, f32)])>| {
        let item = item.map(|(name, values)| HeldItem {
            name: name.into(),
            values: (values
                .iter()
                .map(|(name, value)| (name.to_string(), *value)))
            .collect(),
        });
        let known = Known { item, ..known() };
        now += Duration::from_secs(1);
        let log = logged(|| scripts.run(known, now));
        assert_eq!(log, "");
        texts(&scripts).join(",")
    };
    assert_eq!(shown(None), "nil nil");
    assert_eq!(shown(Some(("key", &[]))), "key nil");
    assert_eq!(shown(Some(("lamp", &[("on", 1.0)]))), "lamp nil");
    let values = [("on", 1.0), ("charge", 0.5)];
    assert_eq!(shown(Some(("torch", &values))), "torch 0.5");
}

#[test]
fn an_action_without_a_key_has_no_name_for_it() {
    let mut scripts = scripts(&["function draw() draw_text('top', tostring(key_of('flare'))) end"]);
    scripts.run(known(), Duration::ZERO);
    assert_eq!(texts(&scripts), ["nil"]);
}

#[test]
fn scripts_can_only_ask_the_program_so_often() {
    let ask = "function draw() request('open map') end";
    let mut scripts = scripts(&[ask, ask]);
    let mut asked = Vec::new();
    // Two seconds.
    for step in 0..119 {
        scripts.run(Known::default(), Duration::from_secs(1) * step / 60);
        asked.extend(scripts.take_requests());
    }
    assert_eq!(asked, vec!["open map".parse().unwrap(); 8]);
}

#[test]
fn a_script_can_only_write_so_much_and_name_so_many_sounds() {
    let much = "local n = 0
    function draw()
        for i = 1, 100 do draw_text('top', ('a'):rep(100)) end
        for i = 1, 4 do
            n += 1
            play_sound('sound' .. n)
        end
        if n > 40 then play_sound('sound1') end
    end";
    let mut scripts = scripts(&[much, GOOD]);
    let mut names = Vec::new();
    for step in 0..20 {
        run_from(&mut scripts, step, 1);
        names.extend(scripts.take_sounds());
    }
    // Half of 8192 bytes for each, and "good" is not left out.
    assert_eq!(texts(&scripts).len(), 40 + 1);
    assert_eq!(names[31], "sound32");
    assert!(names.len() > 32 && names[32..].iter().all(|name| name == "sound1"));
}

/// Their product would be 100 GB, which no limit of the script counts.
#[test]
fn a_translated_text_does_not_grow_without_limit() {
    let bad = "function draw()
        local ok, why = pcall(translate, ('{a}'):rep(1e5), { ('x'):rep(1e6) })
        draw_text('top', ok and 'done' or why)
        draw_text('middle', translate('{a} {a}', { 'x' }))
        local names = table.create(20000)
        for i = 1, 20000 do names[i] = `{i}` end
        ok, why = pcall(translate, '{' .. table.concat(names, '}{') .. '}', {})
        draw_text('bottom', ok and 'done' or why)
    end";
    let mut scripts = scripts(&[bad]);
    run(&mut scripts, 1);
    let texts = texts(&scripts);
    assert!(texts[0].contains("at most 2000 bytes"), "{texts:?}");
    assert_eq!(texts[1], "x x");
    // Nobody even looks for so many names, which would take seconds.
    assert!(texts[2].contains("at most 2000 bytes"), "{texts:?}");
}

#[test]
fn a_block_needs_a_start_in_the_same_call() {
    let begin = "start_block('top', 100)";
    for (code, problem) in [
        ("add_text('a')", "call `start_block` first"),
        ("add_part('a')", "call `start_block` first"),
        ("add_box()", "call `start_block` first"),
        (
            "start_block('top', 100) add_part('a')",
            "call `add_text` first",
        ),
        ("start_block('top', 0)", "`width` must be from 1"),
        (
            "start_block('top', 100, 0, 0, 4, nil, 'center')",
            "`align` must be `start`, `middle` or `end`",
        ),
        (
            "draw_text('top', 'a', 0, 0, 20, nil, 'My Font')",
            "`font` needs",
        ),
        (
            "draw_box('top', 9, 9, 0, 0, nil, 1, -1)",
            "`corner` must be",
        ),
    ] {
        let first = format!("function draw() if time() > 0 then {code} else {begin} end end");
        let mut scripts = scripts(&[&first]);
        let log = logged(|| run(&mut scripts, 2));
        assert!(log.contains(problem), "{code}: {log}");
    }
}

#[test]
fn a_block_says_where_its_lines_lie() {
    let code = "function draw()
        start_block('top', 100)
        start_block('middle', 400, 0, 0, 12, nil, 'middle')
        add_text('The end', 40, nil, 'bold')
        start_block('top', 100, 0, 0, 4, 50, 'end')
    end";
    let mut scripts = scripts(&[code]);
    assert_eq!(logged(|| run(&mut scripts, 1)), "");
    let aligns = scripts.shapes().map(|shape| match &shape.form {
        Form::Block(block) => (shape.place.is_none(), block.align),
        other => panic!("{other:?}"),
    });
    use ui::Align;
    let expected = [
        (false, Align::Start),
        (true, Align::Center),
        (false, Align::End),
    ];
    assert!(aligns.eq(expected));
}

/// What is left out must not end up in the text of someone else.
#[test]
fn parts_of_a_text_without_room_have_none_either() {
    let code = "function draw()
        start_block('top', 100)
        add_text('first', 30, nil, nil, 0.5)
        add_part('small', 10)
        add_part('also small')
        add_text(('a'):rep(9000))
        add_part('lost')
        add_box()
        add_text('last')
        for i = 1, 300 do add_part('b') end
    end";
    let mut scripts = scripts(&[code]);
    let log = logged(|| run(&mut scripts, 1));
    assert_eq!(log, "");
    let shapes: Vec<_> = scripts.shapes().collect();
    let [Form::Block(block)] = shapes.iter().map(|s| &s.form).collect::<Vec<_>>()[..] else {
        panic!("{shapes:?}");
    };
    let parts = |i: usize| block.texts[i].parts.iter();
    assert!(
        parts(0)
            .map(|part| &*part.text)
            .eq(["first", "small", "also small"])
    );
    assert!(parts(0).map(|part| part.size).eq([30.0, 10.0, 10.0]));
    assert!(parts(0).all(|part| part.color[3] == 128));
    assert_eq!(
        (block.texts.len(), &*block.texts[1].parts[0].text),
        (2, "last")
    );
    assert!(block.texts[0].back.is_none());
    // With the block and the three others, as many as there can be.
    assert_eq!(parts(1).count(), 256 - 4);
}

/// The widths of the boxes that a script draws, which is how it tells numbers here.
fn widths(scripts: &ViewScripts) -> Vec<f32> {
    let widths = scripts.shapes().filter_map(|shape| match &shape.form {
        Form::Box { size, .. } => Some(size.x),
        _ => None,
    });
    widths.collect()
}

#[test]
fn a_script_learns_the_size_of_the_window_as_it_is_now() {
    let code = "function draw()
        local width, height = screen_size()
        draw_box('top', width, 1)
        draw_box('top', height, 1)
    end";
    let mut scripts = scripts(&[code]);
    scripts.run(Known::default(), Duration::ZERO);
    assert_eq!(widths(&scripts), [480.0, 270.0]);
    for (step, size) in [(1, vec2(1280.0, 720.0)), (2, vec2(640.5, 300.0))] {
        let screen = Screen {
            size,
            ..Screen::default()
        };
        let known = Known {
            screen,
            ..Known::default()
        };
        scripts.run(known, STEP * step);
        assert_eq!(widths(&scripts), [size.x, size.y]);
    }
    // Nonsense from a platform is no reason to fail.
    let screen = Screen {
        size: vec2(f32::NAN, f32::INFINITY),
        ..Screen::default()
    };
    let known = Known {
        screen,
        ..Known::default()
    };
    let log = logged(|| scripts.run(known, STEP * 3));
    assert_eq!(log, "");
    assert_eq!(widths(&scripts), [0.0, 0.0]);
}

#[test]
fn a_script_learns_how_wide_a_text_is_drawn() {
    // What a stranger writes: far too long, with lines, and with what turns texts around.
    let code = "local long = ('é'):rep(5000)
    function draw()
        for _, width in {
            text_width('Hello'),
            text_width('Hello', 20, 'bold'),
            text_width('Hello', 40),
            text_width('Hello', 20, 'title'),
            text_width('Hello', 20, 'missing'),
            text_width('  '),
            text_width(''),
            text_width('Hello\\nHello'),
            text_width('Hello Hello'),
            text_width(long),
            text_width(('é'):rep(512)),
            text_width('\\u{202e}Hello'),
            text_width('Good day'),
        } do
            draw_box('top', width, 1)
        end
    end";
    let mut scripts = scripts(&[code]);
    let log = logged(|| scripts.run(Known::default(), Duration::ZERO));
    assert_eq!(log, "");
    let plain = widths(&scripts);
    let [hello, bold, large, title, missing, blank, empty] = plain[..7] else {
        panic!("{plain:?}");
    };
    // As an interface with the engine's fonts draws it.
    let mut ui = ui::Ui::new();
    ui.begin([480, 270], 1.0);
    let style = ui::TextStyle {
        size: 20.0,
        ..Default::default()
    };
    assert_eq!(hello, ui.measure("Hello", &style, f32::INFINITY).x);
    assert!(bold > hello && large > 1.8 * hello);
    assert_eq!((title, missing), (hello, hello));
    assert_eq!((blank, empty), (0.0, 0.0));
    let [lines, spaced, long, cut, turned, day] = plain[7..] else {
        panic!("{plain:?}");
    };
    // A text is one line, whatever is in it, and only its beginning counts.
    assert_eq!(lines, spaced);
    assert_eq!(long, cut);
    assert_eq!(turned, hello);

    // With a font of the game, a larger scale and another language.
    let bold = include_bytes!("../../ui/fonts/NotoSansBold.ttf");
    let font = Arc::new(ui::import(bold).unwrap());
    let fonts = Arc::new(vec![("title".to_string(), font)]);
    ui.set_fonts(fonts.iter().cloned());
    ui.begin([1920, 1080], 1.5);
    let file = "name = 'Deutsch'\n[texts]\n'Good day' = 'Guten Tag, wie geht es?'";
    let translation = TranslationFile::read(file.as_bytes()).unwrap().translation;
    let known = Known {
        screen: Screen {
            size: vec2(1280.0, 720.0),
            scale: 1.5,
            fonts,
        },
        translation: Arc::new(translation),
        ..Known::default()
    };
    scripts.run(known, STEP);
    let other = widths(&scripts);
    let style = ui::TextStyle {
        size: 20.0,
        face: ui.face("title").unwrap(),
        ..Default::default()
    };
    assert_eq!(other[3], ui.measure("Hello", &style, f32::INFINITY).x);
    assert!(other[3] > other[0] && other[4] == other[0]);
    assert!(other[12] > 1.5 * day, "{other:?}");
}
