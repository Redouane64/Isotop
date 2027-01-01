// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The server of a test with several players or a bad connection. Only this computer can
//! reach it. It has a thread of its own, because a window that nobody sees may stop
//! drawing, and the other players must go on.

use crate::trial::{Trial, in_words};
use content::Maps;
use game_start::{Hosted, Hosting, Place, follow_scripts, host};
use net_api::OnlineNetwork;
use net_api::slow::{Faults, Slow};
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How often packets move on. Waiting for the next tick would add to the delay.
const OFTEN: Duration = Duration::from_millis(2);

pub struct Plan {
    pub maps: Maps,
    pub map: Option<String>,
    /// Where the first player starts, if there is room.
    pub place: Option<Place>,
    pub players: usize,
    /// Of the connection, for everyone.
    pub faults: Faults,
}

pub struct Together {
    pub address: SocketAddr,
    goes_on: Arc<AtomicBool>,
    server: Option<JoinHandle<Result<(), String>>>,
}

impl Together {
    /// `start_others` gets the address once the first player is there, who thereby gets
    /// the place of the plan. The others close with the server.
    pub fn start(
        plan: Plan,
        start_others: impl FnOnce(SocketAddr) -> io::Result<Vec<Trial>> + Send + 'static,
    ) -> Result<Self, String> {
        let (ready, news) = channel();
        let goes_on = Arc::new(AtomicBool::new(true));
        let is_wanted = goes_on.clone();
        let server = std::thread::Builder::new()
            .name("server".into())
            .spawn(move || serve(plan, start_others, &ready, &is_wanted))
            .map_err(|error| error.to_string())?;
        match news.recv() {
            Ok(address) => Ok(Self {
                address,
                goes_on,
                server: Some(server),
            }),
            // It ended before it was ready.
            Err(_) => Err(result(server).err().unwrap_or_default()),
        }
    }

    /// Ends the game for everyone. Returns what went wrong for the other players.
    pub fn end(mut self) -> Result<(), String> {
        self.stop()
    }

    fn stop(&mut self) -> Result<(), String> {
        self.goes_on.store(false, Relaxed);
        self.server.take().map_or(Ok(()), result)
    }
}

impl Drop for Together {
    fn drop(&mut self) {
        // Whoever drops it has a mistake of their own to report.
        let _ = self.stop();
    }
}

fn result(server: JoinHandle<Result<(), String>>) -> Result<(), String> {
    let crashed = |_| Err("the server crashed".into());
    server.join().unwrap_or_else(crashed)
}

