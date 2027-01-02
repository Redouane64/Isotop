// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The history of messages, as someone reads it with the mouse, the keyboard or a controller.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use glam::{Vec2, vec2};
use menus::{Action, Context, Did, Heard, Menu, Menus, Needed, Picture, Save, Setting, State};
use platform_api::{ControllerButton, Event, Key, MouseButton};
use render_api::{Renderer, Target};
use ui::Ui;
use world::{Channel, HeardText, ListedPlayer, PlayerName, TalkText};

const SIZE: [u32; 2] = [960, 540];
/// As many as the client keeps.
const KEPT: usize = 200;
/// A message on the channel `c3` has a name of the color 3, 1, 1, so that pictures tell them
/// apart.
const COLORS: u64 = 16;
const TEXT: [u8; 4] = [250, 251, 252, 255];
const GAME: [u8; 4] = [90, 91, 92, 255];

fn file(more: &str) -> String {
    let channels = (0..COLORS).map(|i| format!("{{ channel = 'c{i}', color = '#{i:02x}0101' }},"));
    let channels: String = channels.collect();
    format!(
        "[[panels]]
        width = 400
        at = 'top left'
        margin = [0, 0]
        padding = 0
        [[panels.parts]]
        kind = 'messages'
        height = 200
        channels = [{channels}]
        game = {{ color = '#5a5b5c' }}
        style = {{ padding = 0, color = '#fafbfc' }}
        {more}
        [[panels.parts]]
        kind = 'say'
        text = 'Write'"
    )
}

#[derive(Default)]
struct Game {
    texts: Vec<HeardText>,
    forgotten: u64,
    muted: Vec<u32>,
    players: Vec<ListedPlayer>,
}

impl Context for Game {
    fn state(&self) -> State {
        State::default()
    }
    fn setting(&self, _: &str) -> Option<Setting> {
        None
    }
    fn is_trying_settings(&self) -> bool {
        false
    }
    fn action(&self, _: &str) -> Option<Action> {
        None
    }
    fn players(&self) -> &[ListedPlayer] {
        &self.players
    }
    fn heard(&self) -> Heard<'_> {
        Heard {
            texts: &self.texts,
            forgotten: self.forgotten,
            muted: &self.muted,
            now: Duration::from_secs(600),
        }
    }
    fn waiting_action(&self) -> Option<&str> {
        None
    }
    fn saves(&self) -> &[Save] {
        &[]
    }
    fn loading(&self) -> f32 {
        0.0
    }
    fn picture(&self, _: &str) -> Option<Picture> {
        None
    }
    fn translate<'a>(&'a self, text: &'a str) -> Cow<'a, str> {
        // So that a test notices it.
        assert!(!text.contains("Stranger"), "{text}");
        text.into()
    }
}

struct Player {
    size: [u32; 2],
    ui: Ui,
    renderer: Box<dyn Renderer>,
    menus: Menus,
    game: Game,
    did: Vec<Did>,
    /// What was drawn last: the color and the place of each corner.
    drawn: Vec<([u8; 4], [f32; 2])>,
}

impl Player {
    fn new(file: &str, count: u64) -> Self {
        let target = Target::Offscreen {
            width: SIZE[0],
            height: SIZE[1],
        };
        let menu = Menu::read(file.as_bytes()).unwrap_or_else(|error| panic!("{error}\n{file}"));
        let mut player = Self {
            size: SIZE,
            ui: Ui::new(),
            renderer: (render_soft::BACKEND.create)(target).unwrap(),
            menus: Menus::new([("a".to_string(), menu)].into()),
            game: Game::default(),
            did: Vec::new(),
            drawn: Vec::new(),
        };
        (0..count).for_each(|_| player.hear());
        player.menus.handle(&"open a".parse().unwrap());
        player.frames();
        player
    }

