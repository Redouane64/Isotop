// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the animations of a model are for: which one shows each way to move, how
//! they fade into each other, which play only on a part of the body, and what
//! happens at some of their moments. A text file beside the model can say so, and
//! `docs/models.md` describes it.
//!
//! Servers and clients use this in the same way, so that they agree on every pose.

mod acting;
mod adjusting;
mod file;

pub use acting::{Act, Acting, Acts};
pub use adjusting::{About, Adjust, Adjustment, Adjustments, Ground, Posing, Situation, Surface};

use adjusting::{Entry, Fitted};
use assets::{Animation, Asset, Assets, Error, Model, Playing, Pose, Skeleton};
use std::sync::Arc;

/// What other players look like, if the project has it.
pub const PLAYER_MODEL: &str = "models/player.glb";

/// Far more than the text file about a model needs.
pub const MAX_FILE_BYTES: usize = 64 * 1024;
/// More would only cost time.
pub const MAX_ADJUSTMENTS: usize = 16;
/// Longer fades would not fit into what the server tells about them, in seconds.
pub const MAX_FADE: f64 = 0.5;
/// In metres a second.
pub const MAX_SPEED: f64 = 100.0;
pub const MAX_EVENTS: usize = 16;
/// Each has a number in a byte, and 0 stands for none.
pub const MAX_ACTIONS: usize = u8::MAX as usize;
/// Models that lend animations.
pub const MAX_SHARED: usize = 16;

/// How long an animation takes to become the next one, in seconds.
const FADE: f64 = 0.2;

/// Of a program without modules for them.
static NO_ADJUSTMENTS: Adjustments = Adjustments::NONE;

/// The ways to move that the engine knows.
pub const MOVES: [&str; 7] = [
    "idle",
    "walk",
    "run",
    "crouch_idle",
    "crouch_walk",
    "jump",
    "climb",
];

/// How a model shows one way to move.
#[derive(Clone, Debug, PartialEq)]
pub struct Move {
    /// The animation of the model.
    animation: String,
    /// How long that takes, in seconds.
    pub seconds: f64,
    /// The speed it was made for, in metres a second. 0 for what plays the same at
    /// any speed.
    pub speed: f64,
    fade: f64,
    /// Other fades, from the moves with these positions in [`MOVES`].
    fade_from: [Option<f64>; MOVES.len()],
    /// Those of the animation if the text file doesn't say.
    events: Option<Vec<Event>>,
}

/// Something that happens at a moment of an animation.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// Seconds from its start.
    pub at: f64,
    /// The name of a sound of the project.
    pub sound: String,
}

/// What a game lets someone do on top of how they move, such as reloading.
#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub name: String,
    animation: String,
    /// It moves only these bones and those that hang on them. All if empty.
    bones: Vec<String>,
    /// As the animation does if the text file doesn't say.
    repeats: Option<bool>,
    fade: f64,
    /// The same.
    events: Option<Vec<Event>>,
    seconds: f64,
    /// For each bone of the skeleton, whether it moves it.
    moves: Vec<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnimationSet {
    /// In the order of [`MOVES`].
    moves: [Move; MOVES.len()],
    actions: Vec<Action>,
    /// The names of the models that lend their animations.
    shared: Vec<String>,
    /// What changes poses after them, in this order.
    adjust: Vec<Entry>,
    /// Those that fit the skeleton.
    adjustments: Vec<Fitted>,
}

/// What players look like.
#[derive(Clone, Debug, Default)]
pub struct Look {
    /// `None` if the project has none, or none that can be used.
    pub model: Option<Arc<Model>>,
    pub animations: Arc<AnimationSet>,
}

impl Default for AnimationSet {
    fn default() -> Self {
        let moves = [
            ("idle", 1.0, 0.0),
            ("walk", 0.9, 1.33),
            ("run", 0.6, 8.13),
            ("crouch_idle", 1.0, 0.0),
            ("crouch_walk", 0.6, 2.71),
            ("jump", 1.0, 0.0),
            ("climb", 0.6, 1.67),
        ];
        let moves = moves.map(|(name, seconds, speed)| Move {
            animation: name.into(),
            seconds,
            speed,
            fade: FADE,
            fade_from: [None; MOVES.len()],
            events: None,
        });
        Self {
            moves,
            actions: Vec::new(),
            shared: Vec::new(),
            adjust: Vec::new(),
            adjustments: Vec::new(),
        }
    }
}

