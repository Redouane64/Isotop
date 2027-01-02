// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

mod messages;
mod players;
mod servers;
mod table;

use std::collections::BTreeMap;

use glam::{Vec2, vec2};
use requests::Request;
use ui::{Align, Color, Rect, Response, TextStyle, Ui, untrusted};
use world::TalkText;

use crate::file::{Background, Kind, Menu, Panel, Part, Question, Step};
use crate::style::{self, Look, State, StyleFile};
use messages::Reading;

use crate::{Context, Did, Picture, Save, Setting, Value};

/// Between the name of a setting and its value, and between a picture and its text.
const GAP: f32 = 8.0;
/// The small texts of a saved game, compared with its name.
const SMALL: f32 = 0.75;
/// Characters of a text that can come from a stranger.
const MAX_LABEL: usize = 100;
const BAR: f32 = 4.0;

/// What parts remember while their menu is open, by their ids.
#[derive(Default)]
pub struct Kept {
    /// What is in the fields to type in.
    typed: BTreeMap<String, String>,
    /// Where someone is in each history of messages.
    readings: BTreeMap<String, Reading>,
}

/// What a button does, and the question before it.
pub struct Run {
    pub does: Vec<Request>,
    pub question: Option<Question>,
}

pub struct Painter<'a> {
    ui: &'a mut Ui,
    context: &'a dyn Context,
    background: Option<&'a Background>,
    /// Of the whole menu.
    style: &'a StyleFile,
    screen: Rect,
    kept: &'a mut Kept,
    /// People can use what is drawn. It is not while a question lies above.
    pub is_live: bool,
    pub did: Vec<Did>,
    pub run: Option<Run>,
    /// Something was chosen or changed.
    pub chose: bool,
}

impl<'a> Painter<'a> {
    pub fn new(
        ui: &'a mut Ui,
        context: &'a dyn Context,
        menu: &'a Menu,
        screen: Rect,
        kept: &'a mut Kept,
    ) -> Self {
        Self {
            ui,
            context,
            background: menu.background.as_ref(),
            style: menu.style.as_ref().unwrap_or(&style::PLAIN),
            screen,
            kept,
            is_live: true,
            did: Vec::new(),
            run: None,
            chose: false,
        }
    }

    /// The picture keeps its shape and covers the whole screen. The color lies behind it.
    pub fn background(&mut self) {
        let Some(background) = self.background else {
            return;
        };
        if let Some(color) = background.color {
            self.ui.fill(self.screen, color.0);
        }
        let name = background.picture.as_deref();
        if let Some(picture) = name.and_then(|name| self.context.picture(name)) {
            let size = shape(picture);
            let scale = (self.screen.size() / size).max_element();
            let rect = self.screen.place(Vec2::splat(0.5), size * scale);
            self.ui.image(rect, picture.texture, [255; 4]);
        }
    }

