// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What each statement of a map can say. The parser reads only what is described here,
//! so nothing can be missing.

use crate::{DEFAULT_CONE, DEFAULT_TILE, MAX_CURRENT, Mistake, Words, curves, shapes, sweeps};
use map_api::{
    Liquid, MAX_CARRY, MAX_COORDINATE, MAX_GRAVITY, MAX_PUSH, MAX_THROW, Solid, SpriteBlend,
};
use std::sync::LazyLock;
use world::{Allows, Choice, Meaning, Property, Role, Value, Vec3};

/// A statement of a map, such as `light` or `box`.
#[derive(Clone, Debug)]
pub struct Statement {
    pub name: &'static str,
    pub description: &'static str,
    pub values: Vec<Setting>,
    /// What can be there several times, such as the corners of a `hull`.
    pub repeats: &'static [Repeat],
    /// With its article.
    called: &'static str,
}

/// A value that a statement can have several times.
#[derive(Clone, Copy, Debug)]
pub struct Repeat {
    pub name: &'static str,
    pub description: &'static str,
    /// How many follow its name.
    pub words: usize,
}

/// A value of a statement.
#[derive(Clone, Debug)]
pub struct Setting {
    /// Its default is what counts if the line doesn't say it. If the value is required
    /// or `automatic`, the default is only something to begin with.
    pub property: Property,
    pub is_required: bool,
    /// What happens without it, if that depends on something else.
    pub automatic: Option<&'static str>,
    pub group: Group,
    /// How many words it has in a line. A flag has none.
    pub words: usize,
    /// Whether its number must be a whole one.
    pub is_whole: bool,
}

/// What a value is about, to show similar ones together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Place,
    Shape,
    Look,
    Behavior,
}

/// All statements but `entity`, whose values depend on its type.
pub fn statements() -> &'static [Statement] {
    static ALL: LazyLock<Vec<Statement>> = LazyLock::new(all);
    &ALL
}

pub fn statement(name: &str) -> Option<&'static Statement> {
    statements().iter().find(|statement| statement.name == name)
}

impl Statement {
    pub fn value(&self, name: &str) -> Option<&Setting> {
        self.values
            .iter()
            .find(|setting| setting.property.name == name)
    }

    /// Whether it makes something along a path, whose name comes first.
    pub fn follows_path(&self) -> bool {
        ["sweep", "repeat", "repeat-model"].contains(&self.name)
    }

    /// How many words follow this one in a line.
    pub(crate) fn words(&self, name: &str) -> Option<usize> {
        if let Some(setting) = self.value(name) {
            return Some(setting.words);
        }
        let repeat = self.repeats.iter().find(|repeat| repeat.name == name)?;
        Some(repeat.words)
    }

    /// The name of the next value in a line.
    pub(crate) fn next<'a>(&self, words: &mut Words<'a>) -> Result<Option<&'a str>, Mistake> {
        match words.next() {
            Some(name) if self.words(name).is_none() => Err(self.unknown(name)),
            name => Ok(name),
        }
    }

    pub(crate) fn needs(&self, name: &str) -> String {
        format!("{} needs {name}", self.called)
    }

    pub(crate) fn unknown(&self, name: &str) -> Mistake {
        let subject = match shapes::kind(self.name) {
            Some(_) => "this shape",
            None => self.called,
        };
        let values = self.values.iter().map(|value| value.property.name.as_str());
        let repeats = self.repeats.iter().map(|repeat| repeat.name);
        let names: Vec<&str> = values.chain(repeats).collect();
        let more = match self.name {
            "ladder" => "; its rails and rungs are boxes",
            "repeat" => "; for models, write repeat-model",
            _ => "",
        };
        let fix = format!("{} has {}{more}", self.called, listed(&names, "and"));
        Mistake::new(format!("{subject} has no {name:?}"), fix)
    }
}

/// Such as `a, b and c`.
pub(crate) fn listed(names: &[&str], last_word: &str) -> String {
    match names {
        [] => String::new(),
        [only] => only.to_string(),
        [first @ .., last] => format!("{} {last_word} {last}", first.join(", ")),
    }
}

