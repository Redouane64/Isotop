// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What view scripts can call.

use crate::blocks::{self, Open};
use crate::{Fonts, Form, Known, Pressed, Shape, SpriteBlend, WorldSprite, talk};
use glam::{Vec2, Vec3, vec2};
use project::ShortName;
use requests::Request;
use script_api::{Function, Functions, Kind, Line, Parameter, Value};
use std::collections::BTreeSet;
use std::ops::RangeInclusive;
use std::sync::Arc;
use std::time::Duration;
use texts::{fill, placeholders};
use world::{ScreenPlace, ScreenText, Sound, is_name};

/// New sounds in one step, for all scripts together.
const MAX_SOUNDS: usize = 4;
/// Different ones in one game. Each is a file that the game keeps, and the sounds of the
/// server need room too.
const MAX_SOUND_NAMES: usize = 32;
/// Bytes of a text for `translate`, and of each value in it.
const MAX_TRANSLATED: usize = 2000;
/// Requests in one second, for all scripts together.
const MAX_REQUESTS: usize = 4;
/// Bytes of a line for the log.
const MAX_LINE: usize = 1024;
/// Lines in the log for all scripts together, in a minute.
const MAX_LINES: usize = 100;
/// The name of the place that `ScreenPlace` lacks.
const MIDDLE: &str = "middle";
/// Far more than any screen has.
pub(crate) const MAX_LENGTH: f32 = 10_000.0;
const TEXT_SIZES: RangeInclusive<f32> = 8.0..=64.0;
/// Bytes of a text that `text_width` measures. What a player wrote, with their name, is
/// far shorter.
const MAX_MEASURED: usize = 1024;
pub(crate) const USUAL_SIZE: f32 = 20.0;
pub(crate) const PLACES: &str =
    "`top left`, `top`, `top right`, `middle`, `bottom left`, `bottom` or `bottom right`";

/// What the functions work on.
#[derive(Default)]
pub struct Host {
    /// `None` while scripts are loaded.
    pub(crate) known: Option<Known>,
    pub(crate) now: Duration,
    /// Of the script that runs.
    file: String,
    pub(crate) shapes: Vec<Shape>,
    /// Texts, parts of them and boxes that this script can still draw.
    shapes_left: usize,
    pub(crate) sprites: Vec<WorldSprite>,
    /// 3D world sprites that this script can still draw.
    sprites_left: usize,
    /// Bytes of text that this script can still draw.
    text_left: usize,
    pub(crate) block: Open,
    pub(crate) sounds: Vec<String>,
    /// All that were ever played.
    sound_names: BTreeSet<String>,
    pub(crate) requests: Vec<Request>,
    /// How many there were in this second.
    asked: usize,
    second: u64,
    /// Lines in the log, in this minute.
    lines: usize,
    minute: u64,
    /// Tells how wide texts are, with the fonts in `measured`.
    measurer: ui::Measurer,
    measured: Fonts,
}

impl Host {
    pub(crate) fn begin(&mut self, known: Known, now: Duration) {
        if !Arc::ptr_eq(&self.measured, &known.screen.fonts) {
            self.measured = known.screen.fonts.clone();
            self.measurer.set_fonts(self.measured.iter().cloned());
        }
        self.measurer.next_frame();
        self.known = Some(known);
        self.now = now;
        // Nobody may have asked for the last ones.
        self.sounds.clear();
        self.requests.clear();
    }

    pub(crate) fn begin_script(
        &mut self,
        file: &str,
        max_shapes: usize,
        max_text: usize,
        max_sprites: usize,
    ) {
        self.file = file.into();
        self.shapes.clear();
        self.shapes_left = max_shapes;
        self.sprites.clear();
        self.sprites_left = max_sprites;
        self.block = Open::None;
        self.text_left = max_text;
    }

    pub(crate) fn draw_sprite(&mut self, sprite: WorldSprite) -> bool {
        if self.sprites_left == 0 {
            return false;
        }
        self.sprites_left -= 1;
        self.sprites.push(sprite);
        true
    }

    pub(crate) fn known(&self) -> Result<&Known, String> {
        self.known.as_ref().ok_or_else(outside_a_call)
    }

