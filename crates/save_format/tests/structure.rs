// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Writes `docs/save-structure.md`, and refuses changes after which old files would mean
//! something else.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::{Path, PathBuf};

use save_format::{Described, FORMAT, Field, Form, Structure};

const UPDATE: &str = "UPDATE_DOCS=1 cargo test -p save_format";

const START: &str = "\
What is in the file of a [saved game](saves.md), for whoever wants to read one with another \
program or changes what it holds. This page is made from the code: \
`UPDATE_DOCS=1 cargo test -p save_format` writes it.

[Info](#info) is what a list of saved games shows, and [State](#state) is the game itself. \
Each is a value in [CBOR](https://www.rfc-editor.org/rfc/rfc8949), with a text as the name of \
everything in it. `crates/saves/src/file.rs` describes what is around them in the file, such \
as the format number and the checksums.

- **Units:** lengths are in metres, angles in radians, and times in ticks, of which 60 make a \
second. A time at which something happened counts from the beginning of the map. Speeds of \
what moves by itself are for one tick, and all others for one second. Where it is different, \
the description says so.
- **Three numbers** for a place or a direction go east, north and up. Four for a turn are a \
quaternion, with the real part last.
- **Numbers** that don't have to be whole are always floating point numbers of 2, 4 or 8 \
bytes, and can be infinite.
- **Left out:** a value that equals what is under \"Without it\" is not in the file. One that \
is required always is. Names that nobody knows are skipped.
- **Entities** are numbers: the position in the list of entities in [State](#state), from 0. \
A number beyond the list is an entity that was removed.
- **Players** are the position in the list of players, from 0, or the text `\"left\"` for \
someone who doesn't play any more.
- **A choice** is a map with one name and its value, such as `{\"place\": [1.0, 2.0, 0.5]}` \
for a [Carrier](#carrier). One of several words is only a text.
";

fn path(file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(file)
}

fn read(file: &str) -> String {
    let text = std::fs::read_to_string(path(file)).unwrap_or_default();
    text.replace("\r\n", "\n")
}

fn is_update() -> bool {
    std::env::var_os("UPDATE_DOCS").is_some()
}

#[test]
fn the_page_about_the_structure_is_up_to_date() {
    let file = "../../docs/save-structure.md";
    let page = page(&Structure::of_files());
    if is_update() {
        std::fs::write(path(file), &page).unwrap();
    }
    assert!(read(file) == page, "run {UPDATE}");
}

#[test]
fn everything_in_a_file_has_a_description() {
    let is_empty = |about: &[&str]| about.iter().all(|line| line.trim().is_empty());
    for part in Structure::of_files().parts {
        assert!(!is_empty(part.about), "{}", part.name);
        for field in part.fields {
            assert!(!is_empty(field.about), "{}, {}", part.name, field.name);
        }
    }
}

fn page(structure: &Structure) -> String {
    let mut page = format!("# Structure of a saved game\n\n{START}");
    let names: BTreeSet<_> = structure.parts.iter().map(|part| part.name).collect();
    for part in &structure.parts {
        add_part(part, &names, &mut page);
    }
    page
}

fn add_part(part: &Described, names: &BTreeSet<&str>, out: &mut String) {
    let _ = write!(out, "\n## {}\n\n{}", part.name, text(part.about));
    out.push_str(match part.form {
        Form::Record => {
            "\n\n| Name | Kind | Without it | Description |\n| --- | --- | --- | --- |\n"
        }
        Form::Choice => " One of these:\n\n| Name | Kind | Description |\n| --- | --- | --- |\n",
        Form::Word => " One of these words:\n\n| Word | Description |\n| --- | --- |\n",
    });
    for field in &part.fields {
        let (name, kind, about) = (
            field.name,
            with_links(&field.kind, names),
            text(field.about),
        );
        let _ = match part.form {
            Form::Record => writeln!(out, "| `{name}` | {kind} | {} | {about} |", without(field)),
            Form::Choice => writeln!(out, "| `{name}` | {kind} | {about} |"),
            Form::Word => writeln!(out, "| `{name}` | {about} |"),
        };
    }
    if !part.retired.is_empty() {
        let names = part.retired.join("`, `");
        let _ = writeln!(out, "\nOnly older versions wrote these: `{names}`.");
    }
}

fn without(field: &Field) -> String {
    let default = field.default.as_ref();
    default.map_or("required".into(), |default| format!("`{default}`"))
}

fn text(about: &[&str]) -> String {
    let lines: Vec<_> = about.iter().map(|line| line.trim()).collect();
    lines.join(" ").replace('|', "\\|")
}

/// Names of parts in a kind go to their sections.
fn with_links(kind: &str, names: &BTreeSet<&str>) -> String {
    let words = kind.split_inclusive(|c: char| !c.is_alphanumeric());
    let linked = words.map(|word| {
        let name = word.trim_end_matches(|c: char| !c.is_alphanumeric());
        match names.contains(name) {
            true => {
                let (anchor, rest) = (name.to_lowercase(), &word[name.len()..]);
                format!("[{name}](#{anchor}){rest}")
            }
            false => word.into(),
        }
    });
    linked.collect()
}

#[test]
fn files_keep_their_structure() {
    let now = Structure::of_files().lines();
    match compare(&read("structure.txt"), &now, is_update()) {
        Ok(()) if is_update() => std::fs::write(path("structure.txt"), now).unwrap(),
        Ok(()) => {}
        Err(why) => panic!("{why}"),
    }
}

/// Whether the structure in the code may replace the one in `structure.txt`, or else what to
/// do. Without an update, both have to be the same.
fn compare(before: &str, now: &str, is_update: bool) -> Result<(), String> {
    if before == now {
        return Ok(());
    }
    let wrong = changes(before, now);
    match wrong.is_empty() {
        true if is_update => Ok(()),
        true => Err(format!(
            "crates/save_format/structure.txt is out of date: run {UPDATE}"
        )),
        false => Err(format!(
            "Saved games from before would be read wrongly:\n- {}\n\n\
             Give a new value a default. Name one that nobody needs any more after `retired`. \
             For everything else, raise FORMAT in crates/save_format/src/lib.rs by one and add \
             a Step. \"Change what a saved game holds\" in AGENTS.md explains it.\n\
             If nobody but your branch ever had what was before, first take \
             crates/save_format/structure.txt back from `main`.",
            wrong.join("\n- ")
        )),
    }
}

const RETIRED: &str = "retired";

/// The lines of `structure.txt`.
#[derive(Default)]
struct Lines<'a> {
    format: u32,
    /// By its part and name, what the rest of the line says.
    values: BTreeMap<&'a str, &'a str>,
    parts: BTreeSet<&'a str>,
}

/// The name of the part that a line is about.
fn part_of(name: &str) -> &str {
    name.split(['.', ' ']).next().unwrap_or_default()
}

fn parse(text: &str) -> Result<Lines<'_>, String> {
    let mut lines = text.lines();
    let first = lines.next().unwrap_or_default();
    let format = first.strip_prefix("format ").and_then(|n| n.parse().ok());
    let format = format.ok_or("the first line has no format number: take the file from `main`")?;
    let mut all = Lines {
        format,
        ..Lines::default()
    };
    for line in lines {
        let (name, rest) = match line.strip_suffix(" is retired") {
            Some(name) => (name, RETIRED),
            None => line.split_once(": ").unwrap_or((line, "")),
        };
        if !name.contains('.') && !name.contains(" can be ") {
            return Err(format!("nobody understands the line {line:?}"));
        }
        if all.values.insert(name, rest).is_some() {
            return Err(format!("{name} is there twice"));
        }
        all.parts.insert(part_of(name));
    }
    Ok(all)
}

/// Every change that old files don't allow.
fn changes(before: &str, now: &str) -> Vec<String> {
    let (before, now) = match (parse(before), parse(now)) {
        (Ok(before), Ok(now)) => (before, now),
        (Err(why), _) => return vec![format!("before: {why}")],
        (_, Err(why)) => return vec![format!("now: {why}")],
    };
    if now.format != before.format {
        // A step deals with everything.
        if before.format.checked_add(1) == Some(now.format) {
            return Vec::new();
        }
        let (before, now) = (before.format, now.format);
        return vec![format!(
            "the format number goes from {before} to {now}, but it only ever rises by one"
        )];
    }
    let mut wrong = Vec::new();
    for (name, was) in &before.values {
        match now.values.get(name) {
            Some(is) if is == was => {}
            Some(&RETIRED) => {}
            // Nothing refers to the part any more, and what did is retired itself.
            None if !now.parts.contains(part_of(name)) => {}
            _ if *was == RETIRED => wrong.push(format!("{name} has to stay retired")),
            None => wrong.push(format!("{name} is gone")),
            Some(is) => wrong.push(format!("{name} was \"{was}\" and is now \"{is}\"")),
        }
    }
    for (name, is) in &now.values {
        // In a new part it may be required, because no old file has that part.
        let is_new = !before.values.contains_key(name) && before.parts.contains(part_of(name));
        let is_record = !name.contains(" can be ");
        if is_new && is_record && *is != RETIRED && !is.contains(" = ") {
            wrong.push(format!("{name} is new and has no default"));
        }
    }
    wrong
}

/// Made up, with everything that a structure can have.
const BEFORE: &str = "\
format 7
Bell.sound: Sound, or null = null
Bell.tone: whole number up to 255
Bell.weight is retired
Carrier can be \"player\": player
Ring can be \"once\"
Room.bells: list of Bell = []
Room.carrier: Carrier
Room.ring: Ring = \"once\"
Sound.name: text
Sound.volume: number = 1.0
";

/// The reasons against this, after replacing what is in the first of each pair.
fn after(replaced: &[(&str, &str)]) -> Vec<String> {
    let mut now = BEFORE.to_string();
    for (old, new) in replaced {
        assert!(now.contains(old), "{old}");
        now = now.replace(old, new);
    }
    changes(BEFORE, &now)
}

#[test]
fn what_old_files_allow_can_change() {
    let allowed: [&[(&str, &str)]; 7] = [
        &[],
        // A new value with a default.
        &[("Bell.tone", "Bell.size: number = 1.0\nBell.tone")],
        // A retired value.
        &[("Bell.tone: whole number up to 255", "Bell.tone is retired")],
        // A new alternative with a part of its own, and a new word.
        &[
            (
                "Carrier can",
                "Carrier can be \"cart\": Cart\nCart.wheels: number\nCarrier can",
            ),
            ("Ring can", "Ring can be \"twice\"\nRing can"),
        ],
        // A name that nobody had yet can be retired from the start.
        &[("Bell.weight", "Bell.age is retired\nBell.weight")],
        // A whole part goes with the value that had it.
        &[
            ("Bell.sound: Sound, or null = null", "Bell.sound is retired"),
            ("Sound.name: text\n", ""),
            ("Sound.volume: number = 1.0\n", ""),
        ],
        // Everything can change with a step.
        &[
            ("format 7", "format 8"),
            ("Bell.weight is retired\n", ""),
            ("Room.carrier: Carrier\n", "Room.owner: text\n"),
        ],
    ];
    for replaced in allowed {
        assert_eq!(after(replaced), [""; 0], "{replaced:?}");
    }
}

#[test]
fn what_old_files_do_not_allow_is_refused() {
    let refused = [
        (
            "Bell.tone",
            "Bell.size: number\nBell.tone",
            "Bell.size is new and has no default",
        ),
        (
            "Bell.tone: whole number up to 255\n",
            "",
            "Bell.tone is gone",
        ),
        (
            "Bell.weight is retired\n",
            "",
            "Bell.weight has to stay retired",
        ),
        (
            "Bell.weight is retired",
            "Bell.weight: number = 1.0",
            "Bell.weight has to stay retired",
        ),
        (
            "up to 255",
            "up to 65535",
            "Bell.tone was \"whole number up to 255\" and is now \"whole number up to 65535\"",
        ),
        (
            "= 1.0",
            "= 0.5",
            "Sound.volume was \"number = 1.0\" and is now \"number = 0.5\"",
        ),
        (
            ": number = 1.0",
            ": number",
            "Sound.volume was \"number = 1.0\" and is now \"number\"",
        ),
        (
            "\"player\": player",
            "\"player\": text",
            "Carrier can be \"player\" was \"player\" and is now \"text\"",
        ),
        (
            "be \"player\"",
            "be \"person\"",
            "Carrier can be \"player\" is gone",
        ),
        (
            "be \"once\"",
            "be \"one time\"",
            "Ring can be \"once\" is gone",
        ),
        (
            "format 7",
            "format 6",
            "the format number goes from 7 to 6, but it only ever rises by one",
        ),
        (
            "format 7",
            "format 9",
            "the format number goes from 7 to 9, but it only ever rises by one",
        ),
        (
            "Bell.weight is retired",
            "Bell.weight is retired\nBell.weight: number = 1.0",
            "now: Bell.weight is there twice",
        ),
    ];
    for (old, new, why) in refused {
        assert_eq!(after(&[(old, new)]), [why], "{new}");
    }
}

#[test]
fn a_damaged_list_allows_nothing() {
    for before in ["", "format x\n", "format 7\n<<<<<<< HEAD\n"] {
        assert_eq!(changes(before, BEFORE).len(), 1, "{before}");
        assert!(compare(before, BEFORE, true).is_err(), "{before}");
    }
}

#[test]
fn an_update_writes_only_what_is_allowed() {
    let good = BEFORE.replace("Bell.tone", "Bell.size: number = 1.0\nBell.tone");
    assert_eq!(compare(BEFORE, BEFORE, false), Ok(()));
    assert_eq!(compare(BEFORE, &good, true), Ok(()));
    let error = compare(BEFORE, &good, false).unwrap_err();
    assert!(error.contains(UPDATE), "{error}");
    let bad = good.replace(" = 1.0", "");
    for is_update in [false, true] {
        let error = compare(BEFORE, &bad, is_update).unwrap_err();
        assert!(error.contains("- Bell.size is new"), "{error}");
        assert!(error.contains("add a Step"), "{error}");
    }
}

/// So that no rule above is about lines that the code never makes.
#[test]
fn the_lines_of_the_code_are_understood() {
    let now = Structure::of_files().lines();
    let lines = parse(&now).unwrap();
    assert_eq!(lines.format, FORMAT);
    assert_eq!(lines.values.len() + 1, now.lines().count());
    assert_eq!(lines.values["State.entities"], "list of Entity = []");
    assert_eq!(lines.values["Motion can be \"line\""], "Line");
    assert_eq!(lines.values["Faces can be \"sides\""], "");
}
