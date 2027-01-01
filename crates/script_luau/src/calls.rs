// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Finds the calls of global functions in a script, without running it.
//!
//! It follows brackets, blocks and types only as far as it needs, in one pass over the
//! words and signs. Wherever it can't tell, it rather finds too little: whoever gets the
//! calls warns about them. In a script that Luau refuses, it may find anything.

use crate::sandbox;
use crate::tokens::{KEYWORDS, Kind, Token, long_bracket, tokens};
use script_api::{Call, Written};
use std::collections::HashSet;

pub fn calls(source: &str) -> Vec<Call> {
    let is_code = |token: &Token| !matches!(token.kind, Kind::LineEnd | Kind::Comment);
    let mut reader = Reader {
        source,
        tokens: tokens(source).filter(is_code).collect(),
        at: 0,
        can_begin: true,
        open: Vec::new(),
        own: HashSet::new(),
        found: Vec::new(),
    };
    while reader.at < reader.tokens.len() {
        reader.step();
    }

    let Reader { own, mut found, .. } = reader;
    found.retain(|call| !own.contains(call.function) && !sandbox::has(call.function));
    let (mut line, mut counted) = (1, 0);
    let calls = found.into_iter().map(|call| {
        line += source[counted..call.start].matches('\n').count();
        counted = call.start;
        Call {
            function: call.function.into(),
            line,
            inputs: call.inputs,
        }
    });
    calls.collect()
}

struct Found<'a> {
    function: &'a str,
    /// Where its name starts.
    start: usize,
    inputs: Vec<Written>,
}

/// What has begun and not ended yet.
#[derive(Clone, Copy, PartialEq)]
enum Open {
    /// The inputs of the call with this number in `found`. The newest input starts with the
    /// token `input`.
    Inputs {
        call: usize,
        input: usize,
    },
    /// Any other `(` or `[`.
    Bracket,
    Table,
    /// In a backtick string.
    Expression,
    /// Everything that needs an `end`.
    Block,
    /// Runs only while Luau checks types. It has the number of calls before it.
    TypeFunction(usize),
    /// An `if` that gives a value, up to its `else`.
    Choice,
}

struct Reader<'a> {
    source: &'a str,
    tokens: Vec<Token>,
    at: usize,
    /// Whether a statement can begin here.
    can_begin: bool,
    open: Vec<Open>,
    /// Every name that the script gives to something, anywhere.
    own: HashSet<&'a str>,
    found: Vec<Found<'a>>,
}

