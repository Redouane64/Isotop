// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What `statements` says is what the parser does, and any value of a line can be read
//! and changed.

use map_text::*;
use world::{Allows, Value};

/// The shortest line of each statement, and `toward`, which a `cone` needs.
const LINES: [&str; 21] = [
    "ambient 1 2 3",
    "light at 0 0 3 radius 5 toward 1 0 0",
    "sky",
    "sun direction 0 0 -1",
    "spawn at 0 0 0",
    "box min 0 0 0 max 1 1 1 texture a",
    "wedge min 0 0 0 max 1 1 1 texture a rises -y",
    "cylinder min 0 0 0 max 1 1 1 texture a",
    "arch min 0 0 0 max 1 1 1 texture a from 0 to 90 thickness 0.1",
    "sphere min 0 0 0 max 1 1 1 texture a",
    "hull at 0 0 0 at 1 0 0 at 0 1 0 at 0 0 1 texture a",
    "model barrel at 0 0 0",
    "sprite glow at 0 0 0",
    "mark sign at 0 0 0 facing 0 0 1",
    "ladder min 0 0 0 max 1 1 1 facing 0",
    "water min 0 0 0 max 1 1 1 texture a",
    "force min 0 0 0 max 1 1 1",
    "path a at 0 0 0 at 9 0 0 at 9 9 0",
    "sweep rails min -1 0 max 1 1 texture a",
    "repeat rails every 2 min -1 -1 -1 max 1 1 1 texture a",
    "repeat-model rails every 2 model barrel",
];

fn parse(line: &str) -> Result<String, String> {
    let file = format!(
        "isotope-map 1\nspawn at 0 0 0\nentity door name hall\n{line}\n\
         path rails at 0 0 0 at 9 0 0 at 9 9 0"
    );
    let map = map_text::parse(file.as_bytes()).map_err(|error| error.message)?;
    Ok(format!("{map:?}"))
}

fn with(line: &str, name: &str, value: Option<&str>) -> String {
    with_value(line, name, value).unwrap_or_else(|error| panic!("{line}, {name}: {error}"))
}

/// Each statement with its line, and each of its values.
fn all() -> impl Iterator<Item = (&'static str, &'static Statement, &'static Setting)> {
    assert_eq!(LINES.len(), statements().len());
    let pairs = LINES.into_iter().zip(statements());
    pairs.flat_map(|(line, statement)| {
        assert_eq!(kind(line), Some(statement.name));
        statement
            .values
            .iter()
            .map(move |value| (line, statement, value))
    })
}

/// The line with a value written in it that our own functions didn't check.
fn raw(line: &str, setting: &Setting, value: &str) -> String {
    let name = &setting.property.name;
    match name == "ambient" {
        true => format!("ambient {value}"),
        // The last one counts.
        false => format!(
            "{} {name} {value}",
            with_value(line, name, None).unwrap_or(line.into())
        ),
    }
}

#[test]
fn everything_is_described() {
    for (
        _,
        statement,
        Setting {
            property,
            is_whole,
            words,
            ..
        },
    ) in all()
    {
        let name = format!("{} {}", statement.name, property.name);
        let Allows {
            choices,
            min,
            max,
            step,
            ..
        } = &property.allows;
        assert!(
            !statement.description.is_empty() && property.description.ends_with('.'),
            "{name}"
        );
        assert!(
            choices
                .iter()
                .all(|choice| choice.description.ends_with('.')),
            "{name}"
        );
        let is_number = matches!(property.default, Value::Number(_) | Value::Vector(_));
        assert_eq!(
            is_number,
            min.is_some() && max.is_some() && step.is_some(),
            "{name}"
        );
        assert!(!is_whole || *step == Some(1.0), "{name}");
        let expected = match property.default {
            Value::Bool(_) => 0,
            Value::Vector(_) => 3,
            _ if property.name == "shift" => 2,
            _ if statement.name == "sweep" && ["min", "max"].contains(&property.name.as_str()) => 2,
            _ => 1,
        };
        assert_eq!(*words, expected, "{name}");
        // Editors read the default as they read other values.
        property.value(&property.default.written()).unwrap();
        let same = statement
            .values
            .iter()
            .filter(|other| other.property.name == property.name);
        assert_eq!(same.count(), 1, "{name}");
    }
}

