// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Changes a line, and leaves the rest of it as someone wrote it.

use crate::{Words, without_comment};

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
