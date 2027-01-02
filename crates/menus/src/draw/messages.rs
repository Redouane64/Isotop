// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The history of messages. Names and texts come from strangers: each stays in its own part
//! with its own look, and labels of channels lie in a box, which no text can imitate.
//!
//! A history is long and the screen is small, so only what can be seen is laid out. People
//! are at a message, not at a number of pixels: so they stay there when others come and go.

use std::collections::BTreeMap;
use std::ops::Range;
use std::time::Duration;

use glam::{Vec2, vec2};
use ui::{Face, Rect, TextStyle, starts_right, untrusted};
use world::{HeardText, TalkText};

use super::{BAR, GAP, MAX_LABEL, Painter, at_start, small};
use crate::Context;
use crate::file::{Color, Messages, Own, Part, Writing};
use crate::style::{State, face};

/// Each frame, so many messages out of sight are measured, until the bar is exact.
const MEASURED_AHEAD: usize = 2;
/// Lines of text that an arrow key moves.
const STEP: f32 = 3.0;
/// The bar is at least so long, so that people can take it.
const SHORTEST_BAR: f32 = 24.0;
/// Around the label of a channel.
const AROUND_LABEL: f32 = 5.0;
/// Around a message in a box.
const AROUND_BOXED: f32 = 6.0;
/// Letters that nobody sees, which only say where reading starts.
const FROM_LEFT: &str = "\u{200e}";
const FROM_RIGHT: &str = "\u{200f}";

/// Where someone is in a history.
#[derive(Default)]
pub struct Reading {
    /// The number of the message at the upper edge, and how much of it is above that.
    /// `None` at the newest, where it follows what comes.
    at: Option<(u64, f32)>,
    /// The number after the last one that was in sight.
    unseen: u64,
    /// How tall messages are, by their numbers, as long as `shape` is the same.
    heights: BTreeMap<u64, f32>,
    shape: Option<Shape>,
    drag: Option<Drag>,
}

/// Someone holds the bar.
struct Drag {
    /// How far below its upper end.
    grip: f32,
    /// Where the pointer was when this last moved something.
    y: f32,
}

impl Reading {
    pub fn go_to_newest(&mut self) {
        self.at = None;
    }
}

/// Everything that the heights depend on besides the messages.
#[derive(Clone, PartialEq)]
struct Shape {
    scale: f32,
    /// Of all that is beside the bar.
    width: f32,
    text: TextStyle,
    name: TextStyle,
    game: TextStyle,
    /// The labels of the channels, and how wide their boxes are.
    labels: Vec<Option<(String, f32)>>,
    /// The translated text about the time, and the place for it.
    time: Option<(String, f32)>,
    /// The number of the player themselves, if their messages have a box.
    boxed: Option<u32>,
}

struct Row<'a> {
    number: u64,
    heard: &'a HeardText,
}

/// What can be seen.
#[derive(Clone, Copy)]
struct Sight {
    /// The first message, and how much of it is above the upper edge. That is negative if
    /// all of them leave space above.
    first: usize,
    hidden: f32,
    is_newest: bool,
}

/// Measures what is asked for, and remembers it.
struct History<'a, 'b, 'p> {
    painter: &'a mut Painter<'p>,
    messages: &'a Messages,
    shape: &'a Shape,
    heights: &'a mut BTreeMap<u64, f32>,
    rows: &'a [Row<'b>],
    view: f32,
}

