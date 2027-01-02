// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Pictures, engine files and the names of assets.

use crate::{Shape, Target};
use assets::{Asset, Assets, Embedded, Importer, Importers, Material, Name, Surface, Texture};
use png::{BitDepth, ColorType, Encoder};
use std::path::{Component, Path};
use std::time::Duration;

const MIB: usize = 1 << 20;

pub const PNG: Target = Target {
    name: "png",
    readers: &["texture_png::import"],
    shape: Shape::Packet,
    seeds: || {
        let mut seeds = Vec::new();
        for (color, depth, row) in [
            (ColorType::Rgba, BitDepth::Eight, 4 * 9),
            (ColorType::Rgb, BitDepth::Sixteen, 6 * 9),
            (ColorType::GrayscaleAlpha, BitDepth::Eight, 2 * 9),
            (ColorType::Grayscale, BitDepth::One, 2),
            (ColorType::Indexed, BitDepth::Two, 3),
        ] {
            let mut file = Vec::new();
            let mut encoder = Encoder::new(&mut file, 9, 5);
            encoder.set_color(color);
            encoder.set_depth(depth);
            if color == ColorType::Indexed {
                encoder.set_palette([9; 12].as_slice());
                encoder.set_trns([0, 100].as_slice());
            }
            if color == ColorType::Rgba {
                encoder.set_animated(2, 0).unwrap();
            }
            let pixels: Vec<u8> = (0..row * 5).map(|i| i as u8).collect();
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&pixels).unwrap();
            if color == ColorType::Rgba {
                writer.write_image_data(&pixels).unwrap();
            }
            writer.finish().unwrap();
            seeds.push(file);
        }
        seeds
    },
    max_len: 4096,
    // The largest picture that is reduced, its RGBA copy, and what the decoder may
    // use itself.
    max_memory: 2 * 64 * MIB + Texture::MAX_FILE_BYTES,
    max_time: Duration::from_secs(5),
    run: |input| {
        let mut input = input.to_vec();
        repair_checksums(&mut input);
        let Ok(texture) = texture_png::import(&input) else {
            return false;
        };
        assert_eq!(Texture::decode(&texture.encode()), Ok(texture));
        true
    },
};

pub const JPEG: Target = Target {
    name: "jpeg",
    readers: &["texture_jpeg::import"],
    shape: Shape::Packet,
    seeds: || {
        let files: [&[u8]; 6] = [
            include_bytes!("../../../texture_jpeg/tests/files/color.jpg"),
            include_bytes!("../../../texture_jpeg/tests/files/restarts.jpg"),
            include_bytes!("../../../texture_jpeg/tests/files/progressive.jpg"),
            include_bytes!("../../../texture_jpeg/tests/files/gray.jpg"),
            include_bytes!("../../../texture_jpeg/tests/files/gray-progressive.jpg"),
            include_bytes!("../../../texture_jpeg/tests/files/print.jpg"),
        ];
        files.map(Vec::from).into()
    },
    max_len: 4096,
    // The largest picture as RGBA and its copy, and the numbers that a progressive
    // one collects: two bytes for each of the four values of a pixel.
    max_memory: 2 * 64 * MIB + 2 * 64 * MIB + 32 * MIB,
    max_time: Duration::from_secs(5),
    run: |input| {
        let Ok(texture) = texture_jpeg::import(input) else {
            return false;
        };
        assert_eq!(Texture::decode(&texture.encode()), Ok(texture));
        true
    },
};

/// Otherwise nearly every damaged picture would be refused for its checksums.
fn repair_checksums(file: &mut [u8]) {
    let mut at = 8;
    while let Some(&[a, b, c, d]) = file.get(at..).and_then(|rest| rest.first_chunk()) {
        let end = at + 8 + u32::from_be_bytes([a, b, c, d]) as usize;
        let Some(chunk) = file.get(at + 4..end) else {
            return;
        };
        let sum = !chunk.iter().fold(!0u32, |sum, byte| {
            (0..8).fold(sum ^ u32::from(*byte), |sum, _| {
                (sum >> 1) ^ (0xEDB8_8320 * (sum & 1))
            })
        });
        let Some(place) = file.get_mut(end..end + 4) else {
            return;
        };
        place.copy_from_slice(&sum.to_be_bytes());
        at = end + 4;
    }
}

