// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lets coding agents on this computer call the commands of a program, through
//! the [Model Context Protocol](https://modelcontextprotocol.io) over HTTP.
//! `docs/agents.md` describes it for people.
//!
//! Nothing listens until the program calls [`Mcp::start`], and nothing does
//! after the [`Server`] is dropped. Commands run on the thread that calls
//! [`Server::answer_next`], one at a time, because their state belongs to it.
//! Before a command that needs a confirmation, the person gets a [`Question`].
//! Other commands go on meanwhile.
//!
//! An agent can also start a program of its own, which reads its messages with
//! [`stdio`] and passes calls on to the server with [`client`].

pub mod client;
pub mod http;
pub mod presence;
pub mod protocol;
pub mod question;
mod refusals;
pub mod stdio;

use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use commands::{Commands, Context};
use modules::{Info, Module, Provides, RegisterError, Registry};
use serde_json::Value;

use http::{Guard, Purpose, Refused, Request};
use presence::Present;
use protocol::Reply;
pub use question::Question;
use question::{Permission, Waiting};
use refusals::Refusals;

pub const MAX_CONNECTIONS: usize = 16;
/// Agents that say that they are there, besides those connections.
pub const MAX_PRESENT: usize = 16;
/// For a whole request to arrive, and for a whole answer to leave.
const TRANSFER_TIME: Duration = Duration::from_secs(10);
/// For a command, including the wait for those before it.
const ANSWER_TIME: Duration = Duration::from_secs(300);
/// For the person to answer a question. Many agents give up after a minute.
const QUESTION_TIME: Duration = Duration::from_secs(50);
/// Before the next question, if the last one was not allowed, so that an agent
/// can't get a yes by asking again and again.
const PAUSE: Duration = Duration::from_secs(5);

/// Puts [`Mcp`] in the registry, for a program to start.
pub struct McpModule;

impl Module for McpModule {
    fn info(&self) -> Info {
        Info {
            name: "mcp",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Only("agents")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.provide(Mcp)
    }
}

pub struct Mcp;

impl Mcp {
    /// Starts a session with a new secret. `instructions` tell a model how to
    /// use the commands of this program.
    pub fn start(&self, instructions: String) -> io::Result<Server> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let address = listener.local_addr()?;
        let mut secret = [0; 32];
        getrandom::fill(&mut secret)?;
        let secret: String = secret.iter().map(|byte| format!("{byte:02x}")).collect();
        let guard = Guard::new(address, &secret);
        let refusals = Arc::new(Refusals::default());
        let present = Present::default();
        let (sender, jobs) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let door = Arc::new(Door {
            guard,
            jobs: sender,
            refusals: refusals.clone(),
            present: present.clone(),
        });
        let stopped = stop.clone();
        let thread = thread::Builder::new()
            .name("mcp".into())
            .spawn(move || listen(&listener, &door, &stopped))?;
        tracing::info!("coding agents can connect");
        Ok(Server {
            address,
            secret,
            instructions,
            jobs,
            refusals,
            present,
            waiting: None,
            question_time: QUESTION_TIME,
            quiet_until: None,
            stop,
            thread: Some(thread),
        })
    }
}

/// A session. Dropping it turns the connection off.
pub struct Server {
    address: SocketAddr,
    secret: String,
    instructions: String,
    jobs: Receiver<Job>,
    refusals: Arc<Refusals>,
    present: Present,
    /// For the answer of the person, and which call that is.
    waiting: Option<(Waiting, Job, Value)>,
    question_time: Duration,
    /// No question comes before this.
    quiet_until: Option<Instant>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// A command panicked. The agent has its answer, but what the command worked on
/// may be half changed.
#[derive(Debug)]
pub struct Crashed;

/// What all connections share.
struct Door {
    guard: Guard,
    jobs: Sender<Job>,
    refusals: Arc<Refusals>,
    present: Present,
}

struct Job {
    request: Request,
    /// Where the agent waits.
    stream: Arc<TcpStream>,
    /// Nobody waits for the answer after this.
    until: Instant,
    answer: Sender<Reply>,
    /// Why it needs a confirmation, as the person was told.
    reason: Option<String>,
}

impl Server {
    /// Where agents connect.
    pub fn url(&self) -> String {
        format!("http://{}/mcp", self.address)
    }

    /// For the person to give to the agent. It must not get into a log.
    pub fn secret(&self) -> &str {
        &self.secret
    }

    /// The agents that are there. It can be read from any thread.
    pub fn present(&self) -> Present {
        self.present.clone()
    }

