// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Saving, loading and changing maps in the whole program, with keys and scripts.

use game_client::session::Session;
use game_start::{Options, Shell};
use modules::Module;
use platform_api::{App, AppResult, Event, Flow, Key, MouseButton, Platform, Window};
use platform_api::{PlatformError, WindowOptions};
use platform_test::Scripted;
use project::ShortName;
use saves::{Folder, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const CONTROLS: &str = "[forward]\nkeys = ['W']\ndoes = 'forward'
[spend]\nkeys = ['mouse left']
[save]\nkeys = ['F5']\nrequest = 'save quick'
[load]\nkeys = ['F9']\nrequest = 'load quick'
[newest]\nkeys = ['F6']\nrequest = 'load'
[delete]\nkeys = ['F7']\nrequest = 'delete quick'
[leave]\nkeys = ['F8']\nrequest = 'leave'
[again]\nkeys = ['F10']\nrequest = 'play'
[quit]\nkeys = ['F12']\nrequest = 'quit'
[lost]\nkeys = ['F1']\nrequest = 'play maps/gone.map'
[join]\nkeys = ['F2']\nrequest = 'join 127.0.0.1'\n";
/// Six coins, one for each click.
const PURSE: &str = "state('coins', 6)
function step(now)
	if pressed('spend') and get('coins') > 0 then
		set('coins', get('coins') - 1)
	end
end
";
/// Gives the player the purse once, and shows how many steps the world has made.
const HOST: &str = "entity_type('host', '')
state('steps', 0, '')
function started(self)
	set_timer(self, 0.01)
end
function timer(self)
	set(self, 'steps', get(self, 'steps') + 1)
	show_text('top', tostring(get(self, 'steps')))
	-- The player is there by now.
	if get(self, 'steps') == 3 then
		send_text('hello')
	end
	if get(self, 'steps') == 5 then
		player_hold(players()[1], 'purse')
	end
	set_timer(self, 0.01)
end
";
const START: &str = "isotope-map 1\nspawn at 0 0 0\nbox min -9 -9 -1 max 19 9 0 texture a
box min 18 -9 0 max 19 9 5 texture a\nentity host";

/// A project in a real folder, and one for the player. Both are gone after the test.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let parent = format!("isotope-saved-{name}-{}", std::process::id());
        let parent = std::env::temp_dir().join(parent);
        fs::create_dir(&parent).unwrap();
        let line = |text| project::Line::new(text).unwrap();
        let new = project::NewProject {
            folder: project::FolderName::new("game").unwrap(),
            name: line("Saved game"),
            author: line("Ada"),
            license: line("MIT"),
        };
        project::create(&parent, &new).unwrap();
        let temp = Self(parent);
        temp.settings("[play]\ncontrols = 'usual'");
        temp.write("controls/usual.toml", CONTROLS);
        temp.write("item-scripts/purse.luau", PURSE);
        temp.write("scripts/host.luau", HOST);
        temp.write("maps/start.map", START);
        temp
    }

    fn write(&self, file: &str, text: &str) {
        let file = self.0.join("game").join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn settings(&self, more: &str) {
        let file = self.0.join("game/isotope.toml");
        let text = fs::read_to_string(&file).unwrap();
        fs::write(file, format!("{text}\n{more}\n")).unwrap();
    }

    fn user(&self) -> PathBuf {
        self.0.join("user")
    }

    fn folder(&self) -> Folder {
        let project = project::open(&self.0.join("game"), &[]).unwrap();
        Folder::for_project(&self.user(), &project.settings.name)
    }

    /// The file of the saved game.
    fn quick(&self) -> PathBuf {
        let project = project::open(&self.0.join("game"), &[]).unwrap();
        let game = project::game_folder(&self.user(), &project.settings.name);
        game.join("saves/quick.save")
    }

    fn play(&self, events: &[(u32, Event)], each: impl FnMut(u32, &mut Shell)) -> Shell {
        let platform = Scripted {
            frame_time: FRAME,
            frames: LONG,
            events: events.to_vec(),
            scale: 1.0,
        };
        self.play_on(&platform, |options| options, each).unwrap()
    }

    /// `each` runs after every frame.
    fn play_on(
        &self,
        platform: &dyn Module,
        change: impl FnOnce(Options) -> Options,
        each: impl FnMut(u32, &mut Shell),
    ) -> Result<Shell, PlatformError> {
        let modules: [&dyn Module; 9] = [
            &render_soft::SoftModule,
            platform,
            &net_memory::MemoryModule,
            &net_udp::UdpModule,
            &net_noise::NoiseModule,
            &physics_classic::ClassicModule,
            &map_text::TextModule,
            &audio_silent::SilentModule,
            &script_luau::LuauModule,
        ];
        let mut registry = modules::assemble(&modules).unwrap();
        let project = project::open(&self.0.join("game"), &modules::names(&modules)).unwrap();
        let options = change(Options {
            maps: content::Maps {
                project: Some(project),
            },
            user_folder: Some(self.user()),
            saves: Some(self.folder()),
            ..Options::default()
        });
        let shell = Shell::new(&mut registry, options, |_| {}).unwrap();
        let mut program = Program {
            shell,
            each,
            frame: None,
        };
        let platform: Box<dyn Platform> = registry.take().unwrap();
        let window = WindowOptions {
            title: String::new(),
            width: 160,
            height: 90,
            icon: None,
        };
        platform.run(window, &mut program)?;
        Ok(program.shell)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const FRAME: Duration = Duration::from_millis(16);
const LONG: u32 = 300;

struct Program<E> {
    shell: Shell,
    each: E,
    /// The last one that `each` has seen.
    frame: Option<u32>,
}

impl<E: FnMut(u32, &mut Shell)> App for Program<E> {
    fn start(&mut self, window: &mut dyn Window) -> AppResult<()> {
        self.shell.start(window)
    }
    fn event(&mut self, window: &mut dyn Window, event: Event) -> AppResult<Flow> {
        self.shell.event(window, event)
    }
    fn frame(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        let flow = self.shell.frame(window, now)?;
        let frame = (now.as_millis() / FRAME.as_millis()) as u32;
        if !self.shell.is_loading() && self.frame != Some(frame) {
            self.frame = Some(frame);
            (self.each)(frame, &mut self.shell);
        }
        Ok(flow)
    }
    fn is_loading(&self) -> bool {
        self.shell.is_loading()
    }
}

fn key(key: Key, pressed: bool) -> Event {
    Event::Key { key, pressed }
}

fn press(number: u8) -> Event {
    key(Key::Function(number), true)
}

fn click(pressed: bool) -> Event {
    Event::MouseButton {
        button: MouseButton::Left,
        pressed,
    }
}

/// Where the player is, the coins in their purse, and the steps of the world.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    position: [f32; 3],
    /// `None` until the player has it.
    coins: Option<f32>,
    steps: u32,
}

fn seen(shell: &Shell) -> Option<Seen> {
    let session: &Session = shell.client().session()?;
    let texts = session.texts().first();
    Some(Seen {
        position: session.player()?.position.to_array(),
        coins: session.own_item().and_then(|(name, values)| {
            assert_eq!(name, "purse");
            Some(values.first()?.1)
        }),
        steps: texts.map_or(0, |(_, text)| text.as_str().parse().unwrap_or(0)),
    })
}

/// Names of files with their folders, without those that only lock.
fn files(folder: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        match entry.path().is_dir() {
            true => found.extend(files(&entry.path())),
            false => found.push(entry.file_name().into_string().unwrap()),
        }
    }
    found.retain(|name| name != ".lock");
    found
}

