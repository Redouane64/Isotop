// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{Asset, Material, Mistake, Texture, Transparency};

/// Something with a shape, such as a chair. In metres, with +Z up.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    /// One for each material.
    pub meshes: Vec<Mesh>,
    pub textures: Vec<Texture>,
}

/// The triangles of a model that look alike.
#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    /// What the author called it, as [`Material::is_name`] allows it.
    pub material: String,
    /// Which of `Model::textures` it shows.
    pub texture: u32,
    pub transparency: Transparency,
    pub points: Vec<Point>,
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

impl Model {
    /// Hard limits, which no setting can raise.
    pub const MAX_TRIANGLES: usize = 50_000;
    pub const MAX_MATERIALS: usize = 64;
    /// Of all textures together, as many as two of the largest have.
    pub const MAX_PIXELS: u64 = 2 * (Texture::MAX_SIZE as u64).pow(2);
    /// Metres from its origin, in every direction.
    pub const MAX_POSITION: f32 = 1000.0;
    /// How often a texture may repeat.
    pub const MAX_UV: f32 = 10_000.0;

    /// Checks everything.
    pub fn new(meshes: Vec<Mesh>, textures: Vec<Texture>) -> Result<Self, Mistake> {
        let triangles = meshes.iter().map(|mesh| mesh.triangles.len()).sum();
        Self::check_triangles(triangles)?;
        if meshes.len() > Self::MAX_MATERIALS || textures.len() > Self::MAX_MATERIALS {
            return Err(Mistake::with_fix(
                format!("has more than {} materials", Self::MAX_MATERIALS),
                "use the same material for more of its parts",
            ));
        }
        Self::check_textures(&textures)?;
        for mesh in &meshes {
            mesh.check(textures.len())?;
        }
        Ok(Self { meshes, textures })
    }