#[test]
fn the_defaults_are_those_of_the_parser() {
    for (line, statement, setting) in all() {
        let name = setting.property.name.as_str();
        let default = setting.property.default.written();
        if setting.is_required {
            assert!(with_value(line, name, None).is_err(), "{line}, {name}");
            // Something to begin with that works.
            let start = match default.as_str() {
                "" if statement.follows_path() && name == statement.name => "rails",
                "" => "a",
                default => default,
            };
            let line = with(line, name, Some(start));
            parse(&line).unwrap_or_else(|error| panic!("{line}: {error}"));
            continue;
        }
        let new = with(line, name, Some(&default));
        let new = parse(&new).unwrap_or_else(|error| panic!("{new}: {error}"));
        if setting.automatic.is_none() || default == "false" {
            assert_eq!(new, parse(line).unwrap(), "{} {name}", statement.name);
        }
    }
}

#[test]
fn what_is_required_is_what_the_parser_needs() {
    for (line, statement, setting) in all().filter(|(_, _, setting)| setting.words > 0) {
        let name = setting.property.name.as_str();
        // The name of the color of `ambient`, of the file of `model` and of the name of a
        // path is the statement itself.
        let Some(value) = read_value(line, name).filter(|_| statement.name != name) else {
            assert!(!setting.is_required || statement.name == name);
            continue;
        };
        let without = line.replace(&format!(" {name} {value}"), "");
        let is_needed = setting.is_required || name == "rises";
        assert_eq!(parse(&without).is_err(), is_needed, "{without}");
    }
}

#[test]
fn the_parser_takes_every_choice_and_nothing_else() {
    for (line, _, setting) in all() {
        let property = &setting.property;
        let allows = &property.allows;
        for choice in &allows.choices {
            let new = with(line, &property.name, Some(&choice.name));
            assert_eq!(
                read_value(&new, &property.name).as_ref(),
                Some(&choice.name)
            );
            parse(&new).unwrap_or_else(|error| panic!("{new}: {error}"));
        }
        // Rounded as the parser rounds, so that its message has the same numbers.
        let (Some(min), Some(max)) = (allows.min, allows.max) else {
            if !allows.choices.is_empty() {
                assert!(parse(&raw(line, setting, "sideways")).is_err());
                assert!(with_value(line, &property.name, Some("sideways")).is_err());
            }
            continue;
        };
        let step = if setting.is_whole { 1.0 } else { 0.001 };
        for (number, is_allowed) in [
            (min, true),
            (max, true),
            (min - step, false),
            (max + step, false),
        ] {
            let rest = property.default.written();
            let rest = rest.split(' ').skip(1);
            let first = number.to_string();
            let value: Vec<&str> = [first.as_str()].into_iter().chain(rest).collect();
            let value = value.join(" ");
            let raw = raw(line, setting, &value);
            // Such as a `min` above the `max`.
            let is_range = |error: String| {
                let is_whole = error.contains("must be a whole number");
                is_whole
                    || ["must be from", "must be at most"]
                        .iter()
                        .any(|s| error.contains(s))
            };
            assert_eq!(!parse(&raw).is_err_and(is_range), is_allowed, "{raw}");
            let ours = with_value(line, &property.name, Some(&value));
            assert_eq!(ours.is_ok(), is_allowed, "{raw}");
        }
        if !setting.is_whole {
            continue;
        }
        assert!(parse(&raw(line, setting, "3.5")).is_err());
        assert!(with_value(line, &property.name, Some("3.5")).is_err());
    }
}