fn name(name: &str) -> ShortName {
    ShortName::new(name).unwrap()
}

/// Turns, spends two coins and walks a bit, saves while standing, and then does it all again.
/// Clicks last a few frames, as those of people do: a busy computer can end a call of a script
/// for an item, and a press is only tried again while it is held.
fn spend_and_save() -> Vec<(u32, Event)> {
    let w = |pressed| key(Key::Letter('W'), pressed);
    vec![
        (20, click(true)),
        (25, click(false)),
        (22, Event::MouseMoved { dx: -30.0, dy: 5.0 }),
        (30, click(true)),
        (35, click(false)),
        (40, click(true)),
        (45, click(false)),
        (45, w(true)),
        (65, w(false)),
        (100, press(5)),
        (100, key(Key::Function(5), false)),
        (110, w(true)),
        (112, click(true)),
        (117, click(false)),
        (122, click(true)),
        (127, click(false)),
        (150, w(false)),
    ]
}

#[test]
fn loading_brings_the_player_back_with_their_item() {
    let temp = Temp::new("keys");
    let mut events = spend_and_save();
    events.push((180, press(9)));
    let (mut saved, mut after) = (None, None);
    let mut found = Vec::new();
    let mut shell = temp.play(&events, |frame, shell| {
        match frame {
            100 => saved = seen(shell),
            179 => after = seen(shell),
            181.. => found.extend(seen(shell)),
            _ => {}
        }
        assert_eq!(shell.take_told(), None);
    });
    let (saved, after) = (saved.unwrap(), after.unwrap());
    assert_eq!(saved.coins, Some(4.0));
    assert!(saved.position[0] > 1.0 && saved.position[1] > 0.1);
    assert_eq!(after.coins, Some(2.0));
    assert!(after.position[0] > saved.position[0] + 1.0);
    assert!(after.steps > saved.steps + 60);

    // From the first moment on.
    let first = &found[0];
    assert_eq!(first.position, saved.position);
    let first = found.iter().find(|seen| seen.coins.is_some()).unwrap();
    assert_eq!(first.position, saved.position);
    assert_eq!(first.coins, saved.coins);
    assert!(
        first.steps.abs_diff(saved.steps) <= 6,
        "{first:?} {saved:?}"
    );
    assert_eq!(found.last().unwrap().coins, saved.coins);

    let [quick] = <[_; 1]>::try_from(shell.saves()).unwrap();
    assert_eq!(quick.name, name("quick"));
    let info = quick.info.unwrap();
    assert_eq!(&*info.map, "maps/start.map");
    let played = info.played.as_secs_f64();
    assert!((1.4..1.7).contains(&played), "{played}");
    let picture = info.picture.unwrap();
    assert_eq!((picture.width, picture.height), (160, 90));
    assert!(picture.pixels.iter().any(|value| *value > 50));
}

