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

use glam::{Mat3, Mat4, Vec3, Vec4};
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
    /// Away from the surface, with a length of 1. Only `Frame::lights` need it.
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub light_uv: [f32; 2],
}

pub struct MeshData<'a> {
    pub vertices: &'a [Vertex],
    pub indices: &'a [u32],
    /// Parts of `indices` that `Frame::in_order` sorts on their own where the mesh is blended,
    /// such as its faces. Each starts where the one before ends, and together they are all
    /// indices. Empty for a mesh that is one piece.
    pub pieces: &'a [Range<u32>],
}

/// What `Frame::in_order` needs to know of a piece of a mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    /// Of the box around it.
    pub middle: Vec3,
    /// Where it is in the indices of the mesh.
    pub indices: Range<u32>,
}

impl MeshData<'_> {
    /// Backends call this before touching the GPU, so bad map data is an error
    /// rather than an out-of-bounds read in a driver.
    pub fn validate(&self) -> Result<(), RenderError> {
        check_indices(self.indices, self.vertices.len())?;
        let mut end = 0;
        for piece in self.pieces {
            let is_next = piece.start == end && piece.end > end;
            if !is_next || !piece.end.is_multiple_of(3) {
                return Err(RenderError::InvalidData("piece is not the next triangles"));
            }
            end = piece.end;
        }
        if !self.pieces.is_empty() && end as usize != self.indices.len() {
            return Err(RenderError::InvalidData("pieces are not the whole mesh"));
        }
        Ok(())
    }

    /// At least one piece, which backends keep for `Frame::in_order`. Only for data that is
    /// valid.
    pub fn measured(&self) -> Vec<Piece> {
        if self.pieces.is_empty() {
            let positions = self.vertices.iter().map(|v| v.position);
            return whole(positions, self.indices);
        }
        let measured = |piece: &Range<u32>| {
            let corners = &self.indices[piece.start as usize..piece.end as usize];
            Piece {
                middle: middle(corners.iter().map(|&i| self.vertices[i as usize].position)),
                indices: piece.clone(),
            }
        };
        self.pieces.iter().map(measured).collect()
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
    /// What the albedo is multiplied with at each vertex: red, green, blue and alpha, as
    /// textures have them. In between, it changes evenly. Empty if all are white. Draws with
    /// `vertices` of their own keep these.
    pub colors: &'a [[u8; 4]],
    pub indices: &'a [u32],
}

impl ModelMeshData<'_> {
    /// Backends call this first. Returns how many bones a draw of it needs,
    /// which is at least one.
    pub fn validate(&self) -> Result<usize, RenderError> {
        check_indices(self.indices, self.vertices.len())?;
        if !self.colors.is_empty() && self.colors.len() != self.vertices.len() {
            return Err(RenderError::InvalidData(
                "another color count than vertices",
            ));
        }
        match bones_of(self.vertices) {
            bones if bones > MAX_BONES => Err(RenderError::InvalidData("bone past the last one")),
            bones => Ok(bones),
        }
    }

    /// As `MeshData::measured`, while no bone moves it. It is always one piece.
    pub fn measured(&self) -> Vec<Piece> {
        whole(self.vertices.iter().map(|v| v.position), self.indices)
    }
}