impl Setting {
    fn new(name: &str, default: Value, words: usize, group: Group, description: &str) -> Self {
        Self {
            property: Property {
                name: name.into(),
                description: description.into(),
                default,
                role: Role::Setting,
                shared: false,
                allows: Allows::default(),
            },
            is_required: false,
            automatic: None,
            group,
            words,
            is_whole: false,
        }
    }

    fn required(mut self) -> Self {
        self.is_required = true;
        self
    }

    fn automatic(mut self, what: &'static str) -> Self {
        self.automatic = Some(what);
        self
    }

    fn whole(mut self) -> Self {
        self.is_whole = true;
        self
    }

    fn range(mut self, min: f64, max: f64) -> Self {
        let allows = &mut self.property.allows;
        (allows.min, allows.max) = (Some(min), Some(max));
        self
    }

    fn step(mut self, step: f64) -> Self {
        self.property.allows.step = Some(step);
        self
    }

    fn unit(mut self, unit: &str) -> Self {
        self.property.allows.unit = Some(unit.into());
        self
    }

    fn means(mut self, meaning: Meaning) -> Self {
        self.property.allows.meaning = Some(meaning);
        self
    }

    fn choices(mut self, choices: &[(&str, &str)]) -> Self {
        let choices = choices.iter().map(|(name, description)| Choice {
            name: name.to_string(),
            description: description.to_string(),
        });
        self.property.allows.choices = choices.collect();
        self
    }
}

const FAR: f64 = MAX_COORDINATE as f64;

fn number(name: &str, default: f64, group: Group, description: &str) -> Setting {
    Setting::new(name, default.into(), 1, group, description)
}

fn text(name: &str, default: &str, group: Group, description: &str) -> Setting {
    Setting::new(name, default.into(), 1, group, description)
}

fn vector(name: &str, default: [f32; 3], group: Group, description: &str) -> Setting {
    Setting::new(name, Vec3::from(default).into(), 3, group, description)
}

fn flag(name: &str, group: Group, description: &str) -> Setting {
    Setting::new(name, false.into(), 0, group, description)
}

fn length(name: &str, default: f64, group: Group, description: &str) -> Setting {
    number(name, default, group, description)
        .unit("m")
        .step(0.25)
}

fn angle(name: &str, default: f64, group: Group, description: &str) -> Setting {
    number(name, default, group, description)
        .range(-360.0, 360.0)
        .unit("degrees")
        .step(5.0)
}

fn place(name: &str, default: [f32; 3], description: &str) -> Setting {
    vector(name, default, Group::Place, description)
        .range(-FAR, FAR)
        .unit("m")
        .step(0.25)
        .means(Meaning::Place)
}

fn color(name: &str, default: [f32; 3], description: &str) -> Setting {
    vector(name, default, Group::Look, description)
        .range(0.0, 255.0)
        .step(1.0)
        .means(Meaning::Color)
}

fn brightness(description: &str) -> Setting {
    number("brightness", 1.0, Group::Look, description)
        .range(0.0, 100.0)
        .step(0.1)
}

fn texture(name: &str, description: &str) -> Setting {
    text(name, "", Group::Look, description).means(Meaning::Material)
}

fn tile(name: &str, description: &str) -> Setting {
    length(name, DEFAULT_TILE.into(), Group::Look, description).range(0.01, FAR)
}

const WHITE: [f32; 3] = [255.0; 3];

fn corners() -> [Setting; 2] {
    [
        place(
            "min",
            [0.0; 3],
            "The corner with the lowest numbers: west, south and below. Each must be lower than the one of max.",
        )
        .required(),
        place(
            "max",
            [1.0; 3],
            "The corner with the highest numbers: east, north and above.",
        )
        .required(),
    ]
}

fn material() -> Setting {
    texture(
        "texture",
        "The material or texture on all sides that have none of their own.",
    )
    .required()
}

