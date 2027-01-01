// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes models from glTF Binary files. `docs/models.md` describes them.

mod file;
mod looks;
mod objects;
mod shapes;
mod skeleton;
mod write;

use std::collections::{BTreeMap, HashMap};

use assets::{
    Asset, Importer, Importers, Look, Material, Mesh, Mistake, Model, Offset, Point, Skeleton,
    Skin, Texture, Transparency,
};
use file::{AlphaMode, EXPORT_AGAIN, F32, File, Primitive, U8, U16, U32, get, printable};
pub use file::{Mark, Weight, mark};
use glam::{Mat3, Mat4, Vec3, Vec4};
use looks::Looks;
use modules::{Module, Provides, RegisterError, Registry};
use objects::{Objects, bone_name};
use shapes::Shapes;
use skeleton::{Follow, Rig, Weights};
pub use write::write;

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
        // After raising it, also raise that of the importer in `model_reduce`.
        let importer = Importer::with_others("gltf", 6, &["glb"], import);
        Ok(registry.slot::<Importers>().add(importer)?)
    }
}

/// In glTF, +Y is up, and Blender's front, -Y, is +Z. This makes the axes those
/// of Blender again, which are also the engine's.
const FROM_GLTF: Mat4 = Mat4::from_cols(Vec4::X, Vec4::Z, Vec4::NEG_Y, Vec4::W);

/// Blender writes this for a Mapping node. Only refused where it changes a
/// picture that is read.
const MOVED_TEXTURE: &str = "KHR_texture_transform";

/// A file with any other that it needs is refused.
const EXTENSIONS: [&str; 3] = [MOVED_TEXTURE, looks::POINTER, looks::STRENGTH];

/// Reads a model with its skeleton and animations. `importers` read the pictures in it.
pub fn import(file: &[u8], importers: &Importers) -> Result<Model, Mistake> {
    let (meshes, textures, skeleton) = read(file, importers, None)?;
    Model::new(meshes, textures, skeleton)
}

/// Reads a model that may have too many triangles for a game, to reduce it. Its
/// textures are already halved until they fit `texture_size`.
pub fn import_source(
    file: &[u8],
    importers: &Importers,
    texture_size: u32,
) -> Result<Model, Mistake> {
    let (meshes, textures, skeleton) = read(file, importers, Some(texture_size))?;
    Model::new_source(meshes, textures, skeleton)
}

type Parts = (Vec<Mesh>, Vec<Texture>, Option<Skeleton>);

/// With a `texture_size`, only to reduce the model.
fn read(file: &[u8], importers: &Importers, texture_size: Option<u32>) -> Result<Parts, Mistake> {
    let file = File::read(file)?;
    let mut required = file.document.extensions_required.iter();
    if let Some(extension) = required.find(|name| !EXTENSIONS.contains(&name.as_str())) {
        return Err(Mistake::with_fix(
            format!("needs the glTF extension {}", printable(extension)),
            format!("{EXPORT_AGAIN}, without compression"),
        ));
    }
    let (places, mut rig) = places(&file)?;
    let triangles = triangles(&file, &places)?;
    match texture_size {
        None => Model::check_triangles(triangles)?,
        Some(_) => Model::check_source_triangles(triangles)?,
    }
    for skin in places.iter().filter_map(|place| place.skin) {
        rig.read_skin(&file, skin)?;
    }
    let loose = |place: &Place| place.skin.is_none() && place.bone.is_none();
    let shapes = Shapes::read(&file, &places)?;
    let looks = Looks::read(&file, &places, shapes.keys)?;
    let moves = !rig.bones.is_empty() || !shapes.all.is_empty() || !looks.all.is_empty();
    let still = match moves && places.iter().any(loose) {
        true => Some(rig.add_still()?),
        false => None,
    };
    let mut builder = Builder {
        file: &file,
        importers,
        texture_size,
        meshes: BTreeMap::new(),
        textures: Vec::new(),
        colored: HashMap::new(),
        looks: &looks,
        shapes: shapes.all.len(),
        offsets: 0,
        looked: 0,
    };
    for (place, keys) in places.into_iter().zip(&shapes.places) {
        let (matrix, follow) = match (place.skin, place.bone) {
            (Some(skin), _) => rig.skin(skin),
            (None, Some(bone)) => rig.held(bone, place.matrix),
            (None, None) => (place.matrix, still.map_or(Follow::Nothing, Follow::One)),
        };
        for primitive in &file.document.meshes[place.mesh].primitives {
            builder.add(primitive, matrix, &follow, keys)?;
        }
    }
    let meshes = builder.meshes.into_values().collect();
    let textures = builder.textures;
    let mut animations = file.document.animations.iter();
    let skeleton = match rig.bones.is_empty() {
        // Without any, or with some that only change what the engine doesn't show.
        true if animations.all(|animation| animation.is_only_pointers()) => None,
        true => {
            return Err(Mistake::with_fix(
                "has animations, but nothing that they could move",
                "export the model again without animations",
            ));
        }
        false => Some(Skeleton {
            shapes: shapes.all.clone(),
            looks: looks.all.clone(),
            animations: rig.animations(&file, shapes, looks)?,
            bones: rig.bones,
            attachments: rig.attachments,
        }),
    };
    Ok((meshes, textures, skeleton))
}

