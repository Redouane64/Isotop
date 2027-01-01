// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Compares two versions of a model as people see them: in small pictures from several
//! sides. Distances between surfaces don't show what people notice most, such as a stripe
//! that is now inside the body, or a white edge of the texture on a dark boot.

use assets::{Asset, Look, Mesh, Model, Point, Texture, Transparency};
use glam::{Mat4, Quat, Vec3};

use crate::color_of;

/// Width and height of a picture, which the model fills from corner to corner.
const SIZE: usize = 128;
/// Textures have no more detail than such a picture can show.
const TEXTURE_SIZE: u32 = 128;
/// How many animations are looked at, each at a third of its time.
const MAX_ANIMATIONS: usize = 3;
/// Around the model, and how far up the camera looks, in degrees. The first ones also
/// show the animations.
const SIDES: [(f32, f32); 6] = [
    (35.0, -20.0),
    (215.0, -20.0),
    (90.0, 0.0),
    (0.0, 0.0),
    (0.0, -90.0),
    (125.0, 40.0),
];
const SIDES_OF_ANIMATIONS: usize = 2;

/// How many pixels all triangles may cover in all pictures together. Detailed models come
/// to a hundredth of it. Otherwise a small file could keep the program busy for minutes.
const MAX_COVERED: usize = 20_000_000;

/// A color, if there is anything.
type Picture = Vec<Option<[f32; 3]>>;

/// The pictures of a model that its versions are compared with.
pub struct Looks {
    /// The matrices of the bones and the weights of the shapes. Empty without a skeleton.
    poses: Vec<(Vec<Mat4>, Vec<f32>)>,
    textures: Vec<Texture>,
    /// Those that animations change, as they are at rest.
    looks: Vec<Look>,
    /// How many pixels the longest side of each pose has.
    lengths: Vec<f32>,
    /// What moves each pose into its pictures.
    views: Vec<(usize, Mat4)>,
    pictures: Vec<Picture>,
}

/// How different two versions look.
#[derive(Clone, Copy, Debug, Default)]
pub struct Change {
    /// See [`assets::LighterVersion::change`].
    pub outline: f32,
    /// The share of the pixels of the model that have another color. Something thin can
    /// vanish while its outline moves only a little.
    pub surface: f32,
}

impl Looks {
    /// `None` if that would take too long.
    pub fn new(model: &Model) -> Option<Self> {
        let poses = model.skeleton.as_ref().map(|skeleton| {
            let animations = skeleton.animations.iter().take(MAX_ANIMATIONS).map(Some);
            let poses = [None].into_iter().chain(animations).map(|animation| {
                let seconds = animation.map_or(0.0, |animation| animation.seconds() / 3.0);
                let pose = skeleton.pose(animation, seconds);
                (pose.matrices(skeleton), pose.shapes().to_vec())
            });
            poses.collect()
        });
        let mut looks = Self {
            poses: poses.unwrap_or_default(),
            textures: small_textures(model),
            looks: (model.skeleton.as_ref()).map_or_else(Vec::new, |s| s.resting_looks()),
            lengths: Vec::new(),
            views: Vec::new(),
            pictures: Vec::new(),
        };
        let posed = looks.posed(&model.meshes);
        for (pose, points) in posed.iter().enumerate() {
            let (fit, length) = fit(points);
            looks.lengths.push(length);
            let count = if pose == 0 {
                SIDES.len()
            } else {
                SIDES_OF_ANIMATIONS
            };
            let turns = SIDES[..count].iter().map(|(around, up)| {
                Quat::from_rotation_x(up.to_radians()) * Quat::from_rotation_z(around.to_radians())
            });
            looks
                .views
                .extend(turns.map(|turn| (pose, Mat4::from_quat(turn) * fit)));
        }
        looks.pictures = looks.pictures(&model.meshes, &posed)?;
        Some(looks)
    }