/// The parser asks the description for every name before it reads a value, so one that
/// isn't described can't be read. This checks that it does, with all other names.
#[test]
fn the_parser_knows_only_what_is_described() {
    let values = |statement: &Statement| -> Vec<String> {
        let values = statement
            .values
            .iter()
            .map(|value| value.property.name.clone());
        values
            .chain(statement.repeats.iter().map(|repeat| repeat.name.into()))
            .collect()
    };
    let mut names: Vec<_> = statements().iter().flat_map(values).collect();
    names.push("unheard-of".into());
    for (line, statement) in LINES.into_iter().zip(statements()) {
        if statement.name == "ambient" {
            continue;
        }
        let known = values(statement);
        for name in names.iter().filter(|name| !known.contains(name)) {
            let error = parse(&format!("{line} {name} 1 1 1")).unwrap_err();
            assert!(
                error.contains(&format!("has no {name:?}")),
                "{line}: {error}"
            );
            assert!(with_value(line, name, Some("1")).is_err());
            assert_eq!(read_value(line, name), None);
        }
    }
    assert!(statement("entity").is_none() && statement("").is_none());
}

#[test]
fn repeats_have_as_many_words_as_the_parser_reads() {
    for (line, statement) in LINES.into_iter().zip(statements()) {
        for Repeat { name, words, .. } in statement.repeats {
            let value = match *name {
                "at" => "0.1 0.1 0.1",
                "radius" => "1",
                "on" => "-z b",
                "tile-on" => "-z 3",
                _ => "-z 0.5 0",
            };
            assert_eq!(value.split(' ').count(), *words);
            // The value after it is still there.
            let (after, expected) = match statement.name {
                "path" => ("closed", "true"),
                _ => ("tile 3", "3"),
            };
            let line = format!("{line} {name} {value} {after}");
            parse(&line).unwrap_or_else(|error| panic!("{line}: {error}"));
            assert_eq!(
                read_value(&line, after.split(' ').next().unwrap()).unwrap(),
                expected
            );
            assert!(with_value(&line, name, None).is_err());
        }
    }
}

#[test]
fn only_the_value_changes() {
    const BOX: &str = "\tbox min 0 0  0 max 1 1 1 texture a  entity \"big #1\"  turn 5 # turn 3";
    for (line, name, value, expected) in [
        (
            BOX,
            "min",
            Some("-1 0 0.5"),
            "\tbox min -1 0  0.5 max 1 1 1 texture a  entity \"big #1\"  turn 5 # turn 3",
        ),
        (
            BOX,
            "turn",
            None,
            "\tbox min 0 0  0 max 1 1 1 texture a  entity \"big #1\" # turn 3",
        ),
        (
            BOX,
            "entity",
            Some("hall"),
            "\tbox min 0 0  0 max 1 1 1 texture a  entity hall  turn 5 # turn 3",
        ),
        (
            BOX,
            "entity",
            Some("a \"b\""),
            "\tbox min 0 0  0 max 1 1 1 texture a  entity \"a \\\"b\\\"\"  turn 5 # turn 3",
        ),
        (
            BOX,
            "entity",
            Some(""),
            "\tbox min 0 0  0 max 1 1 1 texture a  turn 5 # turn 3",
        ),
        (
            BOX,
            "roll",
            Some("5"),
            "\tbox min 0 0  0 max 1 1 1 texture a  entity \"big #1\"  turn 5  roll 5 # turn 3",
        ),
        (
            BOX,
            "fit",
            Some("true"),
            "\tbox min 0 0  0 max 1 1 1 texture a  entity \"big #1\"  turn 5  fit # turn 3",
        ),
        (BOX, "roll", None, BOX),
        (BOX, "fit", Some("false"), BOX),
        ("ambient 1 2 3", "ambient", Some("4 5 6"), "ambient 4 5 6"),
        (
            "spawn at 0 0 0 facing 3 facing 4",
            "facing",
            Some("5"),
            "spawn at 0 0 0 facing 3 facing 5",
        ),
        (
            "spawn at 0 0 0 facing 3 facing 4",
            "facing",
            None,
            "spawn at 0 0 0",
        ),
        (
            "entity door  speed 2 # 3",
            "speed",
            Some("4"),
            "entity door  speed 4 # 3",
        ),
        (
            "entity door  speed 2 # 3",
            "name",
            Some("a b"),
            "entity door  speed 2  name \"a b\" # 3",
        ),
        // Also in a line that has other mistakes.
        ("water min a b c", "min", Some("0 0 0"), "water min 0 0 0"),
    ] {
        assert_eq!(with(line, name, value), expected);
    }
    assert_eq!(read_value(BOX, "min").unwrap(), "0 0 0");
    assert_eq!(read_value(BOX, "entity").unwrap(), "big #1");
    assert_eq!(read_value(BOX, "turn").unwrap(), "5");
    assert_eq!(read_value(BOX, "fit"), None);
    assert_eq!(
        read_value("entity sign text \"a  b\" # text c", "text").unwrap(),
        "a  b"
    );
    assert_eq!(
        read_value("entity sign text \"a  b\" # wait 3", "wait"),
        None
    );
    assert_eq!(read_value("# box", "min"), None);
}