/// How the texture lies.
fn lay() -> [Setting; 4] {
    [
        tile(
            "tile",
            "How many metres one copy of the texture covers. It replaces `fit`.",
        ),
        tile(
            "tile-v",
            "How many metres one copy of the texture covers from top to bottom, if that differs from `tile`. It replaces `fit`.",
        )
        .automatic("the same as `tile`"),
        flag(
            "fit",
            Group::Look,
            "Stretches the texture over each side exactly once, instead of `tile`, `tile-v` and `wrap`.",
        ),
        // A property has no pair of numbers.
        Setting::new(
            "shift",
            "0 0".into(),
            2,
            Group::Look,
            "Moves the texture along each side: two numbers, to the left and up, where 1 is a whole copy of it.",
        )
        .unit("copies"),
    ]
}

/// Of a shape around its middle, or of a model around its origin.
fn turns(what: &str, around: &str) -> [Setting; 3] {
    [
        angle(
            "turn",
            0.0,
            Group::Place,
            &format!("Turns the {what} around its {around}, counter-clockwise seen from above."),
        ),
        angle(
            "pitch",
            0.0,
            Group::Place,
            &format!("Tilts the {what} around its {around}, so that its +x side goes down."),
        ),
        angle(
            "roll",
            0.0,
            Group::Place,
            &format!("Tilts the {what} around its {around}, so that its +y side goes up."),
        ),
    ]
}

fn entity(what: &str) -> [Setting; 1] {
    [text(
        "entity",
        "",
        Group::Behavior,
        &format!(
            "The name of the entity that this {what} belongs to, such as a door. It moves with that entity."
        ),
    )
    .automatic("part of the world, and never moves")]
}

fn shadow() -> Setting {
    flag(
        "shadow",
        Group::Behavior,
        "Only for a shape of an entity, such as a door: it blocks light while it is where the map puts it, so the room behind it can be dark until it opens.",
    )
    .automatic("blocks light only if it belongs to no entity")
}

fn unseen() -> Setting {
    flag(
        "unseen",
        Group::Behavior,
        "Nobody sees the shape: it is not drawn, gets no light and casts no shadow. Players and everything else still stop at it. For the simple shapes inside a model with `solid none`, which can then be as large as the model. The editor shows its edges.",
    )
    .automatic("drawn with its texture")
}

fn sides(description: &str) -> Setting {
    let default = curves::DEFAULT_SIDES as f64;
    number("sides", default, Group::Shape, description)
        .range(3.0, curves::MAX_SIDES as f64)
        .step(1.0)
        .whole()
}

fn along() -> Setting {
    text("along", "z", Group::Shape, "The way it is long.").choices(&[
        ("x", "It lies, from west to east."),
        ("y", "It lies, from south to north."),
        ("z", "It stands upright."),
    ])
}

fn round() -> [Setting; 3] {
    const AUTOMATIC: &str = "round if each side turns by 45 degrees or less, and flat otherwise";
    let wrap = "How many copies of the texture fit around the curve. It replaces `fit`.";
    [
        flag(
            "smooth",
            Group::Look,
            "Lets light show it as round. It replaces `sharp`.",
        )
        .automatic(AUTOMATIC),
        flag(
            "sharp",
            Group::Look,
            "Lets light show each side as flat. It replaces `smooth`.",
        )
        .automatic(AUTOMATIC),
        number("wrap", 1.0, Group::Look, wrap)
            .range(1.0, shapes::MAX_WRAP as f64)
            .step(1.0)
            .whole()
            .automatic("as many as `tile` gives"),
    ]
}

fn slope(name: &str, description: &str, what: &str) -> Setting {
    let ways = [
        ("+x", "east"),
        ("-x", "west"),
        ("+y", "north"),
        ("-y", "south"),
    ];
    let ways = ways.map(|(name, way)| (name, format!("{what} towards the {way}.")));
    let ways = ways.each_ref().map(|(name, way)| (*name, way.as_str()));
    text(name, "+x", Group::Shape, description)
        .choices(&ways)
        .automatic("a wedge needs either `rises` or `drops`")
}

const fn repeat(name: &'static str, words: usize, description: &'static str) -> Repeat {
    Repeat {
        name,
        description,
        words,
    }
}

