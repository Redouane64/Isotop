// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The colors of TOML files in the editor.

use std::ops::Range;

use highlight_api::{Highlighter, Highlighters, Part, Span};
use modules::{Info, Module, RegisterError, Registry};

pub struct HighlightTomlModule;

impl Module for HighlightTomlModule {
    fn info(&self) -> Info {
        Info {
            name: "highlight_toml",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        Ok(registry.slot::<Highlighters>().register(Toml)?)
    }
}

struct Toml;

impl Highlighter for Toml {
    fn file_ending(&self) -> &'static str {
        "toml"
    }

    fn spans(&self, text: &str) -> Vec<Span> {
        let bytes = text.as_bytes();
        let mut spans = Vec::new();
        // The brackets that are open.
        let mut open = Vec::new();
        let mut starts_line = true;
        // Where the current key or value is, and how many spans come before it. Only a `=`
        // after it tells that it is a key.
        let mut item: Option<(Range<usize>, usize)> = None;
        let mut at = 0;
        while let Some(&byte) = bytes.get(at) {
            let start = at;
            at += 1;
            let part = match byte {
                b' ' | b'\t' | b'\r' => continue,
                b'\n' => {
                    starts_line = true;
                    item = None;
                    continue;
                }
                b'#' => {
                    while at < bytes.len() && !is_line_end(bytes, at) {
                        at += 1;
                    }
                    spans.push((start..at, Part::Comment));
                    continue;
                }
                b'[' if starts_line && open.is_empty() => {
                    at = header_end(text, start);
                    spans.push((start..at, Part::Name));
                    starts_line = false;
                    continue;
                }
                b'"' | b'\'' => {
                    at = string_end(bytes, start);
                    Some(Part::Text)
                }
                _ if is_word(byte) => {
                    at = word_end(bytes, start);
                    word_part(&text[start..at])
                }
                _ => {
                    match byte {
                        b'[' | b'{' => open.push(byte),
                        b']' | b'}' => {
                            open.pop();
                        }
                        b'=' => {
                            if let Some((key, before)) = item {
                                spans.truncate(before);
                                spans.push((key, Part::Name));
                            }
                            // Arrays have no keys, so someone has yet to close this one.
                            if open.last() == Some(&b'[') {
                                open.clear();
                            }
                        }
                        _ => {}
                    }
                    starts_line = false;
                    item = None;
                    continue;
                }
            };
            starts_line = false;
            item.get_or_insert((start..at, spans.len())).0.end = at;
            spans.extend(part.map(|part| (start..at, part)));
        }
        spans
    }
}

fn is_line_end(bytes: &[u8], at: usize) -> bool {
    bytes[at..].starts_with(b"\n") || bytes[at..].starts_with(b"\r\n")
}

/// Letters of other alphabets count too, so that words never end inside a character.
fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"_+-.:".contains(&byte) || !byte.is_ascii()
}

fn word_end(bytes: &[u8], start: usize) -> usize {
    let end_from = |from: usize| {
        let length = bytes[from..].iter().take_while(|byte| is_word(**byte));
        from + length.count()
    };
    let end = end_from(start);
    // A space may separate a date from its time.
    let time = bytes.get(end..end + 4);
    if is_like(&bytes[start..end], b"0000-00-00") && time.is_some_and(|time| is_like(time, b" 00:"))
    {
        return end_from(end + 1);
    }
    end
}

/// Whether the text has digits where the pattern has `0`, and otherwise is the same.
fn is_like(text: &[u8], pattern: &[u8]) -> bool {
    let same = |(byte, wanted): (&u8, &u8)| match wanted {
        b'0' => byte.is_ascii_digit(),
        _ => byte == wanted,
    };
    text.len() == pattern.len() && text.iter().zip(pattern).all(same)
}

fn word_part(word: &str) -> Option<Part> {
    if matches!(word, "true" | "false") {
        return Some(Part::Keyword);
    }
    let number = word.strip_prefix(['+', '-']).unwrap_or(word);
    let is_number = match number.as_bytes() {
        b"inf" | b"nan" => true,
        [b'0', b'x' | b'o' | b'b', digits @ ..] => {
            let is_digit = |byte: &u8| byte.is_ascii_hexdigit() || *byte == b'_';
            !digits.is_empty() && digits.iter().all(is_digit)
        }
        // Also dates and times, such as `1979-05-27T07:32:00Z`.
        [b'0'..=b'9', rest @ ..] => rest
            .iter()
            .all(|byte| byte.is_ascii_digit() || b"_+-.:eEtTzZ ".contains(byte)),
        _ => false,
    };
    is_number.then_some(Part::Number)
}

/// The end of the string that starts here. One without an end stops at the end of its line,
/// or of the text if it may have several lines.
fn string_end(bytes: &[u8], start: usize) -> usize {
    let quote = bytes[start];
    let quotes = [quote; 3];
    let has_lines = bytes[start..].starts_with(&quotes);
    let mut at = start + if has_lines { 3 } else { 1 };
    while at < bytes.len() {
        if !has_lines && is_line_end(bytes, at) {
            return at;
        }
        if bytes[at] == b'\\' && quote == b'"' && !is_line_end(bytes, at + 1) {
            at += 2;
        } else if has_lines && bytes[at..].starts_with(&quotes) {
            // Up to two quotes may belong to the text, right before the three that end it.
            let more = bytes[at + 3..].iter().take(2);
            return at + 3 + more.take_while(|byte| **byte == quote).count();
        } else if !has_lines && bytes[at] == quote {
            return at + 1;
        } else {
            at += 1;
        }
    }
    bytes.len()
}

