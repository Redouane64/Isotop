// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Renders on the CPU. Slow, but it needs no GPU or driver, which suits
//! automated tests and screenshots, and it keeps the renderer contract honest.

use glam::{Mat4, Vec2, Vec3, Vec4};
use modules::{Module, Provides, RegisterError, Registry};
use render_api::*;
use std::collections::HashMap;
use std::f32::consts::TAU;

mod overlay;
mod sky;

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
    /// The largest first, and at least one.
    versions: Vec<Picture>,
    shape: TextureShape,
    wrap: Wrap,
}

struct Picture {
    width: i64,
    height: i64,
    pixels: Vec<[u8; 4]>,
}

impl Texture {
    fn bytes(&self) -> u64 {
        let versions = self.versions.iter();
        versions.map(|v| size_of_val(&v.pixels[..]) as u64).sum()
    }

    fn size(&self) -> Vec2 {
        let first = &self.versions[0];
        Vec2::new(first.width as f32, first.height as f32)
    }

    /// Trilinear. `right` and `down` are how much `uv` changes from this pixel of
    /// the screen to the next, which decides on the versions as OpenGL does.
    fn sample(&self, uv: Vec2, right: Vec2, down: Vec2) -> Vec4 {
        let (first, size) = (&self.versions[0], self.size());
        let step = (right * size)
            .length_squared()
            .max((down * size).length_squared());
        if self.versions.len() == 1 || step <= 1.0 {
            return first.sample(uv, self.wrap);
        }
        let last = self.versions.len() - 1;
        // The last one if the step is not a number.
        let level = (step.log2() / 2.0).min(last as f32);
        let (above, t) = (level as usize, level.fract());
        let near = self.versions[above].sample(uv, self.wrap);
        if above == last {
            return near;
        }
        near.lerp(self.versions[above + 1].sample(uv, self.wrap), t)
    }
}

impl Picture {
    /// Bilinear, sampling at texel centres as GPUs do.
    fn sample(&self, uv: Vec2, wrap: Wrap) -> Vec4 {
        let p = uv * Vec2::new(self.width as f32, self.height as f32) - 0.5;
        let floor = p.floor();
        let t = p - floor;
        let place = |at: i64, size: i64, repeats| match repeats {
            true => at.rem_euclid(size) as usize,
            false => at.clamp(0, size - 1) as usize,
        };
        let (x, y) = (floor.x as i64, floor.y as i64);
        // Far coordinates end at the largest number.
        let (right, below) = (x.saturating_add(1), y.saturating_add(1));
        let columns = [x, right].map(|x| place(x, self.width, wrap != Wrap::Clamp));
        let row = |y| {
            let start = place(y, self.height, wrap == Wrap::Repeat) * self.width as usize;
            let [a, b] = columns.map(|x| {
                let [r, g, b, a] = self.pixels[start + x];
                Vec4::new(r.into(), g.into(), b.into(), a.into())
            });
            a + (b - a) * t.x
        };
        let (top, bottom) = (row(y), row(below));
        (top + (bottom - top) * t.y) / 255.0
    }
}

#[derive(Clone, Copy)]
struct Corner {
    clip: Vec4,
    uv: Vec2,
    /// Where it is on the lightmap. For models, x is how much it faces the light:
    /// from 0 to 1.
    light_uv: Vec2,
    /// In the world, for `Frame::lights`. The normal can have any length.
    place: Vec3,
    normal: Vec3,
    /// What the albedo is multiplied with, if `Paint::has_colors`.
    color: Vec4,
}

impl Corner {
    /// The same one, for who sees the back of its triangle.
    fn seen_from_behind(self) -> Self {
        Self {
            light_uv: Vec2::new(1.0 - self.light_uv.x, self.light_uv.y),
            normal: -self.normal,
            ..self
        }
    }
}

