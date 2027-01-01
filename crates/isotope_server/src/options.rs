// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What whoever runs the server wants, from the command line and from a file.

use crate::stage::Recording;
use game_shared::protocol::{MAX_PASSWORD, MAX_PLAYERS, MAX_SERVER_NAME};
use packages::Content;
use project::{Checked, Line, MapPath, Number, Rule, SettingsFile, ShortName};
use serde::de::{Deserializer, Error as _, Visitor};
use serde_spanned::Spanned;
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use world::Value;

/// `crates/modules/tests/licenses.rs` writes this file.
const LICENSES: &str = include_str!("../licenses.txt");

const HELP: &str = "\
isotope-server [options]
isotope-server --administer HOST[:PORT][#FINGERPRINT] [--password-file FILE] [COMMAND...]
                         send this command to a server that runs elsewhere, or all lines of
                         the standard input. The password is the first line of the file. The
                         server logs the fingerprint of its key when it starts

  --settings FILE        read everything here, passwords, the order of maps and the rules
                         of the game from a file, as docs/servers.md explains. What the
                         command line says wins
  --listen ADDRESS:PORT  where to wait for players (default 0.0.0.0:27500)
  --project FOLDER       play the game in this folder instead of the built-in one
  --map NAME             the map to play, such as maps/start.map in a project
                         (default: the one that opens first)
  --players NUMBER       how many may join (default 16)
  --players-per-address NUMBER
                         how many may join from one address (default: half of them, at
                         least 4)
  --key-folder FOLDER    where the server's key is, in server.key (default: your own
                         folder for Isotope)
  --cheats               let players cheat, such as going anywhere at once
  --downloads NUMBER     how many kB per second the server sends at most to players who
                         don't have the project and download it (default 1000). They
                         get all maps and everything else in it but the folders scripts
                         and groups. 0 offers nothing
  --record FOLDER        keep a file of each map that is played, from which the game can
                         run again. It has no names, texts or addresses of players
  --record-texts         record their names and what they write too. Tell them before
  --licenses             show the licenses of everything in this program

Keep the server's key secret, and take it along when you move the server, or
players are warned.";

/// For an exported server, after its name.
const EXPORTED_HELP: &str =
    "  --administer HOST[:PORT][#FINGERPRINT] [--password-file FILE] [COMMAND...]
                         send this command to a server that runs elsewhere, or all lines of
                         the standard input. The password is the first line of the file. The
                         server logs the fingerprint of its key when it starts
  --settings FILE        read everything here, passwords, the order of maps and the rules
                         of the game from a file, as docs/servers.md explains. What the
                         command line says wins
  --listen ADDRESS:PORT  where to wait for players (default 0.0.0.0:27500)
  --map NAME             the map to play (default: the one that opens first)
  --players NUMBER       how many may join (default 16)
  --players-per-address NUMBER
                         how many may join from one address (default: half of them, at
                         least 4)
  --key-folder FOLDER    where the server's key is, in server.key (default: your own
                         folder for this game)
  --cheats               let players cheat, such as going anywhere at once
  --record FOLDER        keep a file of each map that is played, from which the game can
                         run again. It has no names, texts or addresses of players
  --record-texts         record their names and what they write too. Tell them before
  --licenses             show the licenses of everything in this program

Keep the server's key secret, and take it along when you move the server, or
players are warned.";

/// It has passwords, so it has no `Debug`.
pub struct Options {
    /// Where the file was.
    #[cfg(unix)]
    settings: Option<PathBuf>,
    /// For people. Empty if the server has none.
    pub name: String,
    pub password: Option<String>,
    pub players: usize,
    /// `None` for the usual number.
    pub players_per_address: Option<usize>,
    pub listen: SocketAddr,
    pub project: Option<PathBuf>,
    /// The one to start with, from the command line.
    pub map: Option<String>,
    /// Those to play one after another. They may not exist.
    pub maps: Vec<String>,
    /// In kB per second.
    pub downloads: u32,
    pub cheats: bool,
    /// Whether people who look for a server find this one.
    pub is_visible: bool,
    pub key_folder: Option<PathBuf>,
    pub administration_password: Option<String>,
    pub recording: Option<Recording>,
    /// For the scripts of the game.
    pub rules: BTreeMap<String, Value>,
}

