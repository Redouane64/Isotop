// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Blocks of texts that view scripts show, and the fonts of a project.

use assets::{Assets, Folder};
use game_client::fonts::Fonts;
use game_client::views;
use glam::{Vec2, vec2};
use project::ShortName;
use render_api::Target;
use std::time::{Duration, Instant};
use std::{fs, path};
use texts::{Translation, TranslationFile};
use ui::{Align, Face, FontModule, Rect, TextStyle, Ui};
use view_scripts::{Back, BlockPart, BlockText, Form, Shape, TextBlock};
use world::ScreenPlace;

const SANS: &[u8] = include_bytes!("../../ui/fonts/NotoSans.ttf");
const SCREEN: [u32; 2] = [960, 540];
const RED: [u8; 4] = [255, 0, 0, 255];
const WHITE: [u8; 4] = [255; 4];

fn part(text: &str, color: [u8; 4], font: Option<&str>) -> BlockPart {
    BlockPart {
        text: text.into(),
        size: 16.0,
        color,
        font: font.and_then(ShortName::new),
    }
}

fn text(parts: &[BlockPart]) -> BlockText {
    BlockText {
        parts: parts.into(),
        back: None,
    }
}

fn plain(words: &str) -> BlockText {
    text(&[part(words, WHITE, None)])
}

fn block(texts: Vec<BlockText>) -> TextBlock {
    TextBlock {
        width: 300.0,
        max_height: None,
        gap: 4.0,
        align: Align::Start,
        back: None,
        texts,
    }
}

/// A box that is drawn, such as that of a letter, and its color.
type Drawn = (Rect, [u8; 4]);

/// What lies on a screen with the margin of 20 units.
fn drawn(place: ScreenPlace, block: TextBlock, translation: &Translation) -> Vec<Drawn> {
    let shape = Shape {
        place: Some(place),
        offset: Vec2::ZERO,
        color: WHITE,
        form: Form::Block(block),
    };
    let [width, height] = SCREEN;
    let mut renderer = (render_soft::BACKEND.create)(Target::Offscreen { width, height }).unwrap();
    let mut ui = Ui::new();
    let screen = ui.begin(SCREEN, 1.0);
    views::shapes(&mut ui, screen, [&shape].into_iter(), translation);
    let overlay = ui.finish(renderer.as_mut()).unwrap();
    let boxes = overlay.vertices.chunks(4).map(|corners| {
        let all = corners.iter().map(|corner| Vec2::from(corner.position));
        let min = all.clone().fold(Vec2::INFINITY, Vec2::min);
        let max = all.fold(Vec2::NEG_INFINITY, Vec2::max);
        (Rect { min, max }, corners[0].color)
    });
    boxes.collect()
}

fn at_the_bottom(block: TextBlock) -> Vec<Drawn> {
    drawn(ScreenPlace::BottomLeft, block, &Translation::default())
}

fn around(drawn: &[Drawn]) -> Rect {
    let boxes = drawn.iter().map(|(area, _)| area);
    let min = boxes
        .clone()
        .fold(Vec2::INFINITY, |min, area| min.min(area.min));
    let max = boxes.fold(Vec2::NEG_INFINITY, |max, area| max.max(area.max));
    Rect { min, max }
}

fn height_of_a_line() -> f32 {
    let mut ui = Ui::new();
    ui.begin(SCREEN, 1.0);
    ui.measure("a", &TextStyle::default(), 300.0).y
}

#[test]
fn a_long_text_breaks_between_words() {
    // 200 bytes of words that end with a red one, each part one letter wide.
    let words = "sixteen letters ".repeat(13);
    let words = &words[..200];
    let all = at_the_bottom(block(vec![plain(words)]));
    let area = around(&all);
    assert!(area.min.x >= 19.0 && area.max.x <= 321.0, "{area:?}");
    let mut ui = Ui::new();
    ui.begin(SCREEN, 1.0);
    let style = TextStyle::default();
    // The same as if someone had broken them by hand, with as many words as fit.
    let (mut lines, mut line) = (Vec::new(), String::new());
    for word in words.split(' ') {
        let longer = format!("{line} {word}").trim_start().to_string();
        if ui.measure(&longer, &style, f32::INFINITY).x > 300.0 {
            lines.push(std::mem::replace(&mut line, word.into()));
        } else {
            line = longer;
        }
    }
    lines.push(line);
    assert!(lines.len() > 3);
    let by_hand = lines.iter().map(|line| plain(line)).collect();
    let by_hand = at_the_bottom(TextBlock {
        gap: 0.0,
        ..block(by_hand)
    });
    assert_eq!(all, by_hand);
}

