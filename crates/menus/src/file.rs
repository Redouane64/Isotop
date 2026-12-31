// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The text file about a menu. It can come from a stranger.

use std::fmt;
use std::marker::PhantomData;

use assets::Material;
use glam::{Vec2, vec2};
use project::{Checked, Error, Number, Rule, SettingsFile, ShortName, number_within};
use requests::Request;
use serde::de::{SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_spanned::Spanned;

use crate::style::StyleFile;

const MAX_PANELS: usize = 16;
const MAX_PARTS: usize = 128;
const MAX_REQUESTS: usize = 16;
/// Each can show a button and a picture for hundreds of saved games.
const MAX_SAVES: usize = 4;
const MAX_TEXT: usize = 2000;

/// A screen of a game.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Menu {
    /// Another menu, which says everything about the look and the sounds that this one
    /// leaves out.
    pub(crate) like: Option<ShortName>,
    #[serde(default)]
    pub(crate) pauses: bool,
    #[serde(default = "yes")]
    pub(crate) escape_closes: bool,
    pub(crate) background: Option<Background>,
    pub(crate) music: Option<ShortName>,
    pub(crate) sounds: Option<Sounds>,
    pub(crate) style: Option<StyleFile>,
    /// How questions look. It has no parts.
    pub(crate) question: Option<Panel>,
    pub(crate) panels: Few<Panel, MAX_PANELS>,
    /// Where each line of the file starts, in bytes.
    #[serde(skip)]
    lines: Vec<usize>,
}

impl SettingsFile for Menu {
    const FILE: &str = "menu";
    const REQUIRED: &[(&str, &str)] =
        &[("panels", "at least one table [[panels]]"), ("kind", KINDS)];
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, expecting = "a table")]
pub struct Background {
    pub color: Option<Color>,
    pub picture: Option<PictureName>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, expecting = "a table")]
pub struct Sounds {
    #[serde(rename = "move")]
    pub moved: Option<ShortName>,
    pub choose: Option<ShortName>,
}

/// Parts below each other, or side by side in columns.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, expecting = "a table")]
pub struct Panel {
    #[serde(default)]
    pub at: Place,
    pub margin: Option<[Margin; 2]>,
    pub width: Option<Number<40, 4000>>,
    pub height: Option<Number<20, 4000>>,
    pub gap: Option<Number<0, 200>>,
    pub padding: Option<Number<0, 200>>,
    pub columns: Option<Number<1, 8>>,
    pub fill: Option<Color>,
    pub border: Option<Color>,
    pub when: Option<Condition>,
    #[serde(default)]
    pub parts: Few<Spanned<Part>, MAX_PARTS>,
}

/// One of the nine places of a screen.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    #[serde(rename = "top left")]
    TopLeft,
    Top,
    #[serde(rename = "top right")]
    TopRight,
    Left,
    #[default]
    Center,
    Right,
    #[serde(rename = "bottom left")]
    BottomLeft,
    Bottom,
    #[serde(rename = "bottom right")]
    BottomRight,
}

impl Place {
    /// As shares of the screen.
    pub fn shares(self) -> Vec2 {
        let place = self as u8;
        vec2(f32::from(place % 3), f32::from(place / 3)) / 2.0
    }
}

/// Something that is so or not while a menu is open.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "String")]
pub enum Condition {
    Playing,
    NotPlaying,
    Alone,
    /// Any saved game, or the one with this name.
    HasSave(Option<ShortName>),
    NoSave(Option<ShortName>),
    TryingSettings,
}

impl TryFrom<String> for Condition {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let save = |name: &str| match name.strip_prefix(' ') {
            Some(name) => ShortName::new(name).map(Some),
            None => name.is_empty().then_some(None),
        };
        let condition = match text.as_str() {
            "playing" => Some(Self::Playing),
            "not playing" => Some(Self::NotPlaying),
            "alone" => Some(Self::Alone),
            "trying settings" => Some(Self::TryingSettings),
            _ => match (text.strip_prefix("has save"), text.strip_prefix("no save")) {
                (Some(name), _) => save(name).map(Self::HasSave),
                (_, Some(name)) => save(name).map(Self::NoSave),
                _ => None,
            },
        };
        condition.ok_or_else(|| {
            "nothing can be so, expected `playing`, `not playing`, `alone`, `has save`, \
             `has save NAME`, `no save`, `no save NAME` or `trying settings`"
                .into()
        })
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "PartFile")]
pub struct Part {
    pub kind: Kind,
    pub when: Option<Condition>,
    pub enabled_when: Option<Condition>,
    pub style: StyleFile,
}

