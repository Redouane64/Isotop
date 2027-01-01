// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The console of a running game: the messages of the log, and commands that people type.
//! `docs/console.md` describes it.
//!
//! Only the keyboard of the person in front of it runs a command: a line that came with
//! Enter from [`Console::draw`]. Messages, answers and pasted text are never read as
//! commands, whoever wrote them.
//!
//! [`ConsoleModule`] brings the console with the engine's commands. A module adds others to
//! [`GameCommands`]:
//!
//! ```
//! use commands::{Command, Context, Error};
//! use console::{Done, Game, GameCommands};
//! use requests::Request;
//! use schemars::JsonSchema;
//! use serde::Deserialize;
//!
//! #[derive(Deserialize, JsonSchema)]
//! struct Again {}
//!
//! fn again(context: &mut Context, _: Again) -> Result<Done, Error> {
//!     context.get_mut::<Game>()?.ask(Request::Play(None));
//!     Ok(Done {})
//! }
//!
//! let mut commands = GameCommands::default();
//! commands.add(Command::changes_project("again", "Starts the first map.", again))?;
//! # Ok::<(), commands::RegisterError>(())
//! ```

mod engine;
mod game;
mod line;
mod view;

use std::collections::{BTreeMap, VecDeque};

use commands::{Call, Command, Commands, Context, RegisterError};
use diagnostics::{Message, Messages};
use modules::{Info, Module, Registry};
use platform_api::{Event, Key};
use tracing::Level;
use ui::{Rect, Ui, untrusted};

pub use game::{Ask, Done, Game, Known};

use game::Own;

/// Characters of a line that someone types.
pub const MAX_LINE: usize = 400;
/// Lines that stay, of messages and answers.
const MAX_ENTRIES: usize = 2000;
/// Characters of each.
const MAX_SHOWN: usize = 600;
/// Of the person, in one frame.
const MAX_EVENTS: usize = 10_000;
const MAX_HISTORY: usize = 100;
/// Lines of one answer.
const MAX_ANSWER: usize = 200;
/// Entries for one press of a key that scrolls, or one step of the wheel.
const PAGE: usize = 10;
const STEP: usize = 3;

/// The values that an input can have now. Gets the name of the input, and what was typed
/// for those before it.
pub type Choices = fn(&Game, &str, &[&str]) -> Vec<String>;

/// Commands for the console. They work on the [`Game`] in their context.
pub struct GameCommands {
    commands: Commands,
    choices: BTreeMap<String, Choices>,
}

impl Default for GameCommands {
    fn default() -> Self {
        Self {
            commands: Commands::empty(),
            choices: BTreeMap::new(),
        }
    }
}

impl GameCommands {
    pub fn add(&mut self, command: Command) -> Result<(), RegisterError> {
        self.commands.register(command)
    }

    /// Completes the inputs of the command with this name.
    pub fn complete(&mut self, name: &str, choices: Choices) {
        self.choices.insert(name.into(), choices);
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.commands.list().map(|info| &*info.name)
    }

    fn choices(&self, game: &Game, command: &str, input: &str, given: &[&str]) -> Vec<String> {
        let choices = self.choices.get(command);
        choices.map_or_else(Vec::new, |choices| choices(game, input, given))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Typed,
    Answer,
    Problem,
    Message(Level),
}

struct Entry {
    kind: Kind,
    /// Safe to draw.
    text: String,
}

pub struct Console {
    commands: GameCommands,
    messages: Option<Messages>,
    is_open: bool,
    line: String,
    /// What was typed, the oldest first.
    history: Vec<String>,
    /// The place in the history that `line` shows. Its length stands for a new line.
    at: usize,
    /// The new line, while an older one shows.
    draft: String,
    /// A key that does something with the whole line in this frame.
    special: Option<Key>,
    /// What came after it. It waits for the next frame, so that all happens in its order.
    events: VecDeque<Event>,
    /// Something was typed that isn't in the line yet.
    is_behind: bool,
    entries: VecDeque<Entry>,
    /// The least important messages to show. `None` shows none.
    level: Option<Level>,
    /// Only messages with this in them.
    search: String,
    /// How many of the newest entries are out of sight below.
    below: usize,
}

impl Console {
    /// With the engine's commands.
    pub fn new() -> Result<Self, RegisterError> {
        let mut commands = GameCommands::default();
        engine::add(&mut commands)?;
        Ok(Self {
            commands,
            messages: None,
            is_open: false,
            line: String::new(),
            history: Vec::new(),
            at: 0,
            draft: String::new(),
            special: None,
            events: VecDeque::new(),
            is_behind: false,
            entries: VecDeque::new(),
            level: Some(Level::INFO),
            search: String::new(),
            below: 0,
        })
    }