impl History<'_, '_, '_> {
    /// With the gap below it, except for the last one.
    fn height(&mut self, row: usize) -> f32 {
        let Row { number, heard } = self.rows[row];
        let height = match self.heights.get(&number) {
            Some(height) => *height,
            None => {
                let (messages, shape) = (self.messages, self.shape);
                let height = self.painter.message(messages, shape, heard, None);
                self.heights.insert(number, height);
                height
            }
        };
        height + self.gap(row)
    }

    fn gap(&self, row: usize) -> f32 {
        match row + 1 == self.rows.len() {
            true => 0.0,
            false => self.messages.gap,
        }
    }

    /// What one sees from `hidden` units below the start of this message.
    fn sight(&mut self, mut first: usize, mut hidden: f32) -> Sight {
        while hidden < 0.0 && first > 0 {
            first -= 1;
            hidden += self.height(first);
        }
        hidden = hidden.max(0.0);
        while first + 1 < self.rows.len() {
            let height = self.height(first);
            if hidden < height {
                break;
            }
            hidden -= height;
            first += 1;
        }
        let mut below = -hidden;
        for row in first..self.rows.len() {
            below += self.height(row);
            // It was measured in whole pixels.
            if below > self.view + 0.5 {
                return Sight {
                    first,
                    hidden,
                    is_newest: false,
                };
            }
        }
        self.newest()
    }

    fn newest(&mut self) -> Sight {
        let (mut first, mut above) = (self.rows.len(), 0.0);
        while first > 0 && above < self.view {
            first -= 1;
            above += self.height(first);
        }
        Sight {
            first,
            hidden: above - self.view,
            is_newest: true,
        }
    }

    /// How tall some are, with a guess for those that nobody measured yet.
    fn tall(&self, rows: Range<usize>) -> f32 {
        let known = self.heights.values().sum::<f32>();
        let guess = known / self.heights.len().max(1) as f32;
        let height = |row: usize| {
            let height = self.heights.get(&self.rows[row].number);
            height.copied().unwrap_or(guess) + self.gap(row)
        };
        rows.map(height).sum()
    }

    /// The message that is so far down.
    fn row_at(&self, mut down: f32) -> (usize, f32) {
        let last = self.rows.len() - 1;
        for row in 0..last {
            let height = self.tall(row..row + 1);
            if down < height {
                return (row, down);
            }
            down -= height;
        }
        (last, down)
    }

    fn measure_ahead(&mut self) {
        let is_new = |row: &usize| !self.heights.contains_key(&self.rows[*row].number);
        let rows = (0..self.rows.len()).rev().filter(is_new);
        let rows: Vec<_> = rows.take(MEASURED_AHEAD).collect();
        for row in rows {
            self.height(row);
        }
    }
}

/// The bar at the side, if there is more than one can see.
struct Bar {
    rect: Rect,
    /// How far it can move.
    way: f32,
    /// How far the messages can.
    hidden: f32,
}

