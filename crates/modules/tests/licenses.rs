// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Collects the license texts of everything a program contains. Each program
//! has its `licenses.txt` built in, so a build needs no tool for them.

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::process::Command;

const PROGRAMS: [&str; 3] = ["isotope_editor", "isotope_game", "isotope_server"];

const SYSTEMS: [&str; 3] = [
    "x86_64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
    "aarch64-apple-darwin",
];

/// What a program under the MIT License may contain, if it includes the text.
/// Where a library offers several, the first of these is taken.
const ALLOWED: &[&str] = &[
    "MIT",
    "MIT-0",
    "0BSD",
    "ISC",
    "Zlib",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "Unicode-3.0",
    "Unlicense",
    "CC0-1.0",
    "BSL-1.0",
    "Apache-2.0 WITH LLVM-exception",
    "Apache-2.0",
];

/// What the names of files call these licenses, longer words first.
const FILE_NAMES: &[(&str, &str)] = &[
    ("UNLICENSE", "Unlicense"),
    ("APACHE", "Apache-2.0"),
    ("ZLIB", "Zlib"),
    ("0BSD", "0BSD"),
    ("BSD", "BSD-2-Clause"),
    ("CC0", "CC0-1.0"),
    ("MIT", "MIT"),
];

/// What is not a library from crates.io: its name, its text in `crates`, and
/// the crate that includes it.
const OTHERS: &[(&str, &str, &str)] = &[
    ("Isotope", "../LICENSE", "modules"),
    ("Noto Sans and Noto Sans Arabic", "ui/fonts/OFL.txt", "ui"),
    (
        "JetBrains Mono",
        "ui_egui/fonts/JetBrainsMono-OFL.txt",
        "ui_egui",
    ),
    ("Lucide icons", "ui_egui/fonts/LICENSE.txt", "ui_egui"),
    (
        "Rust standard library",
        "modules/tests/licenses/rust-standard-library.txt",
        "modules",
    ),
    (
        "Wayland protocol files",
        "modules/tests/licenses/wayland-protocol-files.txt",
        "platform_winit",
    ),
    (
        "Khronos EGL registry",
        "modules/tests/licenses/egl-registry.txt",
        "render_gl",
    ),
];

/// The text of BSL-1.0, which names nobody. Some libraries come without it.
const BOOST: &str = include_str!("licenses/boost.txt");

const UPDATE: &str = "UPDATE_DOCS=1 cargo test -p modules --test licenses -- --include-ignored";

/// Name and version.
type Id = (String, String);

/// The libraries of all programs, and what each of them contains.
#[derive(Default)]
struct Libraries {
    packages: BTreeMap<Id, Value>,
    contents: BTreeMap<Id, BTreeSet<Id>>,
}

fn cargo(args: &[&str]) -> String {
    let out = Command::new(env!("CARGO")).args(args).output().unwrap();
    let problem = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "cargo {args:?} failed: {problem}");
    String::from_utf8(out.stdout).unwrap()
}

fn id(package: &Value) -> Id {
    let text = |name: &str| package[name].as_str().unwrap().to_string();
    (text("name"), text("version"))
}

impl Libraries {
    fn read() -> Self {
        let mut libraries = Self::default();
        for system in SYSTEMS {
            let metadata = cargo(&[
                "metadata",
                "--locked",
                "--format-version=1",
                "--filter-platform",
                system,
            ]);
            libraries.add_packages(&serde_json::from_str(&metadata).unwrap());
            // Metadata also has what only tests or other features need.
            let mut args = vec!["tree", "--locked", "--target", system];
            args.extend(["--edges=normal,no-proc-macro", "--prefix=depth"]);
            args.extend(PROGRAMS.iter().flat_map(|program| ["-p", *program]));
            libraries.add_tree(&cargo(&args));
        }
        libraries
    }

    fn add_packages(&mut self, metadata: &Value) {
        let mut ids = BTreeMap::new();
        for package in metadata["packages"].as_array().unwrap() {
            ids.insert(package["id"].as_str().unwrap(), id(package));
            self.packages.insert(id(package), package.clone());
        }
        // Crates such as `luau0-src` are only needed to build, but bring C or
        // C++ that ends up in the program.
        for node in metadata["resolve"]["nodes"].as_array().unwrap() {
            for dependency in node["deps"].as_array().unwrap() {
                let own = &ids[dependency["pkg"].as_str().unwrap()];
                let mut kinds = dependency["dep_kinds"].as_array().unwrap().iter();
                if own.0.ends_with("-src") && kinds.any(|kind| kind["kind"] == "build") {
                    let user = ids[node["id"].as_str().unwrap()].clone();
                    self.contents.entry(user).or_default().insert(own.clone());
                }
            }
        }
    }

