// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The window: a map in 3D that follows every change of its file, whoever makes
//! it. `docs/editor.md` explains it to people.

mod docking;
mod flat;
mod follow;
mod links;
mod look;
mod pictures;
mod play_menu;
mod properties;
mod question;
mod tool;
mod views;

use crate::maps::{Quality, maps_of};
use crate::screenshot::open;
use crate::serve::{Assemble, Session, serve};
use crate::trial::Trial;
use commands::{Call, Commands, Context, Error};
use docking::{Docking, Pane};
use editor_api::{Action, MenuEntries, Mouse, Open, Panels, Request, Tools};
use follow::{LastLight, News, Warning, Work};
use game_client::scene::{Scene, camera};
use game_client::view::View;
use glam::Vec3;
use links::Known;
use look::{Bounds, Look};
use map_api::{Entity, Map, Mover};
use mcp::Question;
use modules::Registry;
use physics_api::PlayerState;
use pictures::Pictures;
use platform_api::{App, AppResult, Event, Flow, Key, MouseButton, Window};
use play_menu::PlayMenu;
use project::{LastView, MapPath, Project, WindowLayout, Workspace, revision};
use properties::Properties;
use question::Asked;
use render_api::{Camera, Frame, Image, RenderError, Renderer, Renderers};
use script_api::MAX_SOURCE_BYTES;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;
use tool::{Hand, Sight};
use ui_egui::Egui;
use ui_egui::egui::containers::menu::{MenuButton, MenuConfig};
use ui_egui::egui::{
    self, Align, CentralPanel, Layout, Panel, PopupCloseBehavior, RichText, ScrollArea, Sense,
    Stroke, TextEdit,
};
use views::{ENTITY, LINE, REACH, SELECTED, Views, draw_marks};

/// How often to look whether the map has changed.
const CHECK: Duration = Duration::from_millis(250);
/// How often to look whether more of a new version is ready.
const CHECK_WORK: Duration = Duration::from_millis(50);
/// The commands behind the buttons and keys.
const UNDO: &str = "undo-map";
const REDO: &str = "redo-map";
/// Tries out the map.
const PLAY_KEY: Key = Key::Function(5);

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
    work: Option<Work>,
    last_light: LastLight,
    agents: Option<Agents>,
    /// What agents can use, and where the secret is shown.
    assemble: Assemble,
    terminal: fn() -> Box<dyn Write>,
    /// Another window was in front, and no click has brought this one back yet.
    is_away: bool,
    /// This program, which can also play.
    program: PathBuf,
    trial: Option<Trial>,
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
    /// Names the version of the scripts, which bring types of entities.
    scripts: String,
    map: Option<Arc<Map>>,
    /// The version that `map` was read from.
    map_revision: String,
    map_text: String,
    entity: Option<usize>,
    /// The line of what is selected with the tool.
    line: Option<usize>,
    /// The map is new, and `entity` was that of `line` before. The shapes there can
    /// now belong to another.
    follows_line: bool,
    /// About the entities of `map`.
    known: Known,
    properties: Properties,
    /// What the last change added or replaced.
    changed: Option<Bounds>,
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
    play_menu: PlayMenu,
    pictures: Pictures,
}

/// What modules add.
struct Added {
    panels: Panels,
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
    Open(String),
    ListProjects,
    OpenProject(String),
    CreateProject,
    LookAt(Bounds),
    StopLight,
    LetAgentsConnect(bool),
}

/// What the window needs of a project to start with it.
struct Opened {
    context: Context,
    /// The map to show first.
    map: String,
    last: Option<LastView>,
    docking: Docking,
}

impl Opened {
    /// Nothing but the workspace, before there is a project.
    fn nothing(workspace: PathBuf) -> Self {
        Self {
            context: crate::context(workspace),
            map: String::new(),
            last: None,
            docking: Docking::new(None, std::iter::empty()),
        }
    }

