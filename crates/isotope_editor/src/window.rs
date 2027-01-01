// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The window: a map in 3D that follows every change of its file, whoever makes
//! it. `docs/editor.md` explains it to people.

mod acts;
mod apart;
mod bars;
mod dialog;
mod docking;
mod entities;
mod entity_rows;
mod files;
mod flat;
mod follow;
mod gizmo;
mod guides;
mod hearing;
mod light;
mod limits;
mod links;
mod listing;
mod look;
mod marks;
mod menus;
mod model_view;
mod models;
mod path_rows;
mod pictures;
mod play_menu;
mod pointing;
mod properties;
mod question;
mod ribbon;
mod ride;
mod scripts;
mod seen;
mod sheet;
mod tabs;
mod tool;
mod views;

use crate::crashes::CrashReports;
use crate::import::{Convert, convert};
use crate::maps::{Quality, maps_of, other_problems};
use crate::point::Point;
use crate::screenshot::open;
use crate::serve::{Assemble, Session, serve};
use crate::trial::{Trial, in_words};
use crate::view::{self, Eyes, Wanted};
use apart::Apart;
use assets::{Name, Source};
use commands::{Call, Commands, Context, Error};
use dialog::{Answer, Dialog, Then};
use docking::{Docking, Pane};
use editor_api::{
    Action, FileEditors, Mark, MenuEntries, Mouse, Open, Panels, Request, Thing, Tools, place,
};
use entities::EntityList;
use files::ProjectFiles;
use follow::{LastLight, News, Warning, Work};
use game_client::scene::{Scene, camera};
use game_client::versions::LastVersions;
use game_client::view::View;
use gizmo::InFront;
use glam::Vec3;
use light::Lights;
use links::{Known, Of};
use look::{Bounds, Look};
use map_api::{Entity, Map, Mover};
use marks::Marks;
use mcp::Question;
use menus::Menus;
use models::Models;
use modules::Registry;
use physics_api::PlayerState;
use pictures::Pictures;
use platform_api::{App, AppResult, Event, Flow, Key, MouseButton, Window};
use play_menu::PlayMenu;
use pointing::Note;
use project::{FileKind, LastView, MapPath, Project, WindowLayout, Workspace, revision};
use properties::Properties;
use question::Asked;
use render_api::{Camera, Frame, Image, RenderError, Renderer, Renderers};
use script_api::{Languages, MAX_SOURCE_BYTES};
use seen::Sees;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashSet};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use tabs::Tabs;
use tool::{Hand, Sight};
use ui_egui::Egui;
use ui_egui::egui::containers::menu::MenuConfig;
use ui_egui::egui::{
    self, Align, CentralPanel, Layout, Panel, PopupCloseBehavior, RichText, ScrollArea, Sense,
    Stroke, TextEdit,
};
use views::{ENTITY, LINE, REACH, SELECTED, Views};

/// How often to look whether the map has changed.
const CHECK: Duration = Duration::from_millis(250);
/// How often to look whether more of a new version is ready.
const CHECK_WORK: Duration = Duration::from_millis(50);
/// The same for the next picture of a model that moves. They come every 50 ms.
const CHECK_MOVING: Duration = Duration::from_millis(15);
/// The commands behind the buttons and keys.
const UNDO: &str = "undo-map";
const REDO: &str = "redo-map";
/// Tries out the map.
const PLAY_KEY: Key = Key::Function(5);
/// Moves the camera to what is selected.
const FOCUS_KEY: Key = Key::Letter('F');
/// Opens the menus, as Alt does by itself.
const MENU_KEY: Key = Key::Function(10);

pub struct Editor {
    commands: Commands,
    context: Context,
    renderers: Renderers,
    renderer: Option<Box<dyn Renderer>>,
    egui: Egui,
    size: [u32; 2],
    /// The part of the window that shows the map in 3D, in pixels.
    free: egui::Rect,
    pointer: egui::Pos2,
    look: Look,
    /// Where to look once the map is there, if not from its spawn.
    last: Option<Look>,
    /// Where the camera was at the last check, and what the project keeps of that.
    rested: Option<LastView>,
    kept: Option<LastView>,
    docking: Docking,
    /// As with the camera: at the last check, and what the project keeps.
    rested_layout: Option<WindowLayout>,
    kept_layout: Option<WindowLayout>,
    views: Views,
    added: Added,
    held: HashSet<Key>,
    frame_at: Option<Duration>,
    checked_at: Option<Duration>,
    /// Whether the last check could not read the project or the map.
    has_failed: bool,
    /// Whether the last frame no longer shows how things are.
    is_outdated: bool,
    /// Something is new in the last frame. Some parts only fit into their new place in
    /// the one after it.
    settles: bool,
    /// Whether what it showed of the map moves by itself.
    is_moving: bool,
    shown: Shown,
    scene: Option<Scene>,
    /// What the last frame showed of its models.
    versions: LastVersions,
    work: Option<Work>,
    last_light: LastLight,
    agents: Option<Agents>,
    /// What agents can use, and where the secret is shown.
    assemble: Assemble,
    terminal: fn() -> Box<dyn Write>,
    /// Alt is held, and nothing else happened since.
    is_alt_alone: bool,
    /// Another window was in front, and no click has brought this one back yet.
    is_away: bool,
    /// What keys asked for since the last frame, which still has to take in what was written.
    pressed: Vec<Ask>,
    /// Something was typed since the last frame, so there will be another one. Nobody can
    /// say yet whether everything is saved.
    has_typed: bool,
    /// The window closes after this frame.
    is_over: bool,
    /// This program, which can also play and run commands.
    program: PathBuf,
    trial: Option<Trial>,
    /// What Blender does.
    convert: Arc<Convert>,
}

/// What the panels say.
struct Shown {
    workspace: PathBuf,
    /// None before people open or make one.
    project: Option<String>,
    /// All that there are, from when the menu was opened.
    projects: Vec<String>,
    /// What people write to make another one.
    new_folder: String,
    new_author: String,
    maps: Vec<String>,
    /// Parts of maps that were saved.
    groups: Vec<String>,
    /// The open map.
    name: String,
    /// Of the version that is shown or being prepared.
    revision: String,
    text: String,
    /// The lines of the version before that, to find what changed.
    lines: HashSet<String>,
    /// The numbers of those that changed.
    new: HashSet<usize>,
    /// Names the version of the scripts, which bring types of entities, and of the view
    /// scripts with the choice of them.
    scripts: String,
    /// Names the versions of the models that the map places.
    placed_models: String,
    map: Option<Arc<Map>>,
    /// The version that `map` was read from.
    map_revision: String,
    map_text: String,
    entity: Option<usize>,
    /// The line of what is selected with the tool.
    line: Option<usize>,
    /// The chosen point of a path there, from 0.
    point: Option<usize>,
    /// The lines of all that is selected, in the order in which people selected them.
    selection: Vec<usize>,
    /// The map is new, and `entity` was that of `line` before. The shapes there can
    /// now belong to another.
    follows_line: bool,
    /// Properties shows the entity and not its shape at `line`, because that has just
    /// become a part of it.
    shows_owner: bool,
    /// About the entities of `map`.
    known: Known,
    list: EntityList,
    properties: Properties,
    /// The entity whose slider someone moves, and the share of its way.
    ride: Option<(usize, f64)>,
    lights: Lights,
    /// What the last change added or replaced.
    changed: Option<Bounds>,
    /// What an agent shows, until the person goes on.
    note: Option<Note>,
    /// Whether agents may select things here and move the view.
    may_point: bool,
    /// How many changes can be taken back, and made again.
    steps: (usize, usize),
    /// Why the newest version can't be shown.
    broken: Option<String>,
    /// Why the last thing that was asked for did not work.
    refused: Option<String>,
    /// The last command, and what it answered.
    result: Option<(String, String)>,
    warnings: Vec<Warning>,
    preparing: Option<&'static str>,
    /// How much of the final light is calculated, meanwhile.
    percent: Option<u32>,
    agents: &'static str,
    /// Whether someone tries out a map.
    is_playing: bool,
    /// The commands that don't keep the window waiting.
    apart: Apart,
    play_menu: PlayMenu,
    menus: Menus,
    pictures: Pictures,
    files: ProjectFiles,
    tabs: Tabs,
    /// The files with something that is not saved, sorted.
    unsaved: Vec<String>,
    /// A question to the person, in front of everything.
    dialog: Option<Dialog>,
    marks: Marks,
    models: Models,
}

