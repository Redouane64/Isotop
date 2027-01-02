// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Breaks the lines of the texts in a block of a view script, and stacks them.

use crate::views::{Filler, face};
use glam::{Vec2, vec2};
use texts::Translation;
use ui::{Align, Part, Rect, TextStyle, Ui};
use unicode_bidi::{BidiClass, bidi_class};
use view_scripts::{BlockPart, BlockText, TextBlock};

/// Invisible, and makes its line run from right to left.
const FROM_THE_RIGHT: char = '\u{200f}';

type Styled = (String, TextStyle);

/// `free` has room for it, and `place` returns where something of a size goes. It is never
/// wider or higher than `free`.
pub fn draw(
    ui: &mut Ui,
    free: Rect,
    place: impl Fn(Vec2) -> Rect,
    block: &TextBlock,
    translation: &Translation,
    filler: &mut Filler,
) {
    let around = block.back.as_ref().map_or(0.0, |back| back.padding);
    let width = block.width.min(free.size().x);
    let most = block.max_height.unwrap_or(f32::INFINITY);
    let most = (most.min(free.size().y) - 2.0 * around).max(0.0);

    // From the newest, which is always there, to the oldest that fits.
    let mut shown: Vec<(&BlockText, Vec<Styled>, f32)> = Vec::new();
    let mut height = 0.0;
    for text in block.texts.iter().rev() {
        if text.parts.iter().all(|part| part.text.trim().is_empty()) {
            continue;
        }
        let parts = prepare(ui, &text.parts, block.align, translation);
        let inner = (width - 2.0 * (around + padding(text))).max(1.0);
        let own = ui.measure_parts(&as_parts(&parts), inner).y + 2.0 * padding(text);
        if shown.is_empty() {
            height = own.min(most);
            shown.push((text, parts, height));
        } else if height + block.gap + own <= most {
            height += block.gap + own;
            shown.push((text, parts, own));
        } else {
            break;
        }
    }
    if shown.is_empty() {
        return;
    }

    let area = place(vec2(width, height + 2.0 * around));
    if let Some(back) = &block.back {
        filler.fill(ui, area, back.corner, back.color);
    }
    let mut rest = area.shrink(around);
    for (text, parts, height) in shown.iter().rev() {
        let area = rest.cut_top(*height);
        rest.cut_top(block.gap);
        if let Some(back) = &text.back {
            filler.fill(ui, area, back.corner, back.color);
        }
        let inner = area.shrink(padding(text));
        let inner = Rect::new(inner.min, inner.size().max(vec2(1.0, 0.0)));
        let parts = as_parts(parts);
        // Letters can reach a little out of their lines, so nothing else is cut off.
        if ui.measure_parts(&parts, inner.size().x).y > inner.size().y + 1.0 {
            ui.clip(inner, |ui| ui.parts(inner, &parts));
        } else {
            ui.parts(inner, &parts);
        }
    }
}

fn padding(text: &BlockText) -> f32 {
    text.back.as_ref().map_or(0.0, |back| back.padding)
}

/// What the player reads, safe to stand in one line.
fn prepare(ui: &Ui, parts: &[BlockPart], align: Align, translation: &Translation) -> Vec<Styled> {
    let parts = parts.iter().map(|part| {
        let text = translation.translate(&part.text);
        let style = TextStyle {
            size: part.size,
            color: part.color,
            align,
            face: face(ui, part.font.as_ref()),
        };
        (ui::untrusted(&text, Translation::MAX_CHARS), style)
    });
    let mut parts: Vec<_> = parts.collect();
    // The direction of a text that `untrusted` made counts only inside of it, and then all
    // lines would begin on the left.
    let letters = parts.iter().flat_map(|(text, _)| text.chars());
    let mut directions = letters.filter_map(|c| match bidi_class(c) {
        BidiClass::L => Some(false),
        BidiClass::R | BidiClass::AL => Some(true),
        _ => None,
    });
    if directions.next() == Some(true) {
        parts[0].0.insert(0, FROM_THE_RIGHT);
    }
    parts
}

fn as_parts(parts: &[Styled]) -> Vec<Part<'_>> {
    let parts = parts.iter();
    let parts = parts.map(|(text, style)| Part {
        text,
        style: *style,
    });
    parts.collect()
}
