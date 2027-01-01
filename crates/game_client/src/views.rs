// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What is written on top of the 3D view.

use crate::network::NetworkView;
use crate::performance::PerformanceView;
use crate::screens::MAX_MESSAGE;
use crate::session::Session;
use crate::text_blocks;
use controls::{Controls, Effect};
use glam::{Vec2, Vec3, vec2};
use measurements::Recorder;
use project::ShortName;
use settings::Settings;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;
use texts::{Text, Translation};
use ui::{Align, Color, Cross, Face, Rect, TextStyle, Ui};
use view_scripts::{Action, Form, HeldItem, Known, Pressed, Screen, Shape};
use world::{ScreenPlace, ScreenText};

/// How often the numbers change. Faster, nobody could read them.
pub(crate) const REFRESH: Duration = Duration::from_millis(250);
/// From texts to the edges of the screen, in units.
const MARGIN: f32 = 20.0;
/// From texts to the edges of the box behind them.
const PADDING: f32 = 6.0;
const BACK: Color = [0, 0, 0, 130];
/// What boxes of view scripts can fill, as a multiple of the screen.
const MAX_FILLED: f32 = 2.0;

/// While a map loads and the game has no menu for that.
pub const LOADING: &str = "Loading {percent}%";

/// Shows how much of a map is prepared, from 0 to 1.
pub fn loading(ui: &mut Ui, screen: Rect, share: f32, translation: &Translation) {
    let mut area = screen.place(vec2(0.5, 0.5), vec2(320.0, 40.0));
    let style = TextStyle {
        align: Align::Center,
        ..Default::default()
    };
    let text = Text::new(LOADING).with("percent", (share * 100.0) as u32);
    let text = text.translated(&|text| translation.translate(text).into());
    ui.text(area.cut_top(28.0), &text, &style);
    bar(ui, area, share);
}

fn bar(ui: &mut Ui, mut area: Rect, share: f32) {
    ui.fill(area, [48, 48, 48, 255]);
    area.max.x = area.min.x + area.size().x * share.clamp(0.0, 1.0);
    ui.fill(area, [217, 153, 51, 255]);
}

/// What the window shows while no game runs, such as a question or how far a download is.
pub struct Notice {
    /// They can name something that a stranger wrote.
    pub lines: Vec<Text>,
    /// From 0 to 1, for a bar below them.
    pub progress: Option<f32>,
    /// How many characters someone has typed of a secret, for a field below them.
    pub secret: Option<usize>,
}

/// Shows it in the middle of the screen, above everything else.
pub fn notice(ui: &mut Ui, screen: Rect, notice: &Notice, translation: &Translation) {
    const BAR: f32 = 12.0;
    const FIELD: f32 = 32.0;
    let style = TextStyle {
        align: Align::Center,
        ..Default::default()
    };
    let lines = notice.lines.iter().map(|line| {
        let line = line.translated(&|text| translation.translate(text).into());
        ui::untrusted(&line, MAX_MESSAGE)
    });
    let text = lines.collect::<Vec<_>>().join("\n");
    let width = (screen.size().x - 2.0 * MARGIN).clamp(1.0, 360.0);
    let mut size = ui.measure(&text, &style, width).with_x(width);
    if notice.progress.is_some() {
        size.y += PADDING + BAR;
    }
    if notice.secret.is_some() {
        size.y += PADDING + FIELD;
    }
    let mut area = screen.place(vec2(0.5, 0.5), size);
    panel(ui, area);
    ui.text(area, &text, &style);
    if let Some(typed) = notice.secret {
        let field = area.place(vec2(0.0, 1.0), vec2(width, FIELD));
        area.max.y = field.min.y - PADDING;
        secret(ui, field, typed);
    }
    if let Some(share) = notice.progress {
        bar(ui, area.place(vec2(0.0, 1.0), vec2(width, BAR)), share);
    }
}

/// A field with a dot for each character, and where the next one goes.
fn secret(ui: &mut Ui, field: Rect, typed: usize) {
    ui.fill(field, [48, 48, 48, 255]);
    let style = TextStyle::default();
    let inner = field.shrink(PADDING);
    let dots = "•".repeat(typed);
    let size = ui.measure(&dots, &style, f32::INFINITY);
    // The end stays in sight.
    let left = (inner.size().x - 2.0 - size.x).min(0.0);
    let line = inner.place(vec2(0.0, 0.5), vec2(inner.size().x, size.y));
    ui.clip(inner, |ui| {
        let start = line.min + vec2(left, 0.0);
        ui.text(Rect::new(start, Vec2::INFINITY), &dots, &style);
        let caret = Rect::new(
            inner.min + vec2(left + size.x, 0.0),
            vec2(1.0, inner.size().y),
        );
        ui.fill(caret, style.color);
    });
}