    /// The next message arrives. Some take several lines.
    fn hear(&mut self) {
        let number = self.game.forgotten + self.game.texts.len() as u64;
        let text = "Stranger's words ".repeat(1 + number as usize * 5 % 7);
        self.game.texts.push(HeardText {
            from: PlayerName::new("Stranger").map(|name| (number as u32, name)),
            ..heard(&format!("c{}", number % COLORS), &text)
        });
        if self.game.texts.len() > KEPT {
            self.game.texts.remove(0);
            self.game.forgotten += 1;
        }
    }

    fn frame(&mut self) {
        let screen = self.ui.begin(self.size, 1.0);
        self.did
            .extend(self.menus.draw(&mut self.ui, screen, &self.game));
        let overlay = self.ui.finish(self.renderer.as_mut()).unwrap();
        let vertices = overlay.vertices.iter();
        self.drawn = vertices.map(|v| (v.color, v.position)).collect();
    }

    /// Until the bar is exact.
    fn frames(&mut self) {
        (0..KEPT).for_each(|_| self.frame());
    }

    fn send(&mut self, events: &[Event]) {
        events.iter().for_each(|event| self.ui.event(event));
        self.frame();
        self.frame();
    }

    fn key(&mut self, key: Key) {
        self.send(&[true, false].map(|pressed| Event::Key { key, pressed }));
    }

    fn controller(&mut self, button: ControllerButton) {
        self.send(&[true, false].map(|pressed| Event::Controller { button, pressed }));
    }

    fn point(&mut self, at: Vec2) {
        self.send(&[Event::PointerMoved { x: at.x, y: at.y }]);
    }

    fn mouse(&mut self, pressed: bool) {
        let button = MouseButton::Left;
        self.send(&[Event::MouseButton { button, pressed }]);
    }

    fn wheel(&mut self, dy: f32) {
        self.point(vec2(100.0, 100.0));
        self.send(&[Event::Scrolled { dx: 0.0, dy }]);
    }

    /// The channels of the messages whose names are in sight, and how far down each is.
    fn seen(&self) -> BTreeMap<u8, i32> {
        let mut seen = BTreeMap::new();
        for ([red, green, blue, alpha], [_, y]) in &self.drawn {
            if [*green, *blue, *alpha] == [1, 1, 255] {
                let top = seen.entry(*red).or_insert(i32::MAX);
                *top = (*top).min(*y as i32);
            }
        }
        seen
    }

    fn is_at(&self, number: u64) -> bool {
        self.seen().contains_key(&((number % COLORS) as u8))
    }

    fn has(&self, color: [u8; 4]) -> bool {
        self.drawn.iter().any(|(other, _)| *other == color)
    }

    /// The corners in this color.
    fn all_in(&self, color: [u8; 4]) -> Vec<[f32; 2]> {
        let drawn = self.drawn.iter().filter(|(other, _)| *other == color);
        drawn.map(|(_, at)| *at).collect()
    }
}

fn heard(channel: &str, text: &str) -> HeardText {
    HeardText {
        from: None,
        channel: Channel::new(channel).unwrap(),
        text: TalkText::new(text).unwrap(),
        at: Duration::ZERO,
    }
}

const SAY: &str = "menu a 0 1";

#[test]
fn it_opens_at_the_newest_and_follows_what_comes() {
    let mut player = Player::new(&file(""), 30);
    assert!(player.is_at(29) && !player.is_at(15));
    assert_eq!(player.ui.focus(), Some(SAY));
    for number in 30..60 {
        player.hear();
        player.frame();
        assert!(player.is_at(number), "{number}");
    }
}

