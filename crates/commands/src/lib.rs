// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Every action in the engine is a named command, so buttons, the command line,
//! the in-game console and coding agents all do the same things the same way.
//!
//! A command is a function from one Rust type to another. The input type
//! describes itself through `Deserialize` and `JsonSchema`: doc comments become
//! descriptions, `#[serde(default)]` gives defaults (shown to callers if the
//! field's type is `Serialize`) and `#[schemars(range(..))]` gives limits. Input
//! is checked against that description before the function runs.
//!
//! ```
//! use commands::{Call, Command, Commands, Context, Error};
//! use schemars::JsonSchema;
//! use serde::{Deserialize, Serialize};
//!
//! struct Map { rooms: Vec<String> }
//!
//! #[derive(Deserialize, JsonSchema)]
//! struct AddRoom {
//!     /// Name of the new room.
//!     name: String,
//! }
//!
//! #[derive(Serialize, JsonSchema)]
//! struct RoomAdded {
//!     /// Rooms now in the map.
//!     rooms: usize,
//! }
//!
//! fn add_room(context: &mut Context, input: AddRoom) -> Result<RoomAdded, Error> {
//!     let map = context.get_mut::<Map>()?;
//!     map.rooms.push(input.name);
//!     Ok(RoomAdded { rooms: map.rooms.len() })
//! }
//!
//! let mut commands = Commands::default();
//! commands.register(Command::changes_project("add-room", "Adds a room to the map.", add_room))?;
//!
//! let mut context = Context::default();
//! context.insert(Map { rooms: vec![] });
//! let input = serde_json::json!({ "name": "hall" });
//! let result = commands.run(&mut context, Call { command: "add-room", input, confirmed: false })?;
//! assert_eq!(result, serde_json::json!({ "rooms": 1 }));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod context;
mod error;
pub mod line;
mod markdown;
mod schema;
mod text;

use std::cell::RefCell;
use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

pub use context::Context;
pub use error::{Error, Problem, RegisterError, shorten};
pub use schema::{MAX_BYTES, parse};
pub use text::{read_value, takes, to_text};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// Changes nothing in the project.
    ReadOnly,
    /// Changes the project in a way that can be undone.
    ChangesProject,
    /// Runs only when the caller says that the user confirmed it.
    NeedsConfirmation,
}

/// What a caller needs to know to use a command.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct CommandInfo {
    /// Name to call the command by.
    pub name: String,
    /// What the command does.
    pub description: String,
    /// Whether the command only reads, changes the project, or needs confirmation.
    pub effect: Effect,
    /// JSON Schema of the input, which is always an object.
    pub input_schema: Value,
    /// JSON Schema of the result.
    pub result_schema: Value,
}

/// The last input says whether the user confirmed the call.
type Handler = dyn Fn(&Commands, &mut Context, Value, bool) -> Result<Value, Error> + Send + Sync;

pub struct Command {
    info: CommandInfo,
    handler: Box<Handler>,
}

impl CommandInfo {
    /// Documentation of this command.
    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        markdown::render(self, &mut out);
        out
    }
}

impl Command {
    /// The function gets the state by shared reference, so it can't change it.
    pub fn read_only<I, O>(
        name: &str,
        description: &str,
        run: impl Fn(&Context, I) -> Result<O, Error> + Send + Sync + 'static,
    ) -> Self
    where
        I: DeserializeOwned + JsonSchema,
        O: Serialize + JsonSchema,
    {
        Self::new(
            name,
            description,
            Effect::ReadOnly,
            move |_, context, input, _| run(context, input),
        )
    }

    pub fn changes_project<I, O>(
        name: &str,
        description: &str,
        run: impl Fn(&mut Context, I) -> Result<O, Error> + Send + Sync + 'static,
    ) -> Self
    where
        I: DeserializeOwned + JsonSchema,
        O: Serialize + JsonSchema,
    {
        Self::new(
            name,
            description,
            Effect::ChangesProject,
            move |_, context, input, _| run(context, input),
        )
    }

    /// For what can't be undone, such as deleting files.
    pub fn needs_confirmation<I, O>(
        name: &str,
        description: &str,
        run: impl Fn(&mut Context, I) -> Result<O, Error> + Send + Sync + 'static,
    ) -> Self
    where
        I: DeserializeOwned + JsonSchema,
        O: Serialize + JsonSchema,
    {
        Self::new(
            name,
            description,
            Effect::NeedsConfirmation,
            move |_, context, input, _| run(context, input),
        )
    }

    /// For what only sometimes needs a confirmation. The function finds that out, and
    /// returns [`Error::NeedsConfirmation`] with the reason unless its last input
    /// says that the user confirmed this very call.
    pub fn may_need_confirmation<I, O>(
        name: &str,
        description: &str,
        run: impl Fn(&mut Context, I, bool) -> Result<O, Error> + Send + Sync + 'static,
    ) -> Self
    where
        I: DeserializeOwned + JsonSchema,
        O: Serialize + JsonSchema,
    {
        Self::new(
            name,
            description,
            Effect::ChangesProject,
            move |_, context, input, confirmed| run(context, input, confirmed),
        )
    }

