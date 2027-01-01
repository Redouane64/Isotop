// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Plays one sound of the project at a time, for people who want to hear it. A thread reads
//! the file and has what plays it. It ends once nothing shows what plays.

use crate::maps::load_parts;
use assets::Sound;
use audio_api::{Audio, Audition, Group, Stream};
use commands::Error;
use editor_api::{AssetKind, PlayingSound};
use modules::Registry;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use ui_egui::egui;

/// How often to look whether the sound can be heard.
const CHECK: Duration = Duration::from_millis(100);
/// Samples of a sound that are handed on at once.
const PART: usize = 4096;

/// Finds what plays sounds among the modules.
type Open = Arc<dyn Fn(&mut Registry) -> Result<Box<dyn Audition>, Error> + Send + Sync>;

pub struct Hearing {
    open: Open,
    work: Option<Work>,
    playing: Option<Playing>,
    problem: Option<String>,
    /// How often something was played or stopped. Older news no longer matters.
    number: u32,
    /// What to play, or to stop, since the last frame.
    asked: RefCell<Option<Option<Wanted>>>,
    is_in_view: Cell<bool>,
}

#[derive(Clone)]
struct Wanted {
    kind: AssetKind,
    name: String,
}

struct Playing {
    wanted: Wanted,
    /// `None` until the file has been read.
    started: Option<Started>,
}

struct Started {
    at: Instant,
    /// Seconds. Known once the end has been read, which is before it is heard.
    length: Arc<OnceLock<f32>>,
}

struct Work {
    asks: Sender<(u32, Option<Wanted>)>,
    news: Receiver<(u32, Result<Started, String>)>,
    thread: JoinHandle<()>,
}

impl Default for Hearing {
    fn default() -> Self {
        Self::new(Arc::new(find_audition))
    }
}

impl Hearing {
    fn new(open: Open) -> Self {
        Self {
            open,
            work: None,
            playing: None,
            problem: None,
            number: 0,
            asked: RefCell::default(),
            is_in_view: Cell::default(),
        }
    }

    pub fn play(&self, kind: AssetKind, name: &str) {
        self.is_in_view.set(true);
        let name = name.into();
        self.asked.replace(Some(Some(Wanted { kind, name })));
    }

    pub fn stop(&self) {
        self.asked.replace(Some(None));
    }

    pub fn playing(&self) -> Option<PlayingSound<'_>> {
        self.is_in_view.set(true);
        let Playing { wanted, started } = self.playing.as_ref()?;
        let seconds = started.as_ref().map_or(0.0, Started::seconds);
        Some(PlayingSound {
            kind: wanted.kind,
            name: &wanted.name,
            seconds,
        })
    }

    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// Takes over what is ready. Returns whether there was anything.
    pub fn follow(&mut self) -> bool {
        // While it plays, every frame shows another moment.
        let mut is_new = self.playing.is_some();
        while let Some(work) = &self.work {
            let news = match work.news.try_recv() {
                Ok((number, news)) if number == self.number => news,
                Ok(_) => continue,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.work = None;
                    Err("playing it failed; try it again".into())
                }
            };
            is_new = true;
            match (news, &mut self.playing) {
                (Ok(started), Some(playing)) => playing.started = Some(started),
                (Ok(_), None) => {}
                (Err(problem), playing) => {
                    self.problem = Some(problem);
                    *playing = None;
                }
            }
        }
        let started = self.playing.as_ref().and_then(|p| p.started.as_ref());
        if started.is_some_and(Started::has_ended) {
            self.playing = None;
        }
        is_new
    }

    /// Before a frame.
    pub fn upload(&mut self, _context: &egui::Context) {}

    /// After a frame. Goes on with what panels asked for in it, and ends if none did.
    pub fn go_on(&mut self, workspace: &Path, project: &str) -> std::io::Result<()> {
        let asked = self.asked.take();
        if !self.is_in_view.take() {
            // The thread ends without its sender, and stops what plays.
            (self.work, self.playing, self.problem) = (None, None, None);
            return Ok(());
        }
        let Some(wanted) = asked else {
            return Ok(());
        };
        self.number += 1;
        self.problem = None;
        self.playing = wanted.clone().map(|wanted| Playing {
            wanted,
            started: None,
        });
        let work = match &self.work {
            Some(work) => work,
            None if wanted.is_none() => return Ok(()),
            None => {
                let open = Arc::clone(&self.open);
                self.work
                    .insert(Work::start(open, workspace.into(), project.into())?)
            }
        };
        // If the thread has ended, `follow` says so.
        let _ = work.asks.send((self.number, wanted));
        Ok(())
    }

    /// Whether something that is in view is not ready yet, or moves.
    pub fn is_loading(&self) -> bool {
        self.playing.is_some()
    }
}

