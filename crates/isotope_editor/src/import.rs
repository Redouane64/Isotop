// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes `models/x.glb` from `models/x.blend` with the installed Blender, for the
//! command `import-models` and for the window.
//!
//! The new file is marked with the hash of what it was made from. Only a file with a
//! mark is ever replaced.

use crate::command_line::wrong;
use crate::models::{Length, attachments, lengths};
use crate::names::MAX_FILES;
use crate::reduce::{Detail, NO_TYPE, Weight, fit, write};
use assets::{Asset, EntryKind, Folder, Importers, Mistake, Model, Name, Source};
use blender::Converted;
use commands::{Command, Context, Error};
use model_gltf::Mark;
use project::{MachineSettings, ModelType, ProjectSettings, Workspace, Writer};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Raise it when the same Blender file would become another model. Every model is then
/// imported again.
const IMPORTER: u32 = 4;
const MAX_BLEND_BYTES: u64 = 1 << 30;
/// Folders inside `models`, counting itself.
const MAX_DEPTH: usize = 8;
/// How often Blender starts again because its file changed meanwhile.
const MAX_TRIES: usize = 3;
/// An agent waits up to 5 minutes for the command, and no other command runs meanwhile.
const START_WITHIN: Duration = Duration::from_secs(240);
const RUN_IT: &str = "run import-models";
/// Someone may still be writing a file that changed less than this ago.
const SETTLED: Duration = Duration::from_secs(5);

pub fn commands() -> [Command; 1] {
    [Command::changes_project(
        "import-models",
        "Makes the models of a project from its Blender files that are new or changed, with the \
         Blender on this computer: models/guard.glb from models/guard.blend. The new file fits \
         the limits of its type. Never changes a .blend file, or a .glb file that was made in \
         another way. Without model, it skips a file that changed in the last 5 seconds, \
         because someone may still be writing it. Can take minutes.",
        import_models,
    )]
}

