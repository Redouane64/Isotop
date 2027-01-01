// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Compares two versions of a model as people see them: in small pictures from several
//! sides. Distances between surfaces don't show what people notice most, such as a stripe
//! that is now inside the body, or a white edge of the texture on a dark boot.

use assets::{Asset, Look, Mesh, Model, Point, Texture, Transparency};
use glam::{Mat4, Quat, Vec3};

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
                let texture = self.textures.get(mesh.texture as usize);
                let look = Display::new(mesh.shown_look(&self.looks));
                let has_holes = mesh.transparency == Transparency::CutOut;
                let points: Vec<Point> = points.iter().map(|point| point.moved(view)).collect();
                for triangle in &mesh.triangles {
                    let corners = triangle.map(|i| &points[i as usize]);
                    left = left.checked_sub(canvas.draw(corners, texture, &look, has_holes))?;
                }
            }

            Some(canvas.colors)
        });
        pictures.collect()
    }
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

    fn shown(&self, color: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|i| (color[i] * self.color[i] + self.glow[i]).min(1.0))
    }
}

/// Smaller ones where they repeat, because then more of them is in a pixel.
fn small_textures(model: &Model) -> Vec<Texture> {
    let textures = model.textures.iter().zip(0..);
    let small = textures.map(|(texture, index)| {
        let meshes = model.meshes.iter().filter(|mesh| mesh.texture == index);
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
    fn draw(
        &mut self,
        corners: [&Point; 3],
        texture: Option<&Texture>,
        look: &Display,
        has_holes: bool,
    ) -> usize {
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
        if area >= 0.0 || !area.is_finite() {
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
                    && let Some(color) = color(corners, shares, texture, look, has_holes)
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
    shares: [f32; 3],
    texture: Option<&Texture>,
    look: &Display,
    has_holes: bool,
) -> Option<[f32; 3]> {
    let mix = |of: fn(&Point) -> f32| -> f32 { (0..3).map(|i| of(corners[i]) * shares[i]).sum() };
    // From above and the left, and never quite dark.
    let light = Vec3::new(-0.4, -0.6, 0.7).normalize();
    let normal = Vec3::new(
        mix(|p| p.normal[0]),
        mix(|p| p.normal[1]),
        mix(|p| p.normal[2]),
    );
    let light = 0.6 + 0.4 * normal.normalize_or_zero().dot(light);
    let Some(texture) = texture else {
        return Some(look.shown([light; 3]));
    };
    let pixel = |share: f32, size: u32| (share.rem_euclid(1.0) * size as f32) as u32 % size;
    let (x, y) = (
        pixel(mix(|p| p.uv[0]), texture.width),
        pixel(mix(|p| p.uv[1]), texture.height),
    );
    let at = (y as usize * texture.width as usize + x as usize) * 4;
    let [red, green, blue, alpha] = *texture.rgba[at..].first_chunk()?;
    let color = [red, green, blue].map(|n| f32::from(n) / 255.0 * light);
    let alpha = f32::from(alpha) / 255.0 * look.color[3];
    (!has_holes || alpha >= 0.5).then(|| look.shown(color))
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
