// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use assets::Texture;
use png::{BitDepth, ColorType, Encoder};
use texture_png::import;

fn png(size: (u32, u32), color: ColorType, depth: BitDepth, data: &[u8]) -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder = Encoder::new(&mut file, size.0, size.1);
    encoder.set_color(color);
    encoder.set_depth(depth);
    if color == ColorType::Indexed {
        encoder.set_palette(vec![1, 2, 3, 4, 5, 6]);
        encoder.set_trns(vec![255, 7]);
    }
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(data).unwrap();
    writer.finish().unwrap();
    file
}

#[test]
fn every_kind_of_png_becomes_rgba() {
    use BitDepth::*;
    use ColorType::*;
    let cases: [(ColorType, BitDepth, &[u8], [u8; 8]); 8] = [
        (
            Rgba,
            Eight,
            &[1, 2, 3, 4, 5, 6, 7, 8],
            [1, 2, 3, 4, 5, 6, 7, 8],
        ),
        (
            Rgb,
            Eight,
            &[1, 2, 3, 4, 5, 6],
            [1, 2, 3, 255, 4, 5, 6, 255],
        ),
        (
            GrayscaleAlpha,
            Eight,
            &[1, 2, 3, 4],
            [1, 1, 1, 2, 3, 3, 3, 4],
        ),
        (Grayscale, Eight, &[1, 2], [1, 1, 1, 255, 2, 2, 2, 255]),
        (
            Grayscale,
            One,
            &[0b0100_0000],
            [0, 0, 0, 255, 255, 255, 255, 255],
        ),
        (
            Grayscale,
            Sixteen,
            &[1, 9, 2, 9],
            [1, 1, 1, 255, 2, 2, 2, 255],
        ),
        (Indexed, Eight, &[1, 0], [4, 5, 6, 7, 1, 2, 3, 255]),
        (Indexed, Two, &[0b0100_0000], [4, 5, 6, 7, 1, 2, 3, 255]),
    ];
    for (color, depth, data, rgba) in cases {
        let texture = import(&png((2, 1), color, depth, data)).unwrap();
        let expected = Texture::new(2, 1, rgba.into()).unwrap();
        assert_eq!(texture, expected, "{color:?} {depth:?}");
    }
}

#[test]
fn pictures_above_2048_are_reduced_and_above_4096_refused() {
    let gray = |width: u32, height: u32| {
        let data = vec![0; (width * height) as usize];
        import(&png(
            (width, height),
            ColorType::Grayscale,
            BitDepth::Eight,
            &data,
        ))
    };
    let largest = gray(2048, 2048).unwrap();
    assert_eq!(
        (largest.width, largest.height, largest.reduced_from),
        (2048, 2048, None)
    );
    let reduced = gray(4096, 2048).unwrap();
    assert_eq!((reduced.width, reduced.height), (2048, 1024));
    assert_eq!(reduced.reduced_from, Some((4096, 2048)));
    for (width, height) in [(4097, 1), (1, 4097)] {
        let error = gray(width, height).unwrap_err();
        assert!(error.message.contains("4096 x 4096"), "{error}");
        assert!(error.fix.unwrap().contains("2048"));
    }
}

#[test]
fn damaged_files_are_refused() {
    let good = png((2, 1), ColorType::Rgb, BitDepth::Eight, &[1, 2, 3, 4, 5, 6]);
    assert!(import(b"GIF89a").is_err());
    // The last chunk only says that the file ends.
    for end in 0..good.len() - 12 {
        assert!(import(&good[..end]).is_err(), "{end} bytes");
    }
    let mut changed = good.clone();
    changed[43] ^= 1; // in the pixels
    assert!(import(&changed).is_err());
}

/// The decoder itself would panic on the uneven one.
#[test]
fn a_palette_of_a_wrong_size_is_refused() {
    let with_palette = |bytes: usize| {
        let mut file = Vec::new();
        let mut encoder = Encoder::new(&mut file, 1, 1);
        encoder.set_color(ColorType::Indexed);
        encoder.set_palette(vec![9; bytes]);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[0]).unwrap();
        writer.finish().unwrap();
        import(&file)
    };
    assert!(with_palette(3 * 256).is_ok());
    assert_eq!(
        with_palette(5).unwrap_err().message,
        "has a damaged palette"
    );
    assert!(with_palette(3 * 257).is_err());
}
