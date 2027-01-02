// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The game itself.
//!
//! Lengths are in metres, angles in radians, and times in ticks, of which 60 make a second.
//! A time at which something happened counts from the beginning of the map. Speeds of what
//! moves by itself are for one tick, and all others for one second.

use crate::part::{choice, record, word};
use crate::{Apart, Error, Node, Notes, Part, Writer};

/// East, north and up.
pub type Vector = [f32; 3];
/// A turn as a quaternion, with the real part last.
pub type Quaternion = [f32; 4];

const ZERO: Vector = [0.0; 3];
const NO_TURN: Quaternion = [0.0, 0.0, 0.0, 1.0];

record! {
    /// A game that goes on. The list of entities has an order, and everything refers to an
    /// entity by its position there, from 0. Whatever is not in it was removed, and each of
    /// those has a number of its own beyond the list, also if only one thing refers to it.
    State {
        /// The map as it was.
        map: Map,
        /// The types of the entities.
        types: Vec<Type> = Vec::new(),
        /// The oldest first.
        entities: Vec<Entity> = Vec::new(),
        /// What belongs to no entity.
        world: World,
        /// Who played. The present Isotope saves at most one.
        players: Vec<Player> = Vec::new(),
        /// Who has fallen, and what was left behind. The oldest first.
        bodies: Apart<Vec<Body>> = Apart(Vec::new()),
    }
}

record! {
    /// What is needed to compare the map with the present one.
    Map {
        /// Of its file. If it is the same, so is the map.
        checksum: u64 = 0,
        /// The number for saved games that its author gave it.
        saves: u32 = 0,
        /// Every entity that it had at the beginning, in its order.
        entities: Vec<MapEntity> = Vec::new(),
    }
}

record! {
    /// How an entity of the map can be recognized: by its type and name, or else by its type
    /// and checksum. Several that are alike count in their order.
    MapEntity {
        /// The position of its type in the list of types.
        kind: u32,
        /// The name that the map gave it.
        name: String = String::new(),
        /// Of everything that the map says about it, if it has no name.
        checksum: u64 = 0,
        /// What became of it.
        entity: Ref,
    }
}

record! {
    /// A type of entities.
    Type {
        /// Its name.
        name: String,
        /// The names of its properties.
        properties: Vec<String> = Vec::new(),
    }
}

record! {
    /// An entity that is there.
    Entity {
        /// The position of its type in the list of types.
        kind: u32,
        /// Its name.
        name: String = String::new(),
        /// The value of each property, in the order of its type.
        values: Vec<Value> = Vec::new(),
        /// If the map gave it shapes.
        shapes: Option<Shapes> = None,
        /// Whether its logic has not run yet.
        starts: bool = false,
        /// Something activated it, and its logic doesn't know yet.
        activated: bool = false,
        /// Someone pressed it, and its logic doesn't know yet.
        pressed: bool = false,
        /// Someone let it go, and its logic doesn't know yet.
        released: bool = false,
        /// Who used or touched it last.
        user: Option<Who> = None,
        /// Something was in its way, and its logic doesn't know yet.
        blocked: bool = false,
        /// Another entity changed a property, and its logic doesn't know yet.
        changed: bool = false,
        /// The movement that its logic has already seen at its end.
        arrived: Option<Motion> = None,
        /// Who touched it at the last step, so that only others are news.
        touching: Vec<Who> = Vec::new(),
        /// Who stood on it at the last step.
        riding: Vec<Who> = Vec::new(),
        /// Who struck it, as far as its logic doesn't know.
        strikes: Vec<Strike> = Vec::new(),
        /// How strong all blows together were.
        blow_strength: f32 = 0.0,
        /// Where all blows together push it.
        blow_push: Vector = ZERO,
        /// How many of the last messages it has not heard.
        unheard: u32 = 0,
        /// What something hit that it launched, as far as its logic doesn't know.
        hits: Vec<Hit> = Vec::new(),
        /// What it launched and is gone, as far as its logic doesn't know.
        ends: Vec<End> = Vec::new(),
    }
}

