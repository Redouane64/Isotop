// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Blocks of texts below each other. The engine breaks their lines and stacks them when it
//! draws them, so a script never has to know how large a text is.

use crate::functions::{
    Host, List, MAX_LENGTH, PLACES, USUAL_SIZE, font_input, number, offset, text_size, to_color,
    to_font, to_place, unexpected,
};
use crate::{Form, Shape};
use project::ShortName;
use script_api::{Kind, Parameter, Value};
use ui::Align;

const USUAL_GAP: f32 = 4.0;
const USUAL_PADDING: f32 = 6.0;

/// Texts below each other, in the order in which they were added.
#[derive(Clone, Debug, PartialEq)]
pub struct TextBlock {
    /// In units, as all lengths.
    pub width: f32,
    /// The oldest texts that don't fit are left out. `None` for the height of the screen.
    pub max_height: Option<f32>,
    /// Between two texts.
    pub gap: f32,
    /// Where the lines of the texts lie in the width.
    pub align: Align,
    /// Behind all of them.
    pub back: Option<Back>,
    pub texts: Vec<BlockText>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockText {
    /// They share their lines.
    pub parts: Vec<BlockPart>,
    pub back: Option<Back>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BlockPart {
    /// Can come from a stranger and have any length. It is one line, whatever is in it.
    pub text: String,
    pub size: f32,
    pub color: [u8; 4],
    pub font: Option<ShortName>,
}

/// A box that is as wide as the block.
#[derive(Clone, Debug, PartialEq)]
pub struct Back {
    pub color: [u8; 4],
    /// The radius of its corners.
    pub corner: f32,
    /// From its edges to what is in it.
    pub padding: f32,
}

/// What `add_text` and the others add to.
#[derive(Clone, Copy, Default)]
pub(crate) enum Open {
    #[default]
    None,
    /// The place of the block in the shapes of the script, and the opacity of its last text.
    Block { shape: usize, opacity: f32 },
    /// There was no more room, so what belongs to it has none either.
    LeftOut { has_block: Option<usize> },
}

pub(crate) fn define(list: &mut List) {
    let input = Parameter::new;
    let size = |what| input("size", Kind::Number, what).optional();
    let color = |what| input("color", Kind::Vector, what).optional();
    list.add(
        "start_block",
        "Starts a block of texts below each other, which `add_text` adds. The engine breaks \
         their lines between words and stacks them, so a script needs no sizes. A block at the \
         top of the screen grows down, and one at the bottom grows up, so that the newest text \
         is always the lowest. It lies over what was drawn before, and under what is drawn \
         later.",
        vec![
            input("place", Kind::Text, PLACES),
            input("width", Kind::Number, "Of the block with its boxes, from 1"),
            input(
                "right",
                Kind::Number,
                "How far to move it to the right from there. 0 unless given",
            )
            .optional(),
            input(
                "down",
                Kind::Number,
                "How far to move it down. 0 unless given",
            )
            .optional(),
            input("gap", Kind::Number, "Between two texts. 4 unless given").optional(),
            input(
                "height",
                Kind::Number,
                "What it can have at most. The oldest texts that don't fit are left out. As \
                 high as the screen unless given",
            )
            .optional(),
            input(
                "align",
                Kind::Text,
                "Where the lines lie in the width: `start`, which is the left side except for \
                 languages that are read from the right, `middle` or `end`. `start` unless given",
            )
            .optional(),
        ],
        vec![],
        |host, inputs, _| {
            let [place, width, right, down, gap, height, align] = inputs else {
                return unexpected();
            };
            let block = TextBlock {
                align: match align {
                    Value::Text(align) => match &**align {
                        "start" => Align::Start,
                        "middle" => Align::Center,
                        "end" => Align::End,
                        _ => return Err("`align` must be `start`, `middle` or `end`".into()),
                    },
                    _ => Align::Start,
                },
                width: number("width", width, 1.0, 1.0..=MAX_LENGTH)?,
                max_height: match height {
                    Value::Nothing => None,
                    height => Some(number("height", height, 1.0, 1.0..=MAX_LENGTH)?),
                },
                gap: number("gap", gap, USUAL_GAP, 0.0..=MAX_LENGTH)?,
                back: None,
                texts: Vec::new(),
            };
            let shape = Shape {
                place: to_place(place)?,
                offset: offset(right, down)?,
                color: [255; 4],
                form: Form::Block(block),
            };
            let at = host.shapes.len();
            host.block = match host.draw(shape) {
                true => Open::Block {
                    shape: at,
                    opacity: 1.0,
                },
                false => Open::LeftOut { has_block: None },
            };
            Ok(vec![])
        },
    );
    list.add(
        "add_text",
        "Adds a text below the others of the block that `start_block` started. Texts of \
         strangers are safe here, however long they are: nothing in them adds a line, changes \
         how other texts look or is a mistake. Shows a translation as `draw_text` does.",
        vec![
            input("text", Kind::Text, "Ends of lines in it become spaces"),
            size("Height of the letters, from 8 to 64. 20 unless given"),
            color("Red, green and blue from 0 to 255, as in maps. White unless given"),
            font_input(),
            input(
                "opacity",
                Kind::Number,
                "Of the whole text, with its parts and its box, from 0 to 1. It keeps its room \
                 at 0. 1 unless given",
            )
            .optional(),
        ],
        vec![],
        |host, inputs, _| {
            let [Value::Text(text), size, color, font, opacity] = inputs else {
                return unexpected();
            };
            let opacity = number("opacity", opacity, 1.0, 0.0..=1.0)?;
            let part = BlockPart {
                text: text.clone(),
                size: text_size(size, USUAL_SIZE)?,
                color: to_color(color, alpha(opacity))?,
                font: to_font(font)?,
            };
            let shape = match host.block {
                Open::None => return not_started(),
                Open::Block { shape, .. } => shape,
                // One that is shorter can still fit.
                Open::LeftOut {
                    has_block: Some(shape),
                } => shape,
                Open::LeftOut { has_block: None } => return Ok(vec![]),
            };
            host.block = match host.has_room(text.len()) {
                true => Open::Block { shape, opacity },
                false => Open::LeftOut {
                    has_block: Some(shape),
                },
            };
            if let Some((block, _)) = host.open_block()? {
                block.texts.push(BlockText {
                    parts: vec![part],
                    back: None,
                });
            }
            Ok(vec![])
        },
    );
    list.add(
        "add_part",
        "Goes on with the last text of the block in the same lines, but looks different. So a \
         bold name can stand in front of what someone wrote.",
        vec![
            input("text", Kind::Text, "As in `add_text`"),
            size("That of the text before it unless given"),
            color("White unless given"),
            font_input(),
        ],
        vec![],
        |host, inputs, _| {
            let [Value::Text(text), size, color, font] = inputs else {
                return unexpected();
            };
            let (color, font) = (to_color(color, 255)?, to_font(font)?);
            let given = text_size(size, USUAL_SIZE)?;
            let is_open = host.open_block()?.is_some();
            let has_room = is_open && host.has_room(text.len());
            let Some((block, opacity)) = host.open_block()?.filter(|_| has_room) else {
                return Ok(vec![]);
            };
            let Some(BlockText { parts, .. }) = block.texts.last_mut() else {
                return Err("call `add_text` first".into());
            };
            let before = parts.last().map_or(given, |part| part.size);
            let [red, green, blue, _] = color;
            parts.push(BlockPart {
                text: text.clone(),
                size: match size {
                    Value::Nothing => before,
                    _ => given,
                },
                color: [red, green, blue, alpha(opacity)],
                font,
            });
            Ok(vec![])
        },
    );
    list.add(
        "add_box",
        "Puts a box behind the last text of the block. Before the first text, it lies behind \
         the whole block. It is as wide as the block and as high as what is in it.",
        vec![
            color("Black unless given"),
            input("opacity", Kind::Number, "From 0 to 1. 0.5 unless given").optional(),
            input(
                "corner",
                Kind::Number,
                "Radius of its round corners. 0 unless given",
            )
            .optional(),
            input(
                "padding",
                Kind::Number,
                "From its edges to the text. 6 unless given",
            )
            .optional(),
        ],
        vec![],
        |host, inputs, _| {
            let [color, opacity, corner, padding] = inputs else {
                return unexpected();
            };
            let length = |name, value, usual| number(name, value, usual, 0.0..=MAX_LENGTH);
            let corner = length("corner", corner, 0.0)?;
            let padding = length("padding", padding, USUAL_PADDING)?;
            let own = number("opacity", opacity, 0.5, 0.0..=1.0)?;
            let color = match color {
                Value::Nothing => [0, 0, 0, 255],
                color => to_color(color, 255)?,
            };
            let is_open = host.open_block()?.is_some();
            let has_room = is_open && host.has_room(0);
            let Some((block, opacity)) = host.open_block()?.filter(|_| has_room) else {
                return Ok(vec![]);
            };
            let [red, green, blue, _] = color;
            let back = |opacity| {
                Some(Back {
                    color: [red, green, blue, alpha(opacity)],
                    corner,
                    padding,
                })
            };
            match block.texts.last_mut() {
                Some(text) => text.back = back(own * opacity),
                None => block.back = back(own),
            }
            Ok(vec![])
        },
    );
}

fn alpha(opacity: f32) -> u8 {
    (opacity * 255.0).round() as u8
}

fn not_started<T>() -> Result<T, String> {
    Err("call `start_block` first, in the same call of `draw`".into())
}

impl Host {
    /// The block that things are added to, with the opacity of its last text. `None` if there
    /// was no room for it, or for that text.
    fn open_block(&mut self) -> Result<Option<(&mut TextBlock, f32)>, String> {
        let (shape, opacity) = match self.block {
            Open::None => return not_started(),
            Open::LeftOut { .. } => return Ok(None),
            Open::Block { shape, opacity } => (shape, opacity),
        };
        Ok(
            match self.shapes.get_mut(shape).map(|shape| &mut shape.form) {
                Some(Form::Block(block)) => Some((block, opacity)),
                _ => None,
            },
        )
    }
}
