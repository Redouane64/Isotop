// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use map_api::{Format, Map};
use project::{Error, Project};

const START: &str = "room";

/// The maps that a program plays: those of a project, or else the engine's own.
#[derive(Debug, Default)]
pub struct Maps {
    pub project: Option<Project>,
}

impl Maps {
    /// The name of the map that opens first.
    pub fn start(&self) -> &str {
        match &self.project {
            Some(project) => project.settings.start_map.get_ref(),
            None => START,
        }
    }

    /// Reads a map, and returns it with its `game_shared::checksum`. The name
    /// can come from a server.
    pub fn load(&self, format: Format, name: &str) -> Result<(Map, u64), Error> {
        let file = match &self.project {
            Some(project) => project.read_map(name)?,
            None => built_in(name)?.to_vec(),
        };
        let map = (format.parse)(&file).map_err(|error| Error {
            file: name.into(),
            line: error.line,
            message: error.message,
            fix: error.fix,
        })?;
        Ok((map, game_shared::checksum(&file)))
    }
}

fn built_in(name: &str) -> Result<&'static [u8], Error> {
    crate::map(name).ok_or_else(|| Error {
        file: name.chars().take(60).collect(),
        line: None,
        message: "is not a map of this game".into(),
        fix: Some(format!(
            "use {}",
            crate::map_names().collect::<Vec<_>>().join(" or ")
        )),
    })
}