impl AnimationSet {
    /// Changes what a text file names, or nothing if that has a mistake.
    pub fn change(&mut self, file: &[u8]) -> Result<(), project::Error> {
        *self = file::changed(self, file)?;
        Ok(())
    }

    /// The names of the models that lend their animations.
    pub fn shared(&self) -> &[String] {
        &self.shared
    }

    /// The names of the sounds that its events play. Those that only the model knows are
    /// there after [`Self::fit`].
    pub fn sounds(&self) -> impl Iterator<Item = &str> {
        let moves = self.moves.iter().flat_map(Move::events);
        let actions = self.actions.iter().flat_map(Action::events);
        moves.chain(actions).map(|event| event.sound.as_str())
    }

    /// Takes from the model how long the animations are, and what the text file doesn't
    /// say: whether they repeat, and their events. Returns what the model lacks.
    pub fn fit(&mut self, skeleton: &Skeleton) -> Vec<String> {
        let mut missing = Vec::new();
        let find = |name: &str| skeleton.animations.iter().find(|a| a.name == name);
        let length = |animation: &Animation| f64::from(animation.seconds());
        for shown in &mut self.moves {
            // Without it, the model stands still, which the documentation says.
            let Some(animation) = find(&shown.animation) else {
                continue;
            };
            let seconds = length(animation);
            if seconds > 0.0 {
                shown.seconds = seconds;
            }
            shown.events.get_or_insert_with(|| file::events(animation));
        }
        for action in &mut self.actions {
            let Some(animation) = find(&action.animation) else {
                missing.push(format!("the animation \"{}\"", action.animation));
                action.seconds = 0.0;
                continue;
            };
            action.seconds = length(animation);
            action.repeats.get_or_insert(animation.repeats);
            action.events.get_or_insert_with(|| file::events(animation));
            let named = |name: &String| skeleton.bones.iter().any(|bone| bone.name == *name);
            let unknown = action.bones.iter().filter(|name| !named(name));
            missing.extend(unknown.map(|name| format!("the bone \"{name}\"")));
            action.moves.clear();
            for bone in &skeleton.bones {
                let hangs = (bone.parent).is_some_and(|parent| action.moves[usize::from(parent)]);
                let moves = action.bones.is_empty() || hangs || action.bones.contains(&bone.name);
                action.moves.push(moves);
            }
        }
        missing
    }

    /// The way to move with this name, one of [`MOVES`].
    pub fn way(&self, name: &str) -> &Move {
        let index = MOVES.iter().position(|other| *other == name);
        &self.moves[index.unwrap_or(0)]
    }

    /// The animation of the model for a way to move. Others have their own name.
    fn animation<'a>(&'a self, name: &'a str) -> &'a str {
        match MOVES.contains(&name) {
            true => &self.way(name).animation,
            false => name,
        }
    }

    /// How long one way to move takes to become another, in seconds.
    pub fn fade(&self, from: &str, to: &str) -> f64 {
        let to = self.way(to);
        let from = MOVES.iter().position(|other| *other == from);
        let own = from.and_then(|from| to.fade_from[from]);
        own.unwrap_or(to.fade)
    }

    /// `None` for 0 and for numbers that this model doesn't have.
    pub fn action(&self, number: u8) -> Option<&Action> {
        self.actions.get(usize::from(number).checked_sub(1)?)
    }

    pub fn action_number(&self, name: &str) -> Option<u8> {
        let index = self.actions.iter().position(|action| action.name == name)?;
        Some(index as u8 + 1)
    }

    pub fn actions(&self) -> &[Action] {
        &self.actions
    }