impl Options {
    /// Warns if others could read a password in the file.
    pub fn warn_about_readers(&self) {
        #[cfg(unix)]
        if (self.password.is_some() || self.administration_password.is_some())
            && let Some(path) = &self.settings
            && std::fs::metadata(path).is_ok_and(|found| {
                std::os::unix::fs::PermissionsExt::mode(&found.permissions()) & 0o077 != 0
            })
        {
            let file = file_name(path);
            tracing::warn!(
                file,
                "other users of this computer may read the passwords in it, try chmod 600"
            );
        }
    }
}

pub enum Asked {
    /// Only to print this.
    Text(String),
    Serve(Box<Options>),
}

/// What the command line says.
#[derive(Default)]
struct Arguments {
    settings: Option<PathBuf>,
    listen: Option<SocketAddr>,
    project: Option<PathBuf>,
    map: Option<String>,
    players: Option<usize>,
    players_per_address: Option<usize>,
    key_folder: Option<PathBuf>,
    cheats: bool,
    downloads: Option<u32>,
    record: Option<PathBuf>,
    record_texts: bool,
}

/// `content` is the game of an exported server.
pub fn options(
    mut args: impl Iterator<Item = String>,
    content: Option<&Content>,
) -> Result<Asked, Box<dyn Error>> {
    let help = || match content {
        Some(content) => {
            let (name, version) = (&*content.settings.name, &*content.settings.version);
            format!("Server of {name} {version}\n\n{EXPORTED_HELP}")
        }
        None => HELP.into(),
    };
    let mut given = Arguments::default();
    while let Some(name) = args.next() {
        match name.as_str() {
            "--help" => return Ok(Asked::Text(help())),
            "--licenses" => {
                let credits = content.map(Content::credits).unwrap_or_default();
                return Ok(Asked::Text(format!("{LICENSES}{credits}")));
            }
            "--cheats" => {
                given.cheats = true;
                continue;
            }
            "--record-texts" => {
                given.record_texts = true;
                continue;
            }
            _ => {}
        }
        let mut value = || args.next().ok_or(format!("{name} needs a value"));
        let wrong = |v: &str, needed| format!("{name} needs {needed}, not {v:?}");
        match name.as_str() {
            "--settings" => given.settings = Some(value()?.into()),
            "--listen" => {
                let v = value()?;
                given.listen = Some(v.parse().map_err(|_| wrong(&v, AddressRule::EXPECTED))?);
            }
            "--project" if content.is_none() => given.project = Some(value()?.into()),
            "--map" => given.map = Some(value()?),
            "--key-folder" => given.key_folder = Some(value()?.into()),
            "--record" => given.record = Some(value()?.into()),
            "--downloads" if content.is_none() => {
                let v = value()?;
                given.downloads = Some(v.parse().map_err(|_| wrong(&v, "a whole number"))?);
            }
            "--players" => {
                let v = value()?;
                given.players = Some(v.parse().map_err(|_| wrong(&v, "a whole number"))?);
            }
            "--players-per-address" => {
                let v = value()?;
                let number = v.parse().ok().filter(|number| *number > 0);
                let number = number.ok_or_else(|| wrong(&v, "a whole number from 1"))?;
                given.players_per_address = Some(number);
            }
            _ => return Err(format!("unknown option {name:?}\n\n{}", help()).into()),
        }
    }
    let has_texts = given.record_texts;
    let file = match &given.settings {
        Some(path) => read(path, content.is_some())?,
        None => File::default(),
    };
    let options = combine(given, file);
    if options.recording.is_none() && has_texts {
        return Err("--record-texts needs --record and a folder".into());
    }
    Ok(Asked::Serve(Box::new(options)))
}

/// The command line wins over the file.
fn combine(given: Arguments, file: File) -> Options {
    let folder = given.settings.as_deref().and_then(Path::parent);
    let beside = |path: PathBuf| folder.unwrap_or(Path::new("")).join(path);
    let count = |number: Players| number.0 as usize;
    let players = given.players.or(file.players.map(count)).unwrap_or(16);
    let per_address = given
        .players_per_address
        .or(file.players_per_address.map(count));
    let listen = file.listen.map(|address| {
        let address = address.parse();
        address.expect("the rule has checked it")
    });
    let in_file = file.project.map(|path| beside(path.into_inner()));
    let maps = file.maps.iter().map(|map| map.to_string());
    let record_in = file.recording.folder.map(beside);
    let has_texts = given.record_texts || file.recording.texts;
    let recording = given.record.or(record_in);
    let recording = recording.map(|folder| Recording { folder, has_texts });
    let rules = file.rules.into_iter();
    Options {
        name: file.name.as_deref().unwrap_or_default().into(),
        password: file.password.map(|password| password.0),
        players,
        players_per_address: per_address,
        listen: given
            .listen
            .or(listen)
            .unwrap_or(([0, 0, 0, 0], game_shared::DEFAULT_PORT).into()),
        project: given.project.or(in_file),
        map: given.map,
        maps: maps.collect(),
        downloads: given
            .downloads
            .or(file.downloads.map(|number| number.into_inner().0))
            .unwrap_or(1000),
        cheats: given.cheats || file.cheats,
        is_visible: file.visible.unwrap_or(true),
        key_folder: given.key_folder.or(file.key_folder.map(beside)),
        administration_password: file.administration.password.map(|password| password.0),
        recording,
        rules: rules
            .map(|(name, value)| (name.to_string(), value.0))
            .collect(),
        #[cfg(unix)]
        settings: given.settings,
    }
}