#[test]
fn whoever_reads_older_messages_stays_there_until_they_go_back() {
    type Act = fn(&mut Player);
    let click: Act = |player| {
        // The button is in the middle, at the lower edge.
        player.point(vec2(200.0, 190.0));
        player.mouse(true);
        player.mouse(false);
    };
    let ways: [(&str, Act, Act); 5] = [
        ("wheel and click", |player| player.wheel(500.0), click),
        (
            "keys while writing",
            |player| {
                player.key(Key::PageUp);
                player.key(Key::PageUp);
                assert_eq!(player.ui.focus(), Some(SAY));
            },
            |player| player.key(Key::End),
        ),
        (
            "arrows and Enter",
            |player| (0..8).for_each(|_| player.key(Key::Up)),
            |player| player.key(Key::Enter),
        ),
        (
            "controller",
            |player| (0..8).for_each(|_| player.controller(ControllerButton::Up)),
            |player| player.controller(ControllerButton::South),
        ),
        (
            "bar",
            |player| {
                player.point(vec2(398.0, 198.0));
                player.mouse(true);
                player.point(vec2(398.0, 90.0));
                player.mouse(false);
            },
            click,
        ),
    ];
    for (name, up, back) in ways {
        // So many that old ones go when new ones come.
        let mut player = Player::new(&file("new = '{count} new'"), KEPT as u64);
        up(&mut player);
        let seen = player.seen();
        assert!(!player.is_at(KEPT as u64 - 1) && seen.len() > 1, "{name}");
        for _ in 0..3 {
            player.hear();
            player.frame();
            assert_eq!(player.seen(), seen, "{name}");
        }
        back(&mut player);
        assert!(player.is_at(KEPT as u64 + 2), "{name}");
        player.hear();
        player.frame();
        assert!(player.is_at(KEPT as u64 + 3), "{name}: follows again");
        assert!(player.did.is_empty(), "{name}: {:?}", player.did);
    }
}

#[test]
fn writing_goes_on_while_someone_reads() {
    let mut player = Player::new(&file(""), 60);
    player.send(&"helo".chars().map(Event::Typed).collect::<Vec<_>>());
    player.wheel(300.0);
    player.key(Key::PageUp);
    assert!(!player.is_at(59));
    let seen = player.seen();
    // These two are for the caret, because there is a text.
    player.key(Key::Home);
    player.key(Key::End);
    assert_eq!(player.seen(), seen);
    player.key(Key::Left);
    player.send(&[Event::Typed('l')]);
    player.mouse(true);
    player.mouse(false);
    player.key(Key::Enter);
    let said = Did::Said {
        channel: Channel::default(),
        text: TalkText::new("hello").unwrap(),
    };
    assert_eq!(player.did, [said]);
    assert!(player.is_at(59), "people see what they wrote");
}

#[test]
fn keys_go_through_all_of_it_and_out_again() {
    let mut player = Player::new(&file(""), 30);
    player.key(Key::Home);
    assert!(player.is_at(0) && !player.is_at(14));
    player.key(Key::End);
    player.key(Key::Up);
    assert_eq!(player.ui.focus(), Some("menu a 0 0"));
    let passed = (0..200).take_while(|_| {
        player.key(Key::Up);
        !player.is_at(0) || player.is_at(14)
    });
    assert!(passed.count() > 5);
    let passed = (0..200).take_while(|_| {
        player.key(Key::Down);
        player.ui.focus() != Some(SAY)
    });
    assert!(passed.count() > 5);
    assert!(player.is_at(29));
}

#[test]
fn a_history_that_fits_cannot_be_moved() {
    let mut player = Player::new(&file(""), 2);
    let seen = player.seen();
    assert_eq!(seen.len(), 2);
    player.wheel(50.0);
    player.key(Key::PageUp);
    player.key(Key::Home);
    player.key(Key::Up);
    assert_eq!(player.seen(), seen);
    assert_eq!(player.ui.focus(), Some(SAY));
}

