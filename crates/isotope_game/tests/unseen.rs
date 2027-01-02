// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What happens while nobody sees the window, and when the whole program stands still for a
//! while. No test really waits.

use assets::Embedded;
use audio_api::*;
use content::Maps;
use game_client::Client;
use game_client::session::Session;
use game_server::Server;
use game_start::{Hosted, Options, Shell, host};
use glam::Vec3;
use modules::{Info, Module, Provides, RegisterError, Registry};
use net_api::LocalNetwork;
use physics_api::Command;
use platform_api::*;
use platform_test::{Interrupted, Scripted};
use std::cell::RefCell;
use std::net::SocketAddr;
use std::ops::Range;
use std::time::Duration;

const FRAME: Duration = Duration::from_millis(16);
const MINUTE: Duration = Duration::from_secs(60);

/// A long room with music, and a wall at its end.
const FILES: &[(&str, &[u8])] = &[
    (
        "isotope.toml",
        b"format = 1\nname = 'Room'\nversion = '1.0.0'\nauthor = 'a'\nlicense = 'a'\n\
        start_map = 'maps/a.map'\n",
    ),
    (
        "maps/a.map",
        b"isotope-map 1\nambient 255 255 255\nspawn at 0 0 0\nspawn at 0 3 0\n\
        entity music  name m  track theme  on true\n\
        box min -9 -9 -1 max 69 9 0 texture a\n\
        box min 60 -9 0 max 69 9 9 texture a\n",
    ),
    (
        "music/theme.ogg",
        include_bytes!("../../music_ogg/tests/beep.ogg"),
    ),
];

fn maps(modules: &[&dyn Module]) -> Maps {
    let source = Box::new(Embedded(FILES));
    let project = project::open_from(source, vec![], &modules::names(modules)).unwrap();
    Maps {
        project: Some(project),
    }
}

thread_local! {
    /// Whether the music is held now.
    static IS_HELD: RefCell<Option<bool>> = const { RefCell::new(None) };
}

/// Knows whether the music plays.
struct Ears;

impl Module for Ears {
    fn info(&self) -> Info {
        Info {
            name: "ears",
            version: "1.0.0",
            provides: &[Provides::Only("audio")],
            needs: &[],
        }
    }
    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.provide::<Box<dyn Audio>>(Box::new(Ears))
    }
}

impl Audio for Ears {
    fn create_sound(&mut self, _: &SoundData) -> Result<SoundId, AudioError> {
        Ok(SoundId(1))
    }
    fn destroy_sound(&mut self, _: SoundId) {}
    fn play(&mut self, _: &Play) -> Result<PlayingId, AudioError> {
        Ok(PlayingId(1))
    }
    fn play_stream(
        &mut self,
        _: Box<dyn Stream>,
        _: Group,
        _: bool,
    ) -> Result<PlayingId, AudioError> {
        IS_HELD.set(Some(false));
        Ok(PlayingId(2))
    }
    fn hold(&mut self, id: PlayingId, is_held: bool) {
        if id == PlayingId(2) {
            IS_HELD.set(Some(is_held));
        }
    }
    fn stop(&mut self, _: PlayingId) {}
    fn is_playing(&self, _: PlayingId) -> bool {
        false
    }
    fn move_to(&mut self, _: PlayingId, _: Vec3) {}
    fn muffle(&mut self, _: PlayingId, _: f32) {}
    fn change_volume(&mut self, _: PlayingId, _: f32) {}
    fn set_listener(&mut self, _: Listener) {}
    fn set_volume(&mut self, _: Group, _: f32) {}
}

#[derive(Clone, Copy, Debug)]
struct Seen {
    was_seen: bool,
    position: Vec3,
    music_is_held: Option<bool>,
}

/// Looks at the game after everything that the platform asks for. `beside` runs before
/// that, with the time.
struct Watched<F> {
    shell: Shell,
    beside: F,
    seen: Vec<Seen>,
}

impl<F: FnMut(Duration)> Watched<F> {
    fn look(&mut self, was_seen: bool) {
        let session = self.shell.client().session();
        let player = session.and_then(Session::player);
        self.seen.push(Seen {
            was_seen,
            position: player.map_or(Vec3::NAN, |player| player.position),
            music_is_held: IS_HELD.with_borrow(|held| *held),
        });
    }
}

