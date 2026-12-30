// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use glam::Vec3;
use mlua::{LightUserData, Lua, Vector};
use script_api::Value;
use std::ffi::c_void;
use world::EntityId;

// An entity id is kept inside a pointer that nothing follows. Scripts can compare
// those and use them as keys, but have no way to make one.
const _: () = assert!(size_of::<usize>() == size_of::<u64>());

/// Why a value can't go to the engine.
#[derive(Debug)]
pub enum Refused {
    TooMuch,
    Mistake(String),
}

pub fn to_script(lua: &Lua, value: &Value) -> mlua::Result<mlua::Value> {
    Ok(match value {
        Value::Nothing => mlua::Value::Nil,
        Value::Bool(value) => mlua::Value::Boolean(*value),
        Value::Number(number) => mlua::Value::Number(*number),
        Value::Text(text) => mlua::Value::String(lua.create_string(text)?),
        Value::Vector(v) => mlua::Value::Vector(Vector::new(v.x, v.y, v.z)),
        Value::Entity(id) => {
            mlua::Value::LightUserData(LightUserData(id.to_bits() as usize as *mut c_void))
        }
    })
}

/// Copies values for the engine, if they fit into `room` bytes.
pub fn to_engine(
    values: impl IntoIterator<Item = mlua::Value>,
    mut room: usize,
) -> Result<Vec<Value>, Refused> {
    let mut copy = |value| {
        let value = match value {
            mlua::Value::Nil => Value::Nothing,
            mlua::Value::Boolean(value) => Value::Bool(value),
            mlua::Value::Integer(number) => Value::Number(number as f64),
            mlua::Value::Number(number) => Value::Number(number),
            mlua::Value::String(text) => {
                let bytes = text.as_bytes();
                room = room.checked_sub(bytes.len()).ok_or(Refused::TooMuch)?;
                let text = str::from_utf8(&bytes);
                let text = text.map_err(|_| Refused::Mistake("a text is not UTF-8".into()))?;
                Value::Text(text.into())
            }
            mlua::Value::Vector(v) => Value::Vector(Vec3::new(v.x(), v.y(), v.z())),
            mlua::Value::LightUserData(id) => {
                Value::Entity(EntityId::from_bits(id.0 as usize as u64))
            }
            other => {
                let why = format!("the engine takes no {}", other.type_name());
                return Err(Refused::Mistake(why));
            }
        };
        Ok(value)
    };
    values.into_iter().map(&mut copy).collect()
}
