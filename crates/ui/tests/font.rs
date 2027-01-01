// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Fonts of a project, through the asset system.

use assets::{Asset, Assets, Embedded};
use glam::Vec2;
use modules::assemble;
use std::sync::Arc;
use ui::{Face, Font, FontModule, TextStyle, Ui, import};

const SANS: &[u8] = include_bytes!("../fonts/NotoSans.ttf");
const ARABIC: &[u8] = include_bytes!("../fonts/NotoSansArabic.ttf");
/// Made with fonttools. It has 12 rules, and each turns every letter into 20.
const EXPLOSION: &[u8] = include_bytes!("explosion.ttf");

fn load(file: &'static [u8]) -> (Arc<Font>, Option<assets::Error>) {
    let files: &'static [(&str, &[u8])] = vec![(Font::NAME, file)].leak();
    let importers = assemble(&[&FontModule]).unwrap().take().unwrap();
    let assets = Assets::new(vec![Box::new(Embedded(files))], importers, None);
    let font = assets.load::<Font>(Font::NAME);
    (font.get(), font.problem())
}

fn measure(ui: &mut Ui, text: &str) -> Vec2 {
    ui.begin([1920, 1080], 1.0);
    ui.measure(text, &TextStyle::default(), 1000.0)
}

#[test]
fn a_font_of_the_project_replaces_the_engines_own() {
    let mut ui = Ui::new();
    let before = measure(&mut ui, "Hello");
    let arabic = measure(&mut ui, "سلام");

    // Letters are 1 / 2000 of the size for each unit now, and not 1 / 1000.
    let mut half = SANS.to_vec();
    let tables = usize::from(u16::from_be_bytes([half[4], half[5]]));
    let mut records = half[12..].as_chunks::<16>().0.iter().take(tables);
    let head = records.find(|record| &record[..4] == b"head").unwrap();
    let head = u32::from_be_bytes(head[8..12].try_into().unwrap()) as usize;
    half[head + 18..head + 20].copy_from_slice(&2000u16.to_be_bytes());
    let (font, problem) = load(half.leak());
    assert_eq!(problem, None);
    ui.set_font(font);
    let after = measure(&mut ui, "Hello");
    assert!((after.x - before.x / 2.0).abs() <= 1.0, "{before} {after}");
    // What it lacks still comes from the engine.
    assert_eq!(measure(&mut ui, "سلام").x, arabic.x);

    // And the other way around.
    ui.set_font(load(ARABIC).0);
    assert_eq!(measure(&mut ui, "Hello").x, before.x);
}

#[test]
fn a_project_can_bring_several_fonts() {
    let mut ui = Ui::new();
    let width = |ui: &mut Ui, name, text| {
        ui.begin([1920, 1080], 1.0);
        let face = ui.face(name)?;
        let style = TextStyle {
            face,
            ..Default::default()
        };
        Some(ui.measure(text, &style, 1000.0).x)
    };
    let normal = width(&mut ui, Face::NORMAL_NAME, "Hello").unwrap();
    let bold = width(&mut ui, Face::BOLD_NAME, "Hello").unwrap();
    assert!(bold > normal);
    assert_eq!(width(&mut ui, "title", "Hello"), None);

    // The wrong way around, to see which one is used.
    let bold_file = include_bytes!("../fonts/NotoSansBold.ttf");
    ui.set_fonts([
        ("bold".into(), load(SANS).0),
        ("title".into(), load(bold_file).0),
        ("arabic".into(), load(ARABIC).0),
    ]);
    assert_eq!(width(&mut ui, "bold", "Hello"), Some(normal));
    assert_eq!(width(&mut ui, "title", "Hello"), Some(bold));
    // What it lacks comes from the normal one.
    assert_eq!(width(&mut ui, "arabic", "Hello"), Some(normal));

    let many = (0..40).map(|i| (format!("f{i}"), load(SANS).0));
    ui.set_fonts(many);
    assert!(ui.face("f13").is_some() && ui.face("f14").is_none());
    // A style from before doesn't fail.
    let face = ui.face("f13").unwrap();
    ui.set_font(load(SANS).0);
    ui.begin([1920, 1080], 1.0);
    let style = TextStyle {
        face,
        ..Default::default()
    };
    assert_eq!(ui.measure("Hello", &style, 1000.0).x, normal);
}

#[test]
fn a_broken_font_is_reported_and_text_stays_readable() {
    let empty = vec![0; Font::MAX_FILE_BYTES + 1].leak();
    let mut ui = Ui::new();
    let own = measure(&mut ui, "Hello");
    for file in [&b""[..], b"hello", b"OTTO", &SANS[..5000], empty] {
        let (font, problem) = load(file);
        assert!(problem.is_some());
        ui.set_font(font);
        assert_eq!(measure(&mut ui, "Hello"), own);
    }
    assert!(import(empty).is_err());
}

#[test]
fn a_font_keeps_its_bytes() {
    let font = import(SANS).unwrap();
    assert!(font.encode() == SANS);
}

#[test]
fn a_font_that_multiplies_letters_draws_none_of_them() {
    let mut ui = Ui::new();
    ui.set_font(Arc::new(import(EXPLOSION).unwrap()));
    assert_eq!(measure(&mut ui, "Hello").x, 0.0);
    // Without a limit, this takes 13 seconds and 1.7 GB.
    assert_eq!(measure(&mut ui, &"Hello".repeat(1000)).x, 0.0);
    // Letters that it lacks still come from the engine.
    assert!(measure(&mut ui, "1").x > 0.0);
}
