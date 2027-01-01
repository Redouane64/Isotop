// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Blender files that someone saves while the window is open become models by themselves.
//! All but one of these tests use something else than Blender.

mod editor;

use assets::Folder;
use blender::{Converted, Problem};
use content::Maps;
use editor::{Project, difference, left, save};
use game_start::Options;
use isotope_editor::import::{Convert, Importer, State, blend_files, why_outdated};
use isotope_editor::window::Editor;
use platform_api::{App, AppResult, Event, Flow, Platform, Window, WindowOptions};
use platform_test::Scripted;
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const DRUM: &[u8] = include_bytes!("../../../test-files/models/drum.glb");
const PLAYER: &[u8] = include_bytes!("../../../test-files/models/player.glb");
/// Slow computers can take this long for each step.
const LATE: Duration = Duration::from_secs(120);

const ONE_WAITS: &str = "1 Blender file has no model yet, or an old one";
const OLD: &str = "old.blend";
const TWO_WAIT: &str = "2 Blender files have no model yet, or an old one";

/// In place of Blender. A file that says "bad" is damaged, and one that is a model already
/// stays as it is. All others become a drum.
#[derive(Default)]
struct Fake {
    /// The names of the files that it got.
    got: Mutex<Vec<String>>,
    is_missing: AtomicBool,
    /// It doesn't end before this is false or it is cancelled.
    is_busy: AtomicBool,
    cancelled: AtomicUsize,
}

impl Fake {
    fn convert(self: &Arc<Self>) -> Arc<Convert> {
        let fake = self.clone();
        Arc::new(move |file, _, cancel| {
            let name = file.file_name().unwrap().to_str().unwrap();
            fake.got.lock().unwrap().push(name.into());
            let problem = |message: &str, fix: &str| {
                Err(Problem {
                    message: message.into(),
                    fix: fix.into(),
                })
            };
            if fake.is_missing.load(Relaxed) {
                return problem("Blender is not installed", "install it");
            }
            while fake.is_busy.load(Relaxed) {
                if cancel.load(Relaxed) {
                    // As long as Blender may need to end.
                    std::thread::sleep(Duration::from_millis(200));
                    fake.cancelled.fetch_add(1, Relaxed);
                    return problem("the conversion was cancelled", "start it again");
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            let glb = match fs::read(file).unwrap() {
                text if text.starts_with(b"bad") => {
                    return problem("the file is damaged", "save it again");
                }
                model if model.starts_with(b"glTF") => model,
                _ => DRUM.into(),
            };
            Ok(Converted {
                glb,
                warnings: vec!["Smoke is left out".into(), "Fire too".into()],
            })
        })
    }

    fn got(&self) -> Vec<String> {
        self.got.lock().unwrap().clone()
    }
}

/// The window, as a test uses it.
struct Used<'a> {
    editor: &'a mut Editor,
    window: &'a mut dyn Window,
    now: Duration,
}

impl Used<'_> {
    fn click(&mut self, text: &str) {
        let place = self.editor.place_of(text).unwrap();
        for (_, event) in left(0, place) {
            self.editor.event(self.window, event).unwrap();
            self.editor.frame(self.window, self.now).unwrap();
        }
    }

    fn shows(&self, text: &str) -> bool {
        self.editor.place_of(text).is_ok()
    }
}

type Step<'a> = (&'a str, Box<dyn FnMut(&mut Used) -> bool + 'a>);

/// Goes to the next step once one returns true, and closes after the last.
struct Steps<'a> {
    editor: Editor,
    steps: Vec<Step<'a>>,
    at: usize,
    since: Instant,
}

impl App for Steps<'_> {
    fn start(&mut self, window: &mut dyn Window) -> AppResult<()> {
        self.editor.start(window)
    }

    fn event(&mut self, window: &mut dyn Window, event: Event) -> AppResult<Flow> {
        self.editor.event(window, event)
    }

    fn frame(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        // Only when a real window would.
        if self.editor.rest(now)?.is_zero() {
            self.editor.frame(window, now)?;
        }
        // What it still finds about the map moves everything at the bottom.
        if self.at == 0 && self.editor.state() != "Ready" {
            return Ok(Flow::Continue);
        }
        let Some((name, step)) = self.steps.get_mut(self.at) else {
            return Ok(Flow::Exit);
        };
        let mut used = Used {
            editor: &mut self.editor,
            window,
            now,
        };
        if step(&mut used) {
            self.at += 1;
            self.since = Instant::now();
        }
        let lines = self.editor.imports();
        assert!(self.since.elapsed() < LATE, "{name}: {lines:?}");
        std::thread::sleep(Duration::from_millis(5));
        Ok(Flow::Continue)
    }
}