#[test]
fn whoever_reads_stays_there_in_a_window_of_another_size() {
    // Wider than a small window.
    let wide = file("")
        .replace("width = 400", "width = 900")
        .replace("padding = 0, color", "padding = 0, size = 30, color");
    let mut player = Player::new(&wide, 0);
    for _ in 0..30 {
        player.hear();
        player.game.texts.last_mut().unwrap().text = TalkText::new(&"Wide ".repeat(40)).unwrap();
    }
    player.size = [480, 270];
    player.frame();
    player.key(Key::Home);
    // To the last lines of a message.
    for _ in 0..1000 {
        if player.seen().get(&5).is_some_and(|down| *down <= 30) {
            break;
        }
        player.wheel(-5.0);
    }
    for width in [960, 480, 700] {
        player.size = [width, 540];
        player.frame();
        let first = player.seen().into_iter().min_by_key(|(_, down)| *down);
        assert!(matches!(first, Some((5, _))), "{width}: {first:?}");
    }
}

#[test]
fn the_button_to_the_newest_has_the_box_of_other_buttons() {
    let style = "[style]\nfill = '#f1f2f3'\nfocused = { color = '#111213' }\n";
    let mut player = Player::new(&format!("{style}{}", file("")), 60);
    player.wheel(300.0);
    assert!(player.has([0x11, 0x12, 0x13, 255]));
    let button = player.all_in([0xf1, 0xf2, 0xf3, 255]);
    // The field for writing is further down.
    assert!(button.iter().any(|at| at[1] < 199.0));
}

#[test]
fn no_size_is_too_small() {
    for more in [
        "",
        "names_above = true\ntime = '{count}'",
        "names = { size = 200 }",
    ] {
        for look in ["padding = 200", "padding = 0, corner = 200", "size = 200"] {
            let file = file(more)
                .replace("style = { padding = 0", &format!("style = {{ {look}"))
                .replace(
                    "color = '#000101'",
                    "label = 'Long label', color = '#000101'",
                );
            for size in [[960, 540], [1, 1], [7, 300], [300, 7]] {
                let mut player = Player::new(&file, 9);
                player.size = size;
                for key in [Key::PageUp, Key::Up, Key::Home, Key::PageDown, Key::End] {
                    player.key(key);
                    player.wheel(50.0);
                    player.mouse(true);
                    player.point(vec2(398.0, 20.0));
                    player.mouse(false);
                }
            }
        }
    }
}

#[test]
fn what_muted_people_wrote_is_hidden_also_after_they_left() {
    let mut player = Player::new(&file("empty = 'Nothing'"), 3);
    player.game.muted = vec![1];
    player.frame();
    assert_eq!(player.seen().into_keys().collect::<Vec<_>>(), [0, 2]);
    // Where someone reads goes on below.
    let mut player = Player::new(&file(""), 60);
    player.key(Key::Home);
    player.game.muted = vec![0];
    player.frame();
    assert!(player.is_at(1) && !player.is_at(0) && !player.is_at(59));
    player.game.muted = (0..60).collect();
    player.frame();
    assert_eq!(player.seen().len(), 0);
}

#[test]
fn only_the_channels_of_the_file_are_there() {
    let mut player = Player::new(&file(""), 0);
    player.game.texts.push(heard("other", "a"));
    player.frame();
    assert!(!player.has(GAME));
    player.game.texts.push(heard("c1", "a"));
    player.frame();
    assert!(player.has(GAME));
}

#[test]
fn nobody_can_look_like_someone_else_or_the_game() {
    for more in ["", "names_above = true"] {
        let mut player = Player::new(&file(more), 1);
        let name_of = |player: &mut Player, text: &str| {
            player.game.texts[0].text = TalkText::new(text).unwrap();
            player.frame();
            assert!(!player.has(GAME) && player.has(TEXT));
            player.all_in([0, 1, 1, 255])
        };
        let name = name_of(&mut player, "hello");
        assert!(!name.is_empty());
        for text in ["Stranger  hello", "a]\u{5d0} hello", "a  b  c"] {
            assert_eq!(name_of(&mut player, text), name, "{text}");
        }
        // The name can't look like the text either, and what the game says has none.
        let text = player.all_in(TEXT).len();
        player.game.texts[0].from = PlayerName::new("Stranger  hi").map(|name| (0, name));
        player.frame();
        assert_eq!(player.all_in(TEXT).len(), text);
        player.game.texts[0].from = None;
        player.frame();
        assert!(player.has(GAME) && !player.has(TEXT) && player.seen().is_empty());
    }
}