/// How many bones the vertices need, which is at least one.
fn bones_of(vertices: &[ModelVertex]) -> usize {
    let last = vertices.iter().flat_map(|v| v.bones).max();
    usize::from(last.unwrap_or(0)) + 1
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

fn whole(positions: impl Iterator<Item = [f32; 3]> + Clone, indices: &[u32]) -> Vec<Piece> {
    vec![Piece {
        middle: middle(positions),
        indices: 0..indices.len() as u32,
    }]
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
    /// Repeats sideways, and ends at the top and the bottom.
    Around,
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

/// What a backend keeps of a `TextureData` to check `Renderer::update_texture_rows`.
#[derive(Clone, Copy)]
pub struct TextureShape {
    pub width: u32,
    pub height: u32,
    pub has_smaller: bool,
}

impl TextureShape {
    /// How many rows these pixels are, if they fit from `first_row` on.
    pub fn rows(self, first_row: u32, rgba: &[u8]) -> Result<u32, RenderError> {
        if self.has_smaller {
            return Err(RenderError::InvalidData(
                "a texture with smaller versions can't change",
            ));
        }
        let row = self.width as usize * 4;
        if rgba.is_empty() || !rgba.len().is_multiple_of(row) {
            return Err(RenderError::InvalidData(
                "texture byte count does not match whole rows",
            ));
        }
        let rows = rgba.len() / row;
        if rows > self.height.saturating_sub(first_row) as usize {
            return Err(RenderError::InvalidData("texture rows out of range"));
        }
        Ok(rows as u32)
    }
}

impl TextureData<'_> {
    pub fn shape(&self) -> TextureShape {
        TextureShape {
            width: self.width,
            height: self.height,
            has_smaller: self.has_smaller,
        }
    }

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

/// How far `Material::Water` moves its picture back and forth, in pictures.
pub const WAVE: f32 = 0.04;

/// How much closer to the camera `Material::Mark` is drawn, in depth from 0 to 1,
/// so that marks on a surface don't flicker.
pub const MARK_DEPTH_BIAS: f32 = 2e-6;

/// A closed list: each entry is something every backend must implement.
#[derive(Clone, Copy, Debug)]
pub enum Material {
    Unlit {
        albedo: TextureId,
    },
    /// The color of the albedo times the light. The light is the lightmap times
    /// `MAX_LIGHT` and `tint`, plus `glow`.
    Lightmapped {
        albedo: TextureId,
        lightmap: TextureId,
        transparency: Transparency,
        /// Red, green and blue, as for `glow`.
        tint: Vec3,
        glow: Vec3,
        /// The albedo is read at the mesh's `uv` times `uv_scale` plus `uv_offset`.
        uv_scale: f32,
        uv_offset: [f32; 2],
    },
    /// The surface of water, which is level and can be seen from both sides, if the
    /// mesh has triangles for both. The albedo is read at `at + WAVE * sin(TAU *
    /// (at.yx + wave))`, where `at` is the mesh's `uv` times `uv_scale` plus
    /// `uv_offset`. Its light is as for `Lightmapped` without `tint`, and it is always blended.
    Water {
        albedo: TextureId,
        lightmap: TextureId,
        glow: f32,
        uv_scale: f32,
        uv_offset: [f32; 2],
        /// From 0 to 1, where the waves are on their way to the next ones.
        wave: f32,
    },
    /// The albedo times `color`, the color of the mesh there and `light`, plus `glow` times
    /// `glow_map`, and at most white, before fog. For meshes from `create_model_mesh`, which take no other material.
    Model {
        albedo: TextureId,
        /// Red, green, blue and alpha from 0 to 1, as textures have them. `transparency`
        /// means the alpha of the albedo times this one and that of the mesh.
        color: [f32; 4],
        /// Red, green and blue, which neither the albedo nor the light changes.
        glow: Vec3,
        /// Read where the albedo is. Its alpha means nothing. `None` is white.
        glow_map: Option<TextureId>,
        /// Whether the backs of triangles are drawn too. Their normals, turned around, face
        /// whoever sees them, and all light falls on them accordingly.
        both_sides: bool,
        transparency: Transparency,
        light: ModelLight,
    },
    /// A flat mark projected onto a surface, drawn after solid surfaces and before
    /// blended ones, in the order listed. Uses a mesh from `create_mesh`, with the
    /// lightmap of the surface it lies on. `alpha` fades the mark out from 1 to 0.
    Mark {
        albedo: TextureId,
        lightmap: TextureId,
        /// Red, green and blue, as for `Lightmapped`.
        tint: Vec3,
        glow: Vec3,
        /// Multiplies the alpha of the albedo, from 0 to 1.
        alpha: f32,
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
            Self::Water { .. } | Self::Mark { .. } => Transparency::Blended,
            Self::Lightmapped { transparency, .. } | Self::Model { transparency, .. } => {
                *transparency
            }
        }
    }

    pub fn is_mark(&self) -> bool {
        matches!(self, Self::Mark { .. })
    }
}

/// Turns normals when something moves its surface, so that they stay at right angles to it, and
/// outside of it in a mirror. They don't keep their length.
pub fn turn_of(transform: &Mat4) -> Mat3 {
    let [x, y, z] = [transform.x_axis, transform.y_axis, transform.z_axis].map(Vec4::truncate);
    let turn = Mat3::from_cols(y.cross(z), z.cross(x), x.cross(y));
    let side = if x.dot(y.cross(z)) < 0.0 { -1.0 } else { 1.0 };
    turn * side
}

/// How many of them one picture can have.
pub const MAX_LIGHTS: usize = 8;

/// A light that no lightmap has, because it moves. It casts no shadows.
///
/// It is linear, and what surfaces already have is the square root of light. So where
/// `light` is what a material says and `more` the sum of `at` of all these lights, each times
/// its color, the surface gets `sqrt(light² + more)`, at each pixel and for each color.
/// `Material::Unlit` gets nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub position: Vec3,
    /// Red, green and blue of something white right beside it. 1 shows an albedo as it is.
    pub color: Vec3,
    /// Where it ends, in metres.
    pub radius: f32,
    /// `None` shines all around.
    pub beam: Option<Beam>,
}

/// Where a spotlight shines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beam {
    /// 1 long.
    pub direction: Vec3,
    /// The cosine of the angle between the direction and the edge of the light.
    pub edge: f32,
    /// The same for the part with the full light, so it is larger.
    pub full: f32,
}

impl Light {
    /// Backends call this before they draw with it.
    pub fn validate(&self) -> Result<(), RenderError> {
        let is_finite = self.position.is_finite() && self.color.is_finite();
        // All of these are false for what is not a number.
        let is_right = is_finite && self.color.min_element() >= 0.0 && self.radius > 0.0;
        let beam = self
            .beam
            .is_none_or(|b| b.direction.is_finite() && b.full > b.edge);
        match is_right && beam {
            true => Ok(()),
            false => Err(RenderError::InvalidData("light out of range")),
        }
    }

    /// The share of its color that a place gets which faces along `normal`, 1 long. That is
    /// how lamps of maps shine too.
    pub fn at(&self, place: Vec3, normal: Vec3) -> f32 {
        let way = self.position - place;
        let distance = way.length().max(0.001);
        let way = way / distance;
        let share = distance / self.radius;
        let square = share * share;
        let left = (1.0 - square * square).max(0.0);
        let (along, more) = self.cone();
        let inside = (more - along.dot(way)).clamp(0.0, 1.0);
        let facing = normal.dot(way).max(0.0);
        facing * left * left / (1.0 + 25.0 * square) * inside * inside * (3.0 - 2.0 * inside)
    }