const ON: Repeat = repeat(
    "on",
    2,
    "The material or texture of a single side: the side, such as `+z`, and a name.",
);
const TILE_ON: Repeat = repeat(
    "tile-on",
    2,
    "How many metres one copy of the texture covers on a single side: the side and a number.",
);
const SHIFT_ON: Repeat = repeat(
    "shift-on",
    3,
    "Moves the texture on a single side: the side and two numbers, as for `shift`.",
);
/// Of a shape with flat sides.
const ON_SIDES: &[Repeat] = &[ON, TILE_ON, SHIFT_ON];
const HULL: &[Repeat] = &[
    repeat("at", 3, "A point of the shape. It needs 4 to 32 of them."),
    ON,
    TILE_ON,
    SHIFT_ON,
];
const PATH: &[Repeat] = &[
    repeat(
        "at",
        3,
        "A point of the path, in the order in which it goes. It needs at least 2, or 3 if it is closed.",
    ),
    repeat(
        "radius",
        1,
        "The radius in metres of the bend at the point before it. Without it, the bend is as large as fits.",
    ),
];

fn all() -> Vec<Statement> {
    let shape = |name, called, description, own: Vec<Setting>| Statement {
        name,
        description,
        values: [
            corners().to_vec(),
            vec![material()],
            own,
            lay().to_vec(),
            turns("shape", "middle").to_vec(),
            entity("shape").to_vec(),
            vec![shadow(), unseen()],
        ]
        .concat(),
        repeats: &[],
        called,
    };
    vec![
        Statement {
            name: "ambient",
            description: "Light that reaches everywhere, also into every shadow. A little is enough.",
            values: vec![
                color(
                    "ambient",
                    [25.0; 3],
                    "Its color. The brighter the color, the stronger the light.",
                )
                .required(),
            ],
            repeats: &[],
            called: "ambient light",
        },
        Statement {
            name: "light",
            description: "A lamp. It can't be seen itself, only the light that it gives.",
            values: light(),
            repeats: &[],
            called: "a light",
        },
        Statement {
            name: "sky",
            description: "Light from above, wherever the map is open, and what the sky looks like.",
            values: sky(),
            repeats: &[],
            called: "the sky",
        },
        Statement {
            name: "sun",
            description: "Light from one direction, wherever the map is open to it.",
            values: vec![
                vector(
                    "direction",
                    [-0.5, 0.5, -0.75],
                    Group::Place,
                    "The way the light goes. The last number is negative if the sun is above. Only the direction counts, not how long it is.",
                )
                .range(-1000.0, 1000.0)
                .step(0.05)
                .means(Meaning::Way)
                .required(),
                color("color", WHITE, "The color of its light."),
                brightness("How strong its light is."),
            ],
            repeats: &[],
            called: "the sun",
        },
        Statement {
            name: "spawn",
            description: "Where players start. A map needs at least one.",
            values: vec![
                place(
                    "at",
                    [0.0; 3],
                    "Where the feet of the player go. A standing player must fit there, with a floor somewhere below.",
                )
                .required(),
                angle("facing", 0.0, Group::Place, "Where the player looks at first.")
                    .means(Meaning::Facing),
            ],
            repeats: &[],
            called: "a spawn",
        },
        Statement {
            repeats: ON_SIDES,
            ..shape(
                "box",
                "a box",
                "A solid block, such as a wall or a floor.",
                Vec::new(),
            )
        },
        Statement {
            repeats: ON_SIDES,
            ..shape(
                "wedge",
                "a wedge",
                "A block with a slope, such as a ramp or a sloped ceiling.",
                wedge(),
            )
        },
        shape(
            "cylinder",
            "a cylinder",
            "A pillar, pipe or cone that fills the box between min and max.",
            [
                vec![
                    along(),
                    sides("How many flat sides go around it."),
                    number(
                        "top",
                        1.0,
                        Group::Shape,
                        "How wide the end with the higher coordinate is, compared with the other end. 0 is a tip.",
                    )
                    .range(0.0, 1.0)
                    .step(0.05),
                ],
                round().to_vec(),
            ]
            .concat(),
        ),
        shape(
            "arch",
            "an arch",
            "A bent wall, a vault or a ring. The box between min and max goes around the whole ring, also if only a part of it is there.",
            [arch(), round().to_vec()].concat(),
        ),
        shape(
            "sphere",
            "a sphere",
            "A ball that fills the box between min and max.",
            [
                vec![sides("How many flat sides go around it.")],
                round().to_vec(),
            ]
            .concat(),
        ),
        Statement {
            name: "hull",
            description: "The smallest shape without dents around 4 to 32 points, such as a rock.",
            values: [vec![material()], lay().to_vec(), entity("shape").to_vec(), vec![shadow(), unseen()]].concat(),
            repeats: HULL,
            called: "a hull",
        },
        Statement {
            name: "model",
            description: "A model from a file of the project, such as a barrel.",
            values: model(),
            repeats: &[],
            called: "a model",
        },
        Statement {
            name: "sprite",
            description: "A flat picture that always faces the camera, such as a glow or flare.",
            values: sprite(),
            repeats: &[],
            called: "a sprite",
        },
        Statement {
            name: "mark",
            description: "A fixed flat picture placed on a surface, such as a sign or stain.",
            values: mark(),
            repeats: &[],
            called: "a mark",
        },
        Statement {
            name: "ladder",
            description: "The space in front of the rungs, where players climb. It can't be seen, so build what players see from boxes.",
            values: [
                corners().to_vec(),
                vec![
                    angle(
                        "facing",
                        0.0,
                        Group::Place,
                        "Where a player looks who climbs it.",
                    )
                    .means(Meaning::Facing)
                    .required(),
                ],
            ]
            .concat(),
            repeats: &[],
            called: "a ladder",
        },
        Statement {
            name: "water",
            description: "A place full of water, where players swim. Its upper side is the surface.",
            values: [corners().to_vec(), water()].concat(),
            repeats: &[],
            called: "water",
        },
        Statement {
            name: "force",
            description: "A place that changes how players and loose things move in it: wind, a conveyor, a jump pad or another gravity. It can't be seen.",
            values: [corners().to_vec(), force()].concat(),
            repeats: &[],
            called: "a force",
        },
        Statement {
            name: "path",
            description: "A way through the map that something can follow, such as rails. It goes straight from point to point, with a round bend at each one. Nobody sees it.",
            values: vec![
                text(
                    "path",
                    "",
                    Group::Behavior,
                    "Its name. No other path of the map can have it.",
                )
                .required(),
                flag(
                    "closed",
                    Group::Shape,
                    "Goes on from the last point to the first one.",
                ),
            ],
            repeats: PATH,
            called: "a path",
        },
        Statement {
            name: "sweep",
            description: "A rectangle that is drawn along a path, such as a rail, a road or the wall of a tunnel.",
            values: sweep(),
            repeats: ON_SIDES,
            called: "a sweep",
        },
        Statement {
            name: "repeat",
            description: "A box that is there again and again along a path, such as sleepers. Each is turned to the path.",
            values: repeat_box(),
            repeats: ON_SIDES,
            called: "a repeat",
        },
        Statement {
            name: "repeat-model",
            description: "A model that is there again and again along a path, such as lamps. Each is turned to the path.",
            values: repeat_model(),
            repeats: &[],
            called: "a repeat-model",
        },
    ]
}

