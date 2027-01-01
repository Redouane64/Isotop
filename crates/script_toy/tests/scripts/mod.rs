// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use script_checks::{Mistake, Scripts};

pub const SCRIPTS: Scripts = Scripts {
    file_ending: "toy",
    echo: "
        function run_text a
            let b = echo a
            return b
        end
        function run_number a
            let b = echo_number a
            return b
        end
        function run_bool a
            let b = echo_bool a
            return b
        end
        function run_vector a
            let b = echo_vector a
            return b
        end
        function run_entity a
            let b = echo_entity a
            return b
        end
        function run_player a
            let b = echo_player a
            return b
        end
        function run_list a
            let b = echo_list a
            return b
        end
        function run_nothing
            let b = echo
            return b
        end",
    swap: "
        function run text number
            let a b = swap text number
            return a b
        end",
    turn: "
        function run a
            let first = item a 1
            let second = item a 2
            let turned = list second first
            return turned
        end",
    repeat: "
        function run a
            return a a a a
        end",
    call_while_loading: r#"echo "loading""#,
    remember: r#"
        let text = join "a" ""
        function run
            let text = join text "a"
            return text
        end"#,
    broken: Mistake {
        source: "function run\n  let = 5\nend",
        line: 2,
    },
    fail: Mistake {
        source: "# This will not go well.\nfunction run\n  fail out of luck\nend",
        line: 3,
    },
    wrong_kind: Mistake {
        source: "function run\n  echo 5\nend",
        line: 2,
    },
    too_many: Mistake {
        source: "function run\n  echo \"a\" \"b\"\nend",
        line: 2,
    },
    unknown: Mistake {
        source: "function run\n\n  missing\nend",
        line: 3,
    },
    refused: Mistake {
        source: "function run\n  refuse\nend",
        line: 2,
    },
    endless: "
        function run
            again
        end",
    endless_loading: "again",
    recursion: "
        function run
            run
        end",
    hoard: r#"
        let text = join "a" ""
        function run
            let text = join text text
            again
        end"#,
};
