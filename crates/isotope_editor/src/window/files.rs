// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The texts of the project for the panels that show them, and pictures of its menus. The
//! window reads the texts when it looks for a new version of the map. A thread draws one
//! picture at a time, and only while a panel asks for it.

use super::*;
use crate::menu_picture::{Wanted as MenuPicture, draw};
use crate::used_files::find_used_files;
use assets::{Name, Source, Stamp};
use editor_api::{FilePicture, FileText, Files, PictureOf, TextFile};
use script_api::Languages;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::mpsc::TryRecvError;
use ui_egui::egui::load::SizedTexture;
use ui_egui::egui::{ColorImage, TextureHandle, TextureOptions};

/// It needs no graphics card, whose OpenGL belongs to the thread of the window.
const RENDERER: &str = "soft";

#[derive(Default)]
pub struct ProjectFiles {
    /// Those of the open map. They come with the map, so they stay when nothing is in view.
    view_scripts: Vec<TextFile>,
    /// The same, sorted, for what `used_by_map` says.
    used_by_map: Option<Vec<String>>,
    /// Looks for them again, because a file has changed.
    finding: Option<Receiver<Vec<String>>>,
    /// Whether to do so, or once more.
    is_use_old: bool,
    pub languages: Languages,
    /// Whether the last frame asked for any of the rest.
    is_in_view: bool,
    list: Option<Vec<TextFile>>,
    problem: Option<String>,
    /// Another one means that a file has changed.
    stamps: Vec<Option<Stamp>>,
    /// Those that the last frame asked for, once they have been read.
    texts: BTreeMap<String, Option<Result<FileText, String>>>,
    wanted: Option<PictureOf>,
    drawing: Option<Drawing>,
    /// What was drawn last.
    drawn: Option<Version>,
    /// What the thread has drawn since the last frame.
    new: Option<Result<ColorImage, String>>,
    picture: Option<Result<TextureHandle, String>>,
    /// What this frame asked for.
    asked: RefCell<BTreeSet<String>>,
    asked_picture: RefCell<Option<PictureOf>>,
    has_asked: Cell<bool>,
}

/// What a picture shows, and the files that it was made from.
#[derive(Clone, PartialEq)]
struct Version {
    of: PictureOf,
    stamps: Vec<Option<Stamp>>,
}

struct Drawing {
    version: Version,
    news: Receiver<Result<ColorImage, String>>,
}

impl Files for ProjectFiles {
    fn list(&self) -> Option<&[TextFile]> {
        self.has_asked.set(true);
        self.list.as_deref()
    }

    fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    fn read(&self, file: &str) -> Option<Result<&FileText, &str>> {
        self.has_asked.set(true);
        self.asked.borrow_mut().insert(file.into());
        let text = self.texts.get(file)?.as_ref()?;
        Some(text.as_ref().map_err(String::as_str))
    }

    fn view_scripts(&self) -> &[TextFile] {
        &self.view_scripts
    }

    fn used_by_map(&self) -> Option<&[String]> {
        self.used_by_map.as_deref()
    }

    fn new_scripts(&self, folder: &str, name: &str) -> Vec<(String, String)> {
        let new = self.languages.beginnings(folder, name).into_iter();
        let new = new.map(|(ending, text)| (format!("{folder}/{name}.{ending}"), text));
        new.collect()
    }

    fn picture(&self, wanted: &PictureOf) -> FilePicture<'_> {
        if menu_of(&wanted.file).is_none() {
            return FilePicture::None;
        }
        self.has_asked.set(true);
        self.asked_picture.replace(Some(wanted.clone()));
        // The old one stays until the new one is there.
        let drawn = self.drawn.as_ref();
        let is_same = drawn.is_some_and(|drawn| drawn.of.file == wanted.file);
        match self.picture.as_ref().filter(|_| is_same) {
            None => FilePicture::Loading,
            Some(Ok(picture)) => FilePicture::Ready(SizedTexture::from_handle(picture)),
            Some(Err(why)) => FilePicture::Failed(why),
        }
    }
}

/// `main` for `menus/main.toml`.
fn menu_of(file: &str) -> Option<&str> {
    file.strip_prefix("menus/")?.strip_suffix(".toml")
}

impl ProjectFiles {
    /// `languages` are those of scripts.
    pub fn new(languages: Languages) -> Self {
        Self {
            languages,
            ..Self::default()
        }
    }

    /// Reads everything again that is in view. Returns whether something has changed.
    fn check(&mut self, workspace: &Workspace, project: &str) -> bool {
        if !self.is_in_view {
            return false;
        }
        let mut is_new = false;
        let problem = match list(workspace, project) {
            Ok((list, stamps)) => {
                is_new |= replace(&mut self.list, Some(list));
                if replace(&mut self.stamps, stamps) {
                    (is_new, self.is_use_old) = (true, true);
                }
                None
            }
            Err(error) => Some(error.to_string()),
        };
        is_new |= replace(&mut self.problem, problem);
        for (file, text) in &mut self.texts {
            let read = read(workspace, project, file).map_err(|error| error.to_string());
            is_new |= replace(text, Some(read));
        }
        is_new
    }

