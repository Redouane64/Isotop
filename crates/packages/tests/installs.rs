// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Packages in a project, without the checks that the commands add.

use assets::{Folder, Name, Source};
use packages::{Address, Change, Content, Package, Purpose};
use packages::{build, build_content, build_download, installed};
use project::{Error, FolderName, Project};
use std::collections::BTreeMap;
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
        let replaced = self.install_all(&[package], None)?;
        Ok(replaced.into_iter().next().unwrap())
    }

    /// In one change. Returns the versions that were there before.
    fn install_all(
        &self,
        packages: &[&Arc<[u8]>],
        from: Option<&Address>,
    ) -> Result<Vec<Option<String>>, Error> {
        let project = Folder::open(&self.0.join("game")).unwrap();
        let mut change = Change::new(&project)?;
        let mut replaced = Vec::new();
        for package in packages {
            let new = Package::from_bytes(Arc::clone(package), SCRIPTS)?;
            let (old, _) = change.check(new, package, from.cloned(), SCRIPTS)?;
            replaced.push(old.map(|version| version.to_string()));
        }
        change.install()?;
        Ok(replaced)
    }

    /// Every file of the project but those of the editor, with its content.
    fn all_files(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let (mut files, mut folders) = (BTreeMap::new(), vec![self.0.join("game")]);
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.ends_with(".isotope") {
                    continue;
                }
                match path.is_dir() {
                    true => folders.push(path),
                    false => drop(files.insert(path.clone(), fs::read(path).unwrap())),
                }
            }
        }
        files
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

#[test]
fn a_package_and_what_it_needs_are_installed_together_or_not_at_all() {
    let temp = Temp::new("together");
    let wood = temp.package("wood", "1.0.0", "", &[("sounds/a.wav", "wood")]);
    let needs = "packages = { wood = \"1.0.0\" }";
    let props = temp.package("props", "1.0.0", needs, &[("sounds/b.wav", "props")]);
    let clash = temp.package("clash", "1.0.0", needs, &[("sounds/a.wav", "clash")]);
    let before = temp.all_files();

    // The second one is refused: what it needs comes too late, it has the same file as the
    // first, the same name for some systems, or the same version with other content.
    let same = temp.package("Wood", "1.0.0", "", &[]);
    let other = temp.package("wood", "1.0.0", "", &[]);
    for (packages, message) in [
        ([&props, &wood], "which is not installed"),
        ([&wood, &clash], "both have this file"),
        ([&wood, &same], "same name"),
        ([&wood, &other], "other content"),
    ] {
        let error = temp.install_all(&packages, None).unwrap_err();
        assert!(error.message.contains(message), "{error}");
        assert_eq!(temp.all_files(), before, "{message}");
    }

    // One that is refused does not get in with those that are not.
    let project = Folder::open(&temp.0.join("game")).unwrap();
    let mut change = Change::new(&project).unwrap();
    let mut check = |package: &Arc<[u8]>| {
        let new = Package::from_bytes(package.clone(), SCRIPTS).unwrap();
        let checked = change.check(new, package, None, SCRIPTS);
        checked.map(|(_, all)| Vec::from_iter(all.iter().map(|used| used.name.to_string())))
    };
    assert_eq!(check(&wood).unwrap(), ["wood"]);
    check(&clash).unwrap_err();
    assert_eq!(check(&props).unwrap(), ["props", "wood"]);
    let name = FolderName::new("wood").unwrap();
    let (others, needing) = change.without(&name, SCRIPTS).unwrap();
    assert_eq!((others.len(), &*needing[0]), (1, "props"));
    assert_eq!(temp.all_files(), before);
    change.install().unwrap();
    let after = temp.all_files();
    assert_eq!(after.len(), before.len() + 3);
    let project = temp.open().unwrap();
    assert_eq!(read(&project, "sounds/a.wav"), "wood");
    assert_eq!(read(&project, "sounds/b.wav"), "props");
    drop(project);

    // However far it got, the same change completes it.
    let [first, second, lock] = ["props.package", "wood.package", "lock.toml"]
        .map(|file| temp.0.join("game/packages").join(file));
    let settings = temp.0.join("game/isotope.toml");
    fs::write(&settings, &before[&settings]).unwrap();
    for missing in [&lock, &second, &first] {
        temp.install_all(&[&wood, &props], None).unwrap();
        assert!(temp.all_files() == after);
        fs::write(&settings, &before[&settings]).unwrap();
        fs::remove_file(&lock).unwrap();
        if missing != &lock {
            fs::remove_file(missing).unwrap();
        }
    }

    // A change without any package writes nothing.
    let before = temp.all_files();
    temp.install_all(&[], None).unwrap();
    assert!(temp.all_files() == before);
}