#[test]
fn a_model_changes_only_where_it_should() {
    // Its name can be any word.
    const MODEL: &str =
        " model  at at 1 2 3  turn 9 entity \"a \\\"b\\\" # c\"\tscale 2 # solid box";
    for (name, value) in [
        ("model", Some("at")),
        ("at", Some("1 2 3")),
        ("scale", Some("2")),
        ("solid", None),
        ("entity", Some("a \"b\" # c")),
    ] {
        assert_eq!(read_value(MODEL, name).as_deref(), value);
    }
    for (name, value, old, new) in [
        ("model", Some("a/b"), "  at at", "  a/b at"),
        ("at", Some("4 5 6"), "1 2 3", "4 5 6"),
        ("turn", None, "  turn 9", ""),
        ("solid", Some("none"), " # solid", "  solid none # solid"),
    ] {
        assert_eq!(with(MODEL, name, value), MODEL.replace(old, new));
    }
    assert_eq!(
        with(MODEL, "entity", None),
        " model  at at 1 2 3  turn 9\tscale 2 # solid box"
    );
    for value in ["hall", "two words", "#1", "say \"no\" \\"] {
        for line in [MODEL, "model a at 0 0 0"] {
            let new = with(line, "entity", Some(value));
            assert_eq!(read_value(&new, "entity").unwrap(), value);
        }
    }
    for value in ["sway", "none", "Fan Action", "#1"] {
        for line in [MODEL, "model a at 0 0 0  animation \"b c\" turn 9 # d"] {
            let new = with(line, "animation", Some(value));
            assert_eq!(read_value(&new, "animation").unwrap(), value);
            let without = with(&new, "animation", None);
            assert_eq!(read_value(&without, "animation"), None, "{without}");
        }
    }
    for name in ["", "a b", "../a", "models/a", "a.glb", "a#b"] {
        assert!(with_value(MODEL, "model", Some(name)).is_err(), "{name}");
    }
    assert_eq!(read_value("model # a", "model"), None);
}