    pub fn panel(&mut self, panel: &Panel, offset: &mut f32, ids: &str) {
        let context = self.context;
        if panel.when.as_ref().is_some_and(|when| !when.holds(context)) {
            return;
        }
        let units = |n: Option<u32>, usual: f32| n.map_or(usual, |n| n as f32);
        let gap = units(panel.gap.map(|n| n.0), 8.0);
        let padding = units(panel.padding.map(|n| n.0), 12.0);
        let columns = panel.columns.map_or(1, |n| n.0 as usize);

        let at = panel.at.shares();
        let is_middle = at.cmpeq(Vec2::splat(0.5));
        let margin = match panel.margin {
            Some([x, y]) => vec2(x.0, y.0),
            None => Vec2::select(is_middle, Vec2::ZERO, Vec2::splat(16.0)),
        };
        let beside = Vec2::select(is_middle, Vec2::ZERO, margin.max(Vec2::ZERO));
        // At least a little, whatever the file says.
        let most = (self.screen.size() - 2.0 * beside).max(Vec2::splat(40.0));
        let width = units(panel.width.map(|n| n.0), 240.0).min(most.x);
        let padding = padding.min(width / 4.0);
        let inner = width - 2.0 * padding;
        let gaps = gap * (columns - 1) as f32;
        let shares = match &panel.column_widths {
            Some(widths) => widths.0.iter().map(|n| n.0 as f32).collect(),
            None => vec![1.0; columns],
        };
        let all: f32 = shares.iter().sum();
        let widths = shares
            .iter()
            .map(|share| ((inner - gaps) * share / all).max(1.0));
        let widths: Vec<f32> = widths.collect();

        let is_shown = |part: &Part| part.when.as_ref().is_none_or(|when| when.holds(context));
        let parts = panel.parts.0.iter().map(|part| part.get_ref()).enumerate();
        let parts: Vec<_> = parts.filter(|(_, part)| is_shown(part)).collect();
        let mut rows = Vec::new();
        for row in parts.chunks(columns) {
            let heights = row.iter().zip(&widths);
            let heights = heights.map(|((_, part), width)| self.height(part, *width));
            rows.push((row, heights.fold(0.0, f32::max)));
        }
        let content = rows.iter().map(|(_, height)| height).sum::<f32>()
            + gap * rows.len().saturating_sub(1) as f32;
        let height = units(panel.height.map(|n| n.0), content + 2.0 * padding).min(most.y);

        let size = vec2(width, height);
        let away = Vec2::select(at.cmpeq(Vec2::ONE), -margin, margin);
        let place = self.screen.place(at, size);
        let corner = (place.min + away)
            .min(self.screen.max - size)
            .max(self.screen.min);
        let rect = Rect::new(corner, size);
        let corner = units(panel.corner.map(|n| n.0), 0.0);
        if let Some(fill) = panel.fill {
            self.ui.fill_round(rect, corner, fill.0);
        }
        if let Some(border) = panel.border {
            self.ui.frame_round(rect, corner, 1.0, border.0);
        }

        let area = Rect {
            min: rect.min + padding,
            max: rect.max - padding,
        };
        // The interface lends itself to what is drawn in the area.
        let Self {
            context,
            background,
            style,
            screen,
            is_live,
            ..
        } = *self;
        let (did, run, chose) = (&mut self.did, &mut self.run, &mut self.chose);
        let kept = &mut *self.kept;
        let draw = |ui: &mut Ui, whole: Rect| {
            let mut painter = Painter {
                ui,
                context,
                background,
                style,
                screen,
                kept,
                is_live,
                did: Vec::new(),
                run: None,
                chose: false,
            };
            let mut top = whole.min.y;
            for (row, height) in rows {
                let mut left = whole.min.x;
                for ((number, part), width) in row.iter().zip(&widths) {
                    let cell = Rect::new(vec2(left, top), vec2(*width, height));
                    painter.part(part, cell, &part_id(ids, *number));
                    left += width + gap;
                }
                top += height + gap;
            }
            did.append(&mut painter.did);
            *run = run.take().or(painter.run);
            *chose |= painter.chose;
        };
        if is_live {
            self.ui.scroll(area, content, offset, draw);
        } else {
            // The wheel and the keys are for the question.
            let top = area.min - vec2(0.0, *offset);
            let whole = Rect::new(top, vec2(inner, content));
            self.ui.clip(area, |ui| draw(ui, whole));
        }
        self.scroll_bar(area, content, *offset, padding);
    }

    /// Shows that there is more, and where the person is.
    fn scroll_bar(&mut self, area: Rect, content: f32, offset: f32, padding: f32) {
        let height = area.size().y;
        if content <= height + 0.5 {
            return;
        }
        let [r, g, b, a] = self
            .style
            .look(self.style, false, State::Normal, self.ui)
            .text
            .color;
        let share = height / content;
        let left = area.max.x + (padding - BAR).max(0.0) / 2.0;
        let corner = vec2(left, area.min.y + offset * share);
        let bar = Rect::new(corner, vec2(BAR, height * share));
        self.ui.fill(bar, [r, g, b, a / 2]);
    }