#[test]
fn the_lock_file_says_where_a_package_came_from() {
    let temp = Temp::new("from");
    let wood = temp.package("wood", "1.0.0", "", &[]);
    let from = Address::typed("git@example.com:ada/props.git#packages/wood").unwrap();
    temp.install_all(&[&wood], Some(&from)).unwrap();
    let file = "game/packages/lock.toml";
    let lock = temp.read(file);
    let end = ", from = \"ssh://git@example.com/ada/props.git#packages/wood\" }\n";
    assert!(lock.ends_with(end), "{lock}");
    temp.open().unwrap();
    let project = Folder::open(&temp.0.join("game")).unwrap();
    let find = || installed(&project, SCRIPTS).unwrap().remove(0);
    assert_eq!(find().from.as_ref(), Some(&from));

    // Also if something is wrong with the package.
    let path = temp.0.join("game/packages/wood.package");
    fs::remove_file(&path).unwrap();
    assert!(find().found.is_err() && find().from.as_ref() == Some(&from));
    // Another package leaves it there.
    fs::write(&path, &wood).unwrap();
    temp.install(&temp.package("stone", "1.0.0", "", &[]))
        .unwrap();
    assert!(temp.read(file).contains(end));
    temp.remove("stone");
    assert_eq!(temp.read(file), lock);

    // A lock file is as hostile as the rest of a project.
    for wrong in [
        "http://example.com/a",
        "https://ada:secret@example.com/a",
        "ssh://-oProxyCommand=secret/a",
        "ext::sh -c secret",
        "https://example.com/a\\u0007secret",
        "https://example.com/a#../secret",
        "",
    ] {
        temp.write(file, lock.replace(&*from, wrong));
        let error = temp.refusal();
        assert_eq!((&*error.file, error.line), ("packages/lock.toml", Some(6)));
        let text = format!("{error}{}", error.fix.as_ref().unwrap());
        assert!(text.contains("without a password"), "{text}");
        assert!(!text.contains("secret"), "{text}");
        assert!(installed(&project, SCRIPTS).is_err());
    }

    // The same package from a file, which has no address.
    temp.write(file, &lock);
    temp.install(&wood).unwrap();
    assert_eq!(temp.read(file), lock.replace(end, " }\n"));
    assert_eq!(find().from, None);
    temp.open().unwrap();
}

/// The project as an exported program holds it, with the light of a map.
fn content(temp: &Temp, purpose: Purpose) -> Result<Arc<[u8]>, Error> {
    let folder = temp.0.join("game");
    let own = Package::from_bytes(build(&folder, SCRIPTS)?.bytes, SCRIPTS)?;
    let project = Folder::open(&folder).unwrap();
    let light = vec![(Name::new("derived/a.asset").unwrap(), b"light".to_vec())];
    let light = match purpose {
        Purpose::Game => light,
        Purpose::Server | Purpose::Player => Vec::new(),
    };
    Ok(build_content(&project, &own, SCRIPTS, purpose, light)?.into())
}