    /// Shaders calculate the same. How far inside of the beam something is, from 0 to 1: the
    /// last number plus the way from the light to there times the first three.
    pub fn cone(&self) -> (Vec3, f32) {
        self.beam.map_or((Vec3::ZERO, 1.0), |beam| {
            let steep = 1.0 / (beam.full - beam.edge);
            (beam.direction * steep, -beam.edge * steep)
        })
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
    /// Used instead of the vertices of the mesh in this draw, as many and in the
    /// same order. Empty for those of the mesh.
    pub vertices: &'a [ModelVertex],
    /// Which of `Frame::lights` shine on it: the first if the lowest bit is set, and so on.
    /// The fewer, the faster.
    pub lights: u8,
}

impl Draw<'_> {
    /// Those of `Frame::lights` that shine on it. Backends leave out the bits of lights that
    /// are not there.
    pub fn lit_by(&self, lights: &[Light]) -> u8 {
        match self.material {
            Material::Unlit { .. } => 0,
            _ => self.lights & (1u16 << lights.len().min(MAX_LIGHTS)).wrapping_sub(1) as u8,
        }
    }

    /// Backends call this before they draw it. `vertices` is how many the mesh
    /// has, and `bones` is what `ModelMeshData::validate` returned, or 0 for a
    /// mesh from `create_mesh`.
    pub fn validate(&self, vertices: usize, bones: usize) -> Result<(), RenderError> {
        if matches!(self.material, Material::Model { .. }) != (bones > 0) {
            return Err(RenderError::InvalidData("material for another mesh"));
        }
        if let Material::Mark { alpha, .. } = self.material {
            let valid = alpha.is_finite() && (0.0..=1.0).contains(&alpha);
            if !valid {
                return Err(RenderError::InvalidData("mark alpha out of range"));
            }
        }
        if self.bones.len() < bones || self.bones.len() > MAX_BONES {
            return Err(RenderError::InvalidData("bone count out of range"));
        }
        if self.vertices.is_empty() {
            return Ok(());
        }
        if bones == 0 {
            return Err(RenderError::InvalidData("vertices for a mesh of a map"));
        }
        if self.vertices.len() != vertices {
            return Err(RenderError::InvalidData(
                "another vertex count than the mesh",
            ));
        }
        if bones_of(self.vertices) > self.bones.len() {
            return Err(RenderError::InvalidData("bone past the last one"));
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

    /// Right and up unit vectors of the camera in world space.
    pub fn axes(&self) -> (Vec3, Vec3) {
        let view = self.view();
        (view.row(0).truncate(), view.row(1).truncate())
    }

    /// The ways to look for the middle of a picture, and how they change from there
    /// to its right and to its upper edge. They are not 1 long.
    pub fn rays(&self, aspect: f32) -> [Vec3; 3] {
        let view = self.view();
        let up = (self.fov_y / 2.0).tan();
        let right = view.row(0).truncate() * up * aspect;
        [-view.row(2).truncate(), right, view.row(1).truncate() * up]
    }
}

/// How a sprite mixes with what was drawn behind it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blend {
    /// Its alpha is the share of its color; what is behind keeps the rest.
    Alpha,
    /// Its color times its alpha is added to what is behind, up to white.
    Add,
    /// What is behind is multiplied by its color, weighted by its alpha.
    Multiply,
}

/// A flat picture that always faces the camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sprite {
    /// Where its middle is, in world space.
    pub position: Vec3,
    /// Width and height, in metres. Both are greater than 0.
    pub size: [f32; 2],
    pub texture: TextureId,
    /// Red, green, blue and alpha from 0 to 1, multiplied with the texture.
    pub color: [f32; 4],
    /// Multiplies the color before clamping to white. 1 leaves it as it is,
    /// and more makes it brighter.
    pub brightness: f32,
    pub blend: Blend,
}

impl Sprite {
    /// Backends call this before they draw it.
    pub fn validate(&self) -> Result<(), RenderError> {
        let positive = |s: &f32| s.is_finite() && *s > 0.0;
        let unit = |c: &f32| c.is_finite() && (0.0..=1.0).contains(c);
        let valid = self.position.is_finite()
            && self.size.iter().all(positive)
            && self.color.iter().all(unit)
            && self.brightness.is_finite()
            && self.brightness >= 0.0;
        match valid {
            true => Ok(()),
            false => Err(RenderError::InvalidData("sprite out of range")),
        }
    }

    /// The four corners of the sprite facing `camera` (`[TL, BL, BR, TR]`) and their UVs.
    /// Triangles `(0, 1, 2)` and `(0, 2, 3)` face the camera counter-clockwise.
    pub fn corners(&self, camera: &Camera) -> ([Vec3; 4], [[f32; 2]; 4]) {
        let (right, up) = camera.axes();
        let (hw, hh) = (self.size[0] * 0.5, self.size[1] * 0.5);
        let positions = [
            self.position - right * hw + up * hh,
            self.position - right * hw - up * hh,
            self.position + right * hw - up * hh,
            self.position + right * hw + up * hh,
        ];
        let uvs = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
        (positions, uvs)
    }
}