    fn look(&self, part: &Part, state: State) -> Look {
        let is_box = !matches!(
            part.kind,
            Kind::Text(_) | Kind::Picture { .. } | Kind::Space(_) | Kind::Messages(_)
        );
        part.style.look(self.style, is_box, state, self.ui)
    }

    fn height(&mut self, part: &Part, width: f32) -> f32 {
        let look = self.look(part, State::Normal);
        let padding = 2.0 * look.padding;
        let inner = (width - padding).max(1.0);
        let context = self.context;
        match &part.kind {
            Kind::Text(text) => {
                let around = 2.0 * padding_of_text(&look);
                self.text_height(text, &look, (width - around).max(1.0)) + around
            }
            Kind::Picture { name, height } => height.unwrap_or_else(|| {
                let picture = context.picture(name).map(shape);
                picture.map_or(0.0, |size| (width * size.y / size.x).min(1000.0))
            }),
            Kind::Space(height) | Kind::Progress(height) => *height,
            Kind::Button { text, .. } => self.text_height(text, &look, inner) + padding,
            Kind::Setting { text, .. } => self.text_height(text, &look, halves(inner).0) + padding,
            Kind::Key {
                text,
                action,
                waiting,
            } => {
                let (label, key) = self.key(text.as_deref(), action, waiting);
                let (left, right) = halves(inner);
                let height = self.line_height(&label, &look.text, left);
                height.max(self.line_height(&key, &look.text, right)) + padding
            }
            Kind::Saves { empty, .. } => match (context.saves().len(), empty) {
                (0, None) => 0.0,
                (0, Some(text)) => self.text_height(text, &look, inner) + padding,
                (count, _) => {
                    let row = self.save_height(&look);
                    count as f32 * row + (count - 1) as f32
                }
            },
            // One line, however long the hint is.
            Kind::Say { .. } | Kind::Address(_) => self.line_height("", &look.text, 1.0) + padding,
            Kind::Messages(messages) => messages.height,
            Kind::Players(players) => self.players_height(players, &look, inner),
            Kind::Servers(servers) => self.servers_height(servers, &look, inner),
        }
    }

    fn text_height(&mut self, text: &str, look: &Look, width: f32) -> f32 {
        let text = self.context.translate(text);
        self.line_height(&text, &look.text, width)
    }

    fn line_height(&mut self, text: &str, style: &TextStyle, width: f32) -> f32 {
        self.ui.measure(text, style, width).y
    }

    fn save_height(&mut self, look: &Look) -> f32 {
        let small = small(&look.text);
        self.line_height("", &look.text, 1.0)
            + self.line_height("", &small, 1.0)
            + 2.0 * look.padding
    }

