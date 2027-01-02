// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! An agent shows the person something: it selects it, moves the camera there and says
//! what it is. `point.rs` has the command for that.

use super::entities::{AROUND, at_least, bounds_on, union};
use super::views::Canvas;
use super::*;
use crate::maps::rounded;
use crate::point::{Pointed, ShowInView};
use crate::view::{Request, failed};
use editor_api::{Line, box_edges};
use seen::thousandths;
use ui_egui::egui::{Color32, FontId, Painter, Pos2, Rect, vec2};

/// Of all that an agent shows. Nothing else has it.
pub const COLOR: Color32 = Color32::from_rgb(255, 224, 80);
/// Between two agents that show something, so that nobody gets dizzy.
const REST: Duration = Duration::from_secs(1);
/// The camera can be this far from the middle of the world, in metres.
const FARTHEST: f64 = 4000.0;
/// The outline of something small goes this far from its middle, and that of anything a
/// bit beyond its edges, in metres.
const SMALL: f32 = 0.2;
const BEYOND: f32 = 0.05;
/// Of a line of the text beside it, in points.
const WIDTH: f32 = 320.0;

/// What an agent did, until the person clicks or presses something.
pub struct Note {
    /// For the bottom of the window.
    pub text: String,
    /// What the agent said. It goes beside what it selected last.
    said: Option<String>,
    places: Vec<Bounds>,
    /// The version of the map that has these places.
    pub revision: String,
    /// The person went on, so it goes after this frame.
    is_read: bool,
}

impl Note {
    pub fn draw(&self, painter: &Painter, sight: &Sight, canvases: &[Canvas]) {
        for place in &self.places {
            let (min, max) = at_least(*place, SMALL);
            let outside = Vec3::splat(BEYOND);
            for ends in box_edges((min - outside, max + outside)) {
                let line = Line { ends, color: COLOR };
                canvases.iter().for_each(|canvas| canvas.line(&line, LINE));
                if let Some(ends) = sight.cut(&line) {
                    painter.line_segment(ends, Stroke::new(LINE, COLOR));
                }
            }
        }
        let (Some(said), Some((min, max))) = (&self.said, self.places.last()) else {
            return;
        };
        let middle = (min + max) / 2.0;
        if let Some(at) = sight.point(middle) {
            label(painter, at, said);
        }
        for canvas in canvases {
            canvas.point(middle, |painter, at| label(painter, at, said));
        }
    }
}

/// Above its place, and never outside of the view.
fn label(painter: &Painter, at: Pos2, text: &str) {
    let font = FontId::proportional(14.0);
    let text = painter.layout(text.into(), font, COLOR, WIDTH);
    let (view, size) = (
        painter.clip_rect().shrink(4.0),
        text.size() + vec2(14.0, 8.0),
    );
    let corner = at - vec2(size.x / 2.0, size.y + 14.0);
    let corner = corner.min(view.max - size).max(view.min);
    let place = Rect::from_min_size(corner.round(), size);
    painter.rect_filled(place, 4.0, Color32::from_black_alpha(230));
    painter.galley(place.min + vec2(7.0, 4.0), text, COLOR);
}

/// What an agent wants to be selected.
#[derive(Default)]
struct Chosen {
    lines: Vec<usize>,
    world: Option<&'static str>,
}

