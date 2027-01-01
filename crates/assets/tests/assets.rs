// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

mod common;

use assets::*;
use common::{folder, gray, importers, open};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

const NAME: &str = "textures/ramp.gray";
const MAX: usize = 100;

fn gray_importers() -> Importers {
    importers(Importer::new("gray", 1, &["gray"], gray))
}

fn from_folder(path: &Path) -> Assets {
    Assets::new(open(path), gray_importers(), None)
}

#[test]
fn a_name_works_in_a_project_and_in_an_exported_game() {
    let project = folder("same-name");
    fs::write(project.join(NAME), "abc").unwrap();
    let editor = from_folder(&project);
    let expected = gray(b"abc").unwrap();
    assert_eq!(*editor.load::<Texture>(NAME).get(), expected);

    let with_source = Embedded(&[(NAME, b"abc")]);
    let game = Assets::new(vec![Box::new(with_source)], gray_importers(), None);
    assert_eq!(*game.load::<Texture>(NAME).get(), expected);

    // Without an importer, as only the engine file is in the game.
    let file = editor.engine_file::<Texture>(NAME).unwrap();
    let files = [(NAME, &*file.leak())];
    let converted = Embedded(Box::leak(Box::new(files)));
    let game = Assets::new(vec![Box::new(converted)], Importers::default(), None);
    assert_eq!(*game.load::<Texture>(NAME).get(), expected);
}

#[test]
fn a_damaged_engine_file_is_refused() {
    let project = folder("damaged-engine-file");
    fs::write(project.join(NAME), "abc").unwrap();
    let assets = from_folder(&project);
    let good = assets.engine_file::<Texture>(NAME).unwrap();
    for at in 8..good.len() {
        let mut bad = good.clone();
        bad[at] ^= 1;
        fs::write(project.join(NAME), &bad).unwrap();
        assert!(assets.engine_file::<Texture>(NAME).is_err(), "byte {at}");
        fs::write(project.join(NAME), &good[..at]).unwrap();
        assert!(assets.engine_file::<Texture>(NAME).is_err(), "{at} bytes");
    }
}

#[test]
fn the_first_source_that_has_a_file_wins() {
    let (first, second) = (folder("first"), folder("second"));
    fs::write(first.join("textures/both"), "1").unwrap();
    fs::write(second.join("textures/both"), "2").unwrap();
    fs::write(second.join("textures/one"), "3").unwrap();
    let mut sources = open(&first);
    sources.extend(open(&second));
    let assets = Assets::new(sources, Importers::default(), None);
    assert_eq!(assets.read("textures/both", MAX).unwrap(), b"1");
    assert_eq!(assets.read("textures/one", MAX).unwrap(), b"3");
    assert_eq!(assets.read("textures/none", MAX), Err(Error::Missing));
}

#[test]
fn folders_are_listed_wherever_they_are() {
    let project = folder("list");
    fs::create_dir(project.join("textures/more")).unwrap();
    for name in ["a", "b", ".hidden", "more/c"] {
        fs::write(project.join("textures").join(name), "").unwrap();
    }
    fs::write(project.join("file"), "").unwrap();
    let loose = Folder::open(&project).unwrap();
    let built_in = Embedded(&[
        ("textures/more/c", b""),
        ("file", b""),
        ("textures/b", b""),
        ("textures/more/d", b""),
        ("textures/.hidden", b""),
        ("textures2/e", b""),
        ("textures/a", b""),
    ]);
    let list = |source: &dyn Source, folder: &str, max| {
        let entries = source.list(&Name::new(folder).unwrap(), max)?;
        let mut entries: Vec<_> = entries.into_iter().map(|e| (e.name, e.kind)).collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(entries)
    };
    let of = |entries: &[(&str, EntryKind)]| {
        let entries = entries.iter().map(|(name, kind)| (name.to_string(), *kind));
        Ok::<Vec<_>, Error>(entries.collect())
    };
    use EntryKind::{File, Folder as Inner};
    for source in [&loose as &dyn Source, &built_in] {
        let expected = of(&[("a", File), ("b", File), ("more", Inner)]);
        assert_eq!(list(source, "textures", 3), expected);
        let error = list(source, "textures", 2).unwrap_err().to_string();
        assert_eq!(error, "has more than 2 files");
        assert_eq!(list(source, "sounds", 3), Err(Error::Missing));
    }
    assert!(list(&loose, "file", 3).is_err());

    // The first source also decides what something is.
    let more = Embedded(&[("textures/a/x", b""), ("textures/z", b""), ("music/m", b"")]);
    let both = Sources::new(vec![Box::new(loose), Box::new(more)]);
    let expected = of(&[("a", File), ("b", File), ("more", Inner), ("z", File)]);
    assert_eq!(list(&both, "textures", 4), expected);
    assert!(list(&both, "textures", 3).is_err());
    assert_eq!(list(&both, "music", 3), of(&[("m", File)]));
    assert_eq!(list(&both, "sounds", 3), Err(Error::Missing));
}