/// Which path something follows, and along which part of it.
fn on_path(name: &str) -> [Setting; 3] {
    let distance = |name, default, description| {
        length(name, default, Group::Place, description).range(0.0, sweeps::MAX_ALONG.into())
    };
    [
        text(
            name,
            "",
            Group::Place,
            "The name of the path that it follows.",
        )
        .means(Meaning::Path)
        .required(),
        distance(
            "from",
            0.0,
            "How many metres after the start of the path it begins.",
        ),
        distance(
            "to",
            1.0,
            "How many metres after the start of the path it ends.",
        )
        .automatic("at the end of the path"),
    ]
}

fn every() -> Setting {
    let description = "How many metres on the path it is from one to the next. This changes a little, so that they are even from end to end.";
    length("every", 1.0, Group::Place, description)
        .range(sweeps::MIN_EVERY.into(), FAR)
        .required()
}

fn sweep() -> Vec<Setting> {
    // A property has no pair of numbers.
    let corner = |name, default: &str, description| {
        Setting::new(name, default.into(), 2, Group::Shape, description)
            .unit("m")
            .required()
    };
    let round = round().into_iter();
    let round = round.filter(|setting| setting.property.name != "wrap");
    let own = vec![
        corner(
            "min",
            "-1 0",
            "Its lower right corner, as someone sees it who goes along the path: two numbers, how far it is to the left of the path and above it. Negative ones are to the right and below.",
        ),
        corner(
            "max",
            "1 1",
            "Its upper left corner, to the left of the path and above it.",
        ),
        material(),
        number(
            "sides",
            8.0,
            Group::Shape,
            "How many flat pieces a quarter of a circle has.",
        )
        .range(1.0, sweeps::MAX_SIDES as f64)
        .step(1.0)
        .whole()
        .automatic("as many as it takes to stay within 2 cm of the path"),
    ];
    [
        on_path("sweep").to_vec(),
        own,
        round.collect(),
        lay().to_vec(),
        entity("shape").to_vec(),
        vec![shadow(), unseen()],
    ]
    .concat()
}

