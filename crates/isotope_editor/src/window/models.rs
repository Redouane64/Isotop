// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes models from the Blender files that people save while the window is open. One
//! thread looks for them and imports them, one at a time.
//!
//! What was already new or outdated when the project was opened waits for a click, because
//! a project from a stranger shouldn't start Blender by itself.

use super::*;
use crate::import::{Convert, Imported, Importer, Made, State, blend_files, why_outdated};
use assets::{Folder, Stamp};
use project::{ProjectSettings, SettingsFile};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::mpsc::{Sender, TryRecvError};
use std::time::Instant;

/// How often to look for changes.
const CHECK: Duration = Duration::from_secs(1);
/// A file must stay the same for so long. Otherwise something may still write to it.
const QUIET: Duration = Duration::from_millis(500);
/// Letters of a line. Names in a Blender file can have any length.
const MAX_LINE: usize = 400;
/// The height of the list of lines, which then scrolls.
const HEIGHT: f32 = 120.0;

/// What the window says about them.
#[derive(Default)]
pub struct Models {
    work: Option<Work>,
    importing: Option<String>,
    /// How many files wait for a click.
    waiting: usize,
    /// Why files have no new model, by their names.
    problems: BTreeMap<String, String>,
    /// The file of the last new model, and what to say about that.
    done: Option<(String, String)>,
}

/// Ends the import when it is dropped, and the thread soon after.
struct Work {
    /// Imports what waits.
    wanted: Sender<()>,
    news: Receiver<News>,
    importer: Arc<Importer>,
    cancel: Arc<AtomicBool>,
}

impl Drop for Work {
    fn drop(&mut self) {
        self.importer.stop(&self.cancel);
    }
}

enum News {
    Started(String),
    Ended(Box<Imported>),
    Waiting(usize),
    /// The file is no longer there.
    Gone(String),
}

impl Models {
    pub fn start(files: Folder, convert: Arc<Convert>) -> Result<Self, Error> {
        let importer = Arc::new(Importer::with(files.clone(), convert)?);
        let cancel = Arc::new(AtomicBool::new(false));
        let (wanted, asked) = channel();
        let (sender, news) = channel();
        let mut watcher = Watcher {
            files,
            importer: importer.clone(),
            cancel: cancel.clone(),
            news: sender,
            known: None,
            waiting: BTreeSet::new(),
            told: 0,
            queue: VecDeque::new(),
        };
        let thread = std::thread::Builder::new().name("models".into());
        let work = move || watcher.work(&asked);
        thread.spawn(work).map_err(Error::failed)?;
        Ok(Self {
            work: Some(Work {
                wanted,
                news,
                importer,
                cancel,
            }),
            ..Self::default()
        })
    }

    pub fn import_waiting(&mut self) {
        if let Some(work) = &self.work {
            // If the thread is gone, `follow` says so.
            let _ = work.wanted.send(());
            self.waiting = 0;
        }
    }

    /// Takes over what is new. Returns whether there was anything.
    pub fn follow(&mut self) -> bool {
        let mut is_new = false;
        while let Some(work) = &self.work {
            match work.news.try_recv() {
                Ok(News::Started(name)) => self.importing = Some(name),
                Ok(News::Ended(imported)) => self.end(*imported),
                Ok(News::Waiting(count)) => self.waiting = count,
                Ok(News::Gone(name)) => {
                    self.problems.remove(&name);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    (self.work, self.importing, self.waiting) = (None, None, 0);
                    let stopped = "importing stopped. To fix it: open the project again";
                    self.problems.insert("models".into(), stopped.into());
                }
            }
            is_new = true;
        }
        is_new
    }

    fn end(&mut self, imported: Imported) {
        self.importing = None;
        let name = imported.model;
        let old_problem = self.problems.remove(&name);
        if let Some(problem) = imported.problem {
            self.done.take_if(|(done, _)| *done == name);
            let mut text = problem.message;
            if let Some(fix) = problem.fix {
                text += &format!(". To fix it: {fix}");
            }
            self.problems.insert(name, shorten(text));
        } else if let Some(made) = imported.made {
            self.done = Some((name, shorten(describe(&made))));
        } else if old_problem.is_some() || self.done.as_ref().is_none_or(|(done, _)| *done != name)
        {
            let text = format!("{name} has not changed since its model was made");
            self.done = Some((name, text));
        }
    }

