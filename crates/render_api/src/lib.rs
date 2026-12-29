// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The contract between the engine and any renderer.
//!
//! Nothing here names a graphics API. Games describe *what* to draw (meshes,
//! textures, materials, a camera); each backend decides *how*. Conventions:
//!
//! * World space is right-handed with +Z up, in metres.
//! * Counter-clockwise triangles face the viewer; back faces are culled.
//! * Image rows run top to bottom, and `v = 0` is the first row.
//! * The camera is passed as angles and distances, not as a projection matrix,
//!   because clip-space depth differs between OpenGL, Direct3D and Metal.

use glam::{Mat4, Vec3};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use std::fmt;
use std::ops::Range;
use std::sync::Arc;

/// Ids are never reused within a renderer, so a stale id is always an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MeshId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextureId(pub u32);

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Vertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
    pub light_uv: [f32; 2],
}

pub struct MeshData<'a> {
    pub vertices: &'a [Vertex],
    pub indices: &'a [u32],
}

impl MeshData<'_> {
    /// Backends call this before touching the GPU, so bad map data is an error
    /// rather than an out-of-bounds read in a driver.
    pub fn validate(&self) -> Result<(), RenderError> {
        check_indices(self.indices, self.vertices.len())
    }

    /// The middle of the box around it, which `Frame::in_order` needs.
    pub fn middle(&self) -> Vec3 {
        middle(self.vertices.iter().map(|v| v.position))
    }
}

/// How many bones can move one mesh.
pub const MAX_BONES: usize = 128;

/// A corner of a model, which bones move.
#[derive(Clone, Copy, Debug)]
pub struct ModelVertex {
    pub position: [f32; 3],
    /// Away from the surface, with a length of 1.
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    /// Which of `Draw::bones` it follows.
    pub bones: [u8; 4],
    /// How much it follows each: together `u16::MAX`.
    pub weights: [u16; 4],
}

pub struct ModelMeshData<'a> {
    pub vertices: &'a [ModelVertex],
    pub indices: &'a [u32],
}

impl ModelMeshData<'_> {
    /// Backends call this first. Returns how many bones a draw of it needs,
    /// which is at least one.
    pub fn validate(&self) -> Result<usize, RenderError> {
        check_indices(self.indices, self.vertices.len())?;
        let last = self.vertices.iter().flat_map(|v| v.bones).max();
        match usize::from(last.unwrap_or(0)) + 1 {
            bones if bones > MAX_BONES => Err(RenderError::InvalidData("bone past the last one")),
            bones => Ok(bones),
        }
    }

    /// The middle of the box around it while no bone moves it.
    pub fn middle(&self) -> Vec3 {
        middle(self.vertices.iter().map(|v| v.position))
    }
}

fn check_indices(indices: &[u32], vertices: usize) -> Result<(), RenderError> {
    if !indices.len().is_multiple_of(3) {
        return Err(RenderError::InvalidData(
            "index count is not a multiple of 3",
        ));
    }
    if indices.iter().any(|&i| i as usize >= vertices) {
        return Err(RenderError::InvalidData("index past the last vertex"));
    }
    Ok(())
}

fn middle(positions: impl Iterator<Item = [f32; 3]> + Clone) -> Vec3 {
    let corners = positions.map(Vec3::from);
    let min = corners.clone().reduce(Vec3::min).unwrap_or_default();
    let max = corners.reduce(Vec3::max).unwrap_or_default();
    (min + max) / 2.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrap {
    Repeat,
    Clamp,
}

/// RGBA, 8 bits per channel. Backends blend the four nearest pixels.
pub struct TextureData<'a> {
    pub width: u32,
    pub height: u32,
    pub rgba: &'a [u8],
    pub wrap: Wrap,
    /// Whether ever smaller versions follow in `rgba`, down to 1 x 1: each half
    /// as wide and high as the one before, rounded down but at least 1. Backends
    /// blend the two that come closest to one pixel for each on the screen.
    /// They come with the texture because each driver would make its own.
    pub has_smaller: bool,
}