    /// Waits up to a second for a request, and answers it unless its agent has
    /// gone. After a crash, make new commands and a new context for the next one.
    ///
    /// `ask` gets a question for the person, one at a time. It must show it without
    /// waiting for the answer, or drop it if there is nobody to ask.
    pub fn answer_next(
        &mut self,
        commands: &Commands,
        context: &mut Context,
        ask: &mut dyn FnMut(Question),
    ) -> Result<(), Crashed> {
        self.refusals.log(Instant::now());
        if let Some((job, permission)) = self.end_question() {
            return self.run(job, permission, commands, context, ask);
        }
        let wait = Duration::from_millis(if self.waiting.is_some() { 50 } else { 1000 });
        let job = match self.jobs.recv_timeout(wait) {
            Ok(job) => job,
            Err(RecvTimeoutError::Timeout) => return Ok(()),
            // The thread that listens is gone.
            Err(RecvTimeoutError::Disconnected) => {
                thread::sleep(wait);
                return Ok(());
            }
        };
        self.run(job, Permission::Unasked, commands, context, ask)
    }

    /// The call that the person was asked about, once that is over.
    fn end_question(&mut self) -> Option<(Job, Permission)> {
        let (waiting, job, _) = self.waiting.as_ref()?;
        if is_gone(&job.stream) {
            waiting.cancel();
        }
        let permission = waiting.end()?;
        tracing::info!(?permission, "the question of an agent is over");
        if !matches!(permission, Permission::Allowed | Permission::Nobody) {
            self.quiet_until = Some(Instant::now() + PAUSE);
        }
        let (_, job, _) = self.waiting.take()?;
        Some((job, permission))
    }

    fn run(
        &mut self,
        mut job: Job,
        permission: Permission,
        commands: &Commands,
        context: &mut Context,
        ask: &mut dyn FnMut(Question),
    ) -> Result<(), Crashed> {
        let now = Instant::now();
        if now >= job.until || is_gone(&job.stream) {
            return Ok(());
        }
        let mut answer = |permission| {
            let instructions = &self.instructions;
            protocol::answer(&job.request, permission, instructions, commands, context)
        };
        let is_allowed = permission == Permission::Allowed;
        let mut reply = answer(match is_allowed {
            // Whatever ran since the question may have changed what the person agreed to.
            true => Permission::Unasked,
            false => permission,
        });
        if is_allowed && matches!(&reply.wanted, Some(wanted) if wanted.reason == job.reason) {
            reply = answer(Permission::Allowed);
        }
        if let Some(wanted) = reply.wanted.take() {
            if self.waiting.is_some() {
                reply = answer(Permission::Busy);
            } else if self.quiet_until.is_some_and(|until| now < until) {
                reply = answer(Permission::TooSoon);
            } else {
                tracing::info!(command = wanted.command, "an agent asks for permission");
                let id = wanted.id.clone();
                job.reason = wanted.reason.clone();
                let until = job.until.min(now + self.question_time);
                let (question, waiting) = wanted.ask(until);
                self.waiting = Some((waiting, job, id));
                ask(question);
                return Ok(());
            }
        }
        if let (Some(id), Some((waiting, _, asked))) = (&reply.cancelled, &self.waiting)
            && id == asked
        {
            waiting.cancel();
        }
        let crashed = reply.crashed;
        let _ = job.answer.send(reply);
        match crashed {
            true => Err(Crashed),
            false => Ok(()),
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        // Wakes the thread up.
        let woken = TcpStream::connect(self.address).is_ok();
        if let Some(thread) = self.thread.take().filter(|_| woken) {
            let _ = thread.join();
        }
        self.present.end();
        self.refusals.log_all();
        tracing::info!("coding agents can no longer connect");
    }
}

/// Whether the agent has closed the connection. One that only says that it sends
/// nothing more looks the same; agents don't do that.
fn is_gone(stream: &TcpStream) -> bool {
    // The thread of the connection only waits for the answer meanwhile.
    let peeked = stream
        .set_nonblocking(true)
        .and_then(|()| stream.peek(&mut [0]));
    let usable = stream.set_nonblocking(false).is_ok();
    match peeked {
        Ok(count) => count == 0 || !usable,
        Err(error) => error.kind() != ErrorKind::WouldBlock || !usable,
    }
}

fn listen(listener: &TcpListener, door: &Arc<Door>, stop: &AtomicBool) {
    // Every connection holds a copy.
    let open = Arc::new(());
    for stream in listener.incoming() {
        if stop.load(Relaxed) {
            return;
        }
        let Ok(mut stream) = stream else {
            // Such as too many open files, which would repeat at once.
            thread::sleep(Duration::from_millis(100));
            continue;
        };
        if Arc::strong_count(&open) > MAX_CONNECTIONS {
            let reply = door.refuse(503, "too many connections at once");
            // So short that it can't block.
            let _ = http::write(&mut stream, reply.status, &reply.body);
            continue;
        }
        let (door, open) = (door.clone(), open.clone());
        let _ = thread::Builder::new()
            .name("mcp connection".into())
            .spawn(move || {
                // The agent may be gone, and there is nobody else to tell.
                let _ = door.handle(&Arc::new(stream), open);
            });
    }
}

impl Door {
    /// `open` counts the connection until it is dropped.
    fn handle(&self, stream: &Arc<TcpStream>, open: Arc<()>) -> io::Result<()> {
        let within = |time| Timed {
            stream,
            until: Instant::now() + time,
        };
        let reply = match http::read(within(TRANSFER_TIME), &self.guard) {
            Ok((Purpose::Message, request)) => self.run(request, stream.clone()),
            Ok((Purpose::Presence, request)) => {
                match self.present.enter(&request.body, stream.clone()) {
                    Ok(_here) => {
                        drop(open);
                        http::write(&mut within(TRANSFER_TIME), 200, "{}")?;
                        stream.set_read_timeout(None)?;
                        // Nothing more comes, so this waits until either side is gone.
                        return (&**stream).read_exact(&mut [0]);
                    }
                    Err(Refused { status, why }) => self.refuse(status, why),
                }
            }
            Err(Refused { status, why }) => self.refuse(status, why),
        };
        http::write(&mut within(TRANSFER_TIME), reply.status, &reply.body)?;
        // Closing at once would discard an answer to a request that was only half read.
        stream.shutdown(Shutdown::Write)?;
        io::copy(&mut within(Duration::from_secs(1)), &mut io::sink())?;
        Ok(())
    }

