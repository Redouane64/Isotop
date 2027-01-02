// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Single packets.

use crate::{Shape, Target};
use debug_shapes::Shape as Drawn;
use game_shared::gait::Stride;
use game_shared::protocol::*;
use glam::{Quat, Vec3};
use item_scripts::{ItemState, Turn};
use net_api::{MAX_PACKET, Transport};
use net_udp::Udp;
use paths::Paths;
use physics_api::{Behind, Command, Faces, Follow, Motion, PlayerState, Pose};
use std::cell::RefCell;
use std::net::Ipv4Addr;
use std::time::Duration;
use world::{
    Burst, Channel, Columns, Effect, Item, Light, LookLimits, OngoingSound, Path, PlayerName,
    ProjectileId, ScreenPlace, ScreenText, Shine, Sound, SoundArea, Strength, TalkText,
};

const MAX_LEN: usize = MAX_PACKET + 50;
const MAX_MEMORY: usize = 64 << 10;
const MAX_TIME: Duration = Duration::from_secs(5);

pub const TO_SERVER: Target = Target {
    name: "packet_to_server",
    readers: &["game_shared::protocol::ToServer::decode"],
    shape: Shape::Packet,
    seeds: || to_server().iter().map(ToServer::encode).collect(),
    max_len: MAX_LEN,
    max_memory: MAX_MEMORY,
    max_time: MAX_TIME,
    run: |input| {
        let Ok(message) = ToServer::decode(input) else {
            return false;
        };
        assert_eq!(ToServer::decode(&message.encode()), Ok(message));
        true
    },
};

pub const TO_CLIENT: Target = Target {
    name: "packet_to_client",
    readers: &["game_shared::protocol::ToClient::decode"],
    shape: Shape::Packet,
    seeds: || to_client().iter().map(ToClient::encode).collect(),
    max_len: MAX_LEN,
    max_memory: MAX_MEMORY,
    max_time: MAX_TIME,
    run: |input| {
        let Ok(message) = ToClient::decode(input) else {
            return false;
        };
        assert_eq!(ToClient::decode(&message.encode()), Ok(message));
        true
    },
};

pub const UDP: Target = Target {
    name: "udp",
    readers: &["net_udp::Udp::receive"],
    shape: Shape::Packet,
    seeds: || {
        vec![
            vec![],
            vec![1],
            vec![7; MAX_PACKET],
            vec![7; MAX_PACKET + 1],
        ]
    },
    max_len: 2 * MAX_PACKET,
    max_memory: MAX_MEMORY,
    max_time: MAX_TIME,
    run: |input| {
        let bind = || Udp::bind((Ipv4Addr::LOCALHOST, 0).into()).unwrap();
        thread_local! {
            static SOCKETS: RefCell<Option<[Udp; 2]>> = const { RefCell::new(None) };
        }
        SOCKETS.with_borrow_mut(|sockets| {
            let [from, to] = sockets.get_or_insert_with(|| [bind(), bind()]);
            let address = to.address().unwrap();
            from.send(address, input).unwrap();
            let mut buffer = [0; MAX_PACKET + 1];
            // It may arrive late or, being UDP, never.
            for _ in 0..1000 {
                if let Some((size, sender)) = to.receive(&mut buffer).unwrap() {
                    assert_eq!(sender, from.address().unwrap());
                    assert_eq!(buffer[..size], input[..input.len().min(buffer.len())]);
                    return true;
                }
                if cfg!(windows) && input.len() > buffer.len() {
                    return true; // Windows drops these.
                }
                std::thread::yield_now();
            }
            // If it still arrives, it must not be taken for the next one.
            *sockets = None;
            true
        })
    },
};

pub fn command() -> Command {
    Command {
        forward: 127,
        side: -50,
        yaw: 1.5,
        pitch: -0.25,
        jump: true,
        duck: false,
        use_key: true,
    }
}

pub fn given() -> Given {
    let view = Moment::new(1.0);
    Given {
        command: command(),
        view,
        actions: 0x8001,
    }
}