impl Shown {
    fn chosen(&self, map: &Map, input: &ShowInView) -> Result<Chosen, Error> {
        let mut lines = input.lines.clone();
        for name in &input.names {
            let has_name = |entity: &&Entity| {
                let mut properties = entity.properties.iter();
                properties.any(|(key, value)| key == "name" && value == name)
            };
            let named = map.entities.iter().filter(has_name);
            let named: Vec<usize> = named.filter_map(|entity| entity.line).collect();
            if named.is_empty() {
                return Err(failed(
                    &format!("no entity of {} has the name {name:?}", self.name),
                    "use read-map to find its name or its line",
                ));
            }
            lines.extend(named);
        }
        let mut seen = HashSet::new();
        lines.retain(|line| seen.insert(*line));
        let world = |line| {
            let mut kinds = light::WORLD.iter().map(|(kind, ..)| *kind);
            kinds.find(|kind| light::find_world(&self.map_text, kind).is_some_and(|w| w.0 == line))
        };
        if let [line] = lines[..]
            && let Some(kind) = world(line)
        {
            return Ok(Chosen {
                lines: Vec::new(),
                world: Some(kind),
            });
        }
        let text: Vec<&str> = self.map_text.lines().collect();
        for &line in &lines {
            let kind = line.checked_sub(1).and_then(|i| text.get(i));
            let kind = kind.and_then(|text| map_text::kind(text));
            let is_world = |kind| light::WORLD.iter().any(|(world, ..)| *world == kind);
            let problem = match kind {
                Some(kind) if is_world(kind) => {
                    "is light of the world, which can be selected only alone, and only the last \
                     line of its kind"
                }
                Some("entity") => continue,
                Some(kind) if kind != "saves" && map_text::statement(kind).is_some() => continue,
                _ => "makes nothing that can be selected",
            };
            return Err(failed(
                &format!("line {line} of {} {problem}", self.name),
                "give lines of shapes, lights, player starts or entities",
            ));
        }
        Ok(Chosen { lines, world: None })
    }

    /// Whether the newest version of the map is still being read.
    fn is_behind(&self) -> bool {
        self.broken.is_none() && (self.map.is_none() || self.revision != self.map_revision)
    }
}

impl Editor {
    /// Before each event: whether the person has gone on since an agent showed something.
    pub(super) fn notice(&mut self, event: &Event) {
        let goes_on = match event {
            // Also a part of the keys that change to another program.
            Event::Key { key, pressed } => {
                *pressed && !matches!(key, Key::Alt | Key::Shift | Key::Control)
            }
            // Otherwise, the click only brings the window to the front.
            Event::MouseButton { pressed, .. } => *pressed && !self.is_away,
            _ => false,
        };
        if let Some(note) = &mut self.shown.note {
            note.is_read |= goes_on;
        }
    }

    /// After a frame. Nothing moves away from under a click that is not over yet.
    pub(super) fn forget_note(&mut self) {
        if !self.egui.is_pressed() && self.shown.note.take_if(|note| note.is_read).is_some() {
            self.is_outdated = true;
        }
    }