fn picture() -> Texture {
    Texture::new(3, 2, (0..24).collect()).unwrap()
}

/// What a texture's engine file holds, without the header.
pub const TEXTURE: Target = Target {
    name: "texture",
    readers: &["assets::texture::Texture::decode"],
    shape: Shape::Packet,
    seeds: || vec![picture().encode()],
    max_len: 4096,
    max_memory: MIB,
    max_time: Duration::from_secs(3),
    run: |input| {
        let texture = Texture::decode(input);
        if let Ok(texture) = &texture {
            assert_eq!(texture.encode(), input);
        }
        texture.is_ok()
    },
};

const FULL_MATERIAL: &str = "# Every setting.
texture = \"water-1\"
scale = 2.5
transparency = \"blended\"
scroll = [ 0.25 , -1 ]
glow = 0.5
light = 20
surface = 'water'
";

pub const MATERIAL_FILE: Target = Target {
    name: "material_file",
    readers: &["material_toml::import"],
    shape: Shape::Text(&[
        "=",
        "[",
        "]",
        "texture",
        "scale",
        "glow",
        "light",
        "\"none\"",
        "\"cut-out\"",
        "nan",
        "-inf",
        "0.125",
        "16.000001",
        "1e400",
        "\"\"",
        "\"../a\"",
        "\"é\"",
        "\"\\u001B\"",
        "true",
        "{a={a={a={a=",
    ]),
    seeds: || vec![FULL_MATERIAL.into(), "texture = 'a'".into()],
    max_len: Material::MAX_FILE_BYTES + 100,
    max_memory: 64 * MIB,
    max_time: Duration::from_secs(10),
    run: |input| match material_toml::import(input) {
        // Reading it back checks every value.
        Ok(material) => {
            assert_eq!(Material::decode(&material.encode()), Ok(material));
            true
        }
        Err(mistake) => {
            let lines = input.split(|b| *b == b'\n').count();
            assert!(mistake.line.is_none_or(|line| (1..=lines).contains(&line)));
            assert!(!mistake.message.is_empty() && mistake.message.len() < 4000);
            assert!(!mistake.message.contains(char::is_control));
            false
        }
    },
};

/// What a material's engine file holds, without the header.
pub const MATERIAL: Target = Target {
    name: "material",
    readers: &["assets::material::Material::decode"],
    shape: Shape::Packet,
    seeds: || {
        let full = material_toml::import(FULL_MATERIAL.as_bytes()).unwrap();
        vec![full.encode(), Material::plain("a").encode()]
    },
    max_len: 4096,
    max_memory: MIB,
    max_time: Duration::from_secs(3),
    run: |input| {
        let Ok(material) = Material::decode(input) else {
            return false;
        };
        assert!(Material::is_name(&material.texture));
        assert!(material.surface.as_deref().is_none_or(Material::is_name));
        assert!((0.125..=16.0).contains(&material.scale));
        assert!((0.0..=1.0).contains(&material.glow));
        assert!((0.0..=1000.0).contains(&material.light));
        assert!(material.scroll.iter().all(|speed| speed.abs() <= 16.0));
        assert_eq!(material.encode(), input);
        true
    },
};

const FULL_SURFACE: &str = "[sounds]
footstep = \"footstep-metal\"
'bullet_1' = 'clang'
";

