// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where the calls of an agent go: to the window that has the project open, or else to a
//! server in this program, which works without a window.

use crate::agents::announce;
use crate::agents::choose::{Situation, Target, Unclear, choose, nearby};
use crate::agents::helper::Options;
use crate::agents::remembered::recall;
use crate::serve::{Session, serve};
use commands::Error;
use mcp::client::Address;
use schemars::JsonSchema;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::channel;
use std::thread;
use std::time::{Duration, Instant};

/// How long the projects around the agent are taken as they were.
const NEARBY_TIME: Duration = Duration::from_secs(10);
/// A window that just opened takes a moment to let agents in.
const OPENING_TIME: Duration = Duration::from_secs(3);

const IN_WINDOW: &str = "This runs in the window of the editor, where the person sees it, and \
    show-view and show-in-view work.";
const ALONE: &str = "No window of the editor has this project open, so this runs without one: \
    show-view and show-in-view don't work, and nothing can be deleted.";

/// A project, as the agent gets to know it.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct Found {
    /// Choose it with this.
    pub project: PathBuf,
    /// What commands want as `folder`.
    pub folder: String,
    /// Whether a window of the editor has it open and lets agents in.
    pub in_window: bool,
}

/// Where a call goes.
pub struct Place {
    pub address: Address,
    /// What the agent must know about it, if that changed.
    pub note: Option<&'static str>,
}

pub struct Places {
    options: Options,
    /// `choose-project` was called with it.
    chosen: Option<PathBuf>,
    /// The project that the agent knows it works on, and whether in a window.
    told: Option<(PathBuf, bool)>,
    /// Since when that is the project. What the agent asked for before was for another.
    told_at: Instant,
    nearby: Option<(Instant, Vec<PathBuf>)>,
    alone: Option<Alone>,
}

/// A server in this program, until it is dropped.
struct Alone {
    project: PathBuf,
    address: Address,
    goes_on: Arc<AtomicBool>,
}

impl Drop for Alone {
    fn drop(&mut self) {
        self.goes_on.store(false, Relaxed);
    }
}

fn failed(message: impl Into<String>, fix: impl Into<String>) -> Error {
    Error::Failed {
        message: message.into(),
        file: None,
        line: None,
        fix: Some(fix.into()),
    }
}