/// What modules add.
struct Added {
    panels: Panels,
    editors: FileEditors,
    menu: MenuEntries,
    tools: Tools,
    /// The tool that is chosen, by its number.
    chosen: Option<usize>,
    hand: Hand,
}

/// Lets agents connect, until it is dropped.
struct Agents {
    goes_on: Arc<AtomicBool>,
    news: Receiver<Result<(), Error>>,
    questions: Receiver<Question>,
    asked: Option<Asked>,
    requests: Receiver<view::Request>,
    /// An agent waits to see the next frame, or to show something there.
    wanted: Option<view::Request>,
    /// When one showed something last.
    pointed_at: Option<Duration>,
}

impl Drop for Agents {
    fn drop(&mut self) {
        self.goes_on.store(false, Relaxed);
    }
}

/// What someone asked for with a button.
enum Ask {
    Play,
    /// A command that needs only the name of the map.
    Run(&'static str),
    RunWith(Request),
    /// The same for a part of a module, which gets the answer.
    RunFor(Asker, Request),
    /// The menu entry of a module, by its number.
    OfModule(usize),
    Open(String),
    /// Shows a text of the project in a tab.
    OpenFile(String),
    CloseFile(String),
    SaveFile(String),
    CloseWindow,
    /// What the person answered to the question in the middle of the window.
    Answer(Answer),
    ListProjects,
    OpenProject(String),
    CreateProject,
    LookAt(Bounds),
    StopLight,
    /// The one that runs beside the window.
    StopCommand,
    /// The tool that gets the mouse, by its number.
    ChooseTool(Option<usize>),
    Show2dViews(bool),
    ShowMarks(bool),
    ResetLayout,
    /// Those of Blender files that wait for it.
    ImportModels,
    LetAgentsConnect(bool),
    LetAgentsPoint(bool),
}

/// Which part of a module asked for a command, by its number.
#[derive(Clone, Copy)]
enum Asker {
    Panel(usize),
    Files(usize),
}

/// What the window needs of a project to start with it.
struct Opened {
    context: Context,
    /// The map to show first.
    map: String,
    last: Option<LastView>,
    docking: Docking,
    tabs: Tabs,
    marks: Marks,
    models: Models,
}

impl Opened {
    /// Nothing but the workspace, before there is a project.
    fn nothing(workspace: PathBuf) -> Self {
        Self {
            context: crate::context(workspace),
            map: String::new(),
            last: None,
            docking: Docking::new(None, std::iter::empty()),
            tabs: Tabs::default(),
            marks: Marks::default(),
            models: Models::default(),
        }
    }

    fn new(
        workspace: PathBuf,
        project: &str,
        added: &Added,
        convert: &Arc<Convert>,
    ) -> Result<Self, Error> {
        let mut context = crate::context(workspace);
        context.get_mut::<Workspace>()?.limit_to(project)?;
        let last = context.get::<Workspace>()?.last_view(project);
        let layout = context.get::<Workspace>()?.window_layout(project);
        let map = match &last {
            Some(view) => view.map.to_string(),
            None => maps_of(&context, Some(project))?.start().to_string(),
        };
        let names = added.panels.0.iter().map(|panel| panel.name());
        let tabs = match (&layout, context.get::<Workspace>()?.open(project)) {
            (Some(layout), Ok(project)) => {
                Tabs::again(&layout.open_files, &project, &added.editors)
            }
            _ => Tabs::default(),
        };
        let files = context.get::<Workspace>()?.find_files(project)?;
        Ok(Self {
            context,
            map,
            last,
            docking: Docking::new(layout.as_ref(), names),
            tabs,
            marks: Marks::new(layout.as_ref()),
            models: Models::start(files, convert.clone())?,
        })
    }
}

const FINAL_LIGHT: &str = "Preparing the final light";
/// While someone still changes a light.
const DRAFT: &str = "Showing what you change";
const STOPPED: &str = "Stopped before the final light";
const NO_AGENTS: &str = "Agents can't connect.";
const STARTING_AGENTS: &str = "Starting";

impl Editor {
    /// Without a project, people first open or make one.
    pub fn open(
        registry: &mut Registry,
        commands: Commands,
        project: Option<String>,
        workspace: PathBuf,
    ) -> Result<Self, Error> {
        let convert: Arc<Convert> = Arc::new(convert);
        let added = Added {
            panels: registry.take().unwrap_or_default(),
            editors: registry.take().unwrap_or_default(),
            menu: registry.take().unwrap_or_default(),
            tools: registry.take().unwrap_or_default(),
            chosen: None,
            hand: Hand::default(),
        };
        let Opened {
            context,
            map,
            last,
            docking,
            tabs,
            marks,
            models,
        } = match &project {
            Some(project) => Opened::new(workspace.clone(), project, &added, &convert)?,
            None => Opened::nothing(workspace.clone()),
        };
        Ok(Self {
            commands,
            context,
            renderers: registry.take().map_err(Error::failed)?,
            renderer: None,
            egui: Egui::default(),
            size: [0; 2],
            free: egui::Rect::NOTHING,
            pointer: egui::Pos2::ZERO,
            look: Look::default(),
            last: last.as_ref().map(Look::again),
            rested: None,
            kept: last,
            rested_layout: None,
            kept_layout: docking.layout().map(|layout| WindowLayout {
                open_files: tabs.names(),
                ..marks.keep(layout)
            }),
            docking,
            views: Views::default(),
            added,
            held: HashSet::new(),
            frame_at: None,
            checked_at: None,
            has_failed: false,
            is_outdated: true,
            settles: false,
            is_moving: false,
            shown: Shown {
                workspace,
                project,
                projects: Vec::new(),
                new_folder: String::new(),
                new_author: String::new(),
                maps: Vec::new(),
                groups: Vec::new(),
                name: map,
                revision: String::new(),
                text: String::new(),
                lines: HashSet::new(),
                new: HashSet::new(),
                scripts: String::new(),
                placed_models: String::new(),
                map: None,
                map_revision: String::new(),
                map_text: String::new(),
                entity: None,
                line: None,
                point: None,
                selection: Vec::new(),
                follows_line: false,
                shows_owner: false,
                known: Known::default(),
                list: EntityList::default(),
                properties: Properties::default(),
                ride: None,
                lights: Lights::default(),
                changed: None,
                note: None,
                may_point: true,
                steps: (0, 0),
                broken: None,
                refused: None,
                result: None,
                warnings: Vec::new(),
                preparing: None,
                percent: None,
                agents: NO_AGENTS,
                is_playing: false,
                apart: Apart::default(),
                play_menu: PlayMenu::default(),
                menus: Menus::default(),
                pictures: Pictures::default(),
                files: ProjectFiles::new(registry.slot::<Languages>().clone()),
                tabs,
                unsaved: Vec::new(),
                dialog: None,
                marks,
                models,
            },
            scene: None,
            versions: LastVersions::default(),
            work: None,
            last_light: LastLight::default(),
            agents: None,
            assemble: || modules::assemble(crate::MODULES),
            terminal: || Box::new(io::stdout()),
            is_alt_alone: false,
            is_away: false,
            pressed: Vec::new(),
            has_typed: false,
            is_over: false,
            program: std::env::current_exe().unwrap_or_default(),
            trial: None,
            convert,
        })
    }

    /// Lets the window say once that an earlier run crashed, and show the reports.
    pub fn tell_about_crashes(&mut self, crashes: CrashReports) {
        self.context.insert(crashes);
    }

    fn crashes(&self) -> Option<CrashReports> {
        self.context.get::<CrashReports>().ok().cloned()
    }

    /// Imports Blender files with something else than Blender, for tests.
    pub fn import_with(&mut self, convert: Arc<Convert>) -> Result<(), Error> {
        self.convert = convert;
        if let Some(project) = &self.shown.project {
            let files = self.context.get::<Workspace>()?.find_files(project)?;
            self.shown.models = Models::start(files, self.convert.clone())?;
        }
        Ok(())
    }

    /// Plays, and runs slow commands, with another program than this one, for tests.
    pub fn play_with(&mut self, program: PathBuf) {
        self.program = program;
    }

    /// Gives agents the commands of other modules, and shows the secret elsewhere, for
    /// tests.
    pub fn connect_with(&mut self, assemble: Assemble, terminal: fn() -> Box<dyn Write>) {
        (self.assemble, self.terminal) = (assemble, terminal);
    }

