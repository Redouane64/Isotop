// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a script that got out of its language can do in the restricted process, which is
//! this program once more: nothing. Cargo does not run these functions itself, because the
//! restricted process has to begin in `main`.

mod breakout;
#[path = "../../script_luau/tests/scripts/mod.rs"]
mod luau;
#[path = "../../script_toy/tests/scripts/mod.rs"]
mod toy;

use breakout::BreakoutModule;
use modules::{Module, RegisterError, Registry, assemble};
use script_api::{
    Barrier, Error, Function, Functions, Kind, Languages, Limits, Parameter, Problem, Script, Value,
};
use script_checks::{Scripts, check};
use script_process::ProcessModule;
use std::net::{TcpListener, UdpSocket};
use std::process::ExitCode;
use std::time::{Duration, Instant};

const LIMITS: Limits = Limits {
    time: Duration::from_secs(20),
    memory: 8 << 20,
};
/// Far more than it takes to notice that a process hangs, for slow computers.
const SOON: Duration = Duration::from_secs(5);

const TESTS: &[(&str, fn())] = &[
    ("languages_do_the_same_there", languages_do_the_same_there),
    ("it_can_do_nothing_outside", it_can_do_nothing_outside),
    ("only_the_process_ends", only_the_process_ends),
    (
        "wrong_answers_end_the_process",
        wrong_answers_end_the_process,
    ),
    (
        "scripts_wait_for_a_new_process",
        scripts_wait_for_a_new_process,
    ),
    (
        "slow_answers_have_a_limit_together",
        slow_answers_have_a_limit_together,
    ),
    (
        "nothing_goes_on_between_calls",
        nothing_goes_on_between_calls,
    ),
    ("time_of_a_call", time_of_a_call),
];

fn main() -> ExitCode {
    let languages: &[&dyn Module] = &[
        &BreakoutModule,
        &script_luau::LuauModule,
        &script_toy::ToyModule,
    ];
    if let Some(code) = script_process::serve(languages) {
        return code;
    }
    let wanted = std::env::args().skip(1).find(|word| !word.starts_with('-'));
    for (name, test) in TESTS {
        if wanted.as_ref().is_none_or(|wanted| name.contains(wanted)) {
            println!("{name}");
            test();
        }
    }
    ExitCode::SUCCESS
}