    pub fn importing(&self) -> Option<String> {
        let name = self.importing.as_ref()?;
        Some(format!("Importing {name}"))
    }

    /// Each problem, and a line that also says which files have it.
    pub fn problems(&self) -> Vec<(&str, String)> {
        let mut same = BTreeMap::<&str, Vec<&str>>::new();
        for (name, problem) in &self.problems {
            same.entry(problem).or_default().push(name);
        }
        let line = |(problem, names): (_, Vec<&str>)| {
            let line = match names.as_slice() {
                [name, _, ..] => format!("{name} and {} more: {problem}", names.len() - 1),
                names => format!("{}: {problem}", names.concat()),
            };
            (problem, line)
        };
        same.into_iter().map(line).collect()
    }

    /// The last new model.
    pub fn done(&self) -> Option<&str> {
        self.done.as_ref().map(|(_, text)| text.as_str())
    }

    /// At the bottom of the window.
    pub fn show(&mut self, ui: &mut egui::Ui, asks: &mut Vec<Ask>) {
        let color = ui.visuals().error_fg_color;
        let mut closed = None;
        if !self.problems.is_empty() {
            let list = ScrollArea::vertical().id_salt("models").max_height(HEIGHT);
            list.show(ui, |ui| {
                for (problem, text) in self.problems() {
                    if line(ui, RichText::new(text).color(color)) {
                        closed = Some(problem.to_owned());
                    }
                }
            });
        }
        if let Some(closed) = closed {
            self.problems.retain(|_, problem| *problem != closed);
        }
        if self.done().is_some_and(|done| line(ui, done.into())) {
            self.done = None;
        }
        if self.waiting > 0 {
            ui.horizontal(|ui| {
                let hint = "Makes the models of these files with the Blender on this computer";
                if ui.small_button("Import").on_hover_text(hint).clicked() {
                    asks.push(Ask::ImportModels);
                }
                ui.label(match self.waiting {
                    1 => "1 Blender file has no model yet, or an old one".into(),
                    count => format!("{count} Blender files have no model yet, or an old one"),
                });
            });
        }
    }
}

/// Returns whether someone closed it.
fn line(ui: &mut egui::Ui, text: RichText) -> bool {
    let row = ui.horizontal_wrapped(|ui| {
        let button = ui.small_button("Hide").on_hover_text("Hides this line");
        ui.label(text);
        button.clicked()
    });
    row.inner
}

fn describe(made: &Made) -> String {
    let (before, after) = (&made.before, &made.after);
    let mut text = format!("{}: {} triangles", made.output, after.triangles);
    if after.triangles < before.triangles {
        text += &format!(", made lighter from {}", before.triangles);
    } else if after.textures != before.textures {
        text += ", with smaller textures";
    }
    if let Some(warning) = made.warnings.first() {
        text += &format!(". {warning}");
    }
    text
}

fn shorten(text: String) -> String {
    let text = text.replace(['\n', '\r'], " ");
    match text.char_indices().nth(MAX_LINE) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text,
    }
}

/// What decides whether a model is up to date, by date and size.
#[derive(Clone, PartialEq)]
struct Stamps {
    blend: Stamp,
    model: Option<Stamp>,
    /// Of the settings of the project, which have the limits.
    settings: Option<Stamp>,
}

#[derive(Default)]
struct Known {
    /// None for a file that is new since the project was opened.
    seen: Option<Stamps>,
    /// Something else, and since when.
    changed: Option<(Stamps, Instant)>,
}

/// The thread.
struct Watcher {
    files: Folder,
    importer: Arc<Importer>,
    cancel: Arc<AtomicBool>,
    news: Sender<News>,
    /// All Blender files. None before the first look.
    known: Option<HashMap<String, Known>>,
    /// Those without a current model that nobody saved since the project was opened, and
    /// those that failed.
    waiting: BTreeSet<String>,
    /// How many of them the window knows of.
    told: usize,
    /// What to import, first the files that someone just saved.
    queue: VecDeque<String>,
}