impl<F: FnMut(Duration)> App for Watched<F> {
    fn start(&mut self, window: &mut dyn Window) -> AppResult<()> {
        self.shell.start(window)
    }
    fn event(&mut self, window: &mut dyn Window, event: Event) -> AppResult<Flow> {
        self.shell.event(window, event)
    }
    fn frame(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        (self.beside)(now);
        let flow = self.shell.frame(window, now)?;
        if !self.shell.is_loading() {
            self.look(true);
        }
        Ok(flow)
    }
    fn unseen(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        (self.beside)(now);
        let flow = self.shell.unseen(window, now)?;
        self.look(false);
        Ok(flow)
    }
    fn is_loading(&self) -> bool {
        self.shell.is_loading()
    }
}

const MODULES: &[&dyn Module] = &[
    &render_soft::SoftModule,
    &Ears,
    &physics_classic::ClassicModule,
    &map_text::TextModule,
    &music_ogg::OggModule,
    &mechanisms::MechanismsModule,
];

/// Someone who walks ahead all the time, from frame 100 on.
fn walking(frame_time: Duration, frames: u32) -> Interrupted {
    let walk = Event::Key {
        key: Key::Letter('W'),
        pressed: true,
    };
    Interrupted {
        script: Scripted {
            frame_time,
            frames,
            events: vec![(100, walk)],
            scale: 1.0,
        },
        unseen: Vec::new(),
        freezes: Vec::new(),
    }
}

fn run(platform: Interrupted, shell: Shell, beside: impl FnMut(Duration)) -> (Vec<Seen>, Shell) {
    let window = WindowOptions {
        title: String::new(),
        width: 32,
        height: 18,
        icon: None,
    };
    let mut watched = Watched {
        shell,
        beside,
        seen: Vec::new(),
    };
    Box::new(platform).run(window, &mut watched).unwrap();
    (watched.seen, watched.shell)
}

/// Plays alone.
fn alone(platform: Interrupted) -> Vec<Seen> {
    IS_HELD.set(None);
    let memory: &dyn Module = &net_memory::MemoryModule;
    let modules: Vec<&dyn Module> = MODULES.iter().copied().chain([memory]).collect();
    let mut registry = modules::assemble(&modules).unwrap();
    let options = Options {
        maps: maps(&modules),
        ..Options::default()
    };
    let shell = Shell::new(&mut registry, options, |_| {}).unwrap();
    run(platform, shell, |_| {}).0
}

/// How far the player went from one look to the next, at most.
fn longest_way(seen: &[Seen]) -> f32 {
    let ways = seen.windows(2);
    ways.map(|two| two[0].position.distance(two[1].position))
        .fold(0.0, f32::max)
}

#[test]
fn alone_the_game_goes_on_where_it_was_after_nobody_saw_it() {
    let unseen: Range<u32> = 200..200 + MINUTE.div_duration_f64(FRAME) as u32;
    let (from, to) = (unseen.start, unseen.end);
    let with_break = alone(Interrupted {
        unseen: vec![unseen],
        ..walking(FRAME, to + 100)
    });
    let without = alone(walking(FRAME, 300));

    let away: Vec<_> = with_break.iter().filter(|seen| !seen.was_seen).collect();
    assert_eq!(away.len(), (to - from) as usize);
    let left = with_break[from as usize - 1].position;
    assert!(left.x > 1.0, "nobody walked: {left}");
    for seen in away {
        assert_eq!(seen.position, left);
        assert_eq!(seen.music_is_held, Some(true));
    }
    let back = &with_break[to as usize - 1..];
    assert_eq!(back[1].music_is_held, Some(false));
    // No burst of steps, and in the end, the player is where they would be anyway.
    assert!(longest_way(back) <= longest_way(&without[190..]) + 0.001);
    let (last, wanted) = (back.last().unwrap(), without.last().unwrap());
    assert!(last.position.distance(wanted.position) < 0.2, "{last:?}");
}

/// As when the computer sleeps. With frames this short, some send nothing to the server, so
/// after some of these breaks, it finds no packet that would keep the player in the game.
#[test]
fn alone_the_game_survives_a_freeze_of_a_minute() {
    let frame = Duration::from_millis(5);
    let freezes = (0..12).map(|i| (400 + i * 21, MINUTE)).collect();
    let frozen = alone(Interrupted {
        freezes,
        ..walking(frame, 1000)
    });
    let without = alone(walking(frame, 1000));
    assert!(longest_way(&frozen) <= longest_way(&without) + 0.001);
    let (last, wanted) = (frozen.last().unwrap(), without.last().unwrap());
    // Of each break, at most a frame counts.
    let most = 12.0 * 0.016 * longest_way(&without) / frame.as_secs_f32();
    let gained = last.position.x - wanted.position.x;
    assert!((-0.2..most).contains(&gained), "{gained}, {most}");
}

/// A server on a network in memory, and someone who plays on it with a window.
struct Hosting {
    network: LocalNetwork,
    server: Server,
    address: SocketAddr,
    _assets: assets::Assets,
}