#[test]
fn each_player_has_a_color_for_their_name() {
    let more = "name_colors = ['#0a0203', '#0b0203', '#0c0203']";
    let own = |place: u8| [10 + place, 2, 3, 255];
    let mut player = Player::new(&file(more), 0);
    // Whatever number a server gives someone.
    for (number, place) in [(0, 0), (7, 1), (8, 2), (9, 0), (10, 1), (u32::MAX, 0)] {
        player.game.texts = vec![HeardText {
            from: PlayerName::new("Stranger").map(|name| (number, name)),
            ..heard("c5", "hello")
        }];
        player.frame();
        for other in 0..3 {
            assert_eq!(player.has(own(other)), other == place, "{number}");
        }
        // Not the color of the channel, which is only for its label now.
        assert!(player.seen().is_empty() && player.has(TEXT));
    }
    // The same one as long as they are there, whatever they write and wherever.
    player.game.texts = vec![
        HeardText {
            from: PlayerName::new("Stranger").map(|name| (7, name)),
            ..heard("c1", "one")
        },
        HeardText {
            from: PlayerName::new("Other name").map(|name| (7, name)),
            ..heard("c2", "two")
        },
    ];
    player.frame();
    assert!(player.has(own(1)) && !player.has(own(0)) && !player.has(own(2)));
    // What the game says has no name, and so none of these colors.
    player.game.texts = vec![heard("c5", "The train leaves")];
    player.frame();
    assert!(player.has(GAME) && (0..3).all(|place| !player.has(own(place))));

    // Without the list, names have the color of their channel, as before.
    let mut player = Player::new(&file(""), 0);
    player.game.texts = vec![HeardText {
        from: PlayerName::new("Stranger").map(|name| (7, name)),
        ..heard("c5", "hello")
    }];
    player.frame();
    assert!(player.is_at(5));
}

/// The player with this number is the one who reads.
fn reader(number: u32) -> ListedPlayer {
    ListedPlayer {
        number,
        name: PlayerName::new("Reader").unwrap(),
        is_you: true,
        is_muted: false,
        delay: None,
        columns: Default::default(),
    }
}

