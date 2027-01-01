// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fs::{self, File};
use std::io::Write;
use std::ops::Deref;
use std::path::{Path, PathBuf};

use assets::{Name, Source};
use packages::{Address, MAX_FILE_BYTES, MAX_FILES, Package};
use packages::{build, build_from, choose, looks_like_one};
use project::{Error, FOLDERS};
use rawzip::{CompressionMethod, ZipArchiveWriter, path::EntryPath};

/// A folder that is deleted afterwards.
struct Temp(PathBuf);

impl Temp {
    fn new(test: &str) -> Self {
        let name = format!("isotope-packages-{}-{test}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir(&folder).unwrap();
        Self(folder)
    }

    fn write(&self, name: &str, bytes: &[u8]) {
        let path = self.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
}

impl Deref for Temp {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Endings of the scripts of a language that these tests make up.
const SCRIPTS: &[&str] = &["script"];
const SETTINGS: &str = r#"format = 1
name = "City props"
version = "1.2.0"
author = "Ada"
license = "MIT"
engine = "0.1.0"
start_map = "maps/start.map"
[packages]
wood = "2.0.1"
"#;
const FILES: &[(&str, &[u8])] = &[
    ("isotope.toml", SETTINGS.as_bytes()),
    ("maps/start.map", b"a map"),
    ("models/car.glb", &[0, 1, 255]),
    ("models/car.item.toml", b""),
    ("scripts/door.script", b"open()"),
    ("textures/town/\u{e9}.PNG", b"a picture"),
];

fn project(test: &str) -> Temp {
    let folder = Temp::new(test);
    for (name, bytes) in FILES {
        folder.write(name, bytes);
    }
    folder
}

/// One file of a ZIP file.
#[derive(Clone, Copy)]
struct Entry<'a> {
    name: &'a [u8],
    content: &'a [u8],
    method: CompressionMethod,
    permissions: Option<u32>,
}

fn entry<'a>(name: &'a str, content: &'a [u8]) -> Entry<'a> {
    Entry {
        name: name.as_bytes(),
        content,
        method: CompressionMethod::STORE,
        permissions: None,
    }
}

/// A ZIP file with the settings, the start map, and then these files, whatever
/// they are.
fn zip_with(files: &[Entry]) -> Vec<u8> {
    let own = [
        entry("isotope.toml", SETTINGS.as_bytes()),
        entry("maps/start.map", b""),
    ];
    zip(&[&own, files].concat())
}

fn zip(files: &[Entry]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut zip = ZipArchiveWriter::new(&mut bytes);
    for file in files {
        let new = zip.new_file(EntryPath::verbatim(file.name));
        let mut new = new.compression_method(file.method);
        if let Some(permissions) = file.permissions {
            new = new.unix_permissions(permissions);
        }
        let (mut new, config) = new.start().unwrap();
        let mut writer = config.wrap(&mut new);
        writer.write_all(file.content).unwrap();
        let (_, end) = writer.finish().unwrap();
        new.finish(end).unwrap();
    }
    zip.finish().unwrap();
    bytes
}

fn refused(bytes: &[u8]) -> Error {
    match Package::from_bytes(bytes, SCRIPTS) {
        Ok(_) => panic!("it was opened"),
        Err(error) => error,
    }
}

fn read<R: packages::ReaderAt + Send + Sync>(
    package: &Package<R>,
    name: &str,
) -> Result<Vec<u8>, assets::Error> {
    package.read(&Name::new(name).unwrap(), MAX_FILE_BYTES)
}

#[test]
fn a_package_holds_what_was_packed() {
    let folder = project("round-trip");
    // Neither empty folders nor the files of tools matter.
    fs::create_dir(folder.join("sounds")).unwrap();
    folder.write("models/car.blend", b"Blender");
    folder.write("models/tools/car.py", b"import os");
    folder.write("maps/.hidden.map", b"");
    folder.write("target/game.exe", b"MZ");
    let built = build(&folder, SCRIPTS).unwrap();
    assert_eq!(built.left_out, ["models/car.blend", "models/tools/car.py"]);

    folder.write("shared.package", &built.bytes);
    let file = Package::open(File::open(folder.join("shared.package")).unwrap(), SCRIPTS).unwrap();
    let memory = Package::from_bytes(built.bytes, SCRIPTS).unwrap();
    let list = |files: Vec<(&Name, u64)>| -> Vec<(String, u64)> {
        let files = files.into_iter();
        files.map(|(name, size)| (name.to_string(), size)).collect()
    };
    let expected = FILES
        .iter()
        .map(|(name, bytes)| (name.to_string(), bytes.len() as u64));
    let expected: Vec<_> = expected.collect();
    assert_eq!(list(file.files().collect()), expected);
    assert_eq!(list(memory.files().collect()), expected);
    for (name, bytes) in FILES {
        assert_eq!(read(&file, name).unwrap(), *bytes);
        assert_eq!(read(&memory, name).unwrap(), *bytes);
    }

    let about = &file.description;
    assert_eq!(&*about.name, "City props");
    assert_eq!((&*about.version, &*about.author), ("1.2.0", "Ada"));
    assert_eq!((&*about.license, &*about.engine), ("MIT", "0.1.0"));
    let needed = about
        .packages
        .iter()
        .map(|(name, version)| (&**name, &**version));
    assert_eq!(needed.collect::<Vec<_>>(), [("wood", "2.0.1")]);
}

#[test]
fn a_package_is_a_source_of_assets() {
    let folder = project("source");
    let bytes = build(&folder, SCRIPTS).unwrap().bytes;
    let package = Package::from_bytes(bytes, SCRIPTS).unwrap();
    let name = |name| Name::new(name).unwrap();
    let missing = package.read(&name("models/bus.glb"), 10);
    assert_eq!(missing, Err(assets::Error::Missing));
    assert_eq!(package.read(&name("models/car.glb"), 3).unwrap().len(), 3);
    let error = package.read(&name("models/car.glb"), 2).unwrap_err();
    assert_eq!(error.to_string(), "is larger than 2 bytes");
    let found = package.list(&name("models"), 10).unwrap();
    assert!(found.iter().any(|entry| entry.name == "car.glb"));
    assert!(package.list(&name("models"), 0).is_err());
    // `Assets` takes it like any other source.
    let _: Box<dyn Source> = Box::new(package);
}

#[test]
fn the_same_content_gives_the_same_bytes() {
    let first = build(&project("same-1"), SCRIPTS).unwrap().bytes;
    // Made in another order, at another time, and with other permissions.
    let folder = Temp::new("same-2");
    for (name, bytes) in FILES.iter().rev() {
        folder.write(name, bytes);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let all = fs::Permissions::from_mode(0o777);
        fs::set_permissions(folder.join("models/car.glb"), all).unwrap();
    }
    assert!(build(&folder, SCRIPTS).unwrap().bytes == first);

    // The bytes themselves, so that a change of the format is noticed on every
    // system: the first file, up to the settings, and the end.
    let start = b"PK\x03\x04\x14\0\x08\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x0c\0\0\0isotope.toml";
    assert_eq!(first[..start.len()], *start);
    let end = &first[first.len() - 22..];
    assert_eq!(end[..12], *b"PK\x05\x06\0\0\0\0\x06\0\x06\0");
}

#[test]
fn files_that_are_not_in_a_folder_give_the_same_package() {
    let folder = project("not-in-folder");
    let more = [
        "models/car.blend",
        "maps/.hidden.map",
        "maps/.git/a.map",
        ".git/config",
        "README.md",
        "other/a.map",
        "maps.map",
    ];
    for name in more {
        folder.write(name, b"more");
    }
    let built = build(&folder, SCRIPTS).unwrap();

    let paths = more.into_iter().chain(FILES.iter().map(|(name, _)| *name));
    let (names, left_out) = choose(paths, SCRIPTS).unwrap();
    assert_eq!(left_out, built.left_out);
    let chosen: Vec<_> = names.iter().map(|name| name.as_str()).collect();
    assert_eq!(
        chosen,
        FILES.iter().map(|(name, _)| *name).collect::<Vec<_>>()
    );
    // In any order.
    let files = names.into_iter().rev().map(|name| {
        let bytes = fs::read(folder.join(name.as_str())).unwrap();
        (name, bytes)
    });
    let files: Vec<_> = files.collect();
    assert!(build_from(files.clone(), SCRIPTS).unwrap() == built.bytes);

    // What a stranger's repository can have.
    for path in [
        "maps/../a.map",
        "maps//a.map",
        "maps/a\\b.map",
        "maps/a\n.map",
    ] {
        let chosen = choose([path], SCRIPTS);
        assert!(chosen.is_err() || chosen.unwrap().0.is_empty(), "{path:?}");
    }
    let many: Vec<_> = (0..=MAX_FILES).map(|n| format!("maps/{n}.map")).collect();
    let error = choose(many.iter().map(|name| &**name), SCRIPTS).unwrap_err();
    assert_eq!(error.to_string(), "package: has more than 10000 files");

    let refuses = |more: Vec<(&str, Vec<u8>)>, message: &str| {
        let more = more.into_iter();
        let more = more.map(|(name, bytes)| (Name::new(name).unwrap(), bytes));
        let error = build_from(files.iter().cloned().chain(more).collect(), SCRIPTS).unwrap_err();
        assert!(error.to_string().contains(message), "{error}");
    };
    let large = vec![0; MAX_FILE_BYTES + 1];
    refuses(
        vec![("maps/big.map", large)],
        "maps/big.map: is larger than 67108864 bytes",
    );
    refuses(vec![("maps/start.map", Vec::new())], "is there twice");
    refuses(vec![("models/a.exe", Vec::new())], "is not a kind of file");
    refuses(vec![("maps/Start.map", Vec::new())], "upper and lower case");
    let many = many.iter().map(|name| (&**name, Vec::new())).collect();
    refuses(many, "has more than 10000 files");
    let error = build_from(Vec::new(), SCRIPTS).unwrap_err();
    assert_eq!(error.to_string(), "isotope.toml: does not exist");
}

#[test]
fn addresses_are_those_of_repositories_without_passwords() {
    for (typed, repository, folder) in [
        (
            "https://example.com/ada/props",
            "https://example.com/ada/props",
            None,
        ),
        (
            " https://example.com:8443/a.git/\n",
            "https://example.com:8443/a.git",
            None,
        ),
        (
            "https://example.com/a%20b/@c",
            "https://example.com/a%20b/@c",
            None,
        ),
        ("ssh://example.com/~ada/a", "ssh://example.com/~ada/a", None),
        (
            "ssh://git@example.com:22/a",
            "ssh://git@example.com:22/a",
            None,
        ),
        (
            "git@example.com:ada/a.git",
            "ssh://git@example.com/ada/a.git",
            None,
        ),
        (
            "git@example.com:/ada/a/",
            "ssh://git@example.com/ada/a",
            None,
        ),
        (
            "git@example.com:a#b/c/",
            "ssh://git@example.com/a",
            Some("b/c"),
        ),
        (
            "https://example.com/a/#b",
            "https://example.com/a",
            Some("b"),
        ),
    ] {
        let address = Address::typed(typed).unwrap_or_else(|| panic!("{typed}"));
        assert_eq!(
            (address.repository(), address.folder()),
            (repository, folder)
        );
        assert_eq!(Address::new(&address), Some(address));
        assert!(looks_like_one(typed), "{typed}");
    }
    let long = format!("https://example.com/{}", "a".repeat(280));
    assert!(Address::typed(&long).is_some());
    assert!(Address::typed(&(long + "a")).is_none());

    for wrong in [
        "http://example.com/a",
        "git://example.com/a",
        "file:///home/a",
        "HTTPS://example.com/a",
        "ext::https://example.com/a",
        "https://ada@example.com/a",
        "https://ada:secret@example.com/a",
        "ssh://ada:secret@example.com/a",
        "ada:secret@example.com:a",
        "https://example.com/a?token=secret",
        "https://example.com",
        "https:///a",
        "https://-example.com/a",
        "ssh://-oProxyCommand=a/b",
        "ssh://-a@example.com/b",
        "ssh://@example.com/b",
        "ssh://a@b@example.com/b",
        "-a@example.com:b",
        "git@-oProxyCommand:b",
        "git@example.com:",
        "https://%2da/b",
        "https://example.com:/a",
        "https://example.com:0/a",
        "https://example.com:65536/a",
        "https://example.com:+1/a",
        "https://example.com//a",
        "https://example.com/../a",
        "https://example.com/a%0ab",
        "https://example.com/a%7f",
        "https://example.com/a%+1",
        "https://example.com/a%\u{e9}",
        "https://example.com/a%2",
        "https://example.com/a b",
        "https://example.com/a\nb",
        "https://example.com/a\"b",
        "https://example.com/a'b",
        "https://example.com/a\\b",
        "https://ex\u{e4}mple.com/a",
        "https://example.com/a#",
        "https://example.com/a#/b",
        "https://example.com/a#b//c",
        "https://example.com/a#b/./c",
        "https://example.com/a#../b",
        "https://example.com/a#b/-c",
        "https://example.com/a#b#c",
        "https://example.com/a#b:c",
        "https://example.com/a#b*",
    ] {
        assert!(Address::typed(wrong).is_none(), "{wrong}");
        assert!(Address::new(wrong).is_none(), "{wrong}");
        assert!(looks_like_one(wrong), "{wrong}");
    }
    for file in [
        "",
        "city-props.package",
        "my game/a@b.package",
        "C:\\a@b.package",
        "packages/a@b:c.package",
    ] {
        assert!(!looks_like_one(file), "{file}");
        assert!(Address::typed(file).is_none(), "{file}");
    }
}

#[test]
fn building_says_what_is_missing() {
    let folder = project("missing");
    let error_with = |old: &str, new: &str| {
        assert!(SETTINGS.contains(old));
        folder.write("isotope.toml", SETTINGS.replace(old, new).as_bytes());
        let error = build(&folder, SCRIPTS).unwrap_err();
        assert_eq!(error.file, "isotope.toml");
        (error.message, error.fix.unwrap())
    };
    for (line, name) in [
        ("author = \"Ada\"\n", "author"),
        ("license = \"MIT\"\n", "license"),
        ("version = \"1.2.0\"\n", "version"),
    ] {
        let (message, fix) = error_with(line, "");
        assert!(
            message.contains(&format!("missing field `{name}`")),
            "{message}"
        );
        assert!(fix.starts_with(&format!("add {name}: ")), "{fix}");
    }
    let (message, _) = error_with("\"Ada\"", "\"\"");
    assert!(message.contains("expected one line"), "{message}");
    let (message, fix) = error_with("engine = \"0.1.0\"\n", "");
    assert!(message.contains("which version of Isotope"), "{message}");
    assert!(fix.starts_with("add engine = "), "{fix}");
    let (message, fix) = error_with("City props", "City: props");
    assert!(message.contains("name"), "{message}");
    assert!(fix.contains("works as a folder"), "{fix}");
    let (message, _) = error_with("maps/start.map", "maps/other.map");
    assert_eq!(message, "the start map \"maps/other.map\" does not exist");
    let (message, _) = error_with("wood =", "\"../wood\" =");
    assert!(message.contains("no slashes"), "{message}");

    fs::remove_file(folder.join("isotope.toml")).unwrap();
    let error = build(&folder, SCRIPTS).unwrap_err();
    assert_eq!(error.to_string(), "isotope.toml: does not exist");
}

#[cfg(unix)]
#[test]
fn building_does_not_follow_links_out_of_the_project() {
    use std::os::unix::fs::symlink;
    let outside = Temp::new("outside");
    outside.write("secret.map", b"secret");
    let folder = project("links");
    let fails = |link: &str, target: &Path| {
        symlink(target, folder.join(link)).unwrap();
        let error = build(&folder, SCRIPTS).unwrap_err().to_string();
        fs::remove_file(folder.join(link)).unwrap();
        assert!(error.starts_with(&format!("{link}: is a link")), "{error}");
    };
    fails("maps/link.map", &outside.join("secret.map"));
    fails("maps/folder", &outside);
    fails("sounds", &outside);
    // Would never end if it was followed.
    fails("maps/again", &folder.join("maps"));

    // One that stays inside is the file that it leads to.
    symlink("start.map", folder.join("maps/same.map")).unwrap();
    let bytes = build(&folder, SCRIPTS).unwrap().bytes;
    let package = Package::from_bytes(bytes, SCRIPTS).unwrap();
    assert_eq!(read(&package, "maps/same.map").unwrap(), b"a map");
}

#[test]
fn only_files_that_the_engine_reads_are_accepted() {
    let refuses = |name: &str, message: &str| {
        let error = refused(&zip_with(&[entry(name, b"")])).to_string();
        assert!(error.contains(message), "{name}: {error}");
    };
    // Sorted after the start map, because that is checked first.
    let not_a_name = "is not a name for an asset";
    refuses("models/../../a.glb", not_a_name);
    refuses("/models/a.glb", not_a_name);
    refuses("models\\a.glb", not_a_name);
    refuses("models/C:a.glb", not_a_name);
    refuses("models/aux.glb", not_a_name);
    refuses("models/a.glb.", not_a_name);
    refuses("models//a.glb", not_a_name);
    refuses("models/", not_a_name);
    refuses(&format!("models/{}.glb", "a".repeat(65)), not_a_name);
    refuses("models/a\0.glb", not_a_name);

    let not_a_kind = "is not a kind of file that the engine reads there";
    for name in [
        "models/a.dll",
        "models/a.glb.exe",
        "models/a",
        "models/glb",
        "scripts/a.so",
        "textures/a.glb",
    ] {
        refuses(name, not_a_kind);
    }
    refuses(
        "plugins/a.wasm",
        "is not in a folder that a package can have",
    );
    refuses("readme.toml", "is not in a folder that a package can have");
    let error = refused(&zip_with(&[entry("models/a.dll", b"")]));
    assert_eq!(error.fix.unwrap(), "use a file that ends in glb, toml");
    let error = refused(&zip_with(&[entry("plugins/a.map", b"")]));
    assert_eq!(
        error.fix.unwrap(),
        format!("use one of {}", FOLDERS.join(", "))
    );

    refuses("maps/start.map", "is there twice");
    refuses("maps/another.map", "are not sorted");
    refuses("maps/start.map/a.map", "is a file and a folder");
    let two = [entry("models/A.glb", b""), entry("models/a.glb", b"")];
    let error = refused(&zip_with(&two)).to_string();
    assert!(error.contains("only by upper and lower case"), "{error}");
}

#[test]
fn a_zip_file_that_is_no_package_is_refused() {
    let file = entry("models/a.glb", b"1234");
    let good = zip_with(&[file]);
    assert!(Package::from_bytes(&good, SCRIPTS).is_ok());
    let expect = |bytes: &[u8], message: &str| {
        let error = refused(bytes).to_string();
        assert!(error.contains(message), "{error}");
    };

    let method = CompressionMethod::DEFLATE;
    expect(&zip_with(&[Entry { method, ..file }]), "is compressed");
    // What a link has in a ZIP file.
    let permissions = Some(0o120777);
    let link = Entry {
        permissions,
        ..file
    };
    expect(&zip_with(&[link]), "is a link");
    let name = b"models/\xff.glb";
    expect(&zip_with(&[Entry { name, ..file }]), "not UTF-8");

    expect(&zip(&[file]), "isotope.toml: does not exist");
    expect(
        &zip(&[entry("isotope.toml", b"")]),
        "missing field `format`",
    );
    expect(b"", "is not a package");
    expect(b"PK", "is not a package");
    // A program with a package behind it, and a package with more behind it.
    expect(&[b"\x7fELF", &good[..]].concat(), "does not follow");
    expect(&[&good[..], b"more"].concat(), "is not a package");

    // Two files that share their bytes, as in a ZIP bomb.
    let list = |bytes: &[u8]| {
        bytes
            .windows(4)
            .rposition(|at| at == b"PK\x01\x02")
            .unwrap()
    };
    let mut shared = zip_with(&[file, entry("models/b.glb", b"1234")]);
    let last = list(&shared);
    let first = last - 46 - file.name.len();
    shared.copy_within(first + 42..first + 46, last + 42);
    expect(&shared, "models/b.glb: does not follow");
    // A size that is larger than the package.
    let mut large = good.clone();
    let last = list(&large);
    for size in [20, 24] {
        large[last + size..][..4].copy_from_slice(&1_000_000u32.to_le_bytes());
    }
    expect(&large, "holds something that is not in its list");
    for size in [20, 24] {
        large[last + size..][..4].copy_from_slice(&100_000_000u32.to_le_bytes());
    }
    expect(&large, "models/a.glb: is larger than");
}

#[test]
fn too_many_files_are_refused() {
    let names: Vec<_> = (0..MAX_FILES)
        .map(|n| format!("models/{n:05}.glb"))
        .collect();
    let files: Vec<_> = names.iter().map(|name| entry(name, b"")).collect();
    assert!(Package::from_bytes(zip_with(&files[2..]), SCRIPTS).is_ok());
    let error = refused(&zip_with(&files[1..])).to_string();
    assert_eq!(error, "package: has more than 10000 files");
}

/// Programs that unpack a ZIP file from its start only see what stands before each
/// file, and would get something else.
#[test]
fn a_file_can_not_say_two_things_about_itself() {
    let good = zip_with(&[entry("models/a.glb", b"1234")]);
    let package = Package::from_bytes(&good, SCRIPTS).unwrap();
    assert!(read(&package, "models/a.glb").is_ok());
    let starts = good.windows(4).enumerate();
    let mut starts = starts.filter(|(_, at)| *at == b"PK\x03\x04");
    let (start, _) = starts.next_back().unwrap();
    // Encrypted, no sizes behind it, compressed, the sizes, and the name.
    for (at, value) in [(6, 9), (6, 0), (8, 8), (18, 2), (22, 2), (37, b'b')] {
        let mut bytes = good.clone();
        assert_ne!(bytes[start + at], value);
        bytes[start + at] = value;
        let package = Package::from_bytes(&bytes, SCRIPTS).unwrap();
        let error = read(&package, "models/a.glb").unwrap_err().to_string();
        assert!(error.contains("described in two ways"), "{at}: {error}");
    }
    // The same in the list.
    let mut bytes = good.clone();
    let list = good.windows(4).rposition(|at| at == b"PK\x01\x02").unwrap();
    bytes[list + 8] |= 1;
    let error = refused(&bytes).to_string();
    assert!(error.contains("is compressed or encrypted"), "{error}");
}

/// Whatever happens to a package on its way, it never gives wrong content.
#[test]
fn damage_is_noticed() {
    let bytes = build(&project("damage"), SCRIPTS).unwrap().bytes;
    let check = |bytes: &[u8]| {
        let Ok(package) = Package::from_bytes(bytes, SCRIPTS) else {
            return 0;
        };
        let right = FILES
            .iter()
            .filter(|(name, content)| match read(&package, name) {
                Ok(found) => {
                    assert_eq!(found, *content, "{name}");
                    true
                }
                Err(_) => false,
            });
        right.count()
    };
    assert_eq!(check(&bytes), FILES.len());
    let mut noticed = 0;
    for at in 0..bytes.len() {
        assert_eq!(check(&bytes[..at]), 0);
        for bit in 0..8 {
            let mut bytes = bytes.clone();
            bytes[at] ^= 1 << bit;
            noticed += usize::from(check(&bytes) < FILES.len());
        }
    }
    // The rest is in parts that say nothing about the content, such as times.
    assert!(noticed > bytes.len() * 8 / 2, "{noticed}");
}