impl Painter<'_> {
    pub(super) fn messages(&mut self, part: &Part, messages: &Messages, rect: Rect, id: &str) {
        let context = self.context;
        let heard = context.heard();
        let look = self.look(part, State::Normal);
        self.box_of(rect, &look);
        let area = rect.shrink(look.padding);
        let view = area.size().y;
        let rows: Vec<Row> = (heard.forgotten..)
            .zip(heard.texts)
            .filter(|(_, heard)| messages.shows(heard))
            .filter(|(_, one)| {
                (one.from.as_ref()).is_none_or(|from| !heard.muted.contains(&from.0))
            })
            .map(|(number, heard)| Row { number, heard })
            .collect();
        if rows.is_empty() {
            self.kept.readings.remove(id);
            if let Some(text) = &messages.empty {
                let style = TextStyle {
                    color: with_share(look.text.color, 0.5),
                    align: ui::Align::Center,
                    ..look.text
                };
                self.middle_text(area, &context.translate(text), &style);
            }
            return;
        }

        let mut reading = self.kept.readings.remove(id).unwrap_or_default();
        let width = (area.size().x - BAR - GAP).max(1.0);
        let shape = self.shape(messages, &look.text, width);
        // Another window or scale breaks the lines anew. People stay as far in their message
        // as they were.
        let mut before = None;
        if reading.shape.as_ref() != Some(&shape) {
            before = (reading.at).and_then(|(number, _)| reading.heights.get(&number).copied());
            reading.heights.clear();
        }
        let first = rows[0].number;
        reading.heights.retain(|number, _| *number >= first);

        let mut history = History {
            painter: self,
            messages,
            shape: &shape,
            heights: &mut reading.heights,
            rows: &rows,
            view,
        };
        let mut sight = match reading.at {
            None => history.newest(),
            Some((number, hidden)) => {
                let row = rows.partition_point(|row| row.number < number);
                match rows.get(row) {
                    None => history.newest(),
                    Some(row_there) if row_there.number == number => {
                        let hidden = match before.filter(|before| *before > 0.0) {
                            Some(before) => {
                                let height = history.height(row) - history.gap(row);
                                height * (hidden / before).min(1.0)
                            }
                            None => hidden,
                        };
                        history.sight(row, hidden)
                    }
                    // It is gone, so the one after it takes its place.
                    Some(_) => history.sight(row, 0.0),
                }
            }
        };
        let new = |unseen: u64| rows.iter().filter(|row| row.number >= unseen).count();

        let is_up = |sight: Sight| sight.first > 0 || sight.hidden > 0.5;
        let can_move = is_up(sight) || !sight.is_newest;
        let mut moves = ui::ViewMoves::default();
        if can_move && history.painter.is_live {
            let down = !sight.is_newest;
            let painter = &mut *history.painter;
            moves = painter.ui.interact_view(id, rect, is_up(sight), down);
            let drag = painter.ui.drag();
            let button = (!sight.is_newest).then(|| {
                painter
                    .newest_button(messages, &look.text, area, new(reading.unseen))
                    .0
            });
            let is_on_button = |at: Vec2| button.is_some_and(|button| contains(button, at));
            // The keys and the controller choose the button from anywhere in the part.
            let is_chosen = moves.response.is_chosen
                && drag.is_none_or(|drag| drag.into_iter().all(is_on_button));

            let line = painter.line_height("", &look.text, 1.0);
            let page = (view - line).max(line);
            let by = moves.wheel + moves.steps as f32 * STEP * line + moves.pages as f32 * page;
            if moves.end > 0 || is_chosen {
                sight = history.newest();
            } else if moves.end < 0 {
                sight = history.sight(0, 0.0);
            } else if by != 0.0 {
                sight = history.sight(sight.first, sight.hidden + by);
            }

            reading.drag = reading.drag.filter(|_| moves.response.is_held);
            if let (true, Some([from, to])) = (moves.response.is_held, drag)
                && let Some(bar) = bar(&history, sight, area)
            {
                let is_on_bar = from.x >= area.max.x - BAR - GAP / 2.0;
                if reading.drag.is_none() && is_on_bar {
                    let grip = from.y - bar.rect.min.y;
                    let height = bar.rect.size().y;
                    let is_taken = (0.0..=height).contains(&grip);
                    reading.drag = Some(Drag {
                        grip: if is_taken { grip } else { height / 2.0 },
                        y: if is_taken { from.y } else { f32::NAN },
                    });
                }
                if let Some(drag) = &mut reading.drag
                    && drag.y != to.y
                {
                    drag.y = to.y;
                    let share = (to.y - drag.grip - area.min.y) / bar.way.max(1.0);
                    sight = match share >= 1.0 {
                        true => history.newest(),
                        false => {
                            let (row, hidden) = history.row_at(share.max(0.0) * bar.hidden);
                            history.sight(row, hidden)
                        }
                    };
                }
            }
        }
        if can_move {
            history.measure_ahead();
        }

        // The last one that is whole, or all of them at the newest.
        if let (true, Some(last)) = (sight.is_newest, rows.last()) {
            reading.unseen = last.number + 1;
        }
        let mut bottom = -sight.hidden;
        for (i, row) in rows.iter().enumerate().skip(sight.first) {
            bottom += history.height(i);
            if bottom - history.gap(i) > view + 0.5 {
                break;
            }
            reading.unseen = reading.unseen.max(row.number + 1);
        }
        let bar = bar(&history, sight, area);
        reading.at = (!sight.is_newest).then(|| (rows[sight.first].number, sight.hidden));

        let mut top = area.min.y - sight.hidden;
        for row in &rows[sight.first..] {
            if top >= area.max.y {
                break;
            }
            let corner = vec2(area.min.x, top);
            // Nobody knows yet how tall one was before a font changed.
            let height = self.message(messages, &shape, row.heard, Some((corner, area, heard.now)));
            reading.heights.insert(row.number, height);
            top += height + messages.gap;
        }

        let focused = self.look(part, State::Focused);
        let accent = focused.border.or(focused.fill);
        let accent = accent.unwrap_or(focused.text.color);
        let is_focused = moves.response.is_focused;
        if let Some(bar) = bar {
            let color = match is_focused || reading.drag.is_some() {
                true => accent,
                false => with_share(look.text.color, 0.35),
            };
            self.ui.fill_round(bar.rect, BAR / 2.0, color);
        }
        if is_focused {
            self.ui.frame_round(rect, look.corner, 1.0, accent);
        }
        if !sight.is_newest {
            let count = new(reading.unseen);
            let (button, text) = self.newest_button(messages, &look.text, area, count);
            let is_there = moves.pointer.is_some_and(|at| contains(button, at));
            let state = if is_there {
                State::Held
            } else {
                State::Focused
            };
            // With the box that other buttons of the menu have, so that its text can be read.
            let look = part.style.look(self.style, true, state, self.ui);
            let radius = button.size().y / 2.0;
            // Also where its color lets something shine through, the texts behind it don't.
            self.ui.fill_round(button, radius, [0, 0, 0, 255]);
            if let Some(fill) = look.fill {
                self.ui.fill_round(button, radius, fill);
            }
            let middle = vec2(button.min.x + ARROW, button.min.y + radius);
            for side in [-1.0, 1.0] {
                let from = middle + vec2(side * 4.0, -2.0);
                let to = middle + vec2(0.0, 2.0);
                self.ui.line(from, to, 1.5, look.text.color);
            }
            let style = TextStyle {
                color: look.text.color,
                ..at_start(&small(&look.text))
            };
            let mut place = button;
            place.min.x = middle.x + ARROW / 2.0 + GAP / 2.0;
            self.middle_text(place, &text, &style);
        }
        reading.shape = Some(shape);
        self.kept.readings.insert(id.into(), reading);
    }

    fn shape(&mut self, messages: &Messages, text: &TextStyle, width: f32) -> Shape {
        let context = self.context;
        let text = at_start(text);
        let bold = TextStyle {
            face: Face::BOLD,
            ..text
        };
        let quiet = TextStyle {
            color: with_share(text.color, 0.6),
            ..text
        };
        let label = small(&bold);
        let labels = messages.channels.iter().map(|shown| {
            let label_text = untrusted(&context.translate(shown.label.as_ref()?), MAX_LABEL);
            let label_text = self.shortened(&label_text, &label, width / 3.0);
            let size = self.ui.measure(&label_text, &label, f32::INFINITY);
            Some((label_text, size.x + 2.0 * AROUND_LABEL))
        });
        let labels = labels.collect();
        let time = messages.time.as_ref().map(|time| {
            let time = context.translate(time).into_owned();
            // So much space that nothing moves while the minutes pass.
            let longest = untrusted(&Messages::with_count(&time, 888), MAX_LABEL);
            let size = self.ui.measure(&longest, &small(&text), f32::INFINITY);
            (time, size.x.min(width / 3.0))
        });
        Shape {
            scale: self.ui.scale(),
            width,
            text,
            name: self.written(&messages.names, bold),
            game: self.written(&messages.game, quiet),
            labels,
            time,
            boxed: match messages.own {
                Some(Own { fill: Some(_), .. }) => own_number(context),
                _ => None,
            },
        }
    }

    fn written(&self, writing: &Writing, usual: TextStyle) -> TextStyle {
        let font = writing.font.as_ref();
        TextStyle {
            size: writing.size.map_or(usual.size, |n| n.0 as f32),
            color: writing.color.map_or(usual.color, |color| color.0),
            face: font.map_or(usual.face, |font| face(Some(font), self.ui)),
            ..usual
        }
    }

    /// Measures a message, and draws it if it gets its corner, all of what can be seen, and
    /// the time. Returns how tall it is. Another text below it, such as a translation, would
    /// belong here.
    fn message(
        &mut self,
        messages: &Messages,
        shape: &Shape,
        heard: &HeardText,
        place: Option<(Vec2, Rect, Duration)>,
    ) -> f32 {
        let text = untrusted(heard.text.as_str(), TalkText::MAX_BYTES);
        // All of it begins where its text does, also the name in front of an Arabic one.
        let is_right = starts_right(heard.text.as_str());
        let mark = if is_right { FROM_RIGHT } else { FROM_LEFT };
        let channel = messages.channel(heard);
        let color = channel.and_then(|channel| messages.channels[channel].color);
        let label = channel.and_then(|channel| shape.labels[channel].as_ref());
        let from = heard.from.as_ref().map(|(number, _)| *number);
        let own = messages
            .own
            .filter(|_| from.is_some() && from == own_number(self.context));
        let fill = own.and_then(|own| own.fill).filter(|_| from == shape.boxed);
        let around = fill.map_or(0.0, |_| AROUND_BOXED);
        let width = (shape.width - 2.0 * around).max(1.0);
        // The color for their own messages first, then that of the player, then that of
        // the channel.
        let named = from.and_then(|number| messages.name_color(number));
        let name_color = own.and_then(|own| own.color).or(named).or(color);
        let name_style = TextStyle {
            color: name_color.map_or(shape.name.color, |Color(color)| color),
            ..shape.name
        };
        let text_style = match heard.from {
            Some(_) => shape.text,
            None => shape.game,
        };

        let before = label.map_or(0.0, |(_, width)| width + GAP);
        let after = shape.time.as_ref().map_or(0.0, |(_, width)| width + GAP);
        let head = (width - before - after).max(1.0);
        let part = |text, style| ui::Part { text, style };
        let name = heard.from.as_ref().map(|(_, name)| {
            let name = untrusted(name.as_str(), MAX_LABEL);
            match messages.names_above {
                true => self.shortened(&name, &name_style, head),
                false => name,
            }
        });
        // The first line can be higher, so that what is beside it has to know both.
        let line = self.line_height("", &text_style, 1.0);
        let name_line = self.line_height("", &name_style, 1.0);
        let (first, below, line) = match &name {
            Some(name) if messages.names_above => {
                let name = vec![part(mark, name_style), part(name, name_style)];
                let text = [part(mark, text_style), part(&text, text_style)];
                (name, Some(text), name_line)
            }
            Some(name) => {
                let parts = vec![
                    part(mark, text_style),
                    part(name, name_style),
                    part("  ", text_style),
                    part(&text, text_style),
                ];
                (parts, None, line.max(name_line))
            }
            None => {
                let parts = vec![part(mark, text_style), part(&text, text_style)];
                (parts, None, line)
            }
        };
        let first_height = self.ui.measure_parts(&first, head).y;
        let below_height = match &below {
            Some(below) => self.ui.measure_parts(below, width).y,
            None => 0.0,
        };
        let height = first_height + below_height + 2.0 * around;
        let Some((corner, seen, now)) = place else {
            return height;
        };

        let whole = Rect::new(corner, vec2(shape.width, height));
        let corner = corner + around;
        let (left, label_x, time_x) = match is_right {
            false => (before, 0.0, 1.0),
            true => (after, 1.0, 0.0),
        };
        let top = Rect::new(corner, vec2(width, line));
        let first_area = Rect::new(corner + vec2(left, 0.0), vec2(head, first_height));
        let rest = Rect::new(corner + vec2(0.0, first_height), vec2(width, below_height));
        let small_style = small(&shape.text);
        let label_style = TextStyle {
            face: Face::BOLD,
            color: color.map_or(shape.text.color, |Color(color)| color),
            ..small_style
        };
        let small_line = self.line_height("", &small_style, 1.0);
        let minutes = now.saturating_sub(heard.at).as_secs() / 60;
        self.ui.clip(seen, |ui| {
            ui.clip(whole, |ui| {
                if let Some(Color(fill)) = fill {
                    ui.fill_round(whole, AROUND_BOXED, fill);
                }
                ui.parts(first_area, &first);
                if let Some(below) = &below {
                    ui.parts(rest, below);
                }
                if let Some((label, width)) = label {
                    let size = vec2(*width, (small_line + 2.0).min(line));
                    let back = top.place(vec2(label_x, 0.5), size);
                    let fill = with_share(label_style.color, 0.2);
                    ui.fill_round(back, 4.0, fill);
                    let size = vec2(*width - 2.0 * AROUND_LABEL, small_line);
                    let place = back.place(vec2(0.5, 0.5), size);
                    ui.text(place, label, &label_style);
                }
                if let Some((time, width)) = shape.time.as_ref().filter(|_| minutes > 0) {
                    let time = untrusted(&Messages::with_count(time, minutes), MAX_LABEL);
                    let style = TextStyle {
                        color: with_share(shape.text.color, 0.45),
                        ..small_style
                    };
                    let size = ui.measure(&time, &style, f32::INFINITY);
                    let size = vec2(size.x.min(*width), small_line);
                    let place = top.place(vec2(time_x, 0.5), size);
                    ui.text(Rect::new(place.min, Vec2::INFINITY), &time, &style);
                }
            });
        });
        height
    }

    /// Where the button back to the newest message is, and its text.
    fn newest_button(
        &mut self,
        messages: &Messages,
        text: &TextStyle,
        area: Rect,
        new: usize,
    ) -> (Rect, String) {
        let style = small(text);
        let shown = match new {
            0 => String::new(),
            _ => Messages::with_count(&self.context.translate(&messages.new), new as u64),
        };
        let shown = untrusted(&shown, MAX_LABEL);
        let mut width = 2.0 * ARROW;
        if new > 0 {
            width += self.ui.measure(&shown, &style, f32::INFINITY).x + GAP;
        }
        let height = self.line_height("", &style, 1.0) + 8.0;
        let size = vec2(width, height).min(area.size());
        (area.place(vec2(0.5, 1.0), size), shown)
    }
}

