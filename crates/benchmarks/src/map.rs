// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A map made only for measuring. The maps of the game change, and that would
//! look like a change in speed.

use std::fmt::Write;

/// A walled hall full of crates, ramps and pillars.
pub fn text() -> String {
    hall(8)
}

/// A corner of the same hall. Calculating the light of all of it takes minutes
/// under Valgrind.
pub fn small() -> String {
    hall(2)
}

/// `grid` is the number of columns and rows of things to walk around, 4 metres
/// apart.
fn hall(grid: i32) -> String {
    let half = grid * 2 + 2;
    let wall = half + 1;
    let mut map = String::from("isotope-map 1\nambient 40 40 50\n");
    for (min, max, texture) in [
        ([-wall, -wall, -1], [wall, wall, 0], "tiles"),
        ([-wall, -wall, 6], [wall, wall, 7], "concrete"),
        ([-wall, -wall, 0], [-half, wall, 6], "bricks"),
        ([half, -wall, 0], [wall, wall, 6], "bricks"),
        ([-half, -wall, 0], [half, -half, 6], "bricks"),
        ([-half, half, 0], [half, wall, 6], "bricks"),
    ] {
        let ([a, b, c], [d, e, f]) = (min, max);
        writeln!(map, "box min {a} {b} {c} max {d} {e} {f} texture {texture}").unwrap();
    }
    for i in 0..grid * grid {
        let (x, y) = (i % grid * 4 - half + 4, i / grid * 4 - half + 4);
        let (left, right, front, back) = (x - 1, x + 1, y - 1, y + 1);
        match i % 3 {
            0 => writeln!(
                map,
                "box min {left} {front} 0 max {right} {back} 1.2 texture crate fit turn {}",
                i % 45 * 2
            ),
            1 => writeln!(
                map,
                "wedge min {left} {front} 0 max {right} {back} 1 texture metal rises +x"
            ),
            _ => writeln!(map, "box min {x} {y} 0 max {right} {back} 6 texture planks"),
        }
        .unwrap();
        if i % 5 == 0 {
            writeln!(map, "light at {x} {y} 5 radius 9").unwrap();
        }
        writeln!(map, "spawn at {} {} 0 facing {}", x + 2, y + 2, i % 8 * 45).unwrap();
    }
    map
}

/// Fifty rooms in ten columns, with doorways between neighbors that are not in
/// line. Each has a light, a crate and a spawn.
pub fn rooms() -> String {
    const COLUMNS: i32 = 10;
    const ROWS: i32 = 5;
    let mut map = String::from("isotope-map 1\nambient 40 40 50\n");
    let (width, depth) = (COLUMNS * 8, ROWS * 8);
    let mut add = |min: [f32; 3], max: [f32; 3], texture| {
        let ([a, b, c], [d, e, f]) = (min, max);
        writeln!(map, "box min {a} {b} {c} max {d} {e} {f} texture {texture}").unwrap();
    };
    let (right, back) = (width as f32 + 0.5, depth as f32 + 0.5);
    add([0., 0., -0.5], [right, back, 0.], "tiles");
    add([0., 0., 4.], [right, back, 4.5], "concrete");
    // A wall for every side of a room, along y or along x.
    let mut wall = |along_y: bool, across: i32, along: i32, last: i32| {
        let (at, start) = (across as f32 * 8.0, along as f32 * 8.0);
        let mut piece = |from: f32, to: f32, low: f32| {
            let (from, to) = (start + from, start + to);
            match along_y {
                true => add([at, from, low], [at + 0.5, to, 4.0], "bricks"),
                false => add([from, at, low], [to, at + 0.5, 4.0], "bricks"),
            }
        };
        if across == 0 || across == last {
            return piece(0.0, 8.5, 0.0);
        }
        let door = 1.0 + ((across * 3 + along * 5) % 7) as f32 * 0.8;
        piece(0.0, door, 0.0);
        piece(door, door + 1.2, 2.2);
        piece(door + 1.2, 8.5, 0.0);
    };
    for x in 0..=COLUMNS {
        (0..ROWS).for_each(|y| wall(true, x, y, COLUMNS));
    }
    for y in 0..=ROWS {
        (0..COLUMNS).for_each(|x| wall(false, y, x, ROWS));
    }
    for room in 0..COLUMNS * ROWS {
        let (x, y) = (room % COLUMNS * 8, room / COLUMNS * 8);
        let (left, front) = (x + 4, y + 5);
        let turn = room * 7 % 90;
        writeln!(
            map,
            "box min {left} {front} 0 max {}.2 {}.2 1.2 texture crate fit turn {turn}",
            left + 1,
            front + 1,
        )
        .unwrap();
        writeln!(map, "light at {left} {} 3.5 radius 7", y + 4).unwrap();
        writeln!(
            map,
            "spawn at {} {} 0 facing {}",
            x + 2,
            y + 2,
            room * 40 % 360
        )
        .unwrap();
    }
    map
}