#[derive(Deserialize, JsonSchema)]
struct ImportModels {
    /// Name of the project's folder.
    folder: String,
    /// The only file to import, such as models/guard.blend, also if it has just changed.
    /// All in the folder models unless given.
    #[serde(default)]
    model: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct ImportedModels {
    /// What happened to each file, sorted by name.
    models: Vec<Imported>,
}

/// What happened to one Blender file.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Imported {
    /// The file in the project, such as models/guard.blend.
    pub model: String,
    /// Whether there is a new model now.
    pub state: State,
    /// Why there is no new model, unless the present one is up to date.
    pub problem: Option<Problem>,
    /// The new model.
    pub made: Option<Made>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// There is a new model.
    Imported,
    /// Nothing changed since the last import.
    UpToDate,
    /// The .glb file was made in another way, and stays as it is.
    ExportedByHand,
    /// There is no new model. An older one stays as it is.
    Failed,
    /// The command had no time left for it.
    NotStarted,
    /// The file changed a moment ago, so someone may still be writing it. Only a call
    /// without model skips it.
    Skipped,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Problem {
    /// What is wrong.
    pub message: String,
    /// What to do about it, if that is known.
    pub fix: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Made {
    /// The new file in the project.
    pub output: String,
    /// What is not in the model or looks different, and what to do about it.
    pub warnings: Vec<String>,
    /// What the model is for, as the project's settings say, or else small_prop.
    pub model_type: ModelType,
    /// The most that a model of this type may have.
    pub limit: Weight,
    /// As Blender made it.
    pub before: Detail,
    /// The new file.
    pub after: Detail,
    /// Its animations.
    pub animations: Vec<Length>,
    /// The points where something can be attached.
    pub attachments: Vec<String>,
}

fn import_models(context: &mut Context, input: ImportModels) -> Result<ImportedModels, Error> {
    let files = context.get::<Workspace>()?.find_files(&input.folder)?;
    let in_folder = |error: project::Error| error.inside(&input.folder);
    project::read_settings(&files).map_err(in_folder)?;
    let only = match input.model {
        Some(name) if BlendFile::new(&files, &name).is_err() => {
            let expected = "a Blender file in the folder models, such as models/guard.blend";
            return Err(wrong("model", expected, "another name"));
        }
        only => only,
    };
    let names = match &only {
        Some(name) => vec![name.clone()],
        None => blend_files(&files).map_err(in_folder)?,
    };
    let importer = Importer::new(files)?;
    let start = Instant::now();
    let models = names.into_iter().map(|name| {
        if start.elapsed() >= START_WITHIN {
            let fix = "run import-models again for the rest, or name this file with model";
            let reason = Mistake::with_fix("the files before it took too long", fix);
            return Imported::without_model(name, State::NotStarted, Some(reason));
        }
        match only {
            Some(_) => importer.run(&name, &AtomicBool::new(false)),
            None => importer.run_if_settled(&name, &AtomicBool::new(false)),
        }
    });
    Ok(ImportedModels {
        models: models.collect(),
    })
}

/// Whether a model of a project, such as `models/guard.glb`, was made by `import-models`.
pub fn is_imported(files: &Folder, model: &str) -> bool {
    let read = Name::new(model).and_then(|name| files.read(&name, Model::MAX_FILE_BYTES));
    read.is_ok_and(|bytes| model_gltf::mark(&bytes).is_some())
}

/// What `check-project` says about Blender files whose models are missing or old. It
/// needs no Blender.
pub fn outdated(settings: &ProjectSettings, files: &Folder) -> Vec<project::Error> {
    let names = match blend_files(files) {
        Ok(names) => names,
        Err(error) => return vec![error],
    };
    let problems = names.into_iter().filter_map(|name| {
        let mistake = why_outdated(settings, files, &name)?;
        Some(project::Error {
            file: name,
            line: None,
            message: mistake.message,
            fix: mistake.fix,
        })
    });
    problems.collect()
}

/// `None` if the model of a Blender file is up to date, or was exported by hand.
pub fn why_outdated(settings: &ProjectSettings, files: &Folder, name: &str) -> Option<Mistake> {
    let check = || {
        let blend = BlendFile::new(files, name)?;
        Ok(match blend.present()? {
            None => Some("was not imported yet, so no game has the model"),
            Some(mark) if !mark.is_up_to_date(&blend.mark(settings)?) => {
                Some("has changed since it was imported, or the limits of its type have")
            }
            Some(_) => None,
        })
    };
    match check() {
        Ok(None) | Err(Stop::ExportedByHand(_)) => None,
        Ok(Some(message)) => Some(Mistake::with_fix(message, RUN_IT)),
        Err(Stop::Failed(mistake)) => Some(mistake),
    }
}

/// The Blender files in the folder for models, sorted. Its backups, such as
/// `guard.blend1`, are not among them.
pub fn blend_files(project: &Folder) -> Result<Vec<String>, project::Error> {
    let mut found = Vec::new();
    let mut folders = vec![("models".to_owned(), 1)];
    while let Some((folder, depth)) = folders.pop() {
        // No engine file can be in a folder with another name.
        let Ok(name) = Name::new(&folder) else {
            continue;
        };
        let entries = match project.list(&name, MAX_FILES) {
            Err(assets::Error::Missing) => continue,
            entries => entries.map_err(|error| project::Error {
                file: folder.clone(),
                line: None,
                message: error.to_string(),
                fix: None,
            })?,
        };
        for entry in entries {
            let path = format!("{folder}/{}", entry.name);
            match entry.kind {
                EntryKind::File if path.ends_with(ENDING) => found.push(path),
                EntryKind::Folder if depth < MAX_DEPTH => folders.push((path, depth + 1)),
                _ => {}
            }
        }
    }
    found.sort();
    Ok(found)
}

const ENDING: &str = ".blend";

/// Does what Blender would: gets the file, the project's folder and when to stop.
pub type Convert =
    dyn Fn(&Path, &Path, &AtomicBool) -> Result<Converted, blender::Problem> + Send + Sync;

/// Imports the Blender files of one project. It can go to another thread, and several can
/// work on the same project.
pub struct Importer {
    project: Folder,
    importers: Importers,
    convert: Arc<Convert>,
    /// Held while Blender runs.
    converting: Mutex<()>,
}

impl Importer {
    pub fn new(project: Folder) -> Result<Self, Error> {
        Self::with(project, Arc::new(convert))
    }

    /// With something else than the installed Blender.
    pub fn with(project: Folder, convert: Arc<Convert>) -> Result<Self, Error> {
        let mut registry = modules::assemble(crate::MODULES).map_err(Error::failed)?;
        Ok(Self {
            project,
            importers: registry.take().map_err(Error::failed)?,
            convert,
            converting: Mutex::default(),
        })
    }

    /// Sets `cancel`, and waits until Blender has ended. The import that had it ends soon
    /// after.
    pub fn stop(&self, cancel: &AtomicBool) {
        cancel.store(true, Ordering::Relaxed);
        drop(self.lock());
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        let lock = self.converting.lock();
        lock.unwrap_or_else(PoisonError::into_inner)
    }

    /// Makes the model of a file such as `models/guard.blend`, unless it is up to date.
    /// Setting `cancel` ends this soon, and then nothing has changed.
    pub fn run(&self, name: &str, cancel: &AtomicBool) -> Imported {
        let imported = match self.import(name, cancel) {
            Ok(Some(made)) => Imported {
                model: name.into(),
                state: State::Imported,
                problem: None,
                made: Some(made),
            },
            Ok(None) => Imported::without_model(name.into(), State::UpToDate, None),
            Err(Stop::ExportedByHand(reason)) => {
                Imported::without_model(name.into(), State::ExportedByHand, Some(reason))
            }
            Err(Stop::Failed(reason)) => {
                Imported::without_model(name.into(), State::Failed, Some(reason))
            }
        };
        tracing::info!(model = name, state = ?imported.state, "Blender file checked");
        imported
    }

    /// The same, but leaves a file alone that changed a moment ago: another agent or
    /// Blender may be in the middle of writing it, and half a file is no model.
    pub fn run_if_settled(&self, name: &str, cancel: &AtomicBool) -> Imported {
        let age = || {
            let place = BlendFile::new(&self.project, name).ok()?.place().ok()?;
            let file = self.project.open_file(&place).ok()?;
            file.metadata().ok()?.modified().ok()?.elapsed().ok()
        };
        if age().is_none_or(|age| age >= SETTLED) {
            return self.run(name, cancel);
        }
        let message = "changed a moment ago, so someone may still be writing it";
        let fix = "run import-models again in a few seconds, or name this file with model";
        let reason = Mistake::with_fix(message, fix);
        Imported::without_model(name.into(), State::Skipped, Some(reason))
    }

    fn import(&self, name: &str, cancel: &AtomicBool) -> Result<Option<Made>, Stop> {
        let blend = BlendFile::new(&self.project, name)?;
        blend.place()?;
        for _ in 0..MAX_TRIES {
            let present = blend.present()?;
            let settings = project::read_settings(&self.project);
            let settings = settings.map_err(|error| Mistake {
                message: error.to_string(),
                line: None,
                fix: error.fix,
            })?;
            let mark = blend.mark(&settings)?;
            if present.is_some_and(|present| present.is_up_to_date(&mark)) {
                return Ok(None);
            }
            let made = self.make(&blend, &settings, &mark, cancel);
            if cancel.load(Ordering::Relaxed) {
                return Err(Mistake::with_fix("the import was cancelled", "start it again").into());
            }
            let writer = Writer::new(&self.project).map_err(Mistake::from)?;
            // Otherwise, Blender could have read another version than the mark says.
            if !blend.mark(&settings)?.is_up_to_date(&mark) {
                continue;
            }
            let (bytes, made) = made?;
            // Someone can have exported one by hand meanwhile.
            blend.present()?;
            let place = blend.place_of_model()?;
            writer.write(&place, &bytes).map_err(Mistake::from)?;
            return Ok(Some(made));
        }
        let message = "the file changed again and again while Blender read it";
        Err(Mistake::with_fix(message, "import it again when it stays the same").into())
    }

    /// The new file, and what is in it.
    fn make(
        &self,
        blend: &BlendFile,
        settings: &ProjectSettings,
        mark: &Mark,
        cancel: &AtomicBool,
    ) -> Result<(Vec<u8>, Made), Mistake> {
        let folder = self.project.path();
        let converting = self.lock();
        if cancel.load(Ordering::Relaxed) {
            return Err("the import was cancelled".into());
        }
        let converted = (self.convert)(&folder.join(blend.place()?), folder, cancel);
        drop(converting);
        let Converted { glb, mut warnings } =
            converted.map_err(|problem| Mistake::with_fix(problem.message, problem.fix))?;

        let named_type = settings.model_type(blend.model.as_str());
        let model_type = named_type.unwrap_or_default();
        let limit = settings.models.of(model_type);
        let in_model = |mistake: Mistake| Mistake {
            message: format!("the model {}", mistake.message),
            ..mistake
        };
        let (source, lighter) = fit(&glb, &self.importers, model_type, &limit).map_err(in_model)?;
        if lighter.is_some() && named_type.is_none() {
            warnings.push(NO_TYPE.into());
        }
        let model = lighter.as_ref().unwrap_or(&source);
        let mark = Mark {
            before: lighter.as_ref().map(|_| Weight::new(&source).into()),
            ..mark.clone()
        };
        let (bytes, model) = write(model, Some(&mark), &self.importers).map_err(in_model)?;
        let made = Made {
            output: blend.model.to_string(),
            warnings,
            model_type,
            limit: limit.into(),
            before: Detail::new(&source, glb.len()),
            after: Detail::new(&model, bytes.len()),
            animations: lengths(&model),
            attachments: attachments(&model),
        };
        Ok((bytes, made))
    }
}

impl Imported {
    fn without_model(model: String, state: State, reason: Option<Mistake>) -> Self {
        Self {
            model,
            state,
            problem: reason.map(|Mistake { message, fix, .. }| Problem { message, fix }),
            made: None,
        }
    }
}

/// With the Blender in machine.toml, or else the one that is found.
pub fn convert(
    file: &Path,
    project: &Path,
    cancel: &AtomicBool,
) -> Result<Converted, blender::Problem> {
    let settings = project::user_folder().map(|folder| project::load(&folder));
    let settings: MachineSettings = settings
        .transpose()
        .map_err(|error| blender::Problem {
            message: error.to_string(),
            fix: error.fix.unwrap_or_else(|| "correct the file".into()),
        })?
        .unwrap_or_default();
    let program = settings.blender.as_deref().map(Path::new);
    blender::find(program, cancel)?.convert(file, project, cancel)
}

/// Why there is no new model.
enum Stop {
    ExportedByHand(Mistake),
    Failed(Mistake),
}

impl From<Mistake> for Stop {
    fn from(mistake: Mistake) -> Self {
        Self::Failed(mistake)
    }
}

/// A Blender file of a project, which need not exist.
struct BlendFile<'a> {
    project: &'a Folder,
    name: Name,
    /// The file that is made from it.
    model: Name,
}

impl<'a> BlendFile<'a> {
    fn new(project: &'a Folder, name: &str) -> Result<Self, Mistake> {
        let inside = |name: &str| {
            let name = name.strip_suffix(ENDING)?;
            name.starts_with("models/").then(|| format!("{name}.glb"))
        };
        let model = inside(name).ok_or("the file is not a Blender file in the folder models")?;
        let checked = |name: &str| {
            Name::new(name).map_err(|_| {
                Mistake::with_fix(
                    "the file has a name that not every system can have",
                    "rename it: use up to 64 characters, none of them special, and no . or - \
                     at the start",
                )
            })
        };
        Ok(Self {
            project,
            name: checked(name)?,
            model: checked(&model)?,
        })
    }

