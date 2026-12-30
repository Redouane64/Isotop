// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The container, and the numbers in it.

use std::collections::{BTreeMap, HashMap};

use assets::Mistake;
use serde::Deserialize;
use serde::de::IgnoredAny;

/// The description takes up to 100 times as much memory once it is read. Even for
/// the most detailed model, a few hundred kB are enough.
const MAX_JSON_BYTES: usize = 1024 * 1024;

pub const EXPORT_AGAIN: &str = "export it from Blender again, as glTF Binary (.glb)";

/// Only what models use. The rest of the file is ignored.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    #[serde(default)]
    pub extensions_required: Vec<String>,
    #[serde(default)]
    pub scene: usize,
    #[serde(default)]
    pub scenes: Vec<Scene>,
    #[serde(default)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub meshes: Vec<Mesh>,
    #[serde(default)]
    pub materials: Vec<Material>,
    #[serde(default)]
    pub textures: Vec<Texture>,
    #[serde(default)]
    pub images: Vec<Image>,
    #[serde(default)]
    pub skins: Vec<Skin>,
    #[serde(default)]
    pub animations: Vec<Animation>,
    #[serde(default)]
    accessors: Vec<Accessor>,
    #[serde(default)]
    buffer_views: Vec<BufferView>,
    #[serde(default)]
    buffers: Vec<Buffer>,
}

#[derive(Deserialize)]
pub struct Scene {
    #[serde(default)]
    pub nodes: Vec<usize>,
}