/// A mesh of the scene.
struct Place {
    node: usize,
    mesh: usize,
    skin: Option<usize>,
    /// The nearest bone that it hangs on.
    bone: Option<u8>,
    /// Where it is in the world.
    matrix: Mat4,
}

/// Everything in the scene that opens first.
fn places(file: &File) -> Result<(Vec<Place>, Rig), Mistake> {
    let document = &file.document;
    let scene = get(&document.scenes, document.scene, "a scene")?;
    let objects = Objects::read(file)?;
    let (mut places, mut rig) = (Vec::new(), Rig::new(objects.joint_names(file)));
    // With the place of the parent in the world, its nearest bone, and its place
    // seen from there.
    let start = |&node| (node, FROM_GLTF, None, FROM_GLTF);
    let mut left: Vec<_> = scene.nodes.iter().map(start).collect();
    while let Some((index, parent, mut bone, between)) = left.pop() {
        let node = get(&document.nodes, index, "an object")?;
        let is_moved = objects.moved.contains(&index);
        let is_joint = objects.joints.contains(&index);
        let own = match (is_moved, is_joint) {
            (true, _) => skeleton::visible(node, 1e-3)?,
            // A skin can make up for any size but none, which `write` keeps too.
            (_, true) => skeleton::visible(node, 1e-9)?,
            _ => skeleton::matrix(node)?,
        };
        let matrix = parent * own;
        let mut within = between * own;
        if is_moved || is_joint {
            let name = bone_name(index, node);
            let name = if is_moved { rig.free_name(&name) } else { name };
            bone = Some(rig.add(index, node, name, bone, between, matrix)?);
            within = Mat4::IDENTITY;
        }
        if let Some(mesh) = node.mesh {
            get(&document.meshes, mesh, "a mesh")?;
            places.push(Place {
                node: index,
                mesh,
                skin: node.skin,
                bone,
                matrix,
            });
        } else if objects.is_point(index, node)
            && let Some(bone) = bone
        {
            match rig.attach(index, node, bone, within) {
                // It may be slanted if it only keeps others together.
                Err(_) if objects.shows[index] && !skeleton::is_straight(within) => {}
                attached => attached?,
            }
        }
        let children = node.children.iter();
        left.extend(children.map(|&child| (child, matrix, bone, within)));
    }
    Ok((places, rig))
}