    /// The pose of someone who moves like this, and does that on top of it.
    pub fn pose(&self, skeleton: &Skeleton, playing: &[Playing], acting: &[Acting]) -> Pose {
        let body = skeleton.mixed_pose_of(playing, |name| self.animation(name));
        let mut pose = body.clone();
        for act in acting {
            let Some(action) = self.action(act.action) else {
                pose.mix(&body, act.share); // It ends.
                continue;
            };
            let mut animations = skeleton.animations.iter();
            let Some(animation) = animations.find(|a| a.name == action.animation) else {
                continue;
            };
            let second = match action.repeats() && action.seconds > 0.0 {
                true => act.seconds.rem_euclid(action.seconds),
                false => act.seconds,
            };
            let mut next = skeleton.pose(Some(animation), second as f32);
            next.keep(&body, animation, |bone| {
                !action.moves.get(bone).copied().unwrap_or(false)
            });
            pose.mix(&next, act.share);
        }
        pose
    }
}

impl Move {
    pub fn events(&self) -> &[Event] {
        self.events.as_deref().unwrap_or_default()
    }
}

impl Action {
    /// Whether it goes on until something else ends it.
    pub fn repeats(&self) -> bool {
        self.repeats.unwrap_or(false)
    }

    pub fn events(&self) -> &[Event] {
        self.events.as_deref().unwrap_or_default()
    }

    /// How long it takes, without the time in which it fades out. `None` if it goes on
    /// until something else ends it.
    pub fn ends_after(&self) -> Option<f64> {
        (!self.repeats()).then(|| (self.seconds - self.fade).max(0.0))
    }
}

impl Look {
    /// Of the players in a project. What is wrong with a file is in the log.
    pub fn load(assets: &Assets) -> Self {
        Self::of(PLAYER_MODEL, assets)
    }

    /// Of a model with this name.
    pub fn of(name: &str, assets: &Assets) -> Self {
        let Some(mut model) = usable(name, assets) else {
            return Self::default();
        };
        let mut animations = AnimationSet::default();
        let file = file_name(name);
        let result = match assets.read(&file, MAX_FILE_BYTES) {
            Err(Error::Missing) => Ok(()),
            Err(error) => Err(error.to_string()),
            Ok(bytes) => (animations.change(&bytes)).map_err(|error| error.to_string()),
        };
        if let Err(error) = result {
            tracing::warn!(file, error, "the animations play as without it");
        }
        if model.skeleton.is_some() && !animations.shared.is_empty() {
            let changed = Arc::make_mut(&mut model);
            for lender in &animations.shared {
                let own = changed.skeleton.as_mut();
                let from = usable(lender, assets);
                let from = from.as_ref().and_then(|model| model.skeleton.as_ref());
                let result = match (own, from) {
                    (Some(own), Some(from)) => own.share(from),
                    _ => Err("cannot be loaded, or has no skeleton".into()),
                };
                if let Err(error) = result {
                    let error = error.message;
                    tracing::warn!(model = lender, error, "it lends no animations");
                }
            }
        }
        if let Some(skeleton) = &model.skeleton {
            for missing in animations.fit(skeleton) {
                tracing::warn!(file, missing, "the model does not have what the file names");
            }
            let known = assets.slot().unwrap_or(&NO_ADJUSTMENTS);
            for error in animations.fit_adjustments(skeleton, known) {
                tracing::warn!(file, error, "this changes no poses");
            }
        }
        Self {
            model: Some(model),
            animations: Arc::new(animations),
        }
    }
}

/// `None` if there is none, or if it can't be loaded, which the log then says.
pub fn usable(name: &str, assets: &Assets) -> Option<Arc<Model>> {
    if assets.read(name, Model::MAX_FILE_BYTES) == Err(Error::Missing) {
        return None;
    }
    let file = assets.load::<Model>(name);
    let model = file.get();
    // Without a warning, a problem means that this is only the placeholder.
    let is_usable = file.problem().is_none() || model.warning().is_some();
    is_usable.then_some(model)
}

/// `models/player.animations.toml` for `models/player.glb`.
fn file_name(model: &str) -> String {
    let stem = model.rsplit_once('.').map_or(model, |(stem, _)| stem);
    format!("{stem}.animations.toml")
}

