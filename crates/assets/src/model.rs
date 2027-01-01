// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use glam::{Mat3, Mat4, Vec3};

use crate::rest::Rest;
use crate::skeleton::flag;
use crate::{Asset, Look, Material, Mistake, Offset, Skeleton, Skin, Texture, Transparency};

/// Something with a shape, such as a chair. In metres, with +Z up.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    /// One for each material.
    pub meshes: Vec<Mesh>,
    pub textures: Vec<Texture>,
    /// None if nothing can move or change its points.
    pub skeleton: Option<Skeleton>,
}

/// The triangles of a model that look alike.
#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    /// What the author called it, as [`Material::is_name`] allows it.
    pub material: String,
    /// Which of `Model::textures` it shows.
    pub texture: u32,
    pub transparency: Transparency,
    /// What its material does to the texture.
    pub look: Look,
    /// Which of `Model::textures` the glow of its look is multiplied with, such as for the
    /// windows of a house. Read at the same place as `texture`. None glows evenly.
    pub glow_texture: Option<u32>,
    /// Whether the backs of its triangles show too, lit as what they face. Importers leave it
    /// out where nobody could see them, because it can take twice as long to draw.
    pub both_sides: bool,
    /// Which of `Skeleton::looks` it shows instead of `look`.
    pub moving_look: Option<u8>,
    /// Where they are while no bone or shape moves them.
    pub points: Vec<Point>,
    /// One for each of `points` if they have colors, or else empty. Red, green, blue and
    /// alpha, which the texture is multiplied with. As pictures have them, and not in
    /// proportion to light.
    pub colors: Vec<[u8; 4]>,
    /// One for each of `points` if the model has a skeleton, or else empty.
    pub skins: Vec<Skin>,
    /// For each of `Skeleton::shapes`, the points that it moves, in order.
    pub shapes: Vec<Vec<Offset>>,
    /// Each names three of `points`, counter-clockwise seen from the front.
    pub triangles: Vec<[u32; 3]>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub position: [f32; 3],
    /// Away from the surface, with a length of 1.
    pub normal: [f32; 3],
    /// Where it is on the texture: (0, 0) is the top left corner, and (1, 1) the
    /// bottom right one.
    pub uv: [f32; 2],
}

const POINT_BYTES: usize = 32;
const SKIN_BYTES: usize = 12;
/// In an engine file. There are never so many looks.
const NO_LOOK: u8 = u8::MAX;
const NO_TEXTURE: u32 = u32::MAX;

impl Model {
    /// Hard limits, which no setting can raise.
    pub const MAX_TRIANGLES: usize = 50_000;
    /// Importers can read a more detailed one, but only to reduce it.
    pub const MAX_SOURCE_TRIANGLES: usize = 1_000_000;
    pub const MAX_MATERIALS: usize = 64;
    /// One picture for the color of each material, and one for its glow.
    pub const MAX_TEXTURES: usize = 2 * Self::MAX_MATERIALS;
    /// Of all textures together, as many as two of the largest have.
    pub const MAX_PIXELS: u64 = 2 * (Texture::MAX_SIZE as u64).pow(2);
    /// Of all shapes together. A cloth of 3,000 points, recorded for 10 seconds with
    /// 30 pictures a second.
    pub const MAX_OFFSETS: usize = 1_000_000;
    /// Metres from its origin, in every direction.
    pub const MAX_POSITION: f32 = 1000.0;
    /// How often a texture may repeat.
    pub const MAX_UV: f32 = 10_000.0;

    /// Checks everything.
    pub fn new(
        meshes: Vec<Mesh>,
        textures: Vec<Texture>,
        skeleton: Option<Skeleton>,
    ) -> Result<Self, Mistake> {
        let model = Self::new_source(meshes, textures, skeleton)?;
        Self::check_triangles(model.triangles())?;
        Ok(model)
    }