/// Counted before anything of that size is made. The same mesh can be in many places.
fn triangles(file: &File, places: &[Place]) -> Result<usize, Mistake> {
    let mut sizes: HashMap<usize, usize> = HashMap::new();
    let mut triangles = 0usize;
    for &Place { mesh, .. } in places {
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
    Ok(triangles)
}

fn triangles_of(file: &File, primitive: &Primitive) -> Result<usize, Mistake> {
    const TRIANGLES: u32 = 4;
    if primitive.mode.unwrap_or(TRIANGLES) != TRIANGLES {
        return Err(Mistake::with_fix(
            "has lines, loose points or strips, but only separate triangles can be read",
            format!("{EXPORT_AGAIN}, without loose edges and points"),
        ));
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

/// A small file can use the same shape keys in many places. Even if they move
/// nothing, finding that out takes time.
fn check_looked(count: usize) -> Result<(), Mistake> {
    /// Half a million points with 64 shape keys, which takes a few seconds.
    const MAX: usize = 32_000_000;
    match count <= MAX {
        true => Ok(()),
        false => Err(Mistake::with_fix(
            format!("has more than {MAX} points, counted once for each shape key"),
            "use fewer points or shape keys",
        )),
    }
}

struct Builder<'a> {
    file: &'a File<'a>,
    importers: &'a Importers,
    /// Larger textures are halved. Without it, those above the hard limit are refused.
    texture_size: Option<u32>,
    /// By their materials in the file.
    meshes: BTreeMap<Option<usize>, Mesh>,
    textures: Vec<Texture>,
    /// The texture for each picture in the file and the color that it is
    /// multiplied with.
    colored: HashMap<(Option<usize>, [u8; 4]), u32>,
    /// Those that animations change.
    looks: &'a Looks,
    /// How many the model has.
    shapes: usize,
    /// How many points they move so far, together.
    offsets: usize,
    /// The same, also with those that a shape turned out not to move.
    looked: usize,
}

impl Builder<'_> {
    /// `shapes` are those of the targets of its mesh.
    fn add(
        &mut self,
        primitive: &Primitive,
        place: Mat4,
        follow: &Follow,
        shapes: &[u32],
    ) -> Result<(), Mistake> {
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
            let mesh = self.empty_mesh(primitive.material, material)?;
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

        let weights = match follow {
            Follow::Bones(_) => Some(Weights::read(file, primitive)?),
            Follow::Nothing | Follow::One(_) => None,
        };

        let targets = primitive.targets.iter().zip(shapes);
        let targets = targets.map(|(target, shape)| {
            let of = |accessor| file.offsets(accessor, positions.count);
            Ok((*shape as usize, of(target.position)?, of(target.normal)?))
        });
        let targets = targets.collect::<Result<Vec<_>, Mistake>>()?;

        // What a mirror shows has its triangles the wrong way round.
        let mirrored = Mat3::from_mat4(place).determinant() < 0.0;
        // Only the points that are used, at their new places.
        let mut known: HashMap<u32, u32> = HashMap::new();
        let order = if mirrored { [0, 2, 1] } else { [0, 1, 2] };
        for triangle in 0..corners.as_ref().map_or(positions.count, |c| c.count) / 3 {
            let mut new = [0; 3];
            for (new, i) in new.iter_mut().zip(order) {
                let at = triangle * 3 + i;
                let old = match &corners {
                    Some(corners) => corners.whole::<1>(at)?[0],
                    None => at as u32,
                };
                if let Some(&point) = known.get(&old) {
                    *new = point;
                    continue;
                }
                let index = old as usize;
                let normal = match &normals {
                    Some(normals) => normals.floats(index)?,
                    None => [0.0, 0.0, 1.0],
                };
                if !Vec3::from(normal).is_finite() {
                    return Err("has a normal that is not a number".into());
                }
                let uv = uvs.as_ref().map(|uvs| uvs.floats(index)).transpose()?;
                let point = Point {
                    position: positions.floats(index)?,
                    normal,
                    uv: uv.unwrap_or_default(),
                };
                *new = mesh.points.len() as u32;
                mesh.points.push(point.moved(&place));
                self.looked += targets.len();
                check_looked(self.looked)?;
                for (shape, positions, normals) in &targets {
                    let offset = Offset {
                        point: *new,
                        position: positions.at(index)?,
                        normal: normals.at(index)?,
                    };
                    let offset = offset.moved(&point, &place);
                    if offset.is_visible() {
                        self.offsets += 1;
                        Model::check_offsets(self.offsets)?;
                        mesh.shapes[*shape].push(offset);
                    }
                }
                match (follow, &weights) {
                    (Follow::Bones(bones), Some(weights)) => {
                        mesh.skins.push(weights.skin(index, bones)?);
                    }
                    (Follow::One(bone), _) => mesh.skins.push(Skin::one(*bone)),
                    _ => {}
                }
                // Without normals, each triangle is flat and shares no points.
                if normals.is_some() {
                    known.insert(old, *new);
                }
            }
            mesh.triangles.push(new);
            if normals.is_none() {
                mesh.flatten();
            }
        }
        Ok(())
    }

    /// `index` is the number of the material.
    fn empty_mesh(
        &mut self,
        index: Option<usize>,
        material: Option<&file::Material>,
    ) -> Result<Mesh, Mistake> {
        let plain = file::Material::default();
        let material = material.unwrap_or(&plain);
        let colors = &material.pbr_metallic_roughness;
        let moving = index.and_then(|index| self.looks.materials.get(&index));
        let look = match moving {
            Some(moving) => self.looks.all[usize::from(moving.look)].rest,
            None => Look {
                color: [1.0; 4],
                glow: looks::glow(material),
            },
        };
        let [r, g, b, a] = match moving {
            Some(moving) if moving.has_color => [1.0; 4],
            _ => looks::color(material),
        };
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
            look,
            moving_look: moving.map(|moving| moving.look),
            points: Vec::new(),
            skins: Vec::new(),
            shapes: vec![Vec::new(); self.shapes],
            triangles: Vec::new(),
        })
    }

    fn texture(&mut self, picture: Option<usize>, color: [u8; 4]) -> Result<u32, Mistake> {
        if let Some(&texture) = self.colored.get(&(picture, color)) {
            return Ok(texture);
        }
        let mut texture = match picture {
            None => Texture::new(1, 1, color.into())?,
            Some(index) => tinted(self.picture(index)?, color)?,
        };
        if let Some(size) = self.texture_size {
            texture.limit(size);
        }
        let index = self.textures.len() as u32;
        self.textures.push(texture);
        Model::check_textures(&self.textures)?;
        self.colored.insert((picture, color), index);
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
        let (None, Some((width, height))) = (self.texture_size, texture.reduced_from) else {
            return Ok(texture);
        };
        let max = Texture::MAX_SIZE;
        Err(Mistake::with_fix(
            format!(
                "has a picture of {width} x {height} pixels, but at most {max} x {max} are allowed"
            ),
            "make a lighter model with the command reduce-model, or make the picture smaller",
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
    Ok(Texture {
        reduced_from: texture.reduced_from,
        ..Texture::new(texture.width, texture.height, texture.rgba)?
    })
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