#[test]
fn a_name_that_any_source_has_is_not_a_wrong_one() {
    let project = folder("real-name");
    fs::write(project.join("Brick.png"), "").unwrap();
    let real = |more| {
        let folder = Box::new(Folder::open(&project).unwrap());
        let sources = Sources::new(vec![folder, Box::new(Embedded(more))]);
        sources.real_name(&Name::new("brick.png").unwrap())
    };
    assert_eq!(real(&[]).as_deref(), Some("Brick.png"));
    assert_eq!(real(&[("brick.png", b"longer than nothing")]), None);
}

#[test]
fn only_names_that_work_on_every_system_are_allowed() {
    for name in [
        "a",
        "textures/brick wall.png",
        "sounds/é.ogg",
        "a/b/c/d.e.f",
    ] {
        assert_eq!(Name::new(name).unwrap().as_str(), name);
    }
    let long = "a/".repeat(100) + "a";
    let long_part = "a".repeat(65);
    for name in [
        "",
        "/",
        "/etc/passwd",
        "a/",
        "a//b",
        ".",
        "..",
        "../a",
        "a/../b",
        "a/..",
        "./a",
        ".git/config",
        "a\\b",
        "..\\a",
        "C:/a",
        "C:a",
        "\\\\server\\share",
        "a:stream",
        "a\0b",
        "a\nb",
        "a*",
        "a?",
        "nul",
        "textures/CON.png",
        "com1.png",
        "a/LPT¹",
        "a.",
        "a ",
        " a",
        "-a",
        &long,
        &long_part,
    ] {
        assert!(Name::new(name).is_err(), "{name:?}");
    }
}

#[test]
fn spelling_matters_on_every_system() {
    let project = folder("spelling");
    fs::write(project.join("textures/Brick.gray"), "a").unwrap();
    let assets = from_folder(&project);
    assert_eq!(assets.read("textures/Brick.gray", MAX).unwrap(), b"a");
    for name in ["textures/brick.gray", "Textures/Brick.gray"] {
        assert_eq!(assets.read(name, MAX), Err(Error::Missing), "{name}");
    }
}

#[test]
fn a_wrongly_spelled_name_leads_to_the_real_one() {
    let project = folder("real-name");
    fs::write(project.join("textures/Brick \u{c9}.gray"), "a").unwrap();
    fs::write(project.join("textures/own.gray"), "a").unwrap();
    let real = |source: &dyn Source, name| source.real_name(&Name::new(name).unwrap());
    let source = Folder::open(&project).unwrap();
    let expected = Some("textures/Brick \u{c9}.gray".to_string());
    for name in ["textures/brick \u{e9}.gray", "TEXTURES/Brick \u{c9}.gray"] {
        assert_eq!(real(&source, name), expected, "{name}");
    }
    for name in ["textures/own.gray", "textures/none.gray", "sounds/a"] {
        assert_eq!(real(&source, name), None, "{name}");
    }
    let sources = Sources::new(vec![Box::new(Embedded(&[])), Box::new(source)]);
    let found = real(&sources, "Textures/Own.gray");
    assert_eq!(found.unwrap(), "textures/own.gray");
}