#[test]
fn an_exported_program_holds_a_project_with_its_packages() {
    let temp = Temp::new("content");
    let mut own = settings("Game", "1.0.0", "").replace("Ada", "Zoë");
    own += "icon = \"pictures/icon.png\"\n";
    temp.write("game/isotope.toml", own);
    for (name, content) in [
        ("scripts/a.script", "own"),
        ("materials/pane.toml", "glass"),
        ("surfaces/glass.toml", "tinkle"),
        ("item-scripts/torch.script", "torch"),
        ("fonts/interface.ttf", "font"),
        ("fonts/title.ttf", "letters"),
        ("settings.toml", "choices"),
        ("LICENSE.txt", "Do what you like."),
        ("pictures/icon.png", "icon"),
        // Nobody but the author may see these.
        (".env", "secret"),
        (".git/config", "secret"),
        ("notes.txt", "secret"),
        ("pictures/plan.png", "secret"),
        ("fonts/other.otf", "secret"),
        ("models/car.blend", "secret"),
        ("models/.car.glb", "secret"),
    ] {
        temp.write(&format!("game/{name}"), content);
    }
    let theirs = [
        ("scripts/a.script", "theirs"),
        ("scripts/b.script", "theirs"),
        ("materials/fence.toml", "holes"),
        ("music/song.ogg", "theirs"),
    ];
    temp.install(&temp.package("wood", "1.2.0", "", &theirs))
        .unwrap();

    let game = content(&temp, Purpose::Game).unwrap();
    assert_eq!(game, content(&temp, Purpose::Game).unwrap());
    assert!(!game.windows(6).any(|bytes| bytes == b"secret"));
    let open = |bytes: &Arc<[u8]>| Content::from_bytes(bytes.clone(), SCRIPTS);
    let opened = open(&game).unwrap();
    let names: Vec<_> = opened.files().map(|(name, _)| name.to_string()).collect();
    let expected = [
        "LICENSE.txt",
        "derived/a.asset",
        "fonts/interface.ttf",
        "fonts/title.ttf",
        "isotope.toml",
        "item-scripts/torch.script",
        "maps/start.map",
        "materials/pane.toml",
        "packages/wood.package",
        "pictures/icon.png",
        "scripts/a.script",
        "settings.toml",
        "surfaces/glass.toml",
    ];
    assert_eq!(names, expected);
    let credits = opened.credits();
    for text in [
        "Game 1.0.0\n",
        "By Zoë\n",
        "Do what you like.",
        "wood 1.2.0\n",
        "By Ada\n",
    ] {
        assert!(credits.contains(text), "{credits}");
    }
    let project = opened.project(&[]).unwrap();
    assert_eq!(read(&project, "maps/start.map"), "own");
    assert_eq!(read(&project, "derived/a.asset"), "light");
    let (scripts, errors) = project.read_scripts(100);
    let scripts: Vec<_> = scripts
        .iter()
        .map(|(name, text)| (&**name, &**text))
        .collect();
    let expected = [
        ("scripts/a.script", "own"),
        ("packages/wood.package/scripts/b.script", "theirs"),
    ];
    assert_eq!((&scripts[..], errors.len()), (&expected[..], 0));

    let server = content(&temp, Purpose::Server).unwrap();
    assert!(server.len() < game.len());
    let opened = open(&server).unwrap();
    assert!(opened.files().all(|(name, _)| {
        !["pictures/icon.png", "settings.toml"].contains(&name.as_str())
            && !name.as_str().starts_with("fonts/")
    }));
    let project = opened.project(&[]).unwrap();
    assert_eq!(read(&project, "scripts/b.script"), "theirs");
    assert_eq!(read(&project, "item-scripts/torch.script"), "torch");
    // Without them, a server would hide players behind glass.
    assert_eq!(read(&project, "materials/pane.toml"), "glass");
    assert_eq!(read(&project, "materials/fence.toml"), "holes");
    for heard in ["music/song.ogg", "surfaces/glass.toml"] {
        let heard = Name::new(heard).unwrap();
        let found = project.files().read(&heard, 1000);
        assert_eq!(found, Err(assets::Error::Missing));
    }
    let player = open(&content(&temp, Purpose::Player).unwrap()).unwrap();
    let player = player.project(&[]).unwrap();
    assert_eq!(read(&player, "surfaces/glass.toml"), "tinkle");

    // As a program is read, with something around the content.
    let (path, start) = (temp.0.join("program"), 100);
    let program = [&[1; 100][..], &game[..], &[2; 50][..]].concat();
    fs::write(&path, program).unwrap();
    let file = || fs::File::open(&path).unwrap();
    let length = game.len() as u64;
    let project = Content::open(file(), start, length, SCRIPTS).unwrap();
    let project = project.project(&[]).unwrap();
    assert_eq!(read(&project, "scripts/b.script"), "theirs");
    for (start, length) in [(start + 1, length - 1), (start, length - 1), (start, 0)] {
        assert!(Content::open(file(), start, length, SCRIPTS).is_err());
    }

    // None of this belongs in an ordinary package.
    assert!(Package::from_bytes(game, SCRIPTS).is_err());
    fs::remove_file(temp.0.join("game/pictures/icon.png")).unwrap();
    let error = content(&temp, Purpose::Game).unwrap_err();
    assert!(error.message.contains("icon"), "{error}");
}