    /// Checks everything, but allows more triangles than a game can use.
    pub fn new_source(
        meshes: Vec<Mesh>,
        textures: Vec<Texture>,
        skeleton: Option<Skeleton>,
    ) -> Result<Self, Mistake> {
        let triangles = meshes.iter().map(|mesh| mesh.triangles.len()).sum();
        Self::check_source_triangles(triangles)?;
        if meshes.len() > Self::MAX_MATERIALS || textures.len() > Self::MAX_TEXTURES {
            return Err(Mistake::with_fix(
                format!("has more than {} materials", Self::MAX_MATERIALS),
                "use the same material for more of its parts",
            ));
        }
        Self::check_textures(&textures)?;
        if let Some(skeleton) = &skeleton {
            skeleton.check()?;
        }
        let shapes = meshes.iter().flat_map(|mesh| &mesh.shapes);
        Self::check_offsets(shapes.map(Vec::len).sum())?;
        for mesh in &meshes {
            mesh.check(textures.len(), skeleton.as_ref())?;
        }
        Ok(Self {
            meshes,
            textures,
            skeleton,
        })
    }

    /// Importers call this before they make room for the triangles.
    pub fn check_triangles(count: usize) -> Result<(), Mistake> {
        let fix = "make a lighter one with the command reduce-model";
        few_triangles(count, Self::MAX_TRIANGLES, fix)
    }

    /// The same, for a model that is only read to reduce it.
    pub fn check_source_triangles(count: usize) -> Result<(), Mistake> {
        let fix = "reduce it, in Blender with the modifier Decimate";
        few_triangles(count, Self::MAX_SOURCE_TRIANGLES, fix)
    }

    /// Importers call this before they make room for more of them.
    pub fn check_offsets(count: usize) -> Result<(), Mistake> {
        match count <= Self::MAX_OFFSETS {
            true => Ok(()),
            false => Err(Mistake::with_fix(
                format!(
                    "has shape keys that move more than {} points together",
                    Self::MAX_OFFSETS
                ),
                "use fewer points or shape keys, or record a cloth for a shorter time",
            )),
        }
    }

    pub fn triangles(&self) -> usize {
        self.meshes.iter().map(|mesh| mesh.triangles.len()).sum()
    }

    /// Importers call this after each texture, before they read the next.
    pub fn check_textures(textures: &[Texture]) -> Result<(), Mistake> {
        let pixels = |t: &Texture| u64::from(t.width) * u64::from(t.height);
        match textures.iter().map(pixels).sum::<u64>() > Self::MAX_PIXELS {
            false => Ok(()),
            true => Err(Mistake::with_fix(
                format!(
                    "has pictures with more than {} pixels together",
                    Self::MAX_PIXELS
                ),
                "make its pictures smaller",
            )),
        }
    }

    /// What it looks like while nothing moves it, as a model without a skeleton.
    pub fn at_rest(&self) -> Self {
        let mut model = self.clone();
        if let Some(skeleton) = model.skeleton.take() {
            let pose = skeleton.pose(None, 0.0);
            let bones = pose.matrices(&skeleton);
            for mesh in &mut model.meshes {
                mesh.look = mesh.shown_look(pose.looks());
                mesh.moving_look = None;
                mesh.points = mesh.bent(&bones, pose.shapes());
                mesh.shapes.clear();
                mesh.skins.clear();
            }
        }
        model
    }

    /// The smallest and the largest corner of the box around it.
    pub fn bounds(&self) -> [[f32; 3]; 2] {
        let points = self.meshes.iter().flat_map(|mesh| &mesh.points);
        let mut positions = points.map(|point| point.position);
        let first = positions.next().unwrap_or_default();
        positions.fold([first; 2], |[min, max], position| {
            let each = |a: [f32; 3], choose: fn(f32, f32) -> f32| {
                std::array::from_fn(|i| choose(a[i], position[i]))
            };
            [each(min, f32::min), each(max, f32::max)]
        })
    }
}

fn few_triangles(count: usize, max: usize, fix: &str) -> Result<(), Mistake> {
    match count {
        0 => Err("has no triangles".into()),
        _ if count > max => Err(Mistake::with_fix(
            format!("has {count} triangles, but at most {max} are allowed"),
            fix,
        )),
        _ => Ok(()),
    }
}

impl Mesh {
    /// What its material does to the texture. `looks` are from `Pose::looks`.
    pub fn shown_look(&self, looks: &[Look]) -> Look {
        let moving = self
            .moving_look
            .and_then(|look| looks.get(usize::from(look)));
        *moving.unwrap_or(&self.look)
    }

