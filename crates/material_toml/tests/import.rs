// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use assets::{Asset, Material, Mistake, Transparency};
use material_toml::import;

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
