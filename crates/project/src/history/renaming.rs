// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use super::{FileKind, Kept, Step, revision};
use crate::private::Writer;
use crate::{Workspace, reason};

impl Workspace {
    /// Removes a file whose copy already has its new name, and gives the copy the kept
    /// versions. Both must still have this revision. Returns whether the copy got them:
    /// not if there are some of an earlier file with the new name, which stay.
    pub fn finish_renaming(
        &self,
        kind: FileKind,
        folder: &str,
        old: &str,
        new: &str,
        wanted: &str,
    ) -> Result<bool, commands::Error> {
        let (from, to) = (
            Kept::open(self, kind, folder, old)?,
            Kept::open(self, kind, folder, new)?,
        );
        let fail = |message: String| from.error(message);
        let _writer = Writer::new(&from.files).map_err(fail)?;
        for kept in [&from, &to] {
            if revision(&kept.present(kept.read()?)?) != wanted {
                return Err(kept.error("was changed meanwhile".into()).into());
            }
        }
        from.refuse_link()?;
        from.dir
            .remove_file(&from.name)
            .map_err(|error| fail(reason(&error)))?;
        // From here on the file has its new name, whatever happens to its history.
        Ok(from.give_versions(&to).unwrap_or(false))
    }
}

impl Kept<'_> {
    fn give_versions(&self, to: &Self) -> Result<bool, String> {
        let steps = [Step::Undo, Step::Redo];
        for step in steps {
            if !to.versions(step)?.is_empty() {
                return Ok(false);
            }
        }
        for step in steps {
            let folder = to.versions_folder(step)?;
            for (.., file) in self.versions(step)? {
                let name = file.rsplit('/').next().unwrap_or_default();
                let moved = self
                    .dir
                    .rename(&file, &self.dir, format!("{folder}/{name}"));
                moved.map_err(|error| reason(&error))?;
            }
        }
        Ok(true)
    }
}