    /// Its points where shapes move them, before any bone does. `shapes` are from
    /// `Pose::shapes`.
    pub fn shaped(&self, shapes: &[f32]) -> Vec<Point> {
        let mut points = self.points.clone();
        let mut touched = vec![false; points.len()];
        for (offsets, &weight) in self.shapes.iter().zip(shapes) {
            if weight == 0.0 {
                continue;
            }
            for offset in offsets {
                let point = &mut points[offset.point as usize];
                let add = |to: [f32; 3], by: [f32; 3]| Vec3::from(to) + Vec3::from(by) * weight;
                point.position = add(point.position, offset.position).into();
                point.normal = add(point.normal, offset.normal).into();
                touched[offset.point as usize] = true;
            }
        }
        let moved = points.iter_mut().zip(&self.points).zip(touched);
        for ((point, before), _) in moved.filter(|(_, touched)| *touched) {
            let normal = Vec3::from(point.normal);
            let length = normal.length();
            // Two sides that cancel each other out leave only rounding.
            point.normal = match length > 1e-6 {
                true => (normal / length).into(),
                false => before.normal,
            };
        }
        points
    }

    /// Its points where shapes and then bones move them. Both are from the same
    /// `Pose`: `matrices` and `shapes`.
    pub fn bent(&self, bones: &[Mat4], shapes: &[f32]) -> Vec<Point> {
        let points = self.shaped(shapes).into_iter().zip(&self.skins);
        let bent = points.map(|(point, skin)| {
            let bones = skin.bones.map(|bone| bones[usize::from(bone)]);
            let shares = skin.weights.map(|w| f32::from(w) / f32::from(Skin::WHOLE));
            let parts = bones.into_iter().zip(shares);
            point.moved(&parts.map(|(bone, share)| bone * share).sum())
        });
        bent.collect()
    }

    /// Makes the last triangle look flat, also while a shape moves it. Nothing
    /// else may use its three points, which are the last ones.
    pub fn flatten(&mut self) {
        let (Some(first), Some(corners)) =
            (self.points.len().checked_sub(3), self.triangles.last())
        else {
            return;
        };
        let places = corners.map(|i| Vec3::from(self.points[i as usize].position));
        let flat = |[a, b, c]: [Vec3; 3]| (b - a).cross(c - a).try_normalize();
        let Some(normal) = flat(places) else {
            return;
        };
        for point in &mut self.points[first..] {
            point.normal = normal.into();
        }
        for offsets in &mut self.shapes {
            let from = offsets.partition_point(|offset| (offset.point as usize) < first);
            let mut moves = [Vec3::ZERO; 3];
            for offset in offsets.drain(from..) {
                moves[offset.point as usize - first] = offset.position.into();
            }
            let moved = [0, 1, 2].map(|i| places[i] + moves[corners[i] as usize - first]);
            let lean = flat(moved).map_or(Vec3::ZERO, |moved| moved - normal);
            let new = moves.into_iter().zip(first as u32..);
            let new = new.map(|(position, point)| Offset {
                point,
                position: position.into(),
                normal: lean.into(),
            });
            offsets.extend(new.filter(Offset::is_visible));
        }
    }

    /// How many there are, and then each after its name, its transparency, its look, whether
    /// both sides show, whether it has colors, its textures and how much of it there is, and
    /// with what each shape moves.
    pub(crate) fn encode_all(meshes: &[Self], bytes: &mut Vec<u8>) {
        let number = |bytes: &mut Vec<u8>, n: usize| bytes.extend((n as u32).to_le_bytes());
        number(bytes, meshes.len());
        for mesh in meshes {
            bytes.push(mesh.material.len() as u8);
            bytes.extend(mesh.material.bytes());
            bytes.push(mesh.transparency as u8);
            mesh.look.encode(bytes);
            bytes.push(mesh.moving_look.unwrap_or(NO_LOOK));
            bytes.extend([mesh.both_sides, !mesh.colors.is_empty()].map(u8::from));
            number(bytes, mesh.texture as usize);
            number(bytes, mesh.glow_texture.unwrap_or(NO_TEXTURE) as usize);
            number(bytes, mesh.points.len());
            number(bytes, mesh.triangles.len());
            let points = mesh.points.iter().flat_map(Point::numbers);
            bytes.extend(points.flat_map(f32::to_le_bytes));
            bytes.extend(mesh.colors.as_flattened());
            for skin in &mesh.skins {
                bytes.extend(skin.bones);
                bytes.extend(skin.weights.iter().flat_map(|w| w.to_le_bytes()));
            }
            let corners = mesh.triangles.as_flattened().iter();
            bytes.extend(corners.flat_map(|corner| corner.to_le_bytes()));
            for offsets in &mesh.shapes {
                number(bytes, offsets.len());
                offsets.iter().for_each(|offset| offset.encode(bytes));
            }
        }
    }

