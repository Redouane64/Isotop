// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes models from glTF Binary files. `docs/models.md` describes them.

mod file;

use std::collections::{BTreeMap, HashMap};

use assets::{Importer, Importers, Material, Mesh, Mistake, Model, Point, Texture, Transparency};
use file::{AlphaMode, EXPORT_AGAIN, F32, File, Node, Primitive, U8, U16, U32, get, printable};
use glam::{Mat3, Mat4, Quat, Vec3, Vec4};
use modules::{Module, Provides, RegisterError, Registry};

pub struct GltfModule;

impl Module for GltfModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "model_gltf",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Choice("importer")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let importer = Importer::with_others("gltf", 1, &["glb"], import);
        Ok(registry.slot::<Importers>().add(importer)?)
    }
}

/// In glTF, +Y is up, and Blender's front, -Y, is +Z. This makes the axes those
/// of Blender again, which are also the engine's.
const FROM_GLTF: Mat4 = Mat4::from_cols(Vec4::X, Vec4::Z, Vec4::NEG_Y, Vec4::W);

/// Blender writes this for a Mapping node. Only refused where it changes a
/// picture that is read.
const MOVED_TEXTURE: &str = "KHR_texture_transform";

/// Reads a model that does not move. `importers` read the pictures in it.
pub fn import(file: &[u8], importers: &Importers) -> Result<Model, Mistake> {
    let file = File::read(file)?;
    let mut required = file.document.extensions_required.iter();
    if let Some(extension) = required.find(|name| *name != MOVED_TEXTURE) {
        return Err(Mistake::with_fix(
            format!("needs the glTF extension {}", printable(extension)),
            format!("{EXPORT_AGAIN}, without compression"),
        ));
    }
    if !file.document.animations.is_empty() {
        return Err(moves("animations"));
    }
    let places = places(&file)?;
    check_size(&file, &places)?;
    let mut builder = Builder {
        file: &file,
        importers,
        meshes: BTreeMap::new(),
        textures: Vec::new(),
        looks: HashMap::new(),
    };
    for (mesh, place) in places {
        for primitive in &file.document.meshes[mesh].primitives {
            builder.add(primitive, place)?;
        }
    }
    Model::new(builder.meshes.into_values().collect(), builder.textures)
}

fn moves(what: &str) -> Mistake {
    Mistake::with_fix(
        format!("has {what}, but models can't move yet"),
        format!("{EXPORT_AGAIN}, without {what}"),
    )
}

/// Every mesh of the scene that opens first, and where it is.
fn places(file: &File) -> Result<Vec<(usize, Mat4)>, Mistake> {
    let document = &file.document;
    let scene = get(&document.scenes, document.scene, "a scene")?;
    let mut seen = vec![false; document.nodes.len()];
    let mut places = Vec::new();
    let mut left: Vec<_> = scene.nodes.iter().map(|&node| (node, FROM_GLTF)).collect();
    while let Some((index, parent)) = left.pop() {
        let node = get(&document.nodes, index, "an object")?;
        if std::mem::replace(&mut seen[index], true) {
            return Err("has an object that is in two places".into());
        }
        let place = parent * transform(node)?;
        if let Some(mesh) = node.mesh {
            if node.skin.is_some() {
                return Err(moves("a skeleton"));
            }
            get(&document.meshes, mesh, "a mesh")?;
            places.push((mesh, place));
        }
        left.extend(node.children.iter().map(|&child| (child, place)));
    }
    Ok(places)
}

fn transform(node: &Node) -> Result<Mat4, Mistake> {
    if let Some(matrix) = &node.matrix {
        return Ok(Mat4::from_cols_array(matrix));
    }
    let rotation = Quat::from_array(node.rotation.unwrap_or([0.0, 0.0, 0.0, 1.0]));
    let rotation = Vec4::from(rotation).try_normalize();
    Ok(Mat4::from_scale_rotation_translation(
        node.scale.map_or(Vec3::ONE, Vec3::from),
        Quat::from_vec4(rotation.ok_or("has an object with a rotation that is not allowed")?),
        node.translation.map_or(Vec3::ZERO, Vec3::from),
    ))
}

/// Before anything of that size is made. The same mesh can be in many places.
fn check_size(file: &File, places: &[(usize, Mat4)]) -> Result<(), Mistake> {
    let mut sizes: HashMap<usize, usize> = HashMap::new();
    let mut triangles = 0usize;
    for &(mesh, _) in places {
        let size = match sizes.get(&mesh) {
            Some(size) => *size,
            None => {
                let primitives = file.document.meshes[mesh].primitives.iter();
                let size = primitives.map(|primitive| triangles_of(file, primitive));
                let size = size.sum::<Result<usize, Mistake>>()?;
                sizes.insert(mesh, size);
                size
            }
        };
        triangles = triangles.saturating_add(size);
    }
    Model::check_triangles(triangles)
}