    /// Leaves the request to the thread that owns the commands.
    fn run(&self, request: Request, stream: Arc<TcpStream>) -> Reply {
        let (answer, answered) = channel();
        let job = Job {
            request,
            stream,
            until: Instant::now() + ANSWER_TIME,
            answer,
            reason: None,
        };
        if self.jobs.send(job).is_err() {
            return refusal(503, "the connection was turned off");
        }
        match answered.recv_timeout(ANSWER_TIME) {
            Ok(reply) => reply,
            Err(RecvTimeoutError::Timeout) => {
                refusal(504, "the command takes too long, and may still finish")
            }
            Err(RecvTimeoutError::Disconnected) => refusal(
                503,
                "the command did not run, because the connection was turned off",
            ),
        }
    }

    fn refuse(&self, status: u16, why: &'static str) -> Reply {
        self.refusals.add(status, why);
        refusal(status, why)
    }
}

fn refusal(status: u16, why: &str) -> Reply {
    Reply {
        status,
        body: protocol::error(None, protocol::INVALID_REQUEST, why, None),
        crashed: false,
        wanted: None,
        cancelled: None,
    }
}

/// Limits the time for everything together. The limit of a socket itself starts
/// again with every byte.
struct Timed<'a> {
    stream: &'a TcpStream,
    until: Instant,
}

impl Timed<'_> {
    fn left(&self) -> io::Result<Option<Duration>> {
        let left = self.until.saturating_duration_since(Instant::now());
        match left.is_zero() {
            true => Err(io::ErrorKind::TimedOut.into()),
            false => Ok(Some(left)),
        }
    }
}

impl Read for Timed<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.stream.set_read_timeout(self.left()?)?;
        self.stream.read(buffer)
    }
}

impl Write for Timed<'_> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.stream.set_write_timeout(self.left()?)?;
        self.stream.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize, schemars::JsonSchema)]
    struct Nothing {}

    #[test]
    fn a_slow_sender_runs_out_of_time() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let sender = thread::spawn(move || {
            let mut stream = TcpStream::connect(address).unwrap();
            // Each byte comes long before the time is up.
            while stream.write_all(b"a").is_ok() {
                thread::sleep(Duration::from_millis(20));
            }
        });
        let (stream, _) = listener.accept().unwrap();
        let start = Instant::now();
        let timed = Timed {
            stream: &stream,
            until: start + Duration::from_millis(300),
        };
        let refused = http::read(timed, &Guard::new(address, "secret"));
        assert_eq!(refused.err().unwrap().status, 408);
        assert!(start.elapsed() < Duration::from_secs(5));
        drop(stream);
        sender.join().unwrap();
    }

    #[test]
    fn no_answer_means_no() {
        let mut commands = Commands::default();
        let delete = |_: &mut Context, _: Nothing| -> Result<(), _> {
            panic!("nobody allowed it");
        };
        let delete = commands::Command::needs_confirmation("delete", "Deletes.", delete);
        commands.register(delete).unwrap();
        let mut server = Mcp.start(String::new()).unwrap();
        server.question_time = Duration::from_millis(300);
        let (address, secret) = (server.address, server.secret.clone());
        let agent = thread::spawn(move || {
            let body =
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"delete"}}"#;
            let mut stream = TcpStream::connect(address).unwrap();
            let request = format!(
                "POST /mcp HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {secret}\r\n\
                 MCP-Protocol-Version: 2025-11-25\r\nContent-Type: application/json\r\n\
                 Content-Length: {}\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(request.as_bytes()).unwrap();
            let mut answer = String::new();
            stream.read_to_string(&mut answer).unwrap();
            answer
        });
        let mut asked = Vec::new();
        while !agent.is_finished() {
            let context = &mut Context::default();
            let mut ask = |question| asked.push(question);
            server.answer_next(&commands, context, &mut ask).unwrap();
        }
        let answer = agent.join().unwrap();
        assert!(answer.contains("nobody answered in time"), "{answer}");
        assert_eq!(asked.len(), 1);
        assert!(!asked[0].answer(true));
    }
}
