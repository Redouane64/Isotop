// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::input::{Kind, Response, Travel};
use crate::{Rect, Ui};
use glam::{Vec2, vec2};

/// What a person did with a view since the last frame: see [`Ui::interact_view`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ViewMoves {
    /// Chosen means the same as for a button. [`Ui::drag`] says where, if it was the mouse.
    pub response: Response,
    /// Where the pointer is, if it is there.
    pub pointer: Option<Vec2>,
    /// How far down the wheel went, in units.
    pub wheel: f32,
    /// How many steps down the arrow keys or the controller went, and how many pages Page
    /// Down did. Negative is up.
    pub steps: i32,
    pub pages: i32,
    /// To the start (-1) or the end (1), with Home and End.
    pub end: i32,
}

impl Ui {
    /// Shows a part of something that is `height` tall in `area`. `draw` gets the
    /// place for all of it. `offset` says how far down the person went; keep it from
    /// frame to frame.
    ///
    /// The wheel moves it while the pointer is there. The keys and the controller
    /// move it to what has the focus, and further where nothing more can have it.
    /// It draws nothing itself, such as a bar.
    pub fn scroll(
        &mut self,
        area: Rect,
        height: f32,
        offset: &mut f32,
        draw: impl FnOnce(&mut Self, Rect),
    ) {
        let most = (height - area.size().y).max(0.0);
        let seen = self.to_pixels(area).overlap(&self.clip);
        let pointer = self.input.pointer();
        let is_there = pointer.cmpge(seen.min).all() && pointer.cmplt(seen.max).all();
        if is_there && !self.input.is_over_view() {
            *offset -= std::mem::take(&mut self.input.wheel) / self.scale;
        }
        *offset = offset.clamp(0.0, most);
        let further = *offset + self.input.beyond * area.size().y / 2.0;
        let further = further.clamp(0.0, most);
        if further != *offset {
            // Only one area moves.
            self.input.beyond = 0.0;
            *offset = further;
        }

        let whole = Rect::new(area.min - vec2(0.0, *offset), vec2(area.size().x, height));
        let outer = self.wanted.take();
        self.clip(area, |ui| draw(ui, whole));
        // Seen from the next frame on.
        if let Some(wanted) = self.wanted.take() {
            let down = (wanted.max.y - area.max.y).max(0.0);
            // The upper end matters more if it is taller than the area.
            let up = (area.min.y - (wanted.min.y - down)).max(0.0);
            *offset += down - up;
            *offset = offset.clamp(0.0, most);
        }
        self.wanted = outer;
    }
    /// For something that scrolls by itself, such as a long history of which only a part is
    /// known. `up` and `down` say whether there is more on each side: up to there, the arrow
    /// keys and the controller move in it once it has the focus, and then on to what is
    /// next to it. Page Up and Page Down work also while another thing has the focus, such
    /// as a text field, and so do Home and End if the field is empty. The mouse never takes
    /// the focus away for it.
    pub fn interact_view(&mut self, id: &str, rect: Rect, up: bool, down: bool) -> ViewMoves {
        let response = self.add(id, Kind::View { up, down }, rect);
        let seen = self.to_pixels(rect).overlap(&self.clip);
        let pointer = self.input.pointer();
        let is_there = pointer.cmpge(seen.min).all() && pointer.cmplt(seen.max).all();
        let mut moves = ViewMoves {
            response,
            pointer: is_there.then(|| pointer / self.scale),
            ..ViewMoves::default()
        };
        if is_there {
            moves.wheel = -std::mem::take(&mut self.input.wheel) / self.scale;
        }
        // Without the focus in any view, the keys are for the first one.
        if response.is_focused || !self.input.is_in_view() {
            let travel = std::mem::take(&mut self.input.travel);
            let Travel { steps, pages, end } = travel;
            (moves.steps, moves.pages, moves.end) = (steps, pages, end);
        }
        moves
    }
}