impl<'a> Reader<'a> {
    /// The text of a token. Empty after the last one.
    fn text(&self, i: usize) -> &'a str {
        let token = self.tokens.get(i);
        token.map_or("", |token| &self.source[token.start..token.end])
    }

    /// Whether these signs follow each other without a space.
    fn has_signs(&self, i: usize, signs: &str) -> bool {
        let token = self.tokens.get(i);
        token.is_some_and(|token| self.source[token.start..].starts_with(signs))
    }

    fn name(&self, i: usize) -> Option<&'a str> {
        let is_word = self.tokens.get(i)?.kind == Kind::Word;
        let word = self.text(i);
        (is_word && !KEYWORDS.contains(&word.as_bytes())).then_some(word)
    }

    /// Reads at least one token.
    fn step(&mut self) {
        let i = self.at;
        self.at += 1;
        match self.tokens[i].kind {
            Kind::Word => match self.name(i) {
                Some(name) => self.word(i, name),
                None => self.keyword(i),
            },
            Kind::Backtick { begins, opens } => {
                if !begins {
                    self.close(|open| open == Open::Expression);
                }
                if opens {
                    self.open.push(Open::Expression);
                }
                self.can_begin = !opens;
            }
            Kind::Sign => self.sign(i),
            _ => self.can_begin = true,
        }
    }

    /// Ends what was opened last, if it is the right thing.
    fn close(&mut self, is_right: impl Fn(Open) -> bool) -> Option<Open> {
        self.open.pop_if(|open| is_right(*open))
    }

    fn keyword(&mut self, i: usize) {
        self.can_begin = match self.text(i) {
            "function" => {
                self.function(Open::Block);
                true
            }
            "local" => {
                if self.text(self.at) != "function" {
                    self.names();
                }
                true
            }
            "for" => {
                self.names();
                false
            }
            "if" => {
                let is_statement = self.can_begin;
                let open = if is_statement {
                    Open::Block
                } else {
                    Open::Choice
                };
                self.open.push(open);
                false
            }
            "then" => self.open.last() != Some(&Open::Choice),
            "else" => self.close(|open| open == Open::Choice).is_none(),
            "do" => {
                self.open.push(Open::Block);
                true
            }
            "end" => {
                let is_block = |open| matches!(open, Open::Block | Open::TypeFunction(_));
                if let Some(Open::TypeFunction(calls)) = self.close(is_block) {
                    self.found.truncate(calls);
                }
                true
            }
            "break" | "false" | "nil" | "repeat" | "true" => true,
            _ => false,
        };
    }

    fn word(&mut self, i: usize, name: &'a str) {
        let can_begin = std::mem::replace(&mut self.can_begin, true);
        let before = i.checked_sub(1).map_or("", |before| self.text(before));
        if matches!(before, "." | ":") {
            return;
        }
        let next = self.text(i + 1);
        if can_begin && name == "const" && self.name(i + 1).is_some() {
            return self.names();
        }
        if can_begin && name == "type" && next == "function" {
            self.at += 1;
            return self.function(Open::TypeFunction(self.found.len()));
        }
        if can_begin && name == "type" && self.name(i + 1).is_some() {
            self.at += 1;
            if self.text(self.at) == "<" {
                self.type_brackets();
            }
            if self.text(self.at) == "=" {
                self.at += 1;
                self.a_type();
            }
            return;
        }

        // One of `a, b = 1, 2`, or `a += 1`. What only looks like it does no harm.
        let is_in_block = matches!(
            self.open.last(),
            None | Some(Open::Block | Open::TypeFunction(_))
        );
        let gets_value = matches!(next, "," | "=" | "+" | "-" | "*" | "/" | "%" | "^" | "..");
        if is_in_block && gets_value && (can_begin || before == ",") {
            self.own.insert(name);
            return;
        }

        let Some(next) = self.tokens.get(i + 1) else {
            return;
        };
        let inputs = match next.kind {
            Kind::Sign if self.text(i + 1) == "(" => {
                // Luau refuses this, because a statement could begin with the bracket.
                if self.source[self.tokens[i].end..next.start].contains('\n') {
                    return;
                }
                let (call, input) = (self.found.len(), i + 2);
                self.open.push(Open::Inputs { call, input });
                self.at += 1;
                self.can_begin = false;
                Vec::new()
            }
            Kind::Sign if self.text(i + 1) == "{" => vec![Written::Other],
            Kind::Text => vec![self.written(i + 1, i + 2)],
            _ => return,
        };
        self.found.push(Found {
            function: name,
            start: self.tokens[i].start,
            inputs,
        });
    }

    fn sign(&mut self, i: usize) {
        self.can_begin = false;
        match self.text(i) {
            "(" | "[" => self.open.push(Open::Bracket),
            "{" => self.open.push(Open::Table),
            ")" => {
                let is_right = |open| matches!(open, Open::Bracket | Open::Inputs { .. });
                if let Some(Open::Inputs { call, input }) = self.close(is_right)
                    && input < i
                {
                    let written = self.written(input, i);
                    self.found[call].inputs.push(written);
                }
                self.can_begin = true;
            }
            "]" => {
                self.close(|open| open == Open::Bracket);
                self.can_begin = true;
            }
            "}" => {
                self.close(|open| open == Open::Table);
                self.can_begin = true;
            }
            ";" | "..." => self.can_begin = true,
            "," => {
                if let Some(Open::Inputs { call, input }) = self.open.last().copied() {
                    let written = self.written(input, i);
                    self.found[call].inputs.push(written);
                    self.open.pop();
                    let input = i + 1;
                    self.open.push(Open::Inputs { call, input });
                }
            }
            ":" if self.has_signs(i, "::") => {
                self.at += 1;
                self.a_type();
                self.can_begin = true;
            }
            // The types in `f<<number>>()`.
            "<" if self.has_signs(i, "<<") => {
                self.at = i;
                self.type_brackets();
                self.can_begin = true;
            }
            // `@native` or `@[deprecated { use = "other" }]`.
            "@" => {
                match self.text(self.at) {
                    "[" => self.brackets(),
                    _ => self.at += 1,
                }
                self.can_begin = true;
            }
            _ => {}
        }
    }

    /// An input that has these tokens.
    fn written(&self, start: usize, end: usize) -> Written {
        if end != start + 1 {
            return Written::Other;
        }
        if let Some(name) = self.name(start) {
            return Written::Variable(name.into());
        }
        let text = match self.tokens[start].kind {
            Kind::Text | Kind::Backtick { opens: false, .. } => plain_text(self.text(start)),
            _ => None,
        };
        text.map_or(Written::Other, |text| Written::Text(text.into()))
    }

    /// What follows `function`, up to its body.
    fn function(&mut self, open: Open) {
        if let Some(name) = self.name(self.at) {
            self.at += 1;
            if !matches!(self.text(self.at), "." | ":") {
                self.own.insert(name);
            }
            while matches!(self.text(self.at), "." | ":") {
                if self.text(self.at) == ":" {
                    self.own.insert("self");
                }
                self.at += 2;
            }
        }
        if self.text(self.at) == "<" {
            self.type_brackets();
        }
        if self.text(self.at) == "(" {
            self.at += 1;
            self.names();
            if self.text(self.at) == ")" {
                self.at += 1;
            }
            self.annotation();
        }
        self.open.push(open);
        self.can_begin = true;
    }

    /// New variables with commas in between, and `...` among the inputs of a function.
    fn names(&mut self) {
        loop {
            match self.name(self.at) {
                Some(name) => {
                    self.own.insert(name);
                }
                None if self.text(self.at) == "..." => {}
                None => return,
            }
            self.at += 1;
            self.annotation();
            if self.text(self.at) != "," {
                return;
            }
            self.at += 1;
        }
    }

    /// A `:` and a type, if they are there.
    fn annotation(&mut self) {
        if self.text(self.at) == ":" {
            self.at += 1;
            self.a_type();
        }
    }

    /// Skips a type. It ends where nothing connects it with what follows.
    fn a_type(&mut self) {
        let mut needs_more = true;
        loop {
            let word = self.text(self.at);
            let kind = self.tokens.get(self.at).map(|token| token.kind);
            if needs_more {
                let is_name =
                    self.name(self.at).is_some() || matches!(word, "nil" | "true" | "false");
                match word {
                    // Before the first of several, or before the type of every `...`.
                    "|" | "&" | "..." => self.at += 1,
                    // `<T>(T) -> T`
                    "<" => self.type_brackets(),
                    "(" | "{" => {
                        self.type_brackets();
                        needs_more = false;
                    }
                    "typeof" if self.text(self.at + 1) == "(" => {
                        self.at += 1;
                        self.brackets();
                        needs_more = false;
                    }
                    _ if is_name => {
                        self.at += 1;
                        while self.text(self.at) == "." {
                            self.at += 2;
                        }
                        if self.text(self.at) == "<" {
                            self.type_brackets();
                        }
                        needs_more = false;
                    }
                    _ if matches!(kind, Some(Kind::Text | Kind::Backtick { .. })) => {
                        self.at += 1;
                        needs_more = false;
                    }
                    _ => return,
                }
            } else {
                match word {
                    "?" | "..." => self.at += 1,
                    "|" | "&" => {
                        self.at += 1;
                        needs_more = true;
                    }
                    "-" if self.has_signs(self.at, "->") => {
                        self.at += 2;
                        needs_more = true;
                    }
                    _ => return,
                }
            }
        }
    }

    /// Skips brackets in a type, with everything inside.
    fn type_brackets(&mut self) {
        let mut depth = 0;
        while self.at < self.tokens.len() {
            match self.text(self.at) {
                "typeof" if self.text(self.at + 1) == "(" => {
                    self.at += 1;
                    self.brackets();
                    continue;
                }
                "-" if self.has_signs(self.at, "->") => self.at += 1,
                "(" | "[" | "{" | "<" => depth += 1,
                ")" | "]" | "}" | ">" => depth -= 1,
                _ => {}
            }
            self.at += 1;
            if depth == 0 {
                return;
            }
        }
    }

    /// Skips brackets with code inside, where `<` compares.
    fn brackets(&mut self) {
        let mut depth = 0;
        while self.at < self.tokens.len() {
            match self.text(self.at) {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => depth -= 1,
                _ => {}
            }
            self.at += 1;
            if depth == 0 {
                return;
            }
        }
    }
}

