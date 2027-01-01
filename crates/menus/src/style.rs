// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use project::Number;
use serde::Deserialize;
use ui::{Align, TextStyle};

use crate::file::Color;

/// What a menu or one of its parts says about its look. The rest comes from the menu,
/// and then from here.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, expecting = "a table")]
pub struct StyleFile {
    size: Option<Number<6, 200>>,
    align: Option<AlignName>,
    padding: Option<Number<0, 200>>,
    color: Option<Color>,
    fill: Option<Color>,
    border: Option<Color>,
    focused: Option<Colors>,
    held: Option<Colors>,
    disabled: Option<Colors>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum AlignName {
    Start,
    Center,
    End,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, expecting = "a table")]
struct Colors {
    color: Option<Color>,
    fill: Option<Color>,
    border: Option<Color>,
}

const FILL: Color = Color([32, 36, 44, 230]);
const FOCUSED: Colors = Colors {
    color: Some(Color([16, 16, 16, 255])),
    fill: Some(Color([217, 153, 51, 255])),
    border: None,
};
const HELD: Colors = Colors {
    fill: Some(Color([255, 200, 110, 255])),
    ..FOCUSED
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Normal,
    Focused,
    Held,
    Disabled,
}

/// How one part looks now.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub text: TextStyle,
    pub padding: f32,
    pub fill: Option<ui::Color>,
    pub border: Option<ui::Color>,
}

impl Colors {
    fn or(self, other: Self) -> Self {
        Self {
            color: self.color.or(other.color),
            fill: self.fill.or(other.fill),
            border: self.border.or(other.border),
        }
    }
}

impl StyleFile {
    /// `is_box` for parts with a value or something to choose. Texts and pictures take
    /// only their own fill and border, not those of the menu.
    pub fn look(&self, menu: &Self, is_box: bool, state: State) -> Look {
        let own = Colors {
            color: self.color,
            fill: self.fill,
            border: self.border,
        };
        let usual = Colors {
            color: menu.color,
            fill: menu.fill.or(Some(FILL)).filter(|_| is_box),
            border: menu.border.filter(|_| is_box),
        };
        let normal = own.or(usual);
        // A menu that chooses some of the colors must not get others that clash.
        let given = |of: fn(&Self) -> Option<Colors>| match (of(self), of(menu)) {
            (None, None) => None,
            (own, usual) => Some(own.unwrap_or_default().or(usual.unwrap_or_default())),
        };
        let focused = given(|style| style.focused);
        let held = given(|style| style.held);
        let colors = match state {
            State::Normal => normal,
            State::Focused => focused.unwrap_or(FOCUSED).or(normal),
            State::Held => held.or(focused).unwrap_or(HELD).or(normal),
            State::Disabled => given(|style| style.disabled)
                .unwrap_or_else(|| faded(normal))
                .or(normal),
        };
        let size = self.size.or(menu.size).map_or(16.0, |n| n.0 as f32);
        let align = match self.align.or(menu.align) {
            None | Some(AlignName::Start) => Align::Start,
            Some(AlignName::Center) => Align::Center,
            Some(AlignName::End) => Align::End,
        };
        Look {
            text: TextStyle {
                size,
                color: colors.color.map_or([255; 4], |color| color.0),
                align,
                face: ui::Face::NORMAL,
            },
            padding: self.padding.or(menu.padding).map_or(6.0, |n| n.0 as f32),
            fill: colors.fill.map(|color| color.0),
            border: colors.border.map(|color| color.0),
        }
    }
}

fn faded(colors: Colors) -> Colors {
    let fade = |Color([r, g, b, a])| Color([r, g, b, a / 2]);
    Colors {
        color: Some(fade(colors.color.unwrap_or(Color([255; 4])))),
        fill: colors.fill.map(fade),
        border: colors.border.map(fade),
    }
}