    /// Whether there was room, or else it is left out.
    pub(crate) fn draw(&mut self, shape: Shape) -> bool {
        let bytes = match &shape.form {
            Form::Text { text, .. } => text.as_str().len(),
            Form::Box { .. } | Form::Block(_) => 0,
        };
        let has_room = self.has_room(bytes);
        if has_room {
            self.shapes.push(shape);
        }
        has_room
    }

    /// Takes it for one thing with so many bytes of text.
    pub(crate) fn has_room(&mut self, bytes: usize) -> bool {
        let has_room = self.shapes_left > 0 && bytes <= self.text_left;
        if has_room {
            self.shapes_left -= 1;
            self.text_left -= bytes;
        }
        has_room
    }

    fn play(&mut self, name: &str) {
        if self.sounds.len() == MAX_SOUNDS {
            return;
        }
        if !self.sound_names.contains(name) {
            if self.sound_names.len() == MAX_SOUND_NAMES {
                return;
            }
            self.sound_names.insert(name.into());
        }
        self.sounds.push(name.into());
    }

    fn ask(&mut self, request: Request) {
        let second = self.now.as_secs();
        if second != self.second {
            (self.second, self.asked) = (second, 0);
        }
        if self.asked < MAX_REQUESTS {
            self.asked += 1;
            self.requests.push(request);
        }
    }

    /// One of the game's own actions.
    fn own_action(&self, inputs: &[Value]) -> Result<Pressed, String> {
        let [Value::Text(name)] = inputs else {
            return unexpected();
        };
        let actions = &self.known()?.actions;
        let own = actions.get(&**name).and_then(|action| action.own);
        own.ok_or_else(|| {
            let own = actions.iter().filter(|(_, action)| action.own.is_some());
            unknown("action of its own", name, own.map(|(name, _)| name))
        })
    }

    fn write_log(&mut self, text: &str, line: Option<usize>) {
        let minute = self.now.as_secs() / 60;
        if minute != self.minute {
            (self.minute, self.lines) = (minute, 0);
        }
        self.lines += 1;
        let script = &self.file;
        if self.lines <= MAX_LINES {
            tracing::info!(script, line, text, "a script says");
        } else if self.lines == MAX_LINES + 1 {
            tracing::warn!(
                script,
                "scripts say too much, so the rest of this minute is left out"
            );
        }
    }
}

fn outside_a_call() -> String {
    "this only works in a function that the engine calls".into()
}

pub(crate) type Results = Result<Vec<Value>, String>;

/// Everything that a view script can call.
pub fn functions() -> Functions<Host> {
    let mut list = List(Functions::default());
    draw(&mut list);
    blocks::define(&mut list);
    know(&mut list);
    screen(&mut list);
    talk::define(&mut list);
    choices(&mut list);
    engine(&mut list);
    list.0
}

pub(crate) struct List(Functions<Host>);

impl List {
    pub(crate) fn add(
        &mut self,
        name: &'static str,
        description: &'static str,
        inputs: Vec<Parameter>,
        results: Vec<Parameter>,
        logic: impl Fn(&mut Host, &[Value], Line) -> Results + Send + Sync + 'static,
    ) {
        let function = Function {
            name,
            description,
            inputs,
            results,
        };
        let logic = move |host: &mut Host, inputs: &[Value], line: Line| {
            host.known()?;
            logic(host, inputs, line)
        };
        let added = self.0.register_with_line(function, logic);
        added.expect("the functions of the engine are described well");
    }
}

