// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The window: a map in 3D that follows every change of its file, whoever makes
//! it. `docs/editor.md` explains it to people.

mod added;
mod flat;
mod follow;
mod look;
mod views;

use crate::maps::{Quality, maps_of};
use crate::screenshot::open;
use crate::serve::serve;
use added::Added;
use commands::{Call, Commands, Context, Error};
use editor_api::{Open, Request};
use follow::{News, Work};
use game_client::scene::{Scene, camera};
use game_client::view::View;
use glam::Vec3;
use look::{Bounds, Look};
use map_api::{Entity, Map};
use modules::Registry;
use physics_api::PlayerState;
use platform_api::{App, AppResult, Event, Flow, Key, MouseButton, Window};
use project::{LastView, MapPath, Workspace, revision};
use render_api::{Frame, Image, RenderError, Renderer, Renderers};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;
use ui_egui::Egui;
use ui_egui::egui::{self, Align, Layout, Panel, RichText, ScrollArea};
use views::Views;

/// How often to look whether the map has changed.
const CHECK: Duration = Duration::from_millis(250);
/// The commands behind the buttons and keys.
const UNDO: &str = "undo-map";
const REDO: &str = "redo-map";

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
    views: Views,
    held: HashSet<Key>,
    frame_at: Option<Duration>,
    checked_at: Option<Duration>,
    shown: Shown,
    scene: Option<Scene>,
    work: Option<Work>,
    agents: Option<Agents>,
}

/// What the panels say.
struct Shown {
    workspace: PathBuf,
    project: String,
    maps: Vec<String>,
    /// The open map.
    name: String,
    /// Of the version that is shown or being prepared.
    revision: String,
    /// The lines of the version before that, to find what changed.
    lines: HashSet<String>,
    map: Option<Arc<Map>>,
    /// The version that `map` was read from.
    map_revision: String,
    entity: Option<usize>,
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
    warnings: Vec<String>,
    preparing: Option<&'static str>,
    agents: &'static str,
    added: Added,
}

/// Lets agents connect, until it is dropped.
struct Agents {
    goes_on: Arc<AtomicBool>,
    news: Receiver<Result<(), Error>>,
}

impl Drop for Agents {
    fn drop(&mut self) {
        self.goes_on.store(false, Relaxed);
    }
}

/// What someone asked for with a button.
enum Ask {
    /// A command that needs only the name of the map.
    Run(&'static str),
    RunWith(Request),
    Open(String),
    LookAt(Bounds),
    LetAgentsConnect(bool),
}

const NO_AGENTS: &str = "Agents can't connect.";

impl Editor {
    pub fn open(
        registry: &mut Registry,
        commands: Commands,
        project: String,
        workspace: PathBuf,
    ) -> Result<Self, Error> {
        let mut context = crate::context(workspace.clone());
        context.get_mut::<Workspace>()?.limit_to(&project)?;
        let last = context.get::<Workspace>()?.last_view(&project);
        let name = match &last {
            Some(view) => view.map.to_string(),
            None => maps_of(&context, Some(&project))?.start().to_string(),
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
            views: Views::default(),
            held: HashSet::new(),
            frame_at: None,
            checked_at: None,
            shown: Shown {
                workspace,
                project,
                maps: Vec::new(),
                name,
                revision: String::new(),
                lines: HashSet::new(),
                map: None,
                map_revision: String::new(),
                entity: None,
                changed: None,
                steps: (0, 0),
                broken: None,
                refused: None,
                result: None,
                warnings: Vec::new(),
                preparing: None,
                agents: NO_AGENTS,
                added: Added::new(registry.take().unwrap_or_default()),
            },
            scene: None,
            work: None,
            agents: None,
        })
    }

    /// The last picture, for tests and coding agents.
    pub fn capture(&mut self) -> Option<Result<Image, RenderError>> {
        self.renderer.as_mut().map(|renderer| renderer.capture())
    }

    /// Looks for a new version of the map, and starts to prepare it.
    fn check(&mut self) -> Result<(), Error> {
        let shown = &mut self.shown;
        let maps = maps_of(&self.context, Some(&shown.project))?;
        if let Some(project) = &maps.project {
            shown.maps = project.map_names()?;
        }
        let file = maps.read(&shown.name)?;
        let workspace = self.context.get::<Workspace>()?;
        shown.steps = workspace.map_steps(&shown.project, &shown.name)?;
        let now = revision(&file);
        if now == shown.revision {
            return Ok(());
        }
        shown.revision = now;
        let text = String::from_utf8_lossy(&file);
        let new = text.lines().enumerate();
        let new = new.filter(|(_, line)| !shown.lines.contains(*line));
        let new: HashSet<usize> = new.map(|(i, _)| i + 1).collect();
        // Everything is new in a map that was just opened.
        let new = if shown.lines.is_empty() {
            HashSet::new()
        } else {
            new
        };
        shown.lines = text.lines().map(String::from).collect();
        shown.preparing = Some("Reading the map");
        self.work = Some(Work::start(
            shown.workspace.clone(),
            shown.project.clone(),
            shown.name.clone(),
            new,
        )?);
        Ok(())
    }