    pub fn is_playing(&self) -> bool {
        self.trial.is_some()
    }

    /// How the next game is played, as the button for it says.
    pub fn plays_with(&self) -> String {
        self.shown.play_menu.title()
    }

    /// Whether it shows a question about a command of an agent.
    pub fn is_asking(&self) -> bool {
        let agents = self.agents.as_ref();
        agents.is_some_and(|agents| agents.asked.is_some())
    }

    /// Whether it was told to let agents connect, and they can't yet.
    pub fn is_starting_agents(&self) -> bool {
        self.agents.is_some() && self.shown.agents == STARTING_AGENTS
    }

    /// Remembers where everything is on the screen from now on, for tests.
    pub fn watch_places(&mut self) {
        self.egui.watch_places();
    }

    /// Where a button, field or text was in the last frame, for tests. An error if there is
    /// none, or more than one.
    pub fn place_of(&self, text: &str) -> Result<[f32; 2], String> {
        self.egui.place_of(text)
    }

    /// What went wrong last, as the bottom of the window says it.
    pub fn refused(&self) -> Option<&str> {
        self.shown.refused.as_deref()
    }

    /// What an agent did here, as the bottom of the window says it.
    pub fn note(&self) -> Option<&str> {
        Some(&self.shown.note.as_ref()?.text)
    }

    /// Where the camera is, for tests.
    pub fn eye(&self) -> [f32; 3] {
        self.look.eye.to_array()
    }

    /// What it is doing, as the bottom of the window says it.
    pub fn state(&self) -> String {
        self.shown.doing()
    }

    /// What the bottom of the window says about models from Blender files.
    pub fn imports(&self) -> Vec<String> {
        let models = &self.shown.models;
        let done = models.done().map(String::from);
        let problems = models.problems().into_iter();
        let mut lines: Vec<_> = problems.map(|(_, line)| line).collect();
        lines.extend(done.into_iter().chain(models.importing()));
        lines
    }

    /// The last picture, for tests and coding agents.
    pub fn capture(&mut self) -> Option<Result<Image, RenderError>> {
        self.renderer.as_mut().map(|renderer| renderer.capture())
    }

    /// Looks for whatever changed without the window, now and then. Returns whether
    /// there is something new to show.
    fn catch_up(&mut self, now: Duration) -> AppResult<bool> {
        let mut is_new = false;
        if self.checked_at.is_none_or(|at| now >= at + CHECK) {
            self.checked_at = Some(now);
            let has_new_files = self.check_files();
            let checked = self.check();
            let failed_before = std::mem::replace(&mut self.has_failed, checked.is_err());
            is_new = match checked {
                Ok(is_new) => is_new,
                // Another program can hold a file for a moment, or be about to replace it.
                Err(_) if !failed_before => false,
                Err(error) => {
                    // So that it is shown again once it can be read.
                    self.shown.revision.clear();
                    self.shown.preparing = None;
                    self.work = None;
                    replace(&mut self.shown.broken, Some(error.to_string()))
                }
            };
            is_new |= has_new_files;
            self.keep();
        }
        is_new |= self.follow_trial();
        is_new |= self.follow_apart();
        is_new |= self.shown.pictures.follow();
        is_new |= self.shown.files.follow();
        is_new |= self.shown.models.follow();
        Ok(self.follow()? || is_new)
    }

    /// Starts the game on the open map, where the camera is.
    fn play(&mut self) {
        let shown = &mut self.shown;
        let Some(project) = shown.project.as_ref().filter(|_| self.trial.is_none()) else {
            return;
        };
        let input = shown.play_menu.input(project, &shown.name, &self.look);
        let started = Trial::start(&self.program, &shown.workspace, "play-map", &input, false);
        match started {
            Ok(trial) => self.trial = Some(trial),
            Err(error) => shown.refused = Some(format!("the game can't start: {error}")),
        }
        shown.is_playing = self.trial.is_some();
    }

    /// Returns whether the game is over since the last time.
    fn follow_trial(&mut self) -> bool {
        let Some(end) = self.trial.as_mut().and_then(Trial::end) else {
            return false;
        };
        self.trial = None;
        self.shown.is_playing = false;
        if let Err(error) = end {
            let error = in_words(&error);
            self.shown.refused = Some(format!("The game ended with an error: {error}"));
        }
        true
    }

    /// Looks for a new version of the map, and starts to prepare it.
    fn check(&mut self) -> Result<bool, Error> {
        let shown = &mut self.shown;
        let Some(project) = &shown.project else {
            let projects = self.context.get::<Workspace>()?.projects()?;
            let is_new = replace(&mut shown.projects, projects);
            return Ok(replace(&mut shown.broken, None) || is_new);
        };
        let maps = maps_of(&self.context, Some(project))?;
        let file = maps.read(&shown.name);
        let (mut scripts, mut models) = (String::new(), String::new());
        if let Some(project) = &maps.project {
            // Also counts if the map can't be read below.
            self.is_outdated |= replace(&mut shown.maps, project.map_names()?);
            self.is_outdated |= replace(&mut shown.groups, project.group_names()?);
            scripts = revision_of_scripts(project, &shown.name);
            if let Ok(file) = &file {
                models = revision_of_models(project, &String::from_utf8_lossy(file));
            }
        }
        let file = file?;
        let workspace = self.context.get::<Workspace>()?;
        // It fails where nothing can be written, such as on a disk that is read-only.
        // The map can be seen all the same, and changing it says why it can't be.
        let steps = workspace.steps(FileKind::Map, project, &shown.name);
        let is_new = replace(&mut shown.steps, steps.unwrap_or_default());
        let now = revision(&file);
        let are_others_new = replace(&mut shown.scripts, scripts);
        // Saving in Blender changes what the same map shows.
        let are_others_new = replace(&mut shown.placed_models, models) || are_others_new;
        if now == shown.revision && !are_others_new {
            return Ok(is_new);
        }
        if now != shown.revision {
            shown.revision = now;
            let text = String::from_utf8_lossy(&file);
            let new = text.lines().enumerate();
            let new = new.filter(|(_, line)| !shown.lines.contains(*line));
            let new: HashSet<usize> = new.map(|(i, _)| i + 1).collect();
            // Everything is new in a map that was just opened.
            shown.new = if shown.lines.is_empty() {
                HashSet::new()
            } else {
                new
            };
            shown.lines = text.lines().map(String::from).collect();
            shown.text = text.into_owned();
        }
        shown.preparing = Some("Reading the map");
        self.work = Some(Work::start(
            shown.workspace.clone(),
            project.clone(),
            shown.name.clone(),
            shown.new.clone(),
            self.last_light.clone(),
        )?);
        Ok(true)
    }

    /// Lets the next window open as this one is, once nobody changes that.
    fn keep(&mut self) {
        if let Err(error) = self.keep_view() {
            tracing::warn!(%error, "the next window will open elsewhere");
        }
        if let Err(error) = self.keep_layout() {
            tracing::warn!(%error, "the next window will have other panels");
        }
    }

    /// The same before this project is closed, when nothing changes any more.
    fn keep_now(&mut self) {
        // The second time, everything has rested since the first.
        self.keep();
        self.keep();
    }

    /// Lets the next window open at the same map and place, once the camera rests.
    fn keep_view(&mut self) -> Result<(), Error> {
        let shown = &self.shown;
        let Some(project) = &shown.project else {
            return Ok(());
        };
        let map = MapPath::new(&shown.name).filter(|_| shown.map.is_some());
        let view = map.map(|map| self.look.to_keep(map));
        if view.is_some() && view == self.rested && view != self.kept {
            self.kept = view.clone();
            if let Some(view) = &view {
                let workspace = self.context.get::<Workspace>()?;
                workspace.keep_view(project, view)?;
            }
        }
        self.rested = view;
        Ok(())
    }

    fn layout(&self) -> Option<WindowLayout> {
        let layout = self.docking.layout()?;
        Some(WindowLayout {
            open_files: self.shown.tabs.names(),
            ..self.shown.marks.keep(layout)
        })
    }

    /// The same for the arrangement of the panels, once nobody changes it.
    fn keep_layout(&mut self) -> Result<(), Error> {
        let Some(project) = &self.shown.project else {
            return Ok(());
        };
        let layout = self.layout();
        if layout == self.rested_layout && layout != self.kept_layout {
            self.kept_layout = layout.clone();
            if let Some(layout) = &layout {
                let workspace = self.context.get::<Workspace>()?;
                workspace.keep_window_layout(project, layout)?;
            }
        }
        self.rested_layout = layout;
        Ok(())
    }