pub const SURFACE_FILE: Target = Target {
    name: "surface_file",
    readers: &["material_toml::import_surface"],
    shape: Shape::Text(&[
        "=",
        "[",
        "]",
        ".",
        "sounds",
        "[sounds]",
        "sounds = {a = \"b\"}",
        "footstep",
        "\"\"",
        "\"-a\"",
        "\"A\"",
        "\"../a\"",
        "\"\\u001B\"",
        "true",
        "{a={a={a={a=",
    ]),
    seeds: || vec![FULL_SURFACE.into(), "".into()],
    max_len: Surface::MAX_FILE_BYTES + 100,
    max_memory: 64 * MIB,
    max_time: Duration::from_secs(10),
    run: |input| match material_toml::import_surface(input) {
        // Reading it back checks every name.
        Ok(surface) => {
            assert_eq!(Surface::decode(&surface.encode()), Ok(surface));
            true
        }
        Err(mistake) => {
            let lines = input.split(|b| *b == b'\n').count();
            assert!(mistake.line.is_none_or(|line| (1..=lines).contains(&line)));
            assert!(!mistake.message.is_empty() && mistake.message.len() < 4000);
            assert!(!mistake.message.contains(char::is_control));
            false
        }
    },
};

/// What a surface's engine file holds, without the header.
pub const SURFACE: Target = Target {
    name: "surface",
    readers: &["assets::surface::Surface::decode"],
    shape: Shape::Packet,
    seeds: || {
        let full = material_toml::import_surface(FULL_SURFACE.as_bytes()).unwrap();
        vec![full.encode(), Vec::new()]
    },
    max_len: 8192,
    max_memory: MIB,
    max_time: Duration::from_secs(3),
    run: |input| {
        let Ok(surface) = Surface::decode(input) else {
            return false;
        };
        assert!(surface.sounds.len() <= Surface::MAX_SOUNDS);
        let mut names = surface
            .sounds
            .iter()
            .flat_map(|(usual, here)| [usual, here]);
        assert!(names.all(|name| world::is_name(name, world::Sound::MAX_NAME)));
        assert_eq!(surface.encode(), input);
        true
    },
};

const FILE: &str = "textures/a.png";

/// A whole file that says it is an engine file, as a source hands it over.
pub const ENGINE_FILE: Target = Target {
    name: "engine_file",
    readers: &[
        "assets::engine_file::read",
        "assets::engine_file::is_engine_file",
    ],
    shape: Shape::Packet,
    seeds: || {
        let mut importers = Importers::default();
        let importer = Importer::new("fuzz", 1, &["png"], |_| Ok(picture()));
        importers.add(importer).unwrap();
        let source = Embedded(&[(FILE, b"")]);
        let assets = Assets::new(vec![Box::new(source)], importers, None);
        vec![assets.engine_file::<Texture>(FILE).unwrap()]
    },
    max_len: 4096,
    max_memory: MIB,
    max_time: Duration::from_secs(3),
    run: |input| {
        struct Given(Vec<u8>);
        impl assets::Source for Given {
            fn read(&self, _: &Name, _: usize) -> Result<Vec<u8>, assets::Error> {
                Ok(self.0.clone())
            }
            fn stamp(&self, _: &Name) -> Option<assets::Stamp> {
                None
            }
        }
        let source = Box::new(Given(input.into()));
        let assets = Assets::new(vec![source], Importers::default(), None);
        let file = assets.engine_file::<Texture>(FILE);
        assert!(file.as_ref().is_ok_and(|file| file == input) || file.is_err());
        file.is_ok()
    },
};

/// Maps name their textures.
pub const NAME: Target = Target {
    name: "asset_name",
    readers: &[],
    shape: Shape::Packet,
    seeds: || {
        [
            "textures/brick wall.png",
            "a/b/c.d.e",
            "sounds/\u{e9}.ogg",
            "aux1/con-1",
        ]
        .map(Vec::from)
        .into()
    },
    max_len: 300,
    max_memory: MIB,
    max_time: Duration::from_secs(3),
    run: |input| {
        let Ok(text) = std::str::from_utf8(input) else {
            return false;
        };
        let Ok(name) = Name::new(text) else {
            return false;
        };
        assert_eq!(name.as_str(), text);
        // The system must see the same folders in it, and nothing else.
        let parts = Path::new(text).components().map(|part| match part {
            Component::Normal(part) => part.to_str().unwrap(),
            other => panic!("{other:?} in {text:?}"),
        });
        assert!(parts.eq(text.split('/')));
        assert!(!text.contains(['\\', ':']) && !text.contains(char::is_control));
        true
    },
};
