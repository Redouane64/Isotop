// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::sync::Arc;

use assets::{Asset, Assets, Error, Handle, Material, Texture, Transparency};

/// Something that a map or the game names: a file of the project, or else the engine's own.
pub struct Found<T> {
    name: String,
    newest: Arc<T>,
    /// The file, and which version of it `newest` is.
    file: Option<(Handle<T>, u64)>,
}

impl<T: Asset> Found<T> {
    /// `own` is the engine's, for as long as the project has no such file.
    pub fn new(assets: &Assets, name: String, own: Option<T>) -> Self {
        let file = match own {
            Some(own) => assets.load_or(&name, own),
            None => assets.load(&name),
        };
        let mut seen = 0;
        Self {
            name,
            newest: file.changed(&mut seen).unwrap_or_else(|| file.get()),
            file: Some((file, seen)),
        }
    }

    /// One that no file can replace.
    fn without_file(name: String, own: T) -> Self {
        Self {
            name,
            newest: Arc::new(own),
            file: None,
        }
    }

    /// Of the file, whether there is one or not.
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn get(&self) -> &Arc<T> {
        &self.newest
    }

    /// Follows the file, also when it appears or is deleted. Returns whether that
    /// changed anything since the last call.
    pub fn refresh(&mut self) -> bool {
        let newer = self
            .file
            .as_mut()
            .and_then(|(file, seen)| file.changed(seen));
        newer.map(|newer| self.newest = newer).is_some()
    }

    /// The file, and what is wrong with it.
    pub fn problem(&self) -> Option<(&str, Error)> {
        let (file, _) = self.file.as_ref()?;
        Some((&self.name, file.problem()?))
    }
}

/// How strongly the engine's own lamp shines: one of a square metre lights a floor
/// 3 metres below it as it is.
const LAMP_LIGHT: f32 = 30.0;

/// What `texture NAME` in a map means: the material `NAME`, or if there is none,
/// the texture `NAME` as it is.
pub fn material(assets: &Assets, name: &str) -> Found<Material> {
    let is_lamp = name == "lamp";
    // Only the engine's own picture of water is see-through. A picture that a project
    // brings under this name is as solid as any other, unless a material says otherwise.
    let is_own_water = name == "water" && !has_picture(assets, name);
    let plain = Material {
        surface: match name {
            "water" if !is_own_water => None,
            _ => own_surface(name).map(String::from),
        },
        glow: f32::from(u8::from(is_lamp)),
        light: if is_lamp { LAMP_LIGHT } else { 0.0 },
        transparency: match is_own_water {
            true => Transparency::Blended,
            false => Transparency::None,
        },
        ..Material::plain(name)
    };
    Found::new(assets, format!("materials/{name}.toml"), Some(plain))
}

/// Whether the project has a material or a picture with this name, so that [`material`] finds
/// something. Asking for one that is missing is no mistake, and logs nothing.
pub fn has_material(assets: &Assets, name: &str) -> bool {
    let file = assets.read(&format!("materials/{name}.toml"), 0);
    !matches!(file, Err(Error::Missing)) || has_picture(assets, name)
}

/// Whether the project has a picture with this name, readable or not.
fn has_picture(assets: &Assets, name: &str) -> bool {
    let file = assets.read(&format!("textures/{name}.png"), 0);
    !matches!(file, Err(Error::Missing))
}

/// The picture of a material.
pub fn texture(assets: &Assets, material: &Material) -> Found<Texture> {
    let name = &material.texture;
    let file = format!("textures/{name}.png");
    match name.is_empty() {
        true => Found::without_file(file, Texture::placeholder()),
        false => Found::new(assets, file, own_texture(name)),
    }
}

/// What the engine's own textures show.
fn own_surface(texture: &str) -> Option<&'static str> {
    Some(match texture {
        "bricks" | "concrete" | "tiles" => "stone",
        "planks" | "crate" => "wood",
        "metal" | "lamp" => "metal",
        "water" => "water",
        _ => return None,
    })
}

/// The names of the engine's own textures.
pub const OWN_TEXTURES: [&str; 8] = [
    "bricks", "concrete", "crate", "lamp", "metal", "planks", "tiles", "water",
];

/// How much of the engine's own water covers what is behind it, of 255.
const WATER_ALPHA: u8 = 150;