    /// Lets the next window open at the same map and place, once the camera rests.
    fn keep_view(&mut self) -> Result<(), Error> {
        let shown = &self.shown;
        let map = MapPath::new(&shown.name).filter(|_| shown.map.is_some());
        let view = map.map(|map| self.look.to_keep(map));
        if view.is_some() && view == self.rested && view != self.kept {
            self.kept = view.clone();
            if let Some(view) = &view {
                let workspace = self.context.get::<Workspace>()?;
                workspace.keep_view(&shown.project, view)?;
            }
        }
        self.rested = view;
        Ok(())
    }

    /// Shows what is ready of the new version. The old one stays until then.
    fn follow(&mut self) -> AppResult<()> {
        while let Some(news) = self.work.as_ref().and_then(Work::news) {
            let shown = &mut self.shown;
            match news {
                News::Map {
                    map,
                    changed,
                    mistakes,
                } => {
                    if let Some(last) = self.last.take() {
                        self.look = last;
                    } else if shown.map.is_none()
                        && let Some(spawn) = map.spawns.first()
                    {
                        let eyes = PlayerState::at(spawn.position).eye_height();
                        self.look = Look::from(spawn.position + Vec3::Z * eyes, spawn.yaw);
                    }
                    self.views.follow(&map);
                    shown.map = Some(map);
                    // Of a file that changed meanwhile, this is too old, so edits are refused.
                    shown.map_revision = shown.revision.clone();
                    shown.entity = None;
                    shown.changed = changed;
                    shown.warnings = mistakes;
                    shown.preparing = Some("Preparing a preview");
                }
                News::Contents(contents, quality) => {
                    let problems = contents.problems().into_iter();
                    let problems = problems.map(|(file, error)| format!("{file}: {error}"));
                    if matches!(quality, Quality::Preview) {
                        shown.warnings.extend(problems);
                    }
                    if let Some(renderer) = &mut self.renderer {
                        let renderer = renderer.as_mut();
                        let new = Scene::new(renderer, *contents)?;
                        if let Some(old) = self.scene.replace(new) {
                            old.destroy(renderer);
                        }
                    }
                    shown.broken = None;
                    shown.preparing = Some("Preparing the final light");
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
        let Some(agents) = &self.agents else {
            return Ok(());
        };
        match agents.news.try_recv() {
            Ok(Ok(())) => self.shown.agents = "Agents can connect. The terminal says how.",
            Ok(Err(error)) => {
                self.shown.refused = Some(error.to_string());
                self.let_agents_connect(false)?;
            }
            Err(_) => {}
        }
        Ok(())
    }

    fn let_agents_connect(&mut self, wanted: bool) -> AppResult<()> {
        self.agents = None;
        self.shown.agents = NO_AGENTS;
        if !wanted {
            return Ok(());
        }
        let goes_on = Arc::new(AtomicBool::new(true));
        let (sender, news) = channel();
        let going_on = goes_on.clone();
        let (project, workspace) = (self.shown.project.clone(), self.shown.workspace.clone());
        let work = move || {
            let on_start = || drop(sender.send(Ok(())));
            let goes_on = || going_on.load(Relaxed);
            if let Err(error) = serve(&project, workspace, false, on_start, goes_on) {
                let _ = sender.send(Err(error));
            }
        };
        let thread = std::thread::Builder::new().name("agents".into());
        thread.spawn(work)?;
        self.shown.agents = "Starting";
        self.agents = Some(Agents { goes_on, news });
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

    fn answer(&mut self, ask: Ask) -> AppResult<()> {
        self.shown.refused = None;
        self.shown.result = None;
        match ask {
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
                shown.entity = None;
                shown.changed = None;
                shown.broken = None;
                shown.warnings.clear();
                self.checked_at = None;
            }
            Ask::LookAt(bounds) => {
                if let Some(map) = &self.shown.map {
                    self.look.at(map, bounds);
                    self.views.look_at(bounds);
                }
            }
            Ask::LetAgentsConnect(wanted) => self.let_agents_connect(wanted)?,
        }
        Ok(())
    }

    fn look_around(&mut self, window: &mut dyn Window, looking: bool) {
        self.look.is_on = looking;
        self.held.clear();
        window.capture_mouse(looking);
    }
}

impl App for Editor {
    fn start(&mut self, window: &mut dyn Window) -> AppResult<()> {
        let target = window.target();
        self.size = target.size();
        self.renderer = Some(open(&self.renderers, None, target)?);
        window.set_title(&format!("{} - Isotope Editor", self.shown.project));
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
            Event::CloseRequested => return Ok(Flow::Exit),
            Event::PointerMoved { x, y } => self.pointer = egui::pos2(x, y),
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
            Event::FocusLost => self.look_around(window, false),
            Event::Key { key, pressed: true } => {
                self.held.insert(key);
                let has = |key| self.held.contains(&key);
                if has(Key::Control) && !self.look.is_on && !self.egui.is_writing() {
                    let ask = match (key, has(Key::Shift)) {
                        (Key::Letter('Z'), false) => Some(UNDO),
                        (Key::Letter('Z'), true) | (Key::Letter('Y'), false) => Some(REDO),
                        _ => None,
                    };
                    if let Some(command) = ask {
                        self.answer(Ask::Run(command))?;
                    }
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
        if self.checked_at.is_none_or(|at| now >= at + CHECK) {
            self.checked_at = Some(now);
            if let Err(error) = self.check() {
                self.shown.broken = Some(error.to_string());
                // So that it is shown again once it can be read.
                self.shown.revision.clear();
                self.shown.preparing = None;
                self.work = None;
            }
            if let Err(error) = self.keep_view() {
                tracing::warn!(%error, "the next window will open elsewhere");
            }
        }
        self.follow()?;
        let Some(renderer) = &mut self.renderer else {
            return Ok(Flow::Continue);
        };
        let renderer = renderer.as_mut();
        let mut asks = Vec::new();
        let (shown, free, scale) = (&mut self.shown, &mut self.free, window.scale());
        let (views, look) = (&mut self.views, &self.look);
        let overlay = self.egui.show(renderer, self.size, scale, now, |ui| {
            shown.panels(ui, &mut asks, &mut views.are_on);
            let mut rest = ui.available_rect_before_wrap();
            if let Some(map) = shown.map.clone().filter(|_| views.are_on) {
                let clicked;
                (rest, clicked) = views.show(ui, &map, look, shown.entity);
                if let Some(entity) = clicked {
                    shown.select(entity, &map, &mut asks);
                }
            }
            *free = rest * scale;
        })?;
        let camera = camera(self.look.eye, self.look.yaw, self.look.pitch);
        let area = self.views.are_on.then(|| {
            let egui::Rect { min, max } = self.free;
            [min.x, min.y, max.x, max.y].map(|n| n.round() as u32)
        });
        let [width, height] = area.map_or(self.size, |[left, top, right, bottom]| {
            // Panels can cover everything in a tiny window.
            [(left, right), (top, bottom)].map(|(from, to)| to.saturating_sub(from).max(1))
        });
        let view = View::new(&camera, width as f32 / height as f32);
        let scene = self.scene.as_ref();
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
        for ask in asks {
            self.answer(ask)?;
        }
        Ok(Flow::Continue)
    }

    fn is_loading(&self) -> bool {
        self.work.is_some()
    }
}

impl Shown {
    fn panels(&mut self, ui: &mut egui::Ui, asks: &mut Vec<Ask>, has_views: &mut bool) {
        Panel::top("actions").show(ui, |ui| {
            ui.horizontal(|ui| {
                self.actions(ui, asks);
                self.added.menu(ui);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.checkbox(has_views, "2D views");
                });
            });
        });
        Panel::bottom("state").show(ui, |ui| self.state(ui));
        Panel::left("lists").default_size(230.0).show(ui, |ui| {
            ui.heading("Maps");
            for name in &self.maps {
                let clicked = ui.selectable_label(*name == self.name, name).clicked();
                if clicked && *name != self.name {
                    asks.push(Ask::Open(name.clone()));
                }
            }
            ui.separator();
            ui.heading("Entities");
            if let Some(map) = self.map.clone() {
                self.entities(ui, &map, asks);
            }
        });
        let open = Open {
            folder: &self.project,
            map_name: &self.name,
            map: self.map.as_deref(),
            revision: &self.map_revision,
        };
        let requests = self.added.show(ui, &open);
        asks.extend(requests.into_iter().map(Ask::RunWith));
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

    fn state(&self, ui: &mut egui::Ui) {
        for text in [&self.refused, &self.broken].into_iter().flatten() {
            ui.colored_label(ui.visuals().error_fg_color, text);
        }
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
                        ui.label(warning);
                    }
                });
            });
        }
        ui.horizontal(|ui| {
            ui.label(self.preparing.unwrap_or("Ready"));
            ui.weak(
                "Hold the right mouse button to look around, and fly with W A S D, E up, Q down. \
                 Shift is faster.",
            );
        });
    }

    fn entities(&mut self, ui: &mut egui::Ui, map: &Map, asks: &mut Vec<Ask>) {
        if let Some(entity) = self.entity.and_then(|i| map.entities.get(i)) {
            Panel::bottom("entity").show(ui, |ui| {
                ui.strong(&entity.type_name);
                if let Some(line) = entity.line {
                    ui.weak(format!("line {line} of the map"));
                }
                for (name, value) in &entity.properties {
                    ui.horizontal_wrapped(|ui| {
                        ui.weak(name);
                        ui.label(value);
                    });
                }
            });
        }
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

    fn select(&mut self, entity: usize, map: &Map, asks: &mut Vec<Ask>) {
        self.entity = Some(entity);
        let mover = map.movers.iter().find(|mover| mover.entity == entity);
        if let Some(mover) = mover {
            asks.push(Ask::LookAt(mover.bounds()));
        }
    }
}

/// What the list and the 2D views call an entity.
fn title(entity: &Entity) -> String {
    let mut properties = entity.properties.iter();
    match properties.find(|(name, _)| name == "name") {
        Some((_, name)) => format!("{} {name}", entity.type_name),
        None => entity.type_name.clone(),
    }
}
