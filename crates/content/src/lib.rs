// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The maps and textures of a game: the engine's own, built into every program
//! that needs them, and those of a project.

mod maps;

pub use maps::Maps;

const MAPS: &[(&str, &[u8])] = &[("room", include_bytes!("../maps/room.map"))];

/// The contents of one of the engine's own maps, ready for the `map_text` format.
pub fn map(name: &str) -> Option<&'static [u8]> {
    MAPS.iter().find(|(n, _)| *n == name).map(|(_, file)| *file)
}

pub fn map_names() -> impl Iterator<Item = &'static str> {
    MAPS.iter().map(|(name, _)| *name)
}

/// A square picture that repeats, as RGBA.
pub struct Texture {
    pub size: u32,
    pub rgba: Vec<u8>,
}

/// Until there are picture files, textures are drawn by code.
pub fn texture(name: &str) -> Option<Texture> {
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
        "metal" => |x, y| {
            let rivet = (x % 32 - 4).pow(2) + (y % 32 - 4).pow(2) < 5;
            let base = if x % 32 < 1 || y % 32 < 1 {
                -36
            } else {
                grain(x, y / 6, 8)
            };
            shade([112, 118, 126], if rivet { 40 } else { base })
        },
        _ => return None,
    };
    Some(draw(color))
}

/// Shown where a map asks for a texture that does not exist.
pub fn missing_texture() -> Texture {
    draw(|x, y| {
        if (x / 16 + y / 16) % 2 == 0 {
            [255, 0, 255]
        } else {
            [0, 0, 0]
        }
    })
}

fn draw(color: fn(i32, i32) -> [i32; 3]) -> Texture {
    let size = 64;
    let rgba = (0..size * size)
        .flat_map(|i| {
            let [r, g, b] = color(i % size, i / size).map(|c| c.clamp(0, 255) as u8);
            [r, g, b, 255]
        })
        .collect();
    Texture {
        size: size as u32,
        rgba,
    }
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
