// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::collections::HashSet;

use serde::de::{Deserializer, Error as _};
use serde::{Deserialize, Serialize};

use crate::values::number_within;
use crate::{Error, SettingsFile, Workspace};

/// How the window of the editor is divided between the map and the panels.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WindowLayout {
    /// Panels that are not shown. They also have a place in `window`.
    pub closed: Vec<String>,
    /// Whether the map is also shown from three more sides.
    #[serde(default)]
    pub has_2d_views: bool,
    /// Whether the 3D view is without all marks of what players never see.
    #[serde(default)]
    pub hides_marks: bool,
    /// The kinds of marks that are hidden even if the others are not.
    #[serde(default)]
    pub hidden_marks: Vec<String>,
    /// The texts that are open in tabs beside the map, such as scripts/rack.luau.
    #[serde(default)]
    pub open_files: Vec<String>,
    /// Has the map once, and no panel twice.
    #[serde(deserialize_with = "window")]
    pub window: WindowPart,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "lowercase")]
pub enum WindowPart {
    Map,
    Tabs { open: String, panels: Vec<String> },
    Row(Vec<SizedPart>),
    Column(Vec<SizedPart>),
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SizedPart {
    /// Compared with that of its neighbours.
    #[serde(deserialize_with = "size")]
    pub size: f64,
    pub part: WindowPart,
}

impl SettingsFile for WindowLayout {
    const FILE: &str = "window-layout.toml";
}

fn size<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    number_within(deserializer, 0.0001..=1.0)
}

fn window<'de, D: Deserializer<'de>>(deserializer: D) -> Result<WindowPart, D::Error> {
    let window = WindowPart::deserialize(deserializer)?;
    let (mut maps, mut panels) = (0, HashSet::new());
    let mut parts = vec![&window];
    while let Some(part) = parts.pop() {
        match part {
            WindowPart::Map => maps += 1,
            WindowPart::Tabs { panels: names, .. } => {
                if !names.iter().all(|name| panels.insert(name)) {
                    return Err(D::Error::custom("a panel is there twice"));
                }
            }
            WindowPart::Row(inner) | WindowPart::Column(inner) => {
                parts.extend(inner.iter().map(|inner| &inner.part));
            }
        }
    }
    if maps != 1 {
        return Err(D::Error::custom("the map must be there once"));
    }
    Ok(window)
}

impl Workspace {
    /// `None` if there is none that can be used.
    pub fn window_layout(&self, folder: &str) -> Option<WindowLayout> {
        self.kept(folder)
    }

    pub fn keep_window_layout(
        &self,
        folder: &str,
        layout: &WindowLayout,
    ) -> Result<(), commands::Error> {
        let text = toml_edit::ser::to_string(layout);
        let text = text.map_err(|error| Error::new(WindowLayout::FILE, None, error.to_string()));
        let text = text.map_err(|error| error.inside(folder))?;
        self.keep::<WindowLayout>(folder, &text)
    }
}
