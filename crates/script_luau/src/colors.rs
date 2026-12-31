// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Colors for scripts in the editor. It only looks at words and signs, one after the
//! other, so it also works for scripts that do not run yet.

use highlight_api::{Highlighter, Part, Span};

pub struct Colors;

impl Highlighter for Colors {
    fn file_ending(&self) -> &'static str {
        "luau"
    }

    fn spans(&self, text: &str) -> Vec<Span> {
        let mut scanner = Scanner {
            text,
            bytes: text.as_bytes(),
            at: 0,
            before: b"",
            begins_line: true,
            in_definition: false,
            expressions: Vec::new(),
            spans: Vec::new(),
        };
        while let Some(byte) = scanner.peek(0) {
            scanner.step(byte);
        }
        scanner.spans
    }
}

const KEYWORDS: [&[u8]; 21] = [
    b"and",
    b"break",
    b"do",
    b"else",
    b"elseif",
    b"end",
    b"false",
    b"for",
    b"function",
    b"if",
    b"in",
    b"local",
    b"nil",
    b"not",
    b"or",
    b"repeat",
    b"return",
    b"then",
    b"true",
    b"until",
    b"while",
];

/// Every span ends before an ASCII character or at the end, so never within a character.
struct Scanner<'a> {
    text: &'a str,
    bytes: &'a [u8],
    at: usize,
    /// The last word, number, text or sign.
    before: &'a [u8],
    /// Nothing but spaces and comments came before on this line.
    begins_line: bool,
    /// Within the name after `function`, such as `a.b:c`.
    in_definition: bool,
    /// For every `{` in a backtick string that is still open, how many tables are open in it.
    expressions: Vec<usize>,
    spans: Vec<Span>,
}

impl<'a> Scanner<'a> {
    fn peek(&self, ahead: usize) -> Option<u8> {
        self.bytes.get(self.at + ahead).copied()
    }

    fn skip(&mut self, wanted: impl Fn(u8) -> bool) {
        while self.peek(0).is_some_and(&wanted) {
            self.at += 1;
        }
    }

    fn add(&mut self, start: usize, part: Part) {
        if start < self.at {
            self.spans.push((start..self.at, part));
        }
    }

    fn step(&mut self, byte: u8) {
        let start = self.at;
        if is_line_end(byte) || byte.is_ascii_whitespace() {
            self.at += 1;
            self.begins_line |= is_line_end(byte);
            return;
        }
        if self.bytes[start..].starts_with(b"--") {
            self.at += 2;
            match long_bracket(&self.bytes[self.at..]) {
                Some(level) => self.long(level),
                None => self.skip(|byte| !is_line_end(byte)),
            }
            self.add(start, Part::Comment);
            return;
        }

        match byte {
            b'"' | b'\'' | b'`' => {
                self.at += 1;
                self.quoted(start, byte);
            }
            b'0'..=b'9' => self.number(),
            b'.' if self.peek(1).is_some_and(|next| next.is_ascii_digit()) => self.number(),
            // Together, so that the last dot of `a..5` does not begin a number.
            b'.' => self.skip(|byte| byte == b'.'),
            b'{' => {
                self.at += 1;
                if let Some(tables) = self.expressions.last_mut() {
                    *tables += 1;
                }
            }
            b'}' => {
                self.at += 1;
                match self.expressions.last_mut() {
                    Some(0) => {
                        self.expressions.pop();
                        self.quoted(self.at, b'`');
                    }
                    Some(tables) => *tables -= 1,
                    None => {}
                }
            }
            _ if is_word(byte) => self.word(),
            _ => match long_bracket(&self.bytes[start..]) {
                Some(level) => {
                    self.long(level);
                    self.add(start, Part::Text);
                }
                None => self.at += 1,
            },
        }

        self.before = &self.bytes[start..self.at];
        self.in_definition = match self.before {
            b"function" => true,
            b"." | b":" => self.in_definition,
            _ => self.in_definition && is_word(byte),
        };
        self.begins_line = false;
    }

    /// The rest of a text in quotes, or of a backtick string up to the next expression.
    fn quoted(&mut self, start: usize, quote: u8) {
        let mut opens_expression = false;
        while let Some(byte) = self.peek(0) {
            match byte {
                b'\\' => {
                    self.escape();
                    continue;
                }
                b'{' if quote == b'`' => opens_expression = true,
                _ if is_line_end(byte) => {}
                _ => {
                    self.at += 1;
                    if byte != quote {
                        continue;
                    }
                }
            }
            break;
        }
        self.add(start, Part::Text);
        if opens_expression {
            self.at += 1;
            self.expressions.push(0);
        }
    }

    fn escape(&mut self) {
        let escaped = self.peek(1);
        self.at = (self.at + 2).min(self.bytes.len());
        match (escaped, self.peek(0)) {
            // One line end, or the `{` of `\u{7A}`, which is no expression.
            (Some(b'\r'), Some(b'\n')) | (Some(b'u'), Some(b'{')) => self.at += 1,
            (Some(b'z'), _) => self.skip(|byte| is_line_end(byte) || is_space(byte)),
            _ => {}
        }
    }

    /// From `[[` to `]]`, with `level` times `=` in between. Without an end, everything
    /// that follows belongs to it, so nothing is searched twice.
    fn long(&mut self, level: usize) {
        let inside = self.at + level + 2;
        let end = format!("]{}]", "=".repeat(level));
        self.at = match self.text[inside..].find(&end) {
            Some(length) => inside + length + end.len(),
            None => self.text.len(),
        };
    }

    fn number(&mut self) {
        let start = self.at;
        let is_digit = |byte: u8| byte.is_ascii_digit() || byte == b'_';
        if !matches!(self.bytes[start..], [b'0', b'x' | b'X' | b'b' | b'B', ..]) {
            self.skip(is_digit);
            if self.peek(0) == Some(b'.') && self.peek(1) != Some(b'.') {
                self.at += 1;
                self.skip(is_digit);
            }
            if matches!(self.peek(0), Some(b'e' | b'E')) {
                self.at += 1;
                if matches!(self.peek(0), Some(b'+' | b'-')) {
                    self.at += 1;
                }
            }
        }
        self.skip(is_word);
        self.add(start, Part::Number);
    }

    fn word(&mut self) {
        let start = self.at;
        self.skip(is_word);
        let word = &self.bytes[start..self.at];
        if KEYWORDS.contains(&word) || self.is_keyword_here(word) {
            self.add(start, Part::Keyword);
        } else if self.is_function() {
            self.add(start, Part::Name);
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

/// How many `=` are in the `[==[` that this begins with.
fn long_bracket(bytes: &[u8]) -> Option<usize> {
    let rest = bytes.strip_prefix(b"[")?;
    let level = rest.iter().take_while(|byte| **byte == b'=').count();
    (rest.get(level) == Some(&b'[')).then_some(level)
}

/// All of other alphabets too. Luau does not allow them in names, but people write them.
fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || !byte.is_ascii()
}

fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | 0x0B | 0x0C)
}

fn is_line_end(byte: u8) -> bool {
    matches!(byte, b'\n' | b'\r')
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