#[test]
fn time_played_goes_on_after_loading_and_another_program_can_load() {
    let temp = Temp::new("again");
    let first = temp.play(&spend_and_save(), |_, _| {});
    let left = seen(&first).unwrap();
    drop(first);
    // The newest is the only one there is.
    let mut at_first = None;
    let events = [(20, press(6)), (100, press(5))];
    let mut shell = temp.play(&events, |frame, shell| {
        if frame == 70 {
            at_first = seen(shell);
        }
    });
    let back = at_first.unwrap();
    assert_eq!(back.coins, Some(4.0));
    assert!(back.position[0] < left.position[0] - 1.0);
    let info = shell.saves().remove(0).info.unwrap();
    let played = info.played.as_secs_f64();
    // 100 frames, and 75 after loading.
    assert!((2.5..3.0).contains(&played), "{played}");
}

#[test]
fn a_damaged_or_missing_save_leaves_the_game_alone() {
    let temp = Temp::new("damaged");
    let mut told = Vec::new();
    let mut steps = Vec::new();
    let quick = temp.quick();
    let up = |number| key(Key::Function(number), false);
    let mut events = vec![
        (30, press(9)),
        (31, up(9)),
        (40, press(5)),
        (41, up(5)),
        (60, press(9)),
        (61, up(9)),
        (80, press(1)),
        (90, press(7)),
        (100, press(6)),
        (101, up(6)),
        (102, up(7)),
        (110, press(7)),
    ];
    events.push((120, key(Key::Letter('W'), true)));
    let mut folder_was = None;
    temp.play(&events, |frame, shell| {
        if frame == 50 {
            // Only the state is damaged, so that the list still shows it.
            assert_eq!(shell.saves().len(), 1);
            let mut bytes = fs::read(&quick).unwrap();
            let end = bytes.len() - 40;
            bytes[end] ^= 1;
            fs::write(&quick, bytes).unwrap();
            assert!(shell.saves()[0].info.is_ok());
        }
        if frame == 95 {
            folder_was = Some(shell.saves().len());
        }
        told.extend(shell.take_told());
        steps.extend(seen(shell).map(|seen| seen.steps));
    });
    assert_eq!(folder_was, Some(0));
    let missing = "there is no such saved game.";
    assert_eq!(
        told[0],
        format!("The saved game \"quick\" can't be loaded: {missing}")
    );
    assert_eq!(
        told[1],
        "The saved game \"quick\" can't be loaded: the file is damaged: its checksum is wrong."
    );
    assert!(told[2].starts_with("The game can't start: maps/gone.map"));
    assert_eq!(
        told[3],
        format!("The saved game can't be loaded: {missing}")
    );
    assert_eq!(
        told[4],
        format!("The saved game \"quick\" can't be deleted: {missing}")
    );
    assert_eq!(told.len(), 5, "{told:?}");
    assert!(steps.is_sorted() && steps.last() > Some(&200), "{steps:?}");
}