#[test]
fn bad_values_are_refused() {
    const BOX: &str = "box min 0 0 0 max 1 1 1 texture a";
    for (line, name, value, expected) in [
        (BOX, "min", None, "a box needs min"),
        (BOX, "min", Some("1 2"), "min needs 3 numbers, not \"1 2\""),
        (BOX, "min", Some("1 2 x"), "min must be a number, not \"x\""),
        (
            BOX,
            "min",
            Some("1 2 NaN"),
            "min must be a finite number, not NaN",
        ),
        (
            BOX,
            "turn",
            Some("inf"),
            "turn must be a finite number, not inf",
        ),
        (
            BOX,
            "tile",
            Some("0"),
            "tile must be from 0.01 to 1000, not 0",
        ),
        (
            BOX,
            "fit",
            Some("yes"),
            "fit must be true or false, not \"yes\"",
        ),
        (BOX, "texture", Some(""), "texture needs 1 word, not \"\""),
        (
            BOX,
            "texture",
            Some("../a"),
            "the name of a texture has up to 64 letters, digits, - and _",
        ),
        (
            BOX,
            "texture",
            Some("a # b"),
            "texture needs 1 word, not \"a # b\"",
        ),
        (
            BOX,
            "entity",
            Some("a\nbox"),
            "the value of entity must be in one line",
        ),
        (BOX, "sides", Some("3"), "this shape has no \"sides\""),
        (
            BOX,
            "on",
            Some("+x b"),
            "on can be there several times, so it is no single value",
        ),
        (
            "cylinder",
            "along",
            Some("w"),
            "along must be x, y or z, not \"w\"",
        ),
        ("wedge rises +x", "rises", None, "a wedge needs rises"),
        (
            "path a",
            "path",
            Some("a/b"),
            "the name of a path has up to 64 letters, digits, - and _",
        ),
        ("model a", "model", None, "a model needs model"),
        ("model a", "at", None, "a model needs at"),
        (
            "model a",
            "model",
            Some("models/b.glb"),
            "the name of a model has no folder models and no ending, but is \"models/b.glb\"",
        ),
        (
            "model a",
            "scale",
            Some("0"),
            "scale must be from 0.01 to 100, not 0",
        ),
        (
            "model a",
            "solid",
            Some("yes"),
            "solid must be hull, box or none, not \"yes\"",
        ),
        (
            "entity door",
            "name",
            Some("a\rb"),
            "the value of name must be in one line",
        ),
        (
            "entity door",
            "a b",
            Some("c"),
            "the name of a property has up to 64 letters, digits, - and _",
        ),
        (
            "entity",
            "name",
            Some("c"),
            "the type of the entity is missing",
        ),
        ("# nothing", "min", Some("c"), "this line has no values"),
        ("box min 0 0", "max", Some("1 1 1"), "min is missing"),
    ] {
        assert_eq!(with_value(line, name, value).unwrap_err(), expected);
    }
}

#[test]
fn what_replaces_another_value_does_so() {
    let shape = "arch min 0 0 0 max 2 2 1 texture a from 0 to 90 thickness 0.1";
    for (before, name, value, after) in [
        (" fit", "tile", Some("3"), "  tile 3"),
        (" tile 1 fit", "tile", Some("3"), " tile 3"),
        (" tile 1", "fit", Some("true"), " tile 1  fit"),
        (" tile 1 fit", "fit", Some("false"), " tile 1"),
        (" fit tile 1", "fit", Some("true"), " tile 1  fit"),
        // The old `fit` must not come back.
        (" fit tile 1", "tile", None, ""),
        (" fit wrap 2", "wrap", None, ""),
        // Nor what it had replaced.
        (" wrap 2 fit tile 1", "wrap", Some("3"), " tile 1  wrap 3"),
        (" wrap 2 fit tile 1", "fit", None, " tile 1"),
        (" smooth", "sharp", Some("true"), "  sharp"),
        (" smooth sharp", "sharp", None, ""),
        (" smooth sharp", "smooth", Some("true"), "  smooth"),
        (" smooth sharp", "tile", Some("1"), " smooth sharp  tile 1"),
    ] {
        let new = with(&format!("{shape}{before}"), name, value);
        assert_eq!(new, format!("{shape}{after}"));
    }
    let read = |values: &str, name| read_value(&format!("{shape}{values}"), name);
    assert_eq!(read(" fit tile 1", "fit"), None);
    assert_eq!(read(" tile 1 fit", "fit").unwrap(), "true");
    assert_eq!(read(" tile 1 fit", "tile").unwrap(), "1");
    assert_eq!(read(" wrap 2 fit tile 1", "wrap"), None);
    assert_eq!(read(" smooth sharp", "smooth"), None);

    let wedge = "wedge min 0 0 0 max 2 2 1 texture a";
    let ramp = format!("{wedge}  rises +x");
    let other = with(&ramp, "drops", Some("-y"));
    assert_eq!(other, format!("{wedge}  drops -y"));
    assert_eq!(with(&other, "rises", Some("+x")), ramp);
    // A line with both is a mistake that one can take back.
    assert_eq!(with(&format!("{ramp} drops -y"), "drops", None), ramp);
}