    /// Checks only what it takes to read them. `shapes` is how many the skeleton has, if
    /// there is one.
    pub(crate) fn decode_all(shapes: Option<usize>, rest: &mut Rest) -> Result<Vec<Self>, String> {
        let mut meshes = Vec::new();
        for _ in 0..few(rest, Model::MAX_MATERIALS)? {
            let material = rest.name()?;
            let transparency = rest.take(1, 1)?[0];
            let look = Look::decode(rest)?;
            let moving_look = Some(rest.take(1, 1)?[0]).filter(|&look| look != NO_LOOK);
            let (both_sides, has_colors) = (flag(rest)?, flag(rest)?);
            let texture = rest.number()? as u32;
            let glow_texture = Some(rest.number()? as u32).filter(|&index| index != NO_TEXTURE);
            let (points, triangles) = (rest.number()?, rest.number()?);
            let skins = shapes.map_or(0, |_| points);
            let points = rest.floats::<{ POINT_BYTES / 4 }>(points)?.into_iter();
            let points = points.map(|[x, y, z, nx, ny, nz, u, v]| Point {
                position: [x, y, z],
                normal: [nx, ny, nz],
                uv: [u, v],
            });
            let colors = rest.take(if has_colors { points.len() } else { 0 }, 4)?;
            let skins = rest.take(skins, SKIN_BYTES)?.as_chunks::<SKIN_BYTES>().0;
            let skins = skins.iter().map(|&[a, b, c, d, ref weights @ ..]| Skin {
                bones: [a, b, c, d],
                weights: std::array::from_fn(|i| u16::from_le_bytes(weights.as_chunks().0[i])),
            });
            let corners = rest.take(triangles, 12)?.as_chunks::<4>().0;
            let triangles = corners.as_chunks().0.iter();
            let shapes = (0..shapes.unwrap_or_default()).map(|_| Offset::decode_all(rest));
            meshes.push(Mesh {
                material,
                transparency: match transparency {
                    0 => Transparency::None,
                    1 => Transparency::CutOut,
                    2 => Transparency::Blended,
                    _ => return Err("has an unknown transparency".into()),
                },
                look,
                moving_look,
                texture,
                glow_texture,
                both_sides,
                points: points.collect(),
                colors: colors.as_chunks().0.to_vec(),
                skins: skins.collect(),
                shapes: shapes.collect::<Result<_, String>>()?,
                triangles: triangles.map(|t| t.map(u32::from_le_bytes)).collect(),
            });
        }
        Ok(meshes)
    }

    pub(crate) fn check(
        &self,
        textures: usize,
        skeleton: Option<&Skeleton>,
    ) -> Result<(), Mistake> {
        if !Material::is_name(&self.material) {
            return Err("has a material with a name that is not allowed".into());
        }
        let mut shown = [Some(self.texture), self.glow_texture]
            .into_iter()
            .flatten();
        if shown.any(|texture| texture as usize >= textures) {
            return Err("has a material without its texture".into());
        }
        self.look.check()?;
        let looks = skeleton.map_or(0, |skeleton| skeleton.looks.len());
        if self
            .moving_look
            .is_some_and(|look| usize::from(look) >= looks)
        {
            return Err("has a material with a color that does not exist".into());
        }
        let corners = self.triangles.as_flattened();
        if corners.iter().any(|&i| i as usize >= self.points.len()) {
            return Err("has a triangle with a corner that does not exist".into());
        }
        if self.points.len() > corners.len() {
            return Err("has points that no triangle uses".into());
        }
        if !self.colors.is_empty() && self.colors.len() != self.points.len() {
            return Err("has colors that do not fit its points".into());
        }
        if self.skins.len() != skeleton.map_or(0, |_| self.points.len()) {
            return Err("has a skeleton that does not fit its points".into());
        }
        let (bones, shapes) = skeleton.map_or((0, 0), |s| (s.bones.len(), s.shapes.len()));
        if self.shapes.len() != shapes {
            return Err("has a mesh that does not fit its shape keys".into());
        }
        for offsets in &self.shapes {
            Offset::check_all(offsets, self.points.len())?;
        }
        for skin in &self.skins {
            if skin.bones.iter().any(|&bone| usize::from(bone) >= bones) {
                return Err("has a point that follows a bone that does not exist".into());
            }
            let whole: u32 = skin.weights.iter().map(|&weight| u32::from(weight)).sum();
            if whole != u32::from(Skin::WHOLE) || !skin.weights.is_sorted_by(|a, b| a >= b) {
                return Err("has a point with weights that are not allowed".into());
            }
        }
        self.points.iter().try_for_each(Point::check)
    }
}