    fn part(&mut self, part: &Part, rect: Rect, id: &str) {
        let context = self.context;
        match &part.kind {
            Kind::Space(_) => {}
            Kind::Text(text) => {
                let look = self.look(part, State::Normal);
                self.box_of(rect, &look);
                let area = rect.shrink(padding_of_text(&look));
                self.ui.text(area, &context.translate(text), &look.text);
            }
            Kind::Picture { name, .. } => {
                let look = self.look(part, State::Normal);
                self.box_of(rect, &look);
                if let Some(picture) = context.picture(name) {
                    self.picture(rect, picture, look.text.align);
                }
            }
            Kind::Progress(_) => {
                let look = self.look(part, State::Normal);
                self.box_of(rect, &look);
                self.bar(rect, context.loading().into(), look.text.color);
            }
            Kind::Button {
                text,
                does,
                question,
            } => {
                let (response, look) = self.choosable(part, rect, id, is_enabled(part, context));
                let text = context.translate(text);
                self.middle_text(rect.shrink(look.padding), &text, &look.text);
                if response.is_chosen {
                    self.run(does.clone(), question);
                }
            }
            Kind::Setting { text, name } => {
                let Some(setting) = context.setting(name) else {
                    let (_, look) = self.choosable(part, rect, id, false);
                    let (left, _) = split(rect, &look);
                    self.middle_text(left, &context.translate(text), &at_start(&look.text));
                    return;
                };
                if let Some(value) = self.setting(part, rect, id, text, setting) {
                    let setting = name.clone();
                    self.did.push(Did::Changed { setting, value });
                }
            }
            Kind::Key {
                text,
                action,
                waiting,
            } => {
                let is_known = context.action(action).is_some();
                let is_enabled = is_known && is_enabled(part, context);
                let (response, look) = self.choosable(part, rect, id, is_enabled);
                let (left, right) = split(rect, &look);
                let (label, key) = self.key(text.as_deref(), action, waiting);
                self.middle_text(left, &label, &at_start(&look.text));
                self.middle_text(right, &key, &at_end(&look.text));
                if response.is_chosen {
                    self.chose = true;
                    self.did.push(Did::ChangeKey(action.clone()));
                }
            }
            Kind::Saves {
                does,
                question,
                empty,
            } => self.saves(part, rect, id, (does, question), empty.as_deref()),
            Kind::Say {
                channel,
                text,
                does,
            } => {
                let most = TalkText::MAX_BYTES;
                self.field(part, rect, id, text.as_deref(), most, |painter, typed| {
                    let text = TalkText::new(&std::mem::take(typed));
                    if text.is_some() {
                        // They want to see it arrive.
                        let readings = painter.kept.readings.values_mut();
                        readings.for_each(Reading::go_to_newest);
                    }
                    painter.did.extend(text.map(|text| Did::Said {
                        channel: channel.clone(),
                        text,
                    }));
                    painter.run(does.clone(), &None);
                });
            }
            Kind::Address(text) => {
                let most = Request::MAX_ADDRESS;
                self.field(part, rect, id, text.as_deref(), most, |painter, typed| {
                    let address = typed.trim();
                    if address.is_empty() {
                        return;
                    }
                    match format!("join {address}").parse() {
                        Ok(request) => {
                            typed.clear();
                            painter.run(vec![request], &None);
                        }
                        // The text stays, so that people can correct it.
                        Err(_) => painter.did.push(Did::WrongAddress),
                    }
                });
            }
            Kind::Messages(messages) => self.messages(part, messages, rect, id),
            Kind::Servers(servers) => self.servers(part, servers, rect, id),
            Kind::Players(players) => self.players(part, players, rect, id),
        }
    }

    /// A line to type in, with at most so many bytes and a hint while it is empty. `enter`
    /// gets the text when someone presses Enter, and leaves what stays in the field.
    fn field(
        &mut self,
        part: &Part,
        rect: Rect,
        id: &str,
        hint: Option<&str>,
        most: usize,
        enter: impl FnOnce(&mut Self, &mut String),
    ) {
        let context = self.context;
        let is_enabled = is_enabled(part, context);
        let is_live = is_enabled && self.is_live;
        let mut typed = self.kept.typed.remove(id).unwrap_or_default();
        let response = match is_live {
            true => self.ui.interact_short_text(id, rect, &mut typed, most),
            false => Response::default(),
        };
        if response.is_chosen {
            enter(self, &mut typed);
        }
        let look = self.choosable_box(part, rect, response, is_enabled);
        let area = rect.shrink(look.padding);
        let style = at_start(&look.text);
        let is_empty = typed.is_empty() && !(response.is_focused && self.ui.is_composing());
        if let Some(hint) = hint.filter(|_| is_empty) {
            let [r, g, b, a] = style.color;
            let color = [r, g, b, a / 2];
            let hint = context.translate(hint);
            self.middle_text(area, &hint, &TextStyle { color, ..style });
        }
        match is_live {
            true => self.ui.edited_text(id, area, &typed, &style),
            false => self.middle_text(area, &typed, &style),
        }
        if !typed.is_empty() {
            self.kept.typed.insert(id.into(), typed);
        }
    }

    fn run(&mut self, does: Vec<Request>, question: &Option<Question>) {
        self.chose = true;
        self.run = Some(Run {
            does,
            question: question.clone(),
        });
    }

