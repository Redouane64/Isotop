// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where `isotope.toml` and the menus name another file of the project, and how to give
//! it another name there. Everything else in them stays as it was written.

use project::{ProjectSettings, SettingsFile};
use std::ops::Range;
use toml_edit::{Document, Item, TableLike, TomlError};

/// Each round finds one place where dotted keys write the name again.
const MAX_ROUNDS: usize = 100;

/// Both names are files in the same folder, such as `menus/main.toml`. `text` is that of
/// `file`.
pub fn follow(file: &str, text: &str, old: &str, new: &str) -> Result<String, String> {
    let mut text = text.to_string();
    for _ in 0..MAX_ROUNDS {
        let mut found = Found::new(old);
        let names = found.names(file, &text);
        names.map_err(|error| error.message().to_string())?;
        if found.places.is_empty() {
            return Ok(text);
        }
        found.places.sort_by_key(|(place, _)| place.start);
        for (place, before) in found.places.into_iter().rev() {
            let quote = match text[place.clone()].starts_with('\'') && !new.contains('\'') {
                true => '\'',
                false => '"',
            };
            let name = name(new);
            text.replace_range(place, &format!("{quote}{before}{name}{quote}"));
        }
    }
    Err(format!("names {old} too often"))
}

/// What a text calls a file: maps by their path, and others without folder and ending.
pub fn name(file: &str) -> &str {
    match file.split_once('/') {
        Some((folder, name)) if folder != "maps" && folder != "groups" => {
            name.rsplit_once('.').map_or(name, |(stem, _)| stem)
        }
        _ => file,
    }
}

struct Found<'a> {
    folder: &'a str,
    name: &'a str,
    /// Where the texts are, with their quotes, and what stands in them before the name.
    places: Vec<(Range<usize>, &'static str)>,
}

impl<'a> Found<'a> {
    fn new(old: &'a str) -> Self {
        Self {
            folder: old.split_once('/').map_or("", |(folder, _)| folder),
            name: name(old),
            places: Vec::new(),
        }
    }

    fn names(&mut self, file: &str, text: &str) -> Result<(), TomlError> {
        let document = Document::parse(text)?;
        if file != ProjectSettings::FILE {
            if self.folder == "menus" {
                self.value(document.get("like"), "");
            }
            self.in_menu(document.as_item());
            return Ok(());
        }
        match self.folder {
            "maps" => self.value(document.get("start_map"), ""),
            "menus" => self.value(document.get("start_menu"), ""),
            _ => {}
        }
        let maps = document.get("maps").and_then(Item::as_table_like);
        if let Some(maps) = maps {
            let key = maps.get_key_value(self.name).map(|(key, _)| key.span());
            if self.folder == "maps"
                && let Some(Some(place)) = key
            {
                self.places.push((place, ""));
            }
            for (_, play) in maps.iter() {
                self.in_play(play);
            }
        }
        if let Some(play) = document.get("play") {
            self.in_play(play);
        }
        Ok(())
    }

    /// Adds a text if it is this name with `before` in front.
    fn value(&mut self, item: Option<&Item>, before: &'static str) {
        let Some(value) = item.and_then(Item::as_value) else {
            return;
        };
        let values = match value.as_array() {
            Some(array) => array.iter().collect(),
            None => vec![value],
        };
        for value in values {
            let name = value.as_str().and_then(|text| text.strip_prefix(before));
            if name == Some(self.name)
                && let Some(place) = value.span()
            {
                self.places.push((place, before));
            }
        }
    }

    fn in_play(&mut self, play: &Item) {
        let settings: &[&str] = match self.folder {
            "menus" => &["pause_menu", "loading_menu"],
            "controls" => &["controls"],
            "view-scripts" => &["view_scripts"],
            _ => &[],
        };
        for setting in settings {
            self.value(play.as_table_like().and_then(|play| play.get(setting)), "");
        }
    }

    /// Looks for what buttons do, wherever they are.
    fn in_menu(&mut self, item: &Item) {
        let before = match self.folder {
            "maps" => "play ",
            "menus" => "open ",
            _ => return,
        };
        let mut tables: Vec<&dyn TableLike> = item.as_table_like().into_iter().collect();
        while let Some(table) = tables.pop() {
            self.value(table.get("does"), before);
            for (_, item) in table.iter() {
                tables.extend(item.as_table_like());
                if let Some(array) = item.as_array_of_tables() {
                    tables.extend(array.iter().map(|table| table as &dyn TableLike));
                }
                if let Some(array) = item.as_array() {
                    let inner = array.iter().filter_map(|value| value.as_inline_table());
                    tables.extend(inner.map(|table| table as &dyn TableLike));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTINGS: &str = "# maps/a.map stays here\r\n\
        start_map = 'maps/a.map' # first\r\n\
        start_menu = \"a\"\r\n\
        description = \"maps/a.map\"\r\n\
        play = { pause_menu = \"a\", controls = 'a' }\r\n\
        maps.\"maps/a.map\".controls = \"a\"\r\n\
        maps.\"maps/a.map\".view_scripts = [\"b\", \"a\"]\r\n";

    #[test]
    fn only_the_names_of_the_file_change_in_the_settings() {
        let follow = |old: &str, new: &str| follow("isotope.toml", SETTINGS, old, new).unwrap();
        let first = SETTINGS.find("start_map").unwrap();
        for (old, new, expected) in [
            (
                "maps/a.map",
                "maps/new.map",
                SETTINGS[first..]
                    .replace("maps/a.map", "maps/new.map")
                    .replace("description = \"maps/new.map", "description = \"maps/a.map"),
            ),
            (
                "menus/a.toml",
                "menus/new.toml",
                SETTINGS[first..].replace("menu = \"a\"", "menu = \"new\""),
            ),
            (
                "controls/a.toml",
                "controls/new.toml",
                SETTINGS[first..]
                    .replace("controls = \"a\"", "controls = \"new\"")
                    .replace("controls = 'a'", "controls = 'new'"),
            ),
            (
                "view-scripts/a.lang",
                "view-scripts/new.lang",
                SETTINGS[first..].replace("\"b\", \"a\"", "\"b\", \"new\""),
            ),
            (
                "scripts/a.lang",
                "scripts/new.lang",
                SETTINGS[first..].into(),
            ),
        ] {
            let expected = format!("{}{expected}", &SETTINGS[..first]);
            assert_eq!(follow(old, new), expected);
        }
    }

    #[test]
    fn buttons_follow_menus_and_maps() {
        let menu = "like = 'a'\ntitle = 'a'\n\
            [[panels]]\nparts = [{ text = 'open a', does = 'open a' }]\n\
            [[panels]]\n[[panels.parts]]\ntext = 'a'\ndoes = ['close', 'play maps/a.map']\n\
            [[panels.parts]]\ndoes = \"play maps/a.map2\"\n";
        let follow = |old: &str, new: &str| follow("menus/b.toml", menu, old, new).unwrap();
        let expected = menu
            .replace("like = 'a'", "like = 'new'")
            .replace("does = 'open a'", "does = 'open new'");
        assert_eq!(follow("menus/a.toml", "menus/new.toml"), expected);
        let expected = menu.replace("'play maps/a.map'", "'play maps/new.map'");
        assert_eq!(follow("maps/a.map", "maps/new.map"), expected);
        assert_eq!(follow("controls/a.toml", "controls/new.toml"), menu);
    }
}
