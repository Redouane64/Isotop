// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Takes a script apart into words and signs, one after the other. This also works for
//! scripts that do not run yet, and never fails.

pub const KEYWORDS: [&[u8]; 21] = [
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

/// It ends before an ASCII character or at the end, so never within a character.
#[derive(Clone, Copy, Debug)]
pub struct Token {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    LineEnd,
    Comment,
    /// A name or a keyword.
    Word,
    Number,
    /// In quotes or long brackets.
    Text,
    /// A backtick string, or a part of one that has expressions.
    Backtick {
        /// It begins with a backtick, and not with the `}` of an expression.
        begins: bool,
        /// It ends with the `{` of an expression.
        opens: bool,
    },
    /// One character, or all dots that follow each other.
    Sign,
}

pub struct Tokens<'a> {
    text: &'a str,
    bytes: &'a [u8],
    at: usize,
    /// For every `{` in a backtick string that is still open, how many tables are open in it.
    expressions: Vec<usize>,
}

pub fn tokens(text: &str) -> Tokens<'_> {
    Tokens {
        text,
        bytes: text.as_bytes(),
        at: 0,
        expressions: Vec::new(),
    }
}

impl Iterator for Tokens<'_> {
    type Item = Token;

    fn next(&mut self) -> Option<Token> {
        self.skip(is_space);
        let start = self.at;
        let kind = self.step(self.peek(0)?);
        let end = self.at;
        Some(Token { start, end, kind })
    }
}

impl Tokens<'_> {
    fn peek(&self, ahead: usize) -> Option<u8> {
        self.bytes.get(self.at + ahead).copied()
    }

    fn skip(&mut self, wanted: impl Fn(u8) -> bool) {
        while self.peek(0).is_some_and(&wanted) {
            self.at += 1;
        }
    }

    fn step(&mut self, byte: u8) -> Kind {
        let rest = &self.bytes[self.at..];
        if rest.starts_with(b"--") {
            self.at += 2;
            match long_bracket(&rest[2..]) {
                Some(level) => self.long(level),
                None => self.skip(|byte| !is_line_end(byte)),
            }
            return Kind::Comment;
        }
        match byte {
            _ if is_line_end(byte) => {
                self.at += 1;
                return Kind::LineEnd;
            }
            b'"' | b'\'' => {
                self.at += 1;
                self.quoted(byte);
                return Kind::Text;
            }
            b'`' => {
                self.at += 1;
                let (begins, opens) = (true, self.quoted(byte));
                return Kind::Backtick { begins, opens };
            }
            b'0'..=b'9' => {
                self.number();
                return Kind::Number;
            }
            b'.' if self.peek(1).is_some_and(|next| next.is_ascii_digit()) => {
                self.number();
                return Kind::Number;
            }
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
                        let (begins, opens) = (false, self.quoted(b'`'));
                        return Kind::Backtick { begins, opens };
                    }
                    Some(tables) => *tables -= 1,
                    None => {}
                }
            }
            _ if is_word(byte) => {
                self.skip(is_word);
                return Kind::Word;
            }
            _ => match long_bracket(rest) {
                Some(level) => {
                    self.long(level);
                    return Kind::Text;
                }
                None => self.at += 1,
            },
        }
        Kind::Sign
    }

    /// The rest of a text in quotes, or of a backtick string up to the next expression.
    /// Returns whether an expression begins.
    fn quoted(&mut self, quote: u8) -> bool {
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
        if opens_expression {
            self.at += 1;
            self.expressions.push(0);
        }
        opens_expression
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
    }
}

/// How many `=` are in the `[==[` that this begins with.
pub(crate) fn long_bracket(bytes: &[u8]) -> Option<usize> {
    let rest = bytes.strip_prefix(b"[")?;
    let level = rest.iter().take_while(|byte| **byte == b'=').count();
    (rest.get(level) == Some(&b'[')).then_some(level)
}

/// All of other alphabets too. Luau does not allow them in names, but people write them.
pub fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || !byte.is_ascii()
}

pub fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | 0x0B | 0x0C)
}

pub fn is_line_end(byte: u8) -> bool {
    matches!(byte, b'\n' | b'\r')
}