pub fn to_server() -> Vec<ToServer> {
    vec![
        ToServer::Hello { nonce: 7 },
        ToServer::Join {
            nonce: 7,
            token: 9,
            password: String::new(),
            name: PlayerName::new("Anna"),
            previous: Some(5),
        },
        ToServer::Administer {
            nonce: 7,
            token: 9,
            number: 1,
            password: "secret".into(),
            order: "kick 1".into(),
        },
        ToServer::Input {
            session: 5,
            seen: 0,
            last: 3,
            commands: vec![given(); 3],
        },
        ToServer::Input {
            session: 5,
            seen: 0,
            last: 19,
            commands: vec![given(); MAX_COMMANDS],
        },
        ToServer::Cheat {
            session: 5,
            number: 1,
            cheat: Cheat::GoTo(Vec3::new(1.0, 2.0, 0.5)),
        },
        ToServer::Cheat {
            session: 5,
            number: 2,
            cheat: Cheat::Activate("door".into()),
        },
        ToServer::Show {
            session: 5,
            views: vec!["collision".into(), "aim".into()],
        },
        ToServer::Report {
            session: 3,
            sent: 100,
            lost: Some(2),
            corrections: 3,
            farthest: 0.5,
        },
        ToServer::Talk {
            session: 5,
            heard: 1,
            listed: 2,
            ask: Some((
                1,
                TalkAsk::Say {
                    channel: Channel::new("team").unwrap(),
                    text: TalkText::new("hello").unwrap(),
                },
            )),
        },
        ToServer::Talk {
            session: 5,
            heard: 1,
            listed: 2,
            ask: Some((
                2,
                TalkAsk::Mute {
                    player: 1,
                    is_muted: true,
                },
            )),
        },
        ToServer::Bye { session: 5 },
        ToServer::AskOffer { nonce: 7, token: 9 },
        ToServer::Fetch {
            nonce: 7,
            token: 9,
            id: offer().id(),
            first: 1,
            wanted: 0b101,
        },
    ]
}

/// One of each kind.
fn courses(tick: u32) -> Vec<Course> {
    let turn = physics_api::Turn {
        base: Pose::HOME.around(Vec3::Y),
        axis: Vec3::Z,
        from: 0.0,
        to: f32::INFINITY,
        start: tick,
        speed: 0.02,
    };
    let turning = Motion::turning(turn).expect("it has an axis");
    let turned = turning.at(tick + 9, &Paths::default());
    let follow = Follow {
        path: 0,
        home: 1.0,
        home_path: 0,
        from: 2.0,
        to: 30.0,
        start: tick,
        enter: 0.0,
        speed: 0.1,
        gain: 0.01,
        axles: 2.0,
        faces: Faces::Sides,
    };
    let motions = [
        Motion::line(Vec3::X.into(), Vec3::Z, tick, 0.03),
        Motion::still(Vec3::X),
        turning,
        follow.into(),
        Motion::broken(turned, tick),
    ];
    let wagon = |leader| Course::Behind {
        leader,
        behind: Behind {
            distance: 5.0,
            home: -4.0,
            home_path: 0,
            axles: 2.0,
            faces: Faces::Everywhere,
        },
    };
    // Behind the one on a path, itself and the one before.
    let wagons = [3, 6, 6].map(wagon);
    motions.map(Course::Own).into_iter().chain(wagons).collect()
}

/// Four pieces, the last one short.
pub fn offer() -> Offer {
    Offer {
        sha256: [5; 32],
        size: 3 * PIECE_BYTES as u64 + 9,
        name: "Game".into(),
        version: "1.0".into(),
        author: "Someone".into(),
        license: "MIT".into(),
    }
}

fn row(is_you: bool) -> Row {
    Row {
        number: u32::from(is_you) + 1,
        name: PlayerName::new("Anna").unwrap(),
        is_you,
        is_muted: !is_you,
        columns: Columns::from([
            ("leads".into(), true.into()),
            ("points".into(), 3.0.into()),
            ("team".into(), String::from("red").into()),
        ]),
    }
}

