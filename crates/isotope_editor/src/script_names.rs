// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Finds wrong names in the scripts of a project without running them: functions that don't
//! exist, properties that an entity doesn't have or share, and state that only another script
//! can change. Whatever may be right gives no warning.

use crate::definitions::functions;
use content::Maps;
use map_api::Map;
use project::{Error, is_from_package, split_package};
use script_api::{Call, Function, Kind, Languages, MAX_SOURCE_BYTES, Written};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use world::{EntityType, EntityTypes, Role};

/// A last one counts the others.
const MAX_WARNINGS: usize = 20;
/// Characters of a name that a warning shows. Longer ones are not compared with others.
const MAX_NAME: usize = 64;
/// What the functions of an entity get first in every script on the server.
const SELF: &str = "self";
/// The function that changes a property.
const SET: &str = "set";

/// Warns about the project's own scripts. With a map and its name, only the view scripts
/// count that it uses. `mistakes` has the scripts that could not be loaded, which are left
/// out.
pub fn check(
    maps: &Maps,
    map: Option<(&str, &Map)>,
    languages: &Languages,
    types: &EntityTypes,
    mistakes: &[Error],
) -> Vec<Error> {
    let Some(project) = &maps.project else {
        return Vec::new();
    };
    let broken: BTreeSet<&str> = mistakes.iter().map(|error| &*error.file).collect();
    let folders = [
        ("scripts", project.read_scripts(MAX_SOURCE_BYTES).0),
        ("item-scripts", maps.item_files().0),
        (
            "view-scripts",
            view_scripts::files(maps, map.map(|(name, _)| name)).0,
        ),
    ];
    // A script that is left out could share anything.
    let knows_all_types = !broken
        .iter()
        .any(|file| split_package(file).1.starts_with("scripts"));
    let functions = functions();
    let mut names = Names::new(&functions, types, map.map(|(_, map)| map), knows_all_types);
    for (folder, files) in &folders {
        for (file, source) in files {
            if !is_from_package(file) && !broken.contains(&**file) {
                names.check(folder, file, &languages.calls(file, source));
            }
        }
    }
    names.found.finish()
}

/// What scripts can name.
struct Names<'a> {
    /// By the folder of the scripts that can call them.
    functions: BTreeMap<&'a str, BTreeMap<&'a str, &'a Function>>,
    types: &'a EntityTypes,
    /// What view scripts can read of any entity. `None` if that is not known.
    shared: Option<BTreeSet<&'a str>>,
    /// The entities of the map, by name.
    entities: BTreeMap<&'a str, Named<'a>>,
    found: Found,
}

/// All entities with the same name.
struct Named<'a> {
    type_name: &'a str,
    /// `None` if the type of one is not known.
    shared: Option<BTreeSet<&'a str>>,
}