#[test]
fn quitting_right_after_saving_loses_nothing() {
    let temp = Temp::new("quit");
    // Twice in a row: the later one counts. The program ends in the same frame.
    let up = key(Key::Function(5), false);
    let w = key(Key::Letter('W'), true);
    let events = [
        (30, w),
        (60, press(5)),
        (61, up),
        (62, press(5)),
        (62, press(12)),
    ];
    let mut last = 0;
    let shell = temp.play(&events, |frame, _| last = frame);
    assert_eq!(last, 62);
    let end = seen(&shell).unwrap();
    // Without giving the shell a chance to do it when it is dropped.
    let save = temp.folder().read(&name("quick")).unwrap();
    let played = save.info.played.as_secs_f64();
    assert!((0.9..1.1).contains(&played), "{played}");
    assert_eq!(files(&temp.user()), ["quick.save"]);
    drop(shell);

    let mut back = None;
    temp.play(&[(10, press(9))], |frame, shell| {
        if frame == 20 {
            back = seen(shell);
        }
    });
    let (back, end) = (back.unwrap().position[0], end.position[0]);
    // The server is a little behind the player.
    assert!(back > 1.0 && (back - end).abs() < 0.8, "{back} {end}");
}

/// The first map saves by itself and goes on in the second, at a place there.
fn two_maps(temp: &Temp) {
    let exit = "entity_type('exit', '')
state('steps', 0, '')
function started(self)
	set_timer(self, 0.1)
end
function timer(self)
	set(self, 'steps', get(self, 'steps') + 1)
	if get(self, 'steps') == 5 then
		keep('coins', 3)
		send_text('goodbye')
		change_map('maps/cellar.map', 'stairs')
		save_game('auto')
	end
	set_timer(self, 0.1)
end
";
    let arrival = "entity_type('arrival', '')
property('place', vector.zero, '')
function started(self)
	show_text('bottom', `coins: {kept('coins')}`)
end
";
    temp.write("scripts/exit.luau", exit);
    temp.write("scripts/arrival.luau", arrival);
    temp.write("maps/start.map", &format!("{START}\nentity exit"));
    temp.write(
        "maps/cellar.map",
        "isotope-map 1\nspawn at 0 0 0\nbox min -9 -9 -1 max 9 9 0 texture a
entity arrival name stairs place \"3 -2 0\"",
    );
}