impl TextureData<'_> {
    pub fn validate(&self, max_size: u32) -> Result<(), RenderError> {
        if self.width == 0 || self.height == 0 || self.width > max_size || self.height > max_size {
            return Err(RenderError::InvalidData("texture size out of range"));
        }
        let bytes = |(width, height)| u64::from(width) * u64::from(height) * 4;
        if self.rgba.len() as u64 != self.sizes().map(bytes).sum::<u64>() {
            return Err(RenderError::InvalidData(
                "texture byte count does not match its size",
            ));
        }
        Ok(())
    }

    fn sizes(&self) -> impl Iterator<Item = (u32, u32)> {
        let first = Some((self.width, self.height));
        std::iter::successors(first, |&(width, height)| {
            let more = self.has_smaller && (width, height) != (1, 1);
            more.then(|| ((width / 2).max(1), (height / 2).max(1)))
        })
    }

    /// The width, height and pixels of each version, largest first. Only for
    /// data that is valid.
    pub fn versions(&self) -> impl Iterator<Item = (u32, u32, &[u8])> {
        let mut rest = self.rgba;
        self.sizes().map(move |(width, height)| {
            let (pixels, smaller) = rest.split_at(width as usize * height as usize * 4);
            rest = smaller;
            (width, height, pixels)
        })
    }
}

/// What the brightest pixel of a lightmap stands for. 1 shows an albedo as it is,
/// and more makes it brighter, as in the middle of a spotlight.
pub const MAX_LIGHT: f32 = 255.0 / 128.0;

/// A closed list: each entry is something every backend must implement.
#[derive(Clone, Copy, Debug)]
pub enum Material {
    Unlit {
        albedo: TextureId,
    },
    /// The color of the albedo times the light. The light is the lightmap times
    /// `MAX_LIGHT`, plus `glow`.
    Lightmapped {
        albedo: TextureId,
        lightmap: TextureId,
        transparency: Transparency,
        glow: f32,
        /// The albedo is read at the mesh's `uv` times `uv_scale` plus `uv_offset`.
        uv_scale: f32,
        uv_offset: [f32; 2],
    },
    /// The color of the albedo times `light`. For meshes from `create_model_mesh`,
    /// which take no other material.
    Model {
        albedo: TextureId,
        transparency: Transparency,
        light: ModelLight,
    },
}

/// The light on a whole model. A surface that faces away from it gets `shadow`,
/// and one that faces it `shadow` plus `direct`. In between, the share of
/// `direct` is the square of `(1 + the cosine of the angle) / 2`, which backends
/// square at each pixel.
#[derive(Clone, Copy, Debug)]
pub struct ModelLight {
    /// From the model to where the light comes from, with a length of 1. It stays
    /// the same however the model turns.
    pub towards: Vec3,
    /// Red, green and blue. 1 shows an albedo as it is.
    pub shadow: Vec3,
    pub direct: Vec3,
}

/// What the alpha of the albedo does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transparency {
    /// Nothing.
    None,
    /// Nothing is drawn where it is below one half.
    CutOut,
    /// It is the share of the color, and what was drawn before keeps the rest.
    /// Such a draw hides nothing that is drawn after it.
    Blended,
}