/// What is in a text without expressions, if it has no escapes.
fn plain_text(text: &str) -> Option<&str> {
    if let Some(level) = long_bracket(text.as_bytes()) {
        let inside = text.get(level + 2..text.len().checked_sub(level + 2)?)?;
        let is_plain = text.ends_with(']') && !inside.contains('\r');
        return is_plain.then(|| inside.strip_prefix('\n').unwrap_or(inside));
    }
    let quote = text.chars().next()?;
    let inside = text.strip_prefix(quote)?.strip_suffix(quote)?;
    (!inside.contains('\\')).then_some(inside)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Luau has to understand it too, or the test says nothing.
    fn names(source: &str) -> Vec<String> {
        let compiled = mlua::chunk::Compiler::new().compile(source);
        assert!(compiled.is_ok(), "{source}: {compiled:?}");
        calls(source).into_iter().map(|c| c.function).collect()
    }

    fn inputs(source: &str) -> Vec<Written> {
        names(source);
        calls(source).swap_remove(0).inputs
    }

    fn text(text: &str) -> Written {
        Written::Text(text.into())
    }

    fn variable(name: &str) -> Written {
        Written::Variable(name.into())
    }

    #[test]
    fn calls_are_found_in_their_lines() {
        let source = r#"--[[ no("x")
]] first("a")
function run(self)
    if get(self, "x") then log "b" end
    local all = { find [[c]], [find_all "d"] = pick { 1 } }
    print(`{get(self, `{
        name(self)}`)} no()`)
    return if all then left() else right(), x:method(), x.field(), last
        "e"
