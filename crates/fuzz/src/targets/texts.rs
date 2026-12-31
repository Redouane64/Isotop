// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The text files with translations.

use std::time::Duration;

use crate::{Shape, Target};
use texts::{TranslationFile, fill, placeholders};

const FILE: &str = "name = 'Deutsch'
[texts]
'Play' = 'Spielen'
'{count} of {all}' = 'von {all} {count}'
\"two\\nlines\" = '''zwei
Zeilen'''
";

pub const TRANSLATION: Target = Target {
    name: "translation",
    readers: &["texts::file::TranslationFile::read"],
    shape: Shape::Text(&[
        "=",
        "name",
        "[texts]",
        "{count}",
        "{",
        "}",
        "{}",
        "{{all}}",
        "''",
        "'a'",
        "1",
        "\"\\t\"",
        "\"\\n\"",
        "\u{202e}",
        "a.a.a.a.a.a.a.a.",
    ]),
    seeds: || vec![FILE.into()],
    max_len: TranslationFile::MAX_BYTES + 100,
    max_memory: 256 << 20,
    max_time: Duration::from_secs(5),
    run: |input| match TranslationFile::read(input) {
        Ok(file) => {
            for (written, shown) in file.translation.iter() {
                assert!(!shown.is_empty() && !shown.contains('\t'));
                assert_eq!(file.translation.translate(written), shown);
                assert!(placeholders(shown).all(|name| placeholders(written).any(|n| n == name)));
                assert_eq!(fill(shown, |_| None), shown);
                let filled = fill(shown, |_| Some("5".into()));
                assert!(filled.len() <= shown.len());
            }
            true
        }
        Err(error) => {
            assert!(!error.message.is_empty() && error.message.chars().count() <= 4000);
            assert!(!error.message.contains(char::is_control));
            false
        }
    },
};
