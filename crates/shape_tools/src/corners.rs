// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Moves single corners and edges of a shape.

use crate::aim::{Surface, aimed_at, closest, hits, way};
use crate::line::{ShapeLine, tidy};
use crate::reshape::{moved, only};
use crate::select::outline;
use crate::solid::{NEAR, Solid};
use crate::{COLOR, GROUP, Shared, numbers};
use editor_api::egui::{Color32, Ui};
use editor_api::{Action, At, Handle, Icon, Line, Mouse, Open, Request, Tool};
use glam::{DVec3, Vec3};
use std::cell::RefCell;
use std::rc::Rc;

pub struct CornersTool {
    shared: Rc<RefCell<Shared>>,
    chosen: Chosen,
    press: Option<Press>,
    /// Why the last click or drag did nothing.
    refusal: Option<&'static str>,
}

/// Corners that move together, by their places in a shape with this text.
#[derive(Default)]
struct Chosen {
    text: String,
    places: Vec<DVec3>,
}

impl Chosen {
    /// Their numbers. None are chosen once the shape has changed.
    fn corners(&self, text: &str, solid: &Solid) -> Vec<usize> {
        let all = solid.corners.iter().enumerate();
        let is_near = |p: &DVec3| self.places.iter().any(|place| place.distance(*p) < NEAR);
        let chosen = all.filter(|(_, p)| self.text == text && is_near(p));
        chosen.map(|(i, _)| i).collect()
    }
}

/// While the button is held.
struct Press {
    start: Mouse,
    /// Until then, this can still be a click.
    is_drag: bool,
    /// None if it began beside the corners and edges of the shape.
    hold: Option<Hold>,
}

/// Corners in the hand, by their numbers in the shape.
struct Hold {
    surface: Surface,
    from: Vec3,
    to: Vec3,
    /// Under the pointer.
    corners: Vec<usize>,
    /// Everything that moves.
    all: Vec<usize>,
    is_chosen: bool,
    /// Where the corner was that goes to the grid.
    first: DVec3,
}

impl Hold {
    /// None if no corner and no edge is under the pointer.
    fn new(mouse: &Mouse, solid: &Solid) -> Option<Self> {
        let nearest = |places: &mut dyn Iterator<Item = (Vec<usize>, Vec3)>| {
            let aimed = places.filter_map(|(ends, at)| {
                let (off, target) = aimed_at(mouse, 0, at)?;
                Some((ends, off, target))
            });
            aimed.min_by(|(_, a, near), (_, b, far)| {
                (a.total_cmp(b)).then(near.distance.total_cmp(&far.distance))
            })
        };
        let place = |i: usize| solid.corners[i].as_vec3();
        let mut corners = (0..solid.corners.len()).map(|i| (vec![i], place(i)));
        let mut edges = solid
            .edges()
            .map(|ends| (ends.to_vec(), closest(ends.map(place), mouse.at)));
        let (ends, _, target) = nearest(&mut corners).or_else(|| nearest(&mut edges))?;
        let (surface, corners) = match mouse.at {
            At::Flat { along, .. } => {
                let (axis, height) = (along, 0.0);
                let corners = solid.behind_each_other(&ends, along);
                (Surface { axis, height }, corners)
            }
            At::Ray { .. } => (target.surface, ends.clone()),
        };
        let from = surface.point(mouse.at)?;
        let off = |i: &usize| {
            let mut way = place(*i) - from;
            way[surface.axis] = 0.0;
            way.length()
        };
        let first = ends.into_iter().min_by(|a, b| off(a).total_cmp(&off(b)))?;
        Some(Self {
            surface,
            from,
            to: from,
            all: corners.clone(),
            corners,
            is_chosen: false,
            first: solid.corners[first],
        })
    }

    /// How far the corners go. An axis along which the mouse hardly moved stays as it is,
    /// also off the grid.
    fn by(&self, shared: &Shared) -> DVec3 {
        let way = self.to - self.from;
        let target = tidy(shared.snap(self.first.as_vec3() + way));
        let mut goes = way.abs().cmpge(Vec3::splat(shared.grid / 2.0));
        goes.set(self.surface.axis, false);
        DVec3::select(goes, target - self.first, DVec3::ZERO)
    }
}