impl Started {
    fn seconds(&self) -> f32 {
        let passed = self.at.elapsed().as_secs_f32();
        self.length
            .get()
            .map_or(passed, |length| passed.min(*length))
    }

    fn has_ended(&self) -> bool {
        let passed = self.at.elapsed().as_secs_f32();
        self.length.get().is_some_and(|length| passed >= *length)
    }
}

impl Work {
    fn start(open: Open, workspace: PathBuf, project: String) -> std::io::Result<Self> {
        let (asks, wanted) = channel::<(u32, Option<Wanted>)>();
        let (sender, news) = channel();
        let work = move || {
            // The number of the last sound, and what plays it. Dropping that stops it.
            let mut last: Option<(u32, Box<dyn Audition>)> = None;
            loop {
                match wanted.recv_timeout(CHECK) {
                    Ok((number, wanted)) => {
                        last = None;
                        let Some(wanted) = wanted else {
                            continue;
                        };
                        let news = match start(&open, &workspace, &project, &wanted) {
                            Ok((audition, started)) => {
                                last = Some((number, audition));
                                Ok(started)
                            }
                            Err(error) => Err(error.to_string()),
                        };
                        // Fails once nobody listens any more, as `recv_timeout` does.
                        let _ = sender.send((number, news));
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        let problem = last.as_ref().and_then(|(_, audition)| audition.problem());
                        if let Some(problem) = problem
                            && let Some((number, _)) = last.take()
                        {
                            let _ = sender.send((number, Err(problem)));
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        };
        let thread = std::thread::Builder::new().name("hearing".into());
        Ok(Self {
            asks,
            news,
            thread: thread.spawn(work)?,
        })
    }
}

/// When the project or the window closes.
impl Drop for Hearing {
    fn drop(&mut self) {
        if let Some(Work { asks, thread, .. }) = self.work.take() {
            drop(asks);
            // Otherwise the program could end before the sound is stopped.
            let _ = thread.join();
        }
    }
}

/// Reads the file and plays it.
fn start(
    open: &Open,
    workspace: &Path,
    project: &str,
    wanted: &Wanted,
) -> Result<(Box<dyn Audition>, Started), Error> {
    let context = crate::context(workspace.into());
    let (maps, mut registry) = load_parts(&context, Some(project))?;
    let assets = maps.assets(registry.take().unwrap_or_default());
    let stream = if wanted.kind == AssetKind::Music {
        let formats = registry.take().unwrap_or_default();
        game_client::open_music(&assets, &formats, &wanted.name).map_err(Error::failed)?
    } else {
        let file = format!("sounds/{}.wav", wanted.name);
        let handle = assets.load::<Sound>(&file);
        if let Some(problem) = handle.problem() {
            return Err(Error::failed(format!("{file} {problem}")));
        }
        Box::new(Recording {
            sound: handle.get(),
            at: 0,
        })
    };
    let mut audition = open(&mut registry)?;
    let length = Arc::default();
    audition.play(Box::new(Measured {
        stream,
        count: 0,
        length: Arc::clone(&length),
    }));
    let at = Instant::now();
    Ok((audition, Started { at, length }))
}

/// What a module has for single sounds can say why nobody hears them. Otherwise, the audio
/// of the game plays them.
fn find_audition(registry: &mut Registry) -> Result<Box<dyn Audition>, Error> {
    registry.take().or_else(|_| {
        let audio = registry.take().map_err(Error::failed)?;
        Ok(Box::new(Aloud(audio, None)) as Box<dyn Audition>)
    })
}

/// Plays with the audio of the game.
struct Aloud(Box<dyn Audio>, Option<String>);

impl Audition for Aloud {
    fn play(&mut self, stream: Box<dyn Stream>) {
        // Nothing else plays there, because each sound gets a new one.
        let played = self.0.play_stream(stream, Group::Music, false);
        self.1 = played.err().map(|error| error.to_string());
    }

    fn problem(&self) -> Option<String> {
        self.1.clone()
    }
}

struct Recording {
    sound: Arc<Sound>,
    at: usize,
}

impl Stream for Recording {
    fn rate(&self) -> u32 {
        self.sound.rate
    }

    fn read(&mut self, out: &mut Vec<[i16; 2]>) {
        let left = &self.sound.samples[self.at..];
        let part = &left[..left.len().min(PART)];
        out.extend(part.iter().map(|sample| [*sample; 2]));
        self.at += part.len();
    }

    fn rewind(&mut self) {
        self.at = 0;
    }
}

/// Finds out how long a stream is while something plays it.
struct Measured {
    stream: Box<dyn Stream>,
    count: usize,
    length: Arc<OnceLock<f32>>,
}

impl Stream for Measured {
    fn rate(&self) -> u32 {
        self.stream.rate()
    }

    fn read(&mut self, out: &mut Vec<[i16; 2]>) {
        let before = out.len();
        self.stream.read(out);
        self.count += out.len() - before;
        if out.len() == before {
            let seconds = self.count as f32 / self.rate() as f32;
            self.length.get_or_init(|| seconds);
        }
    }

    fn rewind(&mut self) {
        self.stream.rewind();
        self.count = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    const THEME: &[u8] = include_bytes!("../../../../test-files/music/theme.ogg");
    const MAP: &str = "isotope-map 1\nspawn at 0 0 0\nbox min -4 -4 -1  max 4 4 0\n";

    /// Samples per second of the sounds here.
    const RATE: usize = 8000;

    #[derive(Default)]
    struct Heard {
        /// What each sound had, in this order.
        sounds: Mutex<Vec<Vec<[i16; 2]>>>,
        /// How many play now.
        playing: Mutex<usize>,
        /// Whether nothing can be heard.
        is_broken: AtomicBool,
    }

    /// Takes everything at once.
    struct Fake(Arc<Heard>);

    impl Audition for Fake {
        fn play(&mut self, mut stream: Box<dyn Stream>) {
            let mut samples = Vec::new();
            loop {
                let before = samples.len();
                stream.read(&mut samples);
                if samples.len() == before {
                    break;
                }
            }
            self.0.sounds.lock().unwrap().push(samples);
            *self.0.playing.lock().unwrap() += 1;
        }

        fn problem(&self) -> Option<String> {
            let is_broken = self.0.is_broken.load(Ordering::Relaxed);
            is_broken.then(|| "no speakers".into())
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            *self.0.playing.lock().unwrap() -= 1;
        }
    }

    struct Window {
        workspace: PathBuf,
        heard: Arc<Heard>,
        hearing: Hearing,
    }

    impl Window {
        fn new(test: &str) -> Self {
            let name = format!("isotope-hearing-{test}-{}", std::process::id());
            let workspace = std::env::temp_dir().join(name);
            let game = workspace.join("game");
            for folder in ["maps", "sounds", "music"] {
                fs::create_dir_all(game.join(folder)).unwrap();
            }
            let settings = "format = 1\nname = \"game\"\nversion = \"1.0.0\"\nauthor = \"A\"\n\
                license = \"MIT\"\nengine = \"0.1.0\"\nstart_map = \"maps/start.map\"\n";
            fs::write(game.join("isotope.toml"), settings).unwrap();
            fs::write(game.join("maps/start.map"), MAP).unwrap();
            fs::write(game.join("music/theme.ogg"), THEME).unwrap();
            fs::write(game.join("sounds/short.wav"), wav(RATE / 10)).unwrap();
            fs::write(game.join("sounds/long.wav"), wav(60 * RATE)).unwrap();
            fs::write(game.join("sounds/broken.wav"), "not a sound").unwrap();
            let heard = Arc::<Heard>::default();
            let theirs = Arc::clone(&heard);
            let open = move |_: &mut Registry| Ok(Box::new(Fake(Arc::clone(&theirs))) as _);
            Self {
                workspace,
                heard,
                hearing: Hearing::new(Arc::new(open)),
            }
        }

        /// A frame in which a panel shows what plays.
        fn frame(&mut self) {
            self.hearing.follow();
            self.hearing.playing();
            self.hearing.go_on(&self.workspace, "game").unwrap();
        }

        fn wait_for(&mut self, what: &str, is_there: impl Fn(&Self) -> bool) {
            let start = Instant::now();
            while !is_there(self) {
                assert!(start.elapsed() < Duration::from_secs(20), "no {what}");
                std::thread::sleep(Duration::from_millis(5));
                self.frame();
            }
        }

        fn sounds(&self) -> usize {
            self.heard.sounds.lock().unwrap().len()
        }

        fn playing(&self) -> usize {
            *self.heard.playing.lock().unwrap()
        }

        fn name(&self) -> Option<&str> {
            self.hearing.playing().map(|playing| playing.name)
        }
    }

    impl Drop for Window {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.workspace);
        }
    }

    /// Counts up, with one channel of 16 bits.
    fn wav(samples: usize) -> Vec<u8> {
        let mut file = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        file.extend((RATE as u32).to_le_bytes());
        file.extend((RATE as u32 * 2).to_le_bytes());
        file.extend(b"\x02\0\x10\0data");
        file.extend((samples as u32 * 2).to_le_bytes());
        file.extend((0..samples).flat_map(|i| (i as i16).to_le_bytes()));
        file
    }

    #[test]
    fn a_sound_plays_once_and_ends() {
        let mut window = Window::new("once");
        window.frame();
        assert_eq!(window.name(), None);
        window.hearing.play(AssetKind::Sound, "short");
        window.frame();
        assert_eq!(window.name(), Some("short"));
        assert!(window.hearing.is_loading());
        window.wait_for("end", |window| window.name().is_none());
        assert_eq!(window.hearing.problem(), None);
        let expected: Vec<_> = (0..RATE as i16 / 10).map(|i| [i; 2]).collect();
        assert_eq!(*window.heard.sounds.lock().unwrap(), [expected]);
        assert!(!window.hearing.is_loading());
    }

    #[test]
    fn the_time_goes_on_and_another_sound_or_a_stop_ends_it() {
        let mut window = Window::new("another");
        window.hearing.play(AssetKind::Sound, "long");
        window.frame();
        let seconds = |window: &Window| window.hearing.playing().map(|p| p.seconds);
        window.wait_for("progress", |window| seconds(window) > Some(0.0));
        let before = seconds(&window);
        std::thread::sleep(Duration::from_millis(5));
        assert!(window.hearing.follow(), "the window must draw again");
        assert!(seconds(&window) > before);

        window.hearing.play(AssetKind::Music, "theme");
        window.frame();
        assert_eq!(window.name(), Some("theme"));
        window.wait_for("music", |window| window.sounds() == 2);
        assert_eq!(window.playing(), 1);
        window.hearing.stop();
        window.frame();
        assert_eq!(window.name(), None);
        window.wait_for("silence", |window| window.playing() == 0);
    }

    #[test]
    fn it_stops_when_nothing_shows_it_or_the_window_closes() {
        let mut window = Window::new("hidden");
        window.hearing.play(AssetKind::Sound, "long");
        window.wait_for("sound", |window| window.playing() == 1);
        window.frame();
        // No panel asks in this frame.
        window.hearing.go_on(&window.workspace, "game").unwrap();
        assert_eq!(window.name(), None);
        window.wait_for("silence", |window| window.playing() == 0);

        window.hearing.play(AssetKind::Sound, "long");
        window.wait_for("sound", |window| window.playing() == 1);
        window.hearing = Hearing::default();
        assert_eq!(window.playing(), 0);
    }

    #[test]
    fn a_problem_is_shown_until_something_else_plays() {
        let mut window = Window::new("problems");
        for (kind, name, expected) in [
            (
                AssetKind::Sound,
                "broken",
                "sounds/broken.wav is not a WAV file",
            ),
            (
                AssetKind::Sound,
                "missing",
                "sounds/missing.wav does not exist",
            ),
            (
                AssetKind::Music,
                "missing",
                "no such file in the folder music",
            ),
        ] {
            window.hearing.play(kind, name);
            window.frame();
            assert_eq!(window.hearing.problem(), None);
            window.wait_for("problem", |window| window.hearing.problem().is_some());
            let problem = window.hearing.problem().unwrap();
            assert!(problem.contains(expected), "{problem}");
            assert_eq!(window.name(), None);
        }
        assert_eq!(window.sounds(), 0);
        window.heard.is_broken.store(true, Ordering::Relaxed);
        // It is over before anyone knows that it can't be heard.
        window.hearing.play(AssetKind::Sound, "short");
        window.frame();
        window.wait_for("problem", |window| window.hearing.problem().is_some());
        assert_eq!(window.hearing.problem(), Some("no speakers"));
        window.hearing.stop();
        window.frame();
        assert_eq!(window.hearing.problem(), None);
    }

    #[test]
    fn the_editor_has_something_that_plays_sounds() {
        let mut registry = modules::assemble(crate::MODULES).unwrap();
        assert!(find_audition(&mut registry).is_ok());
        // The game played from the editor keeps its own.
        #[cfg(target_os = "linux")]
        assert!(registry.take::<Box<dyn Audio>>().is_ok());
    }
}