#[test]
fn single_sides_have_values_of_their_own() {
    const BOX: &str =
        "box min 0 0 0 max 1 1 1 texture a on +x b tile-on -z 2 on +x c shift-on +x 1 0 # on +y d";
    let side = |name: &str, texture: Option<&str>, tile: Option<&str>, shift: Option<&str>| Side {
        name: name.into(),
        texture: texture.map(String::from),
        tile: tile.map(String::from),
        shift: shift.map(String::from),
    };
    let expected = [
        side("+x", Some("c"), None, Some("1 0")),
        side("-z", None, Some("2"), None),
    ];
    assert_eq!(sides(BOX), expected);
    assert_eq!(sides("sky"), []);
    for (name, what, value, expected) in [
        (
            "+x",
            "texture",
            Some("d"),
            "on +x b tile-on -z 2 on +x d shift-on +x 1 0",
        ),
        ("+x", "texture", None, "tile-on -z 2 shift-on +x 1 0"),
        (
            "+x",
            "shift",
            Some("0 0"),
            "on +x b tile-on -z 2 on +x c shift-on +x 0 0",
        ),
        ("-z", "tile", None, "on +x b on +x c shift-on +x 1 0"),
        (
            "+y",
            "tile",
            Some("0.5"),
            "on +x b tile-on -z 2 on +x c shift-on +x 1 0  tile-on +y 0.5",
        ),
        (
            "+y",
            "tile",
            None,
            "on +x b tile-on -z 2 on +x c shift-on +x 1 0",
        ),
    ] {
        let new = with_side(BOX, name, what, value).unwrap();
        assert_eq!(
            new,
            format!("box min 0 0 0 max 1 1 1 texture a {expected} # on +y d")
        );
        parse(&new).unwrap();
    }
    for (line, name, what, value) in [
        (BOX, "up", "texture", Some("b")),
        (BOX, "", "texture", Some("b")),
        (BOX, "+x -x", "texture", Some("b")),
        (BOX, " +x", "texture", Some("b")),
        (BOX, "0.7,0,0.7", "texture", Some("b")),
        (BOX, "+x", "turn", Some("3")),
        (BOX, "+x", "tile", Some("0")),
        (BOX, "+x", "shift", Some("1")),
        (BOX, "+x", "texture", Some("a b")),
        ("sphere texture a", "+x", "texture", Some("b")),
        ("water texture a", "+x", "tile", Some("1")),
        ("sky", "+x", "texture", Some("b")),
    ] {
        assert!(
            with_side(line, name, what, value).is_err(),
            "{line}, {name}, {what}"
        );
    }
    let hull = "hull at 0 0 0 at 1 0 0 at 0 1 0 at 0 0 1 texture a";
    let new = with_side(hull, "1,1,1", "texture", Some("b")).unwrap();
    assert_eq!(new, format!("{hull}  on 1,1,1 b"));
    parse(&new).unwrap();
}

#[test]
fn a_quote_inside_of_a_word_breaks_no_line() {
    let line = "box min 0 0 0  max 1 1 1  texture 5\"";
    let new = with_value(line, "entity", Some("a#b"));
    let is_whole = |new: &String| read_value(new, "entity").as_deref() == Some("a#b");
    assert!(new.as_ref().map_or(true, is_whole), "{new:?}");
}

#[test]
fn forces_and_water_can_be_switched_and_forces_move_with_an_entity() {
    let map = |rest: &str| {
        let text = format!(
            "isotope-map 1\nspawn at 0 0 0\nentity train name tram\nentity flow name \"big fan\"\n\
             entity flow name valve\n{rest}"
        );
        map_text::parse(text.as_bytes())
    };
    let size = "min 0 0 0 max 1 1 1";
    let found = map(&format!(
        "force {size} push 1 0 0 entity tram switch \"big fan\"\n\
         water {size} texture a current 1 0 0 switch valve\nforce {size} switch tram\n\
         force {size}\nbox {size} texture a entity tram"
    ))
    .unwrap();
    let of = |i: usize| (found.volumes[i].mover, found.volumes[i].switch);
    assert_eq!(
        [0, 1, 2, 3].map(of),
        [
            (Some(0), Some(1)),
            (None, Some(2)),
            (None, Some(0)),
            (None, None)
        ]
    );
    assert_eq!(found.flows(), [0, 1, 2]);
    for (line, why) in [
        (format!("force {size} entity valve"), "no shapes"),
        (format!("force {size} switch gone"), "no entity"),
        (format!("water {size} texture a entity valve"), "entity"),
    ] {
        let error = map(&line).unwrap_err();
        assert!(error.message.contains(why), "{error:?}");
        assert_eq!(error.line, Some(6));
    }
    let many: String = (0..=map_api::MAX_FLOWS)
        .map(|i| format!("entity flow name f{i}\nforce {size} switch f{i}\n"))
        .collect();
    assert!(map(&many).unwrap_err().message.contains("too many"));
    let line = format!("force {size} push 1 0 0");
    let new = with_value(&line, "switch", Some("big fan")).unwrap();
    assert_eq!(new, format!("{line}  switch \"big fan\""));
    assert_eq!(read_value(&new, "switch").as_deref(), Some("big fan"));
}