/// It has passwords, so it has no `Debug`.
#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
struct File {
    name: Option<Checked<ServerNameRule>>,
    password: Option<Password<1>>,
    players: Option<Players>,
    players_per_address: Option<Players>,
    listen: Option<Checked<AddressRule>>,
    project: Option<Spanned<PathBuf>>,
    maps: Vec<MapPath>,
    downloads: Option<Spanned<Number<0, { i32::MAX as u32 }>>>,
    cheats: bool,
    visible: Option<bool>,
    key_folder: Option<PathBuf>,
    administration: Administration,
    recording: RecordingTable,
    rules: BTreeMap<ShortName, RuleValue>,
}

#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields, expecting = "a table")]
struct Administration {
    /// It opens everything, so it can't be too easy to guess.
    password: Option<Password<8>>,
}

/// Whether and where to record.
#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields, expecting = "a table")]
struct RecordingTable {
    folder: Option<PathBuf>,
    texts: bool,
}

impl SettingsFile for File {
    const FILE: &str = "server.toml";
}

/// What errors and the log call the file. A full path could name a person.
fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into()
}

fn read(path: &Path, is_exported: bool) -> Result<File, project::Error> {
    let fail = |line, message: String, fix: Option<&str>| project::Error {
        file: file_name(path),
        line,
        message,
        fix: fix.map(String::from),
    };
    let bytes = assets::read_file(path, File::MAX_BYTES);
    let bytes = bytes.map_err(|error| fail(None, error.to_string(), None))?;
    let file: File = project::parse(&bytes).map_err(|error| project::Error {
        file: file_name(path),
        ..error
    })?;
    if is_exported {
        let project = file.project.as_ref().map(|value| ("project", value.span()));
        let downloads = file
            .downloads
            .as_ref()
            .map(|value| ("downloads", value.span()));
        if let Some((key, span)) = project.or(downloads) {
            let line = project::line_at(&bytes, span.start);
            let message = format!("this server has a game in it, so it can't use {key}");
            return Err(fail(Some(line), message, Some("remove the line")));
        }
    }
    Ok(file)
}

type Players = Number<1, { MAX_PLAYERS as u32 }>;

struct ServerNameRule;

impl Rule for ServerNameRule {
    const EXPECTED: &str = "one line of 1 to 64 bytes without spaces around it, and not only \
        invisible characters";

    fn allows(text: &str) -> bool {
        text.len() <= MAX_SERVER_NAME && Line::new(text).is_some()
    }
}

struct AddressRule;

impl Rule for AddressRule {
    const EXPECTED: &str = "an address and a port, such as 0.0.0.0:27500";

    fn allows(text: &str) -> bool {
        text.parse::<SocketAddr>().is_ok()
    }
}

/// It has no `Debug`, and no error repeats it, so that it cannot end up in a log.
struct Password<const MIN: usize>(String);

impl<'de, const MIN: usize> serde::Deserialize<'de> for Password<MIN> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer).ok();
        let text = text.filter(|text| (MIN..=MAX_PASSWORD).contains(&text.len()));
        text.map(Self).ok_or_else(|| {
            D::Error::custom(format!(
                "this can't be the password, expected {MIN} to {MAX_PASSWORD} bytes in quotation \
                 marks"
            ))
        })
    }
}

struct RuleValue(Value);