    /// How different this version looks, in the worst of all poses, and on average from all
    /// sides. `None` if that would take too long.
    pub fn change(&self, meshes: &[Mesh]) -> Option<Change> {
        let pictures = self.pictures(meshes, &self.posed(meshes))?;
        let mut worst = Change::default();
        for (pose, length) in self.lengths.iter().enumerate() {
            let (mut different, mut outline, mut covered) = (0.0, 0.0, 0.0);
            let pairs = self.views.iter().zip(self.pictures.iter().zip(&pictures));
            for (_, (old, new)) in pairs.filter(|((of, _), _)| *of == pose) {
                let differences = old.iter().zip(new).map(|(a, b)| difference(*a, *b));
                different += differences.sum::<f32>();
                outline += self::outline(old);
                covered += old.iter().flatten().count() as f32;
            }
            worst.outline = (worst.outline).max(different / outline.max(1.0) / length);
            worst.surface = worst.surface.max(different / covered.max(1.0));
        }
        Some(worst)
    }

    /// The points of each mesh in each pose.
    fn posed(&self, meshes: &[Mesh]) -> Vec<Vec<Vec<Point>>> {
        if self.poses.is_empty() {
            return vec![meshes.iter().map(|mesh| mesh.points.clone()).collect()];
        }
        let poses = self.poses.iter().map(|(bones, shapes)| {
            let meshes = meshes.iter().map(|mesh| mesh.bent(bones, shapes));
            meshes.collect()
        });
        poses.collect()
    }

    fn pictures(&self, meshes: &[Mesh], posed: &[Vec<Vec<Point>>]) -> Option<Vec<Picture>> {
        let mut left = MAX_COVERED;
        let pictures = self.views.iter().map(|(pose, view)| {
            let mut canvas = Canvas {
                colors: vec![None; SIZE * SIZE],
                depths: vec![f32::INFINITY; SIZE * SIZE],
            };
            for (mesh, points) in meshes.iter().zip(&posed[*pose]) {
                let texture = |index: u32| self.textures.get(index as usize);
                let surface = Surface {
                    texture: texture(mesh.texture),
                    glow_texture: mesh.glow_texture.and_then(texture),
                    look: Display::new(mesh.shown_look(&self.looks)),
                    has_holes: mesh.transparency == Transparency::CutOut,
                    both_sides: mesh.both_sides,
                };
                let points: Vec<Point> = points.iter().map(|point| point.moved(view)).collect();
                for triangle in &mesh.triangles {
                    let corners = triangle.map(|i| &points[i as usize]);
                    let colors = triangle.map(|i| color_of(mesh, i as usize));
                    left = left.checked_sub(canvas.draw(corners, colors, &surface))?;
                }
            }

            Some(canvas.colors)
        });
        pictures.collect()
    }
}

/// What a mesh looks like everywhere.
struct Surface<'a> {
    texture: Option<&'a Texture>,
    glow_texture: Option<&'a Texture>,
    look: Display,
    has_holes: bool,
    both_sides: bool,
}

/// A look with values as textures have them, which are not in proportion to light.
struct Display {
    color: [f32; 4],
    glow: [f32; 3],
}

impl Display {
    fn new(look: Look) -> Self {
        let curve = |n: f32| libm::powf(n, 1.0 / 2.2);
        let [red, green, blue, alpha] = look.color;
        Self {
            color: [curve(red), curve(green), curve(blue), alpha],
            glow: look.glow.map(curve),
        }
    }

    fn shown(&self, color: [f32; 4], glow: [f32; 4]) -> [f32; 3] {
        std::array::from_fn(|i| (color[i] * self.color[i] + self.glow[i] * glow[i]).min(1.0))
    }
}

/// Smaller ones where they repeat, because then more of them is in a pixel.
fn small_textures(model: &Model) -> Vec<Texture> {
    let textures = model.textures.iter().zip(0..);
    let small = textures.map(|(texture, index)| {
        let uses = |mesh: &&Mesh| mesh.texture == index || mesh.glow_texture == Some(index);
        let meshes = model.meshes.iter().filter(uses);
        let uvs = meshes
            .flat_map(|mesh| &mesh.points)
            .flat_map(|point| point.uv);
        let repeats = uvs.fold(1.0, |max: f32, n| max.max(n.abs()));
        let mut texture = texture.clone();
        texture.limit(((TEXTURE_SIZE as f32 / repeats) as u32).max(1));
        texture
    });
    small.collect()
}