#[derive(Clone, Debug)]
pub enum Kind {
    Text(String),
    Picture {
        name: String,
        height: Option<f32>,
    },
    Space(f32),
    Button {
        text: String,
        does: Vec<Request>,
        question: Option<Question>,
    },
    Setting {
        text: String,
        name: ShortName,
    },
    Key {
        text: Option<String>,
        action: ShortName,
        waiting: String,
    },
    Saves {
        does: Vec<Step>,
        question: Option<Question>,
        empty: Option<String>,
    },
    Progress(f32),
}

/// What a person must confirm, and the two answers.
#[derive(Clone, Debug)]
pub struct Question {
    pub asks: String,
    pub yes: String,
    pub no: String,
}

const KINDS: &str = "one of `text`, `picture`, `space`, `button`, `setting`, `key`, `saves`, \
    `progress`";

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum KindName {
    Text,
    Picture,
    Space,
    Button,
    Setting,
    Key,
    Saves,
    Progress,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PartFile {
    kind: KindName,
    text: Option<Text>,
    picture: Option<PictureName>,
    height: Option<Number<1, 1000>>,
    does: Option<Steps>,
    asks: Option<Text>,
    yes: Option<Text>,
    no: Option<Text>,
    setting: Option<ShortName>,
    action: Option<ShortName>,
    waiting: Option<Text>,
    empty: Option<Text>,
    when: Option<Condition>,
    enabled_when: Option<Condition>,
    #[serde(default)]
    style: StyleFile,
}

impl TryFrom<PartFile> for Part {
    type Error = String;

    fn try_from(file: PartFile) -> Result<Self, String> {
        file.refuse_useless()?;
        let question = match (file.asks, file.yes, file.no) {
            (Some(asks), Some(yes), Some(no)) => Some(Question {
                asks: asks.0,
                yes: yes.0,
                no: no.0,
            }),
            (None, None, None) => None,
            _ => return Err("a question is not complete, expected `asks`, `yes` and `no`".into()),
        };
        let height = file.height.map(|n| n.0 as f32);
        let text = file.text.map(|text| text.0);
        let kind = match file.kind {
            KindName::Text => Kind::Text(text.ok_or_else(|| missing("text", "what to write"))?),
            KindName::Picture => Kind::Picture {
                name: file
                    .picture
                    .ok_or_else(|| missing("picture", PictureRule::EXPECTED))?
                    .to_string(),
                height,
            },
            KindName::Space => {
                Kind::Space(height.ok_or_else(|| missing("height", "a number of units"))?)
            }
            KindName::Button => {
                let does = file
                    .does
                    .ok_or_else(|| missing("does", Request::EXPECTED))?;
                Kind::Button {
                    text: text.ok_or_else(|| missing("text", "what is on the button"))?,
                    does: does
                        .0
                        .into_iter()
                        .map(Step::request)
                        .collect::<Result<_, _>>()?,
                    question,
                }
            }
            KindName::Setting => Kind::Setting {
                text: text.ok_or_else(|| missing("text", "what to call the setting"))?,
                name: file
                    .setting
                    .ok_or_else(|| missing("setting", "the name of a setting"))?,
            },
            KindName::Key => Kind::Key {
                text,
                action: file
                    .action
                    .ok_or_else(|| missing("action", "the name of an action"))?,
                waiting: file.waiting.map_or_else(|| "...".into(), |text| text.0),
            },
            KindName::Saves => Kind::Saves {
                does: file.does.ok_or_else(|| missing("does", SAVE_STEPS))?.0,
                question,
                empty: file.empty.map(|text| text.0),
            },
            KindName::Progress => Kind::Progress(height.unwrap_or(8.0)),
        };
        Ok(Self {
            kind,
            when: file.when,
            enabled_when: file.enabled_when,
            style: file.style,
        })
    }
}

fn missing(field: &str, what: &str) -> String {
    format!("missing field `{field}`, expected {field} = {what}")
}

impl PartFile {
    /// A mistake is easier to find than something that has no effect.
    fn refuse_useless(&self) -> Result<(), String> {
        let (kind, allowed): (_, &[&str]) = match self.kind {
            KindName::Text => ("text", &["text"]),
            KindName::Picture => ("picture", &["picture", "height"]),
            KindName::Space => ("space", &["height"]),
            KindName::Button => (
                "button",
                &["text", "does", "asks", "yes", "no", "enabled_when"],
            ),
            KindName::Setting => ("setting", &["text", "setting", "enabled_when"]),
            KindName::Key => ("key", &["text", "action", "waiting", "enabled_when"]),
            KindName::Saves => (
                "saves",
                &["does", "asks", "yes", "no", "empty", "enabled_when"],
            ),
            KindName::Progress => ("progress", &["height"]),
        };
        for (field, is_there) in [
            ("text", self.text.is_some()),
            ("picture", self.picture.is_some()),
            ("height", self.height.is_some()),
            ("does", self.does.is_some()),
            ("asks", self.asks.is_some()),
            ("yes", self.yes.is_some()),
            ("no", self.no.is_some()),
            ("setting", self.setting.is_some()),
            ("action", self.action.is_some()),
            ("waiting", self.waiting.is_some()),
            ("empty", self.empty.is_some()),
            ("enabled_when", self.enabled_when.is_some()),
        ] {
            if is_there && !allowed.contains(&field) {
                let allowed: Vec<_> = allowed.iter().map(|name| format!("`{name}`")).collect();
                return Err(format!(
                    "`{field}` does nothing for the kind \"{kind}\", expected only {}, `when` or \
                     `style`",
                    allowed.join(", ")
                ));
            }
        }
        Ok(())
    }
}

/// One thing that a button or a list of saved games does.
#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "String")]
pub enum Step {
    Ask(Request),
    /// Without a name, for the game that was chosen in a list.
    SaveIt,
    DeleteIt,
}

const SAVE_STEPS: &str = "`load`, `save` or `delete` for the chosen one, or another request";

impl TryFrom<String> for Step {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        match text.as_str() {
            "save" => Ok(Self::SaveIt),
            "delete" => Ok(Self::DeleteIt),
            _ => match text.parse() {
                Ok(request) => Ok(Self::Ask(request)),
                Err(_) => Err(format!(
                    "this is not a request, expected {}",
                    Request::EXPECTED
                )),
            },
        }
    }
}

