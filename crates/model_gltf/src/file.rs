// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The container, and the numbers in it.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};

use assets::{Mistake, Model};
use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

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
    /// How much of each shape shows, instead of what the mesh says.
    pub weights: Option<Vec<f32>>,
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
    pub extras: Option<Value>,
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
    #[serde(default)]
    pub extensions: TargetExtensions,
}

#[derive(Default, Deserialize)]
pub struct TargetExtensions {
    #[serde(rename = "KHR_animation_pointer")]
    pub pointer: Option<Pointer>,
}

/// Where in the description the values are that an animation changes.
#[derive(Deserialize)]
pub struct Pointer {
    pub pointer: String,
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
    pub weights: Option<Vec<f32>>,
    pub extras: Option<Value>,
}

#[derive(Deserialize)]
pub struct Primitive {
    pub attributes: HashMap<String, usize>,
    pub indices: Option<usize>,
    pub material: Option<usize>,
    pub mode: Option<u32>,
    #[serde(default)]
    pub targets: Vec<Target>,
}

/// How far a shape moves the points and their normals.
#[derive(Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub struct Target {
    pub position: Option<usize>,
    pub normal: Option<usize>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Material {
    pub name: Option<String>,
    #[serde(default)]
    pub pbr_metallic_roughness: Colors,
    #[serde(default)]
    pub alpha_mode: AlphaMode,
    #[serde(default)]
    pub emissive_factor: [f32; 3],
    pub emissive_texture: Option<IgnoredAny>,
    #[serde(default)]
    pub extensions: MaterialExtensions,
}

#[derive(Default, Deserialize)]
pub struct MaterialExtensions {
    #[serde(rename = "KHR_materials_emissive_strength")]
    pub strength: Option<Strength>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Strength {
    #[serde(default = "one")]
    pub emissive_strength: f32,
}

fn one() -> f32 {
    1.0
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
    sparse: Option<Sparse>,
}

/// Numbers that replace some of the others, which are 0 if there are none.
#[derive(Deserialize)]
struct Sparse {
    count: u32,
    indices: SparsePart,
    values: SparsePart,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SparsePart {
    buffer_view: usize,
    #[serde(default)]
    byte_offset: u32,
    /// Only of the indices.
    #[serde(default)]
    component_type: u32,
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

/// How far a shape moves each point, or its normal.
pub struct Offsets<'a> {
    all: Option<Elements<'a>>,
    /// Which points, in order, and what they have instead.
    some: Option<(Elements<'a>, Elements<'a>)>,
}

impl<'a> File<'a> {
    pub fn read(file: &'a [u8]) -> Result<Self, Mistake> {
        let (json, data) = parts(file)?;
        let document = serde_json::from_slice(json)
            .map_err(|error| format!("is damaged: {}", printable(&error.to_string())))?;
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
        self.list(view, accessor.byte_offset, component, shape, accessor.count)
    }

    /// Numbers from a place in a view on.
    fn list(
        &self,
        view: usize,
        start: u32,
        component: u32,
        shape: &str,
        count: u32,
    ) -> Result<Elements<'a>, Mistake> {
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
        let count = count as usize;
        let bytes = bytes.get(start as usize..);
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

    /// Of a shape, for a part with `count` points. Those that it leaves out don't
    /// move.
    pub fn offsets(&self, index: Option<usize>, count: usize) -> Result<Offsets<'a>, Mistake> {
        let Some(index) = index else {
            return Ok(Offsets {
                all: None,
                some: None,
            });
        };
        let accessor = get(&self.document.accessors, index, "an accessor")?;
        if accessor.shape != "VEC3" || accessor.component_type != F32 || accessor.normalized {
            return Err("has numbers of a type that is not allowed there".into());
        }
        if accessor.count as usize != count {
            return Err("has a shape key that does not fit its points".into());
        }
        let list = |view, start| self.list(view, start, F32, "VEC3", accessor.count);
        let all = accessor.buffer_view.map(|v| list(v, accessor.byte_offset));
        let some = accessor.sparse.as_ref().map(|s| self.sparse(s));
        Ok(Offsets {
            all: all.transpose()?,
            some: some.transpose()?,
        })
    }