/// `None` until the game knows it.
fn own_number(context: &dyn Context) -> Option<u32> {
    let mut players = context.players().iter();
    players.find(|player| player.is_you).map(|own| own.number)
}

/// From the edge of the button to the middle of its arrow.
const ARROW: f32 = 13.0;

fn bar(history: &History, sight: Sight, area: Rect) -> Option<Bar> {
    let whole = history.tall(0..history.rows.len());
    let view = history.view;
    let hidden = whole - view;
    if hidden <= 0.5 {
        return None;
    }
    let height = (view * view / whole).max(SHORTEST_BAR).min(view);
    let way = view - height;
    let share = match sight.is_newest {
        true => 1.0,
        false => (history.tall(0..sight.first) + sight.hidden) / hidden,
    };
    let corner = vec2(area.max.x - BAR, area.min.y + way * share.clamp(0.0, 1.0));
    Some(Bar {
        rect: Rect::new(corner, vec2(BAR, height)),
        way,
        hidden,
    })
}

fn contains(rect: Rect, at: Vec2) -> bool {
    at.cmpge(rect.min).all() && at.cmplt(rect.max).all()
}

fn with_share([r, g, b, a]: ui::Color, share: f32) -> ui::Color {
    [r, g, b, (f32::from(a) * share).round() as u8]
}