pub fn to_client() -> Vec<ToClient> {
    let snapshot = |tick, others| ToClient::Snapshot {
        session: 5,
        snapshot: Snapshot {
            tick,
            base: Some(tick - 2).filter(|base| *base > 0),
            command: 0,
            jumps: (tick % 4) as u8,
            turned: f32::from(others % 7),
            fallen: others == 2,
            is_alone: others == 0,
            you: PlayerState::at(Vec3::new(1.0, 2.0, 0.5)),
            others: (0..others)
                .map(|id| Other {
                    doing: Doing {
                        act: animations::Act {
                            action: id % 3,
                            number: 1,
                        },
                        begun: tick / 2,
                    },
                    id,
                    position: Vec3::new(f32::from(id), 0.0, 1.0),
                    yaw: Angle::new(3.0),
                    pitch: Angle::new(0.5),
                    ducked: id % 2 == 0,
                    jumps: id % 4,
                    riding: (id % 3 == 0).then_some(0),
                    stride: Stride::default(),
                })
                .map(|other| Change::new(None, &other))
                .collect(),
            motions: (0..others.into()).zip(courses(tick)).collect(),
            shared: [&7.0.into(), &true.into()]
                .map(|value| Shared::new("gate", "open", value).unwrap())
                .into_iter()
                .flat_map(|shared| [shared.gone(), shared])
                .collect(),
            presses: vec![(1, others); usize::from(others).min(MAX_PRESSES)],
            usable: None,
            carried: vec![(3, 1), (4, YOU)],
            doing: Some((
                animations::Act {
                    action: 1,
                    number: 2,
                },
                3,
            )),
            control: (others > 1).then_some(Controlling {
                camera: Some(((others > 2).then_some(3), Vec3::Y)),
                limits: LookLimits::new(Vec3::NEG_X, 1.0, 0.5),
            }),
            tilt: (others > 1).then_some((others, Angle::new(0.5))),
            item: (others > 0).then_some(OwnItem {
                state: ItemState {
                    start: 1,
                    tick: 5,
                    values: [17.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, f32::from(others) - 2.0],
                    tilt: Turn {
                        up: -25.0,
                        left: 10.0,
                    },
                    held: 5,
                    blocked: 2,
                },
                taking: 1,
            }),
        },
    };
    vec![
        ToClient::Challenge { nonce: 7, token: 9 },
        ToClient::Welcome {
            nonce: 7,
            session: 5,
            server: "Friday".into(),
            map: "room".into(),
            checksum: 0,
            yaw: 0.5,
            pitch: 0.25,
            allows_cheats: true,
            actions: vec!["flare".into(), "open-map".into()],
            goes_on: false,
        },
        // Before the snapshots, so that a client goes on with the item in them.
        ToClient::Items {
            session: 5,
            tick: 6,
            items: vec![
                (YOU, Item::new("torch").unwrap()),
                (1, Item::new("wrench").unwrap()),
            ],
            taking: 1,
        },
        snapshot(2, 0),
        snapshot(4, 2),
        snapshot(6, MAX_PLAYERS as u8 - 1),
        ToClient::Refused {
            nonce: 7,
            reason: Refusal::Full,
        },
        ToClient::Rows {
            session: 5,
            after: 0,
            upto: 2,
            rows: vec![(0, Some(row(true))), (1, Some(row(false))), (2, None)],
        },
        ToClient::Talked {
            session: 5,
            asked: 1,
            first: 1,
            lines: vec![
                TalkLine {
                    from: Some(Author {
                        number: 1,
                        name: PlayerName::new("Anna").unwrap(),
                    }),
                    channel: Channel::new("team").unwrap(),
                    text: TalkText::new("hello").unwrap(),
                },
                TalkLine {
                    from: None,
                    channel: Channel::default(),
                    text: TalkText::new("Red wins").unwrap(),
                },
            ],
        },
        ToClient::Delays {
            session: 5,
            tick: 6,
            delays: vec![(0, 50), (1, 1000)],
            sent: 100,
            lost: Some(2),
        },
        ToClient::Sounds {
            session: 5,
            sounds: (0..3)
                .map(|number| Played {
                    tick: 6,
                    number,
                    command: Some(number.into()).filter(|command| *command != 0),
                    sound: match number {
                        0 => Sound::new("alarm-1", Vec3::X, 22.0).unwrap(),
                        _ => Sound::new("alarm-1", Vec3::X, 22.0)
                            .and_then(|sound| sound.on("Floor_1"))
                            .unwrap(),
                    },
                })
                .collect(),
        },
        ToClient::Effects {
            session: 5,
            effects: [
                Effect::flash([255, 240, 200], 0.5),
                Effect::cover([0, 0, 0], 3.0),
                Effect::shake(Vec3::X, 2.0, 1.5, 40.0),
                Effect::message("Launch in 10", 4.0),
            ]
            .into_iter()
            .zip(0..)
            .map(|(effect, number)| Shown {
                tick: 6,
                number,
                effect: effect.unwrap(),
            })
            .collect(),
        },
        ToClient::Texts {
            session: 5,
            tick: 6,
            texts: [
                (ScreenPlace::Top, "Lap 1 of 2"),
                (ScreenPlace::TopRight, "You: 3\nBest: 5"),
            ]
            .map(|(place, text)| (place, ScreenText::new(text).unwrap()))
            .to_vec(),
        },
        ToClient::Lamps {
            session: 5,
            tick: 6,
            first: 2,
            shines: ["a", "mmnmmommommnonmmonqnmmo"]
                .map(|letters| Shine::new(letters).unwrap())
                .to_vec(),
        },
        ToClient::Strengths {
            session: 5,
            tick: 6,
            strengths: vec![
                Strength::default(),
                Strength::new(0.25, -1.0, 700, 90).unwrap(),
            ],
        },
        ToClient::Lights {
            session: 5,
            tick: 6,
            lights: [
                (Holder::Place(Vec3::ONE), Some(0.5)),
                (Holder::Player(YOU), None),
                (Holder::Mover(1, Vec3::ONE), None),
                (Holder::Flight(ProjectileId(1)), Some(2.0)),
            ]
            .map(|(holder, fades)| SeenLight {
                light: Light::new([255, 200, 100], 2.0, 8.0)
                    .and_then(|light| light.spot(40.0, Vec3::new(1.0, 2.0, 3.0)))
                    .unwrap(),
                holder,
                since: 5,
                fades,
            })
            .to_vec(),
        },
        ToClient::Ongoing {
            session: 5,
            tick: 6,
            sounds: [
                Holder::Place(Vec3::ONE),
                Holder::Player(YOU),
                Holder::Mover(1, Vec3::ONE),
                Holder::Flight(ProjectileId(1)),
            ]
            .into_iter()
            .zip(1..)
            .map(|(holder, number)| SeenOngoing {
                number,
                sound: OngoingSound::new("hum", 20.0, 0.5, 1.5).unwrap(),
                holder,
            })
            .collect(),
        },
        ToClient::SoundAreas {
            session: 5,
            tick: 6,
            areas: [(5, None), (6, Some("rain"))]
                .map(|(number, sound)| {
                    let corners = [Vec3::ZERO, Vec3::ONE];
                    let area = SoundArea::new(corners, sound, 0.5, 0.25, 2.0);
                    (number, area.unwrap())
                })
                .to_vec(),
        },
        ToClient::Bodies {
            session: 5,
            tick: 6,
            all: 0b1011,
            bodies: [(0, Some(YOU)), (1, Some(1)), (3, None)]
                .map(|(number, of)| SeenBody {
                    number,
                    began: 5,
                    of,
                    position: Vec3::new(1.0, 2.0, 0.5),
                    turns: [Quat::IDENTITY, Quat::from_rotation_x(1.5)]
                        .map(SmallTurn::new)
                        .to_vec(),
                })
                .to_vec(),
        },
        ToClient::Flights {
            session: 5,
            flights: vec![
                (
                    ProjectileId(1),
                    Flight::Path {
                        path: Path {
                            from: Vec3::new(1.0, 2.0, 3.0),
                            velocity: Vec3::new(0.2, 0.0, 0.1),
                            fall: 0.005,
                            start: 60,
                            part: 128,
                        },
                        model: Item::new("grenade").unwrap(),
                        bounces: true,
                    },
                ),
                (ProjectileId(2), Flight::End { tick: 61, part: 0 }),
            ],
        },
        ToClient::Bursts {
            session: 5,
            bursts: vec![ShownBurst {
                tick: 62,
                number: 1,
                burst: Burst::new(Vec3::ONE, 5.0, &[[255, 0, 0]]).unwrap(),
            }],
        },
        ToClient::Marks {
            session: 5,
            marks: vec![ShownMark {
                tick: 63,
                number: 2,
                mark: world::Mark::new("scorch", Vec3::ONE, Vec3::Z, 0.4, 1.0, Some(1)).unwrap(),
            }],
        },
        ToClient::Shapes {
            session: 5,
            tick: 6,
            part: 1,
            parts: 2,
            shapes: vec![
                Drawn::line(Vec3::ZERO, Vec3::X).in_front(),
                Drawn::cuboid(Vec3::ZERO, Vec3::ONE),
                Drawn::sphere(Vec3::ONE, 2.0).color([1, 2, 3]),
                Drawn::label(Vec3::Z, "lift"),
            ],
        },
        ToClient::Steps {
            session: 5,
            steps: (0..2)
                .map(|number| Step {
                    tick: 6,
                    number,
                    by: number.checked_sub(1),
                    place: Vec3::X,
                    name: "footstep".into(),
                })
                .collect(),
        },
        ToClient::CheatAnswer {
            session: 5,
            number: 1,
            answer: CheatAnswer::NoRoom,
        },
        ToClient::Administered {
            nonce: 7,
            number: 1,
            answer: Administered::Part {
                part: 0,
                parts: 2,
                text: "kicked".into(),
            },
        },
        ToClient::Bye {
            session: 5,
            reason: Farewell::Silent,
        },
        ToClient::Offer {
            nonce: 7,
            offer: None,
        },
        ToClient::Offer {
            nonce: 7,
            offer: Some(offer()),
        },
        piece(1),
        piece(2),
    ]
}

pub fn piece(index: u32) -> ToClient {
    let left = offer().size as usize - index as usize * PIECE_BYTES;
    ToClient::Piece {
        nonce: 7,
        id: offer().id(),
        index,
        bytes: vec![7; left.min(PIECE_BYTES)],
    }
}