#[test]
fn a_script_saves_and_goes_on_in_another_map_with_what_it_keeps() {
    let temp = Temp::new("maps");
    two_maps(&temp);
    let events = [(100, press(5))];
    let mut shell = temp.play(&events, |_, shell| assert_eq!(shell.take_told(), None));
    let session = shell.client().session().unwrap();
    assert_eq!(session.map_name(), Some("maps/cellar.map"));
    assert_eq!(
        session.player().unwrap().position.to_array(),
        [3.0, -2.0, 0.0]
    );
    assert_eq!(session.texts()[0].1.as_str(), "coins: 3");
    // The last one was still on its way when the map changed.
    let heard = session.heard();
    let heard: Vec<_> = heard.iter().map(|heard| heard.text.as_str()).collect();
    assert_eq!(heard, ["hello", "goodbye"]);
    // Nothing is spent yet.
    assert_eq!(seen(&shell).unwrap().coins, Some(6.0));

    let [quick, auto] = <[_; 2]>::try_from(shell.saves()).unwrap();
    assert_eq!((quick.name, auto.name), (name("quick"), name("auto")));
    let (quick, auto) = (quick.info.unwrap(), auto.info.unwrap());
    // In the step in which the script asked, before the map changed.
    assert_eq!(&*auto.map, "maps/start.map");
    assert_eq!(&*quick.map, "maps/cellar.map");
    assert!(quick.played > auto.played);
    for info in [&quick, &auto] {
        assert_eq!(info.values, [(name("coins"), Value::Number(3.0))].into());
    }
    drop(shell);

    // The map starts again with the program, and loading leads back to the cellar.
    let shell = temp.play(&[(10, press(9))], |_, _| {});
    let session = shell.client().session().unwrap();
    assert_eq!(session.map_name(), Some("maps/cellar.map"));
    assert_eq!(session.texts()[0].1.as_str(), "coins: 3");
    assert!(session.heard().is_empty());
}

/// Someone who plays alone has a new server with every map and every saved game.
#[test]
fn item_scripts_go_on_in_another_map_and_after_loading() {
    let temp = Temp::new("items");
    let wand = "state('charges', 9)
function step()
	if pressed('cast') then
		set('charges', get('charges') - 1)
		tell('cast', get('charges'))
	end
end
";
    let host = "entity_type('wands', '')
function tick(self)
	for _, player in players() do
		if player_holds(player) == nil then player_hold(player, 'wand') end
	end
end
function told(self, message, player, charges)
	show_text('bottom', `{message} {charges}`)
	if charges == 7 then change_map('maps/cellar.map') end
end
";
    let map = "isotope-map 1\nspawn at 0 0 0\nbox min -9 -9 -1 max 9 9 0 texture a\nentity wands";
    temp.write("item-scripts/wand.luau", wand);
    temp.write("scripts/wands.luau", host);
    temp.write("maps/start.map", map);
    temp.write("maps/cellar.map", map);
    // The same action has another number there.
    let controls = |own: &str| format!("{CONTROLS}{own}");
    let (cast, bark) = ("[cast]\nkeys = ['X']\n", "[bark]\nkeys = ['B']\n");
    temp.write("controls/usual.toml", &controls(&format!("{cast}{bark}")));
    temp.write("controls/cellar.toml", &controls(&format!("{bark}{cast}")));
    temp.settings("[maps.'maps/cellar.map']\ncontrols = 'cellar'");

    let x = |pressed| key(Key::Letter('X'), pressed);
    let mut events = Vec::new();
    // Twice in the first map, once in the next, and again before and after loading.
    for frame in [20, 40, 120, 160, 240] {
        events.extend([(frame, x(true)), (frame + 5, x(false))]);
    }
    events.extend([(140, press(5)), (200, press(9))]);
    let mut texts = Vec::new();
    temp.play(&events, |_, shell| {
        assert_eq!(shell.take_told(), None);
        let session = shell.client().session().unwrap();
        if let Some((_, text)) = session.texts().first() {
            let text = (
                session.map_name().unwrap().to_string(),
                text.as_str().to_string(),
            );
            if texts.last() != Some(&text) {
                texts.push(text);
            }
        }
    });
    let expected = [
        ("start", 8),
        // With 7, the map changed before anyone saw it.
        ("cellar", 6),
        ("cellar", 5),
        ("cellar", 6),
        ("cellar", 5),
    ];
    let expected =
        expected.map(|(map, charges)| (format!("maps/{map}.map"), format!("cast {charges}")));
    assert_eq!(texts, expected);
}