/// Clicks until it is gone. The window can move it just before a click.
fn click_away<'a>(text: &'static str) -> Step<'a> {
    step(text, move |window| {
        let is_there = window.shows(text);
        if is_there {
            window.click(text);
        }
        !is_there
    })
}

/// Until the window knows which files are old. The project has only one, which then goes.
fn know_old_files<'a>(models: &'a Path) -> [Step<'a>; 2] {
    let one_waits = move |window: &mut Used| {
        let waits = window.shows(ONE_WAITS);
        if waits {
            fs::remove_file(models.join(OLD)).unwrap();
        }
        waits
    };
    [
        step("the old file waits", one_waits),
        step("it is gone", |window| !window.shows(ONE_WAITS)),
    ]
}

/// `step("what it waits for", |window| is_so)`
fn step<'a>(name: &'a str, step: impl FnMut(&mut Used) -> bool + 'a) -> Step<'a> {
    (name, Box::new(step))
}

fn open(project: &Project, convert: Arc<Convert>, steps: Vec<Step>) {
    let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
    let commands = isotope_editor::commands(&mut registry).unwrap();
    let workspace = project.workspace.clone();
    let mut editor = Editor::open(&mut registry, commands, Some("game".into()), workspace).unwrap();
    editor.import_with(convert).unwrap();
    editor.watch_places();
    let mut app = Steps {
        editor,
        steps,
        at: 0,
        since: Instant::now(),
    };
    let platform = Scripted {
        frame_time: Duration::from_millis(50),
        frames: u32::MAX,
        events: Vec::new(),
        scale: 1.0,
    };
    let options = WindowOptions {
        title: String::new(),
        width: 1280,
        height: 720,
        icon: None,
    };
    Box::new(platform).run(options, &mut app).unwrap();
}

/// A project with these files in its folder for models.
fn project(test: &str, files: &[&str]) -> (Project, PathBuf) {
    let project = Project::new(&format!("saved-{test}"));
    let models = project.workspace.join("game/models");
    fs::create_dir_all(&models).unwrap();
    for file in files {
        fs::write(models.join(file), "1").unwrap();
    }
    (project, models)
}

fn picture(window: &mut Used, name: &str) {
    if let Ok(folder) = std::env::var("PICTURES") {
        save(
            &editor::picture(window.editor),
            &format!("{folder}/{name}.png"),
        );
    }
}

#[test]
fn what_someone_saves_is_imported_and_older_files_wait_for_a_click() {
    let (project, models) = project("wait", &["a.blend", "b.blend"]);
    let fake = Arc::new(Fake::default());
    let has = |name: &str| models.join(name).exists();
    let is_ready = "models/new.glb: 1216 triangles. Smoke is left out";
    open(
        &project,
        fake.convert(),
        vec![
            step("both wait", |window| {
                let waits = window.shows(TWO_WAIT);
                if waits {
                    fake.is_busy.store(true, Relaxed);
                    fs::write(models.join("new.blend"), "1").unwrap();
                }
                waits
            }),
            step("the new one is imported", |window| {
                let is_busy = window.shows("Importing models/new.blend");
                if is_busy {
                    picture(window, "importing");
                    fake.is_busy.store(false, Relaxed);
                }
                is_busy
            }),
            step("its result", |window| {
                let is_done = window.shows(is_ready);
                if is_done {
                    picture(window, "imported");
                    assert!(!window.shows("Importing models/new.blend"));
                    assert!(window.shows(TWO_WAIT) && has("new.glb"));
                    fs::write(models.join("a.blend"), "saved").unwrap();
                }
                is_done
            }),
            step("a file that waited is saved", |window| {
                let is_done = has("a.glb") && window.shows(ONE_WAITS);
                if is_done {
                    assert_eq!(fake.got(), ["new.blend", "a.blend"]);
                }
                is_done
            }),
            click_away("Import"),
            step("the last one", |window| {
                assert!(!window.shows(ONE_WAITS));
                has("b.glb")
            }),
        ],
    );
    assert_eq!(fake.got(), ["new.blend", "a.blend", "b.blend"]);
}