impl<'de> serde::Deserialize<'de> for RuleValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Any;
        impl Visitor<'_> for Any {
            type Value = RuleValue;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                let max = world::MAX_KEPT_TEXT;
                write!(f, "a number, true, false or a text of up to {max} bytes")
            }

            fn visit_bool<E>(self, value: bool) -> Result<RuleValue, E> {
                Ok(RuleValue(value.into()))
            }

            fn visit_i64<E>(self, number: i64) -> Result<RuleValue, E> {
                Ok(RuleValue((number as f64).into()))
            }

            fn visit_f64<E: serde::de::Error>(self, number: f64) -> Result<RuleValue, E> {
                match number.is_finite() {
                    true => Ok(RuleValue(number.into())),
                    false => Err(E::invalid_value(
                        serde::de::Unexpected::Float(number),
                        &self,
                    )),
                }
            }

            fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<RuleValue, E> {
                match text.len() <= world::MAX_KEPT_TEXT {
                    true => Ok(RuleValue(text.into())),
                    false => Err(E::invalid_length(text.len(), &self)),
                }
            }
        }
        deserializer.deserialize_any(Any)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A folder with settings.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str, text: &str) -> Self {
            let name = format!("isotope-settings-{name}-{}", std::process::id());
            let folder = Self(std::env::temp_dir().join(name));
            fs::create_dir_all(&folder.0).unwrap();
            fs::write(folder.file(), text).unwrap();
            folder
        }

        fn file(&self) -> PathBuf {
            self.0.join("my.toml")
        }

        fn options(&self, arguments: &[&str]) -> Result<Options, String> {
            let file = self.file();
            let settings = ["--settings", file.to_str().unwrap()];
            serve(settings.iter().chain(arguments))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn serve<'a>(arguments: impl IntoIterator<Item = &'a &'a str>) -> Result<Options, String> {
        let arguments = arguments.into_iter().map(|text| text.to_string());
        match options(arguments, None) {
            Ok(Asked::Serve(options)) => Ok(*options),
            Ok(Asked::Text(text)) => panic!("{text}"),
            Err(error) => Err(project::explain(&*error)),
        }
    }

    /// The one in `docs/servers.md`, which has every key.
    fn documented() -> String {
        let text = include_str!("../../../docs/servers.md").replace('\r', "");
        let file = text.split("```toml\n").nth(1).unwrap();
        file.split("```").next().unwrap().into()
    }

    #[test]
    fn the_documented_file_sets_everything() {
        let folder = Folder::new("all", &documented());
        let options = folder.options(&[]).unwrap();
        assert_eq!(options.name, "Friday night");
        assert_eq!(options.password.as_deref(), Some("open sesame"));
        assert_eq!(
            (options.players, options.players_per_address),
            (12, Some(3))
        );
        assert_eq!(options.listen, ([0, 0, 0, 0], 27501).into());
        assert_eq!(options.project, Some(folder.0.join("my-game")));
        assert_eq!(options.maps, ["maps/hill.map", "maps/race.map"]);
        assert_eq!(options.map, None);
        assert_eq!(options.downloads, 500);
        assert!(options.cheats && !options.is_visible);
        assert_eq!(options.key_folder, Some(folder.0.join("keys")));
        let administration = options.administration_password.as_deref();
        assert_eq!(administration, Some("a much longer secret"));
        let recording = Recording {
            folder: folder.0.join("recordings"),
            has_texts: true,
        };
        assert_eq!(options.recording, Some(recording));
        let rules: [(&str, Value); 3] = [
            ("friendly-fire", false.into()),
            ("greeting", "Welcome!".into()),
            ("round-minutes", 15.0.into()),
        ];
        let rules = rules.map(|(name, value)| (name.to_string(), value));
        assert_eq!(options.rules, BTreeMap::from(rules));
    }

    #[test]
    fn the_command_line_wins() {
        let folder = Folder::new("wins", &documented());
        let arguments = [
            "--players 20 --players-per-address 5 --listen 127.0.0.1:1 --project other",
            "--map maps/c.map --downloads 0 --key-folder here --record there",
        ];
        let arguments: Vec<&str> = arguments.iter().flat_map(|a| a.split(' ')).collect();
        let options = folder.options(&arguments).unwrap();
        assert_eq!(
            (options.players, options.players_per_address),
            (20, Some(5))
        );
        assert_eq!(options.listen, ([127, 0, 0, 1], 1).into());
        assert_eq!(options.project, Some("other".into()));
        assert_eq!(options.map.as_deref(), Some("maps/c.map"));
        assert_eq!(options.downloads, 0);
        assert_eq!(options.key_folder, Some("here".into()));
        assert_eq!(options.recording.unwrap().folder, Path::new("there"));
    }

    #[test]
    fn everything_is_optional() {
        let folder = Folder::new("empty", "");
        for options in [folder.options(&[]), serve(&[])] {
            let options = options.unwrap();
            assert_eq!((options.players, options.players_per_address), (16, None));
            assert_eq!(options.listen, ([0, 0, 0, 0], 27500).into());
            assert_eq!(options.downloads, 1000);
            assert!(options.is_visible);
            assert!(options.name.is_empty() && !options.cheats && options.rules.is_empty());
            assert!(options.password.is_none() && options.administration_password.is_none());
            assert_eq!(options.recording, None);
            assert!(options.project.is_none() && options.key_folder.is_none());
        }
    }

    #[test]
    fn a_mistake_is_explained_with_its_line() {
        let long = "a".repeat(65);
        let long_rule = "a".repeat(257);
        for (wrong, expected) in [
            ("colour = 1", "unknown field `colour`"),
            ("name = ''", "1 to 64 bytes"),
            (&format!("name = '{long}'"), "1 to 64 bytes"),
            ("name = \"a\\nb\"", "1 to 64 bytes"),
            ("players = 0", "from 1 to 32"),
            ("players = '16'", "from 1 to 32"),
            ("players-per-address = 33", "from 1 to 32"),
            ("listen = 'localhost'", "such as 0.0.0.0:27500"),
            ("project = 1", "expected path"),
            ("maps = ['a.map']", "a file in the maps folder"),
            ("maps = ['maps/../../a.map']", "a file in the maps folder"),
            ("maps = 'maps/a.map'", "expected a sequence"),
            ("downloads = -1", "from 0 to"),
            ("cheats = 'no'", "expected a boolean"),
            ("visible = 'no'", "expected a boolean"),
            ("key-folder = true", "expected path"),
            ("administration = 1", "expected a table"),
            ("[administration]\nuser = 'a'", "unknown field `user`"),
            ("recording = 'a'", "expected a table"),
            ("[recording]\nfolders = 'a'", "unknown field `folders`"),
            ("[rules]\nRound = 1", "small letters"),
            ("[rules]\nround = inf", "a number, true, false or a text"),
            ("[rules]\nround = [1]", "a number, true, false or a text"),
            (&format!("[rules]\na = '{long_rule}'"), "up to 256 bytes"),
            ("name = ", "my.toml"),
        ] {
            let folder = Folder::new("wrong", &format!("# Mine\n{wrong}"));
            let error = folder.options(&[]).err().expect(wrong);
            let line = 2 + wrong.matches('\n').count();
            assert!(error.contains(expected), "{wrong}: {error}");
            let start = format!("my.toml, line {line}: ");
            assert!(error.starts_with(&start), "{wrong}: {error}");
        }
    }

    #[test]
    fn an_error_never_repeats_a_password() {
        let long = "12345678".repeat(9);
        for (text, expected) in [
            (format!("password = '{long}'"), "1 to 64 bytes"),
            ("password = 12345678".into(), "1 to 64 bytes"),
            ("password = ['12345678']".into(), "1 to 64 bytes"),
            ("password = 12345678x".into(), "line 1"),
            ("password = '12345678".into(), "line 1"),
            ("password = ''".into(), "1 to 64 bytes"),
            (
                "[administration]\npassword = '1234567'".into(),
                "8 to 64 bytes",
            ),
            (
                "[administration]\npassword = 12345678".into(),
                "8 to 64 bytes",
            ),
        ] {
            let folder = Folder::new("password", &text);
            let error = folder.options(&[]).err().expect(&text);
            assert!(error.contains(expected), "{text}: {error}");
            assert!(!error.contains("1234567"), "{text}: {error}");
        }
    }

    #[test]
    fn a_file_that_cannot_be_settings_is_refused() {
        let folder = Folder::new("large", &"# much\n".repeat(10_000));
        let error = folder.options(&[]).err().unwrap();
        assert!(error.contains("my.toml: is larger"), "{error}");
        fs::remove_file(folder.file()).unwrap();
        let error = folder.options(&[]).err().unwrap();
        assert_eq!(error, "my.toml: does not exist");
    }

    #[test]
    fn an_exported_server_keeps_its_game() {
        for (key, text) in [("project", "project = 'a'"), ("downloads", "downloads = 1")] {
            let folder = Folder::new("exported", &format!("players = 2\n{text}"));
            assert!(read(&folder.file(), false).is_ok());
            let error = read(&folder.file(), true).err().unwrap();
            assert_eq!(error.line, Some(2));
            assert!(error.message.ends_with(key), "{error}");
        }
    }
}