impl Watcher {
    fn work(&mut self, asked: &Receiver<()>) {
        while !self.is_cancelled() {
            self.look();
            if let Some(name) = self.queue.pop_front() {
                self.import(name);
            }
            if self.told != self.waiting.len() {
                self.told = self.waiting.len();
                self.tell(News::Waiting(self.told));
            }
            let rest = match self.queue.is_empty() {
                true => CHECK,
                false => Duration::ZERO,
            };
            if asked.recv_timeout(rest) == Ok(()) {
                self.queue.extend(std::mem::take(&mut self.waiting));
                // The window already says so.
                self.told = 0;
            }
        }
    }

    fn is_cancelled(&self) -> bool {
        self.cancel.load(Relaxed)
    }

    fn tell(&self, news: News) {
        // Without the window, the work ends anyway.
        let _ = self.news.send(news);
    }

    fn look(&mut self) {
        let names = match blend_files(&self.files) {
            Ok(names) => names,
            // The next look may find them. `check-project` says what is wrong.
            Err(error) => {
                tracing::debug!(%error, "Blender files can't be listed");
                return;
            }
        };
        let settings = self.stamp(ProjectSettings::FILE);
        let is_first = self.known.is_none();
        let mut known = self.known.take().unwrap_or_default();
        known.retain(|name, _| {
            let is_there = names.binary_search(name).is_ok();
            if !is_there {
                self.waiting.remove(name);
                self.queue.retain(|queued| queued != name);
                let _ = self.news.send(News::Gone(name.clone()));
            }
            is_there
        });
        for name in names {
            let Some(blend) = self.stamp(&name) else {
                continue;
            };
            let now = Stamps {
                blend,
                model: self.stamp(&model_of(&name)),
                settings,
            };
            let file = known.entry(name.clone()).or_default();
            if is_first {
                file.seen = Some(now);
                self.check(name);
                continue;
            }
            if file.seen.as_ref() == Some(&now) {
                file.changed = None;
                continue;
            }
            match &file.changed {
                Some((changed, since)) if *changed == now => {
                    if since.elapsed() < QUIET {
                        continue;
                    }
                }
                _ => {
                    file.changed = Some((now, Instant::now()));
                    continue;
                }
            }
            file.changed = None;
            let before = file.seen.replace(now);
            if before.is_some_and(|before| before.blend == blend) {
                self.check(name);
                continue;
            }
            self.waiting.remove(&name);
            self.queue.retain(|queued| *queued != name);
            self.queue.push_front(name);
        }
        self.known = Some(known);
    }

    fn stamp(&self, file: &str) -> Option<Stamp> {
        let found = std::fs::metadata(self.files.path().join(file)).ok()?;
        Some((found.modified().ok()?, found.len()))
    }

    /// Whether a file that nobody saved waits for an import.
    fn check(&mut self, name: String) {
        // The window says what is wrong with the settings, and they change with the repair.
        let Ok(settings) = project::read_settings(&self.files) else {
            return;
        };
        if self.is_cancelled() || why_outdated(&settings, &self.files, &name).is_none() {
            self.waiting.remove(&name);
        } else if !self.queue.contains(&name) {
            self.waiting.insert(name);
        }
    }

    fn import(&mut self, name: String) {
        self.tell(News::Started(name.clone()));
        let imported = self.importer.run(&name, &self.cancel);
        if self.is_cancelled() {
            return;
        }
        let model = self.stamp(&model_of(&name));
        let known = self.known.as_mut().and_then(|known| known.get_mut(&name));
        if let Some(seen) = known.and_then(|file| file.seen.as_mut()) {
            seen.model = model;
        }
        if imported.state == State::Failed {
            self.waiting.insert(name);
        }
        self.tell(News::Ended(Box::new(imported)));
    }
}

fn model_of(blend: &str) -> String {
    let name = blend.strip_suffix(".blend").unwrap_or(blend);
    format!("{name}.glb")
}