#[test]
fn players_download_a_game_without_what_only_the_server_may_know() {
    let temp = Temp::new("download");
    let more = "icon = \"icon.png\"\n";
    temp.write("game/isotope.toml", settings("Game", "1.0.0", more));
    let files = [
        ("scripts/a.script", "secret"),
        ("groups/a.group", "secret"),
        ("item-scripts/a.script", "item"),
        ("view-scripts/a.script", "view"),
        ("textures/a.png", "picture"),
    ];
    for (name, content) in files {
        temp.write(&format!("game/{name}"), content);
    }
    for name in ["icon.png", "settings.toml", "LICENSE.txt"] {
        temp.write(&format!("game/{name}"), "more");
    }
    let theirs = files.map(|(name, content)| (name.replace("/a.", "/b."), content));
    let theirs = theirs.each_ref().map(|(name, content)| (&**name, *content));
    temp.install(&temp.package("wood", "1.0.0", "", &theirs))
        .unwrap();

    let folder = temp.0.join("game");
    let download = build_download(&folder, SCRIPTS).unwrap();
    assert_eq!(&*download.description.name, "Game");
    let again = build_download(&folder, SCRIPTS).unwrap();
    assert_eq!(download.sha256, again.sha256);
    assert!(!download.bytes.windows(6).any(|bytes| bytes == b"secret"));
    temp.write("download", &download.bytes);
    let open = || Content::open_download(fs::File::open(temp.0.join("download")).unwrap(), SCRIPTS);
    let opened = open().unwrap();
    let names: Vec<_> = opened.files().map(|(name, _)| name.to_string()).collect();
    let expected = [
        "LICENSE.txt",
        "icon.png",
        "isotope.toml",
        "item-scripts/a.script",
        "maps/start.map",
        "packages/wood.package",
        "settings.toml",
        "textures/a.png",
        "view-scripts/a.script",
    ];
    assert_eq!(names, expected);
    let project = opened.project(&[]).unwrap();
    assert_eq!(read(&project, "maps/start.map"), "own");
    assert_eq!(read(&project, "textures/b.png"), "picture");
    assert_eq!(read(&project, "view-scripts/b.script"), "view");

    // An exported game is trusted with more.
    temp.write("download", content(&temp, Purpose::Game).unwrap());
    let error = open().err().unwrap();
    assert_eq!(error.file, "derived/a.asset");
    // What players would refuse is not built.
    let lock = temp.read("game/packages/lock.toml");
    temp.write("game/packages/lock.toml", lock.replace("1.0.0", "2.0.0"));
    build_download(&folder, SCRIPTS).unwrap_err();
}