record! {
    /// What the shapes of an entity do. Which ones they are, the map knows.
    Shapes {
        /// Where they are, and how they move.
        motion: Motion,
        /// They have just got to where they are, without a way.
        jumped: bool = false,
        /// Nobody sees them.
        hidden: bool = false,
        /// They can be touched.
        solid: bool = true,
        /// Something was in their way at the last step.
        blocked: bool = false,
        /// They can be pushed.
        loose: bool = false,
        /// Who carries them.
        carried_by: Option<Who> = None,
        /// How they fall, turn and slide, if they do that by themselves.
        free: Option<Free> = None,
        /// When someone last pushed down what can be pressed.
        pressed: Option<u32> = None,
        /// Whom they follow along a path.
        follows: Option<Follows> = None,
    }
}

record! {
    /// How something moves that turns and falls freely.
    Free {
        /// Metres per second.
        velocity: Vector = ZERO,
        /// Around this direction, as many radians per second as it is long.
        spin: Vector = ZERO,
        /// It is in water.
        floats: bool = false,
        /// It lies still.
        rests: bool = false,
    }
}

choice! {
    /// A movement. Everything about it is known when it begins.
    Motion {
        /// It stays.
        "still" = Still(Pose),
        /// On a straight line at an even speed.
        "line" = Line(Line),
        /// Around an axis at an even speed.
        "turn" = Turn(Turn),
        /// Along a path of the map.
        "follow" = Follow(Follow),
        /// On a straight line, and turning meanwhile.
        "tumble" = Tumble(Tumble),
        /// It has broken and is gone.
        "broken" = Broken(Broken),
    }
}

record! {
    /// How far shapes are from where the map puts them.
    Pose {
        /// How far they are moved.
        place: Vector = ZERO,
        /// How they are turned around the pivot.
        turn: Quaternion = NO_TURN,
        /// A place in the map, before they are moved.
        pivot: Vector = ZERO,
    }
}

record! {
    /// On a straight line at an even speed.
    Line {
        /// At the start.
        from: Pose,
        /// Its place at the end.
        to: Vector,
        /// When it starts.
        start: u32,
        /// How long it takes.
        ticks: u32,
    }
}

record! {
    /// Around an axis at an even speed.
    Turn {
        /// At the angle 0. It turns around the pivot.
        base: Pose,
        /// 1 long. Seen against it, angles go to the left.
        axis: Vector,
        /// The angle at the start.
        from: f32,
        /// The angle at the end, or infinite.
        to: f32,
        /// When it starts.
        start: u32,
        /// For each tick.
        speed: f32,
    }
}

record! {
    /// Along a path of the map. It gets faster evenly, and slows down in time.
    Follow {
        /// The name of the path.
        path: String,
        /// The distance on the path `home_path` that belongs to where the map puts it.
        home: f64 = 0.0,
        /// The name of the path that it was on first. Without one, it is still there.
        home_path: Option<String> = None,
        /// The distance on the path at the start.
        from: f64,
        /// The distance at the end, or infinite.
        to: f64,
        /// When it starts.
        start: u32,
        /// How fast it is at the start, for each tick.
        enter: f32,
        /// The fastest that it gets.
        speed: f32,
        /// How much faster or slower it gets in a tick.
        gain: f32,
        /// How far apart the two places are that touch the path.
        axles: f32 = 0.0,
        /// How it turns with the path.
        faces: Faces = Faces::Nowhere,
    }
}

word! {
    /// How something turns with its path.
    Faces {
        /// Not at all.
        "nowhere" = Nowhere,
        /// Only to the sides, and stays level.
        "sides" = Sides,
        /// Also uphill and downhill.
        "everywhere" = Everywhere,
    }
}

record! {
    /// On a straight line, and turning meanwhile.
    Tumble {
        /// At the start.
        from: Pose,
        /// Its place at the end.
        to: Vector,
        /// How it is turned at the end.
        turn: Quaternion,
        /// When it starts.
        start: u32,
        /// How long it takes.
        ticks: u32,
    }
}

record! {
    /// It has broken and is gone.
    Broken {
        /// Where that was.
        pose: Pose,
        /// When that was.
        tick: u32,
    }
}

record! {
    /// How something follows another one along its path.
    Follows {
        /// The one in front.
        leader: Ref,
        /// How far behind, along the path. 0 for as far as they were apart.
        distance: f64 = 0.0,
        /// How far apart the two places are that touch the path, if not as for the leader.
        axles: Option<f32> = None,
        /// How it turns with the path, if not as the leader.
        faces: Option<Faces> = None,
        /// Where it is, once the leader is on a path.
        spot: Option<Spot> = None,
    }
}

