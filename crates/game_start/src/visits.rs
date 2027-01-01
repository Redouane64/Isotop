// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Gets the game of a server that the player doesn't have: asks the player, downloads it
//! and opens it. Everything about it stays apart from the player's own games.

use std::error::Error;
use std::fs::File;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use std::time::Duration;

use content::Maps;
use game_client::Notice;
use game_client::session::{Past, SessionError};
use game_client::transfer::Transfer;
use game_shared::protocol::Offer;
use modules::Registry;
use packages::{Content, Downloads, FinishError, Partial};
use script_api::{Barrier, Languages};
use settings::Settings;
use texts::Text;

use crate::says::*;
use crate::{Games, Line, Options};

/// What a program needs to play the games of servers.
pub struct Visits {
    pub downloads: Downloads,
    /// The modules of the program once more, because every game takes its own.
    pub assemble: Box<dyn Fn() -> Result<Registry, Box<dyn Error>>>,
    /// Their names.
    pub modules: Vec<&'static str>,
    /// The options of the player's own game, to go back to it.
    pub home: Box<dyn Fn() -> Result<Options, Box<dyn Error>>>,
    /// Whether the player's own game has a start menu. Otherwise the program ends with the
    /// game of the server.
    pub has_menu: bool,
    /// The only renderer that may be used, if the player named one.
    pub renderer: Option<String>,
}

impl Visits {
    /// To play the game in this file on the server that gave it.
    pub(crate) fn options(
        &self,
        registry: &mut Registry,
        content: File,
        server: Visited,
        password: String,
        user_folder: Option<&Path>,
    ) -> Result<Options, Box<dyn Error>> {
        let languages: Languages = registry.take().unwrap_or_default();
        let endings: Vec<_> = languages.file_endings().collect();
        match registry.take() {
            Ok(Barrier(restrict)) => *registry.slot() = restrict(&languages),
            // This program only runs scripts that the player has chosen themselves.
            Err(_) => tracing::warn!("the scripts of this server don't run in this program"),
        }
        let content = Content::open_download(content, &endings)?;
        let project = content.project(&self.modules)?;
        let game_folder = user_folder.map(|folder| {
            project::game_folder(&server_folder(folder, &server.name), &project.settings.name)
        });
        let settings = Settings::open_visited(user_folder, game_folder.as_deref(), &project)?;
        Ok(Options {
            connect: Some(server.written),
            password,
            // It has the keys of the servers.
            user_folder: user_folder.map(Into::into),
            game_folder,
            maps: Maps {
                project: Some(project),
            },
            renderer: self.renderer.clone(),
            settings,
            language: texts::system_language(),
            is_exported: true,
            ..Options::default()
        })
    }
}

/// Where the player's files for the games of this server are. A server chooses what its
/// game is called, so they can't be where those of the player's own games are.
fn server_folder(user_folder: &Path, server: &str) -> PathBuf {
    let name = project::revision(server.as_bytes());
    user_folder.join("servers").join(name)
}

#[derive(Clone)]
pub(crate) struct Visited {
    /// As the player wrote it, perhaps with a fingerprint.
    written: String,
    /// The same however it was written.
    name: String,
}

/// How long a question shows before someone can answer it.
pub(crate) const READ_FIRST: Duration = Duration::from_millis(500);

/// On the way to the game of a server.
pub(crate) struct Visit {
    server: Visited,
    step: Step,
    now: Duration,
    /// Why the player can't play there without it.
    why: Option<SessionError>,
    /// What the player goes on from, if they already played on an earlier map.
    past: Option<Past>,
}

enum Step {
    Asking(Box<Transfer>),
    /// The player has to decide. They see it since then.
    Offered(Offer, Duration),
    Accepted(Offer),
    Downloading(Box<Download>),
}

struct Download {
    offer: Offer,
    transfer: Transfer,
    /// `None` only while it is being finished.
    file: Option<Partial>,
    /// How much of it was there when this connection began.
    before: u64,
    /// It was wrong once, so all of it is fetched again.
    is_second: bool,
}

impl Visit {
    pub fn new(
        games: &Games,
        server: String,
        why: SessionError,
        past: Option<Past>,
    ) -> Result<Self, Box<dyn Error>> {
        let line = games.call(&server)?;
        Ok(Self {
            server: Visited {
                written: server,
                name: line.name,
            },
            now: Duration::ZERO,
            step: Step::Asking(Box::new(Transfer::ask(line.transport, line.address)?)),
            why: Some(why),
            past,
        })
    }

    pub fn server(&self) -> &Visited {
        &self.server
    }

    pub fn take_past(&mut self) -> Option<Past> {
        self.past.take()
    }

    /// The player wants the game. Just after it shows, a key can still be meant for what was
    /// there before.
    pub fn accept(&mut self) {
        if let Step::Offered(offer, since) = &self.step
            && self.now >= *since + READ_FIRST
        {
            self.step = Step::Accepted(offer.clone());
        }
    }