fn repeat_box() -> Vec<Setting> {
    let corner = |name, default, description| {
        vector(name, default, Group::Shape, description)
            .range(-FAR, FAR)
            .unit("m")
            .step(0.25)
            .required()
    };
    let own = vec![
        every(),
        corner(
            "min",
            [-0.5, -0.5, 0.0],
            "The corner with the lowest numbers, as seen from the path: behind, to the right and below.",
        ),
        corner(
            "max",
            [0.5, 0.5, 1.0],
            "The corner with the highest numbers, as seen from the path: ahead, to the left and above.",
        ),
        material(),
    ];
    [
        on_path("repeat").to_vec(),
        own,
        lay().to_vec(),
        entity("shape").to_vec(),
        vec![shadow(), unseen()],
    ]
    .concat()
}

fn repeat_model() -> Vec<Setting> {
    let mut on_path = on_path("repeat-model").to_vec();
    on_path.push(every());
    on_path.extend(model().into_iter().map(|setting| {
        if setting.property.name != "at" {
            return setting;
        }
        vector(
            "at",
            [0.0; 3],
            Group::Place,
            "Where the origin of each goes, as seen from the path: ahead, to the left and above.",
        )
        .range(-FAR, FAR)
        .unit("m")
        .step(0.25)
    }));
    on_path
}

fn light() -> Vec<Setting> {
    vec![
        place(
            "at",
            [0.0, 0.0, 2.0],
            "Where the lamp is. It must not be inside a shape.",
        )
        .required(),
        color("color", WHITE, "The color of its light."),
        brightness(
            "How strong its light is. 1 shows a texture as it is, right next to the lamp. Rooms often need 2 to 10.",
        ),
        length("radius", 10.0, Group::Look, "How far away its light ends.")
            .range(0.01, FAR)
            .required(),
        length(
            "size",
            0.1,
            Group::Look,
            "The radius of the ball that shines. A larger one has softer shadows.",
        )
        .range(0.0, 10.0)
        .step(0.05),
        place(
            "toward",
            [0.0; 3],
            "Makes it a spotlight that points to this place.",
        )
        .automatic("it shines in all directions"),
        number(
            "cone",
            DEFAULT_CONE.into(),
            Group::Look,
            "How wide a spotlight is, from edge to edge. Only a light with `toward` can have it.",
        )
        .range(1.0, 180.0)
        .unit("degrees")
        .step(5.0),
        text(
            "entity",
            "",
            Group::Behavior,
            "The name of the entity that can change this light while the game runs, such as a lamp.",
        )
        .automatic("always shines the same"),
    ]
}

