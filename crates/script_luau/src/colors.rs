// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Colors for scripts in the editor. It only looks at words and signs, one after the
//! other, so it also works for scripts that do not run yet.

use crate::tokens::{KEYWORDS, Kind, Token, is_line_end, is_space, is_word, long_bracket, tokens};
use highlight_api::{Highlighter, Part, Span};

pub struct Colors;

impl Highlighter for Colors {
    fn file_ending(&self) -> &'static str {
        "luau"
    }

    fn spans(&self, text: &str) -> Vec<Span> {
        let mut painter = Painter {
            bytes: text.as_bytes(),
            at: 0,
            before: b"",
            begins_line: true,
            in_definition: false,
            spans: Vec::new(),
        };
        for token in tokens(text) {
            painter.step(token);
        }
        painter.spans
    }
}

struct Painter<'a> {
    bytes: &'a [u8],
    /// After the newest word or sign.
    at: usize,
    /// The last word, number, text or sign.
    before: &'a [u8],
    /// Nothing but spaces and comments came before on this line.
    begins_line: bool,
    /// Within the name after `function`, such as `a.b:c`.
    in_definition: bool,
    spans: Vec<Span>,
}

impl<'a> Painter<'a> {
    fn add(&mut self, start: usize, end: usize, part: Part) {
        if start < end {
            self.spans.push((start..end, part));
        }
    }

    fn step(&mut self, token: Token) {
        let Token { start, end, kind } = token;
        self.at = end;
        match kind {
            Kind::LineEnd => {
                self.begins_line = true;
                return;
            }
            Kind::Comment => {
                self.add(start, end, Part::Comment);
                return;
            }
            Kind::Word => self.word(start),
            Kind::Number => self.add(start, end, Part::Number),
            Kind::Text => self.add(start, end, Part::Text),
            // Without the braces of expressions.
            Kind::Backtick { begins, opens } => self.add(
                start + usize::from(!begins),
                end - usize::from(opens),
                Part::Text,
            ),
            Kind::Sign => {}
        }

        self.before = &self.bytes[start..end];
        self.in_definition = match self.before {
            b"function" => true,
            b"." | b":" => self.in_definition,
            _ => self.in_definition && kind == Kind::Word,
        };
        self.begins_line = false;
    }

    fn word(&mut self, start: usize) {
        let word = &self.bytes[start..self.at];
        if KEYWORDS.contains(&word) || self.is_keyword_here(word) {
            self.add(start, self.at, Part::Keyword);
        } else if self.is_function() {
            self.add(start, self.at, Part::Name);
        }
    }