impl<'a> Names<'a> {
    fn new(
        functions: &'a [(&'a str, Vec<Function>)],
        types: &'a EntityTypes,
        map: Option<&'a Map>,
        knows_all_types: bool,
    ) -> Self {
        let functions = functions.iter().map(|(folder, list)| {
            let by_name = list.iter().map(|function| (function.name, function));
            (*folder, by_name.collect())
        });
        let mut entities: BTreeMap<&str, Named> = BTreeMap::new();
        for entity in map.iter().flat_map(|map| &map.entities) {
            let mut properties = entity.properties.iter();
            let Some((_, name)) = properties.find(|(property, _)| property == "name") else {
                continue;
            };
            let named = entities.entry(name).or_insert_with(|| Named {
                type_name: &entity.type_name,
                shared: Some(BTreeSet::new()),
            });
            match (types.get(&entity.type_name), &mut named.shared) {
                (Some(entity_type), Some(all)) => all.extend(shared(entity_type)),
                _ => named.shared = None,
            }
        }
        Self {
            functions: functions.collect(),
            types,
            shared: knows_all_types.then(|| types.iter().flat_map(shared).collect()),
            entities,
            found: Found::default(),
        }
    }

    fn check(&mut self, folder: &str, file: &str, calls: &[Call]) {
        let own = self.types.iter().find(|t| t.script() == Some(file));
        self.found.begin(file);
        for call in calls {
            let line = call.line;
            let Some(function) = self.functions[folder].get(&*call.function) else {
                self.unknown_function(folder, call);
                continue;
            };
            let [first, second, ..] = &*function.inputs else {
                continue;
            };
            if (first.name, second.name) != ("entity", "property") {
                continue;
            }
            match (&first.kind, &*call.inputs) {
                (Kind::Entity, [Written::Variable(entity), Written::Text(property), ..])
                    if entity == SELF =>
                {
                    if let Some(own) = own {
                        self.own_property(folder, own, property, line);
                    }
                }
                (Kind::Text, [Written::Text(entity), Written::Text(property), ..]) => {
                    self.shared_property(entity, property, line);
                }
                (Kind::Entity, [_, Written::Text(property), ..]) if function.name == SET => {
                    if let Some(own) = own {
                        self.state_of_others(own, property, line);
                    }
                }
                _ => {}
            }
        }
    }

    fn unknown_function(&mut self, folder: &str, call: &Call) {
        let name = &*call.function;
        let elsewhere = self.functions.iter();
        let elsewhere = elsewhere.filter(|(_, functions)| functions.contains_key(name));
        let elsewhere: Vec<&str> = elsewhere.map(|(folder, _)| *folder).collect();
        if !elsewhere.is_empty() {
            let message = format!(
                "only scripts in {} have a function {}, and not those in {folder}",
                elsewhere.join(" and "),
                quoted(name)
            );
            return self.found.add(call.line, message, || None);
        }
        let functions = &self.functions[folder];
        let message = format!("there is no function {}", quoted(name));
        self.found.add(call.line, message, || {
            let close = closest(name, functions.keys().copied())?;
            Some(format!("write {close}"))
        });
    }

    /// `entity_type` is that of the script.
    fn own_property(&mut self, folder: &str, entity_type: &EntityType, name: &str, line: usize) {
        let mut properties = entity_type.properties().iter().map(|p| &*p.name);
        if properties.clone().any(|property| property == name) {
            return;
        }
        let error = world::Error::UnknownProperty {
            type_name: entity_type.name().into(),
            property: name.into(),
        };
        let function = self.functions[folder].get(name);
        self.found.add(line, error.to_string(), || {
            let inputs = function.map(|function| &*function.inputs);
            if let Some([first, ..]) = inputs
                && first.kind == Kind::Entity
            {
                return Some(format!("use the function {name}"));
            }
            let close = closest(name, &mut properties)?;
            Some(format!("write {close:?}"))
        });
    }

    /// Nobody knows which entity a script changes here. But if only other types have this
    /// property, and all of them as state, it fails whichever it is.
    fn state_of_others(&mut self, own: &EntityType, name: &str, line: usize) {
        let has = |entity_type: &&EntityType| {
            let mut properties = entity_type.properties().iter();
            properties.any(|property| property.name == name)
        };
        let is_state = |entity_type: &&EntityType| {
            let mut properties = entity_type.properties().iter();
            properties.any(|p| p.name == name && p.role == Role::State)
        };
        let owners: Vec<&EntityType> = self.types.iter().filter(has).collect();
        // A script that is left out could have it too.
        let is_sure = self.shared.is_some() && !has(&own) && owners.iter().all(is_state);
        let Some(first) = owners.first().filter(|_| is_sure) else {
            return;
        };
        let names: Vec<String> = owners.iter().map(|owner| quoted(owner.name())).collect();
        let message = format!(
            "only the script of {} can change its state {}",
            names.join(" or "),
            quoted(name)
        );
        let fix = match first.script() {
            Some(_) => "`tell` a message that it hears with `told`, or make it a `property` there",
            None => "`activate` the entity instead, because this type is the engine's",
        };
        self.found.add(line, message, || Some(fix.into()));
    }

    /// Scripts can create entities with any name, so one that the map lacks may be right.
    fn shared_property(&mut self, entity: &str, name: &str, line: usize) {
        let Some(all) = &self.shared else {
            return;
        };
        let named = self.entities.get(entity);
        let (message, known) = match named {
            _ if !all.contains(name) => (format!("no type of entity shares {}", quoted(name)), all),
            Some(Named {
                type_name,
                shared: Some(shared),
            }) if !shared.contains(name) => {
                let (entity, type_name) = (quoted(entity), quoted(type_name));
                let name = quoted(name);
                let message = format!("{entity} is a {type_name}, which doesn't share {name}");
                (message, shared)
            }
            _ => return,
        };
        self.found.add(line, message, || {
            Some(match closest(name, known.iter().copied()) {
                Some(close) => format!("write {close:?}"),
                None => "share it in the script of its type, or read another one".into(),
            })
        });
    }
}