fn sky() -> Vec<Setting> {
    vec![
        color("color", WHITE, "The color of its light."),
        brightness("How strong its light is."),
        color(
            "top",
            [110.0, 156.0, 214.0],
            "The color that players see straight above. It doesn't change the light.",
        )
        .automatic("made from `color`"),
        color(
            "horizon",
            [236.0, 219.0, 194.0],
            "The color that players see at the horizon. It doesn't change the light.",
        )
        .automatic("made from `color`"),
        texture(
            "texture",
            "A picture that goes around the horizon, such as mountains and clouds.",
        )
        .automatic("no picture"),
    ]
}

fn wedge() -> Vec<Setting> {
    vec![
        slope(
            "rises",
            "Where the ramp gets higher. It replaces `drops`.",
            "It gets higher",
        ),
        slope(
            "drops",
            "Where the ceiling gets lower, for a slope below. It replaces `rises`.",
            "It gets lower",
        ),
        flag(
            "smooth",
            Group::Look,
            "Lets light show the slope as a quarter of a pipe, for rounding an edge. It replaces `sharp`.",
        ),
        flag(
            "sharp",
            Group::Look,
            "Lets light show the slope as flat, as it does anyway without `smooth`.",
        ),
    ]
}

fn arch() -> Vec<Setting> {
    let size =
        "How thick it is, from the inside to the outside. It must be less than half of the box.";
    vec![
        along(),
        angle(
            "from",
            0.0,
            Group::Shape,
            "The angle where it begins. If it stands, 0 is east and 90 is north. If it lies, 90 is up.",
        )
        .required(),
        angle(
            "to",
            180.0,
            Group::Shape,
            "The angle where it ends, 1 to 360 degrees more than `from`.",
        )
        .required(),
        length("thickness", 0.25, Group::Shape, size)
            .range(0.001, FAR)
            .step(0.05)
            .required(),
        sides("How many flat sides go along the part of the ring that is there."),
    ]
}

fn model() -> Vec<Setting> {
    let solids = Solid::ALL.map(|solid| {
        let description = match solid {
            Solid::Hull => "They bump into a close convex shape around it.",
            Solid::Box => "They bump into the box around it, which turns with it.",
            Solid::None => "They go through it, and so do shots.",
        };
        (solid.name(), description)
    });
    let own = vec![
        text(
            "model",
            "",
            Group::Look,
            "Its file, without the folder models and the ending: `furniture/chair` is `models/furniture/chair.glb`.",
        )
        .means(Meaning::Model)
        .required(),
        place("at", [0.0; 3], "Where the origin of the model goes.").required(),
    ];
    let more = vec![
        number(
            "scale",
            1.0,
            Group::Shape,
            "How many times as large it is as in its file.",
        )
        .range(0.01, 100.0)
        .step(0.1),
        text(
            "solid",
            Solid::default().name(),
            Group::Behavior,
            "What players bump into.",
        )
        .choices(&solids),
        text(
            "animation",
            "",
            Group::Behavior,
            "The animation of its file that it plays again and again, or `none` to stand still. Names with spaces need quotes.",
        )
        .automatic("all that it has, unless two change the same part of it"),
    ];
    let turns = turns("model", "origin").to_vec();
    [own, turns, more, entity("model").to_vec()].concat()
}

fn sprite() -> Vec<Setting> {
    let blends = SpriteBlend::ALL.map(|blend| {
        let description = match blend {
            SpriteBlend::Alpha => "Blends using its alpha.",
            SpriteBlend::Add => "Adds its color to what is behind, for glows.",
            SpriteBlend::Multiply => "Darkens what is behind by its color.",
        };
        (blend.name(), description)
    });
    vec![
        texture("sprite", "The material or texture to draw.").required(),
        place("at", [0.0; 3], "Where its middle is.").required(),
        length(
            "size",
            1.0,
            Group::Shape,
            "How wide it is, and how tall unless `height` says otherwise.",
        )
        .range(0.05, 100.0),
        length(
            "height",
            1.0,
            Group::Shape,
            "How tall it is, if that differs from `size`.",
        )
        .range(0.05, 100.0)
        .automatic("the same as `size`"),
        color(
            "color",
            WHITE,
            "Its red, green and blue tint, from 0 to 255.",
        ),
        number("alpha", 1.0, Group::Look, "How solid it is, from 0 to 1.")
            .range(0.0, 1.0)
            .step(0.05),
        brightness("How bright it is. 1 leaves it as it is, and more makes it brighter."),
        text(
            "blend",
            SpriteBlend::default().name(),
            Group::Look,
            "How it mixes with what is behind it.",
        )
        .choices(&blends),
    ]
}

