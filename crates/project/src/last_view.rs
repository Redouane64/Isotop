// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use serde::Deserialize;
use serde::de::Deserializer;
use toml_edit::{DocumentMut, value};

use crate::private::{PRIVATE, Writer};
use crate::settings::MAX_BYTES;
use crate::values::{MapPath, number_within};
use crate::{Error, SettingsFile, Workspace, parse, read_inside};

/// What the window of the editor showed last: a map, and from where.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LastView {
    pub map: MapPath,
    #[serde(deserialize_with = "place")]
    pub x: f64,
    #[serde(deserialize_with = "place")]
    pub y: f64,
    #[serde(deserialize_with = "place")]
    pub z: f64,
    /// Radians, as is `pitch`.
    #[serde(deserialize_with = "angle")]
    pub yaw: f64,
    #[serde(deserialize_with = "angle")]
    pub pitch: f64,
}

impl SettingsFile for LastView {
    const FILE: &str = "last-view.toml";
}

fn place<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    number_within(deserializer, -100_000.0..=100_000.0)
}

fn angle<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    number_within(deserializer, -10.0..=10.0)
}

impl Workspace {
    /// `None` if there is none that can be used: then the window opens as it does
    /// the first time.
    pub fn last_view(&self, folder: &str) -> Option<LastView> {
        let project = self.open(folder).ok()?;
        let file = format!("{PRIVATE}/{}", LastView::FILE);
        let view: LastView = parse(&read_inside(&project.folder, &file, MAX_BYTES).ok()?).ok()?;
        project.read_map(&view.map).is_ok().then_some(view)
    }

    pub fn keep_view(&self, folder: &str, view: &LastView) -> Result<(), commands::Error> {
        let project = self.open(folder)?;
        let mut text = DocumentMut::new();
        text["map"] = value(&*view.map);
        for (name, number) in [
            ("x", view.x),
            ("y", view.y),
            ("z", view.z),
            ("yaw", view.yaw),
            ("pitch", view.pitch),
        ] {
            text[name] = value(number);
        }
        let written = Writer::new(&project).and_then(|writer| {
            let place = project.folder.join(PRIVATE).join(LastView::FILE);
            writer.write(&place, text.to_string().as_bytes())
        });
        written.map_err(|message| Error::new(LastView::FILE, None, message).inside(folder))?;
        Ok(())
    }
}