/// The languages of a module, in the restricted process.
struct Behind(&'static dyn Module);

impl Module for Behind {
    fn info(&self) -> modules::Info {
        self.0.info()
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        self.0.register(registry)?;
        let languages: Languages = registry.take()?;
        *registry.slot() = behind(&languages);
        Ok(())
    }
}

fn behind(languages: &Languages) -> Languages {
    let barrier: Barrier = assemble(&[&ProcessModule]).unwrap().take().unwrap();
    barrier.0(languages)
}

fn languages_do_the_same_there() {
    let languages: [(&dyn Module, &Scripts); 2] = [
        (&Behind(&script_luau::LuauModule), &luau::SCRIPTS),
        (&Behind(&script_toy::ToyModule), &toy::SCRIPTS),
    ];
    for (module, scripts) in languages {
        check(module, scripts);
    }
}

/// Scripts that break out, and what they call.
struct Bench {
    languages: Languages,
    functions: Functions<()>,
}

impl Bench {
    fn new(is_restricted: bool) -> Self {
        let free: Languages = assemble(&[&BreakoutModule]).unwrap().take().unwrap();
        let mut functions = Functions::default();
        let double = Function {
            name: "double",
            description: "Twice as much",
            inputs: vec![Parameter::new("number", Kind::Number, "Any")],
            results: vec![Parameter::new("number", Kind::Number, "Twice that")],
        };
        let logic = |(): &mut (), inputs: &[Value]| match inputs {
            [Value::Number(number)] => Ok(vec![Value::Number(number * 2.0)]),
            _ => unreachable!("the inputs were checked"),
        };
        functions.register(double, logic).unwrap();
        Self {
            languages: if is_restricted { behind(&free) } else { free },
            functions,
        }
    }

    fn try_to_load(&self, limits: Limits) -> Result<Script, Error> {
        let mut nothing = ();
        let mut engine = self.functions.on(&mut nothing);
        self.languages.load("a.breakout", "", limits, &mut engine)
    }

    fn load(&self) -> Script {
        self.try_to_load(LIMITS).unwrap()
    }

    fn call(&self, script: &mut Script, what: &str, with: &str) -> Result<Vec<Value>, Error> {
        let with = Value::Text(with.into());
        script.call(what, &[with], &mut self.functions.on(&mut ()))
    }
}

/// Each attempt succeeds without the barrier, which shows that it is a real one.
fn it_can_do_nothing_outside() {
    let secret = std::env::temp_dir().join(format!("isotope-secret-{}", std::process::id()));
    std::fs::write(&secret, "a secret").unwrap();
    let new = secret.with_extension("new");
    let program = std::env::current_exe().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let address = |address: std::net::SocketAddr| address.to_string();
    let mut attempts = vec![
        ("read", secret.to_str().unwrap().to_string()),
        ("read", program.to_str().unwrap().into()),
        ("list", std::env::temp_dir().to_str().unwrap().into()),
        ("write", new.to_str().unwrap().into()),
        ("delete", new.to_str().unwrap().into()),
        ("connect", address(listener.local_addr().unwrap())),
        ("send", address(socket.local_addr().unwrap())),
        ("listen", "127.0.0.1:0".into()),
        ("run", program.to_str().unwrap().into()),
        ("end", std::process::id().to_string()),
    ];
    if cfg!(windows) {
        attempts.extend(["clipboard", "screen"].map(|what| (what, String::new())));
        // Another computer would get to know who asks for a file. This one shares its disks
        // only with administrators, such as those of the tests on GitHub.
        let shared = secret.to_str().unwrap().replacen(':', "$", 1);
        let shared = format!(r"\\127.0.0.1\{shared}");
        if std::fs::exists(&shared).unwrap_or(false) {
            attempts.push(("read", shared));
        }
    }
    let (free, restricted) = (Bench::new(false), Bench::new(true));
    let mut can = free.load();
    let mut cannot = restricted.load();
    for (what, with) in &attempts {
        if *what == "delete" {
            std::fs::write(&new, "").unwrap();
        }
        let refused = restricted.call(&mut cannot, what, with);
        let why = refused.expect_err(&format!("{what} {with} has to be refused"));
        println!("    {what}: {why}");
        assert!(cannot.defines("run"), "{what}: the process still runs");
        // This would end the tests.
        if *what != "end" {
            let done = free.call(&mut can, what, with);
            done.unwrap_or_else(|why| panic!("{what} {with} works without the barrier: {why}"));
        }
    }
    assert!(new.exists() != attempts.iter().any(|(what, _)| *what == "delete"));
    std::fs::remove_file(&secret).unwrap();

    // Nothing from the environment of the game is there either.
    let names = restricted.call(&mut cannot, "environment", "").unwrap();
    println!("    environment: {names:?}");
    let [Value::Text(names)] = &names[..] else {
        panic!("{names:?}");
    };
    assert!(!names.contains("CARGO"), "{names}");
}

fn only_the_process_ends() {
    for what in ["hoard", "overflow", "abort", "exit", "hang"] {
        let bench = Bench::new(true);
        let [mut script, mut other] = [(); 2].map(|()| bench.load());
        script.set_time_limit(Duration::from_millis(100));
        if what == "hoard" {
            script.set_time_limit(LIMITS.time);
        }
        let start = Instant::now();
        let error = bench.call(&mut script, what, "").unwrap_err();
        println!("    {what}: {error} after {:?}", start.elapsed());
        if what == "hang" {
            assert_eq!(error.problem, Problem::TimeLimit);
            assert!(start.elapsed() < SOON);
        } else {
            assert!(error.to_string().contains("has ended"), "{what}: {error}");
        }
        // The other one was in the same process.
        bench.call(&mut other, "add", "").unwrap_err();
        assert!(!script.defines("run") && !other.defines("run"));
        let mut new = bench.load();
        bench.call(&mut new, "add", "").unwrap();
        bench.call(&mut other, "add", "").unwrap_err();
    }
}

fn wrong_answers_end_the_process() {
    for what in ["nonsense", "flood", "huge", "other"] {
        let bench = Bench::new(true);
        let mut script = bench.load();
        script.set_time_limit(Duration::from_millis(100));
        let start = Instant::now();
        let error = bench.call(&mut script, what, "").unwrap_err();
        println!("    {what}: {error}");
        assert!(start.elapsed() < SOON);
        assert!(!script.defines("run"));
        bench.load();
    }
}

fn scripts_wait_for_a_new_process() {
    let bench = Bench::new(true);
    let mut script = bench.load();
    bench.call(&mut script, "exit", "").unwrap_err();
    // Windows waits up to 16 ms for anything more, which can be enough for a start.
    let short = Limits {
        time: Duration::ZERO,
        ..LIMITS
    };
    let error = bench.try_to_load(short).err().expect("no time for a start");
    assert_eq!(error.problem, Problem::TimeLimit);
    // It went on starting meanwhile.
    bench.load();
}

/// Otherwise a process could slow down every picture without ever being late.
fn slow_answers_have_a_limit_together() {
    let bench = Bench::new(true);
    let mut script = bench.load();
    script.set_time_limit(Duration::from_millis(1));
    let start = Instant::now();
    let mut count = 0;
    while bench.call(&mut script, "take", "40").is_ok() {
        count += 1;
        assert!(count < 20, "{:?}", start.elapsed());
    }
    println!("    {count} slow answers");
    assert!(!script.defines("run"));
}

fn nothing_goes_on_between_calls() {
    let bench = Bench::new(true);
    let mut script = bench.load();
    // Calls in time change nothing.
    for _ in 0..20 {
        bench.call(&mut script, "add", "").unwrap();
        std::thread::sleep(Duration::from_millis(16));
    }
    bench.call(&mut script, "go on", "").unwrap();
    let start = Instant::now();
    while script.defines("run") {
        assert!(start.elapsed() < 2 * SOON);
        std::thread::sleep(Duration::from_millis(16));
    }
    println!("    it ended after {:?}", start.elapsed());
}

/// Only prints it, because it depends on the computer.
fn time_of_a_call() {
    for is_restricted in [false, true] {
        let bench = Bench::new(is_restricted);
        let mut script = bench.load();
        for count in [0, 1, 20] {
            let times = 2000;
            let start = Instant::now();
            for _ in 0..times {
                bench
                    .call(&mut script, "double", &count.to_string())
                    .unwrap();
            }
            let each = start.elapsed() / times;
            println!("    restricted: {is_restricted}, calls of the engine: {count}: {each:?}");
        }
    }
}
