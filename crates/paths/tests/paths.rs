// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use glam::Vec3;
use paths::*;

fn points(all: &[([f32; 3], Option<f32>)]) -> Vec<Point> {
    let point = |&(place, radius): &([f32; 3], _)| Point {
        place: place.into(),
        radius,
    };
    all.iter().map(point).collect()
}

fn path(all: &[([f32; 3], Option<f32>)], is_closed: bool) -> Result<Path, Error> {
    Path::new(&points(all), is_closed)
}

const RAILS: [([f32; 3], Option<f32>); 4] = [
    ([0.0, 0.0, 0.0], None),
    ([20.0, 0.0, 0.0], Some(8.0)),
    ([20.0, 16.0, 0.0], Some(8.0)),
    ([40.0, 16.0, 2.0], None),
];

/// Numbers that are the same in every run.
struct Random(u64);

impl Random {
    /// From 0 to 1.
    fn next(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 40) as f32 / (1 << 24) as f32
    }

    /// Of points up to `size` metres from the middle, close to each other or in one line
    /// now and then.
    fn path(&mut self, size: f32) -> Result<Path, Error> {
        let count = 2 + (self.next() * 8.0) as usize;
        let mut all: Vec<Point> = Vec::new();
        for _ in 0..count {
            let any = Vec3::from_array([(); 3].map(|()| self.next() * 2.0 - 1.0)) * size;
            let place = match (all.as_slice(), self.next()) {
                ([.., a], ..0.1) => a.place + any / size * 0.02,
                ([.., a, b], ..0.2) => b.place + (b.place - a.place) / 2.0,
                _ => any,
            };
            let radius = (self.next() < 0.3).then(|| 0.01 + self.next() * size / 4.0);
            all.push(Point { place, radius });
        }
        Path::new(&all, self.next() < 0.5)
    }
}

/// Client and server on any system must agree. The numbers were calculated by hand, from
/// two quarters of a circle and a hill.
#[test]
fn places_are_the_same_on_every_system() {
    let rails = path(&RAILS, false).unwrap();
    assert!((rails.length() - 49.232_492_47).abs() < 1e-6);
    for (distance, place, direction) in [
        (-5.0, [0.0; 3], [1.0, 0.0, 0.0]),
        (7.5, [7.5, 0.0, 0.0], [1.0, 0.0, 0.0]),
        (
            16.18879020,
            [16.000000, 1.071797, 0.0],
            [0.866025, 0.500000, 0.0],
        ),
        (
            28.755_160_82,
            [21.066_478, 12.0, 0.106_648],
            [0.497_519, 0.866_025, 0.049_752],
        ),
        (
            42.132_741_23,
            [32.935_483, 16.0, 1.293_548],
            [0.995_037, 0.0, 0.099_504],
        ),
        (1e9, [40.0, 16.0, 2.0], [0.995_037, 0.0, 0.099_504]),
    ] {
        let spot = rails.at(distance);
        let is_near = |a: Vec3, b: [f32; 3]| a.abs_diff_eq(b.into(), 1e-4);
        assert!(is_near(spot.place, place), "{distance}: {spot:?}");
        assert!(is_near(spot.direction, direction), "{distance}: {spot:?}");
    }
}

