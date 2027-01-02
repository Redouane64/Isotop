// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes materials, and what is special about their surfaces, from text files.
//! `docs/materials.md` describes them.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use assets::{Importer, Importers, Material, Mistake, Surface};
use modules::{Module, Provides, RegisterError, Registry};
use project::{Checked, Rule, SettingsFile, number_within};
use serde::de::Error;
use serde::{Deserialize, Deserializer};

pub struct MaterialModule;

impl Module for MaterialModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "material_toml",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Choice("importer")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let importers = registry.slot::<Importers>();
        importers.add(Importer::new("material", 2, &["toml"], import))?;
        Ok(importers.add(Importer::new("surface", 1, &["toml"], import_surface))?)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MaterialFile {
    texture: Checked<NameRule>,
    scale: Option<Scale>,
    #[serde(default)]
    transparency: Transparency,
    scroll: Option<[Speed; 2]>,
    glow: Option<Glow>,
    light: Option<Light>,
    surface: Option<Checked<NameRule>>,
}

impl SettingsFile for MaterialFile {
    const FILE: &str = "material";
    const REQUIRED: &[(&str, &str)] = &[("texture", NameRule::EXPECTED)];
}

struct NameRule;

impl Rule for NameRule {
    const EXPECTED: &str = "a name of up to 64 letters, digits, - and _, such as \"glass\"";

    fn allows(text: &str) -> bool {
        Material::is_name(text)
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Transparency {
    #[default]
    None,
    CutOut,
    Blended,
}

struct Scale(f32);
struct Speed(f32);
struct Glow(f32);
struct Light(f32);

impl<'de> Deserialize<'de> for Scale {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        within(deserializer, Material::SCALE).map(Self)
    }
}

impl<'de> Deserialize<'de> for Speed {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        within(deserializer, Material::SCROLL).map(Self)
    }
}

impl<'de> Deserialize<'de> for Glow {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        within(deserializer, Material::GLOW).map(Self)
    }
}

impl<'de> Deserialize<'de> for Light {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        within(deserializer, Material::LIGHT).map(Self)
    }
}

fn within<'de, D: Deserializer<'de>>(
    deserializer: D,
    range: RangeInclusive<f32>,
) -> Result<f32, D::Error> {
    let range = f64::from(*range.start())..=f64::from(*range.end());
    number_within(deserializer, range).map(|n| n as f32)
}

pub fn import(file: &[u8]) -> Result<Material, Mistake> {
    let read: MaterialFile = parse(file)?;
    let plain = Material::plain(&read.texture);
    let glow = read.glow.map_or(plain.glow, |glow| glow.0);
    Ok(Material {
        scale: read.scale.map_or(plain.scale, |scale| scale.0),
        transparency: match read.transparency {
            Transparency::None => assets::Transparency::None,
            Transparency::CutOut => assets::Transparency::CutOut,
            Transparency::Blended => assets::Transparency::Blended,
        },
        scroll: read.scroll.map_or(plain.scroll, |both| both.map(|n| n.0)),
        glow,
        light: read.light.map_or(glow, |light| light.0),
        surface: read.surface.map(|surface| surface.to_string()),
        ..plain
    })
}

fn parse<S: SettingsFile>(file: &[u8]) -> Result<S, Mistake> {
    project::parse(file).map_err(|error| Mistake {
        line: error.line,
        message: error.message,
        fix: error.fix,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SurfaceFile {
    #[serde(default)]
    sounds: Sounds,
}

impl SettingsFile for SurfaceFile {
    const FILE: &str = "surface";
    const REQUIRED: &[(&str, &str)] = &[];
}

#[derive(Default)]
struct Sounds(BTreeMap<String, String>);

impl<'de> Deserialize<'de> for Sounds {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let sounds = BTreeMap::<Checked<SoundRule>, Checked<SoundRule>>::deserialize(deserializer)?;
        if sounds.len() > Surface::MAX_SOUNDS {
            let max = Surface::MAX_SOUNDS;
            let message = format!("there are more than {max} sounds, expected at most {max}");
            return Err(D::Error::custom(message));
        }
        let names = sounds.into_iter();
        let names = names.map(|(usual, here)| (usual.to_string(), here.to_string()));
        Ok(Self(names.collect()))
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct SoundRule;

impl Rule for SoundRule {
    const EXPECTED: &str = "the name of a sound: up to 32 small letters, digits, - and _ that \
        start with a letter or digit, such as \"footstep\"";

    fn allows(text: &str) -> bool {
        Surface::is_sound(text)
    }
}

pub fn import_surface(file: &[u8]) -> Result<Surface, Mistake> {
    let read: SurfaceFile = parse(file)?;
    Ok(Surface {
        sounds: read.sounds.0,
    })
}