impl Step {
    /// Without a list, there is no chosen game.
    fn request(self) -> Result<Request, String> {
        match self {
            Self::Ask(request) => Ok(request),
            Self::SaveIt => Err("a button has no chosen game, expected `save NAME`".into()),
            Self::DeleteIt => Err("a button has no chosen game, expected `delete NAME`".into()),
        }
    }

    pub fn for_save(&self, name: &ShortName) -> Request {
        match self {
            Self::Ask(Request::Load(None)) => Request::Load(Some(name.clone())),
            Self::Ask(request) => request.clone(),
            Self::SaveIt => Request::Save(name.clone()),
            Self::DeleteIt => Request::Delete(name.clone()),
        }
    }
}

/// One of them, or a list.
struct Steps(Vec<Step>);

impl<'de> Deserialize<'de> for Steps {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct OneOrMore;
        impl<'de> Visitor<'de> for OneOrMore {
            type Value = Steps;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                write!(f, "one request or a list of up to {MAX_REQUESTS}")
            }

            fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<Steps, E> {
                let step = Step::try_from(text.to_string()).map_err(E::custom)?;
                Ok(Steps(vec![step]))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Steps, A::Error> {
                Few::<Step, MAX_REQUESTS>::read(seq).map(|few| Steps(few.0))
            }
        }
        deserializer.deserialize_any(OneOrMore)
    }
}

/// A list that is not too long.
#[derive(Clone, Debug)]
pub struct Few<T, const MAX: usize>(pub Vec<T>);

impl<T, const MAX: usize> Default for Few<T, MAX> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<'de, T: Deserialize<'de>, const MAX: usize> Few<T, MAX> {
    fn read<A: SeqAccess<'de>>(mut seq: A) -> Result<Self, A::Error> {
        let mut few = Vec::new();
        while let Some(one) = seq.next_element()? {
            if few.len() == MAX {
                let message = format!("the list is too long, expected at most {MAX}");
                return Err(serde::de::Error::custom(message));
            }
            few.push(one);
        }
        Ok(Self(few))
    }
}

impl<'de, T: Deserialize<'de>, const MAX: usize> Deserialize<'de> for Few<T, MAX> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct List<T, const MAX: usize>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>, const MAX: usize> Visitor<'de> for List<T, MAX> {
            type Value = Few<T, MAX>;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                write!(f, "a list of up to {MAX}")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Few<T, MAX>, A::Error> {
                Few::read(seq)
            }
        }
        deserializer.deserialize_seq(List(PhantomData))
    }
}

/// What a person reads, or its key in the translations.
#[derive(Deserialize)]
#[serde(try_from = "String")]
struct Text(String);

impl TryFrom<String> for Text {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let is_plain = !text.contains(|c: char| c.is_control() && c != '\n');
        match is_plain && (1..=MAX_TEXT).contains(&text.chars().count()) {
            true => Ok(Self(text)),
            false => Err(format!(
                "this text is not allowed, expected 1 to {MAX_TEXT} characters without tabs and \
                 control codes"
            )),
        }
    }
}

