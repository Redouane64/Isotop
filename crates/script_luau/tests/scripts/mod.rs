// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use script_checks::{Mistake, Scripts};

pub const SCRIPTS: Scripts = Scripts {
    file_ending: "luau",
    echo: "
        function run_text(a) return echo(a) end
        function run_number(a) return echo_number(a) end
        function run_bool(a) return echo_bool(a) end
        function run_vector(a) return echo_vector(a) end
        function run_entity(a) return echo_entity(a) end
        function run_player(a) return echo_player(a) end
        function run_list(a) return echo_list(a) end
        function run_nothing() return echo() end",
    swap: "
        function run(text, number)
            local a, b = swap(text, number)
            return a, b
        end",
    turn: "function run(list) return { list[2], list[1] } end",
    repeat: "function run(a) return a, a, a, a end",
    call_while_loading: r#"echo("loading")"#,
    remember: r#"
        local text = "a"
        function run()
            text ..= "a"
            return text
        end"#,
    broken: Mistake {
        source: "function run()\n  local = 5\nend",
        line: 2,
    },
    fail: Mistake {
        source: "-- This will not go well.\nfunction run()\n  error('out of luck')\nend",
        line: 3,
    },
    wrong_kind: Mistake {
        source: "function run()\n  echo(5)\nend",
        line: 2,
    },
    too_many: Mistake {
        source: "function run()\n  echo('a', 'b')\nend",
        line: 2,
    },
    unknown: Mistake {
        source: "function run()\n\n  missing()\nend",
        line: 3,
    },
    refused: Mistake {
        source: "function run()\n  refuse()\nend",
        line: 2,
    },
    endless: "function run() while true do end end",
    endless_loading: "while true do end",
    recursion: "function run() return 1 + run() end",
    hoard: "
        local all = {}
        function run()
            while true do table.insert(all, { #all }) end
        end",
};