fn triangles_of(file: &File, primitive: &Primitive) -> Result<usize, Mistake> {
    const TRIANGLES: u32 = 4;
    if primitive.mode.unwrap_or(TRIANGLES) != TRIANGLES {
        return Err(Mistake::with_fix(
            "has lines, loose points or strips, but only separate triangles can be read",
            format!("{EXPORT_AGAIN}, without loose edges and points"),
        ));
    }
    if !primitive.targets.is_empty() {
        return Err(moves("shape keys"));
    }
    let corners = match primitive.indices {
        Some(indices) => file.elements(indices, "SCALAR", &[U8, U16, U32])?,
        None => file.elements(position(primitive)?, "VEC3", &[F32])?,
    };
    match corners.count {
        0 => Err("has a part without triangles".into()),
        count if count % 3 != 0 => Err("has a triangle without three corners".into()),
        count => Ok(count / 3),
    }
}

fn position(primitive: &Primitive) -> Result<usize, Mistake> {
    let position = primitive.attributes.get("POSITION");
    Ok(*position.ok_or("has a part without positions")?)
}

struct Builder<'a> {
    file: &'a File<'a>,
    importers: &'a Importers,
    /// By their materials in the file.
    meshes: BTreeMap<Option<usize>, Mesh>,
    textures: Vec<Texture>,
    /// The texture for each picture in the file and the color that it is
    /// multiplied with.
    looks: HashMap<(Option<usize>, [u8; 4]), u32>,
}