#[test]
fn lines_lie_where_the_block_says() {
    // Two lines: a long one, and a short one that shows where it lies.
    let words = "sixteen letters sixteen letters sixteen letters sixteen";
    let lines = |align, place| {
        let block = TextBlock {
            align,
            ..block(vec![plain(words), text(&[part("red", RED, None)])])
        };
        let all = drawn(place, block, &Translation::default());
        let red: Vec<_> = all
            .iter()
            .filter(|(_, color)| *color == RED)
            .copied()
            .collect();
        (around(&all), around(&red))
    };
    let middle_of = |area: Rect| (area.min + area.max) / 2.0;
    // The block begins 20 from the left edge and is 300 wide.
    let (all, red) = lines(Align::Start, ScreenPlace::TopLeft);
    assert!(red.min.x < 25.0 && all.max.x > 250.0, "{red:?} {all:?}");
    let (centred, red) = lines(Align::Center, ScreenPlace::TopLeft);
    assert!((middle_of(red).x - 170.0).abs() < 2.0, "{red:?}");
    // The long text has several lines, and each has as much room on both sides.
    assert!(centred.size().y > 2.0 * height_of_a_line());
    assert!((middle_of(centred).x - 170.0).abs() < 2.0, "{centred:?}");
    let (_, red) = lines(Align::End, ScreenPlace::TopLeft);
    assert!(red.max.x > 315.0 && red.max.x <= 321.0, "{red:?}");
}

#[test]
fn a_bold_name_and_a_text_share_a_line_in_both_directions() {
    for (name, words, is_rtl) in [("Anna", "hello", false), ("سلام", "مرحبا", true)] {
        let parts = |font| {
            let name = part(name, RED, font);
            block(vec![text(&[
                name,
                part(" ", WHITE, None),
                part(words, WHITE, None),
            ])])
        };
        let all = at_the_bottom(parts(Some("bold")));
        assert_ne!(all, at_the_bottom(parts(None)));
        let of = |color| {
            let own = all.iter().filter(|(_, other)| *other == color);
            around(&own.copied().collect::<Vec<_>>())
        };
        let (name, words) = (of(RED), of(WHITE));
        assert!(name.min.y < words.max.y && words.min.y < name.max.y);
        match is_rtl {
            false => assert!(name.min.x < 30.0 && name.max.x < words.min.x),
            true => assert!(name.max.x > 310.0 && words.max.x < name.min.x),
        }
    }
}

#[test]
fn a_block_at_the_bottom_grows_up_and_leaves_out_the_oldest() {
    let line = height_of_a_line();
    let red = || text(&[part("newest", RED, None)]);
    let newest_of = |drawn: &[Drawn]| {
        let red = drawn.iter().filter(|(_, color)| *color == RED);
        around(&red.copied().collect::<Vec<_>>())
    };
    let one = at_the_bottom(block(vec![red()]));
    let three = || vec![plain("old"), plain("older"), red()];
    let all = at_the_bottom(block(three()));
    // The newest stays where it is, and the others lie above it.
    assert_eq!(newest_of(&all), around(&one));
    assert!(around(&all).min.y < around(&one).min.y - 2.0 * line);
    let limited = |lines: f32| {
        at_the_bottom(TextBlock {
            max_height: Some(lines * line + 5.0),
            ..block(three())
        })
    };
    let two = at_the_bottom(block(three().split_off(1)));
    assert_eq!(limited(2.0), two);
    assert_eq!(limited(2.9), two);
    assert_eq!(limited(1.0), one);

    // At the top, it grows down.
    let top = |texts| drawn(ScreenPlace::TopLeft, block(texts), &Translation::default());
    let first = top(vec![plain("old")]);
    let all = top(three());
    assert_eq!(all[..first.len()], first);
    assert!(newest_of(&all).min.y > around(&first).max.y);

    // One that is too high is still there, as far as it fits.
    let high = TextBlock {
        max_height: Some(50.0),
        ..block(vec![plain("old"), plain(&"many words ".repeat(50))])
    };
    assert!(!at_the_bottom(high).is_empty());
}

