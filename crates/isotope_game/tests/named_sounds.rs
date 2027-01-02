// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What players hear when logic on the server plays a sound by its name, or when the
//! script of their item or a view script plays one.

use assets::{Assets, Folder};
use audio_api::*;
use controls::{Controls, PlayerControls};
use game_client::session::Contact;
use game_client::{Client, Config, Connection};
use glam::Vec3;
use isotope_game::local_server;
use item_scripts::ItemScripts;
use net_api::Network as _;
use platform_api::{Event, MouseButton, Platform, WindowOptions};
use platform_test::Scripted;
use std::cell::RefCell;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use view_scripts::{Times, ViewScripts};
use world::{EntityType, EntityTypes, Item, Sound};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);
const MAP: &[u8] = b"isotope-map 1
spawn at 0 0 0
box min -9 -9 -1 max 9 9 0 texture concrete
entity siren";
const HERE: Vec3 = Vec3::new(3.0, 0.0, 1.0);

/// The number of samples of every sound, and which were played and where.
#[derive(Default)]
struct Recording {
    lengths: Vec<usize>,
    played: Vec<(usize, Option<Place>)>,
    muffled: Vec<f32>,
    priorities: Vec<u8>,
    /// The rates of all music that began, and how often some was stopped.
    music: Vec<u32>,
    stopped: usize,
}

struct Recorder(Arc<Mutex<Recording>>);

impl Audio for Recorder {
    fn create_sound(&mut self, data: &SoundData) -> Result<SoundId, AudioError> {
        let lengths = &mut self.0.lock().unwrap().lengths;
        lengths.push(data.samples.len());
        Ok(SoundId(lengths.len() as u32 - 1))
    }
    fn play(&mut self, play: &Play) -> Result<PlayingId, AudioError> {
        let mut recording = self.0.lock().unwrap();
        let length = recording.lengths[play.sound.0 as usize];
        recording.played.push((length, play.place));
        recording.muffled.push(play.muffled);
        recording.priorities.push(play.priority);
        Ok(PlayingId(0))
    }
    fn destroy_sound(&mut self, _: SoundId) {}
    fn stop(&mut self, _: PlayingId) {
        self.0.lock().unwrap().stopped += 1;
    }
    fn is_playing(&self, _: PlayingId) -> bool {
        false
    }
    fn move_to(&mut self, _: PlayingId, _: Vec3) {}
    fn muffle(&mut self, _: PlayingId, _: f32) {}
    fn change_volume(&mut self, _: PlayingId, _: f32) {}
    fn play_stream(
        &mut self,
        stream: Box<dyn Stream>,
        group: Group,
        repeat: bool,
    ) -> Result<PlayingId, AudioError> {
        assert!(group == Group::Music && repeat);
        self.0.lock().unwrap().music.push(stream.rate());
        Ok(PlayingId(0))
    }
    fn set_listener(&mut self, _: Listener) {}
    fn set_volume(&mut self, _: Group, _: f32) {}
}

/// Sounds every second.
fn siren() -> EntityType {
    EntityType::new("siren", "Sounds every second").logic(|world, _| {
        if world.steps() % 60 == 59 {
            for name in ["button", "no-such-file"] {
                world.play_sound(Sound::new(name, HERE, 10.0).unwrap());
            }
        }
        Ok(())
    })
}

/// What one player hears in a bit more than three seconds.
fn listen(map: &'static [u8]) -> Recording {
    // Until shortly after the third second.
    play(map, Duration::ZERO, 200, 1, &[])
}

/// Gives everyone a whistle.
fn giver() -> EntityType {
    EntityType::new("giver", "").logic(|world, _| {
        let players: Vec<_> = world.players().iter().map(|player| player.id).collect();
        for player in players {
            if world.held(player).is_none() {
                world.hold(player, Item::new("whistle").ok());
            }
        }
        Ok(())
    })
}