    /// The name of an action and its key.
    fn key(&self, text: Option<&str>, action: &str, waiting: &str) -> (String, String) {
        let context = self.context;
        let known = context.action(action);
        let label = text.or(known.as_ref().map(|action| action.label.as_str()));
        let label = context.translate(label.unwrap_or(action)).into_owned();
        let key = match context.waiting_action() == Some(action) {
            true => context.translate(waiting).into_owned(),
            false => known.map_or_else(String::new, |action| action.key),
        };
        (label, key)
    }

    /// Draws the box of something that people choose, and says what they did with it.
    fn choosable(
        &mut self,
        part: &Part,
        rect: Rect,
        id: &str,
        is_enabled: bool,
    ) -> (Response, Look) {
        let response = match is_enabled && self.is_live {
            true => self.ui.interact(id, rect),
            false => Response::default(),
        };
        (
            response,
            self.choosable_box(part, rect, response, is_enabled),
        )
    }

    fn choosable_box(
        &mut self,
        part: &Part,
        rect: Rect,
        response: Response,
        is_enabled: bool,
    ) -> Look {
        let state = match response {
            _ if !is_enabled => State::Disabled,
            Response { is_held: true, .. } => State::Held,
            Response {
                is_focused: true, ..
            } => State::Focused,
            _ => State::Normal,
        };
        let look = self.look(part, state);
        self.box_of(rect, &look);
        look
    }

    /// Returns another value if the person chose one.
    fn setting(
        &mut self,
        part: &Part,
        rect: Rect,
        id: &str,
        text: &str,
        setting: Setting,
    ) -> Option<Value> {
        let is_enabled = is_enabled(part, self.context);
        let is_live = is_enabled && self.is_live;
        let label = self.context.translate(text);
        let (response, steps, typed) = match &setting {
            _ if !is_live => (Response::default(), 0, None),
            Setting::Switch(_) => (self.ui.interact(id, rect), 0, None),
            Setting::Number { .. } | Setting::Choice { .. } => {
                let (response, steps) = self.ui.interact_steps(id, rect);
                (response, steps, None)
            }
            Setting::Text { value, max_chars } => {
                let mut typed = value.clone();
                let response = self.ui.interact_text(id, rect, &mut typed, *max_chars);
                (response, 0, Some(typed).filter(|typed| typed != value))
            }
        };
        let look = self.choosable_box(part, rect, response, is_enabled);
        let (left, right) = split(rect, &look);
        self.middle_text(left, &label, &at_start(&look.text));
        let color = look.text.color;

        match setting {
            Setting::Switch(is_on) => {
                let is_on = is_on != response.is_chosen;
                let size = look.text.size.min(right.size().min_element());
                let square = right.place(vec2(1.0, 0.5), Vec2::splat(size));
                self.ui.frame(square, 1.0, color);
                if is_on {
                    self.ui.fill(square.shrink(3.0), color);
                }
                self.chose |= response.is_chosen;
                response.is_chosen.then_some(Value::Switch(is_on))
            }
            Setting::Number {
                value,
                min,
                max,
                step,
            } => {
                let digits = digits(step);
                let widest = [min, max].map(|n| {
                    let text = format!("{n:.digits$}");
                    self.ui.measure(&text, &look.text, f32::INFINITY).x
                });
                let number = widest[0].max(widest[1]).min(right.size().x);
                let bar = Rect {
                    min: right.min,
                    max: vec2(right.max.x - number - GAP, right.max.y),
                };
                let mut new = value;
                if steps != 0 {
                    self.chose = true;
                    new = on_step(value + f64::from(steps) * step, min, max, step);
                }
                let is_used = response.is_held || response.is_chosen;
                if let Some([from, to]) = self.ui.drag()
                    && is_used
                    && (bar.min.x - GAP..=bar.max.x + GAP).contains(&from.x)
                    && bar.size().x > 0.0
                {
                    let share = ((to.x - bar.min.x) / bar.size().x).clamp(0.0, 1.0);
                    new = on_step(min + f64::from(share) * (max - min), min, max, step);
                }
                let share = ((new - min) / (max - min)).clamp(0.0, 1.0);
                let track = bar.place(vec2(0.0, 0.5), vec2(bar.size().x.max(0.0), BAR));
                let [r, g, b, a] = color;
                self.ui.fill(track, [r, g, b, a / 4]);
                self.bar(track, share, color);
                self.middle_text(right, &format!("{new:.digits$}"), &at_end(&look.text));
                (new != value).then_some(Value::Number(new))
            }
            Setting::Choice { value, choices } => {
                let at = choices.iter().position(|(choice, _)| *choice == value);
                let last = choices.len().checked_sub(1)?;
                let new = match at {
                    // With the mouse alone, all of them must be in reach.
                    Some(at) if response.is_chosen => (at + 1) % choices.len(),
                    Some(at) => at.saturating_add_signed(steps as isize).min(last),
                    None if response.is_chosen || steps != 0 => 0,
                    None => {
                        self.middle_text(right, &value, &at_end(&look.text));
                        return None;
                    }
                };
                let shown = self.context.translate(&choices[new].1);
                self.middle_text(right, &shown, &at_end(&look.text));
                let is_new = at != Some(new);
                self.chose |= is_new;
                is_new.then(|| Value::Text(choices[new].0.clone()))
            }
            Setting::Text { value, .. } => {
                let shown = typed.as_ref().unwrap_or(&value);
                let style = at_start(&look.text);
                let [r, g, b, a] = color;
                let line = Rect::new(vec2(right.min.x, right.max.y), vec2(right.size().x, 1.0));
                self.ui.fill(line, [r, g, b, a / 2]);
                match is_live {
                    true => self.ui.edited_text(id, right, shown, &style),
                    false => self.middle_text(right, shown, &style),
                }
                typed.map(Value::Text)
            }
        }
    }