    /// Importers call this before they make room for the triangles.
    pub fn check_triangles(count: usize) -> Result<(), Mistake> {
        let max = Self::MAX_TRIANGLES;
        match count {
            0 => Err("has no triangles".into()),
            _ if count > max => Err(Mistake::with_fix(
                format!("has {count} triangles, but at most {max} are allowed"),
                "reduce it, in Blender with the modifier Decimate",
            )),
            _ => Ok(()),
        }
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

impl Mesh {
    fn check(&self, textures: usize) -> Result<(), Mistake> {
        if !Material::is_name(&self.material) {
            return Err("has a material with a name that is not allowed".into());
        }
        if self.texture as usize >= textures {
            return Err("has a material without its texture".into());
        }
        let corners = self.triangles.as_flattened();
        if corners.iter().any(|&i| i as usize >= self.points.len()) {
            return Err("has a triangle with a corner that does not exist".into());
        }
        if self.points.len() > corners.len() {
            return Err("has points that no triangle uses".into());
        }
        self.points.iter().try_for_each(Point::check)
    }
}

impl Point {
    fn check(&self) -> Result<(), Mistake> {
        // Also refuses what is not a number.
        let within = |numbers: &[f32], max| numbers.iter().all(|n| n.abs() <= max);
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

impl Asset for Model {
    const KIND: &'static str = "model";
    const FORMAT: u32 = 1;
    /// Enough for the largest one with its textures.
    const MAX_FILE_BYTES: usize = 64 * 1024 * 1024;

    /// The textures, each after its length, and the meshes, each after the length
    /// of its name, its transparency, its texture and how much of it there is.
    fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        let number = |bytes: &mut Vec<u8>, n: usize| bytes.extend((n as u32).to_le_bytes());
        number(&mut bytes, self.textures.len());
        for texture in &self.textures {
            let texture = texture.encode();
            number(&mut bytes, texture.len());
            bytes.extend(texture);
        }
        number(&mut bytes, self.meshes.len());
        for mesh in &self.meshes {
            bytes.extend([mesh.material.len() as u8, mesh.transparency as u8]);
            bytes.extend(mesh.material.bytes());
            number(&mut bytes, mesh.texture as usize);
            number(&mut bytes, mesh.points.len());
            number(&mut bytes, mesh.triangles.len());
            let points = mesh.points.iter().flat_map(Point::numbers);
            bytes.extend(points.flat_map(f32::to_le_bytes));
            let corners = mesh.triangles.as_flattened().iter();
            bytes.extend(corners.flat_map(|corner| corner.to_le_bytes()));
        }
        bytes
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut rest = Rest(bytes);
        let mut textures = Vec::new();
        for _ in 0..rest.few()? {
            let length = rest.number()?;
            textures.push(Texture::decode(rest.take(length, 1)?)?);
        }
        let mut meshes = Vec::new();
        for _ in 0..rest.few()? {
            let head = rest.take(2, 1)?;
            let name = rest.take(head[0].into(), 1)?;
            let texture = rest.number()? as u32;
            let (points, triangles) = (rest.number()?, rest.number()?);
            let points = rest.take(points, POINT_BYTES)?.as_chunks::<4>().0;
            let points = points.as_chunks().0.iter().map(|point| {
                let [x, y, z, nx, ny, nz, u, v] = point.map(f32::from_le_bytes);
                Point {
                    position: [x, y, z],
                    normal: [nx, ny, nz],
                    uv: [u, v],
                }
            });
            let corners = rest.take(triangles, 12)?.as_chunks::<4>().0;
            let triangles = corners.as_chunks().0.iter();
            meshes.push(Mesh {
                material: String::from_utf8(name.into()).map_err(|_| "has a damaged name")?,
                transparency: match head[1] {
                    0 => Transparency::None,
                    1 => Transparency::CutOut,
                    2 => Transparency::Blended,
                    _ => return Err("has an unknown transparency".into()),
                },
                texture,
                points: points.collect(),
                triangles: triangles.map(|t| t.map(u32::from_le_bytes)).collect(),
            });
        }
        if !rest.0.is_empty() {
            return Err("goes on after its end".into());
        }
        Self::new(meshes, textures).map_err(|mistake| mistake.message)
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
            points,
            triangles,
        };
        Self::new(vec![mesh], vec![Texture::placeholder()]).expect("it is a cube")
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

/// What is still to be read.
struct Rest<'a>(&'a [u8]);

impl<'a> Rest<'a> {
    fn take(&mut self, count: usize, size: usize) -> Result<&'a [u8], String> {
        let length = count.checked_mul(size);
        let split = length.and_then(|length| self.0.split_at_checked(length));
        let (taken, rest) = split.ok_or("ends too early")?;
        self.0 = rest;
        Ok(taken)
    }

    fn number(&mut self) -> Result<usize, String> {
        let bytes = self.take(1, 4)?.as_chunks().0[0];
        Ok(u32::from_le_bytes(bytes) as usize)
    }

    /// How many textures or meshes follow. Checked before they are read, because
    /// millions of empty ones take far more memory than the file.
    fn few(&mut self) -> Result<usize, String> {
        match self.number()? {
            count if count > Model::MAX_MATERIALS => Err("has too many materials".into()),
            count => Ok(count),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        bytes[0] = 65;
        assert!(Model::decode(&bytes).unwrap_err().contains("too many"));
        let meshes = [[0; 4], [65, 0, 0, 0]].concat();
        assert!(Model::decode(&meshes).unwrap_err().contains("too many"));
    }

    #[test]
    fn a_model_can_have_as_many_triangles_as_the_limit() {
        let Model {
            mut meshes,
            textures,
        } = Model::placeholder();
        meshes[0].triangles = vec![[0, 1, 2]; Model::MAX_TRIANGLES];
        assert!(Model::new(meshes.clone(), textures.clone()).is_ok());
        meshes[0].triangles.push([0, 1, 2]);
        let error = Model::new(meshes, textures).unwrap_err();
        assert!(error.message.contains("50001"), "{error}");
        assert!(error.fix.is_some());
    }
}
