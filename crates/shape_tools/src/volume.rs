// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes water, a ladder or a force of a box.

use crate::line::{ShapeLine, number};
use crate::split::{NO_BOX, plain_box};
use glam::DVec3;

const OWNED: &str = "Water, ladders and forces can't belong to an entity. Choose Make entity, \
                     Back to the world first.";

/// Whether a line fills a place with something else than a shape.
pub fn is_volume(shape: &ShapeLine) -> bool {
    ["water", "ladder", "force"].contains(&shape.kind)
}

/// Water in the same place, with the same texture in the same size.
pub fn water(shape: &ShapeLine) -> Result<String, &'static str> {
    let texture = shape.texture().unwrap_or_default();
    let tile = shape.value("tile");
    let tile = tile.map_or(String::new(), |size| format!("  tile {size}"));
    in_place(shape, "water", &format!("texture {texture}{tile}"))
}

/// A ladder in the same place, which people climb along its thinnest side.
pub fn ladder(shape: &ShapeLine) -> Result<String, &'static str> {
    let (min, max) = plain_box(shape).ok_or(NO_BOX)?;
    let size = max - min;
    let facing = if size.x <= size.y { 0 } else { 90 };
    in_place(shape, "ladder", &format!("facing {facing}"))
}

/// A conveyor in the same place, because people see at once that it works.
pub fn force(shape: &ShapeLine) -> Result<String, &'static str> {
    in_place(shape, "force", "carry 1.5 0 0")
}

fn in_place(shape: &ShapeLine, kind: &str, rest: &str) -> Result<String, &'static str> {
    plain_box(shape).ok_or(NO_BOX)?;
    if shape.has_owner() {
        return Err(OWNED);
    }
    let (min, max) = shape.corners().ok_or(NO_BOX)?;
    let point = |p: DVec3| p.to_array().map(number).join(" ");
    let (min, max) = (point(min), point(max));
    let whole = shape.text;
    let before = &whole[..whole.len() - whole.trim_start().len()];
    let comment = &whole[shape.without_comment().len()..];
    Ok(format!(
        "{before}{kind} min {min}  max {max}  {rest}{comment}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_becomes_water_a_ladder_or_a_force_in_its_place() {
        let text = " box min 0 0 0.10 on +x b fit max 2 1 3 tile 1.5 texture a shift 1 1  # pool";
        let shape = ShapeLine::new(text).unwrap();
        let expected = " water min 0 0 0.1  max 2 1 3  texture a  tile 1.5  # pool";
        assert_eq!(water(&shape).unwrap(), expected);
        let expected = " ladder min 0 0 0.1  max 2 1 3  facing 90  # pool";
        assert_eq!(ladder(&shape).unwrap(), expected);
        let expected = " force min 0 0 0.1  max 2 1 3  carry 1.5 0 0  # pool";
        assert_eq!(force(&shape).unwrap(), expected);
        let thin = ShapeLine::new("box min 0 0 0 max 0.2 1 3 texture a").unwrap();
        assert!(ladder(&thin).unwrap().ends_with("facing 0"));
        for line in [
            water(&shape),
            ladder(&shape),
            force(&shape),
            water(&thin),
            ladder(&thin),
        ] {
            let text = format!("isotope-map 1\nspawn at 0 0 0\n{}", line.unwrap());
            let map = map_text::parse(text.as_bytes()).unwrap();
            assert_eq!(map.volumes[0].line, Some(3));
        }
    }

    #[test]
    fn only_a_plain_box_of_the_world_becomes_one() {
        for (text, why) in [
            ("box min 0 0 0 max 1 1 1 texture a turn 5", NO_BOX),
            ("wedge min 0 0 0 max 1 1 1 rises +x texture a", NO_BOX),
            ("water min 0 0 0 max 1 1 1 texture a", NO_BOX),
            ("force min 0 0 0 max 1 1 1", NO_BOX),
            ("box min 0 0 0 max 1 1 1 texture a entity b", OWNED),
        ] {
            let shape = ShapeLine::new(text).unwrap();
            assert_eq!(water(&shape), Err(why), "{text}");
            assert_eq!(ladder(&shape), Err(why), "{text}");
            assert_eq!(force(&shape), Err(why), "{text}");
        }
    }
}