    /// Each line is a depth and a package, such as `2glam v0.30.10`.
    fn add_tree(&mut self, tree: &str) {
        let mut parents: Vec<Id> = Vec::new();
        for line in tree.lines().filter(|line| !line.is_empty()) {
            let digits = line.find(|c: char| !c.is_ascii_digit()).unwrap();
            let mut words = line[digits..].split(' ');
            let name = words.next().unwrap().to_string();
            let version = words.next().unwrap().trim_start_matches('v').to_string();
            parents.truncate(line[..digits].parse().unwrap());
            if let Some(parent) = parents.last() {
                let contents = self.contents.entry(parent.clone()).or_default();
                contents.insert((name.clone(), version.clone()));
            }
            parents.push((name, version));
        }
    }

    fn of_program(&self, program: &str) -> Vec<&Value> {
        let mut found = BTreeSet::new();
        let mut left: Vec<_> = self.packages.keys().filter(|id| id.0 == program).collect();
        assert_eq!(left.len(), 1, "{program}");
        while let Some(id) = left.pop() {
            if found.insert(id) {
                left.extend(self.contents.get(id).into_iter().flatten());
            }
        }
        found.iter().map(|id| &self.packages[*id]).collect()
    }
}

/// Splits at a word that is not inside brackets.
fn split<'a>(expression: &'a str, word: &str) -> Vec<&'a str> {
    let (mut parts, mut depth, mut start) = (Vec::new(), 0, 0);
    for (at, c) in expression.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth == 0 && at >= start && expression[at..].starts_with(word) => {
                parts.push(&expression[start..at]);
                start = at + word.len();
            }
            _ => {}
        }
    }
    parts.push(&expression[start..]);
    parts
}

/// The licenses to follow, as places in `ALLOWED`, or none if some part has no
/// license that is allowed.
fn choose(expression: &str) -> Option<Vec<usize>> {
    let expression = expression.trim();
    for or in [" OR ", "/"] {
        let choices = split(expression, or);
        if choices.len() > 1 {
            return choices.into_iter().filter_map(choose).min();
        }
    }
    let parts = split(expression, " AND ");
    if parts.len() > 1 {
        let parts: Option<Vec<_>> = parts.into_iter().map(choose).collect();
        return Some(parts?.concat());
    }
    let inner = expression.strip_prefix('(');
    if let Some(inner) = inner.and_then(|inner| inner.strip_suffix(')')) {
        return choose(inner);
    }
    let place = ALLOWED.iter().position(|allowed| *allowed == expression)?;
    Some(vec![place])
}

/// Whether a file is the text of a license that the library offers, but that
/// was not chosen.
fn is_other_choice(file: &str, expression: &str, chosen: &[usize]) -> bool {
    let file = file.to_uppercase();
    let named = FILE_NAMES.iter().find(|(word, _)| file.contains(word));
    named.is_some_and(|(_, license)| {
        expression.contains(license) && !chosen.iter().any(|place| ALLOWED[*place] == *license)
    })
}

/// Files with a license or a notice, also of code that a library copied.
fn license_files(folder: &Path, found: &mut Vec<std::path::PathBuf>) {
    let names = ["licen", "unlicense", "copying", "copyright", "notice"];
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_lowercase();
        if path.is_dir() {
            license_files(&path, found);
        } else if names.iter().any(|start| name.starts_with(start)) && !name.ends_with(".rs") {
            found.push(path);
        }
    }
}

/// Without what looks different on other systems or in a terminal.
fn clean(text: &str) -> String {
    let text = text.replace('\t', "    ").replace('\u{c}', "");
    let lines: Vec<_> = text.lines().map(str::trim_end).collect();
    lines.join("\n").trim_matches('\n').to_string()
}

/// The texts that a library asks for, or what is wrong with it.
fn texts(package: &Value) -> Result<Vec<String>, String> {
    let (name, version) = id(package);
    let license = package["license"].as_str().unwrap_or("none that it names");
    let Some(chosen) = choose(license) else {
        return Err(format!(
            "{name} {version} has a license that is not allowed: {license}. Use another library. \
             If this license does fit a program under MIT, add it to ALLOWED in \
             crates/modules/tests/licenses.rs"
        ));
    };
    let folder = Path::new(package["manifest_path"].as_str().unwrap()).parent();
    let mut files = Vec::new();
    license_files(folder.unwrap(), &mut files);
    files.sort();
    files.retain(|file| {
        let file = file.file_name().unwrap().to_string_lossy();
        !is_other_choice(&file, license, &chosen)
    });
    if !files.is_empty() {
        let read = |file| clean(&String::from_utf8_lossy(&fs::read(file).unwrap()));
        return Ok(files.into_iter().map(read).collect());
    }
    if chosen.iter().all(|place| ALLOWED[*place] == "BSL-1.0") {
        return Ok(vec![clean(BOOST)]);
    }
    if chosen.iter().any(|place| ALLOWED[*place] != "MIT") {
        return Err(format!(
            "{name} {version} comes without the text of its license, {license}. Add the text in \
             crates/modules/tests/licenses.rs"
        ));
    }
    let authors = package["authors"].as_array().unwrap().iter();
    let authors: Vec<_> = authors.map(|author| author.as_str().unwrap()).collect();
    let mut holders = format!("the authors of {name}");
    if !authors.is_empty() {
        write!(holders, ": {}", authors.join(", ")).unwrap();
    }
    let ours = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../LICENSE")).unwrap();
    let (_, terms) = ours.split_once("Permission is hereby").unwrap();
    Ok(vec![clean(&format!(
        "MIT License\n\nCopyright (c) {holders}\n\nPermission is hereby{terms}"
    ))])
}

