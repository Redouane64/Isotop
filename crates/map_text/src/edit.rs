// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Changes a line, and leaves the rest of it as someone wrote it.

use crate::models::check_model_name;
use crate::{Words, without_comment};
use std::borrow::Cow;
use std::ops::Range;

/// Gives a property of the entity on this line another value, or takes it out.
/// A new one comes last, before the comment.
pub fn with_property(line: &str, name: &str, value: Option<&str>) -> Result<String, String> {
    let statement = without_comment(line);
    let mut words = Words(statement);
    if words.next() != Some("entity") {
        return Err("this line has no entity".into());
    }
    words.word("the type of the entity")?;
    let place = |rest: &str| statement.len() - rest.len();
    loop {
        let start = place(words.0);
        let Some(found) = words.next() else {
            break;
        };
        let value_start = place(words.0.trim_start());
        words.text(&format!("the value of {found}"))?;
        if found == name {
            let rest = &line[place(words.0)..];
            return Ok(match value {
                Some(value) => format!("{}{}{rest}", &line[..value_start], quoted(value)),
                None => format!("{}{rest}", &line[..start]),
            });
        }
    }
    let Some(value) = value else {
        return Ok(line.into());
    };
    let (before, rest) = line.split_at(statement.trim_end().len());
    Ok(format!("{before}  {name} {}{rest}", quoted(value)))
}

/// What names the entity of a model. Only this can have quotes around it.
const OWNER: &str = "entity";

type Known = &'static [(&'static str, usize)];

/// What can follow each of these statements, and how many values each has.
/// `ambient` has its values at once, and `model` has its name first.
const OPTIONS: [(&str, Known); 5] = [
    ("ambient", &[("ambient", 3)]),
    (
        "light",
        &[
            ("at", 3),
            ("color", 3),
            ("brightness", 1),
            ("radius", 1),
            ("size", 1),
            ("toward", 3),
            ("cone", 1),
        ],
    ),
    (
        "sky",
        &[
            ("color", 3),
            ("brightness", 1),
            ("top", 3),
            ("horizon", 3),
            ("texture", 1),
        ],
    ),
    ("sun", &[("direction", 3), ("color", 3), ("brightness", 1)]),
    (
        "model",
        &[
            ("at", 3),
            ("turn", 1),
            ("pitch", 1),
            ("roll", 1),
            ("scale", 1),
            ("solid", 1),
            (OWNER, 1),
        ],
    ),
];

/// Where an option and its values are written.
struct Written<'a> {
    name: &'a str,
    /// All of it, with the spaces before it.
    whole: Range<usize>,
    values: Vec<Range<usize>>,
}

/// The first word of a line, which says what it is.
pub fn kind(line: &str) -> Option<&str> {
    Words(without_comment(line)).next()
}

/// The values of an option of a light, the sky, the sun, `ambient` or a model, such as the
/// three numbers after `color`. The last one counts. They are as written, so use [`owner`]
/// for the entity of a model.
pub fn option<'a>(line: &'a str, name: &str) -> Option<Vec<&'a str>> {
    let mut all = options(line).ok()?.1.into_iter();
    let last = all.rfind(|option| option.name == name)?;
    Some(last.values.into_iter().map(|at| &line[at]).collect())
}

/// The entity that the model on this line belongs to, without quotes.
pub fn owner(line: &str) -> Option<String> {
    let written = *option(line, OWNER)?.first()?;
    Words(written).text(OWNER).ok()
}

/// The name of the model on this line, such as `furniture/chair`.
pub fn model_name(line: &str) -> Option<&str> {
    Some(&line[place_of_name(line)?])
}

/// Shows another model there.
pub fn with_model_name(line: &str, name: &str) -> Result<String, String> {
    let place = place_of_name(line).ok_or("this line has no model")?;
    if name.is_empty() {
        return Err("the name of the model is missing".into());
    }
    check_model_name(name).map_err(|mistake| mistake.message)?;
    Ok(replaced(line, vec![(place, name)]))
}

fn place_of_name(line: &str) -> Option<Range<usize>> {
    let text = without_comment(line);
    let mut words = Words(text);
    words.next().filter(|kind| *kind == "model")?;
    let name = words.next()?;
    let end = text.len() - words.0.len();
    Some(end - name.len()..end)
}