    fn saves(
        &mut self,
        part: &Part,
        rect: Rect,
        id: &str,
        (does, question): (&[Step], &Option<Question>),
        empty: Option<&str>,
    ) {
        let saves = self.context.saves();
        if saves.is_empty() {
            if let Some(text) = empty {
                let look = self.choosable_box(part, rect, Response::default(), false);
                let text = self.context.translate(text);
                self.middle_text(rect.shrink(look.padding), &text, &look.text);
            }
            return;
        }
        let has_pictures = saves.iter().any(|save| save.picture.is_some());
        let look = self.look(part, State::Normal);
        let height = self.save_height(&look);
        let mut rest = rect;
        for save in saves {
            let row = rest.cut_top(height);
            rest.min.y += 1.0;
            let id = save_id(id, save);
            let is_enabled = is_enabled(part, self.context);
            let (response, look) = self.choosable(part, row, &id, is_enabled);
            self.save(row, save, &look, has_pictures);
            if response.is_chosen {
                let does = does.iter().map(|step| step.for_save(&save.name));
                self.run(does.collect(), question);
            }
        }
    }

    fn save(&mut self, row: Rect, save: &Save, look: &Look, has_pictures: bool) {
        let mut area = row.shrink(look.padding);
        if has_pictures {
            let height = row.size().y;
            // Pictures of the game are as wide as most screens.
            let frame = Rect::new(row.min, vec2(height * 16.0 / 9.0, height));
            if let Some(picture) = save.picture {
                self.picture(frame, picture, Align::Center);
            }
            area.min.x = frame.max.x + GAP;
        }
        let style = at_start(&look.text);
        let first = area.cut_top(self.line_height("", &style, 1.0));
        let label = untrusted(&save.label, MAX_LABEL);
        let context = self.context;
        let time = (save.time).translated(&|text| context.translate(text).into());
        let details = format!(
            "{} · {}",
            untrusted(&time, MAX_LABEL),
            untrusted(&save.map, MAX_LABEL)
        );
        self.middle_text(first, &label, &style);
        self.middle_text(area, &details, &small(&style));
    }