fn draw(list: &mut List) {
    let input = Parameter::new;
    let place = || input("place", Kind::Text, PLACES);
    let right = || {
        let what = "How far to move it to the right from there. 0 unless given";
        input("right", Kind::Number, what).optional()
    };
    let down = || {
        input(
            "down",
            Kind::Number,
            "How far to move it down. 0 unless given",
        )
        .optional()
    };
    let color = || {
        let what = "Red, green and blue from 0 to 255, as in maps. White unless given";
        input("color", Kind::Vector, what).optional()
    };
    list.add(
        "draw_text",
        "Writes on the screen, over what was drawn before. Keeps the distance from the edges that \
         the texts of the server have. For longer texts, or several below each other, use \
         `start_block`.",
        vec![
            place(),
            input("text", Kind::Text, "At most 150 bytes in 6 lines"),
            right(),
            down(),
            input(
                "size",
                Kind::Number,
                "Height of the letters, from 8 to 64. 20 unless given",
            )
            .optional(),
            color(),
            font_input(),
        ],
        vec![],
        |host, inputs, _| {
            let [place, Value::Text(text), right, down, size, color, font] = inputs else {
                return unexpected();
            };
            let shape = Shape {
                place: to_place(place)?,
                offset: offset(right, down)?,
                color: to_color(color, 255)?,
                form: Form::Text {
                    text: match text.trim().is_empty() {
                        true => return Ok(vec![]),
                        false => ScreenText::new(text)?,
                    },
                    size: text_size(size, USUAL_SIZE)?,
                    font: to_font(font)?,
                },
            };
            host.draw(shape);
            Ok(vec![])
        },
    );
    list.add(
        "draw_box",
        "Fills a box on the screen, over what was drawn before.",
        vec![
            place(),
            input("width", Kind::Number, "From 0"),
            input("height", Kind::Number, "From 0"),
            right(),
            down(),
            color(),
            input(
                "opacity",
                Kind::Number,
                "From 0, which can't be seen, to 1, which hides what is behind it. 1 unless given",
            )
            .optional(),
            input(
                "corner",
                Kind::Number,
                "Radius of its round corners. 0 unless given",
            )
            .optional(),
        ],
        vec![],
        |host, inputs, _| {
            let [place, width, height, right, down, color, opacity, corner] = inputs else {
                return unexpected();
            };
            let opacity = number("opacity", opacity, 1.0, 0.0..=1.0)?;
            let length = |name, value| number(name, value, 0.0, 0.0..=MAX_LENGTH);
            let shape = Shape {
                place: to_place(place)?,
                offset: offset(right, down)?,
                color: to_color(color, (opacity * 255.0).round() as u8)?,
                form: Form::Box {
                    size: vec2(length("width", width)?, length("height", height)?),
                    corner: length("corner", corner)?,
                },
            };
            host.draw(shape);
            Ok(vec![])
        },
    );
    list.add(
        "draw_sprite",
        "Draws a flat picture in the 3D world that always faces the camera.",
        vec![
            input(
                "picture",
                Kind::Text,
                "Material or texture name: small letters, digits, `-` and `_`, at most 32",
            ),
            input("at", Kind::Vector, "Where its middle is in the world"),
            input(
                "size",
                Kind::Number,
                "How wide it is in metres, from 0.05 to 100",
            ),
            input(
                "height",
                Kind::Number,
                "How tall it is in metres, from 0.05 to 100. The same as `size` unless given",
            )
            .optional(),
            color(),
            input(
                "alpha",
                Kind::Number,
                "How solid it is, from 0 to 1. 1 unless given",
            )
            .optional(),
            input(
                "brightness",
                Kind::Number,
                "How bright it is, from 0 to 100. 1 unless given",
            )
            .optional(),
            input(
                "blend",
                Kind::Text,
                "`alpha`, `add` or `multiply`. `alpha` unless given",
            )
            .optional(),
        ],
        vec![],
        |host, inputs, _| {
            let [
                Value::Text(picture),
                Value::Vector(at),
                size,
                height,
                color,
                alpha,
                brightness,
                blend,
            ] = inputs
            else {
                return unexpected();
            };
            let max = Sound::MAX_NAME;
            if !is_name(picture, max) {
                return Err(format!(
                    "the name of a picture needs small letters, digits, `-` and `_`, at most {max}"
                ));
            }
            if !at.abs().cmple(Vec3::splat(Sound::MAX_PLACE)).all() {
                return Err("`at` is too far from the map".into());
            }
            let width = number("size", size, 1.0, 0.05..=100.0)?;
            let height = number("height", height, width, 0.05..=100.0)?;
            let alpha = number("alpha", alpha, 1.0, 0.0..=1.0)?;
            let brightness = number("brightness", brightness, 1.0, 0.0..=100.0)?;
            let [r, g, b, _] = to_color(color, 255)?;
            let blend = match blend {
                Value::Nothing => SpriteBlend::Alpha,
                Value::Text(name) => match name.as_ref() {
                    "alpha" => SpriteBlend::Alpha,
                    "add" => SpriteBlend::Add,
                    "multiply" => SpriteBlend::Multiply,
                    _ => return Err("`blend` must be `alpha`, `add` or `multiply`".into()),
                },
                _ => return unexpected(),
            };
            host.draw_sprite(WorldSprite {
                picture: picture.clone(),
                position: *at,
                size: [width, height],
                color: [
                    f32::from(r) / 255.0,
                    f32::from(g) / 255.0,
                    f32::from(b) / 255.0,
                    alpha,
                ],
                brightness,
                blend,
            });
            Ok(vec![])
        },
    );
}