/// Gives such an option other values, or takes it out. A new one comes last, before
/// the comment. `entity` gets quotes by itself if its name needs them.
pub fn with_option(line: &str, name: &str, value: Option<&str>) -> Result<String, String> {
    let (known, written) = options(line)?;
    let count = known.iter().find(|(known, _)| *known == name);
    let (_, count) = count.ok_or_else(|| format!("this line can't have {name:?}"))?;
    let mut same = written.iter().filter(|option| option.name == name);
    let mut edits = Vec::new();
    let Some(value) = value else {
        edits.extend(same.map(|option| (option.whole.clone(), "")));
        return Ok(replaced(line, edits));
    };
    let value = match name {
        OWNER => Cow::Owned(quoted(value)),
        _ => Cow::Borrowed(value),
    };
    let new: Vec<&str> = match name {
        OWNER => vec![&value],
        _ => value.split_whitespace().collect(),
    };
    if new.len() != *count {
        let values = if *count == 1 { "word" } else { "numbers" };
        return Err(format!("{name} needs {count} {values}, not {value:?}"));
    }
    if name != OWNER && value.contains(['#', '"']) {
        return Err(format!("{name} can't have # or quotes: {value}"));
    }
    if let Some(last) = same.next_back() {
        edits.extend(last.values.iter().cloned().zip(new));
        return Ok(replaced(line, edits));
    }
    let (before, rest) = line.split_at(without_comment(line).trim_end().len());
    Ok(format!("{before}  {name} {}{rest}", new.join(" ")))
}

/// What the statement of a line can have, and what it has.
fn options(line: &str) -> Result<(Known, Vec<Written<'_>>), String> {
    let text = without_comment(line);
    let mut words = Words(text);
    let place = |rest: &str| text.len() - rest.len();
    let first = kind(line).unwrap_or_default();
    let known = OPTIONS.iter().find(|(statement, _)| *statement == first);
    let (_, known) = known.ok_or("this line has no light and no model")?;
    if first != "ambient" {
        words.next();
    }
    if first == "model" {
        words.word("the name of the model")?;
    }
    let mut written = Vec::new();
    loop {
        let start = place(words.0);
        let Some(name) = words.next() else {
            return Ok((known, written));
        };
        let count = known.iter().find(|(known, _)| *known == name);
        let (_, count) = count.ok_or_else(|| format!("this line can't have {name:?}"))?;
        let mut values = Vec::new();
        for _ in 0..*count {
            let start = place(words.0.trim_start());
            match name {
                OWNER => drop(words.text(name)?),
                _ => drop(words.word(name)?),
            }
            values.push(start..place(words.0));
        }
        written.push(Written {
            name,
            whole: start..place(words.0),
            values,
        });
    }
}

/// `edits` are in the order of the line.
fn replaced(line: &str, edits: Vec<(Range<usize>, &str)>) -> String {
    let mut text = String::with_capacity(line.len());
    let mut done = 0;
    for (place, new) in edits {
        text += &line[done..place.start];
        text += new;
        done = place.end;
    }
    text + &line[done..]
}