/// Another program can only win such a race sometimes, so this tries it often.
/// The tests of `Folder` do it at the worst moment.
#[cfg(unix)]
#[test]
fn swapping_a_file_for_a_link_while_it_is_read_leads_nowhere() {
    use std::sync::atomic::AtomicBool;
    let outside = folder("swap-outside");
    fs::write(outside.join("secret"), "secret").unwrap();
    let project = folder("swap");
    let file = project.join("textures/a");
    fs::write(&file, "own").unwrap();
    let source = Folder::open(&project).unwrap();
    let name = Name::new("textures/a").unwrap();
    let done = AtomicBool::new(false);
    let mut good = 0;
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let new = project.join("textures/new");
            while !done.load(Relaxed) {
                link(&outside.join("secret"), &new);
                fs::rename(&new, &file).unwrap();
                fs::write(&new, "own").unwrap();
                fs::rename(&new, &file).unwrap();
            }
        });
        let start = std::time::Instant::now();
        let mut bad = 0;
        while start.elapsed().as_secs_f32() < 1.0 || good == 0 {
            match source.read(&name, MAX) {
                Ok(bytes) if bytes == b"own" => good += 1,
                Ok(_) => bad += 1,
                Err(_) => {}
            }
        }
        done.store(true, Relaxed);
        assert_eq!(bad, 0, "of {good} other reads");
    });
}

#[test]
fn links_can_not_lead_out_of_the_folder() {
    let outside = folder("links-outside");
    fs::write(outside.join("secret.gray"), "abc").unwrap();
    // Its name is the start of the other's.
    let project = folder("links");
    let deep = project.join("textures/deep");
    fs::create_dir(&deep).unwrap();
    fs::write(project.join("textures/own.gray"), "own").unwrap();
    link(&outside, &deep.join("outside"));
    link(&project.join("textures"), &deep.join("inside"));
    #[cfg(unix)]
    link(&outside.join("secret.gray"), &deep.join("file.gray"));

    let assets = from_folder(&project);
    assert_eq!(
        assets.read("textures/deep/inside/own.gray", MAX).unwrap(),
        b"own"
    );
    let refused = |name| {
        let error = assets.read(name, MAX).unwrap_err().to_string();
        assert!(error.contains("outside"), "{error}");
        let shown = assets.load::<Texture>(name).get();
        assert_eq!(*shown, Texture::placeholder());
    };
    refused("textures/deep/outside/secret.gray");
    let source = Folder::open(&project).unwrap();
    let list = |name| source.list(&Name::new(name).unwrap(), MAX);
    let entries = list("textures/deep").unwrap();
    assert!(entries.iter().any(|entry| entry.name == "outside"));
    assert!(entries.iter().all(|entry| entry.kind == EntryKind::Other));
    let error = list("textures/deep/outside").unwrap_err().to_string();
    assert!(error.contains("outside"), "{error}");
    let real = |name| source.real_name(&Name::new(name).unwrap());
    assert_eq!(real("textures/deep/outside/SECRET.gray"), None);
    let own = real("textures/deep/inside/OWN.gray");
    assert_eq!(own.unwrap(), "textures/deep/inside/own.gray");
    assert_eq!(list("textures/deep/inside").unwrap().len(), 2);
    #[cfg(unix)]
    refused("textures/deep/file.gray");
}

#[cfg(unix)]
fn link(to: &Path, link: &Path) {
    std::os::unix::fs::symlink(to, link).unwrap();
}

/// Unlike other links on Windows, anyone can make a junction.
#[cfg(windows)]
fn link(to: &Path, link: &Path) {
    let slashes = |path: &Path| path.to_str().unwrap().replace('/', "\\");
    let mut make = Command::new("cmd");
    make.args(["/c", "mklink", "/J", &slashes(link), &slashes(to)]);
    assert!(make.status().unwrap().success());
}

#[cfg(unix)]
#[test]
fn a_pipe_is_refused_without_waiting_for_it() {
    let project = folder("pipe");
    let mut make = Command::new("mkfifo");
    let made = make.arg(project.join("textures/pipe")).status();
    assert!(made.unwrap().success());
    let error = from_folder(&project).read("textures/pipe", MAX);
    assert_eq!(error, Err(Error::Other("is not a file".into())));
}

#[test]
fn only_files_of_a_reasonable_size_are_read() {
    let project = folder("size");
    fs::write(project.join("textures/a"), [0; MAX + 1]).unwrap();
    let assets = from_folder(&project);
    assert_eq!(assets.read("textures/a", MAX + 1).unwrap().len(), MAX + 1);
    let error = |name| assets.read(name, MAX).unwrap_err().to_string();
    assert_eq!(error("textures/a"), "is larger than 100 bytes");
    assert_eq!(error("textures"), "is not a file");
    let embedded = Embedded(&[("a", &[0; MAX + 1])]);
    let assets = Assets::new(vec![Box::new(embedded)], Importers::default(), None);
    assert!(assets.read("a", MAX).is_err());
}

