// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Changes a line, and leaves the rest of it as someone wrote it.

use crate::{Statement, Words, statement, without_comment};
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

/// The statements whose options `with_option` changes.
const LIGHTS: [&str; 4] = ["ambient", "light", "sky", "sun"];

/// Where an option and its values are written.
pub struct Written<'a> {
    pub name: &'a str,
    /// All of it, with the spaces before it.
    pub whole: Range<usize>,
    pub values: Vec<Range<usize>>,
}

/// The first word of a line, which says what it is.
pub fn kind(line: &str) -> Option<&str> {
    Words(without_comment(line)).next()
}

/// The values of an option of a light, the sky, the sun or `ambient`, such as the three
/// numbers after `color`. The last one counts.
pub fn option<'a>(line: &'a str, name: &str) -> Option<Vec<&'a str>> {
    let mut all = lights(line).ok()?.1.into_iter();
    let last = all.rfind(|option| option.name == name)?;
    Some(last.values.into_iter().map(|at| &line[at]).collect())
}

/// Gives such an option other values, or takes it out. A new one comes last, before
/// the comment.
pub fn with_option(line: &str, name: &str, value: Option<&str>) -> Result<String, String> {
    let (known, written) = lights(line)?;
    let count = known.words(name);
    let count = count.ok_or_else(|| format!("this line can't have {name:?}"))?;
    let Some(value) = value else {
        return Ok(edited(line, &written, name, None));
    };
    let new = split(name, value, count)?;
    Ok(edited(line, &written, name, Some(&new)))
}

/// The words of a value that needs `count` of them.
pub fn split<'a>(name: &str, value: &'a str, count: usize) -> Result<Vec<&'a str>, String> {
    let words: Vec<&str> = value.split_whitespace().collect();
    if words.len() != count {
        let values = if count == 1 { "word" } else { "numbers" };
        return Err(format!("{name} needs {count} {values}, not {value:?}"));
    }
    if value.contains(['#', '"']) {
        return Err(format!("{name} can't have # or quotes: {value}"));
    }
    Ok(words)
}

/// Gives the last of the options with this name other values, or takes all of them out.
pub fn edited(line: &str, written: &[Written], name: &str, new: Option<&[&str]>) -> String {
    let mut same = written.iter().filter(|option| option.name == name);
    let Some(new) = new else {
        return replaced(line, same.map(|option| (option.whole.clone(), "")));
    };
    if let Some(last) = same.next_back() {
        let values = last.values.iter().cloned();
        return replaced(line, values.zip(new.iter().copied()));
    }
    let (before, rest) = line.split_at(without_comment(line).trim_end().len());
    let words = [&[name], new].concat().join(" ");
    format!("{before}  {words}{rest}")
}

fn lights(line: &str) -> Result<(&'static Statement, Vec<Written<'_>>), String> {
    match kind(line) {
        Some(kind) if LIGHTS.contains(&kind) => written(line),
        _ => Err("this line has no light".into()),
    }
}

/// What the statement of a line can have, and what it has.
pub fn written(line: &str) -> Result<(&'static Statement, Vec<Written<'_>>), String> {
    let text = without_comment(line);
    let mut words = Words(text);
    let place = |rest: &str| text.len() - rest.len();
    let first = kind(line).unwrap_or_default();
    let known = statement(first).ok_or("this line has no values")?;
    // Its color or name follows at once.
    if known.value(first).is_none() {
        words.next();
    }
    let mut written = Vec::new();
    loop {
        let start = place(words.0);
        let Some(name) = known.next(&mut words).map_err(|mistake| mistake.message)? else {
            return Ok((known, written));
        };
        let mut values = Vec::new();
        for _ in 0..known.words(name).unwrap_or_default() {
            let value = place(words.0.trim_start());
            match name {
                _ if can_have_spaces(name) => drop(words.text(name)?),
                _ => drop(words.word(name)?),
            }
            values.push(value..place(words.0));
        }
        written.push(Written {
            name,
            whole: start..place(words.0),
            values,
        });
    }
}

/// `edits` are in the order of the line.
pub fn replaced<'a>(
    line: &str,
    edits: impl IntoIterator<Item = (Range<usize>, &'a str)>,
) -> String {
    let mut text = String::with_capacity(line.len());
    let mut done = 0;
    for (place, new) in edits {
        text += &line[done..place.start];
        text += new;
        done = place.end;
    }
    text + &line[done..]
}

/// Whether a value of a statement is a name with any letters, which can have quotes.
pub fn can_have_spaces(name: &str) -> bool {
    ["entity", "switch", "animation"].contains(&name)
}

/// Only what needs quotes gets them.
pub fn quoted(value: &str) -> String {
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