/// A whistle that sounds when the player clicks.
fn whistle() -> ItemScripts {
    let mut registry = modules::assemble(&[&script_luau::LuauModule]).unwrap();
    let script = "function step(now) if pressed('blow') then play_sound('break-glass') end end";
    let files = vec![("whistle.luau".into(), script.into())];
    let long = Duration::from_secs(20);
    let times = item_scripts::Times {
        step: long,
        call: long,
        load: long,
    };
    let (scripts, errors) = ItemScripts::new(files, registry.slot(), &["blow".into()], times);
    assert!(errors.is_empty(), "{errors:?}");
    scripts
}

/// Packets take this long in each direction. `events` come before the picture with that
/// number, and there are so many for each tick.
fn play(
    map: &'static [u8],
    delay: Duration,
    ticks: u32,
    pictures: u32,
    events: &[(u32, Event)],
) -> Recording {
    play_with(ViewScripts::default(), map, delay, ticks, pictures, events)
}

fn play_with(
    view_scripts: ViewScripts,
    map: &'static [u8],
    delay: Duration,
    ticks: u32,
    pictures: u32,
    events: &[(u32, Event)],
) -> Recording {
    let mut registry = modules::assemble(&[&mechanisms::MechanismsModule]).unwrap();
    let mut types: EntityTypes = registry.take().unwrap();
    types.register(siren()).unwrap();
    types.register(giver()).unwrap();
    let map = move || (map_text::parse(map).unwrap(), 1);
    let network = net_memory::Network::with_faults(delay, 0);
    let physics = physics_classic::BACKEND;
    let (mut server, address) = local_server(&network, physics, types, "test", map(), 1).unwrap();
    server.set_actions(["blow".to_string()]);
    server.set_item_scripts(whistle());
    let any = ([127, 0, 0, 1], 0).into();
    let transport = network.open(any).unwrap();
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-files");
    let folder = Folder::open(Path::new(folder)).unwrap();
    let mut registry = modules::assemble(&[&sound_wav::WavModule, &music_ogg::OggModule]).unwrap();
    let importers = registry.take().unwrap();
    let assets = Assets::new(vec![Box::new(folder)], importers, None);
    let recording = Arc::new(Mutex::new(Recording::default()));
    let mut last = Duration::ZERO;
    let view_scripts = RefCell::new(view_scripts);
    let mut client = Client::new(Config {
        views: Default::default(),
        title: "Isotope".into(),
        physics,
        load_map: Box::new(move |_| Ok(map())),
        assets,
        open_renderer: Box::new(render_soft::BACKEND.create),
        audio: Box::new(Recorder(recording.clone())),
        music: registry.take().unwrap(),
        settings: Default::default(),
        load_view_scripts: Box::new(move |_| view_scripts.take()),
        load_controls: Box::new(|_| {
            let blow = b"[blow]\nkeys = [\"mouse left\"]";
            PlayerControls::new(Controls::read(blow).unwrap(), None, None)
        }),
        load_menus: Box::new(Default::default),
        load_texts: Box::new(Default::default),
        start_menu: None,
        load_play: Box::new(|_| Default::default()),
        save_report: None,
        console: None,
        list_maps: Box::new(Vec::new),
        cameras: Default::default(),
    })
    .unwrap();
    client
        .join(Connection {
            password: String::new(),
            contact: Contact::new(transport, address),
            companion: Some(Box::new(move |now| {
                // Time stands still while the map loads.
                network.advance(now.saturating_sub(last));
                last = now;
                server.update(now);
                server.next_tick()
            })),
            item_scripts: whistle(),
        })
        .unwrap();
    let platform = Scripted {
        frame_time: TICK / pictures,
        frames: ticks * pictures,
        events: events.to_vec(),
        scale: 1.0,
    };
    let window = WindowOptions {
        title: String::new(),
        width: 32,
        height: 18,
        icon: None,
    };
    Box::new(platform).run(window, &mut client).unwrap();

    drop(client);
    Arc::into_inner(recording).unwrap().into_inner().unwrap()
}