    /// What follows on the same line.
    fn following(&self) -> &'a [u8] {
        let rest = &self.bytes[self.at..];
        let spaces = rest.iter().take_while(|byte| is_space(**byte)).count();
        &rest[spaces..]
    }

    /// For words that are also allowed as names.
    fn is_keyword_here(&self, word: &[u8]) -> bool {
        if !matches!(word, b"const" | b"continue" | b"export" | b"type")
            || matches!(self.before, b"." | b":")
        {
            return false;
        }
        let following = self.following();
        let length = following.iter().take_while(|byte| is_word(**byte)).count();
        let next = &following[..length];
        match word {
            b"continue" => {
                let can_begin = self.begins_line
                    || matches!(self.before, b"do" | b"else" | b"end" | b"repeat" | b"then")
                    || matches!(self.before.first(), Some(b'0'..=b'9'))
                    || matches!(
                        self.before.last(),
                        Some(b')' | b']' | b'}' | b'"' | b'\'' | b'`' | b';')
                    );
                let ends = following
                    .first()
                    .is_none_or(|byte| is_line_end(*byte) || *byte == b';' || is_word(*byte));
                can_begin && (ends || following.starts_with(b"--"))
            }
            b"export" => next == b"type",
            _ => next == b"function" || (!next.is_empty() && !KEYWORDS.contains(&next)),
        }
    }

    fn is_function(&self) -> bool {
        let following = self.following();
        match following.first() {
            Some(b'(' | b'"' | b'\'' | b'{') => true,
            Some(b'<') if following.starts_with(b"<<") => true,
            Some(b'<') => self.in_definition || self.before == b"function",
            _ => long_bracket(following).is_some(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Part::{Comment, Keyword, Name, Number, Text};
    use std::time::{Duration, Instant};

    /// Also checks what the interface promises.
    fn parts(text: &str) -> Vec<(&str, Part)> {
        let mut end = 0;
        let spans = Colors.spans(text).into_iter();
        spans
            .map(|(range, part)| {
                assert!(end <= range.start && !range.is_empty(), "{range:?}");
                end = range.end;
                (&text[range], part)
            })
            .collect()
    }

    #[test]
    fn a_script_gets_its_colors() {
        let script = r#"--[=[ Long ]]
comment ]=] export type Point = { x: number }
local type, half = type(x), .5 -- short
function doors.open<T>(self: T)
    if half then (self.type)() end
    for i = 1, 0xFF_a do continue end
    print("a\"b\z
        c", 'd\
e', [[f]], [=[g]]h]=])
    greet `{1e-3}\{no\u{7A} {f{ x = `<{"}"}>` }}!`
    require "x"; a[b[1]] = 1..2
end"#;
        let expected = [
            ("--[=[ Long ]]\ncomment ]=]", Comment),
            ("export", Keyword),
            ("type", Keyword),
            ("local", Keyword),
            ("type", Name),
            (".5", Number),
            ("-- short", Comment),
            ("function", Keyword),
            ("open", Name),
            ("if", Keyword),
            ("then", Keyword),
            ("end", Keyword),
            ("for", Keyword),
            ("1", Number),
            ("0xFF_a", Number),
            ("do", Keyword),
            ("continue", Keyword),
            ("end", Keyword),
            ("print", Name),
            ("\"a\\\"b\\z\n        c\"", Text),
            ("'d\\\ne'", Text),
            ("[[f]]", Text),
            ("[=[g]]h]=]", Text),
            ("`", Text),
            ("1e-3", Number),
            ("\\{no\\u{7A} ", Text),
            ("f", Name),
            ("`<", Text),
            ("\"}\"", Text),
            (">`", Text),
            ("!`", Text),
            ("require", Name),
            ("\"x\"", Text),
            ("1", Number),
            ("1", Number),
            ("2", Number),
            ("end", Keyword),
        ];
        assert_eq!(parts(script), expected);
    }

    #[test]
    fn some_words_are_keywords_only_in_some_places() {
        assert_eq!(parts("x.type = export\ncontinue = type"), []);
        assert_eq!(parts("type\nPoint"), []);
        assert_eq!(parts("x:continue()"), [("continue", Name)]);
        assert_eq!(parts("x = y\ncontinue -- z")[0], ("continue", Keyword));
        let function = [("type", Keyword), ("function", Keyword), ("f", Name)];
        assert_eq!(parts("type function f()"), function);
        let constant = [("const", Keyword), ("5", Number)];
        assert_eq!(parts("const N = 5; x.const = const"), constant);
        for before in ["skip()", "x = 1", "if a then end"] {
            let text = format!("{before} continue end");
            assert!(parts(&text).contains(&("continue", Keyword)), "{text}");
        }
        assert_eq!(parts("f<<number>>()"), [("f", Name)]);
        assert_eq!(parts("a..5"), [("5", Number)]);
    }

    #[test]
    fn unfinished_texts_end_where_they_should() {
        for quote in ["\"", "'", "`"] {
            let text = format!("{quote}ä\r\nlocal");
            let first = &text[..3];
            assert_eq!(parts(&text), [(first, Text), ("local", Keyword)]);
        }
        assert_eq!(parts("[=[ a ]]\nlocal"), [("[=[ a ]]\nlocal", Text)]);
        assert_eq!(parts("--[[ a\nlocal"), [("--[[ a\nlocal", Comment)]);
        assert_eq!(parts("--[= a\nlocal")[1], ("local", Keyword));
    }

    #[test]
    fn no_text_causes_a_panic() {
        let pieces = [
            "`",
            "{",
            "}",
            "\\",
            "\\z",
            "\\u{",
            "\"",
            "[[",
            "[=",
            "]]",
            "--",
            "\r\n",
            "\0",
            "ä",
            "🚪",
            "type ",
            "0x",
            "1e",
            ".",
            "function ",
            "<",
        ];
        for a in pieces {
            for b in pieces {
                for c in pieces {
                    for d in pieces {
                        parts(&[a, b, c, d].concat());
                    }
                }
            }
        }
    }

    #[test]
    fn hostile_texts_are_quick() {
        let pieces = [
            "`{",
            "`{{",
            "[[",
            "[=[",
            "[====",
            "--[==",
            "--[=[\n",
            "]=",
            "[=",
            "a[=",
            "\"\n",
            "`\n",
            "\\",
            "\"\\z ",
            "`{}",
            "type ",
            "a ",
            ".",
            "1.",
            "function a.",
            "ä",
        ];
        let start = Instant::now();
        for piece in pieces {
            let text = piece.repeat(256 * 1024 / piece.len());
            parts(&text);
            // One long run after a beginning, and one that only ends almost right.
            parts(&format!("a{text}"));
            parts(&format!("[{}[{text}", "=".repeat(1000)));
        }
        for sign in ["=", " ", "]"] {
            let run = sign.repeat(256 * 1024);
            parts(&format!("a [{run}"));
            parts(&format!("type{run}"));
            parts(&format!("[[{run}"));
        }
        let time = start.elapsed();
        assert!(time < Duration::from_secs(20), "{time:?}");
    }
}