    /// From the project folder.
    fn place(&self) -> Result<PathBuf, Mistake> {
        // However little of it may be read, a file that is there is never missing. This
        // also tells upper from lower case on every system.
        if self.project.read(&self.name, 0) == Err(assets::Error::Missing) {
            return Err(Mistake::with_fix("there is no such file", "check its name"));
        }
        let place = self.project.find(self.name.as_str());
        place.map_err(|error| format!("the file {error}").into())
    }

    fn place_of_model(&self) -> Result<PathBuf, Mistake> {
        let (folder, file) = self.model.as_str().rsplit_once('/').unwrap_or_default();
        let folder = self.project.find(folder);
        Ok(folder.map_err(|error| error.to_string())?.join(file))
    }

    /// What belongs into the model that is made now. The limits are part of the hash,
    /// because the same file becomes another model with others.
    fn mark(&self, settings: &ProjectSettings) -> Result<Mark, Mistake> {
        let unreadable = |error: String| Mistake::from(format!("the file can't be read: {error}"));
        let file = self.project.open_file(&self.place()?);
        let file = file.map_err(|error| unreadable(error.to_string()))?;
        let failed = |error: std::io::Error| unreadable(error.kind().to_string());
        if file.metadata().map_err(failed)?.len() > MAX_BLEND_BYTES {
            let message = format!("the file is larger than {} MiB", MAX_BLEND_BYTES >> 20);
            let fix = "use smaller pictures, and split it into several files";
            return Err(Mistake::with_fix(message, fix));
        }
        let mut file = file.take(MAX_BLEND_BYTES);
        let mut hash = Sha256::new();
        let mut buffer = vec![0; 1 << 16];
        while let count @ 1.. = file.read(&mut buffer).map_err(failed)? {
            hash.update(&buffer[..count]);
        }
        let model_type = settings.model_type(self.model.as_str());
        let limit = settings.models.of(model_type.unwrap_or_default());
        for number in [limit.triangles, limit.texture_size, limit.bones] {
            hash.update(number.to_le_bytes());
        }
        let hash = hash.finalize();
        Ok(Mark {
            source: hash.iter().map(|byte| format!("{byte:02x}")).collect(),
            importer: IMPORTER,
            before: None,
        })
    }

