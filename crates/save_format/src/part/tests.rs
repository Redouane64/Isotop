// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Small parts in several versions: what an older one wrote is read by all later ones.

use super::*;
use crate::{STEPS, encode, read, read_info, read_state};

/// As a saved game would begin.
mod first {
    record! {
        /// A room with lamps.
        Room {
            /// Its name.
            name: String,
            /// The lamps in it.
            lamps: Vec<Lamp> = Vec::new(),
        }
    }

    record! {
        /// A lamp.
        Lamp {
            /// In centimetres.
            height: u32 = 200,
            /// How much dust is on it.
            dust: f32 = 0.0,
        }
    }
}

/// The same format, with a new value and without an old one.
mod second {
    record! {
        /// A room with lamps.
        Room {
            /// Its name.
            name: String,
            /// The lamps in it.
            lamps: Vec<Lamp> = Vec::new(),
        }
    }

    record! {
        /// A lamp.
        Lamp {
            /// In centimetres.
            height: u32 = 200,
            /// How it shines.
            glow: Glow = Glow::Steady,
        }
        retired "dust"
    }

    word! {
        /// How a lamp shines.
        Glow {
            /// Always the same.
            "steady" = Steady,
            /// As a candle does.
            "flickers" = Flickers,
        }
    }
}

/// The next format: lamps are measured in metres.
mod third {
    use super::*;

    record! {
        /// A room with lamps.
        Room {
            /// Its name.
            name: String,
            /// The lamps in it.
            lamps: Vec<Lamp> = Vec::new(),
        }
    }

    record! {
        /// A lamp.
        Lamp {
            /// In metres.
            above: f64 = 2.0,
            /// How it shines.
            glow: second::Glow = second::Glow::Steady,
        }
    }

    pub fn step(room: &mut Node) {
        let Some(lamps) = room.get_mut("lamps") else {
            return;
        };
        for lamp in lamps.items_mut() {
            let above = match lamp.take("height") {
                Some(Node::Whole(height)) => Node::Float(height as f64 / 100.0),
                Some(wrong) => wrong,
                None => continue,
            };
            lamp.set("above", above);
        }
    }
}

/// The one after it: lamps are measured from the ceiling, and the room has another name.
mod fourth {
    use super::*;

    record! {
        /// A room with lamps.
        Room {
            /// Its name.
            title: String,
            /// The lamps in it.
            lamps: Vec<Lamp> = Vec::new(),
        }
    }

    record! {
        /// A lamp.
        Lamp {
            /// In metres, in a room that is 3 metres high.
            below: f64,
            /// How it shines.
            glow: second::Glow = second::Glow::Steady,
        }
    }

    pub fn step(room: &mut Node) {
        if let Some(name) = room.take("name") {
            room.set("title", name);
        }
        let Some(lamps) = room.get_mut("lamps") else {
            return;
        };
        for lamp in lamps.items_mut() {
            let below = match lamp.take("above") {
                Some(Node::Float(above)) => Node::Float(3.0 - above),
                Some(wrong) => wrong,
                // What was left out had the default of its format.
                None => Node::Float(1.0),
            };
            lamp.set("below", below);
        }
    }
}

const STEPS_OF_ROOMS: [fn(&mut Node); 2] = [third::step, fourth::step];

fn read_room<T: Part>(bytes: &[u8], steps: &[fn(&mut Node)]) -> Result<T, Error> {
    read(bytes, steps.iter().copied())
}

/// The second lamp has all defaults, so the file says nothing about it.
fn old_room() -> Vec<u8> {
    let lamp = |height, dust| first::Lamp { height, dust };
    let room = first::Room {
        name: "hall".into(),
        lamps: vec![lamp(250, 0.5), lamp(200, 0.0)],
    };
    encode(&room).unwrap()
}

#[test]
fn a_new_value_gets_its_default_and_a_retired_one_is_skipped() {
    let room: second::Room = read_room(&old_room(), &[]).unwrap();
    let lamp = |height| second::Lamp {
        height,
        glow: second::Glow::Steady,
    };
    assert_eq!(room.name, "hall");
    assert_eq!(room.lamps, [lamp(250), lamp(200)]);
}

#[test]
fn steps_run_one_after_the_other_also_in_lists() {
    let steady = second::Glow::Steady;
    let room: third::Room = read_room(&old_room(), &STEPS_OF_ROOMS[..1]).unwrap();
    let lamp = |above| third::Lamp {
        above,
        glow: steady,
    };
    assert_eq!(room.lamps, [lamp(2.5), lamp(2.0)]);

    let lamp = |below| fourth::Lamp {
        below,
        glow: steady,
    };
    let expected = fourth::Room {
        title: "hall".into(),
        lamps: vec![lamp(0.5), lamp(1.0)],
    };
    assert_eq!(read_room(&old_room(), &STEPS_OF_ROOMS), Ok(expected));
    // What is newer needs fewer steps.
    let newer = encode(&room).unwrap();
    let read: fourth::Room = read_room(&newer, &STEPS_OF_ROOMS[1..]).unwrap();
    assert_eq!(read.lamps, [lamp(0.5), lamp(1.0)]);
}