    /// Takes over what is ready of the new version. The old one stays until then.
    /// Returns whether there was anything.
    fn follow(&mut self) -> AppResult<bool> {
        let mut is_new = false;
        while let Some(news) = self.work.as_ref().and_then(Work::news) {
            is_new = true;
            let shown = &mut self.shown;
            match news {
                News::Map {
                    map,
                    changed,
                    mistakes,
                    known,
                    view_scripts,
                    used_files,
                } => {
                    if let Some(last) = self.last.take() {
                        self.look = last;
                    } else if shown.map.is_none()
                        && let Some(spawn) = map.spawns.first()
                    {
                        let eyes = PlayerState::at(spawn.position).eye_height();
                        self.look = Look::from(spawn.position + Vec3::Z * eyes, spawn.yaw);
                    }
                    // Of a file that changed meanwhile, this is too old, so edits are refused.
                    shown.known = *known;
                    shown.files.take_map(view_scripts, used_files);
                    let (revision, text) = (shown.revision.clone(), shown.text.clone());
                    self.take_map(map, revision, text, false);
                    let shown = &mut self.shown;
                    shown.changed = changed;
                    shown.warnings = mistakes.into_iter().map(Warning::from).collect();
                    shown.preparing = Some("Preparing a preview");
                }
                News::Lights(lights) => {
                    shown.known.lights = lights;
                    if shown.lights.tries_only_entities() {
                        self.work = None;
                    }
                }
                News::Found(found) => shown.take_found(found),
                News::Warnings(warnings) => shown.warnings.extend(warnings),
                News::Contents(contents, quality) => {
                    let is_draft = self.work.as_ref().is_some_and(|work| work.is_draft);
                    let problems = shown.map.as_deref().into_iter();
                    let problems = problems.flat_map(|map| other_problems(map, &contents));
                    let problems = problems.map(|(file, error)| format!("{file}: {error}"));
                    if matches!(quality, Quality::Preview) && !is_draft {
                        shown.warnings.extend(problems.map(Warning::from));
                    }
                    if let Some(renderer) = &mut self.renderer {
                        let renderer = renderer.as_mut();
                        let new = Scene::new(renderer, *contents)?;
                        if let Some(old) = self.scene.replace(new) {
                            old.destroy(renderer);
                        }
                    }
                    shown.broken = None;
                    shown.preparing = Some(FINAL_LIGHT);
                    if matches!(quality, Quality::Full) {
                        shown.preparing = None;
                        self.work = None;
                    }
                    if is_draft {
                        shown.preparing = Some(DRAFT);
                        self.work = None;
                    }
                }
                // Writing the change says what is wrong with it.
                News::Failed(_) if self.work.as_ref().is_some_and(|work| work.is_draft) => {
                    self.work = None;
                }
                News::Failed(error) => {
                    shown.broken = Some(error);
                    shown.preparing = None;
                    self.work = None;
                }
            }
        }
        let is_final = self.shown.preparing == Some(FINAL_LIGHT);
        let percent = self.work.as_ref().filter(|_| is_final).map(Work::percent);
        is_new |= replace(&mut self.shown.percent, percent);
        let Some(agents) = &mut self.agents else {
            return Ok(is_new);
        };
        // The server withdraws a question when its agent goes or the time is up.
        is_new |= agents.asked.take_if(|asked| !asked.is_open()).is_some();
        if agents.asked.is_none()
            && let Ok(question) = agents.questions.try_recv()
        {
            agents.asked = Some(Asked::new(question));
            is_new = true;
        }
        if agents.wanted.is_none()
            && let Ok(wanted) = agents.requests.try_recv()
        {
            agents.wanted = Some(wanted);
            // The agent may just have changed the map.
            self.checked_at = None;
            is_new = true;
        }
        match agents.news.try_recv() {
            Ok(Ok(())) => self.shown.agents = "Agents can connect. The terminal says how.",
            Ok(Err(error)) => {
                self.shown.refused = Some(error.to_string());
                self.let_agents_connect(false)?;
            }
            Err(_) => return Ok(is_new),
        }
        Ok(true)
    }

    fn let_agents_connect(&mut self, wanted: bool) -> AppResult<()> {
        self.agents = None;
        self.shown.agents = NO_AGENTS;
        let Some(project) = self.shown.project.clone().filter(|_| wanted) else {
            return Ok(());
        };
        let goes_on = Arc::new(AtomicBool::new(true));
        let (sender, news) = channel();
        let (asker, questions) = channel();
        let (eyes, requests) = channel();
        let going_on = goes_on.clone();
        let session = Session {
            project,
            workspace: self.shown.workspace.clone(),
            json: false,
            assemble: self.assemble,
            window: Some(Eyes(eyes)),
            crashes: self.crashes(),
        };
        let terminal = self.terminal;
        let work = move || {
            let on_start = || drop(sender.send(Ok(())));
            let ask = |question| drop(asker.send(question));
            let goes_on = || going_on.load(Relaxed);
            if let Err(error) = serve(session, &mut terminal(), on_start, ask, goes_on) {
                let _ = sender.send(Err(error));
            }
        };
        let thread = std::thread::Builder::new().name("agents".into());
        thread.spawn(work)?;
        self.shown.agents = STARTING_AGENTS;
        self.agents = Some(Agents {
            goes_on,
            news,
            questions,
            asked: None,
            requests,
            wanted: None,
            pointed_at: None,
        });
        Ok(())
    }

    fn show_result(&mut self, command: &str, result: Result<Value, Error>) {
        match result {
            Ok(result) => self.shown.result = Some((command.into(), format!("{result:#}"))),
            Err(error) => self.shown.refused = Some(error.to_string()),
        }
        self.checked_at = None;
    }

    /// Leaves everything as it is if that fails.
    fn open_project(&mut self, window: &mut dyn Window, project: String) -> AppResult<()> {
        let workspace = self.shown.workspace.clone();
        let opened = Opened::new(workspace, &project, &self.added, &self.convert);
        let opened = match opened {
            Ok(opened) => opened,
            Err(error) => {
                self.shown.refused = Some(error.to_string());
                return Ok(());
            }
        };
        self.keep_now();
        // They may work only in the project that they were let into.
        self.let_agents_connect(false)?;
        self.answer(window, Ask::Open(opened.map))?;
        let crashes = self.crashes();
        self.context = opened.context;
        if let Some(crashes) = crashes {
            self.context.insert(crashes);
        }
        self.last = opened.last.as_ref().map(Look::again);
        (self.rested, self.kept) = (None, opened.last);
        self.docking = opened.docking;
        self.shown.marks = opened.marks;
        self.shown.models = opened.models;
        self.shown.list = EntityList::default();
        self.shown.maps.clear();
        self.shown.project = Some(project);
        self.shown.pictures = Pictures::default();
        let languages = std::mem::take(&mut self.shown.files.languages);
        self.shown.files = ProjectFiles::new(languages);
        // Nobody asks for what was written in the old project any more.
        for file in self.unsaved() {
            self.close_file(&file);
        }
        for file in self.shown.tabs.names() {
            self.close_file(&file);
        }
        self.shown.tabs = opened.tabs;
        (self.rested_layout, self.kept_layout) = (None, self.layout());
        self.set_title(window);
        Ok(())
    }

    fn create_project(&mut self, window: &mut dyn Window) -> AppResult<()> {
        let shown = &mut self.shown;
        let command = "create-project";
        let call = Call {
            command,
            input: json!({ "folder": shown.new_folder, "author": shown.new_author }),
            confirmed: false,
        };
        // Only the person at the window may reach more than the open project.
        let mut context = crate::context(shown.workspace.clone());
        match self.commands.run(&mut context, call) {
            Ok(result) => {
                let folder = std::mem::take(&mut shown.new_folder);
                self.open_project(window, folder)?;
                self.shown.result = Some((command.into(), format!("{result:#}")));
            }
            Err(error) => shown.refused = Some(error.to_string()),
        }
        Ok(())
    }

    fn set_title(&self, window: &mut dyn Window) {
        if let Some(project) = &self.shown.project {
            window.set_title(&format!("{project} - Isotope Editor"));
        }
    }