#[test]
fn a_game_with_a_start_menu_comes_back_to_it() {
    let temp = Temp::new("menu");
    let file = temp.0.join("game/isotope.toml");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(file, format!("start_menu = 'main'\n{text}")).unwrap();
    let menu = "[[panels]]\nparts = [{ kind = 'button', text = 'Play', does = 'play' }]";
    temp.write("menus/main.toml", menu);
    let scripted = |frames, events: &[_]| Scripted {
        frame_time: FRAME,
        frames,
        events: events.to_vec(),
        scale: 1.0,
    };
    let leave = [(60, press(8))];
    let shell = temp.play_on(
        &scripted(100, &leave),
        |options| options,
        |_, shell| {
            assert!(shell.client().session().is_none());
        },
    );
    shell.unwrap();

    let start = |options| Options {
        map: Some("maps/start.map".into()),
        ..options
    };
    let mut playing = Vec::new();
    let shell = temp.play_on(&scripted(100, &leave), start, |_, shell| {
        playing.push(shell.client().session().is_some());
    });
    shell.unwrap();
    let frames = playing.iter().filter(|is_playing| **is_playing).count();
    assert_eq!((frames, playing.len()), (60, 100));

    // A server that does not answer ends only its game.
    let nobody = |options| Options {
        connect: Some("127.0.0.1:9".into()),
        ..options
    };
    let mut told = None;
    let shell = temp.play_on(&scripted(900, &[]), nobody, |_, shell| {
        told = shell.take_told().or(told.take());
    });
    assert!(shell.unwrap().client().session().is_none());
    assert!(told.unwrap().starts_with("The game has ended: "));
}

#[test]
fn whoever_joined_a_server_can_neither_save_nor_load() {
    let temp = Temp::new("joined");
    let scripted = Scripted {
        frame_time: FRAME,
        frames: 200,
        // Between two games, the keys are those for all maps.
        events: vec![(20, press(2)), (30, press(5)), (40, press(9))],
        scale: 1.0,
    };
    let mut told = Vec::new();
    let shell = temp.play_on(
        &scripted,
        |options| options,
        |_, shell| {
            told.extend(shell.take_told());
        },
    );
    let mut shell = shell.unwrap();
    let why = "this only works for someone who plays alone.";
    let save = format!("The game can't be saved: {why}");
    let load = format!("The saved game \"quick\" can't be loaded: {why}");
    assert_eq!(told, [save, load]);
    assert_eq!(shell.saves(), []);
}

/// As the editor does it for `play-map`.
#[test]
fn saves_can_go_to_another_folder_than_the_players() {
    let temp = Temp::new("trial");
    let own = temp.0.join("game/.isotope/saves");
    let scripted = Scripted {
        frame_time: FRAME,
        frames: 60,
        events: vec![(20, press(5)), (40, press(9))],
        scale: 1.0,
    };
    let trial = |options: Options| Options {
        is_trial: true,
        saves: Some(Folder::new(
            own.clone(),
            &project::Line::new("Saved game").unwrap(),
        )),
        ..options
    };
    let shell = temp.play_on(&scripted, trial, |_, shell| {
        assert_eq!(shell.take_told(), None)
    });
    drop(shell.unwrap());
    assert_eq!(files(&own), ["quick.save"]);
    assert_eq!(files(&temp.user()), <[&str; 0]>::default());
}

/// Its clock goes on while the map is loading, as in a real window.
struct Impatient;

impl Module for Impatient {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "impatient",
            version: "1",
            provides: &[modules::Provides::Only("platform")],
            needs: &[],
        }
    }
    fn register(&self, registry: &mut modules::Registry) -> Result<(), modules::RegisterError> {
        registry.provide::<Box<dyn Platform>>(Box::new(Self))
    }
}

struct NoWindow;

