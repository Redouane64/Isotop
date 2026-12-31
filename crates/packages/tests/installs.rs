// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Packages in a project, without the checks that the commands add.

use assets::{Folder, Name, Source};
use packages::{Change, Package, build, installed};
use project::{Error, FolderName, Project};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

const SCRIPTS: &[&str] = &["script"];

/// An empty folder that is deleted afterwards, with a project `game` in it.
struct Temp(PathBuf);

impl Temp {
    fn new(test: &str) -> Self {
        let name = format!("isotope-installs-{}-{test}", std::process::id());
        let temp = Self(std::env::temp_dir().join(name));
        temp.write("game/isotope.toml", settings("Game", "1.0.0", ""));
        temp.write("game/maps/start.map", "own");
        temp
    }

    fn write(&self, name: &str, bytes: impl AsRef<[u8]>) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap()
    }

    /// Builds a package with a start map and these files.
    fn package(&self, name: &str, version: &str, needs: &str, files: &[(&str, &str)]) -> Arc<[u8]> {
        let folder = format!("{name}-{version}");
        self.write(
            &format!("{folder}/isotope.toml"),
            settings(name, version, needs),
        );
        self.write(&format!("{folder}/maps/start.map"), name);
        for (file, content) in files {
            self.write(&format!("{folder}/{file}"), content);
        }
        let built = build(&self.0.join(&folder), SCRIPTS).unwrap();
        fs::remove_dir_all(self.0.join(folder)).unwrap();
        built.bytes.into()
    }

    fn install(&self, package: &Arc<[u8]>) -> Result<Option<String>, Error> {
        let project = Folder::open(&self.0.join("game")).unwrap();
        let mut change = Change::new(&project)?;
        let new = Package::from_bytes(package.clone(), SCRIPTS)?;
        let name = new.description.name.clone();
        let (replaced, _) = change.check(new, package, SCRIPTS)?;
        change.install(&name, package.clone())?;
        Ok(replaced.map(|version| version.to_string()))
    }

    fn remove(&self, name: &str) -> Vec<String> {
        let project = Folder::open(&self.0.join("game")).unwrap();
        let change = Change::new(&project).unwrap();
        let name = FolderName::new(name).unwrap();
        let (_, needing) = change.without(&name, SCRIPTS).unwrap();
        change.remove(&name).unwrap();
        needing.iter().map(|name| name.to_string()).collect()
    }

    fn open(&self) -> Result<Project, Error> {
        packages::open(&self.0.join("game"), &[], SCRIPTS)
    }

    /// Why the project does not open.
    fn refusal(&self) -> Error {
        match self.open() {
            Ok(_) => panic!("it opened"),
            Err(error) => error,
        }
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn settings(name: &str, version: &str, needs: &str) -> String {
    format!(
        "format = 1\nname = \"{name}\"\nversion = \"{version}\"\nauthor = \"Ada\"\n\
         license = \"MIT\"\nengine = \"0.1.0\"\nstart_map = \"maps/start.map\"\n{needs}"
    )
}

fn read(project: &Project, name: &str) -> String {
    let bytes = project.files().read(&Name::new(name).unwrap(), 1000);
    String::from_utf8(bytes.unwrap()).unwrap()
}

#[test]
fn the_files_of_a_package_belong_to_the_project_which_wins() {
    let temp = Temp::new("wins");
    let before = temp.read("game/isotope.toml");
    let files = [
        ("scripts/a.script", "theirs"),
        ("scripts/b.script", "theirs"),
    ];
    temp.write("game/scripts/b.script", "own");
    let wood = temp.package("wood", "1.0.0", "", &files);
    assert_eq!(temp.install(&wood).unwrap(), None);

    let project = temp.open().unwrap();
    assert_eq!(read(&project, "maps/start.map"), "own");
    assert_eq!(read(&project, "scripts/b.script"), "own");
    assert_eq!(read(&project, "scripts/a.script"), "theirs");
    assert_eq!(&*project.settings.name, "Game");
    drop(project);

    let named = format!("{before}\n[packages]\nwood = \"1.0.0\"\n");
    assert_eq!(temp.read("game/isotope.toml"), named);
    let lock = temp.read("game/packages/lock.toml");
    let line = lock.lines().last().unwrap();
    let start = "\"wood\" = { version = \"1.0.0\", sha256 = \"";
    assert!(
        line.starts_with(start) && line.len() == start.len() + 67,
        "{line}"
    );

    // Afterwards, the project is what it was.
    assert!(temp.remove("wood").is_empty());
    assert_eq!(temp.read("game/isotope.toml"), before);
    assert!(!temp.0.join("game/packages").exists());
    temp.open().unwrap();
}

#[test]
fn only_exactly_what_was_installed_opens() {
    let temp = Temp::new("exact");
    let wood = temp.package("wood", "1.0.0", "", &[("sounds/a.wav", "first")]);
    temp.install(&wood).unwrap();
    temp.open().unwrap();
    let file = "game/packages/wood.package";
    assert!(fs::read(temp.0.join(file)).unwrap() == *wood);

    // Any change, though this is a package too, with the same name and version.
    let other = temp.package("wood", "1.0.0", "", &[("sounds/a.wav", "other")]);
    temp.write(file, &other);
    let error = temp.refusal();
    assert_eq!(error.file, "packages/wood.package");
    assert!(
        error.message.contains("not the file that was installed"),
        "{error}"
    );
    let project = Folder::open(&temp.0.join("game")).unwrap();
    let found = installed(&project, SCRIPTS).unwrap();
    assert_eq!(found[0].found.as_ref().unwrap_err(), &error);
    fs::remove_file(temp.0.join(file)).unwrap();
    assert!(temp.refusal().message.contains("the file is missing"));
    // Installing it once more repairs that, but not with the other content.
    let error = temp.install(&other).unwrap_err();
    assert!(error.message.contains("other content"), "{error}");
    temp.install(&wood).unwrap();
    temp.open().unwrap();

    let newer = temp.package("wood", "1.1.0", "", &[("sounds/a.wav", "newer")]);
    assert_eq!(temp.install(&newer).unwrap().as_deref(), Some("1.0.0"));
    assert_eq!(read(&temp.open().unwrap(), "sounds/a.wav"), "newer");
    assert_eq!(
        fs::read_dir(temp.0.join("game/packages")).unwrap().count(),
        2
    );

    // The three places must agree.
    let (settings, lock) = ("game/isotope.toml", "game/packages/lock.toml");
    let (good_settings, good_lock) = (temp.read(settings), temp.read(lock));
    temp.write(
        settings,
        good_settings.replace("wood = \"1.1.0\"", "wood = \"1.0.0\""),
    );
    let message = temp.refusal().message;
    assert!(
        message.contains("1.0.0") && message.contains("1.1.0 is installed"),
        "{message}"
    );
    temp.write(settings, good_settings.replace("wood = \"1.1.0\"", ""));
    assert!(temp.refusal().message.contains("does not name it"));
    temp.write(settings, &good_settings);
    fs::remove_file(temp.0.join(lock)).unwrap();
    assert!(temp.refusal().message.contains("not installed"));
    temp.write(lock, good_lock.replace("sha256 = \"", "sha256 = \"x"));
    assert_eq!(temp.refusal().file, "packages/lock.toml");
    // Git changes the ends of the lines on Windows.
    temp.write(lock, good_lock.replace('\n', "\r\n"));
    temp.open().unwrap();
}

#[test]
fn what_packages_need_must_be_there_in_that_version() {
    let temp = Temp::new("needs");
    let props = temp.package("props", "1.0.0", "packages = { wood = \"1.0.0\" }", &[]);
    let error = temp.install(&props).unwrap_err();
    assert!(
        error.message.contains("needs the package \"wood\" 1.0.0"),
        "{error}"
    );
    assert!(!temp.0.join("game/packages").exists());
    temp.install(&temp.package("wood", "1.0.0", "", &[]))
        .unwrap();
    temp.install(&props).unwrap();
    temp.open().unwrap();

    let error = temp
        .install(&temp.package("wood", "2.0.0", "", &[]))
        .unwrap_err();
    assert_eq!(error.file, "packages/props.package");
    assert!(
        error.message.contains("\"wood\" 1.0.0, and not 2.0.0"),
        "{error}"
    );
    temp.open().unwrap();
    assert_eq!(temp.remove("wood"), ["props"]);
    assert!(temp.refusal().message.contains("not installed"));

    // Windows and macOS could not have both files.
    let error = temp
        .install(&temp.package("Props", "1.0.0", "", &[]))
        .unwrap_err();
    assert!(error.message.contains("same name"), "{error}");
}

#[test]
fn two_packages_with_the_same_file_are_an_error_unless_the_project_has_it() {
    let temp = Temp::new("clash");
    let lamp = [("scripts/lamp.script", "lamp")];
    let [wood, stone] = ["wood", "stone"].map(|name| temp.package(name, "1.0.0", "", &lamp));
    temp.install(&wood).unwrap();
    let error = temp.install(&stone).unwrap_err();
    assert_eq!(error.file, "scripts/lamp.script");
    let message = "the packages \"stone\" and \"wood\" both have this file";
    assert_eq!(error.message, message);
    assert!(!temp.0.join("game/packages/stone.package").exists());

    temp.write("game/scripts/lamp.script", "own");
    temp.install(&stone).unwrap();
    assert_eq!(read(&temp.open().unwrap(), "scripts/lamp.script"), "own");
    fs::remove_file(temp.0.join("game/scripts/lamp.script")).unwrap();
    assert_eq!(temp.refusal().message, message);
    temp.remove("stone");
    assert_eq!(read(&temp.open().unwrap(), "scripts/lamp.script"), "lamp");
}
