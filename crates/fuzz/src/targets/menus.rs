// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The text files about menus. Valid ones are also drawn and used.

use std::borrow::Cow;
use std::time::Duration;

use crate::{Shape, Target};
use menus::{Action, Context, Did, Heard, Menu, Menus, Picture, Save, Server, Setting, State};
use platform_api::{Event, Key, MouseButton};
use project::ShortName;
use render_api::TextureId;
use requests::Request;
use ui::Ui;
use world::{Channel, HeardText, ListedPlayer, PlayerName, TalkText, Value};

const LOOK: &str = "like = 'a'
pauses = true
escape_closes = false
music = 'a'
[background]
color = '#00000080'
picture = 'a'
[sounds]
move = 'a'
choose = 'a'
[style]
size = 20
align = 'center'
padding = 4
color = '#ffffff'
fill = '#101010'
border = '#202020'
focused = { fill = '#ffffff' }
held = { color = '#00000000' }
disabled = { border = '#ffffff' }
[question]
width = 100
[[panels]]
at = 'bottom left'
margin = [-9, 20.5]
width = 300
height = 100
gap = 2
padding = 30
columns = 3
fill = '#101010'
border = '#202020'
when = 'not playing'
[[panels.parts]]
kind = 'text'
text = 'a'
style = { size = 40, align = 'end' }
";
const PARTS: &str = "[[panels]]
parts = [
 { kind = 'button', text = 'a', does = ['open a', 'quit'], asks = 'a', yes = 'a', no = 'a' },
 { kind = 'setting', text = 'a', setting = 'number' },
 { kind = 'setting', text = 'a', setting = 'choice', enabled_when = 'alone' },
 { kind = 'setting', text = 'a', setting = 'text' },
 { kind = 'key', text = 'a', action = 'a', waiting = 'a' },
 { kind = 'saves', does = ['load', 'delete'], empty = 'a' },
 { kind = 'picture', picture = 'a', height = 9 },
 { kind = 'space', height = 9 },
 { kind = 'progress', when = 'has save' },
 { kind = 'space', height = 9, when = 'no save a' },
 { kind = 'space', height = 9, when = 'trying settings' },
]
";

const PEOPLE: &str = "[[panels]]
width = 60
parts = [
 { kind = 'say', channel = 'team', text = 'a', does = ['open a', 'quit'] },
 { kind = 'players', columns = ['name', 'delay', 'points', 'flag'], titles = ['a', 'a', 'a', 'a'], \
sort = 'points', does = 'mute', empty = 'a' },
 { kind = 'players', columns = ['team'], sort = 'delay', enabled_when = 'alone', does = 'mute' },
 { kind = 'players', columns = ['name'] },
 { kind = 'say', enabled_when = 'playing' },
]
";

const MESSAGES: &str = "[style]
font = 'a'
corner = 200
[[panels]]
width = 90
corner = 9
parts = [
 { kind = 'messages', height = 60, gap = 0, channels = [{ channel = '', label = 'a', \
color = '#ffffff' }, { channel = 'team' }], names = { font = 'bold', size = 9, \
color = '#ffffff' }, names_above = true, game = { font = 'a' }, time = '{count}a', \
new = 'a{count}', empty = 'a' },
 { kind = 'messages' },
 { kind = 'say' },
]
";

const SERVERS: &str = "[[panels]]
width = 90
parts = [
 { kind = 'servers', columns = ['name', 'address', 'game', 'map', 'players', 'delay', 'state', \
'favorite'], titles = ['a', 'a', 'a', 'a', 'a', 'a', 'a', 'a'], does = 'join', empty = 'a' },
 { kind = 'servers', columns = ['map'], shows = ['recent', 'nearby'], other_games = true, \
does = 'favorite', enabled_when = 'not playing' },
 { kind = 'address', text = 'a' },
]
";

pub const MENU: Target = Target {
    name: "menu",
    readers: &["menus::file::Menu::read"],
    shape: Shape::Text(&[
        "=",
        "[[panels]]",
        "[[panels.parts]]",
        "[style]",
        "{ kind = 'space', height = 1000 },",
        "'button'",
        "'saves'",
        "'progress'",
        "'say'",
        "'players'",
        "'mute'",
        "'servers'",
        "'messages'",
        "'{count}'",
        "channel = 'team'",
        "'address'",
        "'join'",
        "'favorite'",
        "'nearby'",
        "'save'",
        "'back'",
        "'../a'",
        "'#ffffff'",
        "true",
        "0",
        "200",
        "4000",
        "-2000",
        "nan",
        "inf",
        "1e400",
        "9223372036854775808",
        "\u{202e}",
        "\\n",
    ]),
    seeds: || {
        let all = [LOOK, PARTS, PEOPLE, MESSAGES, SERVERS];
        all.map(Into::into).into()
    },
    max_len: 8192,
    max_memory: 64 << 20,
    max_time: Duration::from_secs(5),
    run: |input| match Menu::read(input) {
        Ok(menu) => {
            let all = [("a".to_string(), menu)].into();
            for mistake in menus::check(&all, |_| false) {
                assert!(mistake.message.len() <= 200 && mistake.fix.is_some());
            }
            play(Menus::new(all));
            true
        }
        Err(error) => {
            assert!(!error.message.is_empty() && error.message.chars().count() <= 700);
            assert!(!error.message.contains(char::is_control));
            false
        }
    },
};