impl Point {
    /// With a normal that stays at right angles to the surface.
    pub fn moved(&self, by: &Mat4) -> Self {
        let normal = normals(by) * Vec3::from(self.normal);
        Self {
            position: by.transform_point3(self.position.into()).into(),
            normal: normal.try_normalize().unwrap_or(Vec3::Z).into(),
            uv: self.uv,
        }
    }

    fn check(&self) -> Result<(), Mistake> {
        if !within(&self.position, Model::MAX_POSITION) {
            return Err(Mistake::with_fix(
                format!(
                    "reaches further than {} metres from its origin",
                    Model::MAX_POSITION
                ),
                "check its scale and its place",
            ));
        }
        if !within(&self.uv, Model::MAX_UV) {
            return Err("has a texture coordinate that is not allowed".into());
        }
        let length: f32 = self.normal.iter().map(|n| n * n).sum();
        match (0.99..=1.01).contains(&length) {
            true => Ok(()),
            false => Err("has a normal whose length is not 1".into()),
        }
    }

    fn numbers(&self) -> [f32; POINT_BYTES / 4] {
        let ([x, y, z], [nx, ny, nz], [u, v]) = (self.position, self.normal, self.uv);
        [x, y, z, nx, ny, nz, u, v]
    }
}

/// What moves normals while `by` moves the surface. They don't keep their length.
pub(crate) fn normals(by: &Mat4) -> Mat3 {
    let turn = Mat3::from_mat4(*by);
    let normals = Mat3::from_cols(
        turn.y_axis.cross(turn.z_axis),
        turn.z_axis.cross(turn.x_axis),
        turn.x_axis.cross(turn.y_axis),
    );
    // In a mirror, they would point into the surface.
    let side = if turn.determinant() < 0.0 { -1.0 } else { 1.0 };
    normals * side
}

/// Not if one of them is not a number.
pub(crate) fn within(numbers: &[f32], max: f32) -> bool {
    numbers.iter().all(|n| n.abs() <= max)
}

impl Asset for Model {
    const KIND: &'static str = "model";
    const FORMAT: u32 = 6;
    /// Enough for the largest one with its textures and animations.
    const MAX_FILE_BYTES: usize = 96 * 1024 * 1024;