    /// Gives a key to the tool that is chosen, and returns whether it did something.
    fn tool_uses(&mut self, window: &mut dyn Window, key: Key) -> AppResult<bool> {
        let has_control = self.held.contains(&Key::Control) || self.held.contains(&Key::Alt);
        let Some(i) = self
            .added
            .chosen
            .filter(|_| self.is_map_in_use() && !has_control)
        else {
            return Ok(false);
        };
        let mut requests = Vec::new();
        let is_used = self.added.tools.0[i].key(key, &self.shown.open(), &mut requests);
        for request in requests {
            self.answer(window, Ask::RunWith(request))?;
        }
        Ok(is_used)
    }

    fn answer(&mut self, window: &mut dyn Window, ask: Ask) -> AppResult<()> {
        self.is_outdated = true;
        // Nothing is over because someone takes a tool or looks at something else.
        if !matches!(ask, Ask::ChooseTool(_) | Ask::ShowMarks(_)) {
            self.shown.refused = None;
            self.shown.result = None;
        }
        match ask {
            Ask::Play => self.play(),
            Ask::Run(command) => {
                let input = json!({ "folder": self.shown.project, "map": self.shown.name });
                let command = command.into();
                self.run_asked(None, Request { command, input }, false);
            }
            Ask::RunWith(request) => self.run_asked(None, request, false),
            Ask::RunFor(asker, request) => self.run_asked(Some(asker), request, false),
            Ask::OfModule(entry) => {
                let entry = &self.added.menu.0[entry];
                let request = (entry.request)(&self.shown.open());
                self.run_asked(None, request, false);
            }
            Ask::Open(name) => {
                self.work = None;
                self.last = None;
                if let (Some(old), Some(renderer)) = (self.scene.take(), &mut self.renderer) {
                    old.destroy(renderer.as_mut());
                }
                self.views.clear();
                let shown = &mut self.shown;
                shown.name = name;
                shown.revision.clear();
                shown.lines.clear();
                shown.map = None;
                (shown.entity, shown.line) = (None, None);
                shown.selection.clear();
                shown.known = Known::default();
                shown.files.leave_map();
                shown.tabs.show_map();
                shown.list.leave_map();
                shown.properties.leave_map();
                shown.lights = Lights::default();
                (shown.changed, shown.note) = (None, None);
                shown.broken = None;
                shown.warnings.clear();
                self.checked_at = None;
            }
            Ask::OpenFile(file) => self.open_file(&file),
            Ask::CloseFile(file) => self.ask_to_save(window, Then::CloseFile(file))?,
            Ask::CloseWindow => self.ask_to_save(window, Then::CloseWindow)?,
            Ask::SaveFile(file) => drop(self.save_file(&file)),
            Ask::Answer(answer) => self.answer_dialog(window, answer)?,
            Ask::ListProjects => {
                let workspace = crate::context(self.shown.workspace.clone());
                match workspace.get::<Workspace>()?.projects() {
                    Ok(projects) => self.shown.projects = projects,
                    Err(error) => self.shown.refused = Some(error.to_string()),
                }
            }
            Ask::OpenProject(project) => self.ask_to_save(window, Then::OpenProject(project))?,
            Ask::CreateProject => self.ask_to_save(window, Then::CreateProject)?,
            Ask::LookAt(bounds) => {
                self.shown.tabs.show_map();
                if let Some(map) = &self.shown.map {
                    self.look.at(map, bounds);
                    self.views.look_at(bounds);
                }
            }
            Ask::StopCommand => self.stop_apart(),
            Ask::StopLight => {
                self.work = None;
                self.shown.percent = None;
                self.shown.preparing = Some(STOPPED);
            }
            Ask::ChooseTool(tool) => {
                // The one that is chosen already would go, but people want to use it.
                if tool.is_some() || self.shown.tabs.shown().is_none() {
                    self.added.chosen = tool;
                }
                self.shown.tabs.show_map();
            }
            Ask::Show2dViews(wanted) => {
                self.docking.has_2d_views = wanted;
                self.shown.tabs.show_map();
            }
            Ask::ShowMarks(wanted) => {
                self.shown.marks.are_hidden = !wanted;
                self.shown.tabs.show_map();
            }
            Ask::ResetLayout => self.docking.reset(),
            Ask::ImportModels => self.shown.models.import_waiting(),
            Ask::LetAgentsConnect(wanted) => self.let_agents_connect(wanted)?,
            Ask::LetAgentsPoint(wanted) => self.shown.may_point = wanted,
        }
        Ok(())
    }

    /// Whether keys are for the map, and not for a text, a menu or a file in front of it.
    fn is_map_in_use(&self) -> bool {
        let is_in_front = self.shown.tabs.shown().is_none();
        is_in_front && !self.look.is_on && !self.egui.is_writing() && !self.egui.has_menu()
    }

    fn toggle_menus(&mut self) {
        if self.shown.project.is_some() {
            self.shown.menus.toggle();
        }
    }

    fn flow(&self) -> Flow {
        match self.is_over {
            true => Flow::Exit,
            false => Flow::Continue,
        }
    }

    fn look_around(&mut self, window: &mut dyn Window, looking: bool) {
        self.look.is_on = looking;
        if looking {
            // Its keys would go to both.
            self.shown.menus.close();
        }
        // Shortcuts still need it.
        self.held.retain(|key| *key == Key::Shift);
        window.capture_mouse(looking);
    }
}

impl App for Editor {
    fn start(&mut self, window: &mut dyn Window) -> AppResult<()> {
        let target = window.target();
        self.size = target.size();
        self.renderer = Some(open(&self.renderers, None, target)?);
        self.set_title(window);
        self.tell_about_last_crash();
        Ok(())
    }

    fn event(&mut self, window: &mut dyn Window, event: Event) -> AppResult<Flow> {
        self.notice(&event);
        let was_alt_alone = self.is_alt_alone;
        self.is_alt_alone &= matches!(event, Event::PointerMoved { .. } | Event::MouseMoved { .. });
        if let Event::MouseButton {
            button: MouseButton::Left,
            pressed: true,
        } = event
        {
            self.leave_properties(window.scale());
        }
        let is_press = matches!(
            event,
            Event::Key { pressed: true, .. }
                | Event::Shortcut(_)
                | Event::MouseButton {
                    button: MouseButton::Right,
                    pressed: true
                }
        );
        if self.shown.dialog.is_some() && is_press {
            if let Event::Key {
                key: key @ (Key::Shift | Key::Control),
                ..
            } = event
            {
                self.held.insert(key);
            }
            self.is_alt_alone = false;
            self.egui.event(&event);
            return Ok(Flow::Continue);
        }
        match event {
            Event::Key {
                key: Key::Alt,
                pressed: true,
            } => self.is_alt_alone = !self.look.is_on,
            Event::Key {
                key: Key::Alt,
                pressed: false,
            } if was_alt_alone => self.toggle_menus(),
            Event::Key {
                key: MENU_KEY,
                pressed: true,
            } if !self.look.is_on => self.toggle_menus(),
            // They have all keys while one is open.
            Event::Key { pressed: true, key } if self.shown.menus.is_open() => {
                if matches!(key, Key::Shift | Key::Control) {
                    self.held.insert(key);
                }
            }
            Event::Shortcut(_) if self.shown.menus.is_open() => {}
            Event::Resized { width, height } => {
                self.size = [width, height];
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(width, height)?;
                }
                return Ok(Flow::Continue);
            }
            Event::CloseRequested => {
                // While it asks already, this asks again.
                if self.has_typed {
                    self.pressed.push(Ask::CloseWindow);
                    return Ok(Flow::Continue);
                }
                self.ask_to_save(window, Then::CloseWindow)?;
                return Ok(self.flow());
            }
            Event::PointerMoved { x, y } => self.pointer = egui::pos2(x, y),
            // It only brings the window to the front, wherever it lands.
            Event::MouseButton { pressed: true, .. } if std::mem::take(&mut self.is_away) => {
                if let Some(asked) = self.agents.as_mut().and_then(|a| a.asked.as_mut()) {
                    asked.wait_again();
                }
            }
            Event::MouseButton {
                button: MouseButton::Right,
                pressed,
            } => {
                if pressed && self.free.contains(self.pointer) {
                    self.look_around(window, true);
                } else if !pressed && self.look.is_on {
                    self.look_around(window, false);
                }
            }
            Event::MouseMoved { dx, dy } if self.look.is_on => self.look.turn(dx, dy),
            Event::FocusLost => {
                self.is_away = true;
                self.look_around(window, false);
                self.held.clear();
            }
            // Most Macs have only the other one, and call it Delete.
            Event::Key {
                key: Key::Delete | Key::Backspace,
                pressed: true,
            } if self.is_map_in_use() => {
                let mut requests = Vec::new();
                if let Some(i) = self.added.chosen {
                    self.added.tools.0[i].delete(&self.shown.open(), &mut requests);
                }
                for request in requests {
                    self.answer(window, Ask::RunWith(request))?;
                }
            }
            Event::Key {
                key: FOCUS_KEY,
                pressed: true,
            } if self.is_map_in_use() && !self.held.contains(&Key::Control) => {
                if let Ok(place) = self.shown.place_of_selected() {
                    self.answer(window, Ask::LookAt(place))?;
                }
            }
            Event::Key {
                key: PLAY_KEY,
                pressed: true,
            } => {
                let refused = self.finish_writing();
                self.answer(window, Ask::Play)?;
                if refused.is_some() {
                    self.shown.refused = refused;
                }
            }
            Event::Key { key, pressed: true } => {
                self.held.insert(key);
                if self.tool_uses(window, key)? {
                    return Ok(Flow::Continue);
                }
            }
            // Not for the text field there, which would do something else.
            Event::Shortcut(letter @ ('S' | 'W'))
                if let Some((file, _)) = self.shown.tabs.shown() =>
            {
                let file = file.to_owned();
                self.pressed.push(match letter {
                    'S' => Ask::SaveFile(file),
                    _ => Ask::CloseFile(file),
                });
                return Ok(Flow::Continue);
            }
            Event::Shortcut(letter) if self.shown.project.is_some() => {
                let ask = match (letter, self.held.contains(&Key::Shift)) {
                    ('Z', false) => Some(UNDO),
                    ('Z', true) | ('Y', false) => Some(REDO),
                    _ => None,
                };
                if let Some(command) = ask
                    && !self.look.is_on
                    && !self.egui.is_writing()
                    && self.shown.tabs.shown().is_none()
                {
                    self.answer(window, Ask::Run(command))?;
                }
            }
            Event::Key { key, .. } => {
                self.held.remove(&key);
            }
            _ => {}
        }
        self.has_typed |= matches!(event, Event::Typed(_) | Event::Key { pressed: true, .. });
        self.egui.event(&event);
        Ok(Flow::Continue)
    }

