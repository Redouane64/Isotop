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
        if !self.indices.len().is_multiple_of(3) {
            return Err(RenderError::InvalidData(
                "index count is not a multiple of 3",
            ));
        }
        if self
            .indices
            .iter()
            .any(|&i| i as usize >= self.vertices.len())
        {
            return Err(RenderError::InvalidData("index past the last vertex"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrap {
    Repeat,
    Clamp,
}

/// RGBA, 8 bits per channel.
pub struct TextureData<'a> {
    pub width: u32,
    pub height: u32,
    pub rgba: &'a [u8],
    pub wrap: Wrap,
}

impl TextureData<'_> {
    pub fn validate(&self, max_size: u32) -> Result<(), RenderError> {
        if self.width == 0 || self.height == 0 || self.width > max_size || self.height > max_size {
            return Err(RenderError::InvalidData("texture size out of range"));
        }
        if self.rgba.len() as u64 != u64::from(self.width) * u64::from(self.height) * 4 {
            return Err(RenderError::InvalidData(
                "texture byte count does not match its size",
            ));
        }
        Ok(())
    }
}

/// A closed list: each entry is something every backend must implement.
#[derive(Clone, Copy, Debug)]
pub enum Material {
    Unlit {
        albedo: TextureId,
    },
    Lightmapped {
        albedo: TextureId,
        lightmap: TextureId,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Draw {
    pub mesh: MeshId,
    pub material: Material,
    pub transform: Mat4,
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
    pub draws: &'a [Draw],
}

/// Rows run top to bottom.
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