    /// The textures, each after its length, the number of bones, with the skeleton
    /// if there are any, and the meshes.
    fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        let number = |bytes: &mut Vec<u8>, n: usize| bytes.extend((n as u32).to_le_bytes());
        number(&mut bytes, self.textures.len());
        for texture in &self.textures {
            let texture = texture.encode();
            number(&mut bytes, texture.len());
            bytes.extend(texture);
        }
        let bones = self.skeleton.as_ref().map_or(0, |s| s.bones.len());
        number(&mut bytes, bones);
        if let Some(skeleton) = &self.skeleton {
            skeleton.encode(&mut bytes);
        }
        Mesh::encode_all(&self.meshes, &mut bytes);
        bytes
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut rest = Rest(bytes);
        let mut textures = Vec::new();
        for _ in 0..few(&mut rest, Self::MAX_TEXTURES)? {
            let length = rest.number()?;
            textures.push(Texture::decode(rest.take(length, 1)?)?);
        }
        let skeleton = match rest.number()? {
            0 => None,
            bones if bones > Skeleton::MAX_BONES => return Err("has too many bones".into()),
            bones => Some(Skeleton::decode(bones, &mut rest)?),
        };
        let shapes = skeleton.as_ref().map(|skeleton| skeleton.shapes.len());
        let meshes = Mesh::decode_all(shapes, &mut rest)?;
        if !rest.0.is_empty() {
            return Err("goes on after its end".into());
        }
        Self::new(meshes, textures, skeleton).map_err(|mistake| mistake.message)
    }

    /// A cube of one metre that stands on the ground.
    fn placeholder() -> Self {
        let (mut points, mut triangles) = (Vec::new(), Vec::new());
        for axis in 0..3 {
            for side in [-1.0, 1.0] {
                let first = points.len() as u32;
                for (u, v) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                    let mut position = [side / 2.0; 3];
                    position[(axis + 1) % 3] = u - 0.5;
                    position[(axis + 2) % 3] = v - 0.5;
                    position[2] += 0.5;
                    let mut normal = [0.0; 3];
                    normal[axis] = side;
                    points.push(Point {
                        position,
                        normal,
                        uv: [u, v],
                    });
                }
                let corners = match side > 0.0 {
                    true => [[0, 1, 2], [0, 2, 3]],
                    false => [[0, 2, 1], [0, 3, 2]],
                };
                triangles.extend(corners.map(|t| t.map(|corner| first + corner)));
            }
        }
        let mesh = Mesh {
            material: "missing".into(),
            texture: 0,
            transparency: Transparency::None,
            look: Look::PLAIN,
            glow_texture: None,
            both_sides: false,
            moving_look: None,
            points,
            colors: Vec::new(),
            skins: Vec::new(),
            shapes: Vec::new(),
            triangles,
        };
        Self::new(vec![mesh], vec![Texture::placeholder()], None).expect("it is a cube")
    }

    fn limit(&mut self, texture_size: u32) -> bool {
        let textures = self.textures.iter_mut();
        textures.fold(false, |changed, t| t.limit(texture_size) | changed)
    }

    fn warning(&self) -> Option<Mistake> {
        let mistake = self.textures.iter().find_map(Texture::warning)?;
        Some(Mistake {
            message: format!("has a picture that {}", mistake.message),
            ..mistake
        })
    }
}

