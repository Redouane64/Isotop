// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Changes one value in a TOML file that a person may have written. Everything else
//! stays as it is, letter by letter, also comments and line ends.

use std::ops::Range;

use toml_edit::{Document, DocumentMut, Item, Table, TableLike};

use crate::Value;

/// Without a value, removes it. The last part of `path` is its key, and the ones before
/// are the tables around it.
pub fn edit(text: &str, path: &[String], value: Option<&Value>) -> Result<String, String> {
    let document = Document::parse(text).map_err(|error| error.message().to_string())?;
    let Some((last, tables)) = path.split_last() else {
        return Err("has no place for it".into());
    };
    let mut around: Option<&dyn TableLike> = Some(document.as_table());
    for table in tables {
        around = match around.and_then(|around| around.get(table)) {
            Some(item) => Some(item.as_table_like().ok_or(format!("{table} is no table"))?),
            None => None,
        };
    }
    let found = around.and_then(|table| table.get_key_value(last));
    let Some((key, item)) = found else {
        return match value {
            Some(value) => insert(text, tables, last, value),
            None => Ok(text.into()),
        };
    };
    if !item.is_value() {
        return Err(format!("{last} is no value"));
    }
    let Some(place) = item.span() else {
        return Err(format!("{last} is nowhere"));
    };
    if let Some(value) = value {
        let (before, after) = (&text[..place.start], &text[place.end..]);
        return Ok(format!("{before}{}{after}", toml(value)));
    }
    match key
        .span()
        .and_then(|key| whole_lines(text, key.start..place.end))
    {
        Some(lines) => Ok(format!("{}{}", &text[..lines.start], &text[lines.end..])),
        None => change(text, tables, |table| {
            table.remove(last);
        }),
    }
}

/// The lines with a key and its value, unless they hold something else, too.
fn whole_lines(text: &str, place: Range<usize>) -> Option<Range<usize>> {
    let start = text[..place.start].rfind('\n').map_or(0, |end| end + 1);
    let rest = &text[place.end..];
    let end = rest
        .find('\n')
        .map_or(text.len(), |end| place.end + end + 1);
    let is_alone = text[start..place.start].trim().is_empty();
    let after = text[place.end..end].trim();
    (is_alone && (after.is_empty() || after.starts_with('#'))).then_some(start..end)
}

fn insert(text: &str, tables: &[String], key: &str, value: &Value) -> Result<String, String> {
    change(text, tables, |table| {
        table.insert(key, Item::Value(toml(value)));
    })
}

fn change(
    text: &str,
    tables: &[String],
    change: impl FnOnce(&mut dyn TableLike),
) -> Result<String, String> {
    // It writes all line ends in the same way.
    let ends = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let document = text.replace("\r\n", "\n").parse::<DocumentMut>();
    let mut document = document.map_err(|error| error.message().to_string())?;
    let mut around: &mut dyn TableLike = document.as_table_mut();
    for table in tables {
        let new = || Item::Table(Table::new());
        let item = around.entry(table).or_insert_with(new);
        around = item
            .as_table_like_mut()
            .ok_or(format!("{table} is no table"))?;
    }
    change(around);
    Ok(document.to_string().replace('\n', ends))
}

fn toml(value: &Value) -> toml_edit::Value {
    match value {
        Value::Switch(value) => (*value).into(),
        Value::Number(value) => (*value).into(),
        Value::Text(value) => value.as_str().into(),
    }
}

/// `None` if it is something that no setting can be.
pub fn read(item: &Item) -> Option<Value> {
    let number = || item.as_float().or(item.as_integer().map(|n| n as f64));
    let text = || item.as_str().map(|text| Value::Text(text.into()));
    let switch = item.as_bool().map(Value::Switch);
    switch.or_else(|| number().map(Value::Number)).or_else(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(text: &str, path: &str, value: Option<Value>) -> String {
        let path: Vec<String> = path.split('.').map(String::from).collect();
        edit(text, &path, value.as_ref()).unwrap()
    }

    const FILE: &str = "# Mine\nmouse_sensitivity =  4 # fast\n\n# Loud\n[volume]\n\
        music   = 0.5\n# more\neffects = 1\n# the end";

    #[test]
    fn only_the_value_changes() {
        for file in [FILE.to_string(), FILE.replace('\n', "\r\n")] {
            let number = |n| Some(Value::Number(n));
            let fast = change(&file, "mouse_sensitivity", number(5.5));
            assert_eq!(fast, file.replace("=  4", "=  5.5"));
            let quiet = change(&file, "volume.music", number(0.0));
            assert_eq!(quiet, file.replace("0.5", "0.0"));

            let end = if file.contains('\r') { "\r\n" } else { "\n" };
            let without = change(&file, "volume.music", None);
            assert_eq!(without, file.replace(&format!("music   = 0.5{end}"), ""));
            let without = change(&file, "mouse_sensitivity", None);
            assert!(without.starts_with(&format!("# Mine{end}{end}# Loud")));
            assert_eq!(change(&file, "volume.all", None), file);

            let more = change(&file, "use_hint", Some(Value::Switch(false)));
            let more = change(&more, "volume.all", number(0.1));
            let mut lines: Vec<&str> = more.split(end).collect();
            lines.retain(|line| !["use_hint = false", "all = 0.1"].contains(line));
            assert_eq!(lines.join(end), file);
        }
    }

    #[test]
    fn it_finds_a_value_however_it_is_written() {
        let half = Some(Value::Number(0.5));
        for (file, set, without) in [
            (
                "volume = { music = 1, all = 1 }",
                "volume = { music = 0.5, all = 1 }",
                "volume = { all = 1 }\n",
            ),
            (
                "volume.music = 1\na = 1\n",
                "volume.music = 0.5\na = 1\n",
                "a = 1\n",
            ),
            ("[volume]\n'music'=1", "[volume]\n'music'=0.5", "[volume]\n"),
        ] {
            assert_eq!(change(file, "volume.music", half.clone()), set);
            assert_eq!(change(file, "volume.music", None), without);
        }
        let text = Some(Value::Text("a \"b\"\\".into()));
        let file = change("", "name", text.clone());
        let file: DocumentMut = file.parse().unwrap();
        assert_eq!(read(&file["name"]), text);
        assert_eq!(change("", "volume.all", half), "[volume]\nall = 0.5\n");
    }

    #[test]
    fn what_is_in_the_way_stays() {
        let path = ["volume", "all"].map(String::from);
        for file in [
            "volume = 1",
            "[volume.all]",
            "[[volume]]",
            "volume = ",
            "a = 1\na = 2",
        ] {
            for value in [None, Some(&Value::Number(1.0))] {
                assert!(edit(file, &path, value).is_err(), "{file}");
            }
        }
    }
}