#[test]
fn what_a_step_does_not_expect_is_refused_after_it() {
    let lamp = |height| Node::Map(vec![("height".into(), height)]);
    let room = |lamps| {
        Node::Map(vec![
            ("name".into(), Node::Text("x".into())),
            ("lamps".into(), lamps),
        ])
    };
    for (lamps, error) in [
        (
            Node::List(vec![lamp(Node::Whole(1)), lamp(Node::Text("high".into()))]),
            "lamps.1.below: it is of another kind",
        ),
        (Node::Bool(true), "lamps: it is of another kind"),
        (
            Node::List(vec![Node::Nothing]),
            "lamps.0: it is of another kind",
        ),
    ] {
        let mut node = room(lamps);
        STEPS_OF_ROOMS.iter().for_each(|step| step(&mut node));
        let read = fourth::Room::read(node, &mut Notes::default());
        assert_eq!(read.unwrap_err().to_string(), error);
    }
    for mut node in [Node::Nothing, Node::List(vec![Node::Whole(1)])] {
        STEPS_OF_ROOMS.iter().for_each(|step| step(&mut node));
        assert!(fourth::Room::read(node, &mut Notes::default()).is_err());
    }
}

#[test]
fn only_known_formats_are_read() {
    let info = encode(&crate::Info {
        project: "Lamps".into(),
        project_version: "1".into(),
        engine: "0.1".into(),
        map: "maps/hall.map".into(),
        saved: 1,
        played: 0,
        picture: None,
        kept: BTreeMap::new(),
    })
    .unwrap();
    assert!(read_info(&info, crate::FORMAT).is_ok());
    for format in [0, crate::OLDEST - 1, crate::FORMAT + 1, u32::MAX] {
        let unknown = Error::new("nobody knows its format");
        assert_eq!(read_info(&info, format), Err(unknown.clone()));
        assert_eq!(read_state(&info, format), Err(unknown));
    }
    for format in crate::OLDEST..=crate::FORMAT {
        let left = crate::steps(format).unwrap().len();
        assert_eq!(left, (crate::FORMAT - format) as usize);
    }
    assert_eq!(STEPS.len(), (crate::FORMAT - crate::OLDEST) as usize);
}

/// Files of players have these bytes, so they never change.
#[test]
fn a_part_is_written_as_these_bytes() {
    let room = second::Room {
        name: "hall".into(),
        lamps: vec![
            second::Lamp {
                height: 250,
                glow: second::Glow::Flickers,
            },
            second::Lamp {
                height: 200,
                glow: second::Glow::Steady,
            },
        ],
    };
    let bytes = [
        &[0xa2][..], // 2 values
        &[0x64],     // a text of 4 bytes
        b"name",
        &[0x64],
        b"hall",
        &[0x65],
        b"lamps",
        &[0x82], // a list of 2
        &[0xa2],
        &[0x66],
        b"height",
        &[0x18, 250], // a whole number in the next byte
        &[0x64],
        b"glow",
        &[0x68],
        b"flickers",
        &[0xa0], // nothing but defaults
    ]
    .concat();
    assert_eq!(encode(&room).unwrap(), bytes);
    assert_eq!(read_room(&bytes, &[]), Ok(room));
}

#[test]
fn a_retired_name_is_no_news_but_an_unknown_one_is() {
    let lamp = Node::Map(vec![
        ("dust".into(), Node::Float(0.5)),
        ("dusk".into(), Node::Nothing),
        ("height".into(), Node::Whole(3)),
    ]);
    let mut notes = Notes::default();
    let lamps = Node::List(vec![lamp.clone(), lamp]);
    let read = Vec::<second::Lamp>::read(lamps, &mut notes).unwrap();
    assert_eq!(read[1].height, 3);
    let unknown: Vec<_> = notes.unknown.into_iter().collect();
    assert_eq!(unknown, [(("Lamp", "dusk".into()), 2)]);
}

#[test]
fn a_stranger_can_not_fill_the_log() {
    let values = (0..1000).map(|i| (format!("{i}{}", "x".repeat(1000)).into(), Node::Nothing));
    let mut notes = Notes::default();
    second::Lamp::read(Node::Map(values.collect()), &mut notes).unwrap();
    assert_eq!(notes.unknown.len(), MAX_UNKNOWN);
    assert!(notes.unknown.keys().all(|(_, name)| name.len() == 64));
}