/// How many textures or meshes follow. Checked before they are read, because
/// millions of empty ones take far more memory than the file.
fn few(rest: &mut Rest, max: usize) -> Result<usize, String> {
    match rest.number()? {
        count if count > max => Err("has too many materials".into()),
        count => Ok(count),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Animation, Attachment, Bone, Track, Transform, Values};
    use glam::Quat;

    /// The placeholder, whose upper half follows a second bone, one metre up.
    fn with_bones() -> Model {
        let mut model = Model::placeholder();
        model.limit(4);
        let bone = |name: &str, parent, z| Bone {
            name: name.into(),
            parent,
            rest: Transform {
                position: Vec3::Z * z,
                ..Transform::NONE
            },
            to_bone: Mat4::from_translation(-Vec3::Z * z),
        };
        let quarter = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let track = |values, times: &[f32], step| Track {
            bone: 1,
            step,
            times: times.into(),
            values,
        };
        model.skeleton = Some(Skeleton {
            bones: vec![bone("low", None, 0.0), bone("high", Some(0), 1.0)],
            animations: vec![Animation {
                name: "nod".into(),
                repeats: false,
                events: Vec::new(),
                shapes: Vec::new(),
                looks: Vec::new(),
                tracks: vec![
                    track(
                        Values::Rotation(vec![Quat::IDENTITY, quarter]),
                        &[0.0, 1.0],
                        false,
                    ),
                    track(Values::Position(vec![Vec3::Z]), &[0.5], true),
                    track(Values::Scale(vec![Vec3::ONE]), &[0.5], true),
                ],
            }],
            shapes: Vec::new(),
            looks: Vec::new(),
            attachments: vec![Attachment {
                name: "hat".into(),
                bone: 1,
                place: Transform::NONE,
            }],
        });
        let points = model.meshes[0].points.iter();
        let skins = points.map(|point| Skin::one((point.position[2] > 0.5).into()));
        model.meshes[0].skins = skins.collect();
        model
    }

    #[test]
    fn bones_bend_a_model() {
        let model = with_bones();
        let skeleton = model.skeleton.as_ref().unwrap();
        let mesh = &model.meshes[0];
        assert_eq!(mesh.bent(&skeleton.matrices(None, 0.0), &[]), mesh.points);
        let bent = mesh.bent(&skeleton.matrices(Some(&skeleton.animations[0]), 1.0), &[]);
        for (old, new) in mesh.points.iter().zip(bent) {
            let (old_at, old_normal) = (Vec3::from(old.position), Vec3::from(old.normal));
            let (at, normal) = (Vec3::from(new.position), Vec3::from(new.normal));
            // A quarter turn around the edge along X at a height of 1 m.
            let (expected, expected_normal) = match old_at.z > 0.5 {
                true => (
                    Vec3::new(old_at.x, 0.0, 1.0 + old_at.y),
                    Vec3::new(old_normal.x, -old_normal.z, old_normal.y),
                ),
                false => (old_at, old_normal),
            };
            assert!(at.distance(expected) < 1e-6, "{old:?} {new:?}");
            assert!(normal.distance(expected_normal) < 1e-6, "{old:?} {new:?}");
        }
    }

    #[test]
    fn bones_that_do_not_fit_are_refused() {
        type Damage = fn(&mut Model);
        let cases: [(Damage, &str); 7] = [
            (|m| m.skeleton = None, "does not fit"),
            (|m| m.meshes[0].skins.truncate(3), "does not fit"),
            (|m| m.meshes[0].skins[3].bones[3] = 2, "does not exist"),
            (|m| m.meshes[0].skins[3].weights[0] -= 1, "weights"),
            (|m| m.meshes[0].skins[3].weights = [0; 4], "weights"),
            (
                |m| m.meshes[0].skins[3].weights = [1, 65534, 0, 0],
                "weights",
            ),
            (
                |m| m.skeleton.as_mut().unwrap().bones[0].parent = Some(1),
                "parent",
            ),
        ];
        for (damage, expected) in cases {
            let mut model = with_bones();
            damage(&mut model);
            let error = Model::new(model.meshes, model.textures, model.skeleton).unwrap_err();
            assert!(error.message.contains(expected), "{error}");
        }
    }

    #[test]
    fn an_engine_file_holds_all_of_it() {
        let mut model = Model::placeholder();
        assert_eq!(model.bounds(), [[-0.5, -0.5, 0.0], [0.5, 0.5, 1.0]]);
        assert_eq!(model.warning(), None);
        assert!(model.limit(16));
        assert!(model.warning().unwrap().message.contains("64 x 64"));
        let bytes = model.encode();
        assert_eq!(Model::decode(&bytes).as_ref(), Ok(&model));
        for end in 0..bytes.len() {
            assert!(Model::decode(&bytes[..end]).is_err(), "{end}");
        }
        let model = with_bones();
        let bytes = model.encode();
        assert_eq!(Model::decode(&bytes).as_ref(), Ok(&model));
        for end in 0..bytes.len() {
            assert!(Model::decode(&bytes[..end]).is_err(), "{end}");
        }
    }

    #[test]
    fn what_makes_no_sense_is_refused() {
        type Damage = fn(&mut Mesh);
        let cases: [(Damage, &str); 8] = [
            (|m| m.triangles[3][1] = 24, "corner"),
            (|m| m.texture = 1, "texture"),
            (|m| m.material = "../a".into(), "name"),
            (|m| m.triangles.clear(), "no triangles"),
            (|m| m.points[5].position[1] = f32::NAN, "metres"),
            (|m| m.points[5].position[1] = -1001.0, "metres"),
            (|m| m.points[5].uv[0] = f32::INFINITY, "coordinate"),
            (|m| m.points[5].normal = [0.0; 3], "normal"),
        ];
        for (damage, expected) in cases {
            let mut model = Model::placeholder();
            damage(&mut model.meshes[0]);
            let error = Model::decode(&model.encode()).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn too_many_parts_are_refused_before_they_are_read() {
        let mut bytes = Model::placeholder().encode();
        bytes[0] = Model::MAX_TEXTURES as u8 + 1;
        assert!(Model::decode(&bytes).unwrap_err().contains("too many"));
        for start in [&[][..], &[0; 4], &[0; 8]] {
            let bytes = [start, &[129, 0, 0, 0]].concat();
            assert!(Model::decode(&bytes).unwrap_err().contains("too many"));
        }
    }

    #[test]
    fn a_model_can_have_as_many_triangles_as_the_limit() {
        let Model {
            mut meshes,
            textures,
            ..
        } = Model::placeholder();
        meshes[0].triangles = vec![[0, 1, 2]; Model::MAX_TRIANGLES];
        assert!(Model::new(meshes.clone(), textures.clone(), None).is_ok());
        meshes[0].triangles.push([0, 1, 2]);
        let error = Model::new(meshes, textures, None).unwrap_err();
        assert!(error.message.contains("50001"), "{error}");
        assert!(error.fix.is_some());
    }
}