record! {
    /// Where something is on the path of its leader.
    Spot {
        /// The name of the path.
        path: String,
        /// The distance on the path `home_path` that belongs to where the map puts it.
        home: f64 = 0.0,
        /// The name of the path that it was on first. Without one, it is still there.
        home_path: Option<String> = None,
        /// How far behind the leader it stays.
        behind: f64,
    }
}

record! {
    /// A blow that someone gave an entity.
    Strike {
        /// Who did it, if a player did.
        by: Option<Who> = None,
        /// How strong it was.
        strength: f32,
    }
}

record! {
    /// What something hit that flew.
    Hit {
        /// The number of what flew.
        flight: u32,
        /// Where that was.
        place: Vector,
        /// The entity that it hit.
        entity: Option<Ref> = None,
        /// The player whom it hit.
        player: Option<Who> = None,
    }
}

record! {
    /// Something that flew and is gone.
    End {
        /// The number of what flew.
        flight: u32,
        /// Where it ended.
        place: Vector,
    }
}

record! {
    /// What belongs to no entity.
    World {
        /// How long the map has run.
        ticks: u64,
        /// What the next random numbers are made from.
        random: u64 = 0,
        /// The music that entities play. The last one is heard.
        music: Vec<Music> = Vec::new(),
        /// How entities switch the lights of the map that belong to them.
        shines: Vec<Shine> = Vec::new(),
        /// How strong the forces and currents are that entities switch.
        strengths: Vec<Strength> = Vec::new(),
        /// Lights that move.
        lights: Apart<Vec<Light>> = Apart(Vec::new()),
        /// Sounds that go on.
        sounds: Apart<Vec<Sound>> = Apart(Vec::new()),
        /// Areas with a sound or an echo.
        areas: Apart<Vec<Area>> = Apart(Vec::new()),
        /// What everyone has on the screen.
        texts: Apart<Vec<Text>> = Apart(Vec::new()),
        /// What scripts told each other, and somebody has not heard.
        messages: Vec<Message> = Vec::new(),
        /// What flies. The oldest first.
        flights: Vec<Flight> = Vec::new(),
        /// The number that the next one gets.
        next_flight: u32 = 0,
    }
}

record! {
    /// Music that an entity plays.
    Music {
        /// Who plays it.
        entity: Ref,
        /// Its name.
        track: String,
    }
}

record! {
    /// How the lights of an entity shine.
    Shine {
        /// Whose lights they are.
        entity: Ref,
        /// 10 for each second, from `a` for dark to `z` for twice as bright.
        letters: String,
    }
}

record! {
    /// How strong the forces and currents of an entity are.
    Strength {
        /// Whose they are.
        entity: Ref,
        /// At the start. 1 is as the map says.
        from: f32,
        /// At the end.
        to: f32,
        /// When it starts to change.
        start: u32 = 0,
        /// How long it takes.
        ticks: u16 = 0,
    }
}

choice! {
    /// Who has a light or a sound.
    Owner {
        /// A player.
        "player" = Player(Who),
        /// An entity.
        "entity" = Entity(Ref),
    }
}

choice! {
    /// What a light or a sound goes along with.
    Carrier {
        /// A player.
        "player" = Player(Who),
        /// The shapes of an entity.
        "entity" = Entity(Ref),
        /// Nothing. It stays here.
        "place" = Place(Vector),
    }
}

record! {
    /// A light that moves.
    Light {
        /// Who has it.
        owner: Owner,
        /// What it goes along with.
        carrier: Carrier,
        /// Since when.
        since: u32,
        /// Red, green and blue in sRGB.
        color: [u8; 3],
        /// 1 shows a texture as it is, right next to the light.
        brightness: f32,
        /// How far away it ends.
        radius: f32,
        /// Seen from its carrier.
        offset: Vector = ZERO,
        /// Without one, it shines in all directions.
        beam: Option<Beam> = None,
    }
}

record! {
    /// Where a light shines.
    Beam {
        /// From edge to edge, in degrees.
        angle: f32,
        /// Where it points.
        direction: Vector,
    }
}

