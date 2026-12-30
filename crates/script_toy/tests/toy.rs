// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use modules::{Info, Module, RegisterError, Registry, assemble};
use script_api::{Functions, Languages, Limits, Problem};
use script_checks::{Mistake, Scripts, check};
use script_toy::ToyModule;
use std::time::Duration;

const SCRIPTS: Scripts = Scripts {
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

#[test]
fn it_passes_the_shared_checks() {
    check(&ToyModule, &SCRIPTS);
}

/// The same language from another module.
struct Copied;

impl Module for Copied {
    fn info(&self) -> Info {
        Info {
            name: "copied",
            ..ToyModule.info()
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        ToyModule.register(registry)
    }
}

#[test]
fn two_languages_cannot_read_the_same_files() {
    let error = assemble(&[&ToyModule, &Copied]).err().unwrap();
    assert_eq!(
        error.to_string(),
        "module `copied` failed to register: Toy and Toy both read files that end with .toy"
    );
}

#[test]
fn the_file_ending_chooses_the_language() {
    let languages: Languages = assemble(&[&ToyModule]).unwrap().take().unwrap();
    let functions = Functions::<()>::default();
    let limits = Limits {
        time: Duration::from_secs(1),
        memory: 1000,
    };
    let load = |file| languages.load(file, "", limits, &mut functions.on(&mut ()));
    assert!(load("scripts/door.toy").is_ok());
    for file in ["scripts/door.wasm", "scripts/door", "toy", "door.toy.txt"] {
        let error = load(file).err().unwrap();
        assert_eq!(error.problem, Problem::UnknownLanguage);
        assert_eq!(error.file, file);
    }
}