/// A moment comes up this often at most between two calls. Someone whose computer
/// stopped for a while need not hear everything.
const MOST_TIMES: usize = 4;

/// When the moment `at` of an animation comes up while it goes from one second to
/// another, also backwards: after `from`, and up to `to`. `length` is 0 for one that
/// doesn't repeat. What follows from `to` on doesn't find the same again.
pub fn times(at: f64, length: f64, from: f64, to: f64) -> impl Iterator<Item = f64> {
    let round = |second: f64| match length > 0.0 {
        true => ((second - at) / length).floor(),
        false if second >= at => 0.0,
        false => -1.0,
    };
    let (first, last) = (round(from), round(to));
    let count = ((last - first).abs() as usize).min(MOST_TIMES);
    let is_back = last < first;
    (0..count).map(move |i| {
        let round = if is_back {
            first - i as f64
        } else {
            first + 1.0 + i as f64
        };
        at + round * length
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moment_comes_up_once_however_the_way_is_cut() {
        for (length, to, expected) in [(0.6, 6.05, 11), (0.0, 6.05, 1), (0.6, -6.05, 10)] {
            for steps in [1000, 77, 13] {
                let place = |i: u32| to * f64::from(i) / f64::from(steps);
                let ways = (0..steps).map(|i| (place(i), place(i + 1)));
                let found = ways.flat_map(|(from, to)| {
                    let all: Vec<f64> = times(0.03, length, from, to).collect();
                    assert!(
                        all.iter()
                            .all(|t| *t >= from.min(to) - 1e-9 && *t <= from.max(to) + 1e-9)
                    );
                    all
                });
                assert_eq!(found.count(), expected, "{length} {to} {steps}");
            }
        }
    }

    fn set(file: &str) -> AnimationSet {
        let mut set = AnimationSet::default();
        set.change(file.as_bytes()).unwrap();
        set
    }

    #[test]
    fn the_same_action_can_begin_twice() {
        let set = set("[actions.shoot]\nfade = 0.1\nevents = [{ at = 0.05, sound = \"shot\" }]");
        let act = |action, number| Act { action, number };
        let mut acts = Acts::default();
        acts.begin(act(1, 1), 1.0);
        acts.begin(act(1, 1), 1.01);
        assert_eq!(acts.at(&set, 0.9), []);
        assert_eq!(acts.at(&set, 1.05)[0].share, 0.5);
        acts.begin(act(1, 2), 1.2);
        assert_eq!(acts.at(&set, 1.25).len(), 2);
        assert_eq!(acts.events(&set, 0.0, 2.0), ["shot"; 2]);
        assert_eq!(acts.events(&set, 1.05, 1.24), [""; 0]);
        acts.begin(act(0, 3), 1.4);
        let ends = acts.at(&set, 1.45);
        assert_eq!((ends.len(), ends[1].action, ends[1].share), (2, 0, 0.5));
        assert_eq!(acts.at(&set, 1.6), []);
        // The second one ends before its moment.
        let mut cut = Acts::default();
        cut.begin(act(1, 1), 1.0);
        cut.begin(act(0, 2), 1.02);
        assert_eq!(cut.events(&set, 0.0, 2.0), [""; 0]);
        // Nor does it come up later.
        assert_eq!(cut.events(&set, 1.5, 1.6), [""; 0]);
    }

    #[test]
    fn an_action_is_silent_before_it_begins_and_after_it_ends() {
        let mut set =
            set("[actions.saw]\nrepeats = true\nevents = [{ at = 0.1, sound = \"rasp\" }]");
        set.actions[0].seconds = 0.5;
        let act = |action, number| Act { action, number };
        let mut acts = Acts::default();
        acts.begin(act(1, 1), 10.0);
        acts.begin(act(0, 2), 11.0);
        let count = |from: f64, to: f64| acts.events(&set, from, to).len();
        assert_eq!([count(9.0, 9.7), count(9.0, 10.05)], [0, 0]);
        assert_eq!([count(9.0, 10.2), count(9.0, 12.0)], [1, 2]);
        assert_eq!([count(10.7, 12.0), count(12.0, 12.7)], [0, 0]);
    }

    #[test]
    fn a_file_changes_only_what_it_names() {
        let set = set(
            "[moves.run]\nspeed = 6\nfade_from = { idle = 0.05 }\n[moves.walk]\nanimation = \"Go\"",
        );
        assert_eq!((set.way("run").speed, set.way("walk").speed), (6.0, 1.33));
        assert_eq!(set.way("walk").animation, "Go");
        assert_eq!(
            (set.fade("idle", "run"), set.fade("walk", "run")),
            (0.05, FADE)
        );
    }

    /// With animations that repeat and have events with these names.
    fn skeleton(animations: &[(&str, &[&str])]) -> Skeleton {
        let animations = animations.iter().map(|(name, events)| Animation {
            name: (*name).into(),
            repeats: true,
            events: (events.iter())
                .map(|name| assets::Event {
                    at: 0.5,
                    name: (*name).into(),
                })
                .collect(),
            tracks: Vec::new(),
            shapes: Vec::new(),
            looks: Vec::new(),
        });
        Skeleton {
            animations: animations.collect(),
            ..Skeleton::still()
        }
    }

    fn sounds(events: &[Event]) -> Vec<&str> {
        events.iter().map(|event| event.sound.as_str()).collect()
    }

    #[test]
    fn the_model_says_what_the_file_leaves_out() {
        let mut set = set("[moves.run]\nspeed = 6\n[moves.jump]\nevents = []\n\
             [actions.saw]\n[actions.cut]\nanimation = \"saw\"\nrepeats = false\n\
             events = [{ at = 0.1, sound = \"snip\" }]");
        let saw: &[&str] = &["rasp"];
        let step: &[&str] = &["step"];
        let model = [("saw", saw), ("run", step), ("jump", step), ("walk", step)];
        let missing = set.fit(&skeleton(&model));
        assert_eq!(missing, [""; 0]);
        let [cut, saw] = set.actions() else {
            panic!("two actions")
        };
        assert_eq!((saw.repeats(), cut.repeats()), (true, false));
        assert_eq!(saw.events()[0].at, 0.5);
        assert_eq!(
            (sounds(saw.events()), sounds(cut.events())),
            (vec!["rasp"], vec!["snip"])
        );
        let ways = ["run", "walk", "jump", "idle"].map(|name| set.way(name).events().len());
        assert_eq!(ways, [1, 1, 0, 0]);
        assert_eq!(
            set.sounds().collect::<Vec<_>>(),
            ["step", "step", "snip", "rasp"]
        );
        assert_eq!(set.action_number("run"), None);
    }

    #[test]
    fn markers_that_can_be_no_sound_play_nothing() {
        let mut events = vec!["Step", "../step", "", "step"];
        events.extend(["more"; MAX_EVENTS]);
        let mut set = AnimationSet::default();
        set.fit(&skeleton(&[("run", &events)]));
        let mut expected = vec!["more"; MAX_EVENTS];
        expected[0] = "step";
        assert_eq!(sounds(set.way("run").events()), expected);
    }

    #[test]
    fn mistakes_change_nothing() {
        for (file, expected) in [
            ("[moves.fly]\nspeed = 1", "fly"),
            ("[moves.run]\nfade = 0.6", "0.5"),
            ("[moves.run]\nfade_from = { fly = 0.1 }", "fly"),
            ("[moves.run]\nspeed = 0", "0.01"),
            (
                "[moves.run]\nevents = [{ at = 0, sound = \"../x\" }]",
                "small letters",
            ),
            ("[actions.\"a b\"]\nfade = 0.1", "small letters"),
            ("share = [\"/etc/passwd\"]", "/etc"),
            ("[actions.a]\nbone = \"x\"", "bone"),
        ] {
            let mut set = AnimationSet::default();
            let error = set.change(file.as_bytes()).unwrap_err().to_string();
            assert!(error.contains(expected), "{file}: {error}");
            assert_eq!(set, AnimationSet::default());
        }
    }
}