/// What is behind a message.
fn panel(ui: &mut Ui, area: Rect) {
    let back = area.shrink(-12.0);
    ui.fill(back, [16, 18, 22, 255]);
    ui.frame(back, 1.0, [217, 153, 51, 255]);
}

/// Tells the person something, above everything else.
pub fn message(ui: &mut Ui, screen: Rect, text: &str) {
    let style = TextStyle {
        align: Align::Center,
        ..Default::default()
    };
    let size = ui.measure(text, &style, 360.0);
    let area = screen.shrink(MARGIN + 8.0).place(vec2(0.5, 0.0), size);
    panel(ui, area);
    ui.text(area, text, &style);
}

/// Shows the middle of the screen, which is what the player looks at.
pub fn crosshair(ui: &mut Ui, screen: Rect) {
    let cross = Cross {
        gap: 4.0,
        length: 6.0,
        thickness: 1.0,
        color: [255; 4],
        // Keeps it visible in front of something bright.
        edge: [0, 0, 0, 160],
    };
    ui.cross(screen, &cross);
}

/// Shows below the crosshair that the use key reaches something. `key` is its name.
pub fn use_hint(ui: &mut Ui, screen: Rect, key: &str, is_held: bool) {
    let (back, letter) = match is_held {
        true => ([217, 153, 51, 255], [0, 0, 0, 255]),
        false => ([0, 0, 0, 150], [255; 4]),
    };
    let style = TextStyle {
        size: 16.0,
        color: letter,
        align: Align::Center,
        face: ui::Face::NORMAL,
    };
    let size = ui.measure(key, &style, screen.size().x);
    // A square around a single letter.
    let width = (size.x + 12.0).max(26.0);
    let middle = (screen.min + screen.max) / 2.0;
    let area = Rect::new(middle + vec2(-width / 2.0, 22.0), vec2(width, 26.0));
    ui.fill(area, back);
    ui.frame(area, 1.0, [255, 255, 255, 200]);
    let line = area.place(vec2(0.5, 0.5), vec2(width, size.y));
    ui.text(line, key, &style);
}

/// Shows what stays on the screen, such as a score.
pub fn texts(
    ui: &mut Ui,
    screen: Rect,
    texts: &[(ScreenPlace, ScreenText)],
    translation: &Translation,
) {
    let free = screen.shrink(MARGIN);
    for (place, text) in texts {
        let style = TextStyle {
            size: 20.0,
            align: Align::Center,
            ..Default::default()
        };
        let text = plain(text, translation);
        // Leaves room for the texts beside it.
        let widest = (free.size().x / 3.0 - 16.0).max(1.0);
        let size = ui.measure(&text, &style, widest);
        let area = free.place(corner(*place), size);
        ui.fill(area.shrink(-PADDING), BACK);
        ui.text(area, &text, &style);
    }
}

/// The actions of a game, as scripts for the view may read them.
pub fn actions(
    controls: &Controls,
    pressed: impl Fn(&ShortName, &controls::Action) -> Pressed,
) -> BTreeMap<String, Action> {
    let actions = controls.actions().map(|(name, action)| {
        let own = matches!(action.effect, Effect::Own(_)).then(|| pressed(name, action));
        let key = action.keys.first().copied();
        (name.to_string(), Action { key, own })
    });
    actions.collect()
}

/// What scripts for the view may read. `None` until the player has appeared.
pub fn known(
    session: &Session,
    menu: Option<&str>,
    actions: BTreeMap<String, Action>,
    settings: &Settings,
    translation: &Arc<Translation>,
    screen: Screen,
) -> Option<Known> {
    let player = session.player()?;
    Some(Known {
        place: player.position,
        speed: player.velocity,
        menu: menu.map(String::from),
        item: session.held().map(|item| HeldItem {
            name: item.name().into(),
            values: session.own_item().map_or_else(Vec::new, |(_, values)| {
                let values = values.into_iter();
                values.map(|(name, value)| (name.into(), value)).collect()
            }),
        }),
        texts: session.texts().to_vec(),
        shared: session.shared_values(),
        players: session.players(),
        heard: session.heard(),
        actions,
        translation: translation.clone(),
        screen,
        settings: settings
            .list()
            .filter_map(|listed| Some((listed.name.into(), settings.value(listed.name)?)))
            .collect(),
    })
}