/// Moves the middle of the points to the origin, and makes the box around them so large that
/// its corners stay in the picture however it is turned, with room for the outline. Also
/// returns how long its longest side is then.
fn fit(meshes: &[Vec<Point>]) -> (Mat4, f32) {
    let points = meshes
        .iter()
        .flatten()
        .map(|point| Vec3::from(point.position));
    let (low, high) = points.fold((Vec3::MAX, Vec3::MIN), |(low, high), point| {
        (low.min(point), high.max(point))
    });
    // Everything can be at one place.
    let size = (high - low).max(Vec3::splat(1e-6));
    let scale = (SIZE - 2) as f32 / size.length();
    let fit =
        Mat4::from_scale(Vec3::splat(scale)) * Mat4::from_translation(-(low + (high - low) / 2.0));
    (fit, size.max_element() * scale)
}

/// From 0 to 1.
fn difference(a: Option<[f32; 3]>, b: Option<[f32; 3]>) -> f32 {
    match (a, b) {
        (Some(a), Some(b)) => (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f32::max),
        (None, None) => 0.0,
        // The background can have any color.
        _ => 1.0,
    }
}

/// How long the outline is, in pixels.
fn outline(picture: &Picture) -> f32 {
    let is_edge = |a: &Option<[f32; 3]>, b: &Option<[f32; 3]>| a.is_some() != b.is_some();
    let rows = picture.chunks(SIZE);
    let beside = rows.flat_map(|row| row.iter().zip(&row[1..]));
    let below = picture.iter().zip(&picture[SIZE..]);
    let edges = beside.chain(below).filter(|(a, b)| is_edge(a, b)).count();
    // A slanted line has more steps than it is long: a circle 4 / pi times as many.
    edges as f32 * std::f32::consts::FRAC_PI_4
}

struct Canvas {
    colors: Picture,
    depths: Vec<f32>,
}

impl Canvas {
    /// Seen along Y. Parts of the model outside the picture are left out. Returns how many
    /// pixels it looked at.
    fn draw(&mut self, corners: [&Point; 3], colors: [[f32; 4]; 3], surface: &Surface) -> usize {
        let half = SIZE as f32 / 2.0;
        let places = corners.map(|point| {
            let [x, y, z] = point.position;
            Vec3::new(x + half, half - z, y)
        });
        let [a, b, c] = places;
        let side = |from: Vec3, to: Vec3, x: f32, y: f32| {
            (to.x - from.x) * (y - from.y) - (to.y - from.y) * (x - from.x)
        };
        // Negative, because rows run down. Others show their back.
        let area = side(a, b, c.x, c.y);
        let is_back = area > 0.0;
        if area == 0.0 || !area.is_finite() || is_back && !surface.both_sides {
            return 0;
        }
        // From the first to after the last pixel whose middle can be inside.
        let range = |n: [f32; 3]| {
            let low = n.into_iter().fold(f32::INFINITY, f32::min);
            let high = n.into_iter().fold(f32::NEG_INFINITY, f32::max);
            (low - 0.5).ceil().max(0.0) as usize..((high + 0.5).floor().max(0.0) as usize).min(SIZE)
        };
        let (rows, columns) = (
            range(places.map(|place| place.y)),
            range(places.map(|place| place.x)),
        );
        let covered = rows.len() * columns.len();
        for row in rows {
            for column in columns.clone() {
                let (x, y) = (column as f32 + 0.5, row as f32 + 0.5);
                let shares = [side(b, c, x, y), side(c, a, x, y), side(a, b, x, y)];
                let shares = shares.map(|share| share / area);
                if shares.iter().any(|share| *share < 0.0) {
                    continue;
                }
                let depth: f32 = (0..3).map(|i| places[i].z * shares[i]).sum();
                let at = row * SIZE + column;
                if depth < self.depths[at]
                    && let Some(color) = color(corners, colors, shares, is_back, surface)
                {
                    (self.depths[at], self.colors[at]) = (depth, Some(color));
                }
            }
        }
        covered
    }
}

