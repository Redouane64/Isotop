// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use editor_api::FileText;

/// A mistake or a warning.
#[derive(Debug, PartialEq)]
pub struct Note {
    pub text: String,
    /// Of this file, where it is.
    pub line: Option<usize>,
}

/// A file as people see it in its tab, with what they wrote and did not save yet.
#[derive(Default)]
pub struct Draft {
    /// No other draft has it, so that Ctrl+Z never brings back the text of another one.
    pub id: u64,
    /// The version that `saved` is from.
    revision: String,
    saved: String,
    pub text: String,
    /// Why the last command for it changed nothing.
    pub mistake: Option<Note>,
    /// What doesn't work yet in the version that was saved last.
    pub warnings: Vec<Note>,
}

impl Draft {
    pub fn new(id: u64) -> Self {
        Self {
            id,
            ..Self::default()
        }
    }

    /// Of a file that was written a moment ago.
    pub fn saved(&mut self, text: String, revision: String, warnings: Vec<Note>) {
        (self.saved, self.revision) = (text, revision);
        (self.mistake, self.warnings) = (None, warnings);
    }

    pub fn is_changed(&self) -> bool {
        // The file always gets an end of the line at its end.
        !self.text.lines().eq(self.saved.lines())
    }

    pub fn has_notes(&self) -> bool {
        self.mistake.is_some() || !self.warnings.is_empty()
    }

    pub fn revision(&self) -> &str {
        &self.revision
    }

    /// Follows the file. Returns whether somebody else changed it while something is not
    /// saved: people then choose between `keep` and `take`.
    pub fn follow(&mut self, now: &FileText) -> bool {
        if self.revision == now.revision {
            return false;
        }
        if self.is_changed() && self.text != now.text {
            return true;
        }
        self.take(now);
        false
    }

    /// Saving then replaces what somebody else wrote.
    pub fn keep(&mut self, now: &FileText) {
        self.saved(now.text.clone(), now.revision.clone(), Vec::new());
    }

    pub fn take(&mut self, now: &FileText) {
        self.keep(now);
        self.text = now.text.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> FileText {
        FileText {
            text: text.into(),
            revision: format!("of {text}"),
            steps: (0, 0),
        }
    }

    #[test]
    fn a_draft_follows_the_file_until_someone_writes() {
        let mut draft = Draft::default();
        assert!(!draft.follow(&version("a\n")));
        assert!(!draft.follow(&version("b\n")));
        assert_eq!((&*draft.text, draft.is_changed()), ("b\n", false));
        draft.text = "mine\n".into();
        assert!(!draft.follow(&version("b\n")));
        assert!(draft.follow(&version("theirs\n")));
        assert_eq!(draft.text, "mine\n");
    }

    #[test]
    fn what_was_written_is_kept_or_replaced() {
        let mut draft = Draft::default();
        draft.follow(&version("a\n"));
        draft.text = "mine\n".into();
        let theirs = version("theirs\n");
        draft.keep(&theirs);
        assert!(!draft.follow(&theirs) && draft.is_changed());
        assert_eq!((&*draft.text, draft.revision()), ("mine\n", "of theirs\n"));
        draft.take(&theirs);
        assert_eq!((&*draft.text, draft.is_changed()), ("theirs\n", false));
    }

    #[test]
    fn a_missing_end_of_the_last_line_is_no_change() {
        let mut draft = Draft {
            text: "a".into(),
            ..Draft::default()
        };
        draft.saved("a\n".into(), String::new(), Vec::new());
        assert!(!draft.is_changed());
        // But an empty line is one.
        draft.text = "a\n\n".into();
        assert!(draft.is_changed());
    }
}