#[test]
fn parts_are_straight_or_bends() {
    let rails = path(&RAILS, false).unwrap();
    let bends: Vec<_> = rails.parts().iter().map(|part| part.bend).collect();
    // Both bends use up the way between them.
    let [None, Some(a), Some(b), None] = bends[..] else {
        panic!("{bends:?}");
    };
    for bend in [a, b] {
        assert!((bend.radius - 8.0).abs() < 1e-6);
        assert!((bend.angle - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    }
    let mut end = 0.0;
    for part in rails.parts() {
        assert_eq!(part.start, end);
        end += part.length;
    }
    assert_eq!(rails.length(), end);
}

#[test]
fn a_corner_without_a_radius_takes_half_of_the_shorter_side() {
    let square = [
        [0.0; 3],
        [10.0, 0.0, 0.0],
        [10.0, 6.0, 0.0],
        [0.0, 6.0, 0.0],
    ];
    let square = square.map(|place| (place, None));
    let closed = path(&square, true).unwrap();
    // Four quarters of a circle, and two straight parts of 4 m.
    assert!((closed.length() - (6.0 * std::f64::consts::PI + 8.0)).abs() < 1e-6);
    assert!(closed.is_closed());
    // It begins after the bend at the first point.
    assert_eq!(closed.at(0.0).place, Vec3::new(3.0, 0.0, 0.0));
    let length = closed.length();
    for distance in [0.0, 5.0, 17.0] {
        for round in [-2.0, 1.0, 1000.0] {
            let (a, b) = (closed.at(distance), closed.at(distance + round * length));
            assert!(a.place.abs_diff_eq(b.place, 1e-5));
        }
    }
    let open = path(&square, false).unwrap();
    assert_eq!(open.at(f64::INFINITY).place, Vec3::new(0.0, 6.0, 0.0));
}

#[test]
fn points_in_one_line_have_no_corner() {
    let line = [
        ([0.0; 3], Some(5.0)),
        ([1.0, 1.0, 1.0], Some(500.0)),
        ([3.0, 3.0, 3.0], None),
        ([4.0, 4.0, 4.0], None),
    ];
    let line = path(&line, false).unwrap();
    assert!(line.parts().iter().all(|part| part.bend.is_none()));
    assert!((line.length() - 48f64.sqrt()).abs() < 1e-6);
}

#[test]
fn mistakes_name_the_point_and_a_radius_that_fits() {
    let with = |radii: [Option<f32>; 2], middle: f32| {
        let mut rails = RAILS;
        rails[2].0[1] = middle;
        rails[3].0[1] = middle;
        (rails[1].1, rails[2].1) = (radii[0], radii[1]);
        path(&rails, false)
    };
    let error = with([Some(8.0); 2], 15.0).unwrap_err();
    let Error::TooLargeTogether {
        points: [1, 2],
        largest,
    } = error
    else {
        panic!("{error:?}");
    };
    assert!((largest - 7.5).abs() < 1e-6);
    assert!(with([Some(7.5); 2], 15.0).is_ok());
    // Beside a corner without a radius, which takes half.
    let error = with([Some(8.0), None], 15.0).unwrap_err();
    assert_eq!(error.fix(), "use a radius of at most 7.5");
    // As long as the other one leaves room.
    assert!(with([Some(12.0), Some(3.0)], 15.0).is_ok());
    assert!(with([Some(12.0), Some(3.01)], 15.0).is_err());
    // The way at the end of the path is too short.
    let error = with([None, Some(50.0)], 200.0).unwrap_err();
    assert!(
        matches!(error, Error::TooLarge { point: 2, largest } if (largest - 20.099).abs() < 1e-2)
    );

    let error = |all: &[[f32; 3]], is_closed| {
        let all: Vec<_> = all.iter().map(|place| (*place, None)).collect();
        path(&all, is_closed).unwrap_err()
    };
    let (o, x, y) = ([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    assert_eq!(error(&[], false), Error::TooFew { is_closed: false });
    assert_eq!(error(&[o, x], true), Error::TooFew { is_closed: true });
    assert_eq!(
        error(&[o, x, x], false),
        Error::SamePlace { points: [1, 2] }
    );
    assert_eq!(
        error(&[o, x, y, o], true),
        Error::SamePlace { points: [3, 0] }
    );
    let almost_back = [0.0, 0.05, 0.0];
    assert_eq!(
        error(&[o, x, almost_back], false),
        Error::TurnsBack { point: 1 }
    );
    assert_eq!(
        error(&[o, x, [2.0, 0.0, 0.0]], true),
        Error::TurnsBack { point: 0 }
    );
    for wrong in [f32::NAN, f32::INFINITY] {
        assert_eq!(
            error(&[o, [0.0, wrong, 0.0]], false),
            Error::NotFinite { point: 1 }
        );
    }
    for wrong in [f32::NAN, f32::INFINITY, 0.0, -1.0] {
        let error = path(&[(o, None), (x, Some(wrong)), (y, None)], false).unwrap_err();
        assert_eq!(error, Error::WrongRadius { point: 1 });
    }
}

/// Whoever follows the advice has no such mistake at these points any more.
#[test]
fn the_largest_radius_fits() {
    let mut random = Random(3);
    let mut count = 0;
    for _ in 0..5000 {
        let mut all: Vec<Point> = Vec::new();
        for _ in 0..4 {
            let place = [(); 3].map(|()| random.next() * 20.0);
            let radius = (random.next() < 0.7).then(|| 0.01 + random.next() * 10.0);
            all.push(Point {
                place: place.into(),
                radius,
            });
        }
        let fixed: Vec<usize> = match Path::new(&all, true) {
            Err(Error::TooLarge { point, largest }) => {
                all[point].radius = Some(largest as f32);
                vec![point]
            }
            Err(Error::TooLargeTogether { points, largest }) => {
                for i in points {
                    all[i].radius = Some(largest as f32);
                }
                points.into()
            }
            _ => continue,
        };
        if fixed.iter().any(|i| all[*i].radius.unwrap() < MIN_RADIUS) {
            continue;
        }
        count += 1;
        match Path::new(&all, true) {
            Err(Error::TooLarge { point, .. }) => assert!(!fixed.contains(&point), "{all:?}"),
            Err(Error::TooLargeTogether { points, .. }) => {
                // The next pair can still have a mistake of its own.
                assert_ne!(points.to_vec(), fixed, "{all:?}");
            }
            other => assert!(other.is_ok()),
        }
    }
    assert!(count > 1000);
}

#[test]
fn a_walk_is_even_and_as_long_as_the_path() {
    const STEP: f64 = 0.01;
    let mut random = Random(1);
    let mut count = 0;
    while count < 200 {
        let Ok(path) = random.path(20.0) else {
            continue;
        };
        count += 1;
        let smallest = path.parts().iter().filter_map(|part| part.bend);
        let smallest = smallest
            .map(|bend| bend.radius)
            .fold(f64::INFINITY, f64::min);
        let mut walked = 0.0;
        let mut last = path.at(0.0);
        let steps = (path.length() / STEP) as usize;
        for i in 1..=steps {
            let spot = path.at(i as f64 * STEP);
            assert!((spot.direction.length() - 1.0).abs() < 1e-5);
            let way = spot.place.distance(last.place);
            // Shorter only by what a bend cuts off.
            let is_even = f64::from(way) < STEP + 1e-5;
            assert!(is_even, "{way} at step {i} of {path:?}");
            if smallest > 1.0 {
                assert!(
                    f64::from(way) > STEP - 1e-5,
                    "{way} at step {i} of {path:?}"
                );
                let turned = f64::from(spot.direction.distance(last.direction));
                assert!(
                    turned < STEP / smallest + 2e-4,
                    "{turned} at step {i} of {path:?}"
                );
            }
            walked += f64::from(way);
            last = spot;
        }
        walked += f64::from(path.at(path.length() - 1e-9).place.distance(last.place));
        if smallest > 1.0 {
            assert!(
                (walked - path.length()).abs() < 1e-3 * path.length(),
                "{path:?}"
            );
        }
        if path.is_closed() {
            let (start, end) = (path.at(0.0), path.at(path.length() - 1e-9));
            assert!(start.place.abs_diff_eq(end.place, 1e-4));
        }
    }
}

#[test]
fn random_paths_stay_in_the_box_around_their_points() {
    let mut random = Random(2);
    let (mut good, mut bad) = (0, 0);
    for i in 0..20_000 {
        let Ok(path) = random.path([1.0, 1000.0, 1e30][i % 3]) else {
            bad += 1;
            continue;
        };
        good += 1;
        let places = || path.points().iter().map(|point| point.place);
        let min = places().reduce(Vec3::min).unwrap();
        let max = places().reduce(Vec3::max).unwrap();
        let error = Vec3::splat(1e-5 + (max - min).max_element() * 1e-5);
        assert!(path.length() > 0.0 && path.length().is_finite());
        for part in 0..=50 {
            let spot = path.at(path.length() * f64::from(part) / 50.0);
            assert!(spot.place.cmpge(min - error).all(), "{spot:?} {path:?}");
            assert!(spot.place.cmple(max + error).all(), "{spot:?} {path:?}");
            assert!(spot.direction.is_finite());
        }
        for wrong in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(path.at(wrong).place.is_finite());
        }
        for wrong in [Vec3::NAN, Vec3::INFINITY, Vec3::MAX] {
            assert!((0.0..=path.length()).contains(&path.nearest(wrong)));
        }
    }
    assert!(good > 5000 && bad > 1000, "{good} {bad}");
}

#[test]
fn the_nearest_place_is_the_nearest_of_all() {
    let mut random = Random(4);
    let mut count = 0;
    while count < 300 {
        let Ok(path) = random.path(20.0) else {
            continue;
        };
        count += 1;
        for _ in 0..5 {
            let place = Vec3::from_array([(); 3].map(|()| random.next() * 60.0 - 30.0));
            let distance = |along: f64| path.at(along).place.distance(place);
            let found = distance(path.nearest(place));
            let steps = 2000;
            let all =
                (0..=steps).map(|i| distance(path.length() * f64::from(i) / f64::from(steps)));
            let best = all.fold(f32::INFINITY, f32::min);
            assert!(found <= best + 1e-4, "{found} {best} {place} {path:?}");
        }
        // What is on the path is there.
        let along = f64::from(random.next()) * path.length();
        let place = path.at(along).place;
        assert!(path.at(path.nearest(place)).place.abs_diff_eq(place, 1e-4));
    }
}

#[test]
fn a_very_long_path_is_as_exact_as_a_short_one() {
    // Back and forth over the largest map, 1 m further each time.
    let point = |i: usize| Point {
        place: Vec3::new(
            [-1000.0, 1000.0][(i / 2 + i) % 2],
            (i / 2) as f32 - 500.0,
            0.0,
        ),
        radius: Some(0.25),
    };
    let all: Vec<Point> = (0..2000).map(point).collect();
    let path = Path::new(&all, false).unwrap();
    assert!(path.length() > 1.9e6);
    let start = path.length() - 1500.0;
    let (a, b) = (path.at(start), path.at(start + 0.01));
    assert!((a.place.distance(b.place) - 0.01).abs() < 1e-3);
    let point = |i: usize| Point {
        place: Vec3::new(i as f32, (i % 2) as f32, 0.0),
        radius: None,
    };
    let many: Vec<Point> = (0..100_000).map(point).collect();
    assert!(Path::new(&many, false).unwrap().parts().len() > 90_000);
}

/// A straight of 40 m, and another path that leaves it at X = 20 with a bend.
fn fork() -> [Path; 2] {
    let main = path(&[([0.0; 3], None), ([40.0, 0.0, 0.0], None)], false).unwrap();
    let branch = [
        ([-10.0, 0.0, 0.0], None),
        ([25.0, 0.0, 0.0], Some(5.0)),
        ([25.0, 30.0, 0.0], None),
    ];
    [main, path(&branch, false).unwrap()]
}

#[test]
fn two_paths_share_what_is_the_same_on_both() {
    let [main, branch] = fork();
    let near = |found: Option<f64>, there: f64| (found.unwrap() - there).abs() < 1e-3;
    assert!(near(main.shared(&branch, 12.0, (2.0, 20.0)), 22.0));
    assert!(near(branch.shared(&main, 22.0, (12.0, 30.0)), 12.0));
    // Alone at a single place, and where both are just about to part.
    assert!(near(main.shared(&branch, 12.0, (12.0, 12.0)), 22.0));
    assert!(near(main.shared(&branch, 20.0, (2.0, 20.03)), 30.0));
    // Its front or its back is where only one of them is.
    assert_eq!(main.shared(&branch, 12.0, (2.0, 21.0)), None);
    assert_eq!(main.shared(&branch, 21.0, (18.0, 24.0)), None);
    assert_eq!(branch.shared(&main, 12.0, (9.0, 15.0)), None);
    // No path goes on behind its ends.
    assert!(near(main.shared(&branch, 1.0, (-3.0, 5.0)), 11.0));
}

#[test]
fn paths_that_cross_or_lead_back_share_nothing() {
    let [main, _] = fork();
    let straight = |from, to| path(&[(from, None), (to, None)], false).unwrap();
    for other in [
        straight([10.0, -9.0, 0.0], [10.0, 9.0, 0.0]),
        straight([40.0, 0.0, 0.0], [0.0; 3]),
        straight([0.0, 0.1, 0.0], [40.0, 0.1, 0.0]),
        straight([0.0, 0.0, 3.0], [40.0, 0.0, 3.0]),
    ] {
        assert_eq!(main.shared(&other, 10.0, (10.0, 10.0)), None);
    }
}

#[test]
fn closed_paths_share_over_their_beginning_too() {
    let corners = [[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]];
    // The same circle of four bends, begun at each corner, and a larger one.
    let round = |first: usize, size: f32| {
        let corner = |i: usize| {
            let [x, y] = corners[(first + i) % 4];
            ([x, y * size, 0.0], Some(5.0))
        };
        path(&[corner(0), corner(1), corner(2), corner(3)], true).unwrap()
    };
    let (one, other, long) = (round(0, 1.0), round(2, 1.0), round(0, 1.5));
    let length = one.length();
    for i in -40..40 {
        let at = f64::from(i) * 3.3;
        let there = one.shared(&other, at, (at - 9.0, at + 9.0)).unwrap();
        let (here, there) = (one.at(at), other.at(there));
        assert!(here.place.distance(there.place) < 1e-3, "{at}");
    }
    let from = -0.4 * length;
    assert!(one.shared(&long, 0.0, (-4.0, 9.0)).is_some());
    assert_eq!(one.shared(&long, 0.0, (from, 9.0)), None);
    // More than a whole round.
    assert_eq!(one.shared(&other, 0.0, (from, 0.7 * length)), None);
}

#[test]
fn a_path_that_passes_twice_is_shared_where_it_goes_on_in_the_same_way() {
    // Both pass X = 0 to 10. Only the second time, the long one goes on to the right.
    let long = [
        ([0.0, 0.0, 0.0], Some(4.0)),
        ([20.0, 0.0, 0.0], Some(4.0)),
        ([20.0, 20.0, 0.0], Some(4.0)),
        ([-20.0, 20.0, 0.0], Some(4.0)),
        ([-20.0, 0.0, 0.0], Some(4.0)),
        ([20.0, 0.0, 0.0], Some(4.0)),
        ([20.0, -20.0, 0.0], None),
    ];
    let right = [
        ([-5.0, 0.0, 0.0], None),
        ([20.0, 0.0, 0.0], Some(4.0)),
        ([20.0, -20.0, 0.0], None),
    ];
    let (long, right) = (path(&long, false).unwrap(), path(&right, false).unwrap());
    let there = right.shared(&long, 15.0, (10.0, 24.0)).unwrap();
    assert!(there > 90.0, "{there}");
    assert!(long.at(there).place.distance(Vec3::X * 10.0) < 1e-3);
}

/// Like any numbers from scripts and saved games.
#[test]
fn whatever_is_compared_ends_soon() {
    let mut random = Random(5);
    let paths: Vec<Path> = (0..200)
        .filter_map(|i| random.path([0.05, 20.0, 1e6][i % 3]).ok())
        .collect();
    assert!(paths.len() > 50);
    for pair in paths.windows(2) {
        for at in [0.0, 1e9, -1e9, 1e300, f64::NAN, f64::INFINITY] {
            for reach in [0.0, 5.0, 1e9, f64::NAN] {
                for other in pair {
                    let _ = pair[0].shared(other, at, (at - reach, at + reach));
                }
            }
        }
    }
}
