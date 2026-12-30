// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use glam::Vec3;
use mlua::{LightUserData, Lua, Table, Vector};
use script_api::{MAX_LIST, Value};
use std::ffi::c_void;
use world::{EntityId, MAX_ENTITIES, PlayerId};

// An entity id is kept inside a pointer that nothing follows. Scripts can compare
// those and use them as keys, but have no way to make one.
const _: () = assert!(size_of::<usize>() == size_of::<u64>());

/// Marks the id of a player. The first half of an entity id is its place in the
/// world, which never gets that high.
const PLAYER: u64 = 1 << 63;
const _: () = assert!(MAX_ENTITIES < 1 << 31);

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
        Value::Entity(id) => handle(id.to_bits()),
        Value::Player(id) => handle(id.to_bits() | PLAYER),
        Value::List(values) => {
            let values = values.iter().map(|value| to_script(lua, value));
            let values = values.collect::<mlua::Result<Vec<_>>>()?;
            mlua::Value::Table(lua.create_sequence_from(values)?)
        }
    })
}

fn handle(bits: u64) -> mlua::Value {
    mlua::Value::LightUserData(LightUserData(bits as usize as *mut c_void))
}

/// The values of a list, without asking its metatable. What has a name instead of
/// a number is left out.
fn items(table: &Table) -> Result<Vec<mlua::Value>, Refused> {
    let length = table.raw_len();
    if length > MAX_LIST {
        let why = format!("a list can have {MAX_LIST} values");
        return Err(Refused::Mistake(why));
    }
    let items = (1..=length).map(|i| match table.raw_get(i) {
        Ok(mlua::Value::Nil) => Err(Refused::Mistake("a list has a hole".into())),
        Ok(mlua::Value::Table(_)) => Err(Refused::Mistake("a list has a list in it".into())),
        Ok(value) => Ok(value),
        Err(_) => Err(Refused::TooMuch),
    });
    items.collect()
}

/// Copies values for the engine, if they fit into `room` bytes.
pub fn to_engine(
    values: impl IntoIterator<Item = mlua::Value>,
    mut room: usize,
) -> Result<Vec<Value>, Refused> {
    let values = values.into_iter();
    values.map(|value| copy(value, &mut room)).collect()
}

fn copy(value: mlua::Value, room: &mut usize) -> Result<Value, Refused> {
    let mut take = |bytes| {
        *room = room.checked_sub(bytes).ok_or(Refused::TooMuch)?;
        Ok(())
    };
    Ok(match value {
        mlua::Value::Nil => Value::Nothing,
        mlua::Value::Boolean(value) => Value::Bool(value),
        mlua::Value::Integer(number) => Value::Number(number as f64),
        mlua::Value::Number(number) => Value::Number(number),
        mlua::Value::String(text) => {
            let bytes = text.as_bytes();
            take(bytes.len())?;
            let text = str::from_utf8(&bytes);
            let text = text.map_err(|_| Refused::Mistake("a text is not UTF-8".into()))?;
            Value::Text(text.into())
        }
        mlua::Value::Vector(v) => Value::Vector(Vec3::new(v.x(), v.y(), v.z())),
        mlua::Value::LightUserData(id) => match id.0 as usize as u64 {
            bits if bits & PLAYER != 0 => Value::Player(PlayerId::from_bits(bits & !PLAYER)),
            bits => Value::Entity(EntityId::from_bits(bits)),
        },
        mlua::Value::Table(table) => {
            let items = items(&table)?;
            take(items.len() * size_of::<Value>())?;
            let items = items.into_iter().map(|item| copy(item, room));
            Value::List(items.collect::<Result<_, _>>()?)
        }
        other => {
            let why = format!("the engine takes no {}", other.type_name());
            return Err(Refused::Mistake(why));
        }
    })
}