/// What the player's client knows.
fn know(list: &mut List) {
    let result = Parameter::new;
    list.add(
        "own_place",
        "Tells where this player is.",
        vec![],
        vec![result("feet", Kind::Vector, "In metres, as in maps")],
        |host, _, _| Ok(vec![Value::Vector(host.known()?.place)]),
    );
    list.add(
        "own_speed",
        "Tells how fast this player moves, and where to.",
        vec![],
        vec![result("speed", Kind::Vector, "Metres a second")],
        |host, _, _| Ok(vec![Value::Vector(host.known()?.speed)]),
    );
    list.add(
        "open_menu",
        "Tells which menu of the game is open. What scripts draw lies below it, so leave out \
         what would disturb there.",
        vec![],
        vec![
            result(
                "name",
                Kind::Text,
                "Of its file, such as `pause` for `menus/pause.toml`. Nothing without one",
            )
            .optional(),
        ],
        |host, _, _| {
            let menu = host.known()?.menu.clone();
            Ok(vec![menu.map_or(Value::Nothing, Value::Text)])
        },
    );
    list.add(
        "own_item",
        "Tells what this player holds.",
        vec![],
        vec![
            result(
                "name",
                Kind::Text,
                "As in `player_hold` on the server. Nothing with empty hands",
            )
            .optional(),
        ],
        |host, _, _| {
            let item = host.known()?.item.as_ref();
            let name = item.map(|item| Value::Text(item.name.clone()));
            Ok(vec![name.unwrap_or(Value::Nothing)])
        },
    );
    list.add(
        "own_state",
        "Reads a number that the script of the item in the hand of this player keeps.",
        vec![result("name", Kind::Text, "As in `state` of that script")],
        vec![
            result(
                "value",
                Kind::Number,
                "With about 7 digits. Nothing if the item has no number of this name, or the \
                 hands are empty",
            )
            .optional(),
        ],
        |host, inputs, _| {
            let [Value::Text(name)] = inputs else {
                return unexpected();
            };
            let item = host.known()?.item.as_ref();
            let mut values = item.iter().flat_map(|item| &item.values);
            let value = values.find(|(other, _)| other == name);
            let value = value.map(|(_, value)| Value::Number((*value).into()));
            Ok(vec![value.unwrap_or(Value::Nothing)])
        },
    );
    list.add(
        "shown_text",
        "Reads what a script on the server keeps on the screen with `show_text`.",
        vec![result("place", Kind::Text, PLACES)],
        vec![result("text", Kind::Text, "Nothing if the place is empty").optional()],
        |host, inputs, _| {
            let [place] = inputs else {
                return unexpected();
            };
            let place = to_place(place)?;
            let mut texts = host.known()?.texts.iter();
            let text = texts.find(|(other, _)| Some(*other) == place);
            let text = text.map(|(_, text)| Value::Text(text.as_str().into()));
            Ok(vec![text.unwrap_or(Value::Nothing)])
        },
    );
    list.add(
        "shared_value",
        "Reads a property of an entity, if its type shares it with `share` on the server.",
        vec![
            result("entity", Kind::Text, "The name of the entity in the map"),
            result("property", Kind::Text, "The name of the property"),
        ],
        vec![
            result(
                "value",
                Kind::Any,
                "What the server said last. Nothing before that, and once the entity is gone",
            )
            .optional(),
        ],
        |host, inputs, _| {
            let [Value::Text(entity), Value::Text(property)] = inputs else {
                return unexpected();
            };
            let entity = host.known()?.shared.get(entity);
            let value = entity.and_then(|properties| properties.get(property));
            Ok(vec![value.map_or(Value::Nothing, to_script)])
        },
    );
}