/// `None` in a hole.
fn color(
    corners: [&Point; 3],
    colors: [[f32; 4]; 3],
    shares: [f32; 3],
    is_back: bool,
    surface: &Surface,
) -> Option<[f32; 3]> {
    let mix = |of: fn(&Point) -> f32| -> f32 { (0..3).map(|i| of(corners[i]) * shares[i]).sum() };
    // From above and the left, and never quite dark.
    let light = Vec3::new(-0.4, -0.6, 0.7).normalize();
    let normal = Vec3::new(
        mix(|p| p.normal[0]),
        mix(|p| p.normal[1]),
        mix(|p| p.normal[2]),
    );
    let facing = normal.normalize_or_zero().dot(light);
    let light = 0.6 + 0.4 * if is_back { -facing } else { facing };
    let uv = [mix(|p| p.uv[0]), mix(|p| p.uv[1])];
    let texel = |texture: Option<&Texture>| texture.map_or(Some([1.0; 4]), |t| texel(t, uv));
    let (texture, glow) = (texel(surface.texture)?, texel(surface.glow_texture)?);
    let painted = |i: usize| {
        (0..3)
            .map(|corner| colors[corner][i] * shares[corner])
            .sum::<f32>()
    };
    let [red, green, blue, alpha] = std::array::from_fn(|i| texture[i] * painted(i));
    let is_hole = surface.has_holes && alpha * surface.look.color[3] < 0.5;
    let color = [red * light, green * light, blue * light, alpha];
    (!is_hole).then(|| surface.look.shown(color, glow))
}