#[test]
fn lights_and_shadows_can_belong_to_an_entity() {
    let map = |rest: &str| {
        let text = format!(
            "isotope-map 1\nspawn at 0 0 0\nentity door name gate\nentity lamp name lamps\n{rest}"
        );
        map_text::parse(text.as_bytes())
    };
    let found = map(
        "light at 0 0 2 radius 5 entity lamps\nlight at 0 1 2 radius 5\n\
         box min 0 0 0 max 1 1 1 texture a entity gate\n\
         box min 0 0 1 max 1 1 2 texture a entity gate shadow\n\
         box min 0 0 2 max 1 1 3 texture a shadow",
    )
    .unwrap();
    let entities: Vec<_> = found.lights.iter().map(|light| light.entity).collect();
    assert_eq!(entities, [Some(1), None]);
    assert_eq!(found.switched(), [1]);
    // A light alone needs no shapes.
    assert_eq!(found.movers.len(), 1);
    assert_eq!(found.movers[0].shadows, [1]);
    assert_eq!(found.brushes.len(), 1);
    let error = map("light at 0 0 2 radius 5 entity lamp").unwrap_err();
    assert_eq!(error.line, Some(5));
    let many: String = (0..=map_api::MAX_SWITCHED)
        .map(|i| format!("entity lamp name l{i}\nlight at 0 0 2 radius 5 entity l{i}\n"))
        .collect();
    assert!(map(&many).unwrap_err().message.contains("too many"));
}

#[test]
fn sprites_and_marks_change_only_where_they_should() {
    const SPRITE: &str = " sprite  at at 1 2 3  size 2  blend add # alpha 0.5";
    assert_eq!(read_value(SPRITE, "sprite").as_deref(), Some("at"));
    assert_eq!(read_value(SPRITE, "at").as_deref(), Some("1 2 3"));
    assert_eq!(read_value(SPRITE, "blend").as_deref(), Some("add"));
    assert_eq!(read_value(SPRITE, "alpha"), None);
    assert_eq!(
        with(SPRITE, "sprite", Some("glow")),
        " sprite  glow at 1 2 3  size 2  blend add # alpha 0.5"
    );
    assert_eq!(
        with(SPRITE, "blend", None),
        " sprite  at at 1 2 3  size 2 # alpha 0.5"
    );
    assert!(with_value(SPRITE, "sprite", None).is_err());

    const MARK: &str = " mark  at at 1 2 3  facing 0 0 1  entity \"big door\" # turn 90";
    assert_eq!(read_value(MARK, "mark").as_deref(), Some("at"));
    assert_eq!(read_value(MARK, "facing").as_deref(), Some("0 0 1"));
    assert_eq!(read_value(MARK, "entity").as_deref(), Some("big door"));
    assert_eq!(
        with(MARK, "mark", Some("sign")),
        " mark  sign at 1 2 3  facing 0 0 1  entity \"big door\" # turn 90"
    );
    assert_eq!(
        with(MARK, "turn", Some("45")),
        " mark  at at 1 2 3  facing 0 0 1  entity \"big door\"  turn 45 # turn 90"
    );
    assert_eq!(
        with(MARK, "entity", None),
        " mark  at at 1 2 3  facing 0 0 1 # turn 90"
    );
    assert!(with_value(MARK, "mark", None).is_err());
    assert!(with_value(MARK, "facing", None).is_err());
}