fn shared(entity_type: &EntityType) -> impl Iterator<Item = &str> {
    let properties = entity_type.properties().iter();
    properties.filter(|p| p.shared).map(|p| &*p.name)
}

/// The warnings so far.
#[derive(Default)]
struct Found {
    warnings: Vec<Error>,
    /// Those that are too many, and the file of the first.
    more: usize,
    more_in: String,
    file: String,
    /// What was said about this file. Once is enough for each name.
    said: HashSet<String>,
}

impl Found {
    fn begin(&mut self, file: &str) {
        self.file = file.into();
        self.said.clear();
    }

    /// Looks for a fix only if someone will see it, because that takes longer.
    fn add(&mut self, line: usize, message: String, fix: impl FnOnce() -> Option<String>) {
        if !self.said.insert(message.clone()) {
            return;
        }
        if self.warnings.len() < MAX_WARNINGS {
            self.warnings.push(Error {
                file: self.file.clone(),
                line: Some(line),
                message,
                fix: fix(),
            });
            return;
        }
        if self.more == 0 {
            self.more_in.clone_from(&self.file);
        }
        self.more += 1;
    }

    fn finish(mut self) -> Vec<Error> {
        if self.more > 0 {
            self.warnings.push(Error {
                file: self.more_in,
                line: None,
                message: format!(
                    "scripts have {} more wrong names, from this file on",
                    self.more
                ),
                fix: None,
            });
        }
        self.warnings
    }
}

fn quoted(name: &str) -> String {
    let short: String = name.chars().take(MAX_NAME).collect();
    format!("{short:?}")
}

/// The name that someone probably meant.
fn closest<'a>(name: &str, known: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let wrong: Vec<char> = name.chars().take(MAX_NAME + 1).collect();
    if wrong.len() > MAX_NAME {
        return None;
    }
    let most = (wrong.len() / 3).max(1);
    let near = known.filter(|known| known.len().abs_diff(name.len()) <= most);
    let near = near.map(|known| (mistakes_between(&wrong, known), known));
    let (mistakes, known) = near.min_by_key(|(mistakes, _)| *mistakes)?;
    (mistakes <= most).then_some(known)
}