fn hosting(players: usize) -> Hosting {
    let memory: &dyn Module = &net_memory::MemoryModule;
    let modules: Vec<&dyn Module> = MODULES.iter().copied().chain([memory]).collect();
    let mut registry = modules::assemble(&modules).unwrap();
    let network: LocalNetwork = registry.take().unwrap();
    let game = Hosted {
        map: None,
        place: None,
        max_players: players,
    };
    let hosted = host(&mut registry, network.0.as_ref(), &maps(&modules), game);
    let game_start::Hosting {
        server,
        address,
        assets,
        ..
    } = hosted.unwrap();
    Hosting {
        network,
        server,
        address,
        _assets: assets,
    }
}

impl Hosting {
    fn join(&self) -> Session {
        let physics = physics_classic::BACKEND;
        let load = game_start::load_map(
            map_text::FORMAT,
            physics,
            std::rc::Rc::new(maps(&[&net_memory::MemoryModule])),
            assets::Assets::new(Vec::new(), Default::default(), None),
        );
        let transport = self.network.0.open(([127, 0, 0, 1], 0).into()).unwrap();
        Session::new(transport, self.address, physics, load).unwrap()
    }
}

#[test]
fn a_server_removes_who_is_silent_but_nobody_for_its_own_break() {
    let mut game = hosting(4);
    let (mut active, mut silent) = (game.join(), game.join());
    let mut now = Duration::ZERO;
    let still = Command::default();
    for _ in 0..60 {
        now += FRAME;
        game.server.update(now);
        active.update(now, still).unwrap();
        silent.update(now, still).unwrap();
    }
    assert_eq!(game.server.player_count(), 2);

    // The server stands still for a minute. Nobody had a chance to be heard.
    game.server.update(now);
    now += MINUTE;
    game.server.update(now);
    assert_eq!(game.server.player_count(), 2);

    // From now on, one of them says nothing.
    let mut gone_after = None;
    let back = now;
    while now < back + Duration::from_secs(20) {
        now += FRAME;
        game.server.update(now);
        active.update(now, still).unwrap();
        if game.server.player_count() == 1 {
            gone_after.get_or_insert(now - back);
        }
    }
    assert_eq!(game.server.player_count(), 1);
    let gone_after = gone_after.unwrap().as_secs_f32();
    assert!((8.5..10.5).contains(&gone_after), "{gone_after}");
}

/// The other player walks meanwhile, and the server lets nobody pause.
#[test]
fn on_a_server_the_player_stays_while_nobody_sees_their_window() {
    IS_HELD.set(None);
    let Hosting {
        network,
        mut server,
        address,
        _assets,
    } = hosting(2);
    let mut modules: Vec<&dyn Module> = MODULES.to_vec();
    let online = Shared(RefCell::new(Some(network)));
    modules.push(&online);
    let mut registry = modules::assemble(&modules).unwrap();
    let options = Options {
        maps: maps(&modules),
        local_server: Some(address),
        ..Options::default()
    };
    let shell = Shell::new(&mut registry, options, |_| {}).unwrap();
    let frames = MINUTE.div_duration_f64(FRAME) as u32;
    let unseen = 200..200 + frames;
    let platform = Interrupted {
        unseen: vec![unseen],
        ..walking(FRAME, frames + 300)
    };
    let mut present = Vec::new();
    let (seen, shell) = run(platform, shell, |now| {
        server.update(now);
        present.push(server.player_count());
    });
    assert!(present[200..].iter().all(|&players| players == 1));
    let away: Vec<_> = seen.iter().copied().filter(|seen| !seen.was_seen).collect();
    assert_eq!(away.len(), frames as usize);
    // The key is still held, so the player walks on, and what they hear goes on too.
    let way = away[0]
        .position
        .distance(away[frames as usize / 10].position);
    assert!(way > 5.0, "{way}");
    assert!(away.iter().all(|seen| seen.music_is_held == Some(false)));
    let after: &Client = shell.client();
    assert!(after.session().unwrap().player().is_some());
    // When they look again, nothing jumps.
    assert!(longest_way(&seen[150..]) < 0.3);
}

/// Another program in the same network in memory.
struct Shared(RefCell<Option<LocalNetwork>>);

impl Module for Shared {
    fn info(&self) -> Info {
        Info {
            name: "shared",
            version: "1.0.0",
            provides: &[Provides::Only("network")],
            needs: &[],
        }
    }
    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let LocalNetwork(network) = self.0.take().unwrap();
        registry.provide(net_api::OnlineNetwork(network))
    }
}