struct Mesh {
    vertices: Vertices,
    /// One for each vertex of a model, or none if all are white.
    colors: Vec<[u8; 4]>,
    indices: Vec<u32>,
    pieces: Vec<Piece>,
    /// How many a draw needs.
    bones: usize,
}

impl Mesh {
    fn bytes(&self) -> u64 {
        let vertices = match &self.vertices {
            Vertices::Fixed(vertices) => size_of_val(&vertices[..]),
            Vertices::Model(vertices) => size_of_val(&vertices[..]),
        };
        (vertices + size_of_val(&self.colors[..]) + size_of_val(&self.indices[..])) as u64
    }
}

enum Vertices {
    Fixed(Vec<Vertex>),
    Model(Vec<ModelVertex>),
}

impl Vertices {
    fn len(&self) -> usize {
        match self {
            Self::Fixed(vertices) => vertices.len(),
            Self::Model(vertices) => vertices.len(),
        }
    }
}

/// Where bones move a vertex, and its normal there, which stays at right angles
/// to the surface. In a mirror, the back of a triangle is outside. So normals stay
/// outside there, but not if both sides show, because those of backs are turned around.
fn bent(vertex: &ModelVertex, bones: &[Mat4], both_sides: bool) -> (Vec3, Vec3) {
    let shares = vertex.weights.map(|w| f32::from(w) / f32::from(u16::MAX));
    let parts = vertex.bones.into_iter().zip(shares);
    let by: Mat4 = parts.map(|(b, share)| bones[usize::from(b)] * share).sum();
    let mut normal = turn_of(&by) * Vec3::from(vertex.normal);
    if both_sides && by.determinant() < 0.0 {
        normal = -normal;
    }
    let position = by.transform_point3(vertex.position.into());
    (position, normal.try_normalize().unwrap_or(Vec3::Z))
}

struct Soft {
    width: u32,
    height: u32,
    color: Vec<u8>,
    depth: Vec<f32>,
    meshes: HashMap<MeshId, Mesh>,
    textures: HashMap<TextureId, Texture>,
    mesh_bytes: u64,
    texture_bytes: u64,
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
        mesh_bytes: 0,
        texture_bytes: 0,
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
            // Both triangles of an edge cut it at the same place, or a gap would open.
            let (a, b) = if a.clip.z < b.clip.z { (a, b) } else { (b, a) };
            let t = a.clip.z / (a.clip.z - b.clip.z);
            out.push(Corner {
                clip: a.clip.lerp(b.clip, t),
                uv: a.uv.lerp(b.uv, t),
                light_uv: a.light_uv.lerp(b.light_uv, t),
                place: a.place.lerp(b.place, t),
                normal: a.normal.lerp(b.normal, t),
                color: a.color.lerp(b.color, t),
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

    fn add_mesh(&mut self, mesh: Mesh) -> MeshId {
        let id = MeshId(self.id());
        self.mesh_bytes += mesh.bytes();
        self.meshes.insert(id, mesh);
        id
    }
}

/// What a draw looks like.
struct Paint<'a> {
    albedo: &'a Texture,
    light: Light<'a>,
    transparency: Transparency,
    blend: Blend,
    /// Multiplies the alpha of the albedo (used by `Material::Mark`).
    alpha: f32,
    /// Whether the corners have colors that are not all white.
    has_colors: bool,
    both_sides: bool,
    /// Of water.
    wave: Option<f32>,
    /// Those of `Frame::lights` that shine on it.
    lights: Vec<render_api::Light>,
    fog_color: Vec3,
    /// As `Fog::shares` returns them.
    fog: [f32; 2],
}

impl Paint<'_> {
    /// Where the albedo is read, and how much that changes along the screen.
    fn place(&self, uv: Vec2, right: Vec2, down: Vec2) -> [Vec2; 3] {
        let Some(wave) = self.wave else {
            return [uv, right, down];
        };
        let turn = (Vec2::new(uv.y, uv.x) + wave) * TAU;
        let slope = Vec2::new(turn.x.cos(), turn.y.cos()) * WAVE * TAU;
        let moved = |along: Vec2| along + slope * Vec2::new(along.y, along.x);
        let sin = Vec2::new(turn.x.sin(), turn.y.sin());
        [uv + sin * WAVE, moved(right), moved(down)]
    }
}