    fn frame(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        self.has_typed = false;
        let passed = now.saturating_sub(self.frame_at.replace(now).unwrap_or(now));
        if self.look.is_on {
            self.look.fly(&self.held, passed);
        }
        // One that comes from now on waits for the next frame, after a check of the map.
        let request = self.agents.as_mut().and_then(|a| a.wanted.take());
        let request = request.filter(|request| Instant::now() < request.until);
        let (wanted, point) = match request.map(|request| (request.wanted, request.until)) {
            Some((Wanted::Look(look), _)) => (Some(look), None),
            Some((Wanted::Point(point), until)) => (None, Some((point, until))),
            None => (None, None),
        };
        let is_new = self.catch_up(now)?;
        self.settles = std::mem::take(&mut self.is_outdated) || is_new;
        let Some(renderer) = &mut self.renderer else {
            return Ok(Flow::Continue);
        };
        let renderer = renderer.as_mut();
        let mut asks = Vec::new();
        let (shown, free, scale) = (&mut self.shown, &mut self.free, window.scale());
        let (views, look, docking) = (&mut self.views, &self.look, &mut self.docking);
        let (added, size) = (&mut self.added, self.size);
        let mut asked = self.agents.as_mut().and_then(|a| a.asked.as_mut());
        let camera = camera(look.eye, look.yaw, look.pitch);
        let mut is_hidden = false;
        let (mut all_views, mut behind) = (egui::Rect::NOTHING, Vec::new());
        self.egui.exchange(window);
        self.egui.show(renderer, size, scale, now, |ui| {
            shown.pictures.upload(ui.ctx());
            shown.files.upload(ui.ctx());
            if shown.project.is_none() {
                shown.start_page(ui, &mut asks);
                if let Some(dialog) = &mut shown.dialog {
                    dialog.show(ui.ctx(), &mut asks);
                }
                return;
            }
            shown.bars(ui, &mut asks, docking, added);
            let editors = added.editors.0.iter();
            shown.unsaved = editors.flat_map(|editor| editor.unsaved()).collect();
            let mut views = docking.has_2d_views.then_some(&mut *views);
            docking.show(ui, &mut |ui, pane| match pane {
                Pane::Map => {
                    let mut tabs = std::mem::take(&mut shown.tabs);
                    tabs.bar(ui, &shown.unsaved, &mut asks);
                    shown.tabs = tabs;
                    if let Some((file, editor)) = shown.tabs.shown() {
                        is_hidden = true;
                        *free = egui::Rect::NOTHING;
                        let file = file.to_owned();
                        return shown.file_tab(ui, &file, editor, added, &mut asks);
                    }
                    all_views = ui.available_rect_before_wrap() * scale;
                    let rest =
                        shown.views(ui, views.as_deref_mut(), look, &camera, added, &mut asks);
                    *free = rest * scale;
                }
                Pane::Added(i) => {
                    let list = ScrollArea::vertical().auto_shrink([false; 2]);
                    let panel = &mut added.panels.0[i];
                    let mut requests = Vec::new();
                    list.show(ui, |ui| panel.draw(ui, &shown.open(), &mut requests));
                    if let Some(entity) = panel.take_entity() {
                        shown.choose_entity(entity);
                        ui.ctx().request_repaint();
                    }
                    asks.extend(panel.take_file().map(Ask::OpenFile));
                    let requests = requests.into_iter();
                    let asker = Asker::Panel(i);
                    asks.extend(requests.map(|request| Ask::RunFor(asker, request)));
                }
                _ => shown.panel(ui, pane, &mut asks),
            });
            if let Some(dialog) = &mut shown.dialog {
                dialog.show(ui.ctx(), &mut asks);
                // It comes back after the answer, and not under a click meant for this one.
                if let Some(asked) = &mut asked {
                    asked.wait_again();
                }
            } else if let Some(asked) = &mut asked {
                asked.show(ui, now);
            }
            if wanted.is_some() {
                behind = ui_egui::behind_popups(ui.ctx());
            }
        })?;
        // With what was written in this frame.
        let mut editors = added.editors.0.iter();
        window.set_unsaved(editors.any(|editor| !editor.unsaved().is_empty()));
        if let Some(project) = &shown.project {
            shown.pictures.go_on(&shown.workspace, project)?;
            if shown.files.go_on(&shown.workspace, project)? {
                self.checked_at = None;
                self.is_outdated = true;
            }
        }
        let overlay = self.egui.overlay();
        let area = (self.docking.has_2d_views && !is_hidden).then(|| {
            let egui::Rect { min, max } = self.free;
            [min.x, min.y, max.x, max.y].map(|n| n.round() as u32)
        });
        let [width, height] = area.map_or(self.size, |[left, top, right, bottom]| {
            // Panels can cover everything in a tiny window.
            [(left, right), (top, bottom)].map(|(from, to)| to.saturating_sub(from).max(1))
        });
        let view = View::new(&camera, width as f32 / height as f32).with_rows(height as f32);
        let view = view.after(&self.versions);
        let movers = self.shown.poses();
        if let Some(scene) = self.scene.as_mut().filter(|_| !is_hidden) {
            scene.set_time(now);
            scene.set_light(renderer, &[], &movers)?;
            let lights = self.shown.known.lights.iter();
            let lights: Vec<_> = lights.filter_map(|light| light.heard(&movers)).collect();
            scene.set_moving_lights(&lights, &view);
        }
        let scene = self.scene.as_ref().filter(|_| !is_hidden);
        self.is_moving = scene.is_some_and(|scene| scene.is_moving(&view, &movers));
        let draws = scene.map_or_else(Vec::new, |scene| {
            scene.draws(Some(&view), &[], &movers, now)
        });
        let frame = Frame {
            camera,
            fog: scene.and_then(|scene| scene.fog(camera.position)),
            area,
            clear: [0.02; 3],
            sky: scene.and_then(|scene| scene.sky),
            draws: &draws,
            overlay,
            lights: scene.map_or(&[], Scene::moving_lights),
        };
        if let Some(wanted) = wanted.as_ref().filter(|_| is_hidden) {
            let _ = wanted.answer.send(Err(seen::hidden()));
        } else if let Some(wanted) = wanted {
            let (has_2d_views, free) = (self.docking.has_2d_views, self.free);
            // The marks are as large as people see them, so this is in points.
            let window = egui::vec2(self.size[0] as f32, self.size[1] as f32);
            let whole = egui::Rect::from_min_size(egui::Pos2::ZERO, window) / scale;
            let (place, pointer) = (free / scale, self.pointer / scale);
            let sees = Sees {
                sight: Sight::new(&camera, if has_2d_views { place } else { whole }),
                look: &self.look,
                free: place,
                pointer: Some(pointer).filter(|p| !self.look.is_on && place.contains(*p)),
                has_2d_views,
            };
            let area = match wanted.with_2d_views {
                true => all_views,
                // Nothing is left if another panel hides the map.
                false => free.intersect(all_views),
            };
            let overlay = &self.egui.overlay_of(behind);
            let answer = self.shown.seen(&sees).and_then(|mut view| {
                view.is_newest &= !self.has_failed;
                let image = seen::picture(renderer, &Frame { overlay, ..frame }, area)?;
                Ok((view, image))
            });
            // The agent may be gone.
            let _ = wanted.answer.send(answer);
        }
        window.set_pointer(self.egui.pointer_shape());
        renderer.render(&frame)?;
        renderer.present()?;
        // Before a click elsewhere counts, such as on Undo.
        let refused = self.write_properties();
        self.show_draft()?;
        asks.append(&mut self.pressed);
        for ask in asks {
            self.answer(window, ask)?;
        }
        if refused.is_some() {
            self.shown.refused = refused;
        }
        self.forget_note();
        if let Some((point, until)) = point {
            self.point(point, until, now);
        }
        Ok(self.flow())
    }