impl Window for NoWindow {
    fn target(&self) -> render_api::Target {
        render_api::Target::Offscreen {
            width: 160,
            height: 90,
        }
    }
    fn scale(&self) -> f32 {
        1.0
    }
    fn set_title(&mut self, _: &str) {}
    fn capture_mouse(&mut self, _: bool) {}
}

impl Platform for Impatient {
    fn run(self: Box<Self>, _: WindowOptions, app: &mut dyn App) -> Result<(), PlatformError> {
        let fail = PlatformError::App;
        app.start(&mut NoWindow).map_err(fail)?;
        let mut frame = 0;
        let mut loaded = 0;
        // Longer than a connection lasts without an answer.
        while loaded < 30 {
            if app.is_loading() {
                frame += 700;
                std::thread::sleep(Duration::from_millis(1));
            } else {
                frame += 1;
                loaded += 1;
            }
            app.frame(&mut NoWindow, FRAME * frame).map_err(fail)?;
        }
        Ok(())
    }
}

#[test]
fn the_world_waits_until_the_map_is_loaded() {
    let temp = Temp::new("waits");
    let mut at_first = None;
    let shell = temp.play_on(
        &Impatient,
        |options| options,
        |_, shell| {
            if shell.client().placement().is_some() && at_first.is_none() {
                at_first = seen(shell);
            }
        },
    );
    // It would run ten steps in each frame that comes too late.
    let steps = at_first.unwrap().steps;
    assert!(steps < 5, "{steps}");
    assert!(seen(&shell.unwrap()).unwrap().steps > steps + 10);
}

#[test]
fn saving_and_loading_while_a_game_loads_keeps_its_state() {
    let temp = Temp::new("while-loading");
    let mut events = spend_and_save();
    // Key events in one frame, and in the ones after it.
    for (frame, number) in [(180, 9), (181, 5), (182, 9), (183, 5), (183, 10), (184, 9)] {
        events.push((frame, press(number)));
        events.push((frame, key(Key::Function(number), false)));
    }
    let mut saved = None;
    let shell = temp.play(&events, |frame, shell| {
        if frame == 100 {
            saved = seen(shell);
        }
        assert_eq!(shell.take_told(), None);
    });
    let (saved, last) = (saved.unwrap(), seen(&shell).unwrap());
    assert_eq!((last.position, last.coins), (saved.position, saved.coins));
}

#[test]
fn a_button_that_saves_and_leaves_stays_if_saving_fails() {
    for works in [true, false] {
        let temp = Temp::new(if works { "leaves" } else { "stays" });
        let settings = temp.0.join("game/isotope.toml");
        let text = fs::read_to_string(&settings).unwrap();
        let text = format!("start_menu = 'main'\n{text}\npause_menu = 'pause'\n");
        fs::write(settings, text).unwrap();
        let button = |does: &str| {
            format!("[[panels]]\nparts = [{{ kind = 'button', text = 'Go', does = {does} }}]")
        };
        temp.write("menus/main.toml", &button("['close', 'play']"));
        let leave = button("['save quick', 'open main', 'leave']");
        temp.write("menus/pause.toml", &leave);
        if !works {
            let saves = temp.quick().parent().unwrap().to_path_buf();
            fs::create_dir_all(saves.parent().unwrap()).unwrap();
            fs::write(saves, "in the way").unwrap();
        }
        let mut events = Vec::new();
        for (frame, pressed) in [(10, Key::Enter), (80, Key::Escape), (90, Key::Enter)] {
            events.push((frame, key(pressed, true)));
            events.push((frame + 1, key(pressed, false)));
        }
        let mut told = Vec::new();
        let mut was_playing = false;
        let shell = temp.play(&events, |frame, shell| {
            if frame == 78 {
                was_playing = seen(shell).is_some();
            }
            told.extend(shell.take_told());
        });
        assert!(was_playing);
        assert_eq!(seen(&shell).is_none(), works, "{told:?}");
        assert_eq!(told.is_empty(), works, "{told:?}");
    }
}