#[test]
fn two_importers_can_not_make_the_same_from_the_same() {
    let mut importers = gray_importers();
    let error = importers
        .add(Importer::new("other", 1, &["png", "GRAY"], gray))
        .unwrap_err();
    assert_eq!(
        error,
        "importers `gray` and `other` both make a texture from .GRAY files"
    );
    let error = importers
        .add(Importer::new("gray", 1, &["grey"], gray))
        .unwrap_err();
    assert_eq!(error, "two importers that make a texture are named `gray`");
}

#[test]
fn a_file_is_converted_once() {
    static CONVERTED: AtomicU32 = AtomicU32::new(0);
    fn counting(file: &[u8]) -> Result<Texture, Mistake> {
        CONVERTED.fetch_add(1, Relaxed);
        gray(file)
    }
    let project = folder("cache");
    let cache = project.join("cache");
    fs::write(project.join(NAME), "abc").unwrap();
    // Loads like a program that has just started. Returns how often the file
    // was converted.
    let load = |version, expected: &[u8]| {
        let before = CONVERTED.load(Relaxed);
        let importer = Importer::new("gray", version, &["gray"], counting);
        let cache = Cache::open(&cache).unwrap();
        let assets = Assets::new(open(&project), importers(importer), Some(cache));
        let loaded = assets.load::<Texture>(NAME).get();
        assert_eq!(*loaded, gray(expected).unwrap());
        CONVERTED.load(Relaxed) - before
    };
    assert_eq!([load(1, b"abc"), load(1, b"abc")], [1, 0]);
    assert_eq!([load(2, b"abc"), load(2, b"abc")], [1, 0]);
    assert_eq!(load(1, b"abc"), 0);
    fs::write(project.join(NAME), "abd").unwrap();
    assert_eq!([load(1, b"abd"), load(1, b"abd")], [1, 0]);
    fs::write(project.join(NAME), "abc").unwrap();
    assert_eq!(load(1, b"abc"), 0);

    let files = || fs::read_dir(&cache).unwrap().map(|f| f.unwrap().path());
    assert_eq!(files().count(), 3);
    let good = fs::read(files().next().unwrap()).unwrap();
    let mut changed = good.clone();
    *changed.last_mut().unwrap() ^= 1;
    for damaged in [&b""[..], b"abc", &good[..good.len() - 1], &changed] {
        files().for_each(|file| fs::write(file, damaged).unwrap());
        assert_eq!([load(1, b"abc"), load(1, b"abc")], [1, 0]);
    }
}

/// Without decoding the asset again, and never from another file or by other rules.
#[test]
fn something_small_made_from_an_asset_is_kept() {
    static MADE: AtomicU32 = AtomicU32::new(0);
    static CONVERTED: AtomicU32 = AtomicU32::new(0);
    fn counting(file: &[u8]) -> Result<Texture, Mistake> {
        CONVERTED.fetch_add(1, Relaxed);
        gray(file)
    }
    let project = folder("derived-from");
    let cache = project.join("cache");
    let start = |importer, texture_size| {
        let cache = Cache::open(&cache).unwrap();
        let importer = Importer::new("gray", importer, &["gray"], counting);
        let assets = Assets::new(open(&project), importers(importer), Some(cache));
        assets.with_texture_size(texture_size)
    };
    // The first pixel, and how often it was looked for and the file converted.
    let first = |assets: &Assets, recipe| {
        let before = [&MADE, &CONVERTED].map(|count| count.load(Relaxed));
        let made = assets.derive_from(NAME, ("first pixel", recipe), |texture: Texture| {
            MADE.fetch_add(1, Relaxed);
            Texture::new(1, 1, texture.rgba[..4].into())
        });
        let after = [&MADE, &CONVERTED].map(|count| count.load(Relaxed));
        let counts = [after[0] - before[0], after[1] - before[1]];
        (made.map(|pixel| pixel.rgba[0]), counts)
    };
    assert_eq!(first(&start(1, 9), 1), (Err(Error::Missing), [0, 0]));
    fs::write(project.join(NAME), "abcd").unwrap();
    assert_eq!(first(&start(1, 9), 1), (Ok(b'a'), [1, 1]));
    assert_eq!(first(&start(1, 9), 1), (Ok(b'a'), [0, 0]));
    assert_eq!(first(&start(1, 2), 1), (Ok(b'a'), [0, 0]), "smaller");
    assert_eq!(first(&start(1, 9), 2), (Ok(b'a'), [1, 0]), "recipe");
    assert_eq!(first(&start(2, 9), 1), (Ok(b'a'), [1, 1]), "importer");

    // The old version is still loaded, because nothing watches the file.
    let assets = start(1, 9);
    let old = assets.load::<Texture>(NAME);
    fs::write(project.join(NAME), "bcd").unwrap();
    assert_eq!(first(&assets, 1), (Ok(b'b'), [1, 1]));
    assert_eq!(old.get().rgba[0], b'a');

    // What is wrong is said every time.
    fs::write(project.join(NAME), "x").unwrap();
    for _ in 0..2 {
        let wrong = Err(Error::Other("has an x".into()));
        assert_eq!(first(&start(1, 9), 1), (wrong, [0, 1]));
    }
}

