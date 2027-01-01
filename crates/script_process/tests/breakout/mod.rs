// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A language whose scripts can do whatever the system lets their process do, as if they
//! had broken out of a real one.

use modules::{Module, Provides, RegisterError, Registry};
use script_api::{Engine, Fault, Language, Languages, Limits, Problem, Program, Value};
use std::hint::black_box;
use std::io::{self, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::process::Command;
use std::time::{Duration, Instant};
use std::{env, fs, thread};

pub struct BreakoutModule;

impl Module for BreakoutModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "breakout",
            version: "0",
            provides: &[Provides::Choice("script language")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        // Otherwise Rust panics in the restricted process, because Windows can't load the
        // library for the network there. This one is already past that.
        if cfg!(windows) {
            let _ = UdpSocket::bind("127.0.0.1:0");
        }
        Ok(registry.slot::<Languages>().register(Box::new(Breakout))?)
    }
}

struct Breakout;

impl Language for Breakout {
    fn name(&self) -> &'static str {
        "Breakout"
    }

    fn file_ending(&self) -> &'static str {
        "breakout"
    }

    fn load(&self, _: &str, _: Limits, _: &mut dyn Engine) -> Result<Box<dyn Program>, Fault> {
        Ok(Box::new(Free))
    }
}

struct Free;

impl Program for Free {
    fn defines(&self, function: &str) -> bool {
        function == "run"
    }

    fn set_time_limit(&mut self, _: Duration) {}

    fn call(
        &mut self,
        function: &str,
        inputs: &[Value],
        engine: &mut dyn Engine,
    ) -> Result<Vec<Value>, Fault> {
        let [Value::Text(with)] = inputs else {
            panic!("{inputs:?}");
        };
        let done = attempt(function, with, engine);
        done.map(|text| vec![Value::Text(text)])
            .map_err(|error| Fault {
                line: None,
                problem: Problem::Failed(error.to_string()),
            })
    }
}

fn attempt(what: &str, with: &str, engine: &mut dyn Engine) -> io::Result<String> {
    match what {
        "read" => fs::File::open(with).map(|file| format!("{file:?}")),
        "list" => fs::read_dir(with).map(|files| format!("{} files", files.count())),
        "write" => fs::write(with, "mine").map(|()| String::new()),
        "delete" => fs::remove_file(with).map(|()| String::new()),
        "connect" => TcpStream::connect(with).map(|stream| format!("{stream:?}")),
        "send" => {
            let socket = UdpSocket::bind("127.0.0.1:0")?;
            socket.send_to(b"a secret", with).map(|n| n.to_string())
        }
        "listen" => TcpListener::bind(with).map(|listener| format!("{listener:?}")),
        // Any argument that the tests don't know, so that none of them runs.
        "run" => {
            let output = Command::new(with).arg("nothing-is-called-this").output()?;
            Ok(output.status.to_string())
        }
        "end" => end(with.parse().unwrap()).map(|()| String::new()),
        "environment" => {
            let names = env::vars_os().map(|(name, _)| name.to_string_lossy().into_owned());
            Ok(names.collect::<Vec<_>>().join(" "))
        }
        #[cfg(windows)]
        "clipboard" => windows::clipboard().map(|()| String::new()),
        #[cfg(windows)]
        "screen" => windows::screen(),
        "add" => Ok(String::new()),
        "double" => {
            for i in 0..with.parse().unwrap() {
                let results = engine.call("double", &[Value::Number(i.into())], &|| None);
                assert_eq!(results, Ok(vec![Value::Number(f64::from(i) * 2.0)]));
            }
            Ok(String::new())
        }
        "hoard" => {
            let mut all = Vec::new();
            loop {
                all.push(vec![1_u8; 1 << 20]);
                black_box(&all);
            }
        }
        "overflow" => Ok(overflow(1).to_string()),
        "abort" => std::process::abort(),
        "exit" => std::process::exit(0),
        "hang" => loop {
            thread::yield_now();
        },
        "take" => {
            let time = Duration::from_millis(with.parse().unwrap());
            let start = Instant::now();
            while start.elapsed() < time {
                black_box(0);
            }
            Ok(String::new())
        }
        "go on" => {
            for _ in 0..4 {
                thread::spawn(|| {
                    loop {
                        black_box(0);
                    }
                });
            }
            Ok(String::new())
        }
        "nonsense" => say(&[3, 0, 0, 0, 99, 99, 99]),
        // An answer to another question.
        "other" => say(&[1, 0, 0, 0, 0]),
        // Calls of a function, without an end.
        "flood" => loop {
            let _ = engine.call("double", &[], &|| None);
        },
        "huge" => say(&[0xff; 1 << 16]),
        _ => panic!("{what}"),
    }
}

/// Writes to the game as if it was an answer.
fn say(bytes: &[u8]) -> io::Result<String> {
    let mut out = io::stdout().lock();
    out.write_all(bytes)?;
    out.flush()?;
    Ok(String::new())
}

fn overflow(depth: u64) -> u64 {
    let here = black_box([depth; 64]);
    match black_box(true) {
        true => overflow(depth + 1) + here[3],
        false => 0,
    }
}

#[cfg(unix)]
fn end(process: u32) -> io::Result<()> {
    // SAFETY: 0 only asks whether it could.
    match unsafe { libc::kill(process as i32, 0) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

#[cfg(windows)]
fn end(process: u32) -> io::Result<()> {
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, process: u32) -> *mut ();
    }
    const TERMINATE: u32 = 1;
    // SAFETY: it only asks for the right, and nobody uses it.
    match unsafe { OpenProcess(TERMINATE, 0, process) }.is_null() {
        true => Err(io::Error::last_os_error()),
        false => Ok(()),
    }
}

/// The part of the system that draws windows is another way out. Programs with a window
/// load its libraries before anything else, and so does this one.
#[cfg(windows)]
mod windows {
    use std::{io, ptr::null_mut};

    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(window: *mut ()) -> i32;
        fn CloseClipboard() -> i32;
        fn GetDC(window: *mut ()) -> *mut ();
        fn ReleaseDC(window: *mut (), screen: *mut ()) -> i32;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn GetPixel(screen: *mut (), x: i32, y: i32) -> u32;
    }

    pub fn clipboard() -> io::Result<()> {
        // SAFETY: both only change who may use it.
        unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return Err(io::Error::last_os_error());
            }
            CloseClipboard();
        }
        Ok(())
    }

    /// The color of a point on the screen of the player.
    pub fn screen() -> io::Result<String> {
        // SAFETY: what was opened is closed again, and null only leads to an error.
        let color = unsafe {
            let screen = GetDC(null_mut());
            let color = GetPixel(screen, 50, 50);
            ReleaseDC(null_mut(), screen);
            color
        };
        match color {
            u32::MAX => Err(io::Error::other("there is no such point")),
            _ => Ok(format!("{color:x}")),
        }
    }
}