/// The engine's own textures, which are drawn by code.
fn own_texture(name: &str) -> Option<Texture> {
    let color: fn(i32, i32) -> [i32; 3] = match name {
        "bricks" => |x, y| {
            let shifted = if (y / 16) % 2 == 0 { x } else { x + 16 };
            if y % 16 < 2 || shifted % 32 < 2 {
                [92, 88, 82]
            } else {
                shade([152, 110, 84], shifted / 32 % 2 * 6 + grain(x, y, 10))
            }
        },
        "concrete" => |x, y| {
            let seam = x < 1 || y < 1;
            shade([138, 138, 134], if seam { -34 } else { grain(x, y, 14) })
        },
        "tiles" => |x, y| {
            if x % 16 < 1 || y % 16 < 1 {
                [70, 74, 78]
            } else if (x / 16 + y / 16) % 2 == 0 {
                shade([122, 130, 134], grain(x, y, 8))
            } else {
                shade([104, 112, 118], grain(x, y, 8))
            }
        },
        "planks" => |x, y| {
            if y % 16 < 1 {
                [84, 56, 28]
            } else {
                shade([164, 120, 68], y / 16 * 5 + grain(x / 8, y, 18))
            }
        },
        "crate" => |x, y| {
            let edge = x.min(y).min(63 - x).min(63 - y);
            if edge < 6 || (x - y).abs() < 5 {
                shade([132, 92, 46], grain(x, y, 12) - i32::from(edge == 5) * 30)
            } else {
                shade(
                    [186, 140, 78],
                    if y % 13 == 0 {
                        -40
                    } else {
                        grain(x / 6, y, 14)
                    },
                )
            }
        },
        "lamp" => |x, y| {
            let edge = x.min(y).min(63 - x).min(63 - y);
            match edge {
                0..3 => shade([96, 100, 106], grain(x, y, 8)),
                3..6 => [232, 226, 206],
                _ => [255, 250, 232],
            }
        },
        "metal" => |x, y| {
            let rivet = (x % 32 - 4).pow(2) + (y % 32 - 4).pow(2) < 5;
            let base = if x % 32 < 1 || y % 32 < 1 {
                -36
            } else {
                grain(x, y / 6, 8)
            };
            shade([112, 118, 126], if rivet { 40 } else { base })
        },
        // Plain, with faint ripples that go on from one copy to the next.
        "water" => |x, y| shade([44, 104, 132], ((x + y * 2) % 32 - 16).abs()),
        _ => return None,
    };
    let alpha = match name {
        "water" => WATER_ALPHA,
        _ => 255,
    };
    Some(draw(color, alpha))
}

fn draw(color: fn(i32, i32) -> [i32; 3], alpha: u8) -> Texture {
    let size = 64;
    let rgba = (0..size * size)
        .flat_map(|i| {
            let [r, g, b] = color(i % size, i / size).map(|c| c.clamp(0, 255) as u8);
            [r, g, b, alpha]
        })
        .collect();
    Texture::new(size as u32, size as u32, rgba).expect("its size is right")
}

fn shade(color: [i32; 3], by: i32) -> [i32; 3] {
    color.map(|c| c + by)
}

/// Repeatable noise from `-amount / 2` to `amount / 2`.
fn grain(x: i32, y: i32, amount: i32) -> i32 {
    let mut n = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    n = (n ^ (n >> 15)).wrapping_mul(0x2C1B_3C6D);
    ((n >> 16) % (amount as u32 + 1)) as i32 - amount / 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_own_texture_can_be_drawn() {
        assert!(OWN_TEXTURES.iter().all(|name| own_texture(name).is_some()));
    }

    #[test]
    fn only_the_water_is_see_through() {
        let assets = Assets::new(Vec::new(), assets::Importers::default(), None);
        for name in OWN_TEXTURES {
            let is_water = name == "water";
            let material = material(&assets, name);
            let blended = material.get().transparency == Transparency::Blended;
            let texture = own_texture(name).unwrap();
            let alphas = texture.rgba.chunks(4).map(|pixel| pixel[3]);
            let expected = if is_water { WATER_ALPHA } else { 255 };
            assert_eq!(
                (blended, alphas.min()),
                (is_water, Some(expected)),
                "{name}"
            );
        }
    }

    struct Files(Vec<&'static str>);

    impl assets::Source for Files {
        fn read(&self, name: &assets::Name, max: usize) -> Result<Vec<u8>, Error> {
            match self.0.contains(&name.as_str()) {
                true if max == 0 => Err("too large".to_string().into()),
                true => Ok(Vec::new()),
                false => Err(Error::Missing),
            }
        }

        fn stamp(&self, _name: &assets::Name) -> Option<assets::Stamp> {
            None
        }
    }

    #[test]
    fn water_of_a_project_without_a_material_is_a_plain_picture() {
        let with = |files| {
            let sources: Vec<Box<dyn assets::Source>> = vec![Box::new(Files(files))];
            let assets = Assets::new(sources, assets::Importers::default(), None);
            let material = material(&assets, "water");
            let material = material.get();
            (material.transparency, material.surface.clone())
        };
        let own = (Transparency::Blended, Some("water".to_string()));
        assert_eq!(with(vec![]), own);
        assert_eq!(with(vec!["textures/pond.png"]), own);
        assert_eq!(with(vec!["textures/water.png"]), (Transparency::None, None));
    }
}