#[test]
fn a_model_that_goes_or_appears_changes_what_waits() {
    let (project, models) = project("others", &["a.blend", "b.blend"]);
    fs::write(models.join("b.glb"), DRUM).unwrap();
    let fake = Arc::new(Fake::default());
    let files = Folder::open(&project.workspace.join("game")).unwrap();
    open(
        &project,
        fake.convert(),
        vec![
            step("one was exported by hand", |window| {
                let waits = window.shows(ONE_WAITS);
                if waits {
                    fs::remove_file(models.join("b.glb")).unwrap();
                }
                waits
            }),
            step("both wait", |window| {
                let wait = window.shows(TWO_WAIT);
                if wait {
                    // As an agent would.
                    let importer = Importer::with(files.clone(), fake.convert()).unwrap();
                    for name in ["models/a.blend", "models/b.blend"] {
                        importer.run(name, &AtomicBool::new(false));
                    }
                }
                wait
            }),
            step("none waits", |window| {
                let is_done = !window.shows("Import");
                if is_done {
                    let settings = project.workspace.join("game/isotope.toml");
                    let text = fs::read_to_string(&settings).unwrap();
                    let limit = "[models.small_prop]\ntriangles = 1000\n";
                    fs::write(&settings, format!("{text}\n{limit}")).unwrap();
                }
                is_done
            }),
            step("both are too heavy now", |window| window.shows(TWO_WAIT)),
            click_away("Import"),
            step("both are lighter", |window| {
                let lines = window.editor.imports();
                let is_lighter = |line: &String| {
                    line.starts_with("models/b.glb") && line.contains("made lighter from 1216")
                };
                lines.iter().any(is_lighter)
            }),
        ],
    );
    assert_eq!(fake.got().len(), 4);
}

#[test]
fn a_problem_is_said_once_and_stays_until_it_is_solved_or_closed() {
    let (project, models) = project("problem", &[OLD]);
    let fake = Arc::new(Fake::default());
    fake.is_missing.store(true, Relaxed);
    let missing = "models/a.blend and 1 more: Blender is not installed. To fix it: install it";
    let damaged = "models/a.blend: the file is damaged. To fix it: save it again";
    let mut since = None;
    let [first, then] = know_old_files(&models);
    open(
        &project,
        fake.convert(),
        vec![
            first,
            then,
            step("files are saved", |_| {
                fs::write(models.join("a.blend"), "1").unwrap();
                fs::write(models.join("b.blend"), "1").unwrap();
                true
            }),
            step("Blender is missing", |window| window.shows(missing)),
            step("nothing tries again", |window| {
                let since = since.get_or_insert_with(Instant::now);
                let is_over = since.elapsed() > Duration::from_secs(3);
                if is_over {
                    picture(window, "problem");
                    assert_eq!(fake.got().len(), 2);
                    assert!(window.shows(missing) && window.shows(TWO_WAIT));
                    fake.is_missing.store(false, Relaxed);
                }
                is_over
            }),
            click_away("Import"),
            step("both are imported", |window| {
                let is_done = fake.got().len() == 4 && window.editor.imports().len() == 1;
                if is_done {
                    assert!(!window.shows(missing));
                }
                is_done
            }),
            click_away("Hide"),
            step("a damaged file is saved", |_| {
                fs::write(models.join("a.blend"), "bad").unwrap();
                true
            }),
            step("one is damaged", |window| {
                let is_said = window.shows(damaged);
                if is_said {
                    fs::write(models.join("b.blend"), "good").unwrap();
                }
                is_said
            }),
            step("the other one has a result", |window| {
                let lines = window.editor.imports();
                let is_done = lines.iter().any(|line| line.starts_with("models/b.glb"));
                if is_done {
                    assert!(window.shows(damaged));
                    fs::write(models.join("a.blend"), "good again").unwrap();
                }
                is_done
            }),
            step("the damaged one is repaired", |window| {
                let lines = window.editor.imports();
                let is_done = lines.iter().any(|line| line.starts_with("models/a.glb"));
                if is_done {
                    assert_eq!(lines.len(), 1, "{lines:?}");
                }
                is_done
            }),
            click_away("Hide"),
            step("it is damaged again", |_| {
                fs::write(models.join("a.blend"), "bad again").unwrap();
                true
            }),
            step("the problem is back", |window| window.shows(damaged)),
            click_away("Hide"),
            step("only the other line is left", |window| {
                !window.shows(damaged) && window.shows(ONE_WAITS)
            }),
        ],
    );
}