/// Uses a menu for a few frames, and looks at what comes out.
fn play(mut menus: Menus) {
    let game = Game {
        saves: ["a", "b"].map(save).into(),
        players: [1, 2, 3].map(player).into(),
        servers: [1, 2, 3].map(server).into(),
        heard: (0..9).map(heard).collect(),
    };
    let mut ui = Ui::new();
    let target = render_api::Target::Offscreen {
        width: 1,
        height: 1,
    };
    let mut renderer = (render_soft::BACKEND.create)(target).unwrap();
    menus.handle(&"open a".parse().unwrap());
    let key = |key| Event::Key { key, pressed: true };
    let button = |pressed| Event::MouseButton {
        button: MouseButton::Left,
        pressed,
    };
    for (size, event) in [
        ([480, 270], key(Key::Down)),
        ([480, 270], key(Key::Enter)),
        ([480, 270], Event::Typed('é')),
        ([480, 270], key(Key::Enter)),
        ([480, 270], key(Key::PageUp)),
        ([1, 900], key(Key::Up)),
        ([960, 540], key(Key::Right)),
        ([960, 540], Event::PointerMoved { x: 480.0, y: 270.0 }),
        ([960, 540], Event::Scrolled { dx: 0.0, dy: -50.0 }),
        ([960, 540], button(true)),
        ([960, 540], button(false)),
        ([960, 540], key(Key::Home)),
        ([960, 540], key(Key::PageDown)),
        ([960, 540], key(Key::Enter)),
    ] {
        ui.event(&event);
        let screen = ui.begin(size, 1.0);
        let did = menus.draw(&mut ui, screen, &game);
        if let Some(Did::Asked(request)) = did.iter().find(|did| matches!(did, Did::Asked(_))) {
            let is_for_menus = matches!(request, Request::Open(_) | Request::Back | Request::Close);
            assert!(!is_for_menus, "{request}");
        }
        let overlay = ui.finish(renderer.as_mut()).unwrap();
        assert!(overlay.vertices.iter().all(|vertex| {
            let limit = render_api::Overlay::MAX_POSITION;
            vertex.position.iter().all(|side| side.abs() <= limit)
        }));
    }
}

fn save(name: &str) -> Save {
    Save {
        name: ShortName::new(name).unwrap(),
        label: "\u{202e}a\nb".into(),
        time: "a".into(),
        map: "a".into(),
        picture: Some(PICTURE),
    }
}

fn player(number: u32) -> ListedPlayer {
    let text = "\u{5e8}W".repeat(number as usize * 4);
    let columns = [
        ("points", Value::Number(1e300 / f64::from(number))),
        ("flag", Value::Bool(number == 1)),
        ("team", Value::Text(text.clone())),
    ];
    ListedPlayer {
        number,
        name: PlayerName::new(&text).unwrap(),
        is_you: number == 2,
        is_muted: number != 2,
        delay: (number > 1).then_some(number as f32),
        columns: columns.map(|(name, value)| (name.into(), value)).into(),
    }
}

fn heard(number: u32) -> HeardText {
    let text = "\u{5e8}W ".repeat(number as usize * 9 + 1);
    let name = PlayerName::new(&text).filter(|_| !number.is_multiple_of(3));
    let channel = if number.is_multiple_of(2) { "" } else { "team" };
    HeardText {
        from: name.map(|name| (number % 4, name)),
        channel: Channel::new(channel).unwrap(),
        text: TalkText::new(&text).unwrap(),
        at: Duration::from_secs(u64::from(number) * 99),
    }
}

fn server(number: u8) -> Server {
    let text = "\u{202e}\u{5e8}W\n".repeat(usize::from(number) * 5);
    Server {
        address: format!("192.0.2.{number}:27500"),
        name: if number == 1 {
            String::new()
        } else {
            text.clone()
        },
        game: text.clone(),
        map: text,
        players: (number > 1).then_some([number, 255]),
        delay: (number > 1).then_some(Duration::MAX),
        state: "a".into(),
        can_join: number != 2,
        is_favorite: number == 1,
        is_recent: number == 2,
        is_nearby: true,
        is_same_game: number != 3,
    }
}

/// Nothing draws it here.
const PICTURE: Picture = Picture {
    texture: TextureId(0),
    size: [3, 0],
};

struct Game {
    saves: Vec<Save>,
    players: Vec<ListedPlayer>,
    servers: Vec<Server>,
    heard: Vec<HeardText>,
}

impl Context for Game {
    fn state(&self) -> State {
        State::default()
    }

    fn setting(&self, name: &str) -> Option<Setting> {
        Some(match name {
            "number" => Setting::Number {
                value: 5.0,
                min: 0.0,
                max: 10.0,
                step: 0.5,
            },
            "choice" => Setting::Choice {
                value: "b".into(),
                choices: vec![("a".into(), "a".into())],
            },
            "text" => Setting::Text {
                value: "a".into(),
                max_chars: 9,
            },
            _ => Setting::Switch(true),
        })
    }

    fn is_trying_settings(&self) -> bool {
        true
    }

    fn action(&self, _: &str) -> Option<Action> {
        None
    }

    fn waiting_action(&self) -> Option<&str> {
        Some("a")
    }

    fn saves(&self) -> &[Save] {
        &self.saves
    }

    fn players(&self) -> &[ListedPlayer] {
        &self.players
    }

    fn servers(&self) -> &[Server] {
        &self.servers
    }

    fn heard(&self) -> Heard<'_> {
        Heard {
            texts: &self.heard,
            forgotten: u64::from(u32::MAX),
            muted: &[1],
            now: Duration::MAX,
        }
    }

    fn loading(&self) -> f32 {
        0.5
    }

    fn picture(&self, _: &str) -> Option<Picture> {
        Some(PICTURE)
    }

    fn translate<'a>(&'a self, text: &'a str) -> Cow<'a, str> {
        text.into()
    }
}