#[test]
fn a_cache_that_can_not_be_written_changes_nothing() {
    let project = folder("cache-gone");
    fs::write(project.join(NAME), "abc").unwrap();
    let cache = Cache::open(&project.join("cache")).unwrap();
    fs::remove_dir(project.join("cache")).unwrap();
    let assets = Assets::new(open(&project), gray_importers(), Some(cache));
    let loaded = assets.load::<Texture>(NAME).get();
    assert_eq!(*loaded, gray(b"abc").unwrap());
}

/// Not a test itself: the one below runs it in several processes.
#[test]
#[ignore = "needs a folder"]
fn share_a_cache() {
    let project = std::env::var("PROJECT").unwrap();
    let cache = Path::new(&project).join("cache");
    let expected = gray(b"abc").unwrap();
    for i in 0..300 {
        let kept = Cache::open(&cache).unwrap();
        let sources = open(Path::new(&project));
        let assets = Assets::new(sources, gray_importers(), Some(kept));
        assert_eq!(*assets.load::<Texture>(NAME).get(), expected);
        if i % 3 == 0 {
            for file in fs::read_dir(&cache).unwrap().flatten() {
                // Fails when another process has just replaced the file.
                let _ = match i % 2 {
                    0 => fs::remove_file(file.path()),
                    _ => fs::write(file.path(), "damaged"),
                };
            }
        }
    }
}

#[test]
fn several_programs_can_share_a_cache() {
    let project = folder("shared-cache");
    fs::write(project.join(NAME), "abc").unwrap();
    let start = |_| {
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "share_a_cache", "--ignored"])
            .env("PROJECT", &project)
            .spawn()
            .unwrap()
    };
    let programs: Vec<_> = (0..3).map(start).collect();
    for mut program in programs {
        assert!(program.wait().unwrap().success());
    }
}