/// What a drag makes of a shape in this line. None while it is as before.
type Dragged = (usize, Option<New>);

struct New {
    solid: Solid,
    text: String,
    /// Where the corners in the hand are now.
    places: Vec<DVec3>,
    /// Whether some of them met others.
    has_joined: bool,
}

const NOTHING: &str = "Click a shape to select it. Then drag one of its corners or edges.";
const CHANGED: &str = "Someone else changed the shape meanwhile. Drag it again.";
/// Of corners that stay.
const STAYS: Color32 = Color32::from_gray(215);

impl CornersTool {
    pub fn new(shared: Rc<RefCell<Shared>>) -> Self {
        Self {
            shared,
            chosen: Chosen::default(),
            press: None,
            refusal: None,
        }
    }

    /// The corners in the hand, once that is no click any more.
    fn dragged(&self) -> Option<&Hold> {
        let press = self.press.as_ref().filter(|press| press.is_drag)?;
        press.hold.as_ref()
    }

    /// What letting go would do now, or why it can't.
    fn change(&self, shared: &Shared, open: &Open, hold: &Hold) -> Result<Dragged, &'static str> {
        let (map, (line, shape)) = open.map.zip(shared.held(open)).ok_or(CHANGED)?;
        let solid = only(Solid::of(map, line))?;
        let by = hold.by(shared);
        if by == DVec3::ZERO {
            return Ok((line, None));
        }
        let (new, text) = moved(&shape, &solid, &hold.all, by)?;
        let new = New {
            places: hold.all.iter().map(|i| solid.corners[*i] + by).collect(),
            has_joined: new.corners.len() < solid.corners.len(),
            solid: new,
            text,
        };
        Ok((line, Some(new)))
    }

    fn press(&mut self, mouse: &Mouse, open: &Open) {
        self.refusal = None;
        let mut shared = self.shared.borrow_mut();
        let found = shared.found(open);
        let solid = found.and_then(|(line, _)| only(Solid::of(open.map?, line)).ok());
        let mut hold = solid.as_ref().and_then(|solid| Hold::new(mouse, solid));
        if let (Some(hold), Some(solid), Some((_, text))) = (&mut hold, &solid, found) {
            let chosen = self.chosen.corners(text, solid);
            if mouse.has_shift || hold.corners.iter().all(|i| chosen.contains(i)) {
                hold.is_chosen = true;
                let new = chosen.into_iter().filter(|i| !hold.corners.contains(i));
                hold.all.extend(new);
            }
        }
        // From now on, nobody else may change it.
        shared.select(found.map(|(line, _)| line), open);
        self.press = Some(Press {
            start: *mouse,
            is_drag: false,
            hold,
        });
    }

    fn click(&mut self, mouse: &Mouse, open: &Open, hold: Option<Hold>) {
        let Some(map) = open.map else {
            return;
        };
        let mut shared = self.shared.borrow_mut();
        let Some(hold) = hold else {
            if mouse.has_shift {
                return;
            }
            self.chosen = Chosen::default();
            let hits = hits(map, mouse);
            if hits.is_empty() {
                self.refusal = Some("Nothing is there. Click a shape to select it.");
            }
            return shared.select_next(hits.iter().map(|hit| hit.line), open);
        };
        let Some((line, text)) = shared.found(open) else {
            return;
        };
        let Ok(solid) = only(Solid::of(map, line)) else {
            return;
        };
        let old = match mouse.has_shift {
            true => self.chosen.corners(text, &solid),
            false => Vec::new(),
        };
        let is_chosen = |i: &usize| old.contains(i);
        let mut new: Vec<usize> = old.clone();
        match hold.corners.iter().all(is_chosen) {
            true => new.retain(|i| !hold.corners.contains(i)),
            false => new.extend(hold.corners.iter().filter(|i| !is_chosen(i))),
        }
        self.chosen = Chosen {
            text: text.into(),
            places: new.into_iter().map(|i| solid.corners[i]).collect(),
        };
    }
}

impl Tool for CornersTool {
    fn name(&self) -> &str {
        "Corners"
    }

    fn icon(&self) -> Icon {
        Icon::VectorSquare
    }