#[test]
fn a_sound_by_name_is_played_from_its_file_once() {
    let recording = listen(MAP);
    // The game's own begin with the click, two for machines and that of buttons.
    let button = recording.lengths[3];
    // The server names it too, and that is read only once.
    let times = recording.lengths.iter().filter(|length| **length == button);
    assert_eq!(times.count(), 2);
    let place = Some(Place {
        position: HERE,
        range: 10.0,
    });
    let count = |length| {
        let played = recording.played.iter();
        played.filter(|played| **played == (length, place)).count()
    };
    // The first second may pass while the map loads.
    assert!((2..=3).contains(&count(button)), "{:?}", recording.played);
    assert_eq!(count(1), count(button), "without a file it is silent");
    assert_eq!(recording.played.len(), 2 * count(button));
    assert!(recording.muffled.iter().all(|muffled| *muffled == 0.0));
    assert!(recording.music.is_empty());
}

#[test]
fn a_view_script_plays_a_sound_for_the_player_alone() {
    const EMPTY: &[u8] = b"isotope-map 1
spawn at 0 0 0
box min -9 -9 -1 max 9 9 0 texture concrete";
    let source = "local done
    function draw()
        if not done then play_sound('button') end
        done = true
    end";
    let mut registry = modules::assemble(&[&script_luau::LuauModule]).unwrap();
    let times = Times {
        step: Duration::from_secs(9),
        call: Duration::from_secs(9),
    };
    let files = vec![("a.luau".into(), source.into())];
    let (scripts, errors) = ViewScripts::new(files, registry.slot(), times);
    assert!(errors.is_empty(), "{errors:?}");
    let recording = play_with(scripts, EMPTY, Duration::ZERO, 60, 4, &[]);
    assert_eq!(recording.played, [(recording.lengths[3], None)]);
    // Too many of them drop each other, and neither steps nor what the server plays.
    assert!(recording.priorities[0] < 50);
}

#[test]
fn a_wall_muffles_what_is_behind_it() {
    let recording = listen(
        b"isotope-map 1
spawn at 0 0 0
box min -9 -9 -1 max 9 9 0 texture concrete
box min 1 -9 0 max 1.2 9 4 texture concrete
entity siren",
    );
    assert!(!recording.muffled.is_empty());
    assert!(recording.muffled.iter().all(|muffled| *muffled == 1.0));
}

#[test]
fn music_begins_once_and_is_turned_off() {
    let recording = listen(
        b"isotope-map 1
spawn at 0 0 0
box min -9 -9 -1 max 9 9 0 texture concrete
entity music name music
entity trigger min \"-1 -1 0\" max \"1 1 2\" delay 2 target music",
    );
    assert_eq!((recording.music, recording.stopped), (vec![32_000], 1));
    // Without the file there is only silence.
    let recording = listen(
        b"isotope-map 1
spawn at 0 0 0
box min -9 -9 -1 max 9 9 0 texture concrete
entity music track nothing",
    );
    assert_eq!((recording.music, recording.stopped), (vec![], 0));
}

#[test]
fn a_short_click_uses_the_item_at_once() {
    const YARD: &[u8] = b"isotope-map 1
spawn at 0 0 0
box min -9 -9 -1 max 9 9 0 texture concrete
entity giver";
    let button = |pressed| Event::MouseButton {
        button: MouseButton::Left,
        pressed,
    };
    // The button is up again before the next picture, and not every picture has a tick.
    for pictures in [1, 4] {
        // The first click only lets the player look around.
        let clicks = [60, 63].map(|tick| [true, false].map(|p| (tick * pictures, button(p))));
        let clicks = clicks.concat();
        // Two ticks later, the server can't know yet, and much later it does.
        for ticks in [65, 120] {
            let recording = play(YARD, Duration::from_millis(50), ticks, pictures, &clicks);
            // The last file that the game read.
            let whistle = *recording.lengths.last().unwrap();
            let heard = recording
                .played
                .iter()
                .filter(|(length, _)| *length == whistle);
            assert_eq!(heard.count(), 1, "{pictures} {ticks}");
            assert_eq!(recording.played.len(), 1);
        }
    }
}