    /// Goes on. Returns the game once it is there.
    pub fn update(
        &mut self,
        games: &Games,
        downloads: &Downloads,
        now: Duration,
    ) -> Result<Option<File>, Box<dyn Error>> {
        self.now = now;
        match &mut self.step {
            Step::Asking(transfer) => {
                transfer.update(now)?;
                match transfer.offer() {
                    None => {}
                    Some(None) => {
                        return Err(self.why.take().map_or(NOT_PLAYING.into(), Into::into));
                    }
                    Some(Some(offer)) => {
                        // The player agreed to exactly these bytes before.
                        if let Some(file) = downloads.find(&offer.sha256) {
                            return Ok(Some(file));
                        }
                        self.step = Step::Offered(offer.clone(), now);
                    }
                }
            }
            Step::Offered(..) => {}
            Step::Accepted(offer) => {
                let offer = offer.clone();
                return self.download(games, downloads, offer, false);
            }
            Step::Downloading(download) => {
                let updated = download.transfer.update(now);
                let Some(file) = &mut download.file else {
                    return Ok(None);
                };
                file.add(&download.transfer.take())?;
                let is_second = download.is_second;
                match updated {
                    // Something had arrived on this connection, so it is worth to try again.
                    Err(SessionError::Lost) if file.len() > download.before => {
                        let offer = download.offer.clone();
                        // Nobody else can go on with the file before this lets it go.
                        download.file = None;
                        return self.download(games, downloads, offer, is_second);
                    }
                    updated => updated?,
                }
                if !download.transfer.is_done() {
                    return Ok(None);
                }
                let offer = download.offer.clone();
                let Some(file) = download.file.take() else {
                    return Ok(None);
                };
                match file.finish() {
                    Ok(file) => return Ok(Some(file)),
                    // Another server can have left a wrong start.
                    Err(FinishError::WrongChecksum) if !is_second => {
                        return self.download(games, downloads, offer, true);
                    }
                    Err(error) => return Err(error.into()),
                }
            }
        }
        Ok(None)
    }

    /// Starts to download the game, or goes on with what is there.
    fn download(
        &mut self,
        games: &Games,
        downloads: &Downloads,
        offer: Offer,
        is_second: bool,
    ) -> Result<Option<File>, Box<dyn Error>> {
        let file = match downloads.start(&offer.sha256, offer.size) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                let file = downloads.find(&offer.sha256);
                return file.map(Some).ok_or_else(|| error.into());
            }
            file => file?,
        };
        let Line {
            transport, address, ..
        } = games.call(&self.server.written)?;
        tracing::info!(bytes = offer.size, have = file.len(), "downloading a game");
        self.step = Step::Downloading(Box::new(Download {
            transfer: Transfer::fetch(transport, address, offer.clone(), file.len())?,
            offer,
            before: file.len(),
            file: Some(file),
            is_second,
        }));
        Ok(None)
    }

    pub fn question(&self) -> Option<String> {
        let is_open = matches!(self.step, Step::Offered(..));
        is_open.then(|| in_words(&self.notice()))
    }

    /// What the player sees meanwhile.
    pub fn notice(&self) -> Notice {
        let text = |text: &'static str| Text::new(text).with("server", &self.server.name);
        let (lines, progress) = match &self.step {
            Step::Asking(_) => (vec![text(ASKING)], None),
            Step::Offered(offer, _) | Step::Accepted(offer) => {
                let game = text(OFFERED).with("name", &offer.name);
                let made = Text::new(MADE_BY).with("author", &offer.author);
                let lines = vec![
                    game.with("version", &offer.version),
                    made.with("license", &offer.license),
                    Text::new(CAN_DOWNLOAD).with("size", size(offer.size)),
                    ANSWERS.into(),
                ];
                (lines, None)
            }
            Step::Downloading(download) => {
                let Download {
                    offer, transfer, ..
                } = &**download;
                let done = transfer.progress();
                let far = Text::new(DOWNLOADED).with("done", size(done));
                let lines = vec![
                    text(DOWNLOADING).with("name", &offer.name),
                    far.with("size", size(offer.size)),
                    CAN_STOP.into(),
                ];
                (lines, Some((done as f64 / offer.size as f64) as f32))
            }
        };
        Notice {
            lines,
            progress,
            secret: None,
        }
    }
}

pub(crate) fn in_words(notice: &Notice) -> String {
    let lines: Vec<_> = notice.lines.iter().map(Text::to_string).collect();
    lines.join("\n")
}

/// For people to read.
fn size(bytes: u64) -> String {
    match bytes as f64 / 1e6 {
        mb if mb < 1.0 => format!("{} kB", bytes.div_ceil(1000)),
        mb => format!("{mb:.1} MB"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_easy_to_read() {
        let sizes = [1, 1000, 999_000, 1_000_000, 34_250_000].map(size);
        assert_eq!(sizes, ["1 kB", "1 kB", "999 kB", "1.0 MB", "34.2 MB"]);
    }

    /// Otherwise a server could read and change what belongs to the player's own game, by
    /// calling its game the same.
    #[test]
    fn a_game_from_a_server_has_its_own_folder() {
        let (user, name) = (Path::new("user"), project::Line::new("My game").unwrap());
        let own = project::game_folder(user, &name);
        let [a, b] = ["a:1", "b:1"].map(|s| project::game_folder(&server_folder(user, s), &name));
        assert!(
            !a.starts_with(&own) && !own.starts_with(&a) && a != b,
            "{a:?}"
        );
    }
}