/// Everything that `licenses.txt` of a program should hold.
fn document(packages: &[&Value]) -> Result<String, String> {
    let mut users: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut problems = Vec::new();
    // Only crates from this repository have no source.
    let (own, libraries): (Vec<&Value>, Vec<_>) =
        packages.iter().partition(|p| p["source"].is_null());
    for package in libraries {
        match texts(package) {
            Ok(texts) => {
                for text in texts {
                    users.entry(text).or_default().insert(id(package).0);
                }
            }
            Err(problem) => problems.push(problem),
        }
    }
    if !problems.is_empty() {
        return Err(problems.join("\n"));
    }
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut entries = Vec::new();
    for (name, file, user) in OTHERS {
        if own.iter().any(|package| package["name"] == *user) {
            let text = clean(&fs::read_to_string(crates.join(file)).unwrap());
            entries.push((name.to_string(), text));
        }
    }
    let users = users.into_iter();
    let mut users: Vec<_> = users.map(|(text, names)| (names, text)).collect();
    users.sort();
    entries.extend(users.into_iter().map(|(names, text)| {
        let names: Vec<_> = names.into_iter().collect();
        (names.join(", "), text)
    }));
    let mut document = "The licenses of this program and of what it contains, on any system. Each \
        text follows the names of what it belongs to.\n"
        .to_string();
    for (names, text) in entries {
        let line = "=".repeat(80);
        write!(document, "\n{line}\n{names}\n{line}\n\n{text}\n").unwrap();
    }
    Ok(document)
}

#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "downloads the libraries of every system, so CI checks it only on Linux"
)]
fn every_program_has_the_licenses_of_what_it_contains() {
    let libraries = Libraries::read();
    for program in PROGRAMS {
        let document = document(&libraries.of_program(program));
        let document = document.unwrap_or_else(|problems| panic!("\n{problems}"));
        let path = format!("{}/../{program}/licenses.txt", env!("CARGO_MANIFEST_DIR"));
        if std::env::var_os("UPDATE_DOCS").is_some() {
            fs::write(&path, &document).unwrap();
        }
        let written = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
        // Not `assert_eq!`, which would print both.
        assert!(
            written == document,
            "the libraries changed, so crates/{program}/licenses.txt is out of date. Run {UPDATE}"
        );
    }
}

#[test]
fn a_license_is_chosen_only_if_every_part_is_allowed() {
    let names = |expression| {
        let chosen = choose(expression)?;
        Some(chosen.iter().map(|at| ALLOWED[*at]).collect::<Vec<_>>())
    };
    for (expression, expected) in [
        ("MIT", &["MIT"][..]),
        ("Apache-2.0 OR MIT", &["MIT"]),
        ("Unlicense/MIT", &["MIT"]),
        ("GPL-3.0-only OR Zlib", &["Zlib"]),
        ("Apache-2.0 AND ISC", &["Apache-2.0", "ISC"]),
        (
            "(MIT OR Apache-2.0) AND Unicode-3.0",
            &["MIT", "Unicode-3.0"],
        ),
    ] {
        assert_eq!(names(expression).as_deref(), Some(expected), "{expression}");
    }
    for expression in [
        "GPL-3.0-only",
        "MIT AND GPL-3.0-only",
        "(MIT OR Apache-2.0) AND MPL-2.0",
        "LGPL-2.1-or-later OR MPL-2.0",
        "",
    ] {
        assert_eq!(names(expression), None, "{expression}");
    }
}

#[test]
fn a_library_that_does_not_fit_is_reported() {
    let library = |license: Value| {
        serde_json::json!({
            "name": "new", "version": "1.0.0", "license": license, "source": "registry",
            "manifest_path": concat!(env!("CARGO_MANIFEST_DIR"), "/src/Cargo.toml"),
            "authors": ["Ada"],
        })
    };
    for (license, reason) in [
        ("GPL-3.0-only".into(), "not allowed: GPL-3.0-only"),
        (Value::Null, "not allowed: none"),
        ("Zlib".into(), "without the text"),
    ] {
        let error = document(&[&library(license)]).unwrap_err();
        assert!(error.contains("new 1.0.0"), "{error}");
        assert!(error.contains(reason), "{error}");
    }
    let fits = document(&[&library("MIT".into())]).unwrap();
    assert!(fits.contains("Copyright (c) the authors of new: Ada\n"));
}
