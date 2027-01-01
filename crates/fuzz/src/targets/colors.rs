// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The colors of scripts and TOML files in the editor. Projects can come from strangers.

use crate::{Shape, Target};
use highlight_api::Highlighters;
use modules::{Module, assemble};
use std::time::Duration;

const FILE: &str = r##"# A comment
name = "a \"b\"" # another
'other name' . b = [ 1 , -2.5e3 , 0xff , true , 1979-05-27 07:32:00 ]
[[panels.parts]]
text = """
two # lines
"""
inside = { a = 'b' , "c" = { } }
"##;

const SCRIPT: &str = r##"--[=[ long ]=] local a = [[ b ]] -- short
export type Point = { x : number }
function a.b ( c )
if c == 0x1f then continue end
print ( `one { a.b { `two { 1..2 }` } } three` , 'x\z  y' , "\"" , .5 )
end
"##;

pub const COLORS: Target = Target {
    name: "colors",
    // The interface takes text, which `tests/readers.rs` does not look for.
    readers: &[],
    shape: Shape::Text(&[
        "\"",
        "'",
        "`",
        "`{",
        "{",
        "}",
        "[",
        "]",
        "[[",
        "]]",
        "[=[",
        "]=]",
        "--",
        "--[[",
        "#",
        "=",
        ".",
        "..",
        "\\",
        "\\z",
        "\\u{",
        "\"\"\"",
        "'''",
        "0x",
        "1e",
        "1979-05-27",
        "07:32",
        "type",
        "function",
        "(",
        "<",
        "\r",
        "\0",
        "\u{e9}",
        "\u{1f6aa}",
    ]),
    seeds: || vec![FILE.into(), SCRIPT.into()],
    // More than the largest file that the panel shows.
    max_len: 600 << 10,
    max_memory: 128 << 20,
    max_time: Duration::from_secs(2),
    run,
};

fn run(input: &[u8]) -> bool {
    let modules: [&dyn Module; 2] = [
        &highlight_toml::HighlightTomlModule,
        &script_luau::LuauModule,
    ];
    let highlighters: Highlighters = assemble(&modules).unwrap().take().unwrap();
    let text = String::from_utf8_lossy(input);
    assert_eq!(highlighters.endings().len(), modules.len());
    for ending in highlighters.endings() {
        // What a module gets wrong would be left out, so the panel would lose only colors.
        let (spans, wrong) = highlighters.checked(&format!("a.{ending}"), &text);
        assert_eq!(wrong, 0);
        assert!(
            spans
                .iter()
                .all(|(range, _)| !text[range.clone()].is_empty())
        );
    }
    true
}