    fn group(&self) -> &str {
        GROUP
    }

    fn hint(&self) -> &str {
        "Moves corners and edges of a shape. Click it, and drag one of its corners or edges. In a \
         2D view, all corners behind each other move together. Shift and a click chooses several."
    }

    fn next_step(&self, open: &Open) -> String {
        let shared = self.shared.borrow();
        if let Some(hold) = self.dragged() {
            return match self.change(&shared, open, hold) {
                Err(why) => why.into(),
                Ok((_, None)) => {
                    let grid = shared.grid;
                    format!("Drag further. Corners go to the grid of {grid} m.")
                }
                Ok((_, Some(new))) if new.has_joined => {
                    "Let go to join the corners that meet here.".into()
                }
                Ok(_) => {
                    let by = numbers(hold.by(&shared).as_vec3()).join(" ");
                    match hold.all.len() {
                        1 => format!("Let go to move the corner by {by} m."),
                        count => format!("Let go to move {count} corners by {by} m."),
                    }
                }
            };
        }
        if let Some(why) = self.refusal {
            return why.into();
        }
        let step = match open.map.zip(shared.found(open)) {
            None => NOTHING,
            Some((map, (line, _))) => match only(Solid::of(map, line)) {
                Err(why) => why,
                Ok(_) => {
                    "Drag a corner or an edge. A 2D view moves all corners at that place. Shift \
                     and a click chooses several."
                }
            },
        };
        step.into()
    }

    fn mouse(&mut self, mouse: &Mouse, open: &Open, requests: &mut Vec<Request>) {
        match mouse.action {
            Action::Move => {}
            Action::Press => self.press(mouse, open),
            Action::Drag => {
                if let Some(press) = &mut self.press {
                    press.is_drag |= way(press.start.at, mouse.at) > press.start.reach;
                    if let Some(hold) = &mut press.hold
                        && let Some(point) = hold.surface.point(mouse.at)
                    {
                        hold.to = point;
                    }
                }
            }
            Action::Release => {
                let Some(press) = self.press.take() else {
                    return;
                };
                if !press.is_drag {
                    return self.click(&press.start, open, press.hold);
                }
                let Some(hold) = press.hold else {
                    self.refusal = Some("Start on a corner or an edge of the shape to move it.");
                    return;
                };
                let mut shared = self.shared.borrow_mut();
                match self.change(&shared, open, &hold) {
                    Err(why) => self.refusal = Some(why),
                    Ok((_, None)) => {}
                    Ok((line, Some(New { text, places, .. }))) => {
                        // Those that were chosen before stay so.
                        let places = places.into_iter().filter(|_| hold.is_chosen);
                        self.chosen = Chosen {
                            places: places.collect(),
                            text: text.clone(),
                        };
                        if let Some(bounds) = ShapeLine::new(&text).and_then(|new| new.bounds()) {
                            shared.last = bounds;
                        }
                        requests.push(shared.replace(open, line, &[text]));
                    }
                }
            }
        }
    }

    fn draw(&self, open: &Open, lines: &mut Vec<Line>) {
        let shared = self.shared.borrow();
        let (Some(map), Some(found)) = (open.map, shared.found(open)) else {
            return;
        };
        let mut add = |ends| lines.push(Line { ends, color: COLOR });
        let change = self.dragged().map(|hold| self.change(&shared, open, hold));
        match change {
            Some(Ok((_, Some(new)))) => new.solid.outline().for_each(add),
            _ => outline(map, found).for_each(&mut add),
        }
    }

    fn handles(&self, open: &Open, handles: &mut Vec<Handle>) {
        let shared = self.shared.borrow();
        let (Some(map), Some((line, text))) = (open.map, shared.found(open)) else {
            return;
        };
        let Ok(solid) = only(Solid::of(map, line)) else {
            return;
        };
        let hold = self.dragged().filter(|_| shared.held(open).is_some());
        let (moving, by) = match hold {
            Some(hold) => (hold.all.clone(), hold.by(&shared)),
            None => (self.chosen.corners(text, &solid), DVec3::ZERO),
        };
        let corners = solid.corners.iter().enumerate();
        handles.extend(corners.map(|(i, p)| match moving.contains(&i) {
            true => Handle {
                at: (p + by).as_vec3(),
                color: COLOR,
            },
            false => Handle {
                at: p.as_vec3(),
                color: STAYS,
            },
        }));
        // The orange ones are in front of others at the same place.
        handles.sort_by_key(|handle| handle.color == COLOR);
    }