#[derive(Deserialize)]
pub struct Node {
    pub name: Option<String>,
    #[serde(default)]
    pub children: Vec<usize>,
    pub mesh: Option<usize>,
    pub skin: Option<usize>,
    pub camera: Option<usize>,
    /// Such as a light.
    #[serde(default)]
    pub extensions: BTreeMap<String, IgnoredAny>,
    pub matrix: Option<[f32; 16]>,
    pub translation: Option<[f32; 3]>,
    pub rotation: Option<[f32; 4]>,
    pub scale: Option<[f32; 3]>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Skin {
    pub joints: Vec<usize>,
    pub inverse_bind_matrices: Option<usize>,
}

#[derive(Deserialize)]
pub struct Animation {
    pub name: Option<String>,
    #[serde(default)]
    pub channels: Vec<Channel>,
    #[serde(default)]
    pub samplers: Vec<Sampler>,
}

#[derive(Deserialize)]
pub struct Channel {
    pub sampler: usize,
    pub target: AnimationTarget,
}

#[derive(Deserialize)]
pub struct AnimationTarget {
    pub node: Option<usize>,
    pub path: String,
}

#[derive(Deserialize)]
pub struct Sampler {
    pub input: usize,
    pub output: usize,
    pub interpolation: Option<String>,
}

#[derive(Deserialize)]
pub struct Mesh {
    pub primitives: Vec<Primitive>,
}

#[derive(Deserialize)]
pub struct Primitive {
    pub attributes: HashMap<String, usize>,
    pub indices: Option<usize>,
    pub material: Option<usize>,
    pub mode: Option<u32>,
    #[serde(default)]
    pub targets: Vec<IgnoredAny>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Material {
    pub name: Option<String>,
    #[serde(default)]
    pub pbr_metallic_roughness: Colors,
    #[serde(default)]
    pub alpha_mode: AlphaMode,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Colors {
    pub base_color_factor: Option<[f32; 4]>,
    pub base_color_texture: Option<TextureInfo>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextureInfo {
    pub index: usize,
    #[serde(default)]
    pub tex_coord: u32,
    #[serde(default)]
    pub extensions: HashMap<String, IgnoredAny>,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum AlphaMode {
    #[default]
    Opaque,
    Mask,
    Blend,
}

#[derive(Deserialize)]
pub struct Texture {
    pub source: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Image {
    uri: Option<IgnoredAny>,
    buffer_view: Option<usize>,
    mime_type: Option<String>,
}

#[derive(Deserialize)]
struct Buffer {
    uri: Option<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BufferView {
    buffer: usize,
    #[serde(default)]
    byte_offset: u32,
    byte_length: u32,
    byte_stride: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Accessor {
    buffer_view: Option<usize>,
    #[serde(default)]
    byte_offset: u32,
    component_type: u32,
    #[serde(default)]
    normalized: bool,
    count: u32,
    #[serde(rename = "type")]
    shape: String,
    sparse: Option<IgnoredAny>,
}

/// A whole .glb file.
pub struct File<'a> {
    pub document: Document,
    /// What accessors and pictures refer to.
    data: &'a [u8],
}

/// Points of a mesh, or the corners of its triangles.
pub struct Elements<'a> {
    pub count: usize,
    component: u32,
    /// Starts at the first one.
    bytes: &'a [u8],
    stride: usize,
}

impl<'a> File<'a> {
    pub fn read(file: &'a [u8]) -> Result<Self, Mistake> {
        let not_glb = || Mistake::with_fix("is not a glTF Binary file", EXPORT_AGAIN);
        let (header, _) = file.split_first_chunk::<12>().ok_or_else(not_glb)?;
        let [magic, version, length] = [0, 1, 2].map(|i| header.as_chunks::<4>().0[i]);
        if &magic != b"glTF" {
            return Err(not_glb());
        }
        let version = u32::from_le_bytes(version);
        if version != 2 {
            let message = format!("is glTF {version}, but only glTF 2 can be read");
            return Err(Mistake::with_fix(message, EXPORT_AGAIN));
        }
        let cut_short = || Mistake::with_fix("is cut short", EXPORT_AGAIN);
        let file = file.get(..u32::from_le_bytes(length) as usize);
        let rest = file.and_then(|file| file.get(12..)).ok_or_else(cut_short)?;
        let (kind, json, rest) = chunk(rest).ok_or_else(cut_short)?;
        if kind != b"JSON" {
            return Err("does not start with its description".into());
        }
        if json.len() > MAX_JSON_BYTES {
            return Err(Mistake::with_fix(
                format!("has a description of more than {MAX_JSON_BYTES} bytes"),
                "split it into several models",
            ));
        }
        let document = serde_json::from_slice(json)
            .map_err(|error| format!("is damaged: {}", printable(&error.to_string())))?;
        let data = match rest {
            [] => &[],
            _ => match chunk(rest).ok_or_else(cut_short)? {
                (b"BIN\0", data, _) => data,
                _ => &[],
            },
        };
        Ok(Self { document, data })
    }

    fn view(&self, index: usize) -> Result<(&'a [u8], &BufferView), Mistake> {
        let view = get(&self.document.buffer_views, index, "a buffer view")?;
        let buffer = get(&self.document.buffers, view.buffer, "a buffer")?;
        // Only the first buffer can be in this file.
        if buffer.uri.is_some() || view.buffer != 0 {
            return Err(outside("numbers"));
        }
        let rest = self.data.get(view.byte_offset as usize..);
        let bytes = rest.and_then(|rest| rest.get(..view.byte_length as usize));
        Ok((bytes.ok_or("refers to data past its end")?, view))
    }

    /// `components` are the types of numbers that the caller can use.
    pub fn elements(
        &self,
        index: usize,
        shape: &str,
        components: &[u32],
    ) -> Result<Elements<'a>, Mistake> {
        self.numbers(index, shape, components, shape != "SCALAR")
    }

    /// Which four bones of its skin each point follows.
    pub fn joints(&self, index: usize) -> Result<Elements<'a>, Mistake> {
        self.numbers(index, "VEC4", &[U8, U16], false)
    }

    /// With `shares`, whole numbers must stand for shares of the largest one.
    fn numbers(
        &self,
        index: usize,
        shape: &str,
        components: &[u32],
        shares: bool,
    ) -> Result<Elements<'a>, Mistake> {
        let accessor = get(&self.document.accessors, index, "an accessor")?;
        let component = accessor.component_type;
        let normalized = shares && matches!(component, U8 | U16);
        if accessor.shape != shape
            || !components.contains(&component)
            || accessor.normalized != normalized
        {
            return Err("has numbers of a type that is not allowed there".into());
        }
        let (None, Some(view)) = (&accessor.sparse, accessor.buffer_view) else {
            return Err(Mistake::with_fix(
                "keeps its numbers in a way that can't be read (sparse)",
                EXPORT_AGAIN,
            ));
        };
        let (bytes, view) = self.view(view)?;
        let parts = match shape {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            _ => 16,
        };
        let size = parts * component_bytes(component);
        let stride = view.byte_stride.map_or(size, |stride| stride as usize);
        let count = accessor.count as usize;
        let bytes = bytes.get(accessor.byte_offset as usize..);
        let needed = count.saturating_sub(1).checked_mul(stride);
        let needed = needed.and_then(|bytes| bytes.checked_add(size));
        match (bytes, needed) {
            (Some(bytes), Some(needed)) if stride >= size && needed <= bytes.len() => {
                Ok(Elements {
                    count,
                    component,
                    bytes,
                    stride,
                })
            }
            _ => Err("refers to data past its end".into()),
        }
    }

    /// The ending that a file with this picture would have, and the picture.
    pub fn picture(&self, index: usize) -> Result<(&'static str, &'a [u8]), Mistake> {
        let image = get(&self.document.images, index, "a picture")?;
        let (None, Some(view)) = (&image.uri, image.buffer_view) else {
            return Err(outside("pictures"));
        };
        let ending = match image.mime_type.as_deref() {
            Some("image/png") => "png",
            Some("image/jpeg") => "jpg",
            _ => return Err("has a picture of an unknown type".into()),
        };
        Ok((ending, self.view(view)?.0))
    }
}

pub const U8: u32 = 5121;
pub const U16: u32 = 5123;
pub const U32: u32 = 5125;
pub const F32: u32 = 5126;

fn component_bytes(component: u32) -> usize {
    match component {
        U8 => 1,
        U16 => 2,
        _ => 4,
    }
}

impl Elements<'_> {
    fn bytes(&self, index: usize) -> Result<&[u8], Mistake> {
        match index < self.count {
            true => Ok(&self.bytes[index * self.stride..]),
            false => Err("has a triangle with a corner that does not exist".into()),
        }
    }

    /// Whole numbers become shares of the largest one.
    pub fn floats<const N: usize>(&self, index: usize) -> Result<[f32; N], Mistake> {
        let bytes = self.bytes(index)?;
        Ok(std::array::from_fn(|i| match self.component {
            U8 => f32::from(bytes[i]) / 255.0,
            U16 => f32::from(u16::from_le_bytes(bytes.as_chunks().0[i])) / 65535.0,
            _ => f32::from_le_bytes(bytes.as_chunks().0[i]),
        }))
    }

    pub fn whole<const N: usize>(&self, index: usize) -> Result<[u32; N], Mistake> {
        let bytes = self.bytes(index)?;
        Ok(std::array::from_fn(|i| match self.component {
            U8 => bytes[i].into(),
            U16 => u16::from_le_bytes(bytes.as_chunks().0[i]).into(),
            _ => u32::from_le_bytes(bytes.as_chunks().0[i]),
        }))
    }
}

/// Its type, its content and what follows.
fn chunk(bytes: &[u8]) -> Option<(&[u8; 4], &[u8], &[u8])> {
    let (length, rest) = bytes.split_first_chunk()?;
    let (kind, rest) = rest.split_first_chunk()?;
    let (content, rest) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
    Some((kind, content, rest))
}

fn outside(what: &str) -> Mistake {
    Mistake::with_fix(format!("keeps its {what} outside the file"), EXPORT_AGAIN)
}

pub fn get<'a, T>(list: &'a [T], index: usize, what: &str) -> Result<&'a T, Mistake> {
    let found = list.get(index);
    found.ok_or_else(|| format!("refers to {what} that does not exist").into())
}

/// Text of the file, for a message.
pub fn printable(text: &str) -> String {
    let shown = |c: char| if c.is_control() { ' ' } else { c };
    text.chars().take(200).map(shown).collect()
}

/// The name of a bone or animation, or one made of `what` and its number.
pub fn name_or(name: Option<&str>, what: &str, index: usize) -> String {
    match name.map(printable).filter(|name| !name.is_empty()) {
        Some(name) => name,
        None => format!("{what}_{index}"),
    }
}
