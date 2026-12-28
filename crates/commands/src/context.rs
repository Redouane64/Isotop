// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::any::{Any, TypeId, type_name};
use std::collections::HashMap;

use crate::Error;

/// The state commands work on. The program owns it and passes it to each run,
/// so there is no global. It holds one value of each type: a module's commands
/// ask for the types they know and need not know the program.
#[derive(Default)]
pub struct Context(HashMap<TypeId, Box<dyn Any>>);

impl Context {
    /// Returns the value of this type that it replaces, if any.
    pub fn insert<T: Any>(&mut self, value: T) -> Option<T> {
        let old = self.0.insert(TypeId::of::<T>(), Box::new(value))?;
        old.downcast().ok().map(|old| *old)
    }

    /// Fails when the program has no such state, for example no open map.
    pub fn get<T: Any>(&self) -> Result<&T, Error> {
        let value = self.0.get(&TypeId::of::<T>());
        value
            .and_then(|v| v.downcast_ref())
            .ok_or_else(missing::<T>)
    }

    pub fn get_mut<T: Any>(&mut self) -> Result<&mut T, Error> {
        let value = self.0.get_mut(&TypeId::of::<T>());
        value
            .and_then(|v| v.downcast_mut())
            .ok_or_else(missing::<T>)
    }
}

fn missing<T>() -> Error {
    Error::failed(format!(
        "this program has no {} to work on",
        type_name::<T>()
    ))
}