/// One open field with `side` times `side` things on it, 4 metres apart.
pub fn field(side: i32) -> String {
    let half = side * 2;
    let mut map = String::from("isotope-map 1\nambient 90 90 100\n");
    writeln!(
        map,
        "box min -{half} -{half} -1 max {half} {half} 0 texture tiles"
    )
    .unwrap();
    for i in 0..side * side {
        let (x, y) = (i % side * 4 - half + 1, i / side * 4 - half + 1);
        let (right, back) = (x + 2, y + 2);
        match i % 3 {
            0 => writeln!(
                map,
                "box min {x} {y} 0 max {right} {back} 1.2 texture crate turn 30"
            ),
            1 => writeln!(
                map,
                "wedge min {x} {y} 0 max {right} {back} 1 texture metal rises +x"
            ),
            _ => writeln!(
                map,
                "box min {x} {y} 0 max {right} {back} 0.4 texture planks"
            ),
        }
        .unwrap();
        if i % (side * side / 32) == 0 {
            writeln!(map, "spawn at {} {} 0", right + 1, back + 1).unwrap();
        }
    }
    map
}

/// 200 stacks of three crates, and four trains that each have a crate on top and one
/// in front.
pub fn crates() -> String {
    let mut map = String::from(
        "isotope-map 1
        spawn at -5 0 0
        box min -10 -40 -1 max 60 60 0 texture tiles\n",
    );
    let mut add = |name: &str, [x, y, z]: [i32; 3]| {
        let max = [x + 1, y + 1, z + 1].map(|to| to.to_string()).join(" ");
        writeln!(map, "entity pushable name {name}").unwrap();
        writeln!(
            map,
            "box min {x} {y} {z} max {max} texture crate entity {name}"
        )
        .unwrap();
    };
    for i in 0..600 {
        let (stack, level) = (i / 3, i % 3);
        let name = if i == 0 { "still" } else { &format!("c{i}") };
        add(name, [stack % 20 * 2, stack / 20 * 2, level]);
    }
    for i in 0..4 {
        let y = -4 * i - 4;
        let names = ["rider", "pushed"].map(|name| match i {
            0 => name.into(),
            _ => format!("{name}{i}"),
        });
        add(&names[0], [0, y, 1]);
        add(&names[1], [3, y, 0]);
    }
    for i in 0..4 {
        let y = -4 * i - 4;
        writeln!(
            map,
            "entity train name t{i} first a{i} speed 2 runs true
            entity stop name a{i} next b{i}
            entity stop name b{i} move \"40 0 0\" next a{i}
            box min 0 {y} 0 max 2 {} 1 texture metal entity t{i}",
            y + 1
        )
        .unwrap();
    }
    map
}

/// Four trains of ten wagons with walls, which go around with four players on each, who
/// stand in different wagons at first.
pub fn trains() -> String {
    let mut map = String::from("isotope-map 1\n");
    for train in 0..4 {
        let y = train * 60;
        let (up, top) = (y + 20, y + 40);
        writeln!(
            map,
            "path p{train} at 0 {y} 0 radius 8 at 80 {y} 0 radius 8 at 80 {up} 2 radius 8 \
             at 40 {up} 2 radius 8 at 40 {top} 0 radius 8 at 0 {top} 0 radius 8 closed"
        )
        .unwrap();
        for wagon in 0..10 {
            let name = format!("t{train}w{wagon}");
            let from = 66.0 - 5.5 * f64::from(wagon);
            let to = from + 5.0;
            let entity = match wagon {
                0 => format!("train path p{train} speed 8 axles 3 runs true"),
                _ => format!("follower leader t{train}w0"),
            };
            writeln!(map, "entity {entity} name {name}").unwrap();
            for [low, bottom, high, top] in [
                [-1.5, 0.3, 1.5, 0.5],
                [-1.5, 0.5, -1.4, 1.5],
                [1.4, 0.5, 1.5, 1.5],
                [-1.5, 2.9, 1.5, 3.0],
            ] {
                let (low, high) = (low + f64::from(y), high + f64::from(y));
                writeln!(
                    map,
                    "box min {from} {low} {bottom} max {to} {high} {top} texture metal entity {name}"
                )
                .unwrap();
            }
            if wagon % 3 == 0 {
                writeln!(map, "spawn at {} {y} 0.5", from + 2.5).unwrap();
            }
        }
    }
    map
}