enum Light<'a> {
    Full,
    Map {
        lightmap: &'a Texture,
        tint: Vec3,
        glow: Vec3,
    },
    Model {
        light: ModelLight,
        /// Of the material.
        color: Vec4,
        glow: Vec3,
        glow_map: Option<&'a Texture>,
    },
    Sprite {
        color: Vec4,
        brightness: f32,
    },
}

struct Raster<'a> {
    width: u32,
    height: u32,
    /// Where the camera's picture is: left, top, width and height.
    area: [u32; 4],
    color: &'a mut [u8],
    depth: &'a mut [f32],
}

impl Raster<'_> {
    fn triangle(&mut self, mut tri: [Corner; 3], paint: &Paint) {
        let [left, top, width, height] = self.area;
        let start = Vec2::new(left as f32, top as f32);
        let size = Vec2::new(width as f32, height as f32);
        // x, y in pixels; z = depth; w = 1/w for perspective correction.
        let mut p = tri.map(|c| {
            let ndc = c.clip.truncate() / c.clip.w;
            let screen = Vec2::new(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5) * size + start;
            Vec4::new(screen.x, screen.y, ndc.z, 1.0 / c.clip.w)
        });
        // Two triangles that share an edge calculate it in the same direction, and with
        // `f64`, so that no pixel is left out between them and none is drawn twice.
        let is_forward = |a: Vec4, b: Vec4| (a.y, a.x) < (b.y, b.x);
        let edge = |a: Vec4, b: Vec4, x: f32, y: f32| {
            let along = |a: Vec4, b: Vec4| {
                let [a, b] = [a, b].map(|p| p.truncate().truncate().as_dvec2());
                (b - a).perp_dot(Vec2::new(x, y).as_dvec2() - a) as f32
            };
            if is_forward(a, b) {
                along(a, b)
            } else {
                -along(b, a)
            }
        };
        let sides = [(1, 2), (2, 0), (0, 1)];
        // Screen y points down, so counter-clockwise triangles have negative area.
        let mut area = edge(p[0], p[1], p[2].x, p[2].y);
        if area > 0.0 && paint.both_sides {
            // From here on, it is like the front of another triangle.
            tri = [tri[0], tri[2], tri[1]].map(Corner::seen_from_behind);
            p.swap(1, 2);
            area = -area;
        }
        if area >= 0.0 {
            return;
        }
        // A pixel exactly on an edge belongs to one of the two.
        let has_edge = sides.map(|(a, b)| is_forward(p[a], p[b]));
        // How the share of each corner, its w and its uv change along the screen.
        let along = sides.map(|(a, b)| p[a] - p[b]);
        let (mut w_right, mut w_down) = (0.0, 0.0);
        let (mut uv_right, mut uv_down) = (Vec2::ZERO, Vec2::ZERO);
        for i in 0..3 {
            let (right, down) = (along[i].y / area * p[i].w, -along[i].x / area * p[i].w);
            w_right += right;
            w_down += down;
            uv_right += tri[i].uv * right;
            uv_down += tri[i].uv * down;
        }
        let bound = |v: f32, min: u32, size: u32| v.clamp(min as f32, (min + size) as f32) as u32;
        let x0 = bound(p[0].x.min(p[1].x).min(p[2].x), left, width);
        let x1 = bound(p[0].x.max(p[1].x).max(p[2].x).ceil(), left, width);
        let y0 = bound(p[0].y.min(p[1].y).min(p[2].y), top, height);
        let y1 = bound(p[0].y.max(p[1].y).max(p[2].y).ceil(), top, height);
        for y in y0..y1 {
            for x in x0..x1 {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let k = sides.map(|(a, b)| edge(p[a], p[b], fx, fy) / area);
                if (0..3).any(|i| k[i] < 0.0 || k[i] == 0.0 && !has_edge[i]) {
                    continue;
                }
                let z = k[0] * p[0].z + k[1] * p[1].z + k[2] * p[2].z;
                let i = (y * self.width + x) as usize;
                if z > 1.0 || z >= self.depth[i] {
                    continue;
                }
                let w = [k[0] * p[0].w, k[1] * p[1].w, k[2] * p[2].w];
                let sum = w[0] + w[1] + w[2];
                let mix = |f: fn(&Corner) -> Vec2| {
                    (f(&tri[0]) * w[0] + f(&tri[1]) * w[1] + f(&tri[2]) * w[2]) / sum
                };
                let uv = mix(|c| c.uv);
                let (right, down) = (uv_right - uv * w_right, uv_down - uv * w_down);
                let [uv, right, down] = paint.place(uv, right / sum, down / sum);
                let mut color = paint.albedo.sample(uv, right, down);
                if let Light::Model { color: by, .. } | Light::Sprite { color: by, .. } =
                    paint.light
                {
                    color *= by;
                }
                color.w *= paint.alpha;
                if paint.has_colors {
                    let sum_of = tri[0].color * w[0] + tri[1].color * w[1] + tri[2].color * w[2];
                    color *= sum_of / sum;
                }
                if paint.transparency == Transparency::CutOut && color.w < 0.5 {
                    continue;
                }
                let mut rgb = color.truncate();
                if let Light::Sprite { brightness, .. } = paint.light {
                    rgb = (rgb * brightness).min(Vec3::ONE);
                } else {
                    let light = match paint.light {
                        Light::Full | Light::Sprite { .. } => Vec3::ONE,
                        Light::Map {
                            lightmap,
                            tint,
                            glow,
                        } => {
                            let light =
                                lightmap.sample(mix(|c| c.light_uv), Vec2::ZERO, Vec2::ZERO);
                            light.truncate() * MAX_LIGHT * tint + glow
                        }
                        Light::Model { light, .. } => {
                            let faces = mix(|c| c.light_uv).x;
                            light.shadow + light.direct * faces * faces
                        }
                    };
                    let light = match &paint.lights[..] {
                        [] => light,
                        lights => {
                            let mix = |f: fn(&Corner) -> Vec3| {
                                (f(&tri[0]) * w[0] + f(&tri[1]) * w[1] + f(&tri[2]) * w[2]) / sum
                            };
                            let (place, normal) = (mix(|c| c.place), mix(|c| c.normal));
                            let normal = normal.normalize_or_zero();
                            let shine =
                                |light: &render_api::Light| light.color * light.at(place, normal);
                            let more: Vec3 = lights.iter().map(shine).sum();
                            (light * light + more).map(f32::sqrt)
                        }
                    };
                    let glow = match paint.light {
                        Light::Model {
                            glow,
                            glow_map: Some(map),
                            ..
                        } => glow * map.sample(uv, right, down).truncate(),
                        Light::Model { glow, .. } => glow,
                        _ => Vec3::ZERO,
                    };
                    rgb = (rgb * light + glow).min(Vec3::ONE);
                }
                // `sum` is 1 / w, and w is the distance along the view.
                let [near, more] = paint.fog;
                let fog = (near + more / sum).min(1.0);
                let fog_target = match paint.blend {
                    Blend::Alpha => paint.fog_color,
                    Blend::Add => Vec3::ZERO,
                    Blend::Multiply => Vec3::ONE,
                };
                rgb = rgb.lerp(fog_target, fog);
                let place = &mut self.color[i * 4..i * 4 + 4];
                if paint.transparency == Transparency::Blended {
                    let behind =
                        Vec3::new(place[0].into(), place[1].into(), place[2].into()) / 255.0;
                    rgb = match paint.blend {
                        Blend::Alpha => behind.lerp(rgb, color.w),
                        Blend::Add => (behind + rgb * color.w).min(Vec3::ONE),
                        Blend::Multiply => behind * Vec3::ONE.lerp(rgb, color.w),
                    };
                } else {
                    self.depth[i] = z;
                }
                place.copy_from_slice(&pixel(rgb));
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
        Ok(self.add_mesh(Mesh {
            vertices: Vertices::Fixed(data.vertices.to_vec()),
            colors: Vec::new(),
            indices: data.indices.to_vec(),
            pieces: data.measured(),
            bones: 0,
        }))
    }

    fn create_model_mesh(&mut self, data: &ModelMeshData) -> Result<MeshId, RenderError> {
        let bones = data.validate()?;
        Ok(self.add_mesh(Mesh {
            vertices: Vertices::Model(data.vertices.to_vec()),
            colors: data.colors.to_vec(),
            indices: data.indices.to_vec(),
            pieces: data.measured(),
            bones,
        }))
    }

    fn create_texture(&mut self, data: &TextureData) -> Result<TextureId, RenderError> {
        data.validate(MAX_TEXTURE)?;
        let id = TextureId(self.id());
        let versions = data.versions().map(|(width, height, rgba)| Picture {
            width: width.into(),
            height: height.into(),
            pixels: rgba.as_chunks().0.to_vec(),
        });
        let texture = Texture {
            versions: versions.collect(),
            shape: data.shape(),
            wrap: data.wrap,
        };
        self.texture_bytes += texture.bytes();
        self.textures.insert(id, texture);
        Ok(id)
    }

    fn update_texture_rows(
        &mut self,
        id: TextureId,
        first_row: u32,
        rgba: &[u8],
    ) -> Result<(), RenderError> {
        let texture = self.textures.get_mut(&id);
        let texture = texture.ok_or(RenderError::UnknownTexture(id))?;
        texture.shape.rows(first_row, rgba)?;
        let first = first_row as usize * texture.shape.width as usize;
        let pixels = rgba.as_chunks().0;
        texture.versions[0].pixels[first..first + pixels.len()].copy_from_slice(pixels);
        Ok(())
    }

    fn destroy_mesh(&mut self, id: MeshId) {
        if let Some(mesh) = self.meshes.remove(&id) {
            self.mesh_bytes -= mesh.bytes();
        }
    }

    fn destroy_texture(&mut self, id: TextureId) {
        if let Some(texture) = self.textures.remove(&id) {
            self.texture_bytes -= texture.bytes();
        }
    }

    fn render(&mut self, frame: &Frame) -> Result<(), RenderError> {
        frame.validate()?;
        let clear = pixel(frame.background().into());
        self.color.as_chunks_mut::<4>().0.fill(clear);
        self.depth.fill(1.0);

        // The sky is one triangle that fills the picture.
        let sky = u64::from(frame.visible_sky().is_some());
        let order = frame.in_order(|id| Some(&self.meshes.get(&id)?.pieces));
        // As if each run was one call, as it is on a GPU.
        let draw_calls = sky + (runs(&order).count() + frame.overlay.parts.len()) as u64;
        let parts = frame.overlay.parts.iter();
        let mut triangles = sky + parts.map(|part| part.indices.len() as u64 / 3).sum::<u64>();
        let cam = &frame.camera;
        let area = frame.area_in(self.width, self.height);
        let aspect = area[2] as f32 / area[3] as f32;
        let view_proj = Mat4::perspective_rh(cam.fov_y, aspect, cam.near, cam.far) * cam.view();
        let textures = &self.textures;
        let texture = |id| textures.get(&id).ok_or(RenderError::UnknownTexture(id));
        let mut raster = Raster {
            width: self.width,
            height: self.height,
            area,
            color: &mut self.color,
            depth: &mut self.depth,
        };
        if let Some(sky) = frame.visible_sky() {
            raster.sky(sky, cam.rays(aspect), textures)?;
        }
        let paint = |albedo, light, transparency, wave| -> Result<Paint, RenderError> {
            Ok(Paint {
                albedo: texture(albedo)?,
                light,
                transparency,
                blend: Blend::Alpha,
                alpha: 1.0,
                has_colors: false,
                both_sides: false,
                wave,
                lights: Vec::new(),
                fog_color: frame.background().into(),
                fog: Fog::shares(frame.fog),
            })
        };
        for step in order {
            let (draw, indices) = match step {
                Step::Draw { draw, indices } => (draw, indices),
                Step::Sprite(sprite) => {
                    let mut paint = paint(
                        sprite.texture,
                        Light::Sprite {
                            color: sprite.color.into(),
                            brightness: sprite.brightness,
                        },
                        Transparency::Blended,
                        None,
                    )?;
                    paint.blend = sprite.blend;
                    paint.both_sides = true;
                    let (positions, uvs) = sprite.corners(cam);
                    let corners: [Corner; 4] = std::array::from_fn(|i| Corner {
                        clip: view_proj * positions[i].extend(1.0),
                        uv: uvs[i].into(),
                        light_uv: Vec2::ZERO,
                        place: positions[i],
                        normal: Vec3::Z,
                        color: Vec4::ONE,
                    });
                    triangles += 2;
                    for tri in [[0, 1, 2], [0, 2, 3]] {
                        let poly = clip_near(tri.map(|i| corners[i]));
                        for i in 2..poly.len() {
                            raster.triangle([poly[0], poly[i - 1], poly[i]], &paint);
                        }
                    }
                    continue;
                }
            };
            let mesh = self
                .meshes
                .get(&draw.mesh)
                .ok_or(RenderError::UnknownMesh(draw.mesh))?;
            draw.validate(mesh.vertices.len(), mesh.bones)?;
            let (mut paint, uv_scale, uv_offset, depth_bias) = match draw.material {
                Material::Unlit { albedo } => {
                    let paint = paint(albedo, Light::Full, Transparency::None, None)?;
                    (paint, 1.0, [0.0; 2], 0.0)
                }
                Material::Lightmapped {
                    albedo,
                    lightmap,
                    transparency,
                    tint,
                    glow,
                    uv_scale,
                    uv_offset,
                } => {
                    let lightmap = texture(lightmap)?;
                    let light = Light::Map {
                        lightmap,
                        tint,
                        glow,
                    };
                    let paint = paint(albedo, light, transparency, None)?;
                    (paint, uv_scale, uv_offset, 0.0)
                }
                Material::Water {
                    albedo,
                    lightmap,
                    glow,
                    uv_scale,
                    uv_offset,
                    wave,
                } => {
                    let lightmap = texture(lightmap)?;
                    let light = Light::Map {
                        lightmap,
                        tint: Vec3::ONE,
                        glow: Vec3::splat(glow),
                    };
                    let paint = paint(albedo, light, Transparency::Blended, Some(wave))?;
                    (paint, uv_scale, uv_offset, 0.0)
                }
                Material::Model {
                    albedo,
                    color,
                    glow,
                    glow_map,
                    both_sides,
                    transparency,
                    light,
                } => {
                    let light = Light::Model {
                        light,
                        color: color.into(),
                        glow,
                        glow_map: glow_map.map(texture).transpose()?,
                    };
                    let mut paint = paint(albedo, light, transparency, None)?;
                    paint.has_colors = !mesh.colors.is_empty();
                    paint.both_sides = both_sides;
                    (paint, 1.0, [0.0; 2], 0.0)
                }
                Material::Mark {
                    albedo,
                    lightmap,
                    tint,
                    glow,
                    alpha,
                } => {
                    let lightmap = texture(lightmap)?;
                    let light = Light::Map {
                        lightmap,
                        tint,
                        glow,
                    };
                    let mut paint = paint(albedo, light, Transparency::Blended, None)?;
                    paint.alpha = alpha;
                    (paint, 1.0, [0.0; 2], MARK_DEPTH_BIAS)
                }
            };
            let bits = draw.lit_by(frame.lights);
            let lights = frame.lights.iter().enumerate();
            let lights = lights.filter(|(i, _)| bits & 1 << i != 0);
            paint.lights = lights.map(|(_, light)| *light).collect();
            let indices = &mesh.indices[indices.start as usize..indices.end as usize];
            triangles += indices.len() as u64 / 3;
            // A piece needs few of the vertices.
            let first = indices.iter().min().map_or(0, |&i| i as usize);
            let end = indices.iter().max().map_or(0, |&i| i as usize + 1);
            let corners: Vec<_> = match &mesh.vertices {
                Vertices::Fixed(vertices) => {
                    let mvp = view_proj * draw.transform;
                    let turn = turn_of(&draw.transform);
                    let corner = |v: &Vertex| {
                        let mut clip = mvp * Vec3::from(v.position).extend(1.0);
                        clip.z -= depth_bias * clip.w;
                        Corner {
                            clip,
                            uv: Vec2::from(v.uv) * uv_scale + Vec2::from(uv_offset),
                            light_uv: v.light_uv.into(),
                            place: draw.transform.transform_point3(v.position.into()),
                            normal: turn * Vec3::from(v.normal),
                            color: Vec4::ONE,
                        }
                    };
                    vertices[first..end].iter().map(corner).collect()
                }
                Vertices::Model(vertices) => {
                    let vertices = match draw.vertices {
                        [] => vertices,
                        others => others,
                    };
                    let bones = draw.bones.iter().map(|bone| draw.transform * bone);
                    let bones: Vec<_> = bones.collect();
                    let towards = match paint.light {
                        Light::Model { light, .. } => light.towards,
                        _ => Vec3::ZERO,
                    };
                    let corner = |(i, v): (usize, &ModelVertex)| {
                        let (position, normal) = bent(v, &bones, paint.both_sides);
                        let color = mesh.colors.get(first + i).copied().unwrap_or([255; 4]);
                        Corner {
                            clip: view_proj * position.extend(1.0),
                            uv: v.uv.into(),
                            light_uv: Vec2::new((normal.dot(towards) + 1.0) / 2.0, 0.0),
                            place: position,
                            normal,
                            color: Vec4::from(color.map(f32::from)) / 255.0,
                        }
                    };
                    let vertices = vertices[first..end].iter().enumerate();
                    vertices.map(corner).collect()
                }
            };
            for tri in indices.as_chunks::<3>().0 {
                let poly = clip_near(tri.map(|i| corners[i as usize - first]));
                for i in 2..poly.len() {
                    raster.triangle([poly[0], poly[i - 1], poly[i]], &paint);
                }
            }
        }
        raster.overlay(frame.overlay, textures)?;
        measurements::add(measurements::DRAW_CALLS, draw_calls);
        measurements::add(measurements::TRIANGLES, triangles);
        measurements::set_bytes(measurements::TEXTURE_MEMORY, self.texture_bytes);
        measurements::set_bytes(measurements::MESH_MEMORY, self.mesh_bytes);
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
        for wrap in [Wrap::Repeat, Wrap::Clamp, Wrap::Around] {
            let picture = |width, height| Picture {
                width,
                height,
                pixels: vec![[255; 4]; (width * height) as usize],
            };
            let texture = Texture {
                versions: vec![picture(3, 2), picture(1, 1)],
                shape: TextureShape {
                    width: 3,
                    height: 2,
                    has_smaller: true,
                },
                wrap,
            };
            for far in [1e30, -1e30, f32::MAX, f32::INFINITY, f32::NAN] {
                for uv in [Vec2::new(far, 0.0), Vec2::new(0.0, far)] {
                    texture.sample(uv, Vec2::ZERO, Vec2::ZERO);
                    texture.sample(Vec2::ZERO, uv, Vec2::ZERO);
                }
            }
        }
    }
}
