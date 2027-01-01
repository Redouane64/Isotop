// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Whether the person lets agents into a project. This is not in the project, because one
//! from a stranger could then let agents in by itself.

use crate::agents::announce::{private_folder, read_small};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt::Write;
use std::io;
use std::path::{Path, PathBuf};

const FOLDER: &str = "remembered";

#[derive(Serialize, Deserialize)]
struct Remembered {
    project: PathBuf,
    lets_in: bool,
}

/// `project` is the folder as [`std::fs::canonicalize`] says it. `None` if the person never
/// said.
pub fn recall(folder: &Path, project: &Path) -> Option<bool> {
    let bytes = read_small(&folder.join(FOLDER).join(file_name(project)))?;
    let remembered: Remembered = serde_json::from_slice(&bytes).ok()?;
    (remembered.project == project).then_some(remembered.lets_in)
}

pub fn remember(folder: &Path, project: &Path, lets_in: bool) -> io::Result<()> {
    let bytes = serde_json::to_vec(&Remembered {
        project: project.into(),
        lets_in,
    })?;
    let file = private_folder(folder, FOLDER)?.join(file_name(project));
    project::replace_private_file(&file, &bytes)
}

fn file_name(project: &Path) -> String {
    let mut name = String::new();
    for byte in Sha256::digest(project.as_os_str().as_encoded_bytes()) {
        write!(name, "{byte:02x}").expect("a text takes everything");
    }
    name + ".json"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::announce::tests::Temp;
    use std::fs;

    #[test]
    fn each_project_has_its_own_choice() {
        let temp = Temp::new("remembered");
        let folder = temp.0.join("agents");
        let [a, b] = ["a", "b"].map(|name| temp.0.join(name));
        assert_eq!(recall(&folder, &a), None);
        remember(&folder, &a, true).unwrap();
        assert_eq!(recall(&folder, &a), Some(true));
        assert_eq!(recall(&folder, &b), None);
        remember(&folder, &b, true).unwrap();
        remember(&folder, &a, false).unwrap();
        assert_eq!(recall(&folder, &a), Some(false));
        assert_eq!(recall(&folder, &b), Some(true));
    }

    #[test]
    fn a_file_of_another_project_or_with_mistakes_does_not_count() {
        let temp = Temp::new("mistaken");
        let [a, b] = ["a", "b"].map(|name| temp.0.join(name));
        remember(&temp.0, &a, true).unwrap();
        let [of_a, of_b] = [&a, &b].map(|p| temp.0.join(FOLDER).join(file_name(p)));
        fs::copy(&of_a, &of_b).unwrap();
        assert_eq!(recall(&temp.0, &b), None);
        fs::write(&of_a, "{").unwrap();
        assert_eq!(recall(&temp.0, &a), None);
    }

    #[cfg(unix)]
    #[test]
    fn only_the_owner_can_look() {
        use std::os::unix::fs::PermissionsExt;
        let temp = Temp::new("remembered-private");
        remember(&temp.0, &temp.0, true).unwrap();
        let inner = temp.0.join(FOLDER);
        let file = inner.join(file_name(&temp.0));
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            [mode(&temp.0), mode(&inner), mode(&file)],
            [0o700, 0o700, 0o600]
        );
    }
}