impl Material {
    pub fn transparency(&self) -> Transparency {
        match self {
            Self::Unlit { .. } => Transparency::None,
            Self::Lightmapped { transparency, .. } | Self::Model { transparency, .. } => {
                *transparency
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Draw<'a> {
    pub mesh: MeshId,
    pub material: Material,
    pub transform: Mat4,
    /// What moves the vertices that follow each bone, before `transform` does.
    /// Empty for meshes from `create_mesh`.
    pub bones: &'a [Mat4],
}

impl Draw<'_> {
    /// Backends call this before they draw it. `bones` is what
    /// `ModelMeshData::validate` returned, or 0 for a mesh from `create_mesh`.
    pub fn validate(&self, bones: usize) -> Result<(), RenderError> {
        if matches!(self.material, Material::Model { .. }) != (bones > 0) {
            return Err(RenderError::InvalidData("material for another mesh"));
        }
        if self.bones.len() < bones || self.bones.len() > MAX_BONES {
            return Err(RenderError::InvalidData("bone count out of range"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub position: Vec3,
    /// Radians around +Z; 0 looks along +X.
    pub yaw: f32,
    /// Radians above the horizon.
    pub pitch: f32,
    pub fov_y: f32,
    pub near: f32,
    pub far: f32,
}

impl Camera {
    pub fn view(&self) -> Mat4 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        Mat4::look_to_rh(self.position, Vec3::new(cy * cp, sy * cp, sp), Vec3::Z)
    }
}

pub struct Frame<'a> {
    pub camera: Camera,
    pub clear: [f32; 3],
    pub draws: &'a [Draw<'a>],
    pub overlay: &'a Overlay,
}

/// What lies flat on top of the 3D view, such as text and menus. The parts are
/// drawn in order, each blended with what is already there.
#[derive(Clone, Debug, Default)]
pub struct Overlay {
    pub vertices: Vec<OverlayVertex>,
    /// Three for each triangle, whichever way it turns.
    pub indices: Vec<u32>,
    pub parts: Vec<OverlayPart>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayVertex {
    /// In pixels from the top left corner of the picture. A pixel is filled if
    /// its middle, such as (0.5, 0.5), is inside a triangle. Where two triangles
    /// touch, it belongs to one of them.
    pub position: [f32; 2],
    pub uv: [f32; 2],
    /// Multiplies the texture. Red, green, blue and alpha, not premultiplied.
    pub color: [u8; 4],
}

/// Triangles that share a texture.
#[derive(Clone, Debug, PartialEq)]
pub struct OverlayPart {
    pub texture: TextureId,
    /// Nothing is drawn outside: left, top, right and bottom in pixels.
    pub clip: [u32; 4],
    /// Where they are in `Overlay::indices`.
    pub indices: Range<u32>,
}

impl Overlay {
    /// The furthest a corner may be from the top left of the picture.
    pub const MAX_POSITION: f32 = 32768.0;

    /// Backends call this before they draw it.
    pub fn validate(&self) -> Result<(), RenderError> {
        let in_range = |v: &OverlayVertex| {
            let near = |p: &f32| p.abs() <= Self::MAX_POSITION;
            v.position.iter().all(near) && v.uv.iter().all(|uv| uv.is_finite())
        };
        if !self.vertices.iter().all(in_range) {
            return Err(RenderError::InvalidData("overlay corner out of range"));
        }
        let count = self.vertices.len();
        if self.indices.iter().any(|&i| i as usize >= count) {
            return Err(RenderError::InvalidData("index past the last vertex"));
        }
        let whole = |part: &OverlayPart| {
            let Range { start, end } = part.indices;
            start <= end && end as usize <= self.indices.len() && (end - start).is_multiple_of(3)
        };
        if !self.parts.iter().all(whole) {
            return Err(RenderError::InvalidData("overlay part is not triangles"));
        }
        Ok(())
    }
}

impl<'a> Frame<'a> {
    /// The order in which every backend draws: first what is not blended, as
    /// listed. Then what is, from the furthest to the nearest. What counts is
    /// the distance from the camera to the `middle` of the mesh, wherever its
    /// bones move it, and equally far
    /// ones stay as listed. So a blended mesh should be one flat piece, and not
    /// reach through another.
    pub fn in_order(&self, middle: impl Fn(MeshId) -> Option<Vec3>) -> Vec<&'a Draw<'a>> {
        let is_blended = |d: &&Draw| d.material.transparency() == Transparency::Blended;
        let (blended, mut order): (Vec<_>, Vec<_>) = self.draws.iter().partition(is_blended);
        let distance = |draw: &Draw| {
            // Backends report a mesh that does not exist.
            let middle = middle(draw.mesh).unwrap_or_default();
            let place = draw.transform.transform_point3(middle);
            place.distance_squared(self.camera.position)
        };
        let mut blended: Vec<_> = blended.into_iter().map(|d| (distance(d), d)).collect();
        blended.sort_by(|(a, _), (b, _)| b.total_cmp(a));
        order.extend(blended.into_iter().map(|(_, draw)| draw));
        order
    }
}

/// Rows run top to bottom.
#[derive(Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Info {
    pub backend: &'static str,
    pub device: String,
    pub max_texture_size: u32,
}

#[derive(Debug)]
pub enum RenderError {
    /// This backend cannot run here; the host may try the next one.
    Unavailable(String),
    InvalidData(&'static str),
    UnknownMesh(MeshId),
    UnknownTexture(TextureId),
    Device(String),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(why) => write!(f, "renderer unavailable: {why}"),
            Self::InvalidData(why) => write!(f, "invalid data: {why}"),
            Self::UnknownMesh(id) => write!(f, "unknown mesh {}", id.0),
            Self::UnknownTexture(id) => write!(f, "unknown texture {}", id.0),
            Self::Device(why) => write!(f, "graphics device error: {why}"),
        }
    }
}

impl std::error::Error for RenderError {}

pub trait Renderer {
    fn info(&self) -> Info;
    fn create_mesh(&mut self, data: &MeshData) -> Result<MeshId, RenderError>;
    /// A mesh that bends with its bones.
    fn create_model_mesh(&mut self, data: &ModelMeshData) -> Result<MeshId, RenderError>;
    fn create_texture(&mut self, data: &TextureData) -> Result<TextureId, RenderError>;
    fn destroy_mesh(&mut self, id: MeshId);
    fn destroy_texture(&mut self, id: TextureId);
    fn render(&mut self, frame: &Frame) -> Result<(), RenderError>;
    /// Shows the last rendered frame in the window. Does nothing offscreen.
    fn present(&mut self) -> Result<(), RenderError>;
    /// Later frames have this size. The last rendered frame is lost.
    fn resize(&mut self, width: u32, height: u32) -> Result<(), RenderError>;
    /// The last rendered frame, for screenshots, tests and coding agents.
    fn capture(&mut self) -> Result<Image, RenderError>;
}

/// A window from the platform module, as the operating system knows it.
pub trait NativeWindow: HasWindowHandle + HasDisplayHandle + Send + Sync {}
impl<T: HasWindowHandle + HasDisplayHandle + Send + Sync> NativeWindow for T {}

/// Where a backend draws. The backend always creates its own graphics context,
/// and keeps the window alive for as long as it draws to it.
#[derive(Clone)]
pub enum Target {
    Offscreen {
        width: u32,
        height: u32,
    },
    Window {
        window: Arc<dyn NativeWindow>,
        width: u32,
        height: u32,
    },
}

impl Target {
    /// Width and height in pixels.
    pub fn size(&self) -> [u32; 2] {
        let (Self::Offscreen { width, height } | Self::Window { width, height, .. }) = self;
        [*width, *height]
    }
}

/// What a backend crate exports.
#[derive(Clone, Copy)]
pub struct Backend {
    pub name: &'static str,
    pub create: fn(Target) -> Result<Box<dyn Renderer>, RenderError>,
}

/// The renderers in a program, in order of preference. Each renderer's module
/// adds its own.
#[derive(Default)]
pub struct Renderers(pub Vec<Backend>);

impl Renderers {
    /// `None` takes the first that works here. A named one never falls back.
    pub fn open(
        &self,
        name: Option<&str>,
        target: Target,
    ) -> Result<Box<dyn Renderer>, RenderError> {
        let mut reasons = Vec::new();
        for backend in self.0.iter().filter(|b| name.is_none_or(|n| n == b.name)) {
            match (backend.create)(target.clone()) {
                Err(RenderError::Unavailable(why)) => {
                    tracing::warn!(renderer = backend.name, why, "renderer unavailable");
                    reasons.push(format!("{}: {why}", backend.name));
                }
                other => return other,
            }
        }
        if reasons.is_empty() {
            reasons.push("no such renderer in this build".into());
        }
        Err(RenderError::Unavailable(reasons.join("; ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blended_draws_come_last_and_from_far_to_near() {
        let draw = |mesh, transparency, x: f32| Draw {
            mesh: MeshId(mesh),
            material: Material::Lightmapped {
                albedo: TextureId(1),
                lightmap: TextureId(1),
                transparency,
                glow: 0.0,
                uv_scale: 1.0,
                uv_offset: [0.0; 2],
            },
            transform: Mat4::from_translation(Vec3::X * x),
            bones: &[],
        };
        let draws = [
            draw(1, Transparency::Blended, 2.0),
            draw(2, Transparency::None, 1.0),
            draw(3, Transparency::Blended, 9.0),
            draw(4, Transparency::Blended, -2.0),
            draw(5, Transparency::CutOut, 8.0),
            draw(6, Transparency::Blended, 1.0),
        ];
        let frame = Frame {
            camera: Camera {
                position: Vec3::ZERO,
                yaw: 0.0,
                pitch: 0.0,
                fov_y: 1.0,
                near: 0.1,
                far: 10.0,
            },
            clear: [0.0; 3],
            draws: &draws,
            overlay: &Overlay::default(),
        };
        // The last one is the nearest, but its middle is the furthest away.
        let middle = |mesh| Some(Vec3::Y * if mesh == MeshId(6) { 20.0 } else { 0.0 });
        let order: Vec<_> = frame.in_order(middle).iter().map(|d| d.mesh.0).collect();
        assert_eq!(order, [2, 5, 6, 3, 1, 4]);
    }
}