fn serve(
    plan: Plan,
    start_others: impl FnOnce(SocketAddr) -> io::Result<Vec<Trial>>,
    ready: &Sender<SocketAddr>,
    goes_on: &AtomicBool,
) -> Result<(), String> {
    let mut registry = modules::assemble(crate::MODULES).map_err(|error| error.to_string())?;
    let network = registry.take::<OnlineNetwork>();
    let slow = Slow {
        network: network.map_err(|error| error.to_string())?.0,
        faults: plan.faults,
    };
    let game = Hosted {
        map: plan.map.as_deref(),
        place: plan.place,
        max_players: plan.players,
    };
    let hosted = host(&mut registry, &slow, &plan.maps, game);
    let Hosting {
        mut server,
        address,
        mut scripts,
        assets: _assets,
    } = hosted.map_err(|error| error.to_string())?;
    // Whoever waits for this is there until it comes.
    let _ = ready.send(address);

    let start = Instant::now();
    let mut start_others = Some(start_others);
    let mut others = Ok(Vec::new());
    while goes_on.load(Relaxed) {
        follow_scripts(&mut server, scripts.as_mut());
        let wait = server.update(start.elapsed());
        if server.player_count() > 0
            && let Some(start_others) = start_others.take()
        {
            // The first player can go on alone, and hears of a failure afterwards.
            others = start_others(address);
        }
        std::thread::sleep(wait.min(OFTEN));
    }
    let mut others =
        others.map_err(|error| format!("the game of another player can't start: {error}"))?;
    let failed = others.iter_mut().find_map(|other| other.end()?.err());
    failed.map_or(Ok(()), |error| {
        let error = in_words(&error);
        Err(format!("the game of another player ended: {error}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_client::session::{Session, SessionError};
    use glam::vec3;
    use physics_api::Command;

    struct Player {
        session: Session,
        started: Instant,
    }

    impl Player {
        fn join(server: SocketAddr) -> Self {
            let mut registry = modules::assemble(crate::MODULES).unwrap();
            let OnlineNetwork(network) = registry.take().unwrap();
            let physics = registry.take().unwrap();
            let load = game_start::load_map(
                registry.take().unwrap(),
                physics,
                Default::default(),
                Maps::default().assets(registry.take().unwrap()),
            );
            let own = network.open(([127, 0, 0, 1], 0).into()).unwrap();
            Self {
                session: Session::new(own, server, physics, load).unwrap(),
                started: Instant::now(),
            }
        }

        fn update(&mut self) -> Result<(), SessionError> {
            let now = self.started.elapsed();
            self.session.update(now, Command::default())
        }

        fn figures(&self) -> usize {
            self.session.figures(self.started.elapsed()).len()
        }
    }

    /// Until all the players are there. On a slow computer, that fails only when the
    /// connection does.
    fn play_until(players: &mut [&mut Player], is_done: impl Fn(&[&mut Player]) -> bool) {
        while !is_done(players) {
            for player in &mut *players {
                player.update().unwrap();
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn plan(players: usize, delay: Duration) -> Plan {
        Plan {
            maps: Maps::default(),
            map: None,
            place: None,
            players,
            faults: Faults {
                delay,
                loss_percent: 0,
            },
        }
    }

    #[test]
    fn others_start_after_the_first_player_who_gets_the_chosen_place() {
        let is_there = |players: &[&mut Player]| {
            let mut players = players.iter();
            players.all(|player| player.session.player().is_some())
        };
        let spawn = {
            let together = Together::start(plan(1, Duration::ZERO), |_| Ok(Vec::new())).unwrap();
            let mut player = Player::join(together.address);
            play_until(&mut [&mut player], is_there);
            player.session.player().unwrap().position
        };
        let place = Place {
            eye: spawn + vec3(1.0, 0.0, 1.7),
            yaw: 1.0,
            pitch: 0.5,
        };
        let (tell, told) = channel();
        let plan = Plan {
            place: Some(place),
            ..plan(2, Duration::ZERO)
        };
        let start_others = move |address| {
            tell.send(address).unwrap();
            Ok(Vec::new())
        };
        let together = Together::start(plan, start_others).unwrap();
        assert!(together.address.ip().is_loopback());
        std::thread::sleep(Duration::from_millis(50));
        assert!(told.try_recv().is_err());

        let mut first = Player::join(together.address);
        play_until(&mut [&mut first], is_there);
        let feet = first.session.player().unwrap().position;
        assert!(feet.distance(spawn + vec3(1.0, 0.0, 0.0)) < 0.1, "{feet}");
        assert_eq!(first.session.map().unwrap().1, [1.0, 0.5]);
        assert_eq!(told.recv().unwrap(), together.address);

        let mut second = Player::join(together.address);
        let see = |players: &[&mut Player]| players.iter().all(|player| player.figures() == 1);
        play_until(&mut [&mut first, &mut second], see);

        let mut third = Player::join(together.address);
        let refused = loop {
            first.update().unwrap();
            second.update().unwrap();
            if let Err(error) = third.update() {
                break error;
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        assert!(matches!(refused, SessionError::Refused(_)), "{refused}");
        together.end().unwrap();
    }

    #[test]
    fn a_far_server_answers_later() {
        let delay = Duration::from_millis(100);
        let together = Together::start(plan(1, delay), |_| Ok(Vec::new())).unwrap();
        let mut player = Player::join(together.address);
        play_until(&mut [&mut player], |players| {
            players[0].session.player().is_some()
        });
        // A greeting and then the join, each there and back.
        assert!(player.started.elapsed() >= delay * 4);
    }

    #[test]
    fn whoever_plays_hears_why_others_could_not() {
        let error = || io::Error::other("no such program");
        let together = Together::start(plan(2, Duration::ZERO), move |_| Err(error())).unwrap();
        let mut player = Player::join(together.address);
        play_until(&mut [&mut player], |players| {
            players[0].session.player().is_some()
        });
        let said = together.end().unwrap_err();
        assert!(said.contains("can't start: no such program"), "{said}");
    }

    #[test]
    fn a_map_that_is_missing_is_named() {
        let plan = Plan {
            map: Some("nowhere".into()),
            ..plan(2, Duration::ZERO)
        };
        let error = Together::start(plan, |_| Ok(Vec::new())).err().unwrap();
        assert!(error.contains("nowhere"), "{error}");
    }
}