    /// An agent can look at a window that the person has covered, such as with its terminal.
    fn unseen(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        match self.agents.as_ref().is_some_and(|a| a.wanted.is_some()) {
            true => self.frame(window, now),
            false => Ok(self.flow()),
        }
    }

    fn rest(&mut self, now: Duration) -> AppResult<Duration> {
        let is_new = self.catch_up(now)?;
        self.is_outdated |= is_new;
        if self.is_outdated || self.settles || self.look.is_on || self.is_moving {
            return Ok(Duration::ZERO);
        }
        let checked = self.checked_at.unwrap_or(now);
        let mut rest = (checked + CHECK).saturating_sub(now);
        if self.is_loading() {
            rest = rest.min(CHECK_WORK);
        }
        if self.shown.pictures.is_moving() {
            rest = rest.min(CHECK_MOVING);
        }
        Ok(self.egui.rest(now).map_or(rest, |due| rest.min(due)))
    }

    fn is_loading(&self) -> bool {
        self.work.is_some() || self.shown.pictures.is_loading() || self.shown.files.is_loading()
    }
}

impl Shown {
    /// What modules see.
    fn open(&self) -> Open<'_> {
        Open {
            folder: self.project.as_deref().unwrap_or_default(),
            map_name: &self.name,
            map: self.map.as_deref(),
            text: &self.map_text,
            revision: &self.map_revision,
            entity_types: &self.known.types,
            groups: &self.groups,
            library: &self.pictures,
            files: &self.files,
            shown_file: self.tabs.shown().map(|(file, _)| file),
            unsaved: &self.unsaved,
            visible_marks: &self.marks,
        }
    }

    /// A file in front of the 3D view.
    fn file_tab(
        &mut self,
        ui: &mut egui::Ui,
        file: &str,
        editor: usize,
        added: &mut Added,
        asks: &mut Vec<Ask>,
    ) {
        let shown = &mut added.editors.0[editor];
        let mut requests = Vec::new();
        CentralPanel::default().show(ui, |ui| {
            shown.draw(ui, file, &self.open(), &mut requests);
        });
        if let Some(entity) = shown.take_entity() {
            self.choose_entity(entity);
            self.tabs.show_map();
            asks.extend(self.place_of_selected().ok().map(Ask::LookAt));
            ui.ctx().request_repaint();
        }
        let asker = Asker::Files(editor);
        asks.extend(
            requests
                .into_iter()
                .map(|request| Ask::RunFor(asker, request)),
        );
    }

    /// The 2D views, if they are on, and what is drawn over all of them: links
    /// between entities, and what the tool draws. Returns the place of the 3D view.
    fn views(
        &mut self,
        ui: &mut egui::Ui,
        views: Option<&mut Views>,
        look: &Look,
        camera: &Camera,
        added: &mut Added,
        asks: &mut Vec<Ask>,
    ) -> egui::Rect {
        let mut rest = ui.available_rect_before_wrap();
        let everything = rest;
        let Some(map) = self.map.clone() else {
            return rest;
        };
        let is_for_tools = added.chosen.is_some() || tool::is_carrying(ui);
        let hand = &mut added.hand;
        let mut mouse = Vec::new();
        let mut canvases = Vec::new();
        // Without other views, the camera also shows what is behind the panels.
        let mut whole = ui.ctx().content_rect();
        if let Some(views) = views {
            let tool = is_for_tools.then_some((&mut *hand, &mut mouse));
            let shown = views.show(ui, &map, look, self.entity, tool);
            if let Some(entity) = shown.clicked {
                (self.entity, self.line, self.lights.world) = (Some(entity), None, None);
                self.selection.clear();
                ui.ctx().request_repaint();
            }
            (rest, whole, canvases) = (shown.rest, shown.rest, shown.canvases);
        }
        // In 3D, those of all entities would hide the map.
        if !canvases.is_empty() {
            for line in &self.known.arrows(&map, Of::All, ENTITY.gamma_multiply(0.6)) {
                canvases.iter().for_each(|canvas| canvas.line(line, 1.0));
            }
        }
        self.lights.dragged = None;
        let mut lines = match self.entity {
            Some(entity) => self.known.arrows(&map, Of::Entity(entity), SELECTED),
            None => match map
                .paths
                .iter()
                .position(|path| path.line.is_some() && path.line == self.line)
            {
                Some(path) => self.known.arrows(&map, Of::Path(path), SELECTED),
                None => Vec::new(),
            },
        };
        self.draw_rides(&map, &canvases, &mut lines);
        let mut in_front = InFront::default();
        let sight = Sight::new(camera, whole);
        let view = ui.interact(rest, ui.scope_id().with("3D"), Sense::click_and_drag());
        if is_for_tools {
            let reach = sight.reach(REACH);
            hand.watch(ui, &view, reach, |p| sight.at(p), &mut mouse);
        }
        if self.carry(ui, &mut mouse, added, &mut lines, asks) {
            // The chosen tool and what is selected stay as they are meanwhile.
        } else if let Some(i) = added.chosen {
            let (tool, open) = (&mut added.tools.0[i], self.open());
            let mut requests = Vec::new();
            let before = tool.selected(&open);
            for mouse in &mouse {
                tool.mouse(mouse, &open, &mut requests);
            }
            asks.extend(requests.into_iter().map(Ask::RunWith));
            tool.draw(&open, &mut lines);
            in_front = InFront {
                gizmo: tool.gizmo(&open),
                label: tool.label(&open),
                ..InFront::default()
            };
            tool.handles(&open, &mut in_front.handles);
            let is_click = |mouse: &Mouse| matches!(mouse.action, Action::Press | Action::Release);
            let is_clicked = mouse.iter().any(is_click);
            let line = tool.selected(&open);
            let dragged = tool.dragged_light(&open);
            // What people chose in a list counts until they click in a view.
            let holds = self.list.holds && !is_clicked;
            let (line, selection) = if holds {
                let chosen = self.selected_lines();
                if tool.selection(&open) != chosen {
                    tool.select(&chosen, &open);
                }
                (self.line, chosen)
            } else {
                (line, tool.selection(&open))
            };
            (self.lights.dragged, self.list.holds) = (dragged, holds);
            let follows = std::mem::take(&mut self.follows_line) && line.is_some();
            if follows || is_clicked && before.or(line).is_some() {
                let entity = line.and_then(|line| entity_on(&map, line));
                self.shows_owner = !is_clicked && (self.shows_owner || entity != self.entity);
                self.entity = entity;
                // The panels were perhaps drawn before.
                ui.ctx().request_repaint();
            }
            (self.line, self.selection) = (line, selection);
            self.point = tool.chosen_point(&self.open());
            if line.is_some() && is_clicked {
                self.lights.world = None;
            }
        } else {
            (self.follows_line, self.point) = (false, None);
            if view.clicked()
                && let Some(at) = view.interact_pointer_pos()
                && let Some(mark) = self.marks.pick(&sight, at, |mark| self.is_selected(mark))
            {
                (self.entity, self.line, self.lights.world) = match mark.thing {
                    Thing::Entity(i) => (Some(i), mark.line, None),
                    Thing::Sun => (None, None, Some(light::SUN)),
                    Thing::Model(_) | Thing::Light(_) => {
                        let owner = mark.line.and_then(|line| entity_on(&map, line));
                        (owner, mark.line, None)
                    }
                    _ => (None, mark.line, None),
                };
                self.selection.clear();
                ui.ctx().request_repaint();
            }
            if let Some(i) = self.entity {
                // Or one of its shapes, which people chose in the list.
                let own = self.line.filter(|line| entity_on(&map, *line) == Some(i));
                self.line = own.or(map.entities[i].line);
            }
            self.selection = self.selected_lines();
        }
        let painter = ui.painter().with_clip_rect(rest);
        let pointer = ui.input(|input| {
            let pointer = &input.pointer;
            pointer.hover_pos().filter(|_| !pointer.any_down())
        });
        let pointer = pointer.filter(|_| ui.rect_contains_pointer(everything) && !look.is_on);
        let in_3d = pointer.filter(|at| rest.contains(*at));
        self.marks
            .draw(&painter, &sight, |mark| self.is_selected(mark), in_3d);
        if let Some(guides) = self.guides(&map) {
            guides.draw(&painter, &sight, &canvases);
        }
        for line in &lines {
            canvases.iter().for_each(|canvas| canvas.line(line, LINE));
            if let Some(ends) = sight.cut(line) {
                painter.line_segment(ends, Stroke::new(LINE, line.color));
            }
        }
        for handle in &in_front.handles {
            guides::draw_handle(handle, &painter, &sight, &canvases);
        }
        in_front.draw(ui, &painter, &sight, &canvases, pointer);
        if let Some(note) = &self.note
            && note.revision == self.map_revision
        {
            note.draw(&painter, &sight, &canvases);
        }
        rest
    }

    /// The lines of all that is selected. A panel that chose something sets only `line`.
    fn selected_lines(&self) -> Vec<usize> {
        match self.selection.last() == self.line.as_ref() {
            true => self.selection.clone(),
            false => self.line.into_iter().collect(),
        }
    }

    fn is_selected(&self, mark: &Mark) -> bool {
        match mark.thing {
            Thing::Entity(i) => self.entity == Some(i),
            Thing::Sun => self.lights.world == Some(light::SUN),
            _ => {
                let is_one_of = |line| self.selection.contains(line);
                let has_several = self.selection.last() == self.line.as_ref();
                mark.line.is_some()
                    && (mark.line == self.line
                        || has_several && mark.line.as_ref().is_some_and(is_one_of))
            }
        }
    }

    /// Instead of everything else, before there is a project.
    fn start_page(&mut self, ui: &mut egui::Ui, asks: &mut Vec<Ask>) {
        Panel::bottom("state").show(ui, |ui| self.errors(ui));
        CentralPanel::default().show(ui, |ui| {
            ui.heading("Projects");
            self.projects(ui, asks);
            ui.separator();
            ui.label("New project");
            self.new_project(ui, asks);
        });
    }

    /// The list, to open one.
    fn projects(&self, ui: &mut egui::Ui, asks: &mut Vec<Ask>) {
        let list = ScrollArea::vertical().max_height(300.0);
        list.show(ui, |ui| {
            for name in &self.projects {
                let is_open = Some(name) == self.project.as_ref();
                if choice(ui, is_open, name, "Opens this project") && !is_open {
                    asks.push(Ask::OpenProject(name.clone()));
                }
            }
        });
    }

    /// The form to make one.
    fn new_project(&mut self, ui: &mut egui::Ui, asks: &mut Vec<Ask>) {
        let folder = TextEdit::singleline(&mut self.new_folder).hint_text("Folder");
        ui.add(folder)
            .on_hover_text("The name of its folder, next to the other projects");
        let author = TextEdit::singleline(&mut self.new_author).hint_text("Who makes it");
        ui.add(author)
            .on_hover_text("The name that its license and its settings give");
        let button = ui.button("Create");
        if button.on_hover_text("Makes it and opens it").clicked() {
            asks.push(Ask::CreateProject);
        }
    }

    /// What is inside of a panel that people can move.
    fn panel(&mut self, ui: &mut egui::Ui, pane: Pane, asks: &mut Vec<Ask>) {
        if pane == Pane::Entities {
            return self.entities(ui, asks);
        }
        if pane == Pane::Properties {
            // The bar must not cover the buttons at the end of the rows.
            let scroll = &mut ui.spacing_mut().scroll;
            scroll.floating_allocated_width = scroll.bar_width;
        }
        let list = ScrollArea::vertical().auto_shrink([false; 2]);
        list.show(ui, |ui| match pane {
            Pane::Map | Pane::Entities | Pane::Added(_) => {}
            Pane::Maps => self.maps(ui, asks),
            Pane::Properties => self.properties(ui),
        });
        asks.extend(self.properties.opens.take().map(Ask::OpenFile));
    }

    fn maps(&self, ui: &mut egui::Ui, asks: &mut Vec<Ask>) {
        for name in &self.maps {
            let is_open = *name == self.name;
            if choice(ui, is_open, name, "Opens this map") && !is_open {
                asks.push(Ask::Open(name.clone()));
            }
        }
    }
}