/// From 0 to 1, at a place on the texture, which repeats.
fn texel(texture: &Texture, [u, v]: [f32; 2]) -> Option<[f32; 4]> {
    let pixel = |share: f32, size: u32| (share.rem_euclid(1.0) * size as f32) as u32 % size;
    let (x, y) = (pixel(u, texture.width), pixel(v, texture.height));
    let at = (y as usize * texture.width as usize + x as usize) * 4;
    let rgba: &[u8; 4] = texture.rgba[at..].first_chunk()?;
    Some(rgba.map(|n| f32::from(n) / 255.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cube whose texture is `color`, with a second one in white, `size` as large, around
    /// the same middle.
    fn cubes(color: [u8; 4], size: f32) -> Model {
        let mut model = Model::placeholder();
        let mut second = model.meshes[0].clone();
        second.texture = 1;
        for point in &mut second.points {
            let [x, y, z] = point.position;
            point.position = [x * size, y * size, (z - 0.5) * size + 0.5];
        }
        model.meshes.push(second);
        model.textures = [color, [255; 4]]
            .map(|rgba| Texture::new(1, 1, rgba.into()).unwrap())
            .into();
        model
    }

    #[test]
    fn a_change_is_what_people_see() {
        let change = |from: &Model, to: &Model| {
            let looks = Looks::new(from).unwrap();
            looks.change(&to.meshes).unwrap()
        };
        let red = cubes([255, 0, 0, 255], 0.5);
        assert_eq!(change(&red, &red).outline, 0.0);
        // Nobody sees what is inside.
        let mut hollow = red.clone();
        hollow.meshes.truncate(1);
        assert_eq!(change(&red, &hollow).outline, 0.0);
        // A hundredth of the size, half of it on each side.
        let larger = change(&red, &cubes([255, 0, 0, 255], 1.01));
        assert!(larger.surface > 0.3, "{larger:?}");
        let mut gone = red.clone();
        gone.meshes.clear();
        assert_eq!(change(&red, &gone).surface, 1.0);
        // The outline stays, but not the color.
        let around = cubes([255, 0, 0, 255], 1.0001);
        let mut stripped = around.clone();
        stripped.meshes.truncate(1);
        assert!(change(&around, &stripped).surface > 0.3);
    }

    fn change(from: &Model, to: &[Mesh]) -> Change {
        Looks::new(from).unwrap().change(to).unwrap()
    }

    #[test]
    fn stripes_that_vanish_are_a_change() {
        // Each side has points of its own, so this paints every second one.
        let mut striped = cubes([255; 4], 0.5);
        let mesh = &mut striped.meshes[0];
        let colors =
            (0..mesh.points.len()).map(|i| [255, 0, 0, 255].map(|n| n.max(i as u8 / 4 % 2 * 255)));
        mesh.colors = colors.collect();
        assert_eq!(change(&striped, &striped.meshes).surface, 0.0);
        let mut plain = striped.clone();
        plain.meshes[0].colors.clear();
        let change = change(&striped, &plain.meshes);
        assert!(change.surface > 0.25, "{change:?}");
    }

    #[test]
    fn the_alpha_of_points_makes_holes() {
        let mut cube = cubes([255; 4], 0.5);
        cube.meshes.truncate(1);
        let mesh = &mut cube.meshes[0];
        mesh.colors = vec![[255, 255, 255, 100]; mesh.points.len()];
        let solid = cube.clone();
        cube.meshes[0].transparency = Transparency::CutOut;
        assert_eq!(change(&solid, &cube.meshes).surface, 1.0);
    }

    #[test]
    fn a_glow_counts_where_its_picture_is_bright() {
        // The second texture is black, and only the glow uses it.
        let mut dark = cubes([0, 0, 0, 255], 0.5);
        dark.meshes.truncate(1);
        dark.textures[1] = Texture::new(1, 1, vec![0, 0, 0, 255]).unwrap();
        let mut glowing = dark.clone();
        glowing.meshes[0].look.glow = [1.0; 3];
        assert!(change(&dark, &glowing.meshes).surface > 0.9);
        glowing.meshes[0].glow_texture = Some(1);
        assert_eq!(change(&dark, &glowing.meshes).surface, 0.0);
    }

    #[test]
    fn a_texture_of_a_glow_that_repeats_is_small() {
        let mut model = cubes([255; 4], 0.5);
        model.textures[1] = Texture::new(128, 128, vec![255; 128 * 128 * 4]).unwrap();
        model.meshes.truncate(1);
        model.meshes[0].glow_texture = Some(1);
        for point in &mut model.meshes[0].points {
            point.uv = [4.0, 0.0];
        }
        assert_eq!(small_textures(&model)[1].width, 32);
    }

    #[test]
    fn an_open_sheet_counts_from_behind() {
        let mut sheet = cubes([255; 4], 0.5);
        sheet.meshes.truncate(1);
        let mesh = &mut sheet.meshes[0];
        // One side of the cube, which most pictures show from behind.
        let side = |points: &[Point], [i, ..]: &[u32; 3]| points[*i as usize].normal[1] > 0.9;
        mesh.triangles
            .retain(|triangle| side(&mesh.points, triangle));
        assert_eq!(mesh.triangles.len(), 2);
        let pixels = |model: &Model| {
            let looks = Looks::new(model).unwrap();
            looks
                .pictures
                .iter()
                .map(|picture| picture.iter().flatten().count())
                .collect::<Vec<_>>()
        };
        let front = pixels(&sheet);
        let mut both = sheet.clone();
        both.meshes[0].both_sides = true;
        let all = pixels(&both);
        let hidden = front
            .iter()
            .zip(&all)
            .filter(|(front, all)| **front == 0 && **all > 0);
        assert!(hidden.count() >= 2, "{front:?} {all:?}");
        assert!(change(&both, &sheet.meshes).surface > 0.3);

        // A back is lit like the front of a sheet that faces the other way.
        let mut turned = sheet.clone();
        let mesh = &mut turned.meshes[0];
        mesh.triangles
            .iter_mut()
            .for_each(|triangle| triangle.reverse());
        for point in &mut mesh.points {
            point.normal = point.normal.map(|n| -n);
        }
        mesh.both_sides = true;
        let change = change(&both, &turned.meshes);
        assert!(change.surface < 1e-4, "{change:?}");
    }

    #[test]
    fn an_outline_that_moves_by_a_share_changes_by_it() {
        let cube = cubes([255; 4], 0.5);
        let mut lower = cube.clone();
        for point in &mut lower.meshes[0].points {
            point.position[2] *= 0.9;
        }
        // A tenth of one side of four, as seen from most sides.
        let change = Looks::new(&cube).unwrap().change(&lower.meshes).unwrap();
        assert!((0.01..0.05).contains(&change.outline), "{change:?}");
    }
}