#[test]
fn what_someone_wrote_themselves_can_look_different() {
    const NAME: [u8; 4] = [13, 2, 3, 255];
    const FILL: [u8; 4] = [14, 2, 3, 255];
    const OTHERS: [u8; 4] = [10, 2, 3, 255];
    let from = |number| HeardText {
        from: PlayerName::new("Stranger").map(|name| (number, name)),
        ..heard("c5", "hello")
    };
    let look = "own = { color = '#0d0203', fill = '#0e0203' }\nname_colors = ['#0a0203']";
    let mut player = Player::new(&file(look), 0);
    player.game.players = vec![reader(7)];
    player.game.texts = vec![from(7)];
    player.frame();
    assert!(player.has(NAME) && player.has(FILL) && !player.has(OTHERS));
    // The box is as wide as the messages, and the name keeps away from its edges.
    let bounds = |corners: Vec<[f32; 2]>| {
        let least = |i: usize| corners.iter().map(|at| at[i]).fold(f32::INFINITY, f32::min);
        let most = |i: usize| corners.iter().map(|at| at[i]).fold(0.0, f32::max);
        ([least(0), least(1)], [most(0), most(1)])
    };
    let (box_min, box_max) = bounds(player.all_in(FILL));
    let (name_min, name_max) = bounds(player.all_in(NAME));
    assert!(
        box_min[0] < 1.0 && box_max[0] > 350.0,
        "{box_min:?} {box_max:?}"
    );
    assert!(name_min[0] >= box_min[0] + 5.0 && name_min[1] >= box_min[1] + 5.0);
    assert!(name_max[1] <= box_max[1] - 5.0);
    let boxed = box_max[1] - box_min[1];

    // Nobody else gets it: neither other players, nor the game, nor the same number before
    // the game knows who the reader is.
    player.game.texts = vec![from(8)];
    player.frame();
    assert!(player.has(OTHERS) && !player.has(NAME) && !player.has(FILL));
    player.game.texts = vec![heard("c5", "The train leaves")];
    player.frame();
    assert!(player.has(GAME) && !player.has(NAME) && !player.has(FILL));
    player.game.players.clear();
    player.game.texts = vec![from(7)];
    player.frame();
    assert!(player.has(OTHERS) && !player.has(NAME) && !player.has(FILL));

    // Each of the two works alone, and only a message in a box is taller than others.
    let height = |more: &str, color: [u8; 4]| {
        let mut player = Player::new(&file(more), 0);
        player.game.players = vec![reader(7)];
        player.game.texts = vec![from(7), from(8)];
        player.frames();
        assert!(player.has(color), "{more}");
        // The newest message is at the bottom, so the one above it begins higher if it is
        // taller.
        let name = player.all_in(NAME).into_iter();
        name.map(|at| at[1]).fold(f32::INFINITY, f32::min)
    };
    let plain = height("own = { color = '#0d0203' }", NAME);
    let both = height("own = { color = '#0d0203', fill = '#0e0203' }", FILL);
    assert_eq!(both, plain - 6.0);
    assert_eq!(height("own = { fill = '#0e0203' }", FILL), f32::INFINITY);
    assert!(boxed > 12.0);

    // Without `own`, the reader's messages are drawn as everyone's.
    let drawn = |players: Vec<ListedPlayer>| {
        let mut player = Player::new(&file(""), 0);
        player.game.players = players;
        player.game.texts = vec![from(7), from(8)];
        player.frame();
        player.drawn
    };
    assert_eq!(drawn(vec![reader(7)]), drawn(Vec::new()));
}

#[test]
fn an_arabic_message_starts_on_the_right_with_its_name() {
    for more in ["", "names_above = true"] {
        let mut player = Player::new(&file(more), 1);
        let left = |player: &Player| {
            let name = player.all_in([0, 1, 1, 255]).into_iter();
            name.map(|at| at[0]).fold(f32::INFINITY, f32::min)
        };
        assert!(left(&player) < 10.0);
        player.game.texts[0].text = TalkText::new("مرحبا").unwrap();
        player.frame();
        assert!(left(&player) > 200.0, "{more}");
    }
}

#[test]
fn mistakes_say_what_belongs_there() {
    for (more, expected) in [
        ("channels = []", "leave it out"),
        (
            "channels = [{ channel = 'a' }, { channel = 'a' }]",
            "different",
        ),
        ("channels = [{ channel = 'A b' }]", "32 small"),
        ("channels = [{ name = 'a' }]", "`channel`"),
        ("time = 'min'", "{count}"),
        ("new = '{number} new'", "{count}"),
        ("names = { style = 1 }", "`font`"),
        ("style.font = '../a'", "small letters"),
        ("style.corner = 300", "from 0 to 200"),
        ("text = 'a'", "`names_above`"),
        ("name_colors = []", "leave it out"),
        ("name_colors = ['green']", "#rrggbb"),
        ("own = { fill = 'green' }", "#rrggbb"),
        ("own = { size = 3 }", "`color`"),
        (
            "name_colors = ['#000000', '#000000', '#000000', '#000000', '#000000', '#000000', \
             '#000000', '#000000', '#000000', '#000000', '#000000', '#000000', '#000000', \
             '#000000', '#000000', '#000000', '#000000', '#000000', '#000000', '#000000', \
             '#000000', '#000000', '#000000', '#000000', '#000000', '#000000', '#000000', \
             '#000000', '#000000', '#000000', '#000000', '#000000', '#000000']",
            "at most 32",
        ),
    ] {
        let file = format!("[[panels]]\n[[panels.parts]]\nkind = 'messages'\n{more}");
        let error = Menu::read(file.as_bytes()).unwrap_err();
        let fix = error.fix.clone().unwrap_or_default();
        assert!(fix.contains(expected), "{file}\n{error}\n{fix}");
    }
}