    /// What belongs to the open map, once it has been read.
    pub fn take_map(&mut self, view_scripts: Vec<TextFile>, used: Option<Vec<String>>) {
        self.view_scripts = view_scripts;
        self.used_by_map = used;
        // What is being found can be of the map before, but also of a file that is newer.
        self.is_use_old |= self.finding.take().is_some();
    }

    pub fn leave_map(&mut self) {
        self.view_scripts.clear();
        (self.used_by_map, self.finding) = (None, None);
    }

    /// Finds on a thread what the map uses now. The map itself brings this along, but not
    /// every menu that changes.
    fn find_used(&mut self, workspace: &Path, project: &str, map: &str) -> io::Result<()> {
        // Without it, the map has not been read.
        if self.used_by_map.is_none() || self.finding.is_some() || !self.is_use_old {
            return Ok(());
        }
        self.is_use_old = false;
        let (sender, used) = channel();
        let (workspace, project, map) = (workspace.to_owned(), project.to_owned(), map.to_owned());
        let work = move || {
            let context = crate::context(workspace);
            // After a mistake, the last ones stay.
            if let Ok(files) = find_used_files(&context, &project, &map) {
                let _ = sender.send(files);
            }
        };
        let thread = std::thread::Builder::new().name("used files".into());
        thread.spawn(work)?;
        self.finding = Some(used);
        Ok(())
    }

    /// Takes over what threads have found and drawn. Returns whether there was anything.
    pub fn follow(&mut self) -> bool {
        let is_new = self.follow_used();
        self.follow_drawing() || is_new
    }

    fn follow_used(&mut self) -> bool {
        let Some(finding) = &self.finding else {
            return false;
        };
        let found = finding.try_recv();
        if let Err(TryRecvError::Empty) = found {
            return false;
        }
        self.finding = None;
        found.is_ok_and(|used| replace(&mut self.used_by_map, Some(used)))
    }

    fn follow_drawing(&mut self) -> bool {
        let Some(drawing) = &self.drawing else {
            return false;
        };
        let drawn = match drawing.news.try_recv() {
            Ok(drawn) => drawn,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err("drawing the picture failed".into()),
        };
        self.drawn = self.drawing.take().map(|drawing| drawing.version);
        self.new = Some(drawn);
        true
    }

    /// Before a frame.
    pub fn upload(&mut self, context: &egui::Context) {
        if let Some(new) = self.new.take() {
            let load = |image| context.load_texture("file", image, TextureOptions::LINEAR);
            self.picture = Some(new.map(load));
        }
    }

    /// After a frame. Draws what panels asked for in it, if that has changed. Returns whether
    /// there is something new to read.
    pub fn go_on(&mut self, workspace: &Path, project: &str) -> io::Result<bool> {
        let was_in_view = std::mem::replace(&mut self.is_in_view, self.has_asked.take());
        if !self.is_in_view {
            if was_in_view {
                *self = Self {
                    view_scripts: std::mem::take(&mut self.view_scripts),
                    used_by_map: self.used_by_map.take(),
                    languages: self.languages.clone(),
                    ..Self::default()
                };
            }
            return Ok(false);
        }
        let asked = self.asked.take();
        self.wanted = self.asked_picture.take();
        let is_new = !was_in_view || asked.iter().any(|file| !self.texts.contains_key(file));
        self.texts.retain(|file, _| asked.contains(file));
        for file in asked {
            self.texts.entry(file).or_default();
        }
        if self.wanted.is_none() {
            (self.drawing, self.drawn, self.picture) = (None, None, None);
        }
        let Some(of) = self.wanted.clone().filter(|_| !is_new) else {
            return Ok(is_new);
        };
        let version = Version {
            of,
            stamps: self.stamps.clone(),
        };
        if self.drawing.is_none() && self.drawn.as_ref() != Some(&version) {
            self.drawing = Some(Drawing::start(workspace.into(), project.into(), version)?);
        }
        Ok(false)
    }

    pub fn is_loading(&self) -> bool {
        self.drawing.is_some() || self.finding.is_some()
    }
}

type Listed = (Vec<TextFile>, Vec<Option<Stamp>>);

fn list(workspace: &Workspace, project: &str) -> Result<Listed, Error> {
    let opened = workspace.open(project)?;
    let files = opened.text_files().map_err(|error| error.inside(project))?;
    let stamp = |name: &str| opened.files().stamp(&Name::new(name).ok()?);
    let stamps = files.keys().map(|name| stamp(name)).collect();
    let files = files.iter().map(|(name, package)| TextFile {
        name: name.to_string(),
        package: package.map(|package| package.to_string()),
    });
    Ok((files.collect(), stamps))
}