    /// The mark of the model that is there now. Fails if it may not be replaced.
    fn present(&self) -> Result<Option<Mark>, Stop> {
        let model = &self.model;
        let by_hand = |what: &str| {
            Stop::ExportedByHand(Mistake::with_fix(
                format!("{model} {what}, so it is left as it is"),
                "remove or rename it, and Isotope makes it from the Blender file",
            ))
        };
        let dir = self.project.dir();
        let dir = dir.map_err(|error| Mistake::from(error.kind().to_string()))?;
        match dir.symlink_metadata(self.place_of_model()?) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(Mistake::from(error.kind().to_string()).into()),
            Ok(found) if !found.is_file() => return Err(by_hand("is a link or a folder")),
            Ok(_) => {}
        }
        match self.project.read(model, Model::MAX_FILE_BYTES) {
            Ok(bytes) => match model_gltf::mark(&bytes) {
                Some(mark) => Ok(Some(mark)),
                None => Err(by_hand("was not made by Isotope, but exported by hand")),
            },
            // Some systems take two such names for the same file.
            Err(assets::Error::Missing) => {
                Err(by_hand("is there with other upper and lower case letters"))
            }
            Err(error) => Err(by_hand(&error.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::AtomicUsize;

    /// A character with 1498 triangles and 22 bones.
    const PLAYER: &[u8] = include_bytes!("../../../test-files/models/player.glb");
    const SETTINGS: &str = "format = 1\nname = \"Game\"\nversion = \"1.0.0\"\nauthor = \"Ada\"\n\
        license = \"MIT\"\nstart_map = \"maps/start.map\"\n";

    /// A project, which is deleted afterwards.
    struct Game(PathBuf);

    impl Game {
        fn new(test: &str) -> Self {
            let name = format!("isotope-import-{}-{test}", std::process::id());
            let game = Self(std::env::temp_dir().join(name));
            fs::create_dir_all(game.0.join("models")).unwrap();
            game.write("isotope.toml", SETTINGS);
            game.write("models/player.blend", "1");
            game
        }

        fn write(&self, file: &str, content: impl AsRef<[u8]>) {
            fs::write(self.0.join(file), content).unwrap();
        }

        fn read(&self, file: &str) -> Vec<u8> {
            fs::read(self.0.join(file)).unwrap()
        }

        fn has_model(&self) -> bool {
            self.0.join("models/player.glb").exists()
        }

        fn files(&self) -> Folder {
            Folder::open(&self.0).unwrap()
        }

        /// `convert` gets the file and does what Blender would.
        fn importer(
            &self,
            convert: impl Fn(&Path) -> Result<Converted, blender::Problem> + Send + Sync + 'static,
        ) -> Importer {
            let convert = Arc::new(move |file: &Path, _: &Path, _: &AtomicBool| convert(file));
            Importer::with(self.files(), convert).unwrap()
        }

        /// Also counts how often it converts something.
        fn counting(&self) -> (Importer, Arc<AtomicUsize>) {
            let count = Arc::new(AtomicUsize::new(0));
            let counted = count.clone();
            let importer = self.importer(move |_| {
                counted.fetch_add(1, Ordering::Relaxed);
                player()
            });
            (importer, count)
        }

        /// The files that `check-project` warns about.
        fn outdated(&self) -> Vec<String> {
            let settings = project::read_settings(&self.files()).unwrap();
            let outdated = outdated(&settings, &self.files());
            outdated.into_iter().map(|error| error.file).collect()
        }
    }

    impl Drop for Game {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn player() -> Result<Converted, blender::Problem> {
        Ok(Converted {
            glb: PLAYER.into(),
            warnings: vec!["no smoke".into()],
        })
    }

    fn run(importer: &Importer) -> Imported {
        importer.run("models/player.blend", &AtomicBool::new(false))
    }

    #[track_caller]
    fn assert_stops(imported: Imported, state: State, message: &str) {
        assert_eq!(imported.state, state, "{imported:?}");
        let problem = imported.problem.unwrap();
        assert!(problem.message.contains(message), "{problem:?}");
        assert!(imported.made.is_none());
    }

    #[test]
    fn a_model_is_made_when_its_file_or_its_limits_change() {
        let game = Game::new("again");
        let (importer, count) = game.counting();
        let count = || count.load(Ordering::Relaxed);
        assert_eq!(game.outdated(), ["models/player.blend"]);

        let made = run(&importer).made.unwrap();
        assert_eq!(made.output, "models/player.glb");
        assert_eq!(made.warnings, ["no smoke"]);
        assert_eq!(made.model_type, ModelType::Character);
        assert_eq!((made.before.triangles, made.after.triangles), (1498, 1498));
        assert_eq!(made.attachments, ["grip.L", "grip.R"]);
        assert!(made.animations.len() > 7);
        assert_eq!(game.outdated(), [""; 0]);
        assert!(is_imported(&game.files(), "models/player.glb"));
        assert_eq!(run(&importer).state, State::UpToDate);
        assert_eq!(count(), 1);

        game.write("models/player.blend", "2");
        assert_eq!(game.outdated(), ["models/player.blend"]);
        assert_eq!(run(&importer).state, State::Imported);
        assert_eq!(count(), 2);

        let limit = "[models.character]\ntriangles = 1000\n";
        game.write("isotope.toml", format!("{SETTINGS}{limit}"));
        assert_eq!(game.outdated(), ["models/player.blend"]);
        let made = run(&importer).made.unwrap();
        assert_eq!(made.before.triangles, 1498);
        let mark = model_gltf::mark(&game.read("models/player.glb")).unwrap();
        let before = mark.before.unwrap();
        assert_eq!((before.triangles, before.bones), (1498, 22));
        assert!((900..=1000).contains(&made.after.triangles), "{made:?}");
        assert_eq!(game.outdated(), [""; 0]);

        // By another version of the importer.
        let model = game.read("models/player.glb");
        let mut mark = model_gltf::mark(&model).unwrap();
        mark.importer += 1;
        let model = model_gltf::import(&model, &importer.importers).unwrap();
        game.write("models/player.glb", model_gltf::write(&model, Some(&mark)));
        assert_eq!(game.outdated(), ["models/player.blend"]);
        assert_eq!(run(&importer).state, State::Imported);
        assert_eq!(count(), 4);
        assert_eq!(fs::read_dir(game.0.join("models")).unwrap().count(), 2);
    }

    #[test]
    fn a_file_that_someone_may_still_write_waits() {
        let game = Game::new("settled");
        let (importer, count) = game.counting();
        let import = || importer.run_if_settled("models/player.blend", &AtomicBool::new(false));
        assert_stops(import(), State::Skipped, "a moment ago");
        assert_eq!(count.load(Ordering::Relaxed), 0);
        assert!(!game.has_model());

        let blend = game.0.join("models/player.blend");
        let file = fs::File::options().write(true).open(blend).unwrap();
        file.set_modified(std::time::SystemTime::now() - SETTLED)
            .unwrap();
        assert_eq!(import().state, State::Imported);
        assert!(game.has_model());
        // Whoever names the file knows that it is whole.
        game.write("models/player.blend", "2");
        assert_eq!(run(&importer).state, State::Imported);
    }

    #[test]
    fn a_model_that_was_exported_by_hand_stays() {
        let game = Game::new("hand");
        game.write("models/player.glb", PLAYER);
        let (importer, count) = game.counting();
        assert_stops(run(&importer), State::ExportedByHand, "by hand");
        assert!(!is_imported(&game.files(), "models/player.glb"));
        assert_eq!(count.load(Ordering::Relaxed), 0);
        assert_eq!(game.outdated(), [""; 0]);
        assert!(game.read("models/player.glb") == PLAYER);

        // Even if it appears while Blender works.
        fs::remove_file(game.0.join("models/player.glb")).unwrap();
        let importer = game.importer(|file| {
            fs::write(file.with_extension("glb"), "mine").unwrap();
            player()
        });
        assert_stops(run(&importer), State::ExportedByHand, "by hand");
        assert_eq!(game.read("models/player.glb"), b"mine");
    }

    #[cfg(unix)]
    #[test]
    fn nothing_is_read_or_written_through_a_link() {
        use std::os::unix::fs::symlink;
        let (game, other) = (Game::new("links"), Game::new("linked"));
        let (importer, count) = game.counting();
        run(&other.counting().0);
        let theirs = other.read("models/player.glb");
        let model = game.0.join("models/player.glb");
        symlink(other.0.join("models/player.glb"), &model).unwrap();
        assert_stops(run(&importer), State::ExportedByHand, "is a link");
        assert!(other.read("models/player.glb") == theirs);

        fs::remove_file(model).unwrap();
        fs::remove_file(game.0.join("models/player.blend")).unwrap();
        let blend = other.0.join("models/player.blend");
        symlink(blend, game.0.join("models/player.blend")).unwrap();
        assert_stops(run(&importer), State::Failed, "outside");
        symlink(other.0.join("models"), game.0.join("models/more")).unwrap();
        let inside = importer.run("models/more/player.blend", &AtomicBool::new(false));
        assert_stops(inside, State::Failed, "outside");
        assert_eq!(blend_files(&game.files()).unwrap(), [""; 0]);
        assert_eq!(count.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn a_file_that_changes_meanwhile_is_read_again() {
        let game = Game::new("meanwhile");
        let importer = game.importer(|file| {
            // Only the first time.
            fs::write(file, "2").unwrap();
            player()
        });
        assert_eq!(run(&importer).state, State::Imported);
        assert_eq!(run(&importer).state, State::UpToDate);

        // What Blender says about a file that was half written doesn't count either.
        let importer = game.importer(|file| match fs::read(file).unwrap().as_slice() {
            b"half" => {
                fs::write(file, "whole").unwrap();
                Err(problem())
            }
            _ => player(),
        });
        game.write("models/player.blend", "half");
        assert_eq!(run(&importer).state, State::Imported);

        fs::remove_file(game.0.join("models/player.glb")).unwrap();
        let importer = game.importer(|file| {
            let text = fs::read_to_string(file).unwrap();
            fs::write(file, text + "+").unwrap();
            player()
        });
        assert_stops(run(&importer), State::Failed, "again and again");
        assert!(!game.has_model());
    }

    fn problem() -> blender::Problem {
        blender::Problem {
            message: "the file is damaged".into(),
            fix: "save it again".into(),
        }
    }

    #[test]
    fn the_old_model_stays_if_there_is_no_new_one() {
        let game = Game::new("failed");
        run(&game.counting().0);
        let old = game.read("models/player.glb");
        game.write("models/player.blend", "2");
        let importer = game.importer(|_| Err(problem()));
        let imported = run(&importer);
        assert_eq!(
            imported.problem.as_ref().unwrap().fix.as_deref(),
            Some("save it again")
        );
        assert_stops(imported, State::Failed, "is damaged");

        // It is a small prop, with at most 16 bones.
        let (importer, _) = game.counting();
        game.write("models/guard.blend", "1");
        let guard = importer.run("models/guard.blend", &AtomicBool::new(false));
        assert_stops(guard, State::Failed, "the model has 22 bones");
        assert!(!game.0.join("models/guard.glb").exists());

        let cancel = Arc::new(AtomicBool::new(false));
        let also = cancel.clone();
        let importer = game.importer(move |_| {
            also.store(true, Ordering::Relaxed);
            player()
        });
        let cancelled = importer.run("models/player.blend", &cancel);
        assert_stops(cancelled, State::Failed, "cancelled");
        assert!(game.read("models/player.glb") == old);
    }

    #[test]
    fn several_imports_at_once_leave_whole_models() {
        let game = Game::new("at-once");
        let settings = format!("{SETTINGS}[model_types]\n\"models/b.glb\" = \"character\"\n");
        game.write("isotope.toml", settings);
        game.write("models/b.blend", "1");
        let threads = (0..6).map(|i| {
            let (importer, _) = game.counting();
            let name = ["models/player.blend", "models/b.blend"][i % 2];
            std::thread::spawn(move || importer.run(name, &AtomicBool::new(false)))
        });
        for thread in threads.collect::<Vec<_>>() {
            let state = thread.join().unwrap().state;
            assert!(matches!(state, State::Imported | State::UpToDate));
        }
        assert_eq!(game.outdated(), [""; 0]);
        let importers = game.counting().0.importers;
        for model in ["models/player.glb", "models/b.glb"] {
            model_gltf::import(&game.read(model), &importers).unwrap();
        }
    }

    #[test]
    fn only_blender_files_are_found() {
        let game = Game::new("found");
        fs::create_dir_all(game.0.join("models/town/old")).unwrap();
        for file in [
            "models/player.blend1",
            "models/.hidden.blend",
            "models/town/old/tree.blend",
            "models/-odd.blend",
            "models/drum.glb",
        ] {
            game.write(file, "1");
        }
        let names = [
            "models/-odd.blend",
            "models/player.blend",
            "models/town/old/tree.blend",
        ];
        assert_eq!(blend_files(&game.files()).unwrap(), names);
        assert_eq!(game.outdated(), names);
        let (importer, count) = game.counting();
        let run = |name| importer.run(name, &AtomicBool::new(false));
        assert_stops(run("models/-odd.blend"), State::Failed, "name");
        assert_stops(run("models/gone.blend"), State::Failed, "no such file");
        assert_stops(run("models/gone/a.blend"), State::Failed, "no such file");
        assert_stops(
            run("models/player.blend1"),
            State::Failed,
            "not a Blender file",
        );
        assert_eq!(count.load(Ordering::Relaxed), 0);
    }

    /// The file is as large as it says, but takes no space on the disk. Windows would fill
    /// it with zeros.
    #[cfg(unix)]
    #[test]
    fn a_huge_file_is_not_read() {
        let game = Game::new("huge");
        let file = fs::File::create(game.0.join("models/player.blend")).unwrap();
        file.set_len(MAX_BLEND_BYTES + 1).unwrap();
        let (importer, _) = game.counting();
        assert_stops(run(&importer), State::Failed, "larger than 1024 MiB");
    }
}