    /// Adds the commands of other modules.
    pub fn add(&mut self, other: GameCommands) -> Result<(), RegisterError> {
        self.commands.commands.append(other.commands)?;
        self.commands.choices.extend(other.choices);
        Ok(())
    }

    /// Shows the log.
    pub fn show_messages(&mut self, messages: Messages) {
        self.messages = Some(messages);
    }

    pub fn has_messages(&self) -> bool {
        self.messages.is_some()
    }

    /// Leaves only these commands, besides those about the console itself. Returns the
    /// names that no command has.
    pub fn limit<'a>(&mut self, names: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
        let names: Vec<&str> = names.into_iter().collect();
        let commands = &mut self.commands.commands;
        let unknown = names.iter().filter(|name| commands.get(name).is_none());
        let unknown = unknown.copied().collect();
        commands.retain(|name| names.contains(&name) || engine::OWN.contains(&name));
        unknown
    }

    pub fn commands(&self) -> &GameCommands {
        &self.commands
    }

    /// All that it shows now, the oldest first, also what is out of sight.
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        let shown = self.entries.iter().filter(|entry| self.shows(entry));
        shown.map(|entry| &*entry.text)
    }

    /// What is typed and not run yet.
    pub fn line(&self) -> &str {
        &self.line
    }

    /// Whether anything is typed, also since the last frame.
    pub fn has_line(&self) -> bool {
        self.is_behind || !self.line.is_empty()
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    /// Takes the keyboard and the mouse wheel from now on.
    pub fn open(&mut self, ui: &mut Ui) {
        self.is_open = true;
        self.forget_events();
        // What is held now belongs to the game.
        ui.event(&Event::FocusLost);
    }

    pub fn close(&mut self, ui: &mut Ui) {
        self.is_open = false;
        self.forget_events();
        ui.event(&Event::FocusLost);
    }

    /// Takes an event while it is open.
    pub fn event(&mut self, ui: &mut Ui, event: &Event) {
        self.is_behind |= matches!(event, Event::Typed(_));
        match *event {
            Event::Scrolled { dy, .. } if dy > 0.0 => self.below += STEP,
            Event::Scrolled { dy, .. } if dy < 0.0 => {
                self.below = self.below.saturating_sub(STEP);
            }
            _ if self.events.len() >= MAX_EVENTS => {}
            _ => {
                self.events.push_back(*event);
                self.pass_events(ui);
            }
        }
    }

    /// Gives the text field what was typed, up to a key for the whole line.
    fn pass_events(&mut self, ui: &mut Ui) {
        const SPECIAL: [Key; 6] = [
            Key::Up,
            Key::Down,
            Key::Tab,
            Key::PageUp,
            Key::PageDown,
            Key::Enter,
        ];
        // In the first frame, the field isn't there yet.
        while self.special.is_none()
            && ui.is_typing()
            && let Some(event) = self.events.pop_front()
        {
            if let Event::Key { key, pressed: true } = event
                && SPECIAL.contains(&key)
            {
                self.special = Some(key);
                if key != Key::Enter {
                    continue;
                }
            }
            ui.event(&event);
        }
    }

    fn forget_events(&mut self) {
        (self.special, self.is_behind) = (None, false);
        self.events.clear();
    }

    /// Draws it, and returns the line that the person wants to run, for [`run`](Self::run).
    pub fn draw(&mut self, ui: &mut Ui, screen: Rect, game: &Game) -> Option<String> {
        let waiting = self.messages.as_ref().map(Messages::take);
        for message in waiting.unwrap_or_default() {
            self.add_message(message);
        }
        view::draw(self, ui, screen, game)
    }

    /// Runs a line that the person typed. Returns what the client has to do.
    pub fn run(&mut self, game: Game, line: &str) -> Vec<Ask> {
        let line = line.trim();
        if line.is_empty() {
            return Vec::new();
        }
        self.push(Kind::Typed, &format!("> {line}"));
        if self.history.last().is_none_or(|last| last != line) {
            self.history.push(line.into());
            let extra = self.history.len().saturating_sub(MAX_HISTORY);
            self.history.drain(..extra);
        }
        self.at = self.history.len();
        self.below = 0;
        let (info, input) = match line::parse(&self.commands.commands, line) {
            Ok(call) => call,
            Err(why) => {
                self.fail(&why);
                return Vec::new();
            }
        };
        let command = info.name.clone();
        let mut context = Context::default();
        context.insert(game);
        context.insert(Vec::<Own>::new());
        let call = Call {
            command: &command,
            input,
            // Typing it is what the person wants.
            confirmed: true,
        };
        match self.commands.commands.run(&mut context, call) {
            Ok(result) => self.say(&commands::to_text(&result)),
            Err(error) => {
                self.fail(&error.to_string());
                return Vec::new();
            }
        }
        for own in context.insert(Vec::<Own>::new()).unwrap_or_default() {
            self.carry_out(own);
        }
        let game = context.insert(Game::default()).unwrap_or_default();
        game.asks
    }

    fn carry_out(&mut self, own: Own) {
        match own {
            Own::Clear => self.entries.clear(),
            Own::Log { level, search } => (self.level, self.search) = (level, search),
            Own::Help(Some(name)) => match self.commands.commands.get(&name) {
                Some(info) => self.say(&line::help(info)),
                None => self.fail(&line::unknown(&name)),
            },
            Own::Help(None) => {
                let commands = self.commands.commands.list();
                let lines: Vec<_> = commands
                    .map(|info| format!("{}: {}", line::usage(info), info.description))
                    .collect();
                self.say(&lines.join("\n"));
            }
        }
    }

    /// Shows an answer, in several lines if it has them.
    pub fn say(&mut self, text: &str) {
        self.push(Kind::Answer, text);
    }

    /// Shows a text that may have parts from a stranger, so it stays one entry.
    pub fn tell(&mut self, text: &str) {
        self.add_entry(Kind::Problem, text);
    }

    /// Shows what went wrong.
    pub fn fail(&mut self, text: &str) {
        self.push(Kind::Problem, text);
    }

    fn add_message(&mut self, message: Message) {
        let Message {
            level,
            source,
            text,
        } = message;
        // The crate says enough, and more would push the text out of sight.
        let source = source.split("::").next().unwrap_or_default();
        let text = format!("{level} {source}: {text}");
        self.add_entry(Kind::Message(level), &text);
    }

    fn push(&mut self, kind: Kind, text: &str) {
        for line in text.lines().take(MAX_ANSWER) {
            self.add_entry(kind, line);
        }
    }

    fn add_entry(&mut self, kind: Kind, text: &str) {
        if self.entries.len() == MAX_ENTRIES {
            // Details can come many times a second.
            let is_detail =
                |entry: &Entry| matches!(entry.kind, Kind::Message(level) if level > Level::INFO);
            let detail = self.entries.iter().position(is_detail);
            self.entries.remove(detail.unwrap_or(0));
        }
        let text = untrusted(text, MAX_SHOWN);
        let entry = Entry { kind, text };
        // What someone reads further up stays where it is.
        if self.below > 0 && self.shows(&entry) {
            self.below += 1;
        }
        self.entries.push_back(entry);
    }

    fn shows(&self, entry: &Entry) -> bool {
        match entry.kind {
            // More important levels are lower.
            Kind::Message(level) => {
                self.level.is_some_and(|least| level <= least)
                    && line::contains(&entry.text, &self.search)
            }
            _ => true,
        }
    }

    /// Shows an older or newer line of the history in place of the one being typed.
    fn step_back(&mut self, by: isize) {
        let at = self.at.saturating_add_signed(by).min(self.history.len());
        if at == self.at {
            return;
        }
        if self.at == self.history.len() {
            self.draft = std::mem::take(&mut self.line);
        }
        self.at = at;
        self.line = match self.history.get(at) {
            Some(line) => line.clone(),
            None => std::mem::take(&mut self.draft),
        };
    }
}

pub struct ConsoleModule;

impl Module for ConsoleModule {
    fn info(&self) -> Info {
        Info {
            name: "console",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), modules::RegisterError> {
        registry.provide(Console::new()?)
    }
}