/// How large the window and its texts are.
fn screen(list: &mut List) {
    let input = Parameter::new;
    list.add(
        "screen_size",
        "Tells how large the window of this player is now, in the units of everything that \
         scripts draw. Texts, boxes and blocks keep 20 from its edges, so a box at `top left` \
         begins at 20 and 20, and the middle of the screen is at half of both. Ask each time, \
         because players change their windows.",
        vec![],
        vec![
            input("width", Kind::Number, "At least 480"),
            input("height", Kind::Number, "At least 270"),
        ],
        |host, _, _| {
            let size = host.known()?.screen.size;
            let part = |length: f32| match length.is_finite() {
                true => Value::Number(length.clamp(0.0, MAX_LENGTH).into()),
                false => Value::Number(0.0),
            };
            Ok(vec![part(size.x), part(size.y)])
        },
    );
    list.add(
        "text_width",
        "Tells how wide a text is in one line, as `draw_text`, `add_text` and `add_part` \
         write it: in the language of this player if the game has a translation of the whole \
         text, and with the same font. It depends on the fonts, the language and the window, \
         so ask each time. Strangers can have written the text, so any text works.",
        vec![
            input(
                "text",
                Kind::Text,
                "One line. Of a longer one, only the first 1024 bytes count",
            ),
            input(
                "size",
                Kind::Number,
                "Height of the letters, from 8 to 64. 20 unless given",
            )
            .optional(),
            font_input(),
        ],
        vec![input(
            "width",
            Kind::Number,
            "In units, as the widths of boxes and blocks. 0 for a text without letters",
        )],
        |host, inputs, _| {
            let [Value::Text(text), size, font] = inputs else {
                return unexpected();
            };
            let size = text_size(size, USUAL_SIZE)?;
            let font = to_font(font)?;
            if text.trim().is_empty() {
                return Ok(vec![Value::Number(0.0)]);
            }
            let mut end = text.len().min(MAX_MEASURED);
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            let known = host.known.as_ref().ok_or_else(outside_a_call)?;
            // As the client shows it.
            let shown = known.translation.translate(&text[..end]);
            let shown = ui::untrusted(&shown, texts::Translation::MAX_CHARS);
            let measurer = &mut host.measurer;
            let face = font
                .and_then(|font| measurer.face(&font))
                .unwrap_or_default();
            let width = measurer.width(&shown, size, face, known.screen.scale);
            Ok(vec![Value::Number(width.into())])
        },
    );
}

pub(crate) fn to_script(value: &world::Value) -> Value {
    match value {
        world::Value::Bool(value) => Value::Bool(*value),
        world::Value::Number(number) => Value::Number(*number),
        world::Value::Text(text) => Value::Text(text.clone()),
        world::Value::Vector(vector) => Value::Vector(*vector),
        // Never shared.
        world::Value::Entity(_) => Value::Nothing,
    }
}