    fn box_of(&mut self, rect: Rect, look: &Look) {
        if let Some(fill) = look.fill {
            self.ui.fill_round(rect, look.corner, fill);
        }
        if let Some(border) = look.border {
            self.ui.frame_round(rect, look.corner, 1.0, border);
        }
    }

    /// As large as fits, in its own shape.
    fn picture(&mut self, rect: Rect, picture: Picture, align: Align) {
        let size = shape(picture);
        let size = size * (rect.size() / size).min_element();
        let across = match align {
            Align::Start => 0.0,
            Align::Center => 0.5,
            Align::End => 1.0,
        };
        let rect = rect.place(vec2(across, 0.5), size);
        self.ui.image(rect, picture.texture, [255; 4]);
    }

    fn bar(&mut self, rect: Rect, share: f64, color: Color) {
        let width = rect.size().x * share.clamp(0.0, 1.0) as f32;
        let part = Rect::new(rect.min, vec2(width, rect.size().y));
        self.ui.fill(part, color);
    }

    /// Halfway between the top and the bottom. It shrinks if there is no space for it.
    fn middle_text(&mut self, area: Rect, text: &str, style: &TextStyle) {
        let width = area.size().x.max(1.0);
        let style = &self.ui.fit(vec2(width, area.size().y), text, style);
        let height = self.line_height(text, style, width);
        let place = area.place(vec2(0.0, 0.5), vec2(width, height));
        self.ui.clip(area, |ui| ui.text(place, text, style));
    }
}

/// Of a part, from that of its panel.
pub fn part_id(panel: &str, number: usize) -> String {
    format!("{panel} {number}")
}

/// By name, so that the focus stays on it when the list changes.
pub fn save_id(part: &str, save: &Save) -> String {
    format!("{part} {}", &*save.name)
}

pub fn is_enabled(part: &Part, context: &dyn Context) -> bool {
    part.enabled_when
        .as_ref()
        .is_none_or(|when| when.holds(context))
}

/// Without a box, a text starts where the panel does.
fn padding_of_text(look: &Look) -> f32 {
    match look.fill.or(look.border) {
        Some(_) => look.padding,
        None => 0.0,
    }
}

fn shape(picture: Picture) -> Vec2 {
    Vec2::from(picture.size.map(|side| side.max(1) as f32))
}

/// How wide the name and the value of a setting are.
fn halves(width: f32) -> (f32, f32) {
    let half = ((width - GAP) / 2.0).max(1.0);
    (half, half)
}

fn split(rect: Rect, look: &Look) -> (Rect, Rect) {
    let area = rect.shrink(look.padding);
    let (left, right) = halves(area.size().x);
    let height = area.size().y;
    (
        Rect::new(area.min, vec2(left, height)),
        Rect::new(vec2(area.max.x - right, area.min.y), vec2(right, height)),
    )
}

fn at_start(style: &TextStyle) -> TextStyle {
    TextStyle {
        align: Align::Start,
        ..*style
    }
}

fn at_end(style: &TextStyle) -> TextStyle {
    TextStyle {
        align: Align::End,
        ..*style
    }
}

fn small(style: &TextStyle) -> TextStyle {
    TextStyle {
        size: style.size * SMALL,
        ..*style
    }
}

/// Decimals that numbers with this step need, at most 3.
fn digits(step: f64) -> usize {
    let is_whole = |digits: &usize| {
        let n = step * 10_f64.powi(*digits as i32);
        (n - n.round()).abs() < 1e-6
    };
    (0..3).find(is_whole).unwrap_or(3)
}

/// The nearest value that steps from `min` reach. The ends are always in reach.
fn on_step(value: f64, min: f64, max: f64, step: f64) -> f64 {
    if value >= max {
        return max;
    }
    let steps = ((value - min) / step).round();
    // Without the tiny errors of adding many steps.
    let rounded = ((min + steps * step) * 1e6).round() / 1e6;
    rounded.max(min).min(max)
}
