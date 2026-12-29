// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Renders on the CPU. Slow, but it needs no GPU or driver, which suits
//! automated tests and screenshots, and it keeps the renderer contract honest.

use glam::{Mat4, Vec2, Vec3, Vec4};
use modules::{Module, Provides, RegisterError, Registry};
use render_api::*;
use std::collections::HashMap;

pub const BACKEND: Backend = Backend {
    name: "soft",
    create,
};

pub struct SoftModule;

impl Module for SoftModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "render_soft",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Choice("renderer")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.slot::<Renderers>().0.push(BACKEND);
        Ok(())
    }
}
const MAX_TEXTURE: u32 = 8192;

struct Texture {
    width: i64,
    height: i64,
    rgba: Vec<u8>,
    wrap: Wrap,
}

impl Texture {
    fn texel(&self, x: i64, y: i64) -> Vec3 {
        let (x, y) = match self.wrap {
            Wrap::Repeat => (x.rem_euclid(self.width), y.rem_euclid(self.height)),
            Wrap::Clamp => (x.clamp(0, self.width - 1), y.clamp(0, self.height - 1)),
        };
        let i = ((y * self.width + x) * 4) as usize;
        Vec3::new(
            self.rgba[i].into(),
            self.rgba[i + 1].into(),
            self.rgba[i + 2].into(),
        ) / 255.0
    }

    /// Bilinear, sampling at texel centres as GPUs do.
    fn sample(&self, uv: Vec2) -> Vec3 {
        let p = uv * Vec2::new(self.width as f32, self.height as f32) - 0.5;
        let (base, t) = (p.floor(), p - p.floor());
        let (x, y) = (base.x as i64, base.y as i64);
        // Far coordinates end at the largest number.
        let (right, below) = (x.saturating_add(1), y.saturating_add(1));
        let top = self.texel(x, y).lerp(self.texel(right, y), t.x);
        let bottom = self.texel(x, below).lerp(self.texel(right, below), t.x);
        top.lerp(bottom, t.y)
    }
}

#[derive(Clone, Copy)]
struct Corner {
    clip: Vec4,
    uv: Vec2,
    light_uv: Vec2,
}

struct Soft {
    width: u32,
    height: u32,
    color: Vec<u8>,
    depth: Vec<f32>,
    meshes: HashMap<MeshId, (Vec<Vertex>, Vec<u32>)>,
    textures: HashMap<TextureId, Texture>,
    next_id: u32,
}

fn check_size(width: u32, height: u32) -> Result<usize, RenderError> {
    if width == 0 || height == 0 || width > MAX_TEXTURE || height > MAX_TEXTURE {
        return Err(RenderError::InvalidData("target size out of range"));
    }
    Ok(width as usize * height as usize)
}

fn create(target: Target) -> Result<Box<dyn Renderer>, RenderError> {
    let Target::Offscreen { width, height } = target else {
        return Err(RenderError::Unavailable("cannot draw to a window".into()));
    };
    let pixels = check_size(width, height)?;
    Ok(Box::new(Soft {
        width,
        height,
        color: vec![0; pixels * 4],
        depth: vec![1.0; pixels],
        meshes: HashMap::new(),
        textures: HashMap::new(),
        next_id: 1,
    }))
}

/// Keeps the part of a triangle in front of the near plane (z >= 0 in clip space).
fn clip_near(tri: [Corner; 3]) -> Vec<Corner> {
    let mut out = Vec::with_capacity(4);
    for i in 0..3 {
        let (a, b) = (tri[i], tri[(i + 1) % 3]);
        if a.clip.z >= 0.0 {
            out.push(a);
        }
        if (a.clip.z >= 0.0) != (b.clip.z >= 0.0) {
            let t = a.clip.z / (a.clip.z - b.clip.z);
            out.push(Corner {
                clip: a.clip.lerp(b.clip, t),
                uv: a.uv.lerp(b.uv, t),
                light_uv: a.light_uv.lerp(b.light_uv, t),
            });
        }
    }
    out
}

impl Soft {
    fn id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id - 1
    }
}

struct Raster<'a> {
    width: u32,
    height: u32,
    color: &'a mut [u8],
    depth: &'a mut [f32],
}