/// As commands name it, where no window does.
fn name_of(project: &Path) -> String {
    let name = project.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

fn found(target: &Target) -> Found {
    let (project, folder, in_window) = match target {
        Target::Window(window) => (&window.project, window.name.clone(), true),
        Target::Alone(project) => (project, name_of(project), false),
    };
    Found {
        project: project.clone(),
        folder,
        in_window,
    }
}

impl Places {
    pub fn new(mut options: Options) -> Self {
        // Everything else has paths in this form.
        if let Ok(folder) = options.started_in.canonicalize() {
            options.started_in = folder;
        }
        Self {
            options,
            chosen: None,
            told: None,
            told_at: Instant::now(),
            nearby: None,
            alone: None,
        }
    }

    fn nearby(&mut self) -> Vec<PathBuf> {
        let is_new = |at: &Instant| at.elapsed() < NEARBY_TIME;
        match &self.nearby {
            Some((at, projects)) if is_new(at) => projects.clone(),
            _ => {
                let projects = nearby(&self.options.started_in);
                self.nearby = Some((Instant::now(), projects.clone()));
                projects
            }
        }
    }

    /// Without telling the agent.
    fn target(&mut self) -> Result<Target, Unclear> {
        let nearby = self.nearby();
        let last = self.told.as_ref().map(|(project, _)| &**project);
        let target = choose(&Situation {
            started_in: &self.options.started_in,
            chosen: self.chosen.as_deref(),
            last: last.filter(|project| project.is_dir()),
            open: &announce::find(&self.options.folder),
            nearby: &nearby,
        })?;
        let project = match &target {
            // The person may have said no in another window with the same project.
            Target::Window(window) => &window.project,
            Target::Alone(project) => project,
        };
        match recall(&self.options.folder, project) {
            Some(false) => Err(Unclear::Closed(project.clone())),
            _ => Ok(target),
        }
    }

    /// Waits for a window that is about to let agents in.
    fn clear_target(&mut self) -> Result<Target, Error> {
        let start = Instant::now();
        loop {
            match self.target() {
                Err(Unclear::Closed(_)) if start.elapsed() < OPENING_TIME => {
                    thread::sleep(Duration::from_millis(100));
                }
                target => return target.map_err(explain),
            }
        }
    }

    /// The window that the agent works in, if there is one. It changes nothing.
    pub fn window(&mut self) -> Option<Address> {
        match self.target().ok()? {
            Target::Window(window) => window.address,
            Target::Alone(_) => None,
        }
    }

    /// The agent gets to know where it works now. Returns what it knew before.
    fn told(&mut self, now: &Found) -> Option<(PathBuf, bool)> {
        let before = self.told.replace((now.project.clone(), now.in_window));
        if before.as_ref().map(|(project, _)| project) != Some(&now.project) {
            self.told_at = Instant::now();
        }
        before
    }

    /// Where a call goes that came in at `arrived`. An error if the agent did not know then
    /// which project that would change, and it knows afterwards.
    pub fn next(&mut self, arrived: Instant) -> Result<Place, Error> {
        let target = self.clear_target()?;
        let now = found(&target);
        let note = match self.told(&now) {
            Some((project, in_window)) if project == now.project && arrived >= self.told_at => {
                let note = if now.in_window { IN_WINDOW } else { ALONE };
                (in_window != now.in_window).then_some(note)
            }
            _ => return Err(other_project(&now)),
        };
        let address = match target {
            Target::Window(window) => {
                self.alone = None;
                window.address.ok_or_else(|| {
                    explain(Unclear::Closed(window.project)) // `choose` prevents it.
                })?
            }
            Target::Alone(project) => self.start_alone(project)?,
        };
        Ok(Place { address, note })
    }

    fn start_alone(&mut self, project: PathBuf) -> Result<Address, Error> {
        if let Some(alone) = &self.alone
            && alone.project == project
        {
            return Ok(alone.address.clone());
        }
        self.alone = None;
        let alone = Alone::start(project, &self.options)?;
        Ok(self.alone.insert(alone).address.clone())
    }

    /// Nothing answers there any more.
    pub fn forget(&mut self, address: &Address) {
        self.alone.take_if(|alone| alone.address == *address);
    }

    /// The one that the agent works on, if that is clear. It knows afterwards, but only the
    /// first time: a program that asks again may not pass it on.
    pub fn tell(&mut self) -> Option<Found> {
        let now = found(&self.target().ok()?);
        if self.told.is_none() {
            self.told(&now);
        }
        Some(now)
    }

    /// The same, and why it is not clear. `project` is a path, or the folder of one of
    /// [`Self::all`].
    pub fn choose(&mut self, project: Option<&str>) -> Result<Found, Error> {
        self.nearby = None;
        let before = self.chosen.clone();
        if let Some(wanted) = project {
            let all = self.all();
            let path = self.options.started_in.join(wanted).canonicalize().ok();
            let by_path = all.iter().find(|one| Some(&one.project) == path.as_ref());
            let mut by_name = all.iter().filter(|one| one.folder == wanted);
            let one = match (by_path, by_name.next(), by_name.next()) {
                (Some(one), _, _) | (None, Some(one), None) => one,
                _ => {
                    return Err(failed(
                        "this is not the path of one of the projects that you can work on",
                        "call choose-project without input for the list. Others can be reached \
                         if the person opens them in the Isotope Editor, or starts you in their \
                         folder",
                    ));
                }
            };
            self.chosen = Some(one.project.clone());
        }
        let target = self.clear_target();
        if target.is_err() {
            self.chosen = before;
        }
        let now = found(&target?);
        self.told(&now);
        Ok(now)
    }

    /// What the agent can choose from, each once.
    pub fn all(&mut self) -> Vec<Found> {
        let open = announce::find(&self.options.folder);
        let windows = open.into_iter().filter(|window| window.address.is_some());
        let mut all: Vec<_> = windows.map(|one| found(&Target::Window(one))).collect();
        all.dedup_by(|a, b| a.project == b.project);
        for project in self.nearby() {
            if all.iter().all(|one| one.project != project) {
                all.push(found(&Target::Alone(project)));
            }
        }
        all
    }
}

fn explain(unclear: Unclear) -> Error {
    match unclear {
        Unclear::Closed(project) => failed(
            format!(
                "the person does not let agents work on {}",
                project.display()
            ),
            "ask them to open it in the Isotope Editor and tick Let agents connect in the menu \
             Agents. Don't change its files in another way",
        ),
        Unclear::Several(projects) => {
            let projects = projects.iter().map(|one| one.display().to_string());
            failed(
                format!(
                    "it is not clear which project you mean: {}",
                    projects.collect::<Vec<_>>().join(", ")
                ),
                "call choose-project with one of them. Ask the person if you don't know which",
            )
        }
        Unclear::Nothing => failed(
            "no project is open in the Isotope Editor, and there is none where you were started",
            "ask the person to open their project in the Isotope Editor and tick Let agents \
             connect in the menu Agents",
        ),
    }
}

fn other_project(now: &Found) -> Error {
    let about = if now.in_window { IN_WINDOW } else { ALONE };
    failed(
        format!(
            "you now work on the project in {}. This call did nothing, because you did not know",
            now.project.display()
        ),
        format!(
            "if that is the project you mean, call it again with {} as folder. Else use \
             choose-project. {about}",
            now.folder
        ),
    )
}

impl Alone {
    fn start(project: PathBuf, options: &Options) -> Result<Self, Error> {
        let workspace = project.parent();
        let workspace = workspace.ok_or_else(|| Error::failed("a project needs a folder"))?;
        let session = Session {
            project: name_of(&project),
            workspace: workspace.into(),
            assemble: options.assemble,
            window: None,
            crashes: options.crashes.clone(),
        };
        let goes_on = Arc::new(AtomicBool::new(true));
        let going_on = goes_on.clone();
        let (sender, news) = channel();
        let work = move || {
            let started = |server: &mcp::Server| {
                let _ = sender.send(Ok(Address {
                    url: server.url(),
                    secret: server.secret().into(),
                }));
                Ok(())
            };
            // Nobody is there to ask, so what can't be undone is refused.
            if let Err(error) = serve(session, started, drop, || going_on.load(Relaxed)) {
                let _ = sender.send(Err(error));
            }
        };
        let thread = thread::Builder::new().name("agents".into());
        thread.spawn(work).map_err(Error::failed)?;
        let address = news.recv();
        Ok(Self {
            project,
            address: address.map_err(|_| Error::failed("the commands can't start"))??,
            goes_on,
        })
    }
}