#[derive(Clone, Debug)]
pub struct PictureRule;
pub type PictureName = Checked<PictureRule>;

impl Rule for PictureRule {
    const EXPECTED: &str = "the name of a file in the textures folder without its ending";

    fn allows(text: &str) -> bool {
        Material::is_name(text)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Margin(pub f32);

impl<'de> Deserialize<'de> for Margin {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        number_within(deserializer, -2000.0..=2000.0).map(|n| Self(n as f32))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(try_from = "String")]
pub struct Color(pub ui::Color);

impl TryFrom<String> for Color {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let digits = text.strip_prefix('#').filter(|digits| {
            matches!(digits.len(), 6 | 8) && digits.bytes().all(|b| b.is_ascii_hexdigit())
        });
        let digits = digits.ok_or(
            "this is not a color, expected \"#rrggbb\", or \"#rrggbbaa\" to let something shine \
             through",
        )?;
        let number = u32::from_str_radix(digits, 16).expect("they were checked");
        let is_solid = digits.len() == 6;
        let number = if is_solid { number << 8 | 0xff } else { number };
        Ok(Self(number.to_be_bytes()))
    }
}

impl Menu {
    pub fn read(file: &[u8]) -> Result<Self, Error> {
        let mut menu: Self = project::parse(file)?;
        let mistake = |message: &str, fix: &str| Error {
            file: Self::FILE.into(),
            line: None,
            message: message.into(),
            fix: Some(fix.into()),
        };
        if menu.panels.0.is_empty() {
            return Err(mistake("a menu without panels is empty", "add [[panels]]"));
        }
        if menu
            .question
            .as_ref()
            .is_some_and(|q| !q.parts.0.is_empty())
        {
            let message = "[question] only says how questions look, so it has no parts";
            return Err(mistake(message, "use asks, yes and no of a button"));
        }
        let is_saves = |part: &&Spanned<Part>| matches!(part.get_ref().kind, Kind::Saves { .. });
        if menu.parts().filter(is_saves).count() > MAX_SAVES {
            let message = format!("a menu can have at most {MAX_SAVES} lists of saved games");
            return Err(mistake(&message, "use fewer parts of the kind saves"));
        }
        let ends = file.iter().enumerate().filter(|(_, b)| **b == b'\n');
        menu.lines = [0].into_iter().chain(ends.map(|(at, _)| at + 1)).collect();
        Ok(menu)
    }

    /// The pictures that it shows: files in the folder `textures`, without the ending.
    pub fn pictures(&self) -> impl Iterator<Item = &str> {
        let background = self.background.as_ref();
        let background = background.and_then(|background| background.picture.as_deref());
        let parts = self.parts().filter_map(|part| match &part.get_ref().kind {
            Kind::Picture { name, .. } => Some(name.as_str()),
            _ => None,
        });
        background.into_iter().chain(parts)
    }

    /// Takes over what this menu doesn't say itself.
    pub(crate) fn follow(&mut self, other: &Self) {
        fn fill<T: Clone>(own: &mut Option<T>, other: &Option<T>) {
            if own.is_none() {
                own.clone_from(other);
            }
        }
        fill(&mut self.background, &other.background);
        fill(&mut self.sounds, &other.sounds);
        fill(&mut self.style, &other.style);
        fill(&mut self.question, &other.question);
    }

    pub(crate) fn settings(&self) -> impl Iterator<Item = &ShortName> {
        self.parts().filter_map(|part| match &part.get_ref().kind {
            Kind::Setting { name, .. } => Some(name),
            _ => None,
        })
    }

    /// Where a part is in the file, counted from 1.
    pub(crate) fn line(&self, part: &Spanned<Part>) -> usize {
        let start = part.span().start;
        self.lines.partition_point(|line| *line <= start)
    }

    pub(crate) fn parts(&self) -> impl Iterator<Item = &Spanned<Part>> {
        self.panels.0.iter().flat_map(|panel| &panel.parts.0)
    }
}

impl Panel {
    /// Looks the same, but shows only these.
    pub fn with_parts(&self, kinds: impl IntoIterator<Item = Kind>) -> Self {
        let part = |kind| Part {
            kind,
            when: None,
            enabled_when: None,
            style: StyleFile::default(),
        };
        let parts = kinds.into_iter().map(|kind| Spanned::new(0..0, part(kind)));
        Self {
            when: None,
            columns: None,
            parts: Few(parts.collect()),
            ..self.clone()
        }
    }
}