#[test]
fn boxes_lie_behind_the_block_or_a_text() {
    let back = |color, padding| {
        Some(Back {
            color,
            corner: 0.0,
            padding,
        })
    };
    let (green, blue) = ([0, 255, 0, 255], [0, 0, 255, 255]);
    let mut texts = vec![plain("a"), plain("b")];
    texts[1].back = back(blue, 6.0);
    let with_boxes = |texts| TextBlock {
        back: back(green, 10.0),
        ..block(texts)
    };
    let all = at_the_bottom(with_boxes(texts));
    let line = height_of_a_line();
    let whole = vec2(300.0, 2.0 * line + 4.0 + 12.0 + 20.0);
    assert_eq!((all[0].0.size(), all[0].1), (whole, green));
    let (box_of_b, color) = all[2];
    assert_eq!((box_of_b.size(), color), (vec2(280.0, line + 12.0), blue));
    assert_eq!(box_of_b.max, all[0].0.max - 10.0);
    // Nothing to show, and so no empty box.
    assert_eq!(at_the_bottom(with_boxes(vec![plain("  ")])), []);

    // They count as other boxes do: together, they can fill the screen twice.
    let full = || {
        let mut text = plain("a");
        text.back = back(blue, 250.0);
        text
    };
    let screens = |count| {
        let shapes: Vec<_> = (0..count)
            .map(|_| Shape {
                place: None,
                offset: Vec2::ZERO,
                color: WHITE,
                form: Form::Block(TextBlock {
                    width: 920.0,
                    ..block(vec![full()])
                }),
            })
            .collect();
        let mut renderer = (render_soft::BACKEND.create)(Target::Offscreen {
            width: 960,
            height: 540,
        })
        .unwrap();
        let mut ui = Ui::new();
        let screen = ui.begin(SCREEN, 1.0);
        views::shapes(&mut ui, screen, shapes.iter(), &Translation::default());
        let overlay = ui.finish(renderer.as_mut()).unwrap();
        let blue = overlay.vertices.iter().filter(|v| v.color == blue);
        blue.count() / 4
    };
    assert_eq!((screens(2), screens(5)), (2, 2));
}

#[test]
fn a_hostile_text_stays_in_its_part() {
    let after = || part("after", RED, None);
    let calm = at_the_bottom(block(vec![text(&[part("a b", WHITE, None), after()])]));
    // Ends of lines, turned directions, control codes, and the end of what keeps it inside.
    let hostile = "a\n\u{202e}\u{2069}b\u{1b}\u{2067}";
    let all = at_the_bottom(block(vec![text(&[part(hostile, WHITE, None), after()])]));
    assert_eq!(all, calm);

    for hostile in [
        "W".repeat(8000),
        "\u{2066}\u{202e}".repeat(4000),
        "\u{301}".repeat(8000),
        "{a} {} {{ } % \\n".into(),
    ] {
        let parts = text(&[part(&hostile, WHITE, None), after()]);
        for (_, color) in at_the_bottom(block(vec![parts])) {
            assert!([WHITE, RED].contains(&color));
        }
    }
}

#[test]
fn whole_texts_are_translated_and_their_braces_stay() {
    let file = "name = 'Deutsch'\n[texts]\n'Find the key' = 'Finde den Schlüssel'";
    let german = TranslationFile::read(file.as_bytes()).unwrap().translation;
    let none = Translation::default();
    let show =
        |words: &str, translation| drawn(ScreenPlace::Top, block(vec![plain(words)]), translation);
    assert_eq!(
        show("Find the key", &german),
        show("Finde den Schlüssel", &none)
    );
    assert_eq!(show("{count} keys", &german), show("{count} keys", &none));
}

/// A folder that is gone afterwards.
struct Temp(path::PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn fonts_of_a_project_appear_while_it_runs() {
    let name = format!("isotope-fonts-{}", std::process::id());
    let temp = Temp(std::env::temp_dir().join(name));
    fs::create_dir_all(temp.0.join("fonts")).unwrap();
    fs::write(temp.0.join("fonts/broken.ttf"), "no font").unwrap();
    fs::write(temp.0.join("fonts/first.ttf"), SANS).unwrap();
    let importers = modules::assemble(&[&FontModule]).unwrap().take().unwrap();
    let folder = Folder::open(&temp.0).unwrap();
    let mut assets = Assets::new(vec![Box::new(folder)], importers, None);
    assets.watch().unwrap();
    let mut ui = Ui::new();
    let mut fonts = Fonts::new(&assets);
    fonts.refresh(&mut ui);
    assert!(ui.face("first").is_some() && ui.face("broken").is_none());
    assert_eq!(ui.face("bold"), Some(Face::BOLD));

    fs::write(temp.0.join("fonts/second.ttf"), SANS).unwrap();
    let start = Instant::now();
    while ui.face("second").is_none() {
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(20));
        fonts.refresh(&mut ui);
    }
    assert!(ui.face("first").is_some());
}