/// The end of a section header such as `[a."b"]` or `[[a]]`.
fn header_end(text: &str, start: usize) -> usize {
    let bytes = text.as_bytes();
    let is_list = bytes[start..].starts_with(b"[[");
    let mut at = start + 1;
    while at < bytes.len() && bytes[at] != b'#' && !is_line_end(bytes, at) {
        match bytes[at] {
            b']' if is_list && bytes[at..].starts_with(b"]]") => return at + 2,
            b']' => return at + 1,
            b'"' | b'\'' => at = string_end(bytes, at),
            _ => at += 1,
        }
    }
    start + text[start..at].trim_end().len()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::Part::{Comment, Keyword, Name, Number, Text};
    use super::*;

    #[track_caller]
    fn check(text: &str, expected: &[(&str, Part)]) {
        let spans = Toml.spans(text);
        let found: Vec<_> = spans
            .iter()
            .map(|(range, part)| (&text[range.clone()], *part))
            .collect();
        assert_eq!(found, expected, "{text:?}");
    }

    #[test]
    fn every_part_gets_its_color() {
        let table: &[(&str, &[(&str, Part)])] = &[
            (
                "a = 1 # é\r\n",
                &[("a", Name), ("1", Number), ("# é", Comment)],
            ),
            ("[a.\"]#\"] # b", &[("[a.\"]#\"]", Name), ("# b", Comment)]),
            (
                " [[a]]\n1 = true",
                &[("[[a]]", Name), ("1", Name), ("true", Keyword)],
            ),
            (
                "a.'b c' . d = false",
                &[("a.'b c' . d", Name), ("false", Keyword)],
            ),
            (
                r##"é = "\"#\\" # "##,
                &[("é", Name), (r##""\"#\\""##, Text), ("# ", Comment)],
            ),
            (
                r"a = 'b\' # c",
                &[("a", Name), (r"'b\'", Text), ("# c", Comment)],
            ),
            (
                "a = \"\"\"\n[b]\\\"\"\" \"\"\"\"\"\nb = 1",
                &[
                    ("a", Name),
                    ("\"\"\"\n[b]\\\"\"\" \"\"\"\"\"", Text),
                    ("b", Name),
                    ("1", Number),
                ],
            ),
            (
                "a = '''\nb = \\'''\n",
                &[("a", Name), ("'''\nb = \\'''", Text)],
            ),
            (
                "a = [ # b\n  [1, 'c'],\n  [true],\n  { d = 2, \"e\" = [] },\n]\n[f]",
                &[
                    ("a", Name),
                    ("# b", Comment),
                    ("1", Number),
                    ("'c'", Text),
                    ("true", Keyword),
                    ("d", Name),
                    ("2", Number),
                    ("\"e\"", Name),
                    ("[f]", Name),
                ],
            ),
        ];
        for (text, expected) in table {
            check(text, expected);
        }
    }

    #[test]
    fn numbers_dates_and_times_are_numbers() {
        let numbers = "+1_000|-0|0xDEAD_beef|0o755|0b01|6.02e-23|-inf|nan|1979-05-27|07:32:00.5|\
            1979-05-27T07:32:00Z|1979-05-27 07:32:00-07:00";
        for number in numbers.split('|') {
            check(&format!("a = {number} "), &[("a", Name), (number, Number)]);
            check(&format!("a = {number}"), &[("a", Name), (number, Number)]);
        }
        check("a = [0x, 1st, info, -]", &[("a", Name)]);
    }

    #[test]
    fn unfinished_texts_keep_their_colors() {
        check(
            "a = \"b\\\r\nc = 'd\n[e # f",
            &[
                ("a", Name),
                ("\"b\\", Text),
                ("c", Name),
                ("'d", Text),
                ("[e", Name),
                ("# f", Comment),
            ],
        );
        check("a = '''b\nc = 1", &[("a", Name), ("'''b\nc = 1", Text)]);
        // The next key shows that the array has no end.
        check(
            "a = [\nb = 1\n[c]",
            &[("a", Name), ("b", Name), ("1", Number), ("[c]", Name)],
        );
    }

    #[test]
    fn hostile_texts_do_not_panic() {
        // Every text of four of these pieces.
        let pieces = [
            "",
            "\"",
            "'",
            "\\",
            "[",
            "]",
            "{",
            "=",
            "#",
            "\r",
            "\n",
            "é",
            "1979-05-27",
            " ",
            "07:",
        ];
        for number in 0..pieces.len().pow(4) {
            let piece = |place: u32| pieces[number / pieces.len().pow(place) % pieces.len()];
            let text: String = (0..4).map(piece).collect();
            let mut end = 0;
            for (range, _) in Toml.spans(&text) {
                assert!(end <= range.start && !range.is_empty(), "{text:?}");
                assert!(text.get(range.clone()).is_some(), "{text:?}");
                end = range.end;
            }
        }
    }

    #[test]
    fn long_hostile_texts_are_quick() {
        let start = Instant::now();
        for piece in [
            "[", "{", "a=[", "a={", "\n[", "\"", "\"\n", "'a',", "\\", "a.", "a ", "\"a\" ",
        ] {
            Toml.spans(&format!("a = {}", piece.repeat((256 << 10) / piece.len())));
        }
        assert!(start.elapsed() < Duration::from_secs(10));
    }
}
