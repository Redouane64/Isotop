// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The handles of a path: one at each point, which moves it, and one at the middle of each
//! bend, which changes its radius.

use super::{RADIUS, Steps, along, flat, moved, slide, stepped};
use crate::COLOR;
use crate::line::{ShapeLine, number, tidy};
use crate::path::{Bend, bent, with_point};
use editor_api::egui::Color32;
use editor_api::{Handle, Home, Line, Mouse, path_lines};
use glam::Vec3;
use paths::{Error, Path, Point};
use std::rc::Rc;

/// Of the handles at bends.
const AT_BEND: Color32 = Color32::from_rgb(90, 200, 255);

#[derive(Clone, Debug, PartialEq)]
pub struct OnPath {
    path: Rc<Path>,
    /// Its number, from 0.
    pub point: usize,
    /// None for the point itself.
    round: Option<Round>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Round {
    /// The middle of the bend, where the handle is.
    at: Vec3,
    radius: f64,
    /// How much closer to the point the handle is for each metre of the radius.
    depth: f64,
}

/// Those of a whole path.
pub fn handles(path: &Path) -> Vec<OnPath> {
    let path = Rc::new(path.clone());
    let new = |(point, round)| OnPath {
        path: path.clone(),
        point,
        round,
    };
    let bends = path.parts().iter().filter_map(|part| {
        let bend = part.bend?;
        let round = Round {
            at: path.at(part.start + part.length / 2.0).place,
            radius: bend.radius,
            depth: 1.0 / (bend.angle / 2.0).cos() - 1.0,
        };
        Some((bend.point, Some(round)))
    });
    let points = (0..path.points().len()).map(|point| (point, None));
    points.chain(bends).map(new).collect()
}

impl OnPath {
    fn corner(&self) -> Point {
        self.path.points()[self.point]
    }

    pub fn handle(&self) -> Handle {
        let corner = self.corner().place;
        match self.round {
            None => Handle::new(corner, COLOR),
            Some(round) => Handle {
                at: round.at,
                color: AT_BEND,
                home: Some(Home::Place(corner)),
            },
        }
    }

    pub fn is_bend(&self) -> bool {
        self.round.is_some()
    }

    pub fn name(&self) -> &'static str {
        match self.round {
            None => "point",
            Some(_) => "radius",
        }
    }

    pub fn amount(&self) -> String {
        match self.round {
            None => {
                let at = tidy(self.corner().place).to_array().map(number);
                format!("{} m", at.join(" "))
            }
            Some(round) => format!("{} m", number((round.radius * 1e3).round() / 1e3)),
        }
    }

    pub fn written(&self, shape: &ShapeLine) -> String {
        let point = self.point;
        let bend = match self.round {
            None => Bend::Move {
                point,
                to: tidy(self.corner().place),
            },
            Some(round) => Bend::Radius {
                point,
                radius: Some(round.radius),
            },
        };
        bent(shape.text, bend).unwrap_or_else(|_| shape.text.into())
    }

    /// None where the pointer means nothing, and an error if that would make no path.
    pub fn dragged(&self, from: &Mouse, to: &Mouse, steps: Steps) -> Option<Result<Self, Error>> {
        let grid = steps.map(|(grid, _)| f64::from(grid));
        let mut corner = self.corner();
        match self.round {
            None => {
                let by = slide(corner.place, flat(from.at), from, to)?;
                corner.place = moved(tidy(corner.place), by, grid).as_vec3();
            }
            Some(round) => {
                let inward = (round.at - corner.place).try_normalize()?;
                let by = f64::from(along(round.at, inward, from, to)?);
                let radius = stepped(round.radius, by / round.depth, grid, 1e-3);
                corner.radius = Some(radius.clamp(RADIUS[0], RADIUS[1]) as f32);
            }
        }
        let path = match with_point(&self.path, self.point, corner) {
            Ok(path) => path,
            Err(error) => return Some(Err(error)),
        };
        let mut same = handles(&path).into_iter();
        same.find(|new| new.point == self.point && new.is_bend() == self.is_bend())
            .map(Ok)
    }

    pub fn draw(&self, lines: &mut Vec<Line>) {
        let color = COLOR;
        let all = path_lines(&self.path).into_iter();
        lines.extend(all.map(|ends| Line { ends, color }));
    }
}

#[cfg(test)]
mod tests {
    use crate::select::SelectTool;
    use editor_api::{Action, At, Handle, Key, Open, Request, Tool};
    use glam::Vec3;
    use map_text::parse;

    const MAP: &str = "isotope-map 1\nspawn at 90 90 0\n\
        sweep rails min -1 0 max 1 0.1 texture a\n\
        path rails at 0 0 0 at 20 0 0 radius 8 at 20 20 0 # up\n";

    fn with<T>(text: &str, act: impl FnOnce(&Open) -> T) -> T {
        let map = parse(text.as_bytes()).unwrap();
        act(&Open {
            folder: "game",
            map_name: "maps/start.map",
            map: Some(&map),
            text,
            revision: text,
            entity_types: &Default::default(),
            groups: &[],
            library: &(),
            files: &(),
            shown_file: None,
            unsaved: &[],
            visible_marks: &(),
        })
    }

    fn above(x: f32, y: f32) -> At {
        let point = Vec3::new(x, y, 0.0);
        At::Flat { point, along: 2 }
    }

    fn mouse(tool: &mut SelectTool, open: &Open, action: Action, at: At) -> Vec<Request> {
        let mut requests = Vec::new();
        let mouse = editor_api::Mouse {
            action,
            at,
            reach: 0.05,
            has_shift: false,
        };
        tool.mouse(&mouse, open, &mut requests);
        requests
    }