/// A line of a list. Returns whether someone clicked it.
fn choice(ui: &mut egui::Ui, is_open: bool, name: &str, hint: &str) -> bool {
    let hint = if is_open { "This one is open" } else { hint };
    let line = ui.selectable_label(is_open, name).on_hover_text(hint);
    if line.gained_focus() {
        // The arrow keys also go to lines that can't be seen yet.
        line.scroll_to_me(None);
    }
    line.clicked()
}

/// Any change of a script gives another one, and so does another choice of view scripts for
/// this map.
fn revision_of_scripts(project: &Project, map: &str) -> String {
    let (files, _) = project.read_scripts(MAX_SOURCE_BYTES);
    let (views, _) = project.read_view_scripts(MAX_SOURCE_BYTES);
    let chosen = project.settings.play(map).view_scripts;
    revision(format!("{files:?}{views:?}{chosen:?}").as_bytes())
}

/// Another one after any change of a model that the map places, or once a missing one is there.
fn revision_of_models(project: &Project, map: &str) -> String {
    let of_line = |line| {
        let is_model = map_text::kind(line) == Some("model");
        is_model.then(|| line.split_whitespace().nth(1)).flatten()
    };
    let names: BTreeSet<&str> = map.lines().filter_map(of_line).collect();
    let stamps = names.into_iter().filter_map(|name| {
        let file = Name::new(&format!("models/{name}.glb")).ok()?;
        Some((name, project.files().stamp(&file)))
    });
    format!("{:?}", stamps.collect::<Vec<_>>())
}

/// Returns whether that changes anything.
fn replace<T: PartialEq>(old: &mut T, new: T) -> bool {
    std::mem::replace(old, new) != *old
}

/// The entity of a line, or of the shape, model or light there.
fn entity_on(map: &Map, line: usize) -> Option<usize> {
    let mut movers = map.movers.iter();
    let own = |mover: &&Mover| mover.brushes.iter().any(|b| b.line == Some(line));
    let with_shape = movers.find(own).map(|mover| mover.entity);
    let mut models = map.models.iter();
    let model = models.find(|model| model.line == Some(line));
    let with_shape = with_shape.or_else(|| Some(map.movers[model?.mover?].entity));
    let mut lights = map.lights.iter();
    let light = lights.find(|light| light.line == Some(line));
    let with_shape = with_shape.or_else(|| light?.entity);
    let mut entities = map.entities.iter();
    with_shape.or_else(|| entities.position(|entity| entity.line == Some(line)))
}

/// What the list and the 2D views call an entity.
fn title(entity: &Entity) -> String {
    let mut properties = entity.properties.iter();
    match properties.find(|(name, _)| name == "name") {
        Some((_, name)) => format!("{} {name}", entity.type_name),
        None => entity.type_name.clone(),
    }
}