    /// Why an agent may not touch the window now.
    fn busy(&self) -> Option<&'static str> {
        let is_asked = |agents: &Agents| agents.asked.is_some();
        Some(if self.look.is_on {
            "the person is flying through the map"
        } else if self.egui.is_pressed() {
            "the person is dragging something"
        } else if self.egui.is_writing() {
            "the person is writing in a field of the window"
        } else if self.egui.has_menu() {
            "the person has a menu open"
        } else if self.shown.dialog.is_some() || self.agents.as_ref().is_some_and(is_asked) {
            "the window asks the person a question"
        } else if self.shown.tabs.shown().is_some() {
            "the person has a file open in front of the map"
        } else {
            return None;
        })
    }

    /// After a frame, when it is known what the person is doing.
    pub(super) fn point(&mut self, point: Box<Point>, until: Instant, now: Duration) {
        // The agent may just have changed the map.
        if self.shown.may_point
            && self.shown.is_behind()
            && let Some(agents) = &mut self.agents
        {
            let wanted = Wanted::Point(point);
            agents.wanted = Some(Request { wanted, until });
            return;
        }
        // The agent may be gone.
        let _ = point.answer.send(self.show(&point.input, now));
    }

    /// Changes nothing if it can't do all of it.
    fn show(&mut self, input: &ShowInView, now: Duration) -> Result<Pointed, Error> {
        let shown = &self.shown;
        if !shown.may_point {
            return Err(failed(
                "the person does not let agents select things or move the view",
                "describe the place in words, or ask them to tick Let agents select and move \
                 the view in the menu Agents",
            ));
        }
        if let Some(why) = self.busy() {
            return Err(failed(
                &format!("nothing was shown, because {why}"),
                "try again later, or describe the place in words",
            ));
        }
        let last = self.agents.as_ref().and_then(|agents| agents.pointed_at);
        if last.is_some_and(|last| now < last + REST) {
            return Err(failed(
                "something was shown less than a second ago",
                "let the person look at it first, and show several things with one call",
            ));
        }
        if shown.project.as_ref() != Some(&input.folder) || shown.name != input.map {
            let project = shown.project.as_deref().unwrap_or_default();
            return Err(failed(
                &format!("the person has {} of {project} open", shown.name),
                "ask them to open the other map, or show something in this one",
            ));
        }
        let Some(map) = shown.map.clone() else {
            let why = shown.broken.as_deref().unwrap_or("it is still being read");
            return Err(failed(
                &format!("the window does not show the map {} yet: {why}", shown.name),
                "wait a moment, or repair the map",
            ));
        };
        if !input.lines.is_empty() && input.revision.as_ref() != Some(&shown.map_revision) {
            let why = match &shown.broken {
                Some(why) => format!("the window can't show the newest version: {why}"),
                None => "the map has changed since that revision".into(),
            };
            return Err(failed(
                &why,
                "find the lines again with read-map or show-view",
            ));
        }
        let is_far = |eye: [f64; 3]| eye.iter().any(|n| !(-FARTHEST..=FARTHEST).contains(n));
        if input.position.is_some_and(is_far) {
            return Err(failed(
                "the position is too far away",
                &format!("give numbers from -{FARTHEST} to {FARTHEST}"),
            ));
        }
        let Chosen { lines, world } = shown.chosen(&map, input)?;

        let places = lines.iter().filter_map(|line| bounds_on(&map, *line));
        let places: Vec<Bounds> = places.collect();
        let count = lines.len() + usize::from(world.is_some());
        if count > 0 {
            self.select(&map, lines, world);
        }
        let everything = places.iter().copied().reduce(union);
        let look_at = everything.filter(|_| input.look != Some(false));
        if input.is_exact() {
            self.look.put(input.position, input.facing, input.pitch);
        } else if let Some(bounds) = look_at {
            let bounds = at_least(bounds, AROUND);
            self.look.at(&map, bounds);
            self.views.look_at(bounds);
        }
        let has_moved = input.is_exact() || look_at.is_some();
        self.is_outdated = true;
        if let Some(agents) = &mut self.agents {
            agents.pointed_at = Some(now);
        }
        let shown = &mut self.shown;
        shown.note = Some(Note {
            text: words(count, has_moved, input.say.as_deref()),
            said: input.say.as_ref().map(|said| format!("Agent: {said}")),
            places,
            revision: shown.map_revision.clone(),
            is_read: false,
        });
        let (selection, selected_count) = shown.selected_things(&map);
        Ok(Pointed {
            revision: shown.map_revision.clone(),
            selection,
            selected_count,
            has_moved,
            position: rounded(self.look.eye),
            facing: thousandths(self.look.yaw.to_degrees()),
            pitch: thousandths(self.look.pitch.to_degrees()),
        })
    }

    /// As if the person chose all of it in a panel.
    fn select(&mut self, map: &Map, lines: Vec<usize>, world: Option<&'static str>) {
        let shown = &mut self.shown;
        shown.list.holds = true;
        shown.follows_line = false;
        shown.lights.world = world;
        shown.line = lines.last().copied();
        shown.entity = shown.line.and_then(|line| entity_on(map, line));
        shown.selection = lines;
    }
}

/// What the bottom of the window says about it.
fn words(count: usize, has_moved: bool, said: Option<&str>) -> String {
    let selected = match count {
        0 => String::new(),
        1 => "selected this".into(),
        _ => format!("selected {count} things"),
    };
    let did = match (count, has_moved) {
        (0, false) => "says".into(),
        (0, true) => "moved the view".into(),
        (_, false) => selected,
        (_, true) => format!("{selected} and moved the view"),
    };
    match said {
        Some(said) => format!("An agent {did}: {said}"),
        None => format!("An agent {did}"),
    }
}
