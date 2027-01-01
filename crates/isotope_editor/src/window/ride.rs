// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Moves the shapes of an entity along their way while someone drags a slider, without
//! running the game, and shows where a train would go through something. This never changes
//! the map.

use super::views::Canvas;
use super::*;
use crate::rides::{Found, Hit};
use editor_api::{Kind, Line};
use physics_api::Pose;
use ui_egui::egui::{Color32, Slider};

/// Of a path where a train goes through something.
const THROUGH: Color32 = Color32::from_rgb(255, 50, 40);

impl Shown {
    /// The slider, for an entity that can go somewhere.
    pub(super) fn ride_slider(&mut self, ui: &mut egui::Ui) {
        let before = self.ride.take();
        let Some(entity) = self.entity else {
            return;
        };
        let Some((ride, _)) = self.known.ride(entity) else {
            return;
        };
        let home = ride.home();
        let share = before.filter(|(of, _)| *of == entity);
        let share = share.map_or(home, |(_, share)| share);
        // Metres along a path, and else a percentage.
        let (from, to, unit, digits) = match ride.follow() {
            Some(follow) => (follow.from, follow.to, " m", 1),
            None => (0.0, 100.0, "%", 0),
        };
        let mut value = from + (to - from) * share;
        let slider = Slider::new(&mut value, from..=to);
        let slider = slider.suffix(unit).fixed_decimals(digits);
        let hint = "Moves the shapes along their way, without playing. They go back when you let \
                    go, and the map doesn't change.";
        let slider = ui.horizontal(|ui| {
            let label = ui.label("Ride").on_hover_text(hint);
            ui.add(slider).labelled_by(label.id).on_hover_text(hint)
        });
        let slider = slider.inner;
        // With the keyboard, until something else has it.
        if slider.dragged() || slider.has_focus() && !slider.drag_stopped() {
            self.ride = Some((entity, ((value - from) / (to - from)).clamp(0.0, 1.0)));
        }
        if slider.drag_stopped() {
            slider.surrender_focus();
        }
        for hit in self.hits_of(entity).take(3) {
            ui.colored_label(ui.visuals().warn_fg_color, format!("It {}", hit.summary()));
        }
    }

    fn hits_of(&self, entity: usize) -> impl Iterator<Item = &Hit> {
        let hits = self.known.found.hits.iter();
        hits.filter(move |hit| hit.entity == entity)
    }

    /// Where the scene shows each mover. Empty while nobody moves the slider.
    pub(super) fn poses(&self) -> Vec<Pose> {
        let Some((entity, share)) = self.ride else {
            return Vec::new();
        };
        let Some((ride, paths)) = self.known.ride(entity) else {
            return Vec::new();
        };
        let count = self.map.as_ref().map_or(0, |map| map.movers.len());
        let mut poses = vec![Pose::HOME; count];
        for (mover, pose) in ride.poses(share, paths) {
            if let Some(place) = poses.get_mut(mover) {
                *place = pose;
            }
        }
        poses
    }

    /// The outlines of what the slider moves, where trains stop, and where they go through
    /// something. The 2D views show all of it, and the 3D view what people don't hide there.
    pub(super) fn draw_rides(&self, map: &Map, canvases: &[Canvas], lines: &mut Vec<Line>) {
        let through = self.known.found.hits.iter().flat_map(|hit| {
            let path = map.paths.get(hit.path);
            path.into_iter().flat_map(|named| hit.lines(&named.path))
        });
        let through = through.map(|ends| Line {
            ends,
            color: THROUGH,
        });
        let stops = self.known.stops(marks::color(Kind::Path));
        let on_paths: Vec<_> = stops.chain(through).collect();
        for line in &on_paths {
            canvases.iter().for_each(|canvas| canvas.line(line, LINE));
        }
        if self.marks.shows_paths() {
            lines.extend(on_paths);
        }
        if let Some((entity, share)) = self.ride
            && let Some((ride, paths)) = self.known.ride(entity)
        {
            for ends in ride.outlines(share, paths, map) {
                let color = SELECTED;
                let line = Line { ends, color };
                canvases.iter().for_each(|canvas| canvas.line(&line, 1.0));
            }
        }
    }

    /// Where trains go through something in the map that is shown.
    pub(super) fn take_found(&mut self, found: Found) {
        if let Some(map) = &self.map {
            let warnings = found.warnings(&self.name, map).into_iter();
            let places = found.hits.iter().map(|hit| Some((hit.place, hit.place)));
            let warnings = warnings.zip(places.chain([None]));
            self.warnings
                .extend(warnings.map(|(warning, place)| Warning {
                    text: warning.message,
                    place,
                }));
        }
        self.known.found = found;
    }
}
