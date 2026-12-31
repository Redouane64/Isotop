// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{Rect, Ui};
use glam::vec2;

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
        if pointer.cmpge(seen.min).all() && pointer.cmplt(seen.max).all() {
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
}
