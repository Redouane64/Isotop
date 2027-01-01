// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use assets::{Importers, Texture};
use texture_jpeg::{JpegModule, import};

const COLOR: &[u8] = include_bytes!("files/color.jpg");
const RESTARTS: &[u8] = include_bytes!("files/restarts.jpg");
const PROGRESSIVE: &[u8] = include_bytes!("files/progressive.jpg");
const GRAY: &[u8] = include_bytes!("files/gray.jpg");
const GRAY_PROGRESSIVE: &[u8] = include_bytes!("files/gray-progressive.jpg");
const PRINT: &[u8] = include_bytes!("files/print.jpg");
const ALL: [&[u8]; 6] = [COLOR, RESTARTS, PROGRESSIVE, GRAY, GRAY_PROGRESSIVE, PRINT];

/// Where the frame header is, which has the size: its marker is FF C0 or FF C2.
fn frame(file: &[u8]) -> usize {
    let found = |pair: &[u8]| pair[0] == 0xFF && matches!(pair[1], 0xC0 | 0xC2);
    file.windows(2).position(found).unwrap()
}

fn with_size(file: &[u8], width: u16, height: u16) -> Vec<u8> {
    let mut file = file.to_vec();
    let at = frame(&file) + 5;
    file[at..at + 2].copy_from_slice(&height.to_be_bytes());
    file[at + 2..at + 4].copy_from_slice(&width.to_be_bytes());
    file
}

/// The colors at the left and the right edge, in the middle row.
fn check(file: &[u8], left: [u8; 3], right: [u8; 3]) {
    let texture = import(file).unwrap();
    assert_eq!((texture.width, texture.height), (17, 9));
    for (x, expected) in [(0, left), (5, left), (12, right), (16, right)] {
        let at = (4 * 17 + x) * 4;
        let color: [u8; 4] = texture.rgba[at..at + 4].try_into().unwrap();
        let close = |(a, b): (&u8, &u8)| a.abs_diff(*b) <= 6;
        assert!(
            color.iter().zip(&expected).all(close),
            "{color:?} at {x} is not {expected:?}"
        );
        assert_eq!(color[3], 255);
    }
}

#[test]
fn every_kind_of_jpeg_becomes_rgba() {
    let (red, blue) = ([200, 30, 20], [20, 40, 210]);
    check(COLOR, red, blue);
    check(RESTARTS, red, blue);
    check(PROGRESSIVE, red, blue);
    check(GRAY, [30; 3], [220; 3]);
    check(GRAY_PROGRESSIVE, [30; 3], [220; 3]);
    // The same colors in ink, with a fifth of black.
    check(PRINT, [204, 0, 0], [0, 0, 204]);
}

/// Anything may follow the marker of a comment, a profile or a camera's notes.
#[test]
fn what_is_not_the_picture_is_ignored() {
    for marker in [0xE1, 0xE2, 0xED, 0xFE] {
        for text in [
            &b"Exif\0\0rubbish"[..],
            b"ICC_PROFILE\0\x01\x01rubbish",
            b"",
        ] {
            let length = (text.len() as u16 + 2).to_be_bytes();
            let more = [&[0xFF, marker][..], &length, text].concat();
            let file = [&COLOR[..2], &more, &COLOR[2..]].concat();
            assert_eq!(import(&file), import(COLOR), "{marker:X} {text:?}");
        }
    }
}

#[test]
fn damaged_files_are_refused() {
    assert!(import(b"").is_err());
    assert!(import(b"GIF89a").is_err());
    for file in ALL {
        // The last two bytes only say that the file ends.
        for end in 0..file.len() - 2 {
            assert!(import(&file[..end]).is_err(), "{end} bytes");
        }
        for at in 0..file.len() {
            for change in [0x01, 0x10, 0xFF] {
                let mut changed = file.to_vec();
                changed[at] ^= change;
                let _ = import(&changed); // It can still be a picture.
            }
        }
    }
}

