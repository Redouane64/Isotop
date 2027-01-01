// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The program that an agent starts, and talks to over standard input and output.

use crate::serve::Assemble;
use commands::Error;
use std::io::{BufRead, Write};
use std::path::PathBuf;

pub struct Options {
    /// From [`super::folder`].
    pub folder: PathBuf,
    /// Where the agent runs.
    pub started_in: PathBuf,
    pub assemble: Assemble,
}

/// Returns once the input ends.
pub fn run(
    _options: Options,
    _input: impl BufRead,
    _output: impl Write + Send + 'static,
) -> Result<(), Error> {
    todo!("#288")
}