    fn drag(tool: &mut SelectTool, open: &Open, places: &[At]) -> Vec<Request> {
        let mut requests = mouse(tool, open, Action::Press, places[0]);
        for at in &places[1..] {
            requests.extend(mouse(tool, open, Action::Drag, *at));
        }
        requests.extend(mouse(tool, open, Action::Release, places[places.len() - 1]));
        requests
    }

    /// The text of the path after the only request.
    fn written(requests: &[Request]) -> &str {
        let [request] = requests else {
            panic!("{} requests", requests.len());
        };
        let edit = &request.input["edits"][0];
        assert_eq!((&edit["line"], &edit["remove"]), (&4.into(), &1.into()));
        edit["insert"][0].as_str().unwrap()
    }

    fn selected(open: &Open) -> SelectTool {
        let mut tool = SelectTool::new(Default::default());
        // On the line, and not on what follows it.
        let on_line = above(5.0, 0.01);
        assert!(drag(&mut tool, open, &[on_line]).is_empty());
        assert_eq!(tool.selected(open), Some(4));
        tool
    }

    #[test]
    fn points_and_bends_have_handles_to_drag() {
        with(MAP, |open| {
            let mut tool = selected(open);
            let mut handles: Vec<Handle> = Vec::new();
            tool.handles(open, &mut handles);
            assert_eq!(handles.len(), 4);
            let new = drag(&mut tool, open, &[above(20.0, 20.0), above(23.1, 24.9)]);
            assert_eq!(
                written(&new),
                "path rails at 0 0 0 at 20 0 0 radius 8 at 23 25 0 # up"
            );
            assert_eq!(tool.chosen_point(open), Some(2));
            // The middle of the bend is 0.414 of its radius from the corner.
            let middle = |radius: f32| {
                let off = radius * (1.0 - 0.5f32.sqrt());
                above(20.0 - off, off)
            };
            let new = drag(&mut tool, open, &[middle(8.0), middle(5.1)]);
            assert_eq!(
                written(&new),
                "path rails at 0 0 0 at 20 0 0 radius 5 at 20 20 0 # up"
            );
        });
    }

    #[test]
    fn a_radius_that_does_not_fit_keeps_the_last_one_that_did() {
        with(MAP, |open| {
            let mut tool = selected(open);
            let middle = |radius: f32| {
                let off = radius * (1.0 - 0.5f32.sqrt());
                above(20.0 - off, off)
            };
            mouse(&mut tool, open, Action::Press, middle(8.0));
            mouse(&mut tool, open, Action::Drag, middle(19.0));
            mouse(&mut tool, open, Action::Drag, middle(30.0));
            let step = tool.next_step(open);
            assert!(
                step.contains("the radius at point 2 is too large"),
                "{step}"
            );
            let new = mouse(&mut tool, open, Action::Release, middle(30.0));
            assert!(written(&new).contains("radius 19 "));
        });
    }

    #[test]
    fn a_click_on_the_line_adds_a_point_and_delete_removes_it() {
        with(MAP, |open| {
            let mut tool = selected(open);
            let new = drag(&mut tool, open, &[above(5.0, 0.0)]);
            let new = written(&new);
            assert_eq!(
                new,
                "path rails at 0 0 0  at 5 0 0 at 20 0 0 radius 8 at 20 20 0 # up"
            );
            let changed = MAP.replace(MAP.lines().nth(3).unwrap(), new);
            with(&changed, |open| {
                tool.selected(open);
                assert_eq!(tool.chosen_point(open), Some(1));
                let mut requests = Vec::new();
                tool.delete(open, &mut requests);
                assert_eq!(
                    written(&requests),
                    "path rails at 0 0 0 at 20 0 0 radius 8 at 20 20 0 # up"
                );
            });
        });
    }

    #[test]
    fn a_whole_path_moves_and_goes_with_what_follows_it() {
        with(MAP, |open| {
            let mut tool = selected(open);
            let moved = drag(&mut tool, open, &[above(5.0, 0.0), above(5.0, 2.1)]);
            assert_eq!(
                written(&moved),
                "path rails at 0 2 0 at 20 2 0 radius 8 at 20 22 0 # up"
            );
            // A chosen point first, then all.
            drag(&mut tool, open, &[above(0.0, 0.0)]);
            assert_eq!(tool.chosen_point(open), Some(0));
            assert!(tool.key(Key::Escape, open, &mut Vec::new()));
            assert_eq!(tool.chosen_point(open), None);
            let mut requests = Vec::new();
            tool.delete(open, &mut requests);
            let edits = requests[0].input["edits"].as_array().unwrap();
            let lines: Vec<_> = edits.iter().map(|edit| &edit["line"]).collect();
            assert_eq!(lines, [3, 4]);
        });
    }

    #[test]
    fn the_arrows_move_the_chosen_point_up() {
        with(MAP, |open| {
            let mut tool = selected(open);
            drag(&mut tool, open, &[above(20.0, 20.0)]);
            let (gizmo, _) = tool.gizmo(open).unwrap();
            assert_eq!(gizmo.at, Vec3::new(20.0, 20.0, 0.0));
            // From the front, half along the arrow to the top.
            let front = |z| At::Flat {
                point: Vec3::new(20.0, 0.0, z),
                along: 1,
            };
            let new = drag(&mut tool, open, &[front(0.5), front(2.5)]);
            assert_eq!(
                written(&new),
                "path rails at 0 0 0 at 20 0 0 radius 8 at 20 20 2 # up"
            );
        });
    }
}