#[test]
fn nothing_goes_on_after_the_project_or_the_window_is_closed() {
    let (mut project, models) = project("closed", &["a.blend"]);
    let other = serde_json::json!({ "folder": "other", "author": "Ada" });
    project.run("create-project", other);
    fs::create_dir_all(project.workspace.join("other/models")).unwrap();
    fs::write(project.workspace.join("other/models/b.blend"), "1").unwrap();
    let fake = Arc::new(Fake::default());
    fake.is_busy.store(true, Relaxed);
    open(
        &project,
        fake.convert(),
        vec![
            step("one waits", |window| window.shows(ONE_WAITS)),
            click_away("Import"),
            step("it is imported", |_| fake.got() == ["a.blend"]),
            step("the menu", |window| {
                window.click("File");
                true
            }),
            step("its entry", |window| {
                let is_there = window.shows("Open project");
                if is_there {
                    window.click("Open project");
                }
                is_there
            }),
            step("the other project", |window| {
                let is_there = window.shows("other");
                if is_there {
                    assert_eq!(fake.cancelled.load(Relaxed), 0);
                    window.click("other");
                    assert_eq!(fake.cancelled.load(Relaxed), 1);
                    assert!(window.editor.imports().is_empty());
                }
                is_there
            }),
            step("its file waits", |window| window.shows(ONE_WAITS)),
            click_away("Import"),
            step("it is imported too", |_| {
                fake.got() == ["a.blend", "b.blend"]
            }),
        ],
    );
    assert_eq!(fake.cancelled.load(Relaxed), 2);
    assert!(!models.join("a.glb").exists());
}

#[test]
fn saving_during_an_import_and_agents_break_nothing() {
    let (project, models) = project("together", &[]);
    let fake = Arc::new(Fake::default());
    let files = Folder::open(&project.workspace.join("game")).unwrap();
    let names = ["models/a.blend", "models/b.blend"];
    let is_over = Arc::new(AtomicBool::new(false));
    let importer = Importer::with(files.clone(), fake.convert()).unwrap();
    let goes_on = is_over.clone();
    let mut agent = Some(std::thread::spawn(move || {
        while !goes_on.load(Relaxed) {
            for name in names {
                importer.run(name, &AtomicBool::new(false));
            }
        }
    }));
    let is_done = |window: &mut Used| {
        let settings = project::read_settings(&files).unwrap();
        let is_new = |name: &&str| why_outdated(&settings, &files, name).is_none();
        let lines = window.editor.imports();
        names.iter().all(is_new) && !lines.iter().any(|line| line.starts_with("Importing"))
    };
    let mut saved = 0;
    open(
        &project,
        fake.convert(),
        vec![
            step("many saves", |_| {
                saved += 1;
                for name in ["a.blend", "b.blend"] {
                    fs::write(models.join(name), "x".repeat(saved)).unwrap();
                }
                std::thread::sleep(Duration::from_millis(50));
                saved == 60
            }),
            step("the agent stops", |_| {
                is_over.store(true, Relaxed);
                agent.take().unwrap().join().unwrap();
                true
            }),
            step("both are imported", |window| {
                let is_done = is_done(window);
                if is_done {
                    fake.is_busy.store(true, Relaxed);
                    fs::write(models.join("a.blend"), "first").unwrap();
                }
                is_done
            }),
            step("it begins", |window| {
                let importing = "Importing models/a.blend";
                let is_busy = window.editor.imports().contains(&importing.into());
                if is_busy {
                    fs::write(models.join("a.blend"), "second").unwrap();
                    fake.is_busy.store(false, Relaxed);
                }
                is_busy
            }),
            step("both are imported again", is_done),
        ],
    );
    assert_eq!(blend_files(&files).unwrap(), names);
    let importer = Importer::with(files.clone(), fake.convert()).unwrap();
    for name in names {
        let again = importer.run(name, &AtomicBool::new(false));
        assert_eq!(again.state, State::UpToDate);
    }
    assert_eq!(fs::read_dir(models).unwrap().count(), 4);
}

/// The example, all in one color.
fn player(color: [u8; 4]) -> Vec<u8> {
    let mut registry = modules::assemble(&[&texture_png::PngModule]).unwrap();
    let mut model = model_gltf::import(PLAYER, &registry.take().unwrap()).unwrap();
    for texture in &mut model.textures {
        texture.rgba.as_chunks_mut().0.fill(color);
    }
    model_gltf::write(&model, None)
}

