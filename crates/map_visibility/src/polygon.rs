// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Flat convex shapes, and how planes cut them.

use glam::{DVec2, DVec3};

/// The points `p` where `normal.dot(p) == distance`. Larger is in front.
#[derive(Clone, Copy, Debug)]
pub struct Plane {
    pub normal: DVec3,
    pub distance: f64,
}

impl Plane {
    pub fn height(&self, p: DVec3) -> f64 {
        self.normal.dot(p) - self.distance
    }

    pub fn flipped(&self) -> Self {
        Self {
            normal: -self.normal,
            distance: -self.distance,
        }
    }

    /// Moved against its normal, so that more is in front of it.
    pub fn back_by(&self, distance: f64) -> Self {
        Self {
            distance: self.distance - distance,
            ..*self
        }
    }

    /// The lowest and the highest point.
    pub fn heights(&self, points: &[DVec3]) -> (f64, f64) {
        let heights = points.iter().map(|p| self.height(*p));
        heights.fold((f64::MAX, f64::MIN), |(low, high), h| {
            (low.min(h), high.max(h))
        })
    }
}

const MAX_CORNERS: usize = 32;

/// Its corners go around it, in either direction. It lives on the stack because
/// millions of them are made.
#[derive(Clone, Copy, Debug)]
pub struct Polygon {
    corners: [DVec3; MAX_CORNERS],
    count: usize,
}

impl Polygon {
    /// `None` if there are too many corners.
    pub fn new(corners: impl IntoIterator<Item = DVec3>) -> Option<Self> {
        let mut polygon = Self {
            corners: [DVec3::ZERO; MAX_CORNERS],
            count: 0,
        };
        for corner in corners {
            *polygon.corners.get_mut(polygon.count)? = corner;
            polygon.count += 1;
        }
        Some(polygon)
    }

    /// A square on the plane, with its middle as close as possible to `middle`.
    pub fn square(plane: &Plane, middle: DVec3, half: f64) -> Self {
        let middle = middle - plane.normal * plane.height(middle);
        let (u, v) = plane.normal.any_orthonormal_pair();
        let corner = |a, b| middle + (u * a + v * b) * half;
        Self::new([
            corner(-1., -1.),
            corner(1., -1.),
            corner(1., 1.),
            corner(-1., 1.),
        ])
        .expect("four corners fit")
    }

    pub fn corners(&self) -> &[DVec3] {
        &self.corners[..self.count]
    }

    /// The part in front of the plane. It never leaves out anything that is: with
    /// too many corners, it returns everything.
    pub fn in_front(&self, plane: &Plane) -> Option<Self> {
        let (low, high) = plane.heights(self.corners());
        if high <= 0.0 {
            return None;
        }
        if low >= 0.0 {
            return Some(*self);
        }
        let next = self.corners().iter().cycle().skip(1);
        let cut = self.corners().iter().zip(next).flat_map(|(&a, &b)| {
            let (from, to) = (plane.height(a), plane.height(b));
            let crosses = (from > 0.0 && to < 0.0) || (from < 0.0 && to > 0.0);
            let crossing = crosses.then(|| a + (b - a) * (from / (from - to)));
            (from >= 0.0).then_some(a).into_iter().chain(crossing)
        });
        Some(Self::new(cut).unwrap_or(*self))
    }

    pub fn area(&self) -> f64 {
        let first = self.corners[0];
        let pairs = self.corners()[1..].windows(2);
        let double = pairs.map(|p| (p[0] - first).cross(p[1] - first));
        double.sum::<DVec3>().length() / 2.0
    }

    /// The smallest convex shape around two on the same plane, or with too many
    /// corners a rectangle around them.
    pub fn around(&self, other: &Self, normal: DVec3) -> Self {
        let (u, v) = normal.any_orthonormal_pair();
        let height = normal * normal.dot(self.corners[0]);
        let place = |p: DVec2| height + u * p.x + v * p.y;
        let all = self.corners().iter().chain(other.corners());
        let mut flat: Vec<DVec2> = all.map(|p| DVec2::new(u.dot(*p), v.dot(*p))).collect();
        flat.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
        // One side from left to right, then the other one back.
        let mut hull: Vec<DVec2> = Vec::new();
        for forward in [true, false] {
            let start = hull.len();
            let mut add = |p: DVec2| {
                while let [.., a, b] = hull[start..]
                    && (b - a).perp_dot(p - b) <= 0.0
                {
                    hull.pop();
                }
                hull.push(p);
            };
            match forward {
                true => flat.iter().copied().for_each(&mut add),
                false => flat.iter().rev().copied().for_each(&mut add),
            }
            hull.pop(); // The other side starts with it.
        }
        Self::new(hull.into_iter().map(place)).unwrap_or_else(|| {
            let low = flat.iter().copied().fold(DVec2::MAX, DVec2::min);
            let high = flat.iter().copied().fold(DVec2::MIN, DVec2::max);
            let corners = [
                low,
                DVec2::new(high.x, low.y),
                high,
                DVec2::new(low.x, high.y),
            ];
            Self::new(corners.map(place)).expect("four corners fit")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLOOR: Plane = Plane {
        normal: DVec3::Z,
        distance: 1.0,
    };

    fn right_of(x: f64) -> Plane {
        Plane {
            normal: DVec3::X,
            distance: x,
        }
    }

    #[test]
    fn planes_cut_polygons() {
        let square = Polygon::square(&FLOOR, DVec3::ZERO, 2.0);
        assert!((square.area() - 16.0).abs() < 1e-9);
        let part = square.in_front(&right_of(1.0)).unwrap();
        assert!((part.area() - 4.0).abs() < 1e-9);
        assert!(square.in_front(&right_of(2.0)).is_none());
        let whole = square.in_front(&right_of(-2.0)).unwrap();
        assert_eq!(whole.corners(), square.corners());
    }

    #[test]
    fn a_hull_holds_both_shapes() {
        let a = Polygon::square(&FLOOR, DVec3::ZERO, 1.0);
        let b = Polygon::square(&FLOOR, DVec3::new(4.0, 0.0, 0.0), 1.0);
        let hull = a.around(&b, FLOOR.normal);
        assert_eq!(hull.corners().len(), 4);
        assert!((hull.area() - 12.0).abs() < 1e-9);
        assert!(hull.corners().iter().all(|p| p.z == 1.0));

        // Too many corners become a rectangle.
        let circle = |x: f64| {
            let point = |i: u32| {
                let (y, z) = (f64::from(i) * 0.2).sin_cos();
                DVec3::new(x + y, z, 1.0)
            };
            Polygon::new((0..31).map(point)).unwrap()
        };
        let hull = circle(0.0).around(&circle(0.5), FLOOR.normal);
        assert_eq!(hull.corners().len(), 4);
        assert!(hull.area() > circle(0.0).area());
    }
}