/// The keys and settings of the player, and what they do with them.
fn choices(list: &mut List) {
    let input = Parameter::new;
    let own = || {
        let what = "Its name in the file of the game's controls. It has neither `does` nor \
                    `request` there";
        input("action", Kind::Text, what)
    };
    list.add(
        "is_held",
        "Tells whether this player holds the key of one of the game's own actions, also if that \
         was only for a moment since the last call of `draw`.",
        vec![own()],
        vec![input("held", Kind::Bool, "Whether they do")],
        |host, inputs, _| Ok(vec![Value::Bool(host.own_action(inputs)?.is_held)]),
    );
    list.add(
        "was_pressed",
        "Tells whether this player pressed the key of one of the game's own actions since the \
         last call of `draw`. Holding it down is one press.",
        vec![own()],
        vec![input("pressed", Kind::Bool, "Whether they did")],
        |host, inputs, _| Ok(vec![Value::Bool(host.own_action(inputs)?.was_pressed)]),
    );
    list.add(
        "key_of",
        "Tells which key does something now, to write it on the screen.",
        vec![input(
            "action",
            Kind::Text,
            "The name of any action in the file of the game's controls",
        )],
        vec![
            input(
                "key",
                Kind::Text,
                "Such as `G` or `mouse right`, translated. Nothing if it has none",
            )
            .optional(),
        ],
        |host, inputs, _| {
            let [Value::Text(name)] = inputs else {
                return unexpected();
            };
            let actions = &host.known()?.actions;
            let action = actions.get(&**name);
            let action = action.ok_or_else(|| unknown("action", name, actions.keys()))?;
            let translation = &host.known()?.translation;
            let name = action.key.map(|key| translation.translate(key.name()));
            let key = name.map(|name| Value::Text(name.into()));
            Ok(vec![key.unwrap_or(Value::Nothing)])
        },
    );
    list.add(
        "translate",
        "Returns a text in the language of this player, or as it is if the game has no \
         translation of it. `draw_text` does this by itself for texts without changing parts.",
        vec![
            input("text", Kind::Text, "Such as `{count} of {all} coins`"),
            input(
                "values",
                Kind::List(&Kind::Any),
                "Numbers and texts for its changing parts, in the order that `text` has them in",
            )
            .optional(),
        ],
        vec![input("text", Kind::Text, "What to show")],
        |host, inputs, _| {
            let [Value::Text(text), values] = inputs else {
                return unexpected();
            };
            let values = match values {
                Value::List(values) => values.as_slice(),
                _ => &[],
            };
            // Looking for the names in a long text would take far too long.
            let too_long = || {
                format!("`text` and each of the `values` can have at most {MAX_TRANSLATED} bytes")
            };
            if text.len() > MAX_TRANSLATED {
                return Err(too_long());
            }
            let mut names: Vec<&str> = Vec::new();
            for name in placeholders(text) {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            if names.len() != values.len() {
                return Err(format!(
                    "`text` has {} changing parts, but there are {} values",
                    names.len(),
                    values.len()
                ));
            }
            let values = values.iter().map(|value| match value {
                Value::Number(number) => Ok(number.to_string()),
                Value::Text(text) => Ok(text.clone()),
                _ => Err("`values` can only have numbers and texts".to_string()),
            });
            let values: Vec<String> = values.collect::<Result<_, _>>()?;
            // A long value in many places would take far more memory than scripts have.
            if values.iter().any(|value| value.len() > MAX_TRANSLATED) {
                return Err(too_long());
            }
            let shown = host.known()?.translation.translate(text);
            let shown = fill(&shown, |name| {
                let place = names.iter().position(|other| *other == name)?;
                Some(values[place].clone())
            });
            Ok(vec![Value::Text(shown)])
        },
    );
    list.add(
        "setting",
        "Reads a setting of the engine or of the game, as this player has it.",
        vec![input("name", Kind::Text, "Such as `volume`")],
        vec![input(
            "value",
            Kind::Any,
            "A number, a text, or whether it is on",
        )],
        |host, inputs, _| {
            let [Value::Text(name)] = inputs else {
                return unexpected();
            };
            let settings = &host.known()?.settings;
            let value = settings.get(&**name);
            Ok(vec![
                match value.ok_or_else(|| unknown("setting", name, settings.keys()))? {
                    settings::Value::Switch(is_on) => Value::Bool(*is_on),
                    settings::Value::Number(number) => Value::Number(*number),
                    settings::Value::Text(text) => Value::Text(text.as_str().into()),
                },
            ])
        },
    );
    list.add(
        "request",
        "Asks for something that a button of a menu can do, such as opening a menu, but not \
         join a server. All view scripts together can ask 4 times a second. More is left out.",
        vec![input(
            "what",
            Kind::Text,
            "As in menus, such as `open map` or `press flare`",
        )],
        vec![],
        |host, inputs, _| {
            let [Value::Text(request)] = inputs else {
                return unexpected();
            };
            let request = request.parse();
            let request = request.map_err(|e: requests::Unknown| e.to_string())?;
            // A script has no way into the network, whoever wrote it.
            if matches!(request, Request::Join(_)) {
                return Err("only a menu or a key can join a server".into());
            }
            host.ask(request);
            Ok(vec![])
        },
    );
}

/// A mistake that names what there is instead.
fn unknown<'a>(what: &str, name: &str, known: impl Iterator<Item = &'a String>) -> String {
    let name: String = name.chars().take(64).collect();
    let known: Vec<&str> = known.map(String::as_str).collect();
    match known.is_empty() {
        true => format!("the game has no {what} {name:?}, or any other"),
        false => format!("the game has no {what} {name:?}, only {}", known.join(", ")),
    }
}