/// What is infinitely far away in every direction. Everything else is drawn in
/// front of it, and fog hides it. For a way to look `way`, 1 long:
///
/// 1. The color goes from `horizon` to `top`, by `1 - (1 - way.z)²`.
/// 2. The sun is added, at most up to white.
/// 3. The panorama is blended with it.
/// 4. Below the horizon, all that goes over to `ground`: smoothly, until `way.z`
///    is `-Sky::HAZE`. Until there, it is as right at the horizon.
///
/// "Smoothly" is `t² * (3 - 2t)`, where `t` goes from 0 to 1.
#[derive(Clone, Copy, Debug)]
pub struct Sky {
    pub horizon: [f32; 3],
    pub top: [f32; 3],
    pub ground: [f32; 3],
    pub sun: Option<SkySun>,
    pub panorama: Option<Panorama>,
}

/// With `far`, the distance between `way` and `towards`, its color counts once
/// inside `DISC` and smoothly fades until `EDGE`. The glow around it adds
/// `GLOW_SHARE * (1 - far / GLOW)⁴`.
#[derive(Clone, Copy, Debug)]
pub struct SkySun {
    /// 1 long.
    pub towards: Vec3,
    pub color: [f32; 3],
}

/// A picture that goes once around the horizon, with its lower edge on it and its
/// middle where `yaw` is 0. Its largest version is read everywhere, so it needs
/// no smaller ones. Its alpha says how much it hides, and in its upper quarter it
/// also fades out evenly.
#[derive(Clone, Copy, Debug)]
pub struct Panorama {
    /// Wraps `Around`.
    pub texture: TextureId,
    /// How far up it reaches, in radians: at most a quarter turn.
    pub height: f32,
}

impl Sky {
    pub const HAZE: f32 = 0.15;
}

impl SkySun {
    pub const DISC: f32 = 0.022;
    pub const EDGE: f32 = 0.03;
    pub const GLOW: f32 = 0.7;
    pub const GLOW_SHARE: f32 = 0.5;
}

/// Hides everything behind its color, more with the distance along the way the
/// camera looks. Backends mix it into the color of each surface before that is
/// blended, and not into the overlay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fog {
    pub color: [f32; 3],
    /// The share of the fog right in front of the camera, from 0 to 1. It grows
    /// evenly from there.
    pub near: f32,
    /// In metres. From there on, nothing but the fog is left.
    pub end: f32,
}

impl Fog {
    /// Its share right in front of the camera, and how much it grows each metre.
    /// Without fog, nothing.
    pub fn shares(fog: Option<Self>) -> [f32; 2] {
        fog.map_or([0.0; 2], |fog| [fog.near, (1.0 - fog.near) / fog.end])
    }
}

pub struct Frame<'a> {
    pub camera: Camera,
    /// Where in the picture to show what the camera sees: left, top, right and
    /// bottom in pixels. `None` is everywhere. The overlay is not limited to it.
    pub area: Option<[u32; 4]>,
    /// What is seen where nothing is drawn, without a sky. With fog, that is its
    /// color instead.
    pub clear: [f32; 3],
    pub sky: Option<Sky>,
    pub fog: Option<Fog>,
    /// At most `MAX_LIGHTS`.
    pub lights: &'a [Light],
    pub draws: &'a [Draw<'a>],
    pub sprites: &'a [Sprite],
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

/// Something to draw after what comes before it in the order.
#[derive(Clone, Debug)]
pub enum Step<'a> {
    Draw {
        draw: &'a Draw<'a>,
        /// Which indices of its mesh: one piece, several that follow each other, or all.
        indices: Range<u32>,
    },
    Sprite(&'a Sprite),
}

impl<'a> Step<'a> {
    fn try_extend(&mut self, next: &Step<'a>) -> bool {
        let Step::Draw { draw, indices } = self else {
            return false;
        };
        let Step::Draw {
            draw: other,
            indices: next,
        } = next
        else {
            return false;
        };
        if std::ptr::eq(*draw, *other) && indices.end == next.start {
            indices.end = next.end;
            true
        } else {
            false
        }
    }
}

/// Neighbours of the same draw, which a backend can draw with a single call.
/// Each sprite is its own run of one step.
pub fn runs<'s, 'a>(order: &'s [Step<'a>]) -> impl Iterator<Item = &'s [Step<'a>]> {
    order.chunk_by(|a, b| match (a, b) {
        (Step::Draw { draw: a, .. }, Step::Draw { draw: b, .. }) => std::ptr::eq(*a, *b),
        _ => false,
    })
}

impl<'a> Frame<'a> {
    /// Backends call this before they draw anything.
    pub fn validate(&self) -> Result<(), RenderError> {
        if self.lights.len() > MAX_LIGHTS {
            return Err(RenderError::InvalidData("too many lights"));
        }
        self.lights.iter().try_for_each(Light::validate)?;
        self.sprites.iter().try_for_each(Sprite::validate)?;
        self.overlay.validate()
    }

    /// The left and top edge of `area`, and its width and height. It is always
    /// inside a picture of this size and at least one pixel large.
    pub fn area_in(&self, width: u32, height: u32) -> [u32; 4] {
        let [left, top, right, bottom] = self.area.unwrap_or([0, 0, width, height]);
        let (left, top) = (left.min(width - 1), top.min(height - 1));
        let (right, bottom) = (right.min(width), bottom.min(height));
        let size = |from, to: u32| to.saturating_sub(from).max(1);
        [left, top, size(left, right), size(top, bottom)]
    }

    /// The color of the picture before anything is drawn.
    pub fn background(&self) -> [f32; 3] {
        self.fog.map_or(self.clear, |fog| fog.color)
    }

