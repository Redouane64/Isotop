// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use assets::{Asset, Material, Mistake, Surface, Transparency};
use material_toml::{import, import_surface};

#[test]
fn every_setting_is_read_and_all_but_the_texture_can_be_left_out() {
    let file = b"texture = \"water-1\"\nscale = 2\ntransparency = \"blended\"\n\
        scroll = [0.25, -1]\nglow = 0.5\nlight = 20\nsurface = \"water\"";
    let water = Material {
        texture: "water-1".into(),
        scale: 2.0,
        transparency: Transparency::Blended,
        scroll: [0.25, -1.0],
        glow: 0.5,
        light: 20.0,
        surface: Some("water".into()),
    };
    assert_eq!(Material::decode(&water.encode()).as_ref(), Ok(&water));
    assert_eq!(import(file), Ok(water));
    assert_eq!(import(b"texture = 'wall'"), Ok(Material::plain("wall")));
    let fence = import(b"transparency = 'cut-out'\ntexture = 'a'").unwrap();
    assert_eq!(fence.transparency, Transparency::CutOut);
    let lamp = import(b"texture = 'a'\nglow = 0.5").unwrap();
    assert_eq!(lamp.light, 0.5, "what glows also lights up other things");
}

#[test]
fn mistakes_name_the_line_and_a_fix() {
    for (text, line, message, fix) in [
        ("glow = 2", 2, "2.0", "write a number from 0 to 1"),
        ("light = -1", 2, "-1.0", "write a number from 0 to 1000"),
        ("scale = 0.1", 2, "0.1", "write a number from 0.125 to 16"),
        ("scale = nan", 2, "NaN", "write a number from 0.125 to 16"),
        (
            "scale = 'big'",
            2,
            "\"big\"",
            "write a number from 0.125 to 16",
        ),
        (
            "\nscroll = [0,\n 99]",
            4,
            "99.0",
            "write a number from -16 to 16",
        ),
        ("scroll = [1]", 2, "length 1", "write an array of length 2"),
        ("glwo = 1", 2, "`glwo`", "`glow`"),
        ("transparency = 'half'", 2, "`half`", "`cut-out`"),
        ("surface = 'soft wood'", 2, "\"soft wood\"", "write a name"),
        ("glow = 0\nglow = 0", 3, "duplicate", ""),
    ] {
        let file = format!("texture = 'a'\n{text}");
        let mistake: Mistake = import(file.as_bytes()).unwrap_err();
        assert_eq!(mistake.line, Some(line), "{text}: {mistake}");
        assert!(mistake.message.contains(message), "{text}: {mistake}");
        assert!(
            mistake.fix.unwrap_or_default().contains(fix),
            "{text}: {}",
            mistake.message
        );
    }
    let missing = import(b"glow = 1").unwrap_err();
    assert!(missing.fix.unwrap().starts_with("add texture: a name"));
    assert!(import(b"texture = '../secret'").is_err());
}

#[test]
fn a_surface_has_other_sounds() {
    let file = b"[sounds]\nfootstep = 'footstep-metal'\n\"2_hit\" = 'clang'";
    let metal = import_surface(file).unwrap();
    let names = metal.sounds.iter().map(|(a, b)| (a.as_str(), b.as_str()));
    let expected = [("2_hit", "clang"), ("footstep", "footstep-metal")];
    assert!(names.eq(expected), "{metal:?}");
    assert_eq!(Surface::decode(&metal.encode()), Ok(metal));
    for empty in [&b""[..], b"[sounds]"] {
        assert_eq!(import_surface(empty), Ok(Surface::default()));
    }
    assert_eq!(Surface::decode(&[]), Ok(Surface::default()));
}

#[test]
fn mistakes_in_a_surface_name_the_line_and_a_fix() {
    let long = format!("[sounds]\na = '{}'", "a".repeat(33));
    let many: Vec<String> = (0..65).map(|i| format!("a{i} = 'b'")).collect();
    let many = |count| format!("\n[sounds]\n{}", many[..count].join("\n"));
    assert_eq!(
        import_surface(many(64).as_bytes()).unwrap().sounds.len(),
        64
    );
    for (text, line, message, fix) in [
        ("sound = 1", 1, "`sound`", "`sounds`"),
        ("[sounds]\na = 3", 2, "3", "write the name of a sound"),
        ("[sounds]\na = '../b'", 2, "../b", "such as \"footstep\""),
        ("[sounds]\nA = 'b'", 2, "\"A\"", "small letters"),
        ("[sounds]\na = 'b'\na = 'c'", 3, "duplicate", ""),
        (&long, 2, "aaa", "32"),
        (&many(65), 2, "more than 64", "at most 64"),
    ] {
        let mistake = import_surface(text.as_bytes()).unwrap_err();
        assert_eq!(mistake.line, Some(line), "{text}: {mistake}");
        assert!(mistake.message.contains(message), "{text}: {mistake}");
        let found = mistake.fix.unwrap_or_default();
        assert!(found.contains(fix), "{text}: {found}");
    }
}