/// Runs the game as Play does, but in this process and without a screen. `save` writes
/// models/player.blend: first a red one, and then a green one.
fn a_saved_player_appears_in_the_game(
    test: &str,
    convert: Arc<Convert>,
    save: impl Fn(&Path, [u8; 3]),
) {
    let (project, models) = project(test, &[OLD]);
    let settings = project.workspace.join("game/isotope.toml");
    let text = fs::read_to_string(&settings).unwrap();
    fs::write(&settings, format!("cameras = [\"follow\"]\n{text}")).unwrap();
    project.write_map(
        "isotope-map 1\nambient 255 255 255\nspawn at 0 0 0\n\
         box min -20 -20 -1 max 20 20 0 texture a\n",
    );
    let game = packages::open(&project.workspace.join("game"), &[], &[]).unwrap();
    let options = Options {
        maps: Maps {
            project: Some(game),
        },
        renderer: Some("soft".into()),
        is_trial: true,
        ..Options::default()
    };
    let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
    let mut game = game_start::start(&mut registry, options, |_| {}).unwrap();
    let begun = Instant::now();
    let mut is_started = false;
    // Whether the game shows something that is only red, or only green.
    let mut shows = |window: &mut Used, color: usize| {
        if !std::mem::replace(&mut is_started, true) {
            game.start(window.window).unwrap();
        }
        game.frame(window.window, begun.elapsed()).unwrap();
        let picture = game.capture().unwrap().unwrap();
        let other = 1 - color;
        let mut pixels = picture.rgba.as_chunks::<4>().0.iter();
        game.placement().is_some()
            && pixels.any(|p| p[color] > 60 && p[other] < p[color] / 4 && p[2] < p[color] / 4)
    };
    let file = models.join("player.blend");
    let shows = std::cell::RefCell::new(&mut shows);
    let [first, then] = know_old_files(&models);
    open(
        &project,
        convert,
        vec![
            first,
            then,
            step("the game has no model yet", |window| {
                let mut shows = shows.borrow_mut();
                assert!(!shows(window, 0) && !shows(window, 1));
                save(&file, [255, 0, 0]);
                true
            }),
            step("a red player", |window| {
                let is_red = shows.borrow_mut()(window, 0);
                if is_red {
                    save(&file, [0, 255, 0]);
                }
                is_red
            }),
            step("a green player", |window| shows.borrow_mut()(window, 1)),
        ],
    );
}

#[test]
fn a_game_that_runs_shows_what_someone_saves() {
    let fake = Arc::new(Fake::default());
    a_saved_player_appears_in_the_game("play", fake.convert(), |file, [r, g, b]| {
        fs::write(file, player([r, g, b, 255])).unwrap();
    });
    assert_eq!(fake.got(), ["player.blend"; 2]);
}

/// `ISOTOPE_BLENDER` names another program than the one that is found.
#[test]
#[ignore = "needs Blender"]
fn a_game_that_runs_shows_what_someone_saves_in_blender() {
    let program = std::env::var_os("ISOTOPE_BLENDER").map(PathBuf::from);
    let blender = blender::find(program.as_deref(), &AtomicBool::new(false)).unwrap();
    let make = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/import/block.py");
    let program = blender.program.clone();
    let save = |file: &Path, color: [u8; 3]| {
        let output = Command::new(&program)
            .args(["--background", "--factory-startup"])
            .args(["--python-exit-code", "1", "--python"])
            .args([&make, Path::new("--"), file])
            .args(color.map(|part| (part / 255).to_string()))
            .output()
            .unwrap();
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{errors}");
    };
    let convert: Arc<Convert> =
        Arc::new(move |file, project, cancel| blender.convert(file, project, cancel));
    a_saved_player_appears_in_the_game("play-real", convert, save);
}

#[test]
fn a_model_in_the_open_map_is_shown_as_it_was_saved_last() {
    let (project, models) = project("placed", &[]);
    project.write_map(&(project.map() + "\nmodel thing at 2 5 0  scale 2\n"));
    let save_as = |model: &[u8]| fs::write(models.join("thing.blend"), model).unwrap();
    let fake = Arc::new(Fake::default());
    let seen = RefCell::new(Vec::new());
    // Nobody touches the map or the window meanwhile.
    let looks_new = |window: &mut Used| {
        if window.editor.state() != "Ready" {
            return false;
        }
        let now = editor::picture(window.editor);
        let mut seen = seen.borrow_mut();
        let is_new = seen.last().is_none_or(|last| difference(last, &now) > 1000);
        if is_new {
            seen.push(now);
        }
        is_new
    };
    open(
        &project,
        fake.convert(),
        vec![
            step("it has no file", |window| {
                seen.borrow_mut().push(editor::picture(window.editor));
                save_as(DRUM);
                true
            }),
            step("a drum", |window| {
                let is_there = looks_new(window);
                if is_there {
                    picture(window, "drum");
                    save_as(include_bytes!("../../../test-files/models/plant.glb"));
                }
                is_there
            }),
            step("a plant", |window| {
                let is_there = looks_new(window);
                if is_there {
                    picture(window, "plant");
                }
                is_there
            }),
        ],
    );
    assert_eq!(fake.got(), ["thing.blend", "thing.blend"]);
}