fn read(workspace: &Workspace, project: &str, file: &str) -> Result<FileText, Error> {
    let (bytes, package) = workspace.read_file(project, file)?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| Error::failed(format!("{project}/{file} is not UTF-8 text")))?;
    // As with the map, it can be seen where nothing can be written.
    let steps = match package {
        Some(_) => Ok((0, 0)),
        None => workspace.steps(FileKind::File, project, file),
    };
    Ok(FileText {
        text: text.lines().flat_map(|line| [line, "\n"]).collect(),
        revision: revision(&bytes),
        steps: steps.unwrap_or_default(),
    })
}

impl Drawing {
    fn start(workspace: PathBuf, project: String, version: Version) -> io::Result<Self> {
        let (sender, news) = channel();
        let PictureOf {
            file,
            size,
            language,
        } = version.of.clone();
        let work = move || {
            let context = crate::context(workspace);
            let wanted = MenuPicture {
                folder: &project,
                menu: menu_of(&file).unwrap_or_default(),
                size,
                focus: 1,
                playing: None,
                language,
                renderer: Some(RENDERER.into()),
            };
            let drawn = draw(&context, wanted).map(|drawn| {
                let Image {
                    width,
                    height,
                    rgba,
                } = &drawn.image;
                ColorImage::from_rgba_unmultiplied([*width as usize, *height as usize], rgba)
            });
            // The panel may be closed by now.
            let _ = sender.send(drawn.map_err(|error| error.to_string()));
        };
        let thread = std::thread::Builder::new().name("menu picture".into());
        thread.spawn(work)?;
        Ok(Self { version, news })
    }
}

impl Editor {
    pub(super) fn check_files(&mut self) -> bool {
        let shown = &mut self.shown;
        let (Some(project), Ok(workspace)) = (&shown.project, self.context.get()) else {
            return false;
        };
        let is_new = shown.files.check(workspace, project);
        let found = (shown.files).find_used(&shown.workspace, project, &shown.name);
        if let Err(error) = found {
            tracing::warn!(%error, "the files that the map uses can be old");
        }
        is_new
    }

    /// Tells a part of a module what its command answered.
    pub(super) fn run_for(&mut self, asker: Asker, request: Request) {
        let call = Call {
            command: &request.command,
            input: request.input.clone(),
            confirmed: false,
        };
        let result = self.commands.run(&mut self.context, call);
        let answer = result.as_ref();
        match asker {
            Asker::Panel(panel) => self.added.panels.0[panel].answer(&request, answer),
            Asker::Files(editor) => self.added.editors.0[editor].answer(&request, answer),
        }
        self.show_result(&request.command, result);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const SETTINGS: &str = "format = 1\nname = \"Game\"\nversion = \"0.1.0\"\nauthor = \"Ada\"\n\
        license = \"MIT\"\nengine = \"0.1.0\"\nstart_map = \"maps/start.map\"\n\
        start_menu = \"main\"\n";
    const MAP: &str = "isotope-map 1\nspawn at 2 2 0\n\
        box min 0 0 -1 max 8 8 0 texture floor\n";

    #[test]
    fn what_the_map_uses_follows_a_menu() {
        let name = format!("isotope-used-{}", std::process::id());
        let workspace = std::env::temp_dir().join(name);
        let game = workspace.join("game");
        fs::create_dir_all(game.join("maps")).unwrap();
        fs::create_dir_all(game.join("menus")).unwrap();
        fs::write(game.join("isotope.toml"), SETTINGS).unwrap();
        fs::write(game.join("maps/start.map"), MAP).unwrap();
        fs::write(game.join("menus/main.toml"), "panels = [{}]").unwrap();
        fs::write(game.join("menus/more.toml"), "panels = [{}]").unwrap();

        let context = crate::context(workspace.clone());
        let mut files = ProjectFiles {
            is_in_view: true,
            ..Default::default()
        };
        files.take_map(Vec::new(), Some(Vec::new()));
        let mut used = || {
            files.check(context.get().unwrap(), "game");
            files
                .find_used(&workspace, "game", "maps/start.map")
                .unwrap();
            let start = Instant::now();
            while files.finding.is_some() {
                assert!(start.elapsed().as_secs() < 60, "it takes too long");
                files.follow();
                std::thread::sleep(Duration::from_millis(1));
            }
            files.used_by_map.clone().unwrap()
        };
        assert_eq!(used(), ["isotope.toml", "menus/main.toml"]);
        let more = "like = \"more\"\npanels = [{}]";
        fs::write(game.join("menus/main.toml"), more).unwrap();
        assert_eq!(
            used(),
            ["isotope.toml", "menus/main.toml", "menus/more.toml"]
        );
        fs::remove_dir_all(workspace).unwrap();
    }
}