fn engine(list: &mut List) {
    let input = Parameter::new;
    list.add(
        "time",
        "Tells how long the game has been running on this computer.",
        vec![],
        vec![input("seconds", Kind::Number, "Seconds")],
        |host, _, _| Ok(vec![Value::Number(host.now.as_secs_f64())]),
    );
    list.add(
        "play_sound",
        "Plays a sound that only this player hears. Only 4 new ones are heard in a step, 32 \
         different ones in a game, and none without its file.",
        vec![input(
            "name",
            Kind::Text,
            "The file in the folder `sounds`, without its ending",
        )],
        vec![],
        |host, inputs, _| {
            let [Value::Text(name)] = inputs else {
                return unexpected();
            };
            if !is_name(name, Sound::MAX_NAME) {
                let max = Sound::MAX_NAME;
                return Err(format!(
                    "the name of a sound needs small letters, digits, `-` and `_`, at most {max}"
                ));
            }
            host.play(name);
            Ok(vec![])
        },
    );
    list.add(
        "log",
        "Writes a line to the log of this player's game, with the file and the line of the script.",
        vec![input("text", Kind::Text, "At most 1024 bytes")],
        vec![],
        |host, inputs, line| {
            let [Value::Text(text)] = inputs else {
                return unexpected();
            };
            if text.len() > MAX_LINE {
                return Err(format!("a text can have {MAX_LINE} bytes"));
            }
            host.write_log(text, line());
            Ok(vec![])
        },
    );
}

/// Also for the texts of blocks.
pub(crate) fn font_input() -> Parameter {
    let what = "`bold`, or the name of a file in the folder `fonts`, without its ending. The \
                normal one unless given, or if the game has no such file";
    Parameter::new("font", Kind::Text, what).optional()
}

pub(crate) fn to_font(font: &Value) -> Result<Option<ShortName>, String> {
    let Value::Text(name) = font else {
        return Ok(None);
    };
    let font = ShortName::new(name);
    let expected = "`font` needs up to 32 small letters, digits, `-` and `_`";
    font.map(Some).ok_or_else(|| expected.into())
}

/// Letters are drawn anew for each size, so there are only a few.
pub(crate) fn text_size(size: &Value, usual: f32) -> Result<f32, String> {
    Ok(number("size", size, usual, TEXT_SIZES)?.round())
}

/// `None` for the middle.
pub(crate) fn to_place(name: &Value) -> Result<Option<ScreenPlace>, String> {
    let Value::Text(name) = name else {
        return unexpected();
    };
    if name == MIDDLE {
        return Ok(None);
    }
    let mut places = ScreenPlace::ALL.into_iter();
    let place = places.find(|place| place.name() == name);
    place
        .map(Some)
        .ok_or_else(|| format!("`place` must be one of: {PLACES}"))
}

pub(crate) fn offset(right: &Value, down: &Value) -> Result<Vec2, String> {
    let part = |name, value| number(name, value, 0.0, -MAX_LENGTH..=MAX_LENGTH);
    Ok(vec2(part("right", right)?, part("down", down)?))
}

pub(crate) fn number(
    name: &str,
    value: &Value,
    usual: f32,
    range: RangeInclusive<f32>,
) -> Result<f32, String> {
    let number = match value {
        Value::Number(number) => *number as f32,
        _ => usual,
    };
    match range.contains(&number) {
        true => Ok(number),
        false => {
            let (min, max) = range.into_inner();
            Err(format!("`{name}` must be from {min} to {max}"))
        }
    }
}

pub(crate) fn to_color(color: &Value, alpha: u8) -> Result<[u8; 4], String> {
    let color = match color {
        Value::Vector(color) => *color,
        _ => Vec3::splat(255.0),
    };
    if color.min_element() < 0.0 || color.max_element() > 255.0 {
        return Err("a color has red, green and blue from 0 to 255".into());
    }
    let [red, green, blue] = color.to_array().map(|part| part.round() as u8);
    Ok([red, green, blue, alpha])
}

/// `script_api` has checked the inputs, so this only happens if a description
/// does not fit its logic.
pub(crate) fn unexpected<T>() -> Result<T, String> {
    Err("the engine got other inputs than it describes".into())
}
