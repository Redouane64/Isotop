// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which agents are there, for the person to see. The helper of an agent holds a
//! connection open for as long as the agent runs, so the system says when it is gone.

use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub struct Present(Arc<Mutex<Vec<String>>>);

impl Present {
    /// As the agents call themselves, short and without characters that can't be seen. Each
    /// name is there once for each agent.
    pub fn names(&self) -> Vec<String> {
        todo!("#288")
    }
}