impl Raster<'_> {
    fn triangle(&mut self, tri: [Corner; 3], albedo: &Texture, lightmap: Option<&Texture>) {
        let size = Vec2::new(self.width as f32, self.height as f32);
        // x, y in pixels; z = depth; w = 1/w for perspective correction.
        let p = tri.map(|c| {
            let ndc = c.clip.truncate() / c.clip.w;
            let screen = Vec2::new(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5) * size;
            Vec4::new(screen.x, screen.y, ndc.z, 1.0 / c.clip.w)
        });
        let edge =
            |a: Vec4, b: Vec4, x: f32, y: f32| (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x);
        // Screen y points down, so counter-clockwise triangles have negative area.
        let area = edge(p[0], p[1], p[2].x, p[2].y);
        if area >= 0.0 {
            return;
        }
        let bound = |v: f32, max: u32| v.clamp(0.0, max as f32) as u32;
        let x0 = bound(p[0].x.min(p[1].x).min(p[2].x), self.width);
        let x1 = bound(p[0].x.max(p[1].x).max(p[2].x).ceil(), self.width);
        let y0 = bound(p[0].y.min(p[1].y).min(p[2].y), self.height);
        let y1 = bound(p[0].y.max(p[1].y).max(p[2].y).ceil(), self.height);
        for y in y0..y1 {
            for x in x0..x1 {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let k = [
                    edge(p[1], p[2], fx, fy) / area,
                    edge(p[2], p[0], fx, fy) / area,
                    edge(p[0], p[1], fx, fy) / area,
                ];
                if k.iter().any(|&k| k < 0.0) {
                    continue;
                }
                let z = k[0] * p[0].z + k[1] * p[1].z + k[2] * p[2].z;
                let i = (y * self.width + x) as usize;
                if z > 1.0 || z >= self.depth[i] {
                    continue;
                }
                self.depth[i] = z;
                let w = [k[0] * p[0].w, k[1] * p[1].w, k[2] * p[2].w];
                let sum = w[0] + w[1] + w[2];
                let mix = |f: fn(&Corner) -> Vec2| {
                    (f(&tri[0]) * w[0] + f(&tri[1]) * w[1] + f(&tri[2]) * w[2]) / sum
                };
                let mut rgb = albedo.sample(mix(|c| c.uv));
                if let Some(light) = lightmap {
                    rgb *= light.sample(mix(|c| c.light_uv));
                }
                self.color[i * 4..i * 4 + 4].copy_from_slice(&pixel(rgb));
            }
        }
    }
}

fn pixel(rgb: Vec3) -> [u8; 4] {
    let c = (rgb.clamp(Vec3::ZERO, Vec3::ONE) * 255.0).round();
    [c.x as u8, c.y as u8, c.z as u8, 255]
}

impl Renderer for Soft {
    fn info(&self) -> Info {
        Info {
            backend: BACKEND.name,
            device: "CPU".into(),
            max_texture_size: MAX_TEXTURE,
        }
    }

    fn create_mesh(&mut self, data: &MeshData) -> Result<MeshId, RenderError> {
        data.validate()?;
        let id = MeshId(self.id());
        self.meshes
            .insert(id, (data.vertices.to_vec(), data.indices.to_vec()));
        Ok(id)
    }

    fn create_texture(&mut self, data: &TextureData) -> Result<TextureId, RenderError> {
        data.validate(MAX_TEXTURE)?;
        let id = TextureId(self.id());
        self.textures.insert(
            id,
            Texture {
                width: data.width.into(),
                height: data.height.into(),
                rgba: data.rgba.to_vec(),
                wrap: data.wrap,
            },
        );
        Ok(id)
    }

    fn destroy_mesh(&mut self, id: MeshId) {
        self.meshes.remove(&id);
    }

    fn destroy_texture(&mut self, id: TextureId) {
        self.textures.remove(&id);
    }

    fn render(&mut self, frame: &Frame) -> Result<(), RenderError> {
        let clear = pixel(frame.clear.into());
        self.color.as_chunks_mut::<4>().0.fill(clear);
        self.depth.fill(1.0);

        let cam = &frame.camera;
        let aspect = self.width as f32 / self.height as f32;
        let view_proj = Mat4::perspective_rh(cam.fov_y, aspect, cam.near, cam.far) * cam.view();
        let textures = &self.textures;
        let texture = |id| textures.get(&id).ok_or(RenderError::UnknownTexture(id));
        let mut raster = Raster {
            width: self.width,
            height: self.height,
            color: &mut self.color,
            depth: &mut self.depth,
        };
        for draw in frame.draws {
            let (vertices, indices) = self
                .meshes
                .get(&draw.mesh)
                .ok_or(RenderError::UnknownMesh(draw.mesh))?;
            let (albedo, lightmap) = match draw.material {
                Material::Unlit { albedo } => (texture(albedo)?, None),
                Material::Lightmapped { albedo, lightmap } => {
                    (texture(albedo)?, Some(texture(lightmap)?))
                }
            };
            let mvp = view_proj * draw.transform;
            for tri in indices.as_chunks::<3>().0 {
                let corner = |i: u32| {
                    let v = &vertices[i as usize];
                    Corner {
                        clip: mvp * Vec3::from(v.position).extend(1.0),
                        uv: v.uv.into(),
                        light_uv: v.light_uv.into(),
                    }
                };
                let poly = clip_near([corner(tri[0]), corner(tri[1]), corner(tri[2])]);
                for i in 2..poly.len() {
                    raster.triangle([poly[0], poly[i - 1], poly[i]], albedo, lightmap);
                }
            }
        }
        Ok(())
    }

    fn present(&mut self) -> Result<(), RenderError> {
        Ok(())
    }

    fn resize(&mut self, width: u32, height: u32) -> Result<(), RenderError> {
        let pixels = check_size(width, height)?;
        (self.width, self.height) = (width, height);
        self.color = vec![0; pixels * 4];
        self.depth = vec![1.0; pixels];
        Ok(())
    }

    fn capture(&mut self) -> Result<Image, RenderError> {
        Ok(Image {
            width: self.width,
            height: self.height,
            rgba: self.color.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_texture_can_be_read_at_any_place() {
        for wrap in [Wrap::Repeat, Wrap::Clamp] {
            let texture = Texture {
                width: 3,
                height: 2,
                rgba: vec![255; 24],
                wrap,
            };
            for far in [1e30, -1e30, f32::MAX, f32::INFINITY, f32::NAN] {
                texture.sample(Vec2::new(far, 0.0));
                texture.sample(Vec2::new(0.0, far));
            }
        }
    }
}