    /// The sky, unless fog hides it.
    pub fn visible_sky(&self) -> Option<&Sky> {
        self.sky.as_ref().filter(|_| self.fog.is_none())
    }

    /// The order in which every backend draws, after the sky: first what is not blended, as
    /// listed; then marks, as listed; then the pieces of blended draws and sprites, from the
    /// furthest to the nearest. What counts is the distance from the camera to the middle of the
    /// piece or sprite, wherever its bones or the vertices of the draw move it, and equally far
    /// ones stay as listed. So a piece of a blended mesh should be flat, and not reach through
    /// another.
    ///
    /// Water is level, so whatever is on its other side is behind it, however
    /// large it is. Only what reaches through it can be wrong.
    ///
    /// `pieces` returns what `measured` did for a mesh. `runs` joins the steps.
    pub fn in_order<'m>(&self, pieces: impl Fn(MeshId) -> Option<&'m [Piece]>) -> Vec<Step<'a>> {
        // Backends report a mesh that does not exist.
        const MISSING: &[Piece] = &[Piece {
            middle: Vec3::ZERO,
            indices: 0..0,
        }];
        let pieces = |draw: &Draw| pieces(draw.mesh).unwrap_or(MISSING);
        let mut opaque = Vec::new();
        let mut marks = Vec::new();
        let mut blended_draws = Vec::new();
        for draw in self.draws {
            if draw.material.transparency() != Transparency::Blended {
                opaque.push(draw);
            } else if draw.material.is_mark() {
                marks.push(draw);
            } else {
                blended_draws.push(draw);
            }
        }
        let all = |draw| Step::Draw {
            draw,
            indices: 0..pieces(draw).last().map_or(0, |piece| piece.indices.end),
        };
        let mut order: Vec<_> = opaque.into_iter().chain(marks).map(all).collect();
        let eye = self.camera.position;
        let places = |draw: &'a Draw<'a>| {
            let place = move |piece: &'m Piece| {
                let place = draw.transform.transform_point3(piece.middle);
                let indices = piece.indices.clone();
                (place, Step::Draw { draw, indices })
            };
            pieces(draw).iter().map(place)
        };
        let sprite = |s: &'a Sprite| (s.position, Step::Sprite(s));
        let sprites = self.sprites.iter().map(sprite);
        let draws = blended_draws.into_iter().flat_map(places);
        let blended: Vec<_> = draws.chain(sprites).collect();
        let is_water = |step: &Step| match step {
            Step::Draw { draw, .. } => matches!(draw.material, Material::Water { .. }),
            Step::Sprite(_) => false,
        };
        let waters = blended.iter().filter(|(_, step)| is_water(step));
        let mut levels: Vec<f32> = waters.map(|(place, _)| place.z).collect();
        levels.sort_by(f32::total_cmp);
        levels.dedup();
        // Twice the number of waters in front of it, and 1 more for water itself,
        // because it is behind everything else that is behind the same ones.
        let layer = |place: Vec3, step: &Step| {
            let (low, high) = (place.z.min(eye.z), place.z.max(eye.z));
            let between = levels.iter().filter(|&&z| low < z && z < high).count();
            2 * between + usize::from(is_water(step))
        };
        let mut blended: Vec<_> = blended
            .into_iter()
            .map(|(place, step)| (layer(place, &step), place.distance_squared(eye), step))
            .collect();
        blended.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)));
        for (.., step) in blended {
            if !order.last_mut().is_some_and(|l| l.try_extend(&step)) {
                order.push(step);
            }
        }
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
            Self::Unavailable(why) => write!(f, "cannot draw: {why}"),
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
    /// Replaces whole rows of a texture without smaller versions, as many as `rgba` has.
    /// The first row of a texture is 0. Later frames show the new ones.
    fn update_texture_rows(
        &mut self,
        id: TextureId,
        first_row: u32,
        rgba: &[u8],
    ) -> Result<(), RenderError>;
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
pub trait NativeWindow: HasWindowHandle + HasDisplayHandle + Send + Sync {
    /// Whether `before_present` waits for the screen. Then the backend must not wait for it
    /// too. It could wait forever if nobody sees the window, and everything else in the
    /// program with it.
    fn keeps_pace(&self) -> bool {
        false
    }
    /// A backend calls this right before it hands a picture to the system. It can take
    /// until the screen has shown the one before, so let the graphics card start first.
    fn before_present(&self) {}
}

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
        let reasons = reasons.join("; ");
        Err(RenderError::Unavailable(match name {
            Some(name) if reasons.is_empty() => {
                let known: Vec<_> = self.0.iter().map(|backend| backend.name).collect();
                let known = known.join(" and ");
                format!("this program has no renderer {name:?}, only {known}")
            }
            Some(_) => format!("this renderer does not work here. {reasons}"),
            None => format!("no renderer works on this computer. {reasons}"),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_light_gets_weaker_as_those_of_maps_do() {
        let all_around = Light {
            position: Vec3::Z * 2.0,
            color: Vec3::ONE,
            radius: 10.0,
            beam: None,
        };
        let below = |light: &Light, distance: f32| light.at(Vec3::Z * (2.0 - distance), Vec3::Z);
        assert!(below(&all_around, 0.01) > 0.99);
        assert!((below(&all_around, 2.0) - 0.5).abs() < 0.01);
        assert_eq!(below(&all_around, 10.0), 0.0);
        assert_eq!(below(&all_around, 50.0), 0.0);
        assert_eq!(all_around.at(Vec3::ZERO, Vec3::NEG_Z), 0.0);
        let spot = |direction| Light {
            beam: Some(Beam {
                direction,
                edge: 0.5,
                full: 0.8,
            }),
            ..all_around
        };
        assert_eq!(below(&spot(Vec3::NEG_Z), 2.0), below(&all_around, 2.0));
        assert_eq!(below(&spot(Vec3::X), 2.0), 0.0);
        for bad in [0.0, -1.0, f32::NAN] {
            let radius = Light {
                radius: bad,
                ..all_around
            };
            assert!(radius.validate().is_err());
        }
        assert!(all_around.validate().is_ok());
    }

    #[test]
    #[expect(clippy::single_range_in_vec_init)]
    fn blended_draws_come_last_and_from_far_to_near() {
        let draw = |mesh, transparency, x: f32| Draw {
            mesh: MeshId(mesh),
            material: Material::Lightmapped {
                albedo: TextureId(1),
                lightmap: TextureId(1),
                transparency,
                tint: Vec3::ONE,
                glow: Vec3::ZERO,
                uv_scale: 1.0,
                uv_offset: [0.0; 2],
            },
            transform: Mat4::from_translation(Vec3::X * x),
            bones: &[],
            vertices: &[],
            lights: 0,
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
            area: None,
            clear: [0.0; 3],
            sky: None,
            fog: None,
            draws: &draws,
            sprites: &[],
            overlay: &Overlay::default(),
            lights: &[],
        };
        // The last one is the nearest, but its middle is the furthest away.
        let piece = |middle, indices| Piece { middle, indices };
        let middle = piece(Vec3::ZERO, 0..3);
        let far = piece(Vec3::Y * 20.0, 0..3);
        let pieces = |mesh| match mesh {
            MeshId(6) => Some(std::slice::from_ref(&far)),
            _ => Some(std::slice::from_ref(&middle)),
        };
        let mesh_of = |step: &Step| match step {
            Step::Draw { draw, .. } => draw.mesh.0,
            Step::Sprite(_) => panic!("unexpected sprite"),
        };
        let indices_of = |step: &Step| match step {
            Step::Draw { indices, .. } => indices.clone(),
            Step::Sprite(_) => panic!("unexpected sprite"),
        };
        let order = frame.in_order(pieces);
        let meshes: Vec<_> = order.iter().map(mesh_of).collect();
        assert_eq!(meshes, [2, 5, 6, 3, 1, 4]);

        // Around the one at 2: behind it two that follow each other and one that doesn't, and
        // in front of it the last one.
        let many = [
            piece(Vec3::X * 2.0, 0..3),
            piece(Vec3::X * 7.0, 3..6),
            piece(Vec3::X * 6.0, 6..12),
            piece(Vec3::ZERO, 12..15),
        ];
        let pieces = |mesh| match mesh {
            MeshId(1) => Some(std::slice::from_ref(&middle)),
            _ => Some(&many[..]),
        };
        let draws = [
            draw(1, Transparency::Blended, 2.0),
            draw(2, Transparency::Blended, 1.0),
            draw(3, Transparency::None, 1.0),
        ];
        let frame = Frame {
            draws: &draws,
            ..frame
        };
        let order = frame.in_order(pieces);
        let runs = runs(&order).map(|run| {
            let indices = run.iter().map(indices_of);
            (mesh_of(&run[0]), indices.collect::<Vec<_>>())
        });
        assert_eq!(
            runs.collect::<Vec<_>>(),
            [
                (3, vec![0..15]),
                (2, vec![3..12, 0..3]),
                (1, vec![0..3]),
                (2, vec![12..15]),
            ]
        );
    }

    #[test]
    #[expect(clippy::single_range_in_vec_init)]
    fn pieces_are_all_triangles_of_a_mesh_in_order() {
        let corner = |x: f32| Vertex {
            position: [x, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0; 2],
            light_uv: [0.0; 2],
        };
        let vertices = [0.0, 1.0, 2.0, 9.0].map(corner);
        let mesh = |pieces| MeshData {
            vertices: &vertices,
            indices: &[0, 1, 2, 1, 2, 3, 2, 2, 2],
            pieces,
        };
        let middles = |pieces| {
            let mesh = mesh(pieces);
            mesh.validate().unwrap();
            let measured = mesh.measured().into_iter();
            measured
                .map(|p| (p.middle.x, p.indices))
                .collect::<Vec<_>>()
        };
        assert_eq!(middles(&[]), [(4.5, 0..9)]);
        assert_eq!(middles(&[0..3, 3..9]), [(1.0, 0..3), (5.0, 3..9)]);
        #[expect(clippy::reversed_empty_ranges)]
        let all_wrong: [&[Range<u32>]; 10] = [
            &[0..3],
            &[3..9],
            &[0..4, 4..9],
            &[0..3, 6..9],
            &[0..6, 3..9],
            &[3..9, 0..3],
            &[0..3, 3..3, 3..9],
            &[0..6, 6..3, 3..9],
            &[0..12],
            &[0..3, 3..u32::MAX],
        ];
        for wrong in all_wrong {
            let result = mesh(wrong).validate();
            assert!(
                matches!(result, Err(RenderError::InvalidData(_))),
                "{wrong:?}"
            );
        }
    }

    #[test]
    fn water_is_in_front_of_all_that_is_on_its_other_side() {
        let blended = |mesh, place: Vec3, is_water| Draw {
            mesh: MeshId(mesh),
            material: match is_water {
                true => Material::Water {
                    albedo: TextureId(1),
                    lightmap: TextureId(1),
                    glow: 0.0,
                    uv_scale: 1.0,
                    uv_offset: [0.0; 2],
                    wave: 0.0,
                },
                false => Material::Model {
                    albedo: TextureId(1),
                    color: [1.0; 4],
                    glow: Vec3::ZERO,
                    glow_map: None,
                    both_sides: false,
                    transparency: Transparency::Blended,
                    light: ModelLight {
                        towards: Vec3::Z,
                        shadow: Vec3::ONE,
                        direct: Vec3::ONE,
                    },
                },
            },
            transform: Mat4::from_translation(place),
            bones: &[],
            vertices: &[],
            lights: 0,
        };
        // The middles of the waters are far away, as those of large ones are.
        let draws = [
            blended(1, Vec3::new(50.0, 0.0, 0.0), true),
            blended(2, Vec3::new(1.0, 0.0, 2.0), false),
            blended(3, Vec3::new(9.0, 0.0, 2.0), false),
            blended(4, Vec3::new(1.0, 0.0, -1.0), false),
            blended(5, Vec3::new(-50.0, 0.0, -2.0), true),
            blended(6, Vec3::new(1.0, 0.0, -3.0), false),
        ];
        let order = |height| {
            let frame = Frame {
                camera: Camera {
                    position: Vec3::Z * height,
                    yaw: 0.0,
                    pitch: 0.0,
                    fov_y: 1.0,
                    near: 0.1,
                    far: 10.0,
                },
                area: None,
                clear: [0.0; 3],
                sky: None,
                fog: None,
                draws: &draws,
                sprites: &[],
                overlay: &Overlay::default(),
                lights: &[],
            };
            let middle = [Piece {
                middle: Vec3::ZERO,
                indices: 0..3,
            }];
            let order = frame.in_order(|_| Some(&middle));
            let mesh_of = |step: &Step| match step {
                Step::Draw { draw, .. } => draw.mesh.0,
                Step::Sprite(_) => panic!("unexpected sprite"),
            };
            let meshes = order.iter().map(mesh_of);
            meshes.collect::<Vec<_>>()
        };
        assert_eq!(order(3.0), [6, 5, 4, 1, 3, 2]);
        assert_eq!(order(-4.0), [3, 2, 1, 4, 5, 6]);
        // Between them, both are behind what is between them.
        assert_eq!(order(-0.5), [3, 2, 6, 5, 1, 4]);
    }

    #[test]
    fn sprite_validation_and_corners() {
        let valid = Sprite {
            position: Vec3::new(5.0, 0.0, 0.0),
            size: [2.0, 4.0],
            texture: TextureId(1),
            color: [1.0, 0.5, 0.0, 1.0],
            brightness: 1.5,
            blend: Blend::Alpha,
        };
        assert!(valid.validate().is_ok());
        assert!(
            Sprite {
                color: [0.0; 4],
                brightness: 0.0,
                blend: Blend::Add,
                ..valid
            }
            .validate()
            .is_ok()
        );
        let bad = [
            Sprite {
                position: Vec3::new(f32::NAN, 0.0, 0.0),
                ..valid
            },
            Sprite {
                position: Vec3::new(0.0, f32::INFINITY, 0.0),
                ..valid
            },
            Sprite {
                size: [0.0, 1.0],
                ..valid
            },
            Sprite {
                size: [1.0, 0.0],
                ..valid
            },
            Sprite {
                size: [-1.0, 1.0],
                ..valid
            },
            Sprite {
                size: [f32::NAN, 1.0],
                ..valid
            },
            Sprite {
                size: [1.0, f32::INFINITY],
                ..valid
            },
            Sprite {
                color: [-0.1, 1.0, 1.0, 1.0],
                ..valid
            },
            Sprite {
                color: [1.0, 1.1, 1.0, 1.0],
                ..valid
            },
            Sprite {
                color: [1.0, 1.0, f32::NAN, 1.0],
                ..valid
            },
            Sprite {
                color: [1.0, 1.0, 1.0, f32::INFINITY],
                ..valid
            },
            Sprite {
                brightness: -0.01,
                ..valid
            },
            Sprite {
                brightness: f32::NAN,
                ..valid
            },
            Sprite {
                brightness: f32::INFINITY,
                ..valid
            },
        ];
        for sprite in bad {
            assert!(matches!(
                sprite.validate(),
                Err(RenderError::InvalidData("sprite out of range"))
            ));
        }

        let camera = Camera {
            position: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            fov_y: 1.0,
            near: 0.1,
            far: 10.0,
        };
        let frame = Frame {
            camera,
            area: None,
            clear: [0.0; 3],
            sky: None,
            fog: None,
            lights: &[],
            draws: &[],
            sprites: &[bad[0]],
            overlay: &Overlay::default(),
        };
        assert!(matches!(
            frame.validate(),
            Err(RenderError::InvalidData("sprite out of range"))
        ));

        let (right, up) = camera.axes();
        assert!((right - Vec3::NEG_Y).length() < 1e-5);
        assert!((up - Vec3::Z).length() < 1e-5);
        let (corners, uvs) = valid.corners(&camera);
        let expected = [
            Vec3::new(5.0, 1.0, 2.0),
            Vec3::new(5.0, 1.0, -2.0),
            Vec3::new(5.0, -1.0, -2.0),
            Vec3::new(5.0, -1.0, 2.0),
        ];
        for (got, want) in corners.iter().zip(expected) {
            assert!((*got - want).length() < 1e-5, "{got} != {want}");
        }
        assert_eq!(uvs, [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]]);
        let normal = (corners[1] - corners[0]).cross(corners[2] - corners[0]);
        assert!(normal.x < 0.0);
    }

    #[test]
    fn mark_alpha_validation() {
        let mark = |alpha| Draw {
            mesh: MeshId(1),
            material: Material::Mark {
                albedo: TextureId(1),
                lightmap: TextureId(2),
                tint: Vec3::ONE,
                glow: Vec3::ZERO,
                alpha,
            },
            transform: Mat4::IDENTITY,
            bones: &[],
            vertices: &[],
            lights: 0,
        };
        let m = mark(0.5);
        assert_eq!(m.material.transparency(), Transparency::Blended);
        assert!(m.material.is_mark());
        assert!(
            !Material::Unlit {
                albedo: TextureId(1)
            }
            .is_mark()
        );
        for good in [0.0, 0.5, 1.0] {
            assert!(mark(good).validate(3, 0).is_ok());
        }
        for bad in [-0.01, 1.01, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(matches!(
                mark(bad).validate(3, 0),
                Err(RenderError::InvalidData("mark alpha out of range"))
            ));
        }
        assert!(matches!(
            mark(1.0).validate(3, 1),
            Err(RenderError::InvalidData("material for another mesh"))
        ));
    }

    #[test]
    fn marks_and_sprites_sort_in_order() {
        let draw = |mesh, material, place: Vec3| Draw {
            mesh: MeshId(mesh),
            material,
            transform: Mat4::from_translation(place),
            bones: &[],
            vertices: &[],
            lights: 0,
        };
        let mark = Material::Mark {
            albedo: TextureId(1),
            lightmap: TextureId(1),
            tint: Vec3::ONE,
            glow: Vec3::ZERO,
            alpha: 1.0,
        };
        let glass = Material::Lightmapped {
            albedo: TextureId(1),
            lightmap: TextureId(1),
            transparency: Transparency::Blended,
            tint: Vec3::ONE,
            glow: Vec3::ZERO,
            uv_scale: 1.0,
            uv_offset: [0.0; 2],
        };
        let solid = Material::Lightmapped {
            albedo: TextureId(1),
            lightmap: TextureId(1),
            transparency: Transparency::None,
            tint: Vec3::ONE,
            glow: Vec3::ZERO,
            uv_scale: 1.0,
            uv_offset: [0.0; 2],
        };
        let water = Material::Water {
            albedo: TextureId(1),
            lightmap: TextureId(1),
            glow: 0.0,
            uv_scale: 1.0,
            uv_offset: [0.0; 2],
            wave: 0.0,
        };
        let draws = [
            draw(1, mark, Vec3::new(1.0, 0.0, 3.0)),
            draw(2, glass, Vec3::new(1.0, 0.0, 2.0)),
            draw(
                3,
                Material::Unlit {
                    albedo: TextureId(1),
                },
                Vec3::new(10.0, 0.0, 3.0),
            ),
            draw(4, water, Vec3::new(50.0, 0.0, 0.0)),
            draw(5, mark, Vec3::new(20.0, 0.0, 3.0)),
            draw(6, glass, Vec3::new(5.0, 0.0, 2.0)),
            draw(7, solid, Vec3::new(2.0, 0.0, 3.0)),
            draw(8, glass, Vec3::new(1.0, 0.0, -1.0)),
        ];
        let sprite = |texture, position| Sprite {
            position,
            size: [1.0, 1.0],
            texture: TextureId(texture),
            color: [1.0; 4],
            brightness: 1.0,
            blend: Blend::Alpha,
        };
        let sprites = [
            sprite(10, Vec3::new(3.0, 0.0, 2.0)),
            sprite(11, Vec3::new(1.0, 0.0, -2.0)),
            sprite(12, Vec3::new(3.0, 0.0, 2.0)),
        ];
        let frame = Frame {
            camera: Camera {
                position: Vec3::Z * 3.0,
                yaw: 0.0,
                pitch: 0.0,
                fov_y: 1.0,
                near: 0.1,
                far: 100.0,
            },
            area: None,
            clear: [0.0; 3],
            sky: None,
            fog: None,
            lights: &[],
            draws: &draws,
            sprites: &sprites,
            overlay: &Overlay::default(),
        };
        let middle = [Piece {
            middle: Vec3::ZERO,
            indices: 0..3,
        }];
        let order = frame.in_order(|_| Some(&middle));
        #[derive(Debug, PartialEq)]
        enum Item {
            Draw(u32),
            Sprite(u32),
        }
        let item = |step: &Step| match step {
            Step::Draw { draw, .. } => Item::Draw(draw.mesh.0),
            Step::Sprite(s) => Item::Sprite(s.texture.0),
        };
        let items: Vec<_> = order.iter().map(item).collect();
        assert_eq!(
            items,
            [
                Item::Draw(3),
                Item::Draw(7),
                Item::Draw(1),
                Item::Draw(5),
                Item::Sprite(11),
                Item::Draw(8),
                Item::Draw(4),
                Item::Draw(6),
                Item::Sprite(10),
                Item::Sprite(12),
                Item::Draw(2),
            ]
        );
        assert_eq!(runs(&order).count(), 11);
    }
}