    fn new(workspace: PathBuf, project: &str, added: &Panels) -> Result<Self, Error> {
        let mut context = crate::context(workspace);
        context.get_mut::<Workspace>()?.limit_to(project)?;
        let last = context.get::<Workspace>()?.last_view(project);
        let layout = context.get::<Workspace>()?.window_layout(project);
        let map = match &last {
            Some(view) => view.map.to_string(),
            None => maps_of(&context, Some(project))?.start().to_string(),
        };
        let names = added.0.iter().map(|panel| panel.name());
        Ok(Self {
            context,
            map,
            last,
            docking: Docking::new(layout.as_ref(), names),
        })
    }
}

const FINAL_LIGHT: &str = "Preparing the final light";
const NO_AGENTS: &str = "Agents can't connect.";

impl Editor {
    /// Without a project, people first open or make one.
    pub fn open(
        registry: &mut Registry,
        commands: Commands,
        project: Option<String>,
        workspace: PathBuf,
    ) -> Result<Self, Error> {
        let added = Added {
            panels: registry.take().unwrap_or_default(),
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
        } = match &project {
            Some(project) => Opened::new(workspace.clone(), project, &added.panels)?,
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
            kept_layout: docking.layout(),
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
                map: None,
                map_revision: String::new(),
                map_text: String::new(),
                entity: None,
                line: None,
                follows_line: false,
                known: Known::default(),
                properties: Properties::default(),
                changed: None,
                steps: (0, 0),
                broken: None,
                refused: None,
                result: None,
                warnings: Vec::new(),
                preparing: None,
                percent: None,
                agents: NO_AGENTS,
                is_playing: false,
                play_menu: PlayMenu::default(),
                pictures: Pictures::default(),
            },
            scene: None,
            work: None,
            last_light: LastLight::default(),
            agents: None,
            assemble: || modules::assemble(crate::MODULES),
            terminal: || Box::new(io::stdout()),
            is_away: false,
            program: std::env::current_exe().unwrap_or_default(),
            trial: None,
        })
    }

    /// Plays with another program than this one, for tests.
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

    /// How the next game is played, as the menu beside Play says it.
    pub fn plays_with(&self) -> String {
        self.shown.play_menu.title()
    }

    /// Whether it shows a question about a command of an agent.
    pub fn is_asking(&self) -> bool {
        let agents = self.agents.as_ref();
        agents.is_some_and(|agents| agents.asked.is_some())
    }

    /// What went wrong last, as the bottom of the window says it.
    pub fn refused(&self) -> Option<&str> {
        self.shown.refused.as_deref()
    }

    /// What it is doing, as the bottom of the window says it.
    pub fn state(&self) -> String {
        self.shown.doing()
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
            self.keep();
        }
        is_new |= self.follow_trial();
        is_new |= self.shown.pictures.follow();
        Ok(self.follow()? || is_new)
    }

    /// Starts the game on the open map, where the camera is.
    fn play(&mut self) {
        let shown = &mut self.shown;
        let Some(project) = shown.project.as_ref().filter(|_| self.trial.is_none()) else {
            return;
        };
        let input = shown.play_menu.input(project, &shown.name, &self.look);
        let started = Trial::start(&self.program, &shown.workspace, "play-map", &input);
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
        let mut scripts = String::new();
        if let Some(project) = &maps.project {
            // Also counts if the map can't be read below.
            self.is_outdated |= replace(&mut shown.maps, project.map_names()?);
            self.is_outdated |= replace(&mut shown.groups, project.group_names()?);
            scripts = revision_of_scripts(project);
        }
        let file = maps.read(&shown.name)?;
        let workspace = self.context.get::<Workspace>()?;
        // It fails where nothing can be written, such as on a disk that is read-only.
        // The map can be seen all the same, and changing it says why it can't be.
        let steps = workspace.map_steps(project, &shown.name);
        let is_new = replace(&mut shown.steps, steps.unwrap_or_default());
        let now = revision(&file);
        let are_scripts_new = replace(&mut shown.scripts, scripts);
        if now == shown.revision && !are_scripts_new {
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

    /// The same for the arrangement of the panels, once nobody changes it.
    fn keep_layout(&mut self) -> Result<(), Error> {
        let Some(project) = &self.shown.project else {
            return Ok(());
        };
        let layout = self.docking.layout();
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
                    shown.known = known;
                    let (revision, text) = (shown.revision.clone(), shown.text.clone());
                    self.take_map(map, revision, text);
                    let shown = &mut self.shown;
                    shown.changed = changed;
                    shown.warnings = mistakes.into_iter().map(Warning::from).collect();
                    shown.preparing = Some("Preparing a preview");
                }
                News::Warnings(warnings) => shown.warnings.extend(warnings),
                News::Contents(contents, quality) => {
                    let problems = contents.problems().into_iter();
                    let problems = problems.map(|(file, error)| format!("{file}: {error}"));
                    if matches!(quality, Quality::Preview) {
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
        let going_on = goes_on.clone();
        let session = Session {
            project,
            workspace: self.shown.workspace.clone(),
            json: false,
            assemble: self.assemble,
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
        self.shown.agents = "Starting";
        self.agents = Some(Agents {
            goes_on,
            news,
            questions,
            asked: None,
        });
        Ok(())
    }

    fn run(&mut self, command: &str, input: Value) {
        let call = Call {
            command,
            input,
            confirmed: false,
        };
        match self.commands.run(&mut self.context, call) {
            Ok(result) => self.shown.result = Some((command.into(), format!("{result:#}"))),
            Err(error) => self.shown.refused = Some(error.to_string()),
        }
        self.checked_at = None;
    }

    /// Leaves everything as it is if that fails.
    fn open_project(&mut self, window: &mut dyn Window, project: String) -> AppResult<()> {
        let opened = Opened::new(self.shown.workspace.clone(), &project, &self.added.panels);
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
        self.context = opened.context;
        self.last = opened.last.as_ref().map(Look::again);
        (self.rested, self.kept) = (None, opened.last);
        (self.rested_layout, self.kept_layout) = (None, opened.docking.layout());
        self.docking = opened.docking;
        self.shown.maps.clear();
        self.shown.project = Some(project);
        self.shown.pictures = Pictures::default();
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

    fn answer(&mut self, window: &mut dyn Window, ask: Ask) -> AppResult<()> {
        self.shown.refused = None;
        self.shown.result = None;
        self.is_outdated = true;
        match ask {
            Ask::Play => self.play(),
            Ask::Run(command) => {
                let input = json!({ "folder": self.shown.project, "map": self.shown.name });
                self.run(command, input);
            }
            Ask::RunWith(Request { command, input }) => self.run(&command, input),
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
                shown.known = Known::default();
                shown.properties = Properties::default();
                shown.changed = None;
                shown.broken = None;
                shown.warnings.clear();
                self.checked_at = None;
            }
            Ask::ListProjects => {
                let workspace = crate::context(self.shown.workspace.clone());
                match workspace.get::<Workspace>()?.projects() {
                    Ok(projects) => self.shown.projects = projects,
                    Err(error) => self.shown.refused = Some(error.to_string()),
                }
            }
            Ask::OpenProject(project) => self.open_project(window, project)?,
            Ask::CreateProject => self.create_project(window)?,
            Ask::LookAt(bounds) => {
                if let Some(map) = &self.shown.map {
                    self.look.at(map, bounds);
                    self.views.look_at(bounds);
                }
            }
            Ask::StopLight => {
                self.work = None;
                self.shown.percent = None;
                self.shown.preparing = Some("Stopped before the final light");
            }
            Ask::LetAgentsConnect(wanted) => self.let_agents_connect(wanted)?,
        }
        Ok(())
    }

    fn look_around(&mut self, window: &mut dyn Window, looking: bool) {
        self.look.is_on = looking;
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
        Ok(())
    }

    fn event(&mut self, window: &mut dyn Window, event: Event) -> AppResult<Flow> {
        match event {
            Event::Resized { width, height } => {
                self.size = [width, height];
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(width, height)?;
                }
                return Ok(Flow::Continue);
            }
            Event::CloseRequested => {
                if let Some(problem) = self.finish_writing() {
                    tracing::warn!(problem, "a property was not written");
                }
                self.keep_now();
                return Ok(Flow::Exit);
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
            } if !self.look.is_on && !self.egui.is_writing() => {
                let mut requests = Vec::new();
                if let Some(i) = self.added.chosen {
                    self.added.tools.0[i].delete(&self.shown.open(), &mut requests);
                }
                for request in requests {
                    self.answer(window, Ask::RunWith(request))?;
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
                {
                    self.answer(window, Ask::Run(command))?;
                }
            }
            Event::Key { key, .. } => {
                self.held.remove(&key);
            }
            _ => {}
        }
        self.egui.event(&event);
        Ok(Flow::Continue)
    }

    fn frame(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        let passed = now.saturating_sub(self.frame_at.replace(now).unwrap_or(now));
        if self.look.is_on {
            self.look.fly(&self.held, passed);
        }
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
        let overlay = self.egui.show(renderer, size, scale, now, |ui| {
            shown.pictures.upload(ui.ctx());
            if shown.project.is_none() {
                return shown.start_page(ui, &mut asks);
            }
            shown.bars(ui, &mut asks, docking, added);
            let mut views = docking.has_2d_views.then_some(&mut *views);
            docking.show(ui, &mut |ui, pane| match pane {
                Pane::Map => {
                    let rest =
                        shown.views(ui, views.as_deref_mut(), look, &camera, added, &mut asks);
                    *free = rest * scale;
                }
                Pane::Added(i) => {
                    let list = ScrollArea::vertical().auto_shrink([false; 2]);
                    let panel = &mut added.panels.0[i];
                    let mut requests = Vec::new();
                    list.show(ui, |ui| panel.draw(ui, &shown.open(), &mut requests));
                    asks.extend(requests.into_iter().map(Ask::RunWith));
                }
                _ => shown.panel(ui, pane, &mut asks),
            });
            if let Some(asked) = &mut asked {
                asked.show(ui, now);
            }
        })?;
        if let Some(project) = &shown.project {
            shown.pictures.go_on(&shown.workspace, project)?;
        }
        let area = self.docking.has_2d_views.then(|| {
            let egui::Rect { min, max } = self.free;
            [min.x, min.y, max.x, max.y].map(|n| n.round() as u32)
        });
        let [width, height] = area.map_or(self.size, |[left, top, right, bottom]| {
            // Panels can cover everything in a tiny window.
            [(left, right), (top, bottom)].map(|(from, to)| to.saturating_sub(from).max(1))
        });
        let view = View::new(&camera, width as f32 / height as f32);
        let scene = self.scene.as_ref();
        self.is_moving = scene.is_some_and(|scene| scene.is_moving(&view));
        let draws = scene.map_or_else(Vec::new, |scene| scene.draws(Some(&view), &[], &[], now));
        renderer.render(&Frame {
            camera,
            fog: scene.and_then(|scene| scene.fog(camera.position)),
            area,
            clear: [0.02; 3],
            sky: scene.and_then(|scene| scene.sky),
            draws: &draws,
            overlay,
        })?;
        renderer.present()?;
        // Before a click elsewhere counts, such as on Undo.
        let refused = self.write_properties();
        for ask in asks {
            self.answer(window, ask)?;
        }
        if refused.is_some() {
            self.shown.refused = refused;
        }
        Ok(Flow::Continue)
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
        Ok(self.egui.rest(now).map_or(rest, |due| rest.min(due)))
    }

    fn is_loading(&self) -> bool {
        self.work.is_some() || self.shown.pictures.is_loading()
    }
}

impl Shown {
    /// The bars at the top and at the bottom, which always stay there.
    fn bars(
        &mut self,
        ui: &mut egui::Ui,
        asks: &mut Vec<Ask>,
        docking: &mut Docking,
        added: &mut Added,
    ) {
        Panel::top("actions").show(ui, |ui| {
            ui.horizontal(|ui| {
                self.actions(ui, asks);
                ui.separator();
                docking.menu(ui);
                self.menu_of_modules(ui, &added.menu, asks);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.checkbox(&mut docking.has_2d_views, "2D views");
                    self.projects(ui, asks);
                    self.play_button(ui, asks);
                    self.play_menu.show(ui);
                });
            });
        });
        if !added.tools.0.is_empty() {
            Panel::top("tools").show(ui, |ui| self.tool_bar(ui, added, asks));
        }
        Panel::bottom("state").show(ui, |ui| self.state(ui, asks));
    }

    fn play_button(&self, ui: &mut egui::Ui, asks: &mut Vec<Ask>) {
        let button = ui.add_enabled(!self.is_playing, egui::Button::new("Play"));
        let hint = "Starts the game where the camera is, or else at a player start (F5)";
        if button.on_hover_text(hint).clicked() {
            asks.push(Ask::Play);
        }
    }

    fn menu_of_modules(&self, ui: &mut egui::Ui, menu: &MenuEntries, asks: &mut Vec<Ask>) {
        if menu.0.is_empty() {
            return;
        }
        ui.menu_button("Modules", |ui| {
            for entry in &menu.0 {
                if ui.button(&entry.name).clicked() {
                    asks.push(Ask::RunWith((entry.request)(&self.open())));
                }
            }
        });
    }

    /// The tools, and what people can choose for the one in use.
    fn tool_bar(&self, ui: &mut egui::Ui, added: &mut Added, asks: &mut Vec<Ask>) {
        ui.horizontal(|ui| {
            ui.weak("Tools");
            for (i, tool) in added.tools.0.iter().enumerate() {
                let is_chosen = added.chosen == Some(i);
                if ui.selectable_label(is_chosen, tool.name()).clicked() {
                    added.chosen = (!is_chosen).then_some(i);
                }
            }
            if let Some(i) = added.chosen {
                ui.separator();
                let mut requests = Vec::new();
                added.tools.0[i].options(ui, &self.open(), &mut requests);
                asks.extend(requests.into_iter().map(Ask::RunWith));
            }
        });
    }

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
        }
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
        let Some(map) = self.map.clone() else {
            return rest;
        };
        let hand = &mut added.hand;
        let mut mouse = Vec::new();
        let mut canvases = Vec::new();
        // Without other views, the camera also shows what is behind the panels.
        let mut whole = ui.ctx().content_rect();
        if let Some(views) = views {
            let tool = added.chosen.map(|_| (&mut *hand, &mut mouse));
            let shown = views.show(ui, &map, look, self.entity, tool);
            if let Some(entity) = shown.clicked {
                self.select(entity, &map, asks);
            }
            (rest, whole, canvases) = (shown.rest, shown.rest, shown.canvases);
        }
        // In 3D, those of all entities would hide the map.
        if !canvases.is_empty() {
            for line in &self.known.arrows(&map, None, ENTITY.gamma_multiply(0.6)) {
                canvases.iter().for_each(|canvas| canvas.line(line, 1.0));
            }
        }
        let mut lines = match self.entity {
            Some(entity) => self.known.arrows(&map, Some(entity), SELECTED),
            None => Vec::new(),
        };
        let sight = Sight::new(camera, whole);
        if let Some(i) = added.chosen {
            let view = ui.interact(rest, ui.scope_id().with("3D"), Sense::click_and_drag());
            let reach = sight.reach(REACH);
            hand.watch(ui, &view, reach, |p| sight.at(p), &mut mouse);
            let (tool, open) = (&mut added.tools.0[i], self.open());
            let mut requests = Vec::new();
            let before = tool.selected(&open);
            for mouse in &mouse {
                tool.mouse(mouse, &open, &mut requests);
            }
            asks.extend(requests.into_iter().map(Ask::RunWith));
            tool.draw(&open, &mut lines);
            let line = tool.selected(&open);
            let is_click = |mouse: &Mouse| matches!(mouse.action, Action::Press | Action::Release);
            let follows = std::mem::take(&mut self.follows_line) && line.is_some();
            if follows || mouse.iter().any(is_click) && before.or(line).is_some() {
                self.entity = line.and_then(|line| entity_on(&map, line));
                // The panels were perhaps drawn before.
                ui.ctx().request_repaint();
            }
            self.line = line;
        } else {
            self.line = None;
        }
        let painter = ui.painter().with_clip_rect(rest);
        if added.chosen.is_some() {
            draw_marks(&painter, &sight, &map);
        }
        for line in &lines {
            canvases.iter().for_each(|canvas| canvas.line(line, LINE));
            if let Some(ends) = sight.cut(line) {
                painter.line_segment(ends, Stroke::new(LINE, line.color));
            }
        }
        rest
    }

    fn projects(&mut self, ui: &mut egui::Ui, asks: &mut Vec<Ask>) {
        // Otherwise it would close when people click where they want to write.
        let stays = PopupCloseBehavior::CloseOnClickOutside;
        let menu = MenuButton::new("Project").config(MenuConfig::new().close_behavior(stays));
        let (button, _) = menu.ui(ui, |ui| {
            if let Some(ask) = self.choose_project(ui) {
                asks.push(ask);
                ui.close();
            }
        });
        if button.clicked() {
            asks.push(Ask::ListProjects);
        }
    }

    /// Instead of everything else, before there is a project.
    fn start_page(&mut self, ui: &mut egui::Ui, asks: &mut Vec<Ask>) {
        Panel::bottom("state").show(ui, |ui| self.errors(ui));
        CentralPanel::default().show(ui, |ui| {
            ui.heading("Projects");
            asks.extend(self.choose_project(ui));
        });
    }

    /// The projects, and the form to make one.
    fn choose_project(&mut self, ui: &mut egui::Ui) -> Option<Ask> {
        let mut ask = None;
        let list = ScrollArea::vertical().max_height(300.0);
        list.show(ui, |ui| {
            for name in &self.projects {
                let is_open = Some(name) == self.project.as_ref();
                if ui.selectable_label(is_open, name).clicked() && !is_open {
                    ask = Some(Ask::OpenProject(name.clone()));
                }
            }
        });
        ui.separator();
        ui.label("New project");
        ui.add(TextEdit::singleline(&mut self.new_folder).hint_text("Folder"));
        ui.add(TextEdit::singleline(&mut self.new_author).hint_text("Who makes it"));
        if ui.button("Create").clicked() {
            ask = Some(Ask::CreateProject);
        }
        ask
    }

    /// What is inside of a panel that people can move.
    fn panel(&mut self, ui: &mut egui::Ui, pane: Pane, asks: &mut Vec<Ask>) {
        if pane == Pane::Entities {
            if let Some(map) = self.map.clone() {
                self.problems(ui, &map, asks);
                self.entities(ui, &map, asks);
            }
            return;
        }
        let list = ScrollArea::vertical().auto_shrink([false; 2]);
        list.show(ui, |ui| match pane {
            Pane::Map | Pane::Entities | Pane::Added(_) => {}
            Pane::Maps => self.maps(ui, asks),
            Pane::Properties => self.properties(ui),
        });
    }

    fn maps(&self, ui: &mut egui::Ui, asks: &mut Vec<Ask>) {
        for name in &self.maps {
            let clicked = ui.selectable_label(*name == self.name, name).clicked();
            if clicked && *name != self.name {
                asks.push(Ask::Open(name.clone()));
            }
        }
    }

    fn actions(&self, ui: &mut egui::Ui, asks: &mut Vec<Ask>) {
        let (undo, redo) = self.steps;
        let mut button = |text: &str, enabled: bool, hint: &str, ask: Ask| {
            let button = ui.add_enabled(enabled, egui::Button::new(text));
            if button.on_hover_text(hint).clicked() {
                asks.push(ask);
            }
        };
        let hint = "Takes back the last change that was made with a command, also by an agent \
                    (Ctrl+Z)";
        button("Undo", undo > 0, hint, Ask::Run(UNDO));
        button("Redo", redo > 0, "Ctrl+Y or Ctrl+Shift+Z", Ask::Run(REDO));
        let bounds = self.changed.unwrap_or_default();
        button(
            "Look at the change",
            self.changed.is_some(),
            "Moves the camera to what the last change added or replaced",
            Ask::LookAt(bounds),
        );
        ui.separator();
        let mut can_connect = self.agents != NO_AGENTS;
        let label = "Let agents connect";
        if ui.checkbox(&mut can_connect, label).changed() {
            asks.push(Ask::LetAgentsConnect(can_connect));
        }
        ui.weak(self.agents);
    }

    fn errors(&self, ui: &mut egui::Ui) {
        for text in [&self.refused, &self.broken].into_iter().flatten() {
            ui.colored_label(ui.visuals().error_fg_color, text);
        }
    }

    fn doing(&self) -> String {
        let doing = self.preparing.unwrap_or("Ready");
        match self.percent {
            Some(percent) => format!("{doing}: {percent}%"),
            None => doing.into(),
        }
    }

    fn state(&self, ui: &mut egui::Ui, asks: &mut Vec<Ask>) {
        self.errors(ui);
        if let Some((command, result)) = &self.result {
            ui.collapsing(format!("Result of {command}"), |ui| {
                let text = ScrollArea::vertical().max_height(120.0);
                text.show(ui, |ui| ui.label(result));
            });
        }
        if !self.warnings.is_empty() {
            let title = format!("Warnings: {}", self.warnings.len());
            ui.collapsing(title, |ui| {
                let list = ScrollArea::vertical().max_height(120.0);
                list.show(ui, |ui| {
                    for warning in &self.warnings {
                        let Some(place) = warning.place else {
                            ui.label(&warning.text);
                            continue;
                        };
                        if ui.selectable_label(false, &warning.text).clicked() {
                            asks.push(Ask::LookAt(place));
                        }
                    }
                });
            });
        }
        ui.horizontal(|ui| {
            ui.label(self.doing());
            // As high as the text, so that nothing moves.
            if self.percent.is_some() && ui.small_button("Stop").clicked() {
                asks.push(Ask::StopLight);
            }
            if self.is_playing {
                ui.strong("The game is running");
            }
            ui.weak(
                "Hold the right mouse button to look around, and fly with W A S D, E up, Q down. \
                 Shift is faster.",
            );
        });
    }

    fn entities(&mut self, ui: &mut egui::Ui, map: &Map, asks: &mut Vec<Ask>) {
        let height = ui.text_style_height(&egui::TextStyle::Button);
        let list = ScrollArea::vertical().auto_shrink([false; 2]);
        list.show_rows(ui, height, map.entities.len(), |ui, rows| {
            for i in rows {
                let entity = &map.entities[i];
                let is_open = self.entity == Some(i);
                let text = RichText::new(title(entity));
                if ui.selectable_label(is_open, text).clicked() {
                    if is_open {
                        self.entity = None;
                    } else {
                        self.select(i, map, asks);
                    }
                }
            }
        });
    }

    /// What is wrong with the entities, below their list.
    fn problems(&mut self, ui: &mut egui::Ui, map: &Map, asks: &mut Vec<Ask>) {
        let count = self.known.problem_count;
        if count == 0 {
            return;
        }
        let mut clicked = None;
        Panel::bottom("problems").show(ui, |ui| {
            ui.strong(format!("Problems: {count}"));
            let list = ScrollArea::vertical().max_height(120.0);
            list.show(ui, |ui| {
                for (entity, problem) in &self.known.problems {
                    let text = format!("{}: {problem}", title(&map.entities[*entity]));
                    let is_open = self.entity == Some(*entity);
                    if ui.selectable_label(is_open, text).clicked() {
                        clicked = Some(*entity);
                    }
                }
            });
        });
        if let Some(entity) = clicked {
            self.select(entity, map, asks);
        }
    }

    fn select(&mut self, entity: usize, map: &Map, asks: &mut Vec<Ask>) {
        self.entity = Some(entity);
        let mover = map.movers.iter().find(|mover| mover.entity == entity);
        if let Some(mover) = mover {
            asks.push(Ask::LookAt(mover.bounds()));
        }
    }
}

/// Any change of a script gives another one.
fn revision_of_scripts(project: &Project) -> String {
    let (files, _) = project.read_scripts(MAX_SOURCE_BYTES);
    revision(format!("{files:?}").as_bytes())
}

/// Returns whether that changes anything.
fn replace<T: PartialEq>(old: &mut T, new: T) -> bool {
    std::mem::replace(old, new) != *old
}

/// The entity of a line, or of the shape there.
fn entity_on(map: &Map, line: usize) -> Option<usize> {
    let mut movers = map.movers.iter();
    let own = |mover: &&Mover| mover.brushes.iter().any(|b| b.line == Some(line));
    let with_shape = movers.find(own).map(|mover| mover.entity);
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