record! {
    /// A sound that goes on.
    Sound {
        /// Who has it.
        owner: Owner,
        /// What it goes along with.
        carrier: Carrier,
        /// Its name.
        name: String,
        /// How far away it is heard.
        range: f32,
        /// 1 is as loud as the file.
        volume: f32,
        /// How long it takes to begin and to end, in seconds.
        fade: f32,
    }
}

record! {
    /// An area with a sound or an echo.
    Area {
        /// Whose it is.
        entity: Ref,
        /// Two corners that lie opposite.
        corners: [Vector; 2],
        /// The name of its sound.
        sound: Option<String> = None,
        /// 1 is as loud as the file.
        volume: f32,
        /// From 0 to 1.
        echo: f32,
        /// How long it takes to begin and to end, in seconds.
        fade: f32,
    }
}

record! {
    /// A text that stays on the screen.
    Text {
        /// Where it is.
        place: ScreenPlace,
        /// What it says.
        text: String,
    }
}

word! {
    /// Where on the screen a text is.
    ScreenPlace {
        /// In the corner.
        "top left" = TopLeft,
        /// In the middle of the upper edge.
        "top" = Top,
        /// In the corner.
        "top right" = TopRight,
        /// In the corner.
        "bottom left" = BottomLeft,
        /// In the middle of the lower edge.
        "bottom" = Bottom,
        /// In the corner.
        "bottom right" = BottomRight,
    }
}

record! {
    /// What scripts tell each other.
    Message {
        /// Its name.
        name: String,
        /// What comes with it.
        values: Vec<Detail> = Vec::new(),
    }
}

choice! {
    /// Something that comes with a message.
    Detail {
        /// A player.
        "player" = Player(Who),
        /// Anything else.
        "value" = Value(Value),
    }
}

record! {
    /// Something that flies.
    Flight {
        /// Its number. Later ones have higher ones.
        number: u32,
        /// The name of its model.
        model: String,
        /// Where it began.
        position: Vector,
        /// How fast it was there.
        velocity: Vector,
        /// The player who launched it.
        by: Option<Who> = None,
        /// The entity that hears what becomes of it.
        owner: Option<Ref> = None,
        /// It falls.
        falls: bool = false,
        /// It bounces.
        bounces: bool = false,
        /// How long it flies at most.
        after_ticks: Option<u32> = None,
        /// Where the present part of its way began.
        from: Vector,
        /// How fast it was there.
        from_velocity: Vector,
        /// How much it falls there, from 0 to 1.
        fall: f32,
        /// When that was.
        start: u32,
        /// Goes up with each part, and begins again after 255.
        part: u8 = 0,
        /// When it was launched.
        since: u32,
        /// It lies still.
        rests: bool = false,
    }
}

record! {
    /// Someone who plays.
    Player {
        /// Where their feet are.
        position: Vector,
        /// How fast they are.
        velocity: Vector = ZERO,
        /// Where they look, to the left of east.
        yaw: f32 = 0.0,
        /// Where they look, upwards.
        pitch: f32 = 0.0,
        /// How they walk, ahead and to the right, as far as -127 to 127.
        walk: [i8; 2] = [0; 2],
        /// They stand on something.
        on_ground: bool = false,
        /// They crouch.
        ducked: bool = false,
        /// They hold the key to jump.
        jump_held: bool = false,
        /// They have left a ladder, and get on it again once they have let go.
        off_ladder: bool = false,
        /// They hold the key to use something.
        use_held: bool = false,
        /// What they use.
        uses: Option<Ref> = None,
        /// The name of what they hold.
        holds: Option<String> = None,
        /// What the script of an item remembers.
        item: Option<Item> = None,
        /// What they control.
        controls: Option<Control> = None,
        /// What only they have on the screen.
        texts: Apart<Vec<Text>> = Apart(Vec::new()),
    }
}

record! {
    /// What the script of an item remembers.
    Item {
        /// The name of the item.
        name: String,
        /// Its numbers by their names.
        values: std::collections::BTreeMap<String, f32> = Default::default(),
        /// How far it is turned upwards.
        tilt_up: f32 = 0.0,
        /// How far it is turned to the left.
        tilt_left: f32 = 0.0,
        /// For how many ticks they hold it.
        age: u32 = 0,
        /// How many steps of its script are still to come.
        late: u8 = 0,
        /// The names of the actions that they hold.
        held: Vec<String> = Vec::new(),
        /// Of those that don't count until they let go of them.
        blocked: Vec<String> = Vec::new(),
    }
}