/// Draws what view scripts want, from back to front. Filled boxes take long where there
/// is no graphics card, so those beyond [`MAX_FILLED`] are left out.
pub fn shapes<'a>(
    ui: &mut Ui,
    screen: Rect,
    shapes: impl Iterator<Item = &'a Shape>,
    translation: &Translation,
) {
    let free = screen.shrink(MARGIN);
    let mut filler = Filler {
        screen,
        left: MAX_FILLED * screen.size().element_product(),
    };
    for shape in shapes {
        let at = shape.place.map_or(vec2(0.5, 0.5), corner);
        let area = |size| {
            let area = free.place(at, size);
            Rect::new(area.min + shape.offset, size)
        };
        match &shape.form {
            Form::Text { text, size, font } => {
                let style = TextStyle {
                    size: *size,
                    color: shape.color,
                    align: Align::Center,
                    face: face(ui, font.as_ref()),
                };
                let text = plain(text, translation);
                let size = ui.measure(&text, &style, free.size().x);
                ui.text(area(size), &text, &style);
            }
            Form::Box { size, corner } => filler.fill(ui, area(*size), *corner, shape.color),
            Form::Block(block) => {
                // What moves it away from its edge is missing at the other one.
                let mut room = free;
                room.max.y -= shape.offset.y.abs();
                text_blocks::draw(ui, room, area, block, translation, &mut filler);
            }
        }
    }
}

/// Fills boxes as long as it has something left.
pub(crate) struct Filler {
    screen: Rect,
    /// In square units.
    left: f32,
}

impl Filler {
    pub fn fill(&mut self, ui: &mut Ui, area: Rect, corner: f32, color: Color) {
        let filled = area.overlap(&self.screen).size().element_product();
        if filled <= self.left {
            self.left -= filled;
            ui.fill_round(area, corner, color);
        }
    }
}

/// The normal one if the game has no font with this name.
pub(crate) fn face(ui: &Ui, font: Option<&ShortName>) -> Face {
    font.and_then(|font| ui.face(font)).unwrap_or_default()
}

/// As `Rect::place` takes it.
fn corner(place: ScreenPlace) -> Vec2 {
    match place {
        ScreenPlace::TopLeft => vec2(0.0, 0.0),
        ScreenPlace::Top => vec2(0.5, 0.0),
        ScreenPlace::TopRight => vec2(1.0, 0.0),
        ScreenPlace::BottomLeft => vec2(0.0, 1.0),
        ScreenPlace::Bottom => vec2(0.5, 1.0),
        ScreenPlace::BottomRight => vec2(1.0, 1.0),
    }
}

/// What the player reads for it. Each line is on its own, because a server can have
/// written them.
fn plain(text: &ScreenText, translation: &Translation) -> String {
    let text = translation.translate(text.as_str());
    let lines = text.split('\n');
    let lines: Vec<_> = lines
        .map(|line| ui::untrusted(line, Translation::MAX_CHARS))
        .collect();
    lines.join("\n")
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Shows {
    #[default]
    Nothing,
    /// Frame times and the player's position.
    Numbers,
    /// Those, and the [`PerformanceView`].
    Performance,
    /// The numbers and the [`NetworkView`].
    Network,
}

/// Shows nothing until someone asks for it.
#[derive(Default)]
pub struct DebugView {
    pub shows: Shows,
    pub performance: PerformanceView,
    pub network: NetworkView,
    last_frame: Option<Duration>,
    /// Since the numbers changed last.
    frames: u32,
    time: Duration,
    slowest: Duration,
    text: String,
}

impl DebugView {
    /// Call it for every frame, also while the view is off.
    pub fn count_frame(&mut self, now: Duration) {
        let Some(last) = self.last_frame.replace(now) else {
            return;
        };
        let time = now.saturating_sub(last);
        self.frames += 1;
        self.time += time;
        self.slowest = self.slowest.max(time);
        if self.time >= REFRESH {
            let average = self.time.as_secs_f64() / f64::from(self.frames);
            let slowest = self.slowest.as_secs_f64() * 1000.0;
            self.text = format!(
                "{:.1} ms a frame ({:.0} fps), slowest {slowest:.1} ms",
                average * 1000.0,
                1.0 / average
            );
            (self.frames, self.time, self.slowest) = Default::default();
        }
    }

    /// `is_local` says that the server is in this program.
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        screen: Rect,
        now: Duration,
        recorder: &Recorder,
        session: &Session,
        is_local: bool,
    ) {
        if self.shows == Shows::Nothing {
            return;
        }
        let mut text = self.text.clone();
        if let Some(Vec3 { x, y, z }) = session.player().map(|player| player.position) {
            text += &format!("\nx {x:.2}  y {y:.2}  z {z:.2}");
        }
        let style = TextStyle {
            size: 13.0,
            ..Default::default()
        };
        let area = screen.shrink(8.0);
        let size = ui.measure(&text, &style, area.size().x);
        let area = Rect::new(area.min, size);
        ui.fill(area.shrink(-4.0), [0, 0, 0, 160]);
        ui.text(area, &text, &style);
        let top = area.max.y + 10.0;
        match self.shows {
            Shows::Performance => self.performance.draw(ui, screen, top, now, recorder),
            Shows::Network => (self.network).draw(ui, screen, top, now, session, is_local),
            Shows::Nothing | Shows::Numbers => {}
        }
    }
}