    fn sparse(&self, sparse: &Sparse) -> Result<(Elements<'a>, Elements<'a>), Mistake> {
        let Sparse {
            count,
            indices,
            values,
        } = sparse;
        let component = indices.component_type;
        if ![U8, U16, U32].contains(&component) {
            return Err("has numbers of a type that is not allowed there".into());
        }
        let start = indices.byte_offset;
        Ok((
            self.list(indices.buffer_view, start, component, "SCALAR", *count)?,
            self.list(values.buffer_view, values.byte_offset, F32, "VEC3", *count)?,
        ))
    }

    /// How many numbers of a list replace others. `Offsets` finds only those that
    /// are in order.
    pub fn check_sparse(&self, index: usize) -> Result<usize, Mistake> {
        let accessor = get(&self.document.accessors, index, "an accessor")?;
        let Some(sparse) = &accessor.sparse else {
            return Ok(0);
        };
        Model::check_offsets(sparse.count as usize)?;
        let (indices, _) = self.sparse(sparse)?;
        let mut next = 0;
        for at in 0..indices.count {
            let [index] = indices.whole::<1>(at)?;
            if index < next || index >= accessor.count {
                return Err("has a shape key whose points are out of order".into());
            }
            next = index.saturating_add(1);
        }
        Ok(indices.count)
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

/// The description and what accessors and pictures refer to.
fn parts(file: &[u8]) -> Result<(&[u8], &[u8]), Mistake> {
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
    let data = match rest {
        [] => &[],
        _ => match chunk(rest).ok_or_else(cut_short)? {
            (b"BIN\0", data, _) => data,
            _ => &[],
        },
    };
    Ok((json, data))
}

impl Offsets<'_> {
    pub fn at(&self, point: usize) -> Result<[f32; 3], Mistake> {
        if let Some((indices, values)) = &self.some {
            let (mut low, mut high) = (0, indices.count);
            while low < high {
                let middle = low + (high - low) / 2;
                match (indices.whole::<1>(middle)?[0] as usize).cmp(&point) {
                    Ordering::Less => low = middle + 1,
                    Ordering::Equal => return values.floats(middle),
                    Ordering::Greater => high = middle,
                }
            }
        }
        let all = self.all.as_ref().map(|all| all.floats(point));
        Ok(all.transpose()?.unwrap_or_default())
    }
}

/// What the engine itself wrote into something of the file. Other programs put
/// theirs beside it.
pub fn own_extras<T: DeserializeOwned>(extras: Option<&Value>) -> Result<Option<T>, Mistake> {
    let own = extras.and_then(|extras| extras.get("isotope"));
    let own = own.map(|own| serde_json::from_value(own.clone()));
    own.transpose().map_err(|error| {
        let error = printable(&error.to_string());
        format!("has something for this engine that is damaged: {error}").into()
    })
}

/// Who made a file, so that only its maker replaces it.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Mark {
    /// Which version of the source it is from, such as a hash of a .blend file.
    pub source: String,
    /// The version of what made it.
    pub importer: u32,
    /// If the file is a lighter copy: how heavy the source was. A damaged one doesn't
    /// change who made the file.
    #[serde(
        default,
        deserialize_with = "if_whole",
        skip_serializing_if = "Option::is_none"
    )]
    pub before: Option<Weight>,
}

impl Mark {
    /// Whether the same source and importer made both.
    pub fn is_up_to_date(&self, wanted: &Self) -> bool {
        (&self.source, self.importer) == (&wanted.source, wanted.importer)
    }
}

/// How heavy a model is. Files from strangers can say anything here.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub struct Weight {
    pub triangles: u32,
    /// Width or height of the largest texture, in pixels.
    pub texture_size: u32,
    pub bones: u32,
}

fn if_whole<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Weight>, D::Error> {
    let value = Value::deserialize(value)?;
    Ok(serde_json::from_value(value).ok())
}

/// The mark in a .glb file, without reading the model. `None` if it has none or is
/// damaged.
pub fn mark(file: &[u8]) -> Option<Mark> {
    #[derive(Deserialize)]
    struct Marked {
        asset: Asset,
    }
    #[derive(Deserialize)]
    struct Asset {
        extras: Option<Value>,
    }
    let (json, _) = parts(file).ok()?;
    let marked: Marked = serde_json::from_slice(json).ok()?;
    own_extras(marked.asset.extras.as_ref()).ok()?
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