/// Some programs on Windows lock a file while they have it open.
#[cfg(windows)]
#[test]
fn a_locked_file_is_loaded_once_it_is_free() {
    use std::os::windows::fs::OpenOptionsExt;
    let project = folder("locked");
    let file = project.join(NAME);
    fs::write(&file, "abc").unwrap();
    let mut options = fs::OpenOptions::new();
    let locked = options.read(true).share_mode(0).open(&file).unwrap();
    let mut assets = from_folder(&project);
    assets.watch().unwrap();
    let ramp = assets.load::<Texture>(NAME);
    assert_eq!(*ramp.get(), Texture::placeholder());
    drop(locked);
    let start = Instant::now();
    while *ramp.get() != gray(b"abc").unwrap() {
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn assets_follow_their_files() {
    let project = folder("reload");
    let mut assets = Assets::new(
        [
            open(&project),
            vec![Box::new(Embedded(&[("textures/extra.gray", b"built in")]))],
        ]
        .into_iter()
        .flatten()
        .collect(),
        gray_importers(),
        None,
    );
    assets.watch().unwrap();
    let ramp = assets.load::<Texture>(NAME);
    let extra = assets.load::<Texture>("textures/extra.gray");
    assert_eq!(*extra.get(), gray(b"built in").unwrap());
    let wait_for = |handle: &Handle<Texture>, expected: Texture| {
        let start = Instant::now();
        while *handle.get() != expected {
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let file = project.join(NAME);
    fs::write(&file, "new").unwrap();
    wait_for(&ramp, gray(b"new").unwrap());
    fs::write(&file, "changed").unwrap();
    wait_for(&ramp, gray(b"changed").unwrap());
    fs::write(&file, "broken: x").unwrap();
    wait_for(&ramp, Texture::placeholder());
    fs::write(&file, "good").unwrap();
    wait_for(&ramp, gray(b"good").unwrap());
    fs::remove_file(&file).unwrap();
    wait_for(&ramp, Texture::placeholder());

    let own = project.join("textures/extra.gray");
    fs::write(&own, "own").unwrap();
    wait_for(&extra, gray(b"own").unwrap());
    fs::remove_file(&own).unwrap();
    wait_for(&extra, gray(b"built in").unwrap());
}

/// Measures it, so it only makes sense with `--release`.
#[test]
#[ignore = "needs a release build"]
fn thousands_of_files_in_one_folder_load_within_a_second() {
    let project = folder("many-files");
    let names: Vec<_> = (0..5000).map(|i| format!("textures/{i}.gray")).collect();
    for name in &names {
        fs::write(project.join(name), "abc").unwrap();
    }
    // What a folder holds is only kept once it has not changed for some seconds.
    std::thread::sleep(Duration::from_secs(4));
    let assets = from_folder(&project);
    let start = Instant::now();
    let loaded: Vec<_> = names.iter().map(|n| assets.load::<Texture>(n)).collect();
    let took = start.elapsed();
    println!("took {took:?}");
    assert!(loaded.iter().all(|texture| texture.problem().is_none()));
    assert!(took < Duration::from_secs(1), "took {took:?}");
}

#[test]
fn a_file_replaces_what_the_program_has_for_as_long_as_it_exists() {
    let project = folder("own");
    let mut assets = from_folder(&project);
    assets.watch().unwrap();
    let own = gray(b"own").unwrap();
    let shown = assets.load_or(NAME, own.clone());
    assert_eq!(*shown.get(), own);
    assert_eq!(shown.problem(), None);
    // Without a stand-in, the same file is missing.
    let missing = assets.load::<Texture>(NAME);
    assert_eq!(missing.problem(), Some(Error::Missing));

    let wait_for = |expected: Texture| {
        let start = Instant::now();
        while *shown.get() != expected {
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let file = project.join(NAME);
    fs::write(&file, "file").unwrap();
    wait_for(gray(b"file").unwrap());
    fs::write(&file, "broken: x").unwrap();
    wait_for(Texture::placeholder());
    fs::remove_file(&file).unwrap();
    wait_for(own);
    assert_eq!(shown.problem(), None);
}

#[test]
fn what_is_made_of_several_files_follows_all_of_them() {
    let project = folder("follow");
    let mut assets = from_folder(&project);
    assets.watch().unwrap();
    // The first file names the second.
    let make = |assets: &Assets| {
        let text = |name: &str| {
            let file = assets.read(name, 100).ok()?;
            String::from_utf8(file).ok()
        };
        let next = text("first.txt")?;
        Some((assets.load::<Texture>(&next).get().width, next))
    };
    let live = assets.follow("pair", make);
    assert!(Arc::ptr_eq(&live.get(), &assets.follow("pair", make).get()));
    let mut seen = 0;
    assert_eq!(*live.changed(&mut seen).unwrap(), None);
    let wait_for = |width: u32, name: &str| {
        let start = Instant::now();
        while *live.get() != Some((width, name.into())) {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "{:?}",
                live.get()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let missing = Texture::placeholder().width;
    fs::write(project.join("first.txt"), "textures/a.gray").unwrap();
    wait_for(missing, "textures/a.gray");
    fs::write(project.join("textures/a.gray"), "abc").unwrap();
    wait_for(3, "textures/a.gray");
    // It is loaded again even while someone holds the old one.
    let held = assets.load::<Texture>("textures/a.gray");
    fs::write(project.join("textures/a.gray"), "abcde").unwrap();
    wait_for(5, "textures/a.gray");
    drop(held);
    fs::write(project.join("textures/b.gray"), "ab").unwrap();
    fs::write(project.join("first.txt"), "textures/b.gray").unwrap();
    wait_for(2, "textures/b.gray");

    // What it no longer asks for changes nothing.
    assert!(live.changed(&mut seen).is_some());
    fs::remove_file(project.join("textures/a.gray")).unwrap();
    std::thread::sleep(Duration::from_millis(1000));
    assert!(live.changed(&mut seen).is_none());
    fs::remove_file(project.join("first.txt")).unwrap();
    let start = Instant::now();
    while live.changed(&mut seen).is_none_or(|made| made.is_some()) {
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(5));
    }
}
