// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a module needs to give the texts of a language their colors in the editor.
//!
//! ```
//! use highlight_api::{Highlighter, Highlighters, Part, Span};
//!
//! /// Only knows comments, which begin with `;`.
//! struct Notes;
//! impl Highlighter for Notes {
//!     fn file_ending(&self) -> &'static str {
//!         "notes"
//!     }
//!     fn spans(&self, text: &str) -> Vec<Span> {
//!         let start = text.find(';');
//!         start.map(|start| (start..text.len(), Part::Comment)).into_iter().collect()
//!     }
//! }
//!
//! // In `Module::register`, on `registry.slot::<Highlighters>()`.
//! let highlighters = Highlighters::default();
//! highlighters.register(Notes)?;
//! assert_eq!(highlighters.spans("a.notes", "1 ; one"), [(2..7, Part::Comment)]);
//! assert_eq!(highlighters.spans("a.other", "1 ; one"), []);
//! # Ok::<(), String>(())
//! ```

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

/// What a piece of a text is. The editor decides on its color.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Comment,
    /// A text in quotes, with the quotes.
    Text,
    Number,
    /// A word that the language itself defines, such as `true`.
    Keyword,
    /// What the text names: a key, a section or a function.
    Name,
}

/// A piece of a text, in bytes.
pub type Span = (Range<usize>, Part);

/// Finds the parts of a text in one language. It only has to be good enough for colors.
pub trait Highlighter {
    /// Its files end with a dot and this.
    fn file_ending(&self) -> &'static str;

    /// The parts in the order of the text. What is in none of them gets the usual color.
    ///
    /// It runs after every key that someone presses, so it must be fast for long texts too,
    /// and texts are often half written or damaged.
    fn spans(&self, text: &str) -> Vec<Span>;
}

/// Every highlighter that modules add. Clones share one list, so a panel can take
/// `registry.slot::<Highlighters>().clone()` before the last module has added its own.
#[derive(Clone, Default)]
pub struct Highlighters(Rc<RefCell<Vec<Box<dyn Highlighter>>>>);

impl Highlighters {
    /// An error if there already is one for the same files.
    pub fn register(&self, new: impl Highlighter + 'static) -> Result<(), String> {
        let ending = new.file_ending();
        let mut list = self.0.borrow_mut();
        if list.iter().any(|other| other.file_ending() == ending) {
            return Err(format!("there already is a highlighter for .{ending}"));
        }
        list.push(Box::new(new));
        Ok(())
    }

    /// Of every language that a module knows.
    pub fn endings(&self) -> Vec<&'static str> {
        let list = self.0.borrow();
        list.iter().map(|one| one.file_ending()).collect()
    }

    /// The parts of this file, empty if no module knows its language. Whatever a module
    /// returns, they are in order, apart from each other, and between whole characters.
    pub fn spans(&self, file: &str, text: &str) -> Vec<Span> {
        self.checked(file, text).0
    }

    /// The same, with how many wrong ones of the module were left out. For tests.
    pub fn checked(&self, file: &str, text: &str) -> (Vec<Span>, usize) {
        let list = self.0.borrow();
        let ending = file.rsplit_once('.').map_or("", |(_, ending)| ending);
        let Some(known) = list.iter().find(|one| one.file_ending() == ending) else {
            return (Vec::new(), 0);
        };
        let mut spans = known.spans(text);
        let (all, mut end) = (spans.len(), 0);
        spans.retain(|(range, _)| {
            let is_right =
                end <= range.start && !range.is_empty() && text.get(range.clone()).is_some();
            if is_right {
                end = range.end;
            }
            is_right
        });
        let wrong = all - spans.len();
        (spans, wrong)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Wrong;

    impl Highlighter for Wrong {
        fn file_ending(&self) -> &'static str {
            "wrong"
        }

        #[allow(clippy::reversed_empty_ranges)]
        fn spans(&self, _: &str) -> Vec<Span> {
            [0..1, 2..4, 3..4, 4..4, 5..4, 4..5, 5..99]
                .map(|range| (range, Part::Text))
                .into()
        }
    }

    #[test]
    fn mistakes_of_a_module_do_no_harm() {
        let highlighters = Highlighters::default();
        highlighters.clone().register(Wrong).unwrap();
        // The first letter has two bytes.
        let spans = highlighters.spans("scripts/a.wrong", "äbcde");
        assert_eq!(spans, [(2..4, Part::Text), (4..5, Part::Text)]);
        assert_eq!(highlighters.checked("a.wrong", "äbcde").1, 5);
        assert_eq!(highlighters.spans("wrong", "äbcde"), []);
        assert!(highlighters.register(Wrong).is_err());
    }
}