    fn new<I, O>(
        name: &str,
        description: &str,
        effect: Effect,
        run: impl Fn(&Commands, &mut Context, I, bool) -> Result<O, Error> + Send + Sync + 'static,
    ) -> Self
    where
        I: DeserializeOwned + JsonSchema,
        O: Serialize + JsonSchema,
    {
        Self {
            info: CommandInfo {
                name: name.into(),
                description: description.into(),
                effect,
                input_schema: schema::of_input::<I>(),
                result_schema: schema::of_result::<O>(),
            },
            handler: Box::new(move |commands, context, input, confirmed| {
                let result = run(commands, context, schema::read(input)?, confirmed)?;
                serde_json::to_value(result).map_err(Error::failed)
            }),
        }
    }
}

/// One request to run a command.
pub struct Call<'a> {
    pub command: &'a str,
    pub input: Value,
    /// The user agreed to this very call. Only commands that need a confirmation look at it.
    pub confirmed: bool,
}

/// For the caller to look at. A caller that can show them puts an empty list in
/// the [`Context`], and a command that makes pictures adds them there, in the
/// order of its result. Commands that change nothing can do that too.
#[derive(Default)]
pub struct Pictures(RefCell<Vec<Picture>>);

impl Pictures {
    pub fn add(&self, name: String, png: Vec<u8>) {
        self.0.borrow_mut().push(Picture { name, png });
    }

    pub fn into_vec(self) -> Vec<Picture> {
        self.0.into_inner()
    }
}

pub struct Picture {
    /// The file, as the result names it.
    pub name: String,
    pub png: Vec<u8>,
}

#[derive(Deserialize, JsonSchema)]
struct NoInput {}

#[derive(Serialize, JsonSchema)]
struct CommandList {
    /// Every command, sorted by name.
    commands: Vec<CommandInfo>,
}

/// All commands of a program. The default holds only `list-commands`, and
/// [`empty`](Self::empty) none; modules add the rest.
pub struct Commands(BTreeMap<String, Command>);

impl Default for Commands {
    fn default() -> Self {
        let mut commands = Self(BTreeMap::new());
        commands
            .register(Command::new(
                "list-commands",
                "Lists every command with its description, input and result.",
                Effect::ReadOnly,
                |commands, _, NoInput {}, _| {
                    let commands = commands.list().cloned().collect();
                    Ok(CommandList { commands })
                },
            ))
            .expect("the built-in command is valid");
        commands
    }
}

impl Commands {
    /// For callers that show what there is in their own way.
    pub fn empty() -> Self {
        Self(BTreeMap::new())
    }

    /// Adds all of the others.
    pub fn append(&mut self, others: Self) -> Result<(), RegisterError> {
        for command in others.0.into_values() {
            self.register(command)?;
        }
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&CommandInfo> {
        self.0.get(name).map(|command| &command.info)
    }

    /// Keeps only those for which this is true.
    pub fn retain(&mut self, mut keeps: impl FnMut(&str) -> bool) {
        self.0.retain(|name, _| keeps(name));
    }

    /// Refuses commands that callers could not discover or call reliably.
    pub fn register(&mut self, mut command: Command) -> Result<(), RegisterError> {
        let info = &mut command.info;
        let name = info.name.clone();
        // Accepted unchanged as a word on a command line and as an MCP tool name.
        let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if !(1..=64).contains(&name.len()) || name.starts_with('-') || !name.chars().all(allowed) {
            return Err(RegisterError::InvalidName(name));
        }
        if self.0.contains_key(&name) {
            return Err(RegisterError::Duplicate(name));
        }
        let refuse = |why| RegisterError::InvalidDescription {
            command: name.clone(),
            why,
        };
        if info.description.trim().is_empty() {
            return Err(refuse("the command has no description".into()));
        }
        schema::prepare_input(&mut info.input_schema).map_err(refuse)?;
        schema::prepare_result(&mut info.result_schema).map_err(refuse)?;
        self.0.insert(name, command);
        Ok(())
    }

    /// Sorted by name.
    pub fn list(&self) -> impl Iterator<Item = &CommandInfo> {
        self.0.values().map(|command| &command.info)
    }

    /// Documentation of every command.
    pub fn to_markdown(&self) -> String {
        let mut out = String::from("# Commands\n");
        for command in self.list() {
            out.push('\n');
            markdown::render(command, &mut out);
        }
        out
    }

    /// Whether the command could run with this input, without running it.
    pub fn check(&self, command: &str, input: &Value) -> Result<(), Error> {
        let info = self.get(command).ok_or_else(|| unknown(command))?;
        schema::check(&info.input_schema, input)
    }

    /// Checks the call, then runs the command. Input is limited to
    /// [`MAX_BYTES`] and 32 levels. Use [`parse`] if it arrives as text.
    pub fn run(&self, context: &mut Context, call: Call) -> Result<Value, Error> {
        self.check(call.command, &call.input)?;
        let command = self.0.get(call.command);
        let command = command.ok_or_else(|| unknown(call.command))?;
        let info = &command.info;
        if info.effect == Effect::NeedsConfirmation && !call.confirmed {
            return Err(Error::NeedsConfirmation {
                command: info.name.clone(),
                reason: None,
            });
        }
        let result = (command.handler)(self, context, call.input, call.confirmed);
        // Error texts can hold paths or names, so they stay out of the log.
        tracing::debug!(command = info.name, ok = result.is_ok(), "command ran");
        result
    }
}

fn unknown(command: &str) -> Error {
    Error::UnknownCommand {
        command: error::shorten(command),
    }
}