    fn options(&mut self, ui: &mut Ui, _: &Open, _: &mut Vec<Request>) {
        self.shared.borrow_mut().choose_grid(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use map_api::Map;
    use world::EntityTypes;

    const BOX: &str = "box min 0 0 0  max 2 2 1  texture a";

    fn flat(x: f32, y: f32) -> At {
        let point = Vec3::new(x, y, 0.0);
        At::Flat { point, along: 2 }
    }

    /// From an eye above the box to a place on it.
    fn ray(to: [f32; 3]) -> At {
        let from = Vec3::new(5.0, 5.0, 6.0);
        let direction = (Vec3::from(to) - from).normalize();
        At::Ray { from, direction }
    }

    /// A tool that has selected the box, and the map with it.
    struct Hand {
        tool: CornersTool,
        text: String,
        map: Map,
        types: EntityTypes,
    }

    impl Hand {
        fn new(line: &str) -> Self {
            let text = format!("isotope-map 1\nspawn at 0 0 0\n{line}\n");
            let hand = Self {
                tool: CornersTool::new(Rc::default()),
                map: map_text::parse(text.as_bytes()).unwrap(),
                text,
                types: EntityTypes::default(),
            };
            hand.tool.shared.borrow_mut().select([3], &hand.open());
            hand
        }

        fn open(&self) -> Open<'_> {
            Open {
                files: &(),
                folder: "game",
                map_name: "maps/start.map",
                map: Some(&self.map),
                text: &self.text,
                revision: "1",
                entity_types: &self.types,
                groups: &[],
                library: &(),
                visible_marks: &(),
            }
        }

        /// Returns the new line of the shape, or what the window says then.
        fn drag(&mut self, from: At, to: At, has_shift: bool) -> Result<String, String> {
            let mut requests = Vec::new();
            let mut tool = std::mem::replace(&mut self.tool, CornersTool::new(Rc::default()));
            for (action, at) in [
                (Action::Press, from),
                (Action::Drag, to),
                (Action::Release, to),
            ] {
                let reach = 0.05;
                let mouse = Mouse {
                    action,
                    at,
                    reach,
                    has_shift,
                };
                tool.mouse(&mouse, &self.open(), &mut requests);
            }
            let says = tool.next_step(&self.open());
            self.tool = tool;
            let request = requests.pop().ok_or(says)?;
            assert!(requests.is_empty());
            let line = request.input["edits"][0]["insert"][0].as_str().unwrap();
            self.text = self.text.replace(self.text.lines().nth(2).unwrap(), line);
            self.map = map_text::parse(self.text.as_bytes()).unwrap();
            Ok(line.into())
        }

        fn corners(&self) -> Vec<[f32; 3]> {
            let solid = Solid::of(&self.map, 3).remove(0);
            let corners = solid.corners.iter().map(|p| p.as_vec3().to_array());
            let mut corners: Vec<_> = corners.collect();
            corners.sort_by(|a, b| a.partial_cmp(b).unwrap());
            corners
        }

        /// The places of the orange handles.
        fn moving(&self) -> usize {
            let mut handles = Vec::new();
            self.tool.handles(&self.open(), &mut handles);
            handles.iter().filter(|h| h.color == COLOR).count()
        }
    }

    #[test]
    fn a_single_corner_moves_along_the_ground_in_3d() {
        let mut hand = Hand::new(BOX);
        hand.drag(ray([2.0, 2.0, 1.0]), ray([2.6, 2.1, 1.0]), false)
            .unwrap();
        let corners = hand.corners();
        assert!(corners.contains(&[2.5, 2.0, 1.0]), "{corners:?}");
        assert!(corners.contains(&[2.0, 2.0, 0.0]), "{corners:?}");
        assert_eq!(corners.len(), 8);
        assert_eq!(hand.moving(), 0);
    }

    #[test]
    fn both_ends_of_an_edge_move_in_3d() {
        let mut hand = Hand::new(BOX);
        hand.drag(ray([2.0, 1.0, 1.0]), ray([2.5, 1.1, 1.0]), false)
            .unwrap();
        let corners = hand.corners();
        for corner in [[2.5, 0.0, 1.0], [2.5, 2.0, 1.0], [2.0, 0.0, 0.0]] {
            assert!(corners.contains(&corner), "{corners:?}");
        }
    }

    #[test]
    fn shift_chooses_corners_that_then_move_together() {
        let mut hand = Hand::new(BOX);
        let click = |hand: &mut Hand, at, has_shift| hand.drag(at, at, has_shift).unwrap_err();
        click(&mut hand, ray([2.0, 2.0, 1.0]), false);
        assert_eq!(hand.moving(), 1);
        click(&mut hand, ray([0.0, 2.0, 1.0]), true);
        assert_eq!(hand.moving(), 2);
        // The same again takes it away.
        click(&mut hand, ray([0.0, 2.0, 1.0]), true);
        assert_eq!(hand.moving(), 1);
        click(&mut hand, ray([0.0, 2.0, 1.0]), true);
        hand.drag(ray([2.0, 2.0, 1.0]), ray([2.0, 2.5, 1.0]), false)
            .unwrap();
        let corners = hand.corners();
        for corner in [[0.0, 2.5, 1.0], [2.0, 2.5, 1.0], [2.0, 2.0, 0.0]] {
            assert!(corners.contains(&corner), "{corners:?}");
        }
        assert_eq!(hand.moving(), 2, "they stay chosen");
    }

    #[test]
    fn corners_go_to_the_grid_and_others_stay_off_it() {
        let mut hand = Hand::new("box min 0 0.1 0  max 1.9 2 1  texture a");
        // It hardly moved along Y, so that stays.
        let line = hand.drag(flat(1.9, 1.0), flat(2.6, 1.2), false).unwrap();
        assert_eq!(line, "box min 0 0.1 0  max 2.5 2 1  texture a");
        let says = hand.drag(flat(2.5, 1.0), flat(2.7, 1.0), false);
        assert!(says.unwrap_err().starts_with("Drag a corner"));
    }

    #[test]
    fn a_corner_that_is_dropped_on_another_one_joins_it() {
        let mut hand = Hand::new(BOX);
        // From the front, with the corners behind them.
        let front = |x, z| At::Flat {
            point: Vec3::new(x, 0.0, z),
            along: 1,
        };
        hand.drag(front(2.0, 1.0), front(0.1, 1.0), false).unwrap();
        let expected = [[0.0; 3], [0.0, 0.0, 1.0], [0.0, 2.0, 0.0], [0.0, 2.0, 1.0]];
        let corners = hand.corners();
        assert_eq!(corners[..4], expected);
        assert_eq!(corners[4..], [[2.0, 0.0, 0.0], [2.0, 2.0, 0.0]]);
    }

    #[test]
    fn corners_off_the_grid_stay_chosen_after_a_move() {
        let mut hand = Hand::new("box min 0 0.33333 0  max 2 2 1  texture a");
        let click = hand.drag(flat(2.0, 0.33333), flat(2.0, 0.33333), false);
        assert!(click.unwrap_err().starts_with("Drag a corner"));
        hand.drag(flat(2.0, 0.33333), flat(3.0, 0.33333), false)
            .unwrap();
        assert_eq!(hand.moving(), 2);
    }

    #[test]
    fn what_cannot_move_says_why() {
        let mut hand = Hand::new(BOX);
        let says = hand.drag(flat(2.0, 2.0), flat(0.5, 0.5), false);
        assert!(says.unwrap_err().contains("inside the shape"));
        let says = hand.drag(flat(1.0, 1.0), flat(0.5, 0.5), false);
        assert!(says.unwrap_err().starts_with("Start on a corner"));
        let mut ball = Hand::new("sphere min 0 0 0  max 2 2 2  texture a");
        assert_eq!(ball.moving(), 0);
        let says = ball.drag(flat(1.0, 1.0), flat(1.0, 1.0), false);
        assert!(says.unwrap_err().contains("several parts"));
    }
}