#[test]
fn sizes_are_checked_before_there_is_room_for_them() {
    for file in ALL {
        for (width, height) in [(4097, 1), (1, 4097), (20_000, 20_000), (65_535, 65_535)] {
            let error = import(&with_size(file, width, height)).unwrap_err();
            assert!(error.message.contains("4096 x 4096"), "{error}");
            assert!(error.fix.unwrap().contains("2048"));
        }
        assert!(import(&with_size(file, 0, 9)).is_err());
        assert!(import(&with_size(file, 17, 0)).is_err());
        // More pixels than the file has.
        let error = import(&with_size(file, 4096, 4096)).unwrap_err();
        assert!(error.message.contains("not a valid JPEG"), "{error}");
    }
}

/// Each step costs time for the whole picture.
#[test]
fn a_file_with_very_many_steps_is_refused() {
    let scan = GRAY_PROGRESSIVE.windows(2).rposition(|w| w == [0xFF, 0xDA]);
    let end = GRAY_PROGRESSIVE.len() - 2;
    let (start, last) = GRAY_PROGRESSIVE[..end].split_at(scan.unwrap());
    let with_steps = |times| import(&[start, &last.repeat(times), &[0xFF, 0xD9]].concat());
    assert!(with_steps(1).is_ok());
    assert!(with_steps(1000).is_err());
}

#[test]
fn rare_kinds_are_refused_with_a_fix() {
    let mut file = COLOR.to_vec();
    let at = frame(&file) + 1;
    file[at] = 0xC9; // arithmetic coding
    let error = import(&file).unwrap_err();
    assert!(error.message.contains("rare kind"), "{error}");
    assert!(error.fix.unwrap().contains("PNG"));
}

/// A triangle with the picture, as another program would write it.
#[test]
fn models_can_contain_them() {
    let corners = [[0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let corners: Vec<u8> = corners
        .iter()
        .flatten()
        .flat_map(|n| n.to_le_bytes())
        .collect();
    let mut data = [&corners, PROGRESSIVE].concat();
    data.resize(data.len().next_multiple_of(4), 0);
    let mut json = format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
        "nodes":[{{"mesh":0}}],
        "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}},"material":0}}]}}],
        "materials":[{{"pbrMetallicRoughness":{{"baseColorTexture":{{"index":0}}}}}}],
        "textures":[{{"source":0}}],
        "images":[{{"bufferView":1,"mimeType":"image/jpeg"}}],
        "accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3",
            "min":[0,0,0],"max":[1,1,0]}}],
        "bufferViews":[{{"buffer":0,"byteLength":36}},
            {{"buffer":0,"byteOffset":36,"byteLength":{}}}],
        "buffers":[{{"byteLength":{}}}]}}"#,
        PROGRESSIVE.len(),
        data.len()
    );
    json.extend(vec![' '; json.len().next_multiple_of(4) - json.len()]);
    let length = |bytes: usize| (bytes as u32).to_le_bytes();
    let file = [
        b"glTF",
        &2u32.to_le_bytes()[..],
        &length(28 + json.len() + data.len()),
        &length(json.len()),
        b"JSON",
        json.as_bytes(),
        &length(data.len()),
        b"BIN\0",
        &data,
    ]
    .concat();
    let mut registry = modules::assemble(&[&JpegModule]).unwrap();
    let model = model_gltf::import(&file, &registry.take().unwrap()).unwrap();
    assert_eq!(model.textures, [import(PROGRESSIVE).unwrap()]);
}

#[test]
fn both_endings_are_read() {
    let mut registry = modules::assemble(&[&JpegModule]).unwrap();
    let importers: Importers = registry.take().unwrap();
    for ending in ["jpg", "jpeg"] {
        let texture: Texture = importers.import(ending, GRAY).unwrap().unwrap();
        assert_eq!(texture.width, 17);
    }
}