impl Builder<'_> {
    fn add(&mut self, primitive: &Primitive, place: Mat4) -> Result<(), Mistake> {
        let file = self.file;
        let material = primitive.material;
        let material = material.map(|index| get(&file.document.materials, index, "a material"));
        let material = material.transpose()?;
        if !self.meshes.contains_key(&primitive.material) {
            if self.meshes.len() == Model::MAX_MATERIALS {
                return Err(Mistake::with_fix(
                    format!("has more than {} materials", Model::MAX_MATERIALS),
                    "use the same material for more of its parts",
                ));
            }
            let mesh = self.empty_mesh(material)?;
            self.meshes.insert(primitive.material, mesh);
        }
        let mesh = self.meshes.get_mut(&primitive.material);
        let mesh = mesh.expect("it was just added");

        let positions = file.elements(position(primitive)?, "VEC3", &[F32])?;
        let attribute = |name: &str| primitive.attributes.get(name);
        let normals = attribute("NORMAL").map(|&index| file.elements(index, "VEC3", &[F32]));
        let normals = normals.transpose()?;
        let picture = material.and_then(|m| m.pbr_metallic_roughness.base_color_texture.as_ref());
        let uvs = attribute(&format!("TEXCOORD_{}", picture.map_or(0, |p| p.tex_coord)));
        let uvs = uvs.map(|&index| file.elements(index, "VEC2", &[F32, U8, U16]));
        let uvs = uvs.transpose()?;
        let corners = primitive.indices;
        let corners = corners.map(|index| file.elements(index, "SCALAR", &[U8, U16, U32]));
        let corners = corners.transpose()?;

        let turn = Mat3::from_mat4(place);
        // What a mirror shows has its triangles the wrong way round.
        let mirrored = turn.determinant() < 0.0;
        let side = if mirrored { -1.0 } else { 1.0 };
        // Normals stay at right angles to the surface when it is stretched.
        let turn_normals = Mat3::from_cols(
            turn.y_axis.cross(turn.z_axis) * side,
            turn.z_axis.cross(turn.x_axis) * side,
            turn.x_axis.cross(turn.y_axis) * side,
        );
        // Only the points that are used, at their new places.
        let mut known: HashMap<u32, u32> = HashMap::new();
        for triangle in 0..corners.as_ref().map_or(positions.count, |c| c.count) / 3 {
            let mut new = [0; 3];
            for (i, new) in new.iter_mut().enumerate() {
                let at = triangle * 3 + i;
                let old = match &corners {
                    Some(corners) => corners.index(at)?,
                    None => at as u32,
                };
                if let Some(&point) = known.get(&old) {
                    *new = point;
                    continue;
                }
                let index = old as usize;
                let position = place.transform_point3(positions.floats(index)?.into());
                let normal = match &normals {
                    Some(normals) => {
                        let normal = Vec3::from(normals.floats::<3>(index)?);
                        if !normal.is_finite() {
                            return Err("has a normal that is not a number".into());
                        }
                        (turn_normals * normal).try_normalize().unwrap_or(Vec3::Z)
                    }
                    None => Vec3::Z,
                };
                let uv = uvs.as_ref().map(|uvs| uvs.floats(index)).transpose()?;
                *new = mesh.points.len() as u32;
                mesh.points.push(Point {
                    position: position.into(),
                    normal: normal.into(),
                    uv: uv.unwrap_or_default(),
                });
                // Without normals, each triangle is flat and shares no points.
                if normals.is_some() {
                    known.insert(old, *new);
                }
            }
            if mirrored {
                new.swap(1, 2);
            }
            if normals.is_none() {
                let [a, b, c] = new.map(|i| Vec3::from(mesh.points[i as usize].position));
                let flat = (b - a).cross(c - a).try_normalize().unwrap_or(Vec3::Z);
                for i in new {
                    mesh.points[i as usize].normal = flat.into();
                }
            }
            mesh.triangles.push(new);
        }
        Ok(())
    }

    fn empty_mesh(&mut self, material: Option<&file::Material>) -> Result<Mesh, Mistake> {
        let plain = file::Material::default();
        let material = material.unwrap_or(&plain);
        let colors = &material.pbr_metallic_roughness;
        let [r, g, b, a] = colors.base_color_factor.unwrap_or([1.0; 4]);
        // As pictures have them, and not in proportion to light.
        let byte = |n: f32| (n.clamp(0.0, 1.0) * 255.0).round() as u8;
        let curve = |n: f32| byte(libm::powf(n.clamp(0.0, 1.0), 1.0 / 2.2));
        let color = [curve(r), curve(g), curve(b), byte(a)];
        let picture = match &colors.base_color_texture {
            None => None,
            Some(info) if info.extensions.contains_key(MOVED_TEXTURE) => {
                return Err(Mistake::with_fix(
                    "has a picture that is moved, turned or scaled by its material",
                    "remove the Mapping node in Blender, change the UV map instead, and export the model again",
                ));
            }
            Some(info) => {
                let texture = get(&self.file.document.textures, info.index, "a texture")?;
                Some(texture.source.ok_or("has a picture of an unknown type")?)
            }
        };
        Ok(Mesh {
            material: name(material.name.as_deref()),
            texture: self.texture(picture, color)?,
            transparency: match material.alpha_mode {
                AlphaMode::Opaque => Transparency::None,
                AlphaMode::Mask => Transparency::CutOut,
                AlphaMode::Blend => Transparency::Blended,
            },
            points: Vec::new(),
            triangles: Vec::new(),
        })
    }

    fn texture(&mut self, picture: Option<usize>, color: [u8; 4]) -> Result<u32, Mistake> {
        if let Some(&texture) = self.looks.get(&(picture, color)) {
            return Ok(texture);
        }
        let texture = match picture {
            None => Texture::new(1, 1, color.into())?,
            Some(index) => tinted(self.picture(index)?, color)?,
        };
        let index = self.textures.len() as u32;
        self.textures.push(texture);
        Model::check_textures(&self.textures)?;
        self.looks.insert((picture, color), index);
        Ok(index)
    }

    fn picture(&self, index: usize) -> Result<Texture, Mistake> {
        let (ending, bytes) = self.file.picture(index)?;
        let texture = self.importers.import::<Texture>(ending, bytes);
        let texture = texture.ok_or_else(|| {
            Mistake::with_fix(
                format!("has a .{ending} picture, which this program can't read"),
                "save the picture as PNG, use that in Blender, and export the model again",
            )
        })?;
        let texture = texture.map_err(|mistake| Mistake {
            message: format!("has a picture that {}", mistake.message),
            ..mistake
        })?;
        let Some((width, height)) = texture.reduced_from else {
            return Ok(texture);
        };
        let max = Texture::MAX_SIZE;
        Err(Mistake::with_fix(
            format!(
                "has a picture of {width} x {height} pixels, but at most {max} x {max} are allowed"
            ),
            "make the picture smaller, and export the model again",
        ))
    }
}

fn tinted(mut texture: Texture, color: [u8; 4]) -> Result<Texture, Mistake> {
    if color == [255; 4] {
        return Ok(texture);
    }
    // The smaller versions are made again.
    let bytes = texture.width as usize * texture.height as usize * 4;
    texture.rgba.truncate(bytes);
    for pixel in texture.rgba.as_chunks_mut::<4>().0 {
        for (value, by) in pixel.iter_mut().zip(color) {
            *value = ((u16::from(*value) * u16::from(by) + 127) / 255) as u8;
        }
    }
    Texture::new(texture.width, texture.height, texture.rgba)
}

/// `Metal.001` becomes `Metal_001`, so that it can also be the name of a file.
fn name(name: Option<&str>) -> String {
    let allowed = |c: char| match Material::is_name(c.encode_utf8(&mut [0; 4])) {
        true => c,
        false => '_',
    };
    let name = name.filter(|name| !name.is_empty()).unwrap_or("unnamed");
    name.chars().take(64).map(allowed).collect()
}