record! {
    /// What a player controls instead of themselves.
    Control {
        /// What it is.
        entity: Ref,
        /// Where they see from, as if its shapes were where the map puts them.
        camera: Option<Vector> = None,
        /// How far they can look around.
        limits: Option<Limits> = None,
        /// Where they looked before: to the left of east, and upwards.
        before: Option<[f32; 2]> = None,
    }
}

record! {
    /// How far someone can look around.
    Limits {
        /// The middle, to the left of east.
        yaw: f32,
        /// The middle, upwards.
        pitch: f32,
        /// How far to each side.
        aside: f32,
        /// How far up and down.
        upward: f32,
    }
}

record! {
    /// Someone who has fallen, or a body that was left behind.
    Body {
        /// It is the player. Otherwise it was left behind.
        is_player: bool = false,
        /// How long one that was left behind stays.
        left: u32 = 0,
        /// Each after the one that it hangs on.
        parts: Vec<BodyPart>,
    }
}

record! {
    /// A part of a body.
    BodyPart {
        /// Where its middle is.
        position: Vector,
        /// How it is turned.
        turn: Quaternion = NO_TURN,
        /// Metres per second.
        velocity: Vector = ZERO,
        /// Around this direction, as many radians per second as it is long.
        spin: Vector = ZERO,
    }
}

/// An entity: its position in the list of entities, or a number beyond if it was removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Ref(pub u32);

impl Part for Ref {
    fn write(&self, w: &mut Writer) {
        w.whole(self.0.into());
    }
    fn read(node: Node, notes: &mut Notes) -> Result<Self, Error> {
        u32::read(node, notes).map(Self)
    }
    fn is_same(&self, other: &Self) -> bool {
        self == other
    }
    fn kind() -> String {
        "entity".into()
    }
}

/// A player. In a file, the position in the list of players, or `"left"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Player(u32),
    /// Someone who doesn't play any more.
    Left,
}

impl Part for Who {
    fn write(&self, w: &mut Writer) {
        match self {
            Self::Player(position) => w.whole((*position).into()),
            Self::Left => w.text("left"),
        }
    }
    fn read(node: Node, notes: &mut Notes) -> Result<Self, Error> {
        match node {
            Node::Text(text) if text == "left" => Ok(Self::Left),
            node => u32::read(node, notes).map(Self::Player),
        }
    }
    fn is_same(&self, other: &Self) -> bool {
        self == other
    }
    fn kind() -> String {
        "player or \"left\"".into()
    }
}

/// What a property or a message holds, each in its own way: a yes or no, a number, a text,
/// a list of three numbers, or a map `{"entity": ...}` for an entity or none.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Number(f64),
    Text(String),
    Vector(Vector),
    Entity(Option<Ref>),
}

impl Part for Value {
    fn write(&self, w: &mut Writer) {
        match self {
            Self::Bool(value) => value.write(w),
            Self::Number(value) => value.write(w),
            Self::Text(value) => value.write(w),
            Self::Vector(value) => value.write(w),
            Self::Entity(value) => {
                w.map(1);
                w.name("entity");
                value.write(w);
            }
        }
    }
    fn read(node: Node, notes: &mut Notes) -> Result<Self, Error> {
        match node {
            Node::Bool(value) => Ok(Self::Bool(value)),
            Node::Float(value) => Ok(Self::Number(value)),
            Node::Text(text) => Ok(Self::Text(text.into())),
            node @ Node::List(_) => Part::read(node, notes).map(Self::Vector),
            mut node => {
                let entity = node.take("entity");
                let entity = entity.ok_or(Error::new("a value is of no known kind"))?;
                Part::read(entity, notes).map(Self::Entity)
            }
        }
    }
    fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Number(a), Self::Number(b)) => a.is_same(b),
            (Self::Text(a), Self::Text(b)) => a == b,
            (Self::Vector(a), Self::Vector(b)) => a.is_same(b),
            (Self::Entity(a), Self::Entity(b)) => a == b,
            _ => false,
        }
    }
    fn kind() -> String {
        "value (yes or no, precise number, text, 3 x number, or {\"entity\": entity, or null})"
            .into()
    }
}
