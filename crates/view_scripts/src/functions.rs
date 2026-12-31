// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What view scripts can call.

use crate::{Ammunition, Form, Known, Shape};
use glam::{Vec2, Vec3, vec2};
use script_api::{Function, Functions, Kind, Line, Parameter, Value};
use std::collections::BTreeSet;
use std::ops::RangeInclusive;
use std::time::Duration;
use world::{ScreenPlace, ScreenText, Sound, is_name};

/// New sounds in one step, for all scripts together.
const MAX_SOUNDS: usize = 4;
/// Different ones in one game. Each is a file that the game keeps, and the sounds of the
/// server need room too.
const MAX_SOUND_NAMES: usize = 32;
/// Bytes of a line for the log.
const MAX_LINE: usize = 1024;
/// Lines in the log for all scripts together, in a minute.
const MAX_LINES: usize = 100;
/// The name of the place that `ScreenPlace` lacks.
const MIDDLE: &str = "middle";
/// Far more than any screen has.
const MAX_LENGTH: f32 = 10_000.0;
const TEXT_SIZES: RangeInclusive<f32> = 8.0..=64.0;
const USUAL_SIZE: f32 = 20.0;
const PLACES: &str =
    "`top left`, `top`, `top right`, `middle`, `bottom left`, `bottom` or `bottom right`";

/// What the functions work on.
#[derive(Default)]
pub struct Host {
    /// `None` while scripts are loaded.
    pub(crate) known: Option<Known>,
    now: Duration,
    /// Of the script that runs.
    file: String,
    pub(crate) shapes: Vec<Shape>,
    max_shapes: usize,
    /// Bytes of text that this script can still draw.
    text_left: usize,
    pub(crate) sounds: Vec<String>,
    /// All that were ever played.
    sound_names: BTreeSet<String>,
    /// Lines in the log, in this minute.
    lines: usize,
    minute: u64,
}

impl Host {
    pub(crate) fn begin(&mut self, known: Known, now: Duration) {
        self.known = Some(known);
        self.now = now;
        // Nobody may have asked for the last ones.
        self.sounds.clear();
    }

    pub(crate) fn begin_script(&mut self, file: &str, max_shapes: usize, max_text: usize) {
        self.file = file.into();
        self.shapes.clear();
        self.max_shapes = max_shapes;
        self.text_left = max_text;
    }

    fn known(&self) -> Result<&Known, String> {
        let known = self.known.as_ref();
        known.ok_or_else(|| "this only works in a function that the engine calls".into())
    }

    fn draw(&mut self, shape: Shape) {
        let bytes = match &shape.form {
            Form::Text { text, .. } => text.as_str().len(),
            Form::Box { .. } => 0,
        };
        if self.shapes.len() < self.max_shapes && bytes <= self.text_left {
            self.text_left -= bytes;
            self.shapes.push(shape);
        }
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

type Results = Result<Vec<Value>, String>;

/// Everything that a view script can call.
pub fn functions() -> Functions<Host> {
    let mut list = List(Functions::default());
    draw(&mut list);
    know(&mut list);
    engine(&mut list);
    list.0
}

struct List(Functions<Host>);

impl List {
    fn add(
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
         the texts of the server have.",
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
        ],
        vec![],
        |host, inputs, _| {
            let [place, Value::Text(text), right, down, size, color] = inputs else {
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
                    // Letters are drawn anew for each size, so there are only a few.
                    size: number("size", size, USUAL_SIZE, TEXT_SIZES)?.round(),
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
        ],
        vec![],
        |host, inputs, _| {
            let [place, width, height, right, down, color, opacity] = inputs else {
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
                },
            };
            host.draw(shape);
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
        "own_weapon",
        "Tells which weapon this player has.",
        vec![],
        vec![result("name", Kind::Text, "Nothing without a weapon").optional()],
        |host, _, _| {
            let name = host.known()?.weapon.clone();
            Ok(vec![name.map_or(Value::Nothing, Value::Text)])
        },
    );
    list.add(
        "own_ammunition",
        "Tells what is left in the weapon of this player. Everything is nothing without a weapon \
         that needs ammunition.",
        vec![],
        vec![
            result("magazine", Kind::Number, "Shots until the next reload").optional(),
            result("spare", Kind::Number, "Shots beside the magazine").optional(),
            result("reloading", Kind::Bool, "Whether a reload goes on").optional(),
        ],
        |host, _, _| {
            Ok(match host.known()?.ammunition {
                Some(Ammunition {
                    magazine,
                    spare,
                    is_reloading,
                }) => vec![
                    Value::Number(magazine.into()),
                    Value::Number(spare.into()),
                    Value::Bool(is_reloading),
                ],
                None => vec![Value::Nothing; 3],
            })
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

/// `None` for the middle.
fn to_place(name: &Value) -> Result<Option<ScreenPlace>, String> {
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

fn offset(right: &Value, down: &Value) -> Result<Vec2, String> {
    let part = |name, value| number(name, value, 0.0, -MAX_LENGTH..=MAX_LENGTH);
    Ok(vec2(part("right", right)?, part("down", down)?))
}

fn number(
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

fn to_color(color: &Value, alpha: u8) -> Result<[u8; 4], String> {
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
fn unexpected<T>() -> Result<T, String> {
    Err("the engine got other inputs than it describes".into())
}