/// Only what needs quotes gets them.
fn quoted(value: &str) -> String {
    let special = |c: char| c.is_whitespace() || c == '"' || c == '#';
    if !value.is_empty() && !value.contains(special) {
        return value.into();
    }
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = "\tentity  door name hall   move \"0 0 2\"  # not \"this\"";

    #[test]
    fn only_the_property_changes() {
        for (name, value, expected) in [
            (
                "name",
                Some("a b"),
                "\tentity  door name \"a b\"   move \"0 0 2\"  # not \"this\"",
            ),
            (
                "move",
                Some("1"),
                "\tentity  door name hall   move 1  # not \"this\"",
            ),
            (
                "name",
                None,
                "\tentity  door   move \"0 0 2\"  # not \"this\"",
            ),
            ("move", None, "\tentity  door name hall  # not \"this\""),
            (
                "wait",
                Some("3"),
                "\tentity  door name hall   move \"0 0 2\"  wait 3  # not \"this\"",
            ),
            ("wait", None, LINE),
        ] {
            assert_eq!(with_property(LINE, name, value).unwrap(), expected);
        }
        assert_eq!(
            with_property("entity a", "b", Some("")).unwrap(),
            "entity a  b \"\""
        );
        assert!(with_property("box min 0 0 0", "name", None).is_err());
        assert!(with_property("entity a b", "c", None).is_err());
    }

    #[test]
    fn only_the_option_changes() {
        const LAMP: &str = " light  at 1 2 3 color 1 2 3\tradius 4  color 255  240\t9.5 # cone 3";
        assert_eq!(option(LAMP, "color").unwrap(), ["255", "240", "9.5"]);
        assert_eq!(option(LAMP, "cone"), None);
        for (line, name, value, expected) in [
            (
                LAMP,
                "color",
                Some("7 8 9"),
                " light  at 1 2 3 color 1 2 3\tradius 4  color 7  8\t9 # cone 3",
            ),
            // The first one would count otherwise.
            (LAMP, "color", None, " light  at 1 2 3\tradius 4 # cone 3"),
            (
                LAMP,
                "cone",
                Some("30"),
                " light  at 1 2 3 color 1 2 3\tradius 4  color 255  240\t9.5  cone 30 # cone 3",
            ),
            (LAMP, "cone", None, LAMP),
            // Its name can be any word.
            (
                "sky texture color color 1 2 3",
                "color",
                Some("4 5 6"),
                "sky texture color color 4 5 6",
            ),
            (
                "ambient 1 2 3 #",
                "ambient",
                Some("4 5 6"),
                "ambient 4 5 6 #",
            ),
        ] {
            assert_eq!(with_option(line, name, value).unwrap(), expected);
        }
        for (line, name, value) in [
            ("box min 0 0 0", "color", "1 2 3"),
            ("sun direction 0 0 -1", "cone", "3"),
            ("sun direction 0 0 -1", "color", "1 2"),
            ("sun direction 0 0", "color", "1 2 3"),
            ("sky", "texture", "two words"),
            ("sky", "texture", "a#b"),
        ] {
            assert!(with_option(line, name, Some(value)).is_err(), "{line}");
        }
    }

    #[test]
    fn a_model_changes_only_where_it_should() {
        // Its name can be any word.
        const MODEL: &str =
            " model  at at 1 2 3  turn 9 entity \"a \\\"b\\\" # c\"\tscale 2 # solid box";
        assert_eq!(model_name(MODEL), Some("at"));
        assert_eq!(option(MODEL, "at").unwrap(), ["1", "2", "3"]);
        assert_eq!(option(MODEL, "solid"), None);
        assert_eq!(owner(MODEL).unwrap(), "a \"b\" # c");
        assert_eq!(
            with_model_name(MODEL, "furniture/chair").unwrap(),
            MODEL.replace("  at at", "  furniture/chair at")
        );
        for (name, value, expected) in [
            ("at", Some("4 5 6"), MODEL.replace("1 2 3", "4 5 6")),
            ("turn", None, MODEL.replace("  turn 9", "")),
            (
                "solid",
                Some("none"),
                MODEL.replace(" # solid", "  solid none # solid"),
            ),
            (
                "entity",
                Some("hall"),
                " model  at at 1 2 3  turn 9 entity hall\tscale 2 # solid box".into(),
            ),
            (
                "entity",
                None,
                " model  at at 1 2 3  turn 9\tscale 2 # solid box".into(),
            ),
        ] {
            assert_eq!(with_option(MODEL, name, value).unwrap(), expected);
        }
        for value in ["hall", "two words", "#1", "say \"no\" \\"] {
            for line in [MODEL, "model a at 0 0 0"] {
                let new = with_option(line, "entity", Some(value)).unwrap();
                assert_eq!(owner(&new).unwrap(), value);
            }
        }
        for name in ["", "a b", "../a", "models/a", "a.glb", "a#b"] {
            assert!(with_model_name(MODEL, name).is_err(), "{name}");
        }
        assert!(with_model_name("light at 0 0 0", "a").is_err());
        assert_eq!(model_name("box min 0 0 0"), None);
        assert_eq!(model_name("model # a"), None);
        assert!(with_option(MODEL, "color", Some("1 2 3")).is_err());
        assert!(with_option(MODEL, "scale", Some("1 2")).is_err());
    }

    #[test]
    fn every_value_can_be_read_again() {
        for value in [
            "",
            "a",
            "a b",
            "#1",
            "say \"no\"",
            "c:\\",
            "\\ \\\"",
            "é\u{a0}",
        ] {
            let line = with_property(LINE, "text", Some(value)).unwrap();
            let map = crate::parse(format!("isotope-map 1\nspawn at 0 0 0\n{line}").as_bytes());
            let entity = &map.unwrap().entities[0];
            assert_eq!(entity.properties[2], ("text".into(), value.into()));
        }
    }
}