end"#;
        let found = calls(source);
        let found: Vec<_> = found.iter().map(|c| (&*c.function, c.line)).collect();
        let expected = [
            ("first", 2),
            ("get", 4),
            ("log", 4),
            ("find", 5),
            ("find_all", 5),
            ("pick", 5),
            ("print", 6),
            ("get", 6),
            ("name", 7),
            ("left", 8),
            ("right", 8),
            ("last", 8),
        ];
        assert_eq!(found, expected);
    }

    #[test]
    fn inputs_are_split_at_the_right_commas() {
        use Written::Other;
        let some = inputs("f(self, 'a, b', `c`, [=[\nd]=], 1, nil, `{x}`, \"\\n\", ...)");
        let plain = [variable("self"), text("a, b"), text("c"), text("d")];
        assert_eq!(some[..4], plain);
        assert_eq!(some[4..], [Other, Other, Other, Other, Other]);
        assert_eq!(inputs("f()"), []);
        assert_eq!(inputs("f { 1, 2 }"), [Other]);
        assert_eq!(inputs("f 'a'"), [text("a")]);
        for one in [
            "(g(1, 2))",
            "{ 1, 2; 3 }",
            "g(1, 2)",
            "a[g(1, 2)]",
            "-a",
            "a.b",
            "('a')",
            "`{g(1, 2)}{3}`",
            "x :: Map<string, (number, Foo) -> ...any>",
            "x :: typeof(g(1 < 2, 3))?",
            "g<<A, B>>(1)",
            "if a then b else c",
            "if a then if b then c else d elseif e then g else h",
            "function(a: Map<A, B>, ...: C): (A, B) local d, e = 1, 2 end",
            "function() if a then b, c = 1, 2 elseif d then end return 1, 2 end",
            "function() for a, b in c do while d do e, g = 1, 2 end end end",
            "function() x = if a then b else c if d then e, g = 1, 2 end end",
            "function() repeat local a, b = 1, 2 until a if b then end end",
        ] {
            let source = format!("f({one}, 'end')");
            assert_eq!(inputs(&source), [Other, text("end")], "{one}");
        }
    }

    #[test]
    fn what_the_script_or_luau_defines_is_left_out() {
        for source in [
            "f() local f",
            "f() local a, f = 1",
            "f() const f = 1",
            "f() local function f() end",
            "const function f() end f()",
            "function f() end f()",
            "function a(b: Map<A, B>, f: () -> ()) f() end",
            "x = function(f) f() end",
            "for a, f in b do f() end",
            "f = 1 f()",
            "local b = a f = 1 f()",
            "a, f = 1, 2 f()",
            "a.b, f = 1, 2 f()",
            "a[1], f, b = 1, 2 f()",
            "f += 1 f()",
            "f ..= 'a' f()",
            "x = { a = function() f = 1 end } f()",
            "if a then f = b end f()",
            "local a: number? f = 1 f()",
            "function a:b() self() end",
            "pcall(a) typeof(a) math(a) string.format(a)",
        ] {
            assert_eq!(names(source), [""; 0], "{source}");
        }
        // These are not variables.
        for source in ["x = { f = 1 } f()", "a.f = 1 f()", "function a.f() end f()"] {
            assert_eq!(names(source), ["f"], "{source}");
        }
    }

    #[test]
    fn types_are_no_calls() {
        assert_eq!(calls("local a = b\n(x)()"), []);
        for source in [
            "type F = (x: number) -> ()",
            "export type F<T, U... = (A, B)> = { f: (x: T) -> (U...), [A]: B }",
            "type F = <T>(T) -> T & Foo & (B)",
            "type F = | 'a' | \"b\"\ntype G = typeof(f(1 < 2)) | Foo<typeof(f(1))>",
            "type function F(a) return f(a, function() f() end) end",
            "local a: Foo (x)()",
            "local a = b :: m.Foo (x)()",
            "function a(): Foo (x)() end",
            "function a<T...>(...: T...): (T...) end",
            "@native function a() end",
            "@[deprecated { use = 'f' }, native] local function a() end",
            "function f()\n end",
        ] {
            assert_eq!(names(source), [""; 0], "{source}");
        }
        for source in [
            "type F = Foo f()",
            "type F = (A) -> B? f()",
            "type function F() end f()",
            "local type = type f()",
            "local a = type\nb = f()",
            "local a: Foo = f()",
            "local a = (b :: Foo) .. f()",
            "function a(): Foo<A> f() end",
            "function a(b) return b end f()",
            "@native function a() f() end",
        ] {
            assert_eq!(names(source), ["f"], "{source}");
        }
    }

    #[test]
    fn no_text_causes_a_panic() {
        let pieces = [
            "f(",
            "f",
            ")",
            "(",
            "{",
            "}",
            "`{",
            "`",
            "]",
            ",",
            "\"",
            "[[",
            "::",
            ":",
            "<<",
            ">",
            "->",
            "@",
            "@[",
            "function ",
            "type ",
            "typeof(",
            "const ",
            "local ",
            "if ",
            "then ",
            "else ",
            "end ",
            "=",
            ".",
            "...",
            "ä",
            "\n",
        ];
        for a in pieces {
            for b in pieces {
                for c in pieces {
                    for d in pieces {
                        calls(&[a, b, c, d].concat());
                    }
                }
            }
        }
    }

    #[test]
    fn hostile_texts_are_quick() {
        let pieces = [
            "f(",
            "f{",
            "f",
            "f ",
            "f\n",
            "f'a'",
            "f(a,",
            "a,",
            "`{",
            "`{f(",
            "{",
            "(",
            "a::",
            "a::b<",
            "a::(",
            "::",
            "<<",
            "a<<b>>",
            "function ",
            "function(",
            "function a.",
            "function a:b(c:",
            "type a<",
            "type a=",
            "type function ",
            "typeof(",
            "a::typeof(",
            "if ",
            "if a then ",
            "else ",
            "do ",
            "end ",
            "@",
            "@[",
            "local a,",
            "a=",
            "...",
            "->",
            "[[",
            "[=",
            "\"",
            "--[[",
        ];
        let start = Instant::now();
        for piece in pieces {
            let text = piece.repeat(256 * 1024 / piece.len());
            calls(&text);
            for before in ["f(", "type a = ", "local a: ", "a `{"] {
                calls(&format!("{before}{text}"));
            }
        }
        let time = start.elapsed();
        assert!(time < Duration::from_secs(30), "{time:?}");
    }
}