#[test]
fn its_texts_and_fonts_are_checked() {
    let file = "style = { font = 'title' }
        [[panels]]
        parts = [{ kind = 'messages', names = { font = 'bold' }, game = { font = 'game' }, \
        channels = [{ channel = 'a', label = 'Team' }], time = '{count} min', empty = 'None' }]";
    let menu = Menu::read(file.as_bytes()).unwrap();
    let texts: Vec<_> = menu.texts().into_iter().map(|(_, text)| text).collect();
    assert_eq!(texts, ["Team", "{count} min", "{count}", "None"]);
    assert_eq!(
        menu.needs(),
        [
            (None, Needed::Font("title")),
            (Some(3), Needed::Font("bold")),
            (Some(3), Needed::Font("game"))
        ]
    );
}

#[test]
fn a_font_and_round_corners_come_from_the_menu_or_the_part() {
    let drawn = |menu: &str, part: &str| {
        let part = format!("[[panels.parts]]\nkind = 'button'\ntext = 'a'\ndoes = 'quit'\n{part}");
        Player::new(&format!("{menu}\n[[panels]]\n{part}"), 0).drawn
    };
    let plain = drawn("", "");
    // An unknown font is as good as none.
    assert_eq!(drawn("style.font = 'other'", ""), plain);
    let bold = drawn("style.font = 'bold'", "");
    assert_ne!(bold, plain);
    assert_eq!(drawn("", "style.font = 'bold'"), bold);
    assert_eq!(
        drawn("style.font = 'bold'", "style.font = 'interface'"),
        plain
    );
    let round = drawn("style.corner = 9", "");
    assert!(round.len() > plain.len());
    assert_eq!(drawn("", "style.corner = 9"), round);
    assert_eq!(drawn("style.corner = 9", "style.corner = 0"), plain);
}

/// Prints what a frame costs: `cargo test --release -p menus --test messages -- --ignored
/// --nocapture`.
#[test]
#[ignore = "measures the time, for people"]
fn long_histories_take_no_time() {
    let arabic = "مرحبا بكم في المحطة ".repeat(9);
    for (name, text) in [
        ("Latin", "Lorem ipsum dolor ".repeat(20)),
        ("Arabic", arabic),
    ] {
        let mut player = Player::new(&file("time = '{count} min'"), 0);
        for number in 0..KEPT {
            player.hear();
            let heard = player.game.texts.last_mut().unwrap();
            heard.text = TalkText::new(&format!("{number} {text}")).unwrap();
            heard.from = PlayerName::new(&"W".repeat(32)).map(|name| (number as u32, name));
        }
        let time = |player: &mut Player, what: &str, frames: u32| {
            let (mut all, mut worst) = (Duration::ZERO, Duration::ZERO);
            for _ in 0..frames {
                let start = Instant::now();
                player.frame();
                let taken = start.elapsed();
                all += taken;
                worst = worst.max(taken);
            }
            println!(
                "{name}, {what}: {:?} on average, {worst:?} at worst",
                all / frames
            );
        };
        time(&mut player, "first frame", 1);
        time(&mut player, "next 120 frames", 120);
        player.key(Key::Up);
        for what in ["a page up", "another page up"] {
            player.ui.event(&Event::Key {
                key: Key::PageUp,
                pressed: true,
            });
            time(&mut player, what, 1);
        }
        player.hear();
        time(&mut player, "a new message", 1);
        player.game.muted.push(3);
        time(&mut player, "resting", 120);
    }
}