/// How many letters are wrong, missing, too many, or swapped with the next one.
fn mistakes_between(a: &[char], b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut before = Vec::new();
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let wrong = last[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            let mut least = wrong.min(last[j] + 1).min(row[j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                least = least.min(before[j - 2] + 1);
            }
            row.push(least);
        }
        before = std::mem::replace(&mut last, row);
    }
    last[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A chest with `found`, which it shares, and with `uses`.
    fn types() -> EntityTypes {
        let chest = EntityType::new("chest", "Opens")
            .property("found", 0.0, "How many")
            .state("uses", 0.0, "How often")
            .shares("found")
            .with_script("scripts/chest.script");
        let lamp = EntityType::new("lamp", "Shines")
            .property("power", 1.0, "How bright")
            .shares("power")
            .with_script("scripts/lamp.script");
        let mut types = EntityTypes::default();
        for entity_type in [chest, lamp] {
            types.register(entity_type).unwrap();
        }
        types
    }

    fn text(text: &str) -> Written {
        Written::Text(text.into())
    }

    fn variable(name: &str) -> Written {
        Written::Variable(name.into())
    }

    /// Each call is on a line of its own.
    fn calls(calls: &[(&str, &[Written])]) -> Vec<Call> {
        let calls = calls
            .iter()
            .enumerate()
            .map(|(i, (function, inputs))| Call {
                function: (*function).into(),
                line: i + 1,
                inputs: inputs.to_vec(),
            });
        calls.collect()
    }

    /// Lines, messages and fixes.
    fn found(
        file: &str,
        calls: &[Call],
        map: Option<&str>,
        knows_all_types: bool,
    ) -> Vec<(Option<usize>, String, Option<String>)> {
        let (types, functions) = (types(), functions());
        let map = map.map(|lines| {
            let map = format!("isotope-map 1\nspawn at 0 0 0\n{lines}");
            map_text::parse(map.as_bytes()).unwrap()
        });
        let mut names = Names::new(&functions, &types, map.as_ref(), knows_all_types);
        let (folder, _) = file.split_once('/').unwrap();
        names.check(folder, file, calls);
        let found = names.found.finish().into_iter();
        found.map(|e| (e.line, e.message, e.fix)).collect()
    }

    fn warning(line: usize, message: &str, fix: &str) -> (Option<usize>, String, Option<String>) {
        let fix = (!fix.is_empty()).then(|| fix.into());
        (Some(line), message.into(), fix)
    }

    #[test]
    fn functions_that_do_not_exist_get_the_closest_name() {
        let calls = calls(&[
            ("show_text", &[]),
            ("show_txet", &[]),
            ("fly_to_the_moon", &[]),
            ("show_txet", &[]),
            ("draw_text", &[]),
        ]);
        assert_eq!(
            found("scripts/other.script", &calls, None, true),
            [
                warning(2, "there is no function \"show_txet\"", "write show_text"),
                warning(3, "there is no function \"fly_to_the_moon\"", ""),
                warning(
                    5,
                    "only scripts in view-scripts have a function \"draw_text\", and not those \
                     in scripts",
                    ""
                ),
            ]
        );
    }

    #[test]
    fn a_script_can_only_use_properties_that_its_own_type_has() {
        let calls = calls(&[
            ("get", &[variable("self"), text("found")]),
            ("get", &[variable("self"), text("fuond")]),
            ("set", &[variable("self"), text("uses"), Written::Other]),
            ("set", &[variable("self"), text("use"), Written::Other]),
            ("activate_links", &[variable("self"), text("targets")]),
            ("get", &[variable("self"), text("name")]),
            // Nobody knows what these are.
            ("get", &[variable("other"), text("fuond")]),
            ("get", &[variable("self"), variable("fuond")]),
            ("get", &[Written::Other, text("fuond")]),
            ("get", &[variable("self")]),
        ]);
        let found_in = |file| found(file, &calls, None, true);
        assert_eq!(
            found_in("scripts/chest.script"),
            [
                warning(2, "\"chest\" has no property \"fuond\"", "write \"found\""),
                warning(4, "\"chest\" has no property \"use\"", "write \"uses\""),
                warning(5, "\"chest\" has no property \"targets\"", ""),
                warning(
                    6,
                    "\"chest\" has no property \"name\"",
                    "use the function name"
                ),
            ]
        );
        // It defines no type, or one of the project has replaced it.
        assert_eq!(found_in("scripts/other.script"), []);
    }

    #[test]
    fn state_that_only_other_types_have_cannot_be_set() {
        let other = || variable("other");
        let calls = calls(&[
            ("set", &[other(), text("uses"), Written::Other]),
            ("set", &[Written::Other, text("uses"), Written::Other]),
            // A map can choose these, so every script can change them.
            ("set", &[other(), text("found"), Written::Other]),
            ("set", &[other(), text("power"), Written::Other]),
            // Nobody knows what these are, and reading is always allowed.
            ("set", &[other(), variable("uses"), Written::Other]),
            ("set", &[other(), text("unknown"), Written::Other]),
            ("get", &[other(), text("uses")]),
        ]);
        let message = "only the script of \"chest\" can change its state \"uses\"";
        let fix = "`tell` a message that it hears with `told`, or make it a `property` there";
        let file = "scripts/lamp.script";
        assert_eq!(found(file, &calls, None, true), [warning(1, message, fix)]);
        // The other entity may be a chest too, or of a type in a script that is left out.
        assert_eq!(found("scripts/chest.script", &calls, None, true), []);
        assert_eq!(found(file, &calls, None, false), []);
        // A file without a type of its own is not known well enough.
        assert_eq!(found("scripts/other.script", &calls, None, true), []);
    }

    #[test]
    fn view_scripts_can_only_read_what_is_shared() {
        let read = |entity: &str, property: &str| [text(entity), text(property)];
        let calls = calls(&[
            ("shared_value", &read("vault", "found")),
            ("shared_value", &read("vault", "fuond")),
            ("shared_value", &read("vault", "uses")),
            ("shared_value", &read("vault", "power")),
            ("shared_value", &read("new", "power")),
            ("shared_value", &read("strange", "power")),
            ("shared_value", &read("both", "power")),
            ("shared_value", &[variable("vault"), text("uses")]),
        ]);
        let share = "share it in the script of its type, or read another one";
        let nowhere = [
            warning(2, "no type of entity shares \"fuond\"", "write \"found\""),
            warning(3, "no type of entity shares \"uses\"", share),
        ];
        let file = "view-scripts/hud.script";
        assert_eq!(found(file, &calls, None, true), nowhere);

        let map = "entity chest  name vault\nentity unknown  name strange\n\
                   entity chest  name both\nentity lamp  name both\nentity lamp";
        let on_map = "\"vault\" is a \"chest\", which doesn't share \"power\"";
        let [first, second] = nowhere;
        assert_eq!(
            found(file, &calls, Some(map), true),
            [first, second, warning(4, on_map, share)]
        );
        // A script that can't be loaded may share them.
        assert_eq!(found(file, &calls, Some(map), false), []);
    }

    #[test]
    fn too_many_are_counted() {
        let names: Vec<String> = (0..50_000).map(|i| format!("wrong_{i}")).collect();
        let calls: Vec<_> = names.iter().map(|name| (&**name, &[][..])).collect();
        let found = found("item-scripts/a.script", &self::calls(&calls), None, true);
        assert_eq!(found.len(), MAX_WARNINGS + 1);
        let more = "scripts have 49980 more wrong names, from this file on";
        assert_eq!(found[MAX_WARNINGS], (None, more.into(), None));
    }

    #[test]
    fn a_huge_name_is_shortened() {
        let huge = "é".repeat(100_000);
        let calls = calls(&[(&*huge, &[])]);
        let found = found("scripts/a.script", &calls, None, true);
        assert!(found[0].1.len() < 200 && found[0].2.is_none());
    }

    #[test]
    fn only_a_similar_name_is_close() {
        let known = || ["found", "foundry", "use"].into_iter();
        for (name, close) in [
            ("fond", Some("found")),
            ("founndry", Some("foundry")),
            ("us", Some("use")),
            ("uesr", None),
            ("", None),
            ("name", None),
        ] {
            assert_eq!(closest(name, known()), close, "{name}");
        }
    }
}