fn mark() -> Vec<Setting> {
    [
        vec![
            texture("mark", "The material or texture to place on the surface.").required(),
            place("at", [0.0; 3], "A point on or close to the surface.").required(),
            vector(
                "facing",
                [0.0, 0.0, 1.0],
                Group::Place,
                "Direction straight out of the surface.",
            )
            .range(-1.0, 1.0)
            .step(0.1)
            .required(),
            length("size", 1.0, Group::Shape, "How wide and tall it is.").range(0.05, 100.0),
            angle(
                "turn",
                0.0,
                Group::Place,
                "Turns the mark around `facing`, counter-clockwise when looking at it.",
            ),
        ],
        entity("mark").to_vec(),
    ]
    .concat()
}

fn switch() -> Setting {
    text(
        "switch",
        "",
        Group::Behavior,
        "The name of the entity that decides how strong it is while the game runs, such as a flow or a fan.",
    )
    .automatic("always as strong as it says")
}

fn force() -> Vec<Setting> {
    let way = |name, most: f32, unit, step, description| {
        vector(name, [0.0; 3], Group::Behavior, description)
            .range(-f64::from(most), most.into())
            .unit(unit)
            .step(step)
            .means(Meaning::Way)
    };
    vec![
        way(
            "push",
            MAX_PUSH,
            "m/s²",
            1.0,
            "Wind: where it pushes, and how much speed it gives every second. More than 20.3 upwards lifts players. On the ground, a push of 4 moves them at 1 metre a second.",
        ),
        way(
            "throw",
            MAX_THROW,
            "m/s",
            0.5,
            "A jump pad: where it throws whatever touches it, and how fast.",
        ),
        way(
            "carry",
            MAX_CARRY,
            "m/s",
            0.25,
            "A conveyor: where it carries whatever stands on the ground, and how fast. Level, so the third number is 0.",
        ),
        number(
            "gravity",
            1.0,
            Group::Behavior,
            "How strong gravity is, compared to elsewhere. With half of it, players jump twice as high.",
        )
        .range(0.0, MAX_GRAVITY.into())
        .step(0.1),
        text(
            "entity",
            "",
            Group::Behavior,
            "The name of an entity with shapes that takes it along, such as a wagon or a lift. It turns with that too.",
        )
        .automatic("stays where it is"),
        switch(),
    ]
}

fn water() -> Vec<Setting> {
    let liquids = Liquid::ALL.map(|liquid| {
        let description = match liquid {
            Liquid::Water => "Players swim in it easily.",
            Liquid::Slime => "Thicker than water, so players swim more slowly.",
            Liquid::Lava => "Very thick. It hurts nobody by itself, but a script can change that.",
        };
        (liquid.name(), description)
    });
    vec![
        texture("texture", "The material or texture of its surface.").required(),
        tile("tile", "How many metres one copy of the texture covers."),
        text(
            "liquid",
            Liquid::default().name(),
            Group::Behavior,
            "What it is. Scripts can ask for it, and it decides how thick it is.",
        )
        .choices(&liquids),
        number(
            "drag",
            Liquid::default().drag().into(),
            Group::Behavior,
            "How thick it is. Twice as much makes swimmers half as fast.",
        )
        .range(0.5, 10.0)
        .step(0.1)
        .automatic("1 for water, 1.5 for slime and 3 for lava"),
        vector(
            "current",
            [0.0; 3],
            Group::Behavior,
            "Where it carries players and pieces, and how fast. At most 5 metres a second in all.",
        )
        .range(-f64::from(MAX_CURRENT), MAX_CURRENT.into())
        .unit("m/s")
        .step(0.25)
        .means(Meaning::Way),
        switch(),
    ]
}
