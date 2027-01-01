// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What snapshots say about other players and entities: only what this player does not
//! know yet.

use super::{Angle, Doing, Invalid, MAX_PLAYERS, Other, Reader, Writer};
use crate::gait::Stride;
use animations::Act;
use glam::Vec3;
use world::Value;

/// What is new about another player since the snapshot that `Snapshot::base` names, or
/// since [`Other::unknown`] if they were not in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub id: u8,
    /// On each axis.
    position: [Option<f32>; 3],
    yaw: Option<Angle>,
    pitch: Option<Angle>,
    /// `Other::ducked`, `Other::jumps` and `Other::riding`.
    state: Option<(bool, u8, Option<u16>)>,
    stride: Option<Stride>,
    doing: Option<Doing>,
}

const YAW: u8 = 1 << 3;
const PITCH: u8 = 1 << 4;
const STATE: u8 = 1 << 5;
const STRIDE: u8 = 1 << 6;
const DOING: u8 = 1 << 7;

impl Change {
    /// `before` is the same player in the snapshot that both sides know, if they were in
    /// it.
    pub fn new(before: Option<&Other>, now: &Other) -> Self {
        let unknown = Other::unknown(now.id);
        let before = before.unwrap_or(&unknown);
        let (from, to) = (before.position.to_array(), now.position.to_array());
        let state = |other: &Other| (other.ducked, other.jumps, other.riding);
        Self {
            id: now.id,
            // By their bits, because 0 and -0 are not the same place for everyone.
            position: [0, 1, 2].map(|i| (from[i].to_bits() != to[i].to_bits()).then_some(to[i])),
            yaw: (before.yaw != now.yaw).then_some(now.yaw),
            pitch: (before.pitch != now.pitch).then_some(now.pitch),
            state: (state(before) != state(now)).then_some(state(now)),
            stride: (before.stride != now.stride).then_some(now.stride),
            doing: (before.doing != now.doing).then_some(now.doing),
        }
    }

    /// The bytes that it takes in a packet.
    pub fn size(&self) -> usize {
        let some = |is_there: bool, size| if is_there { size } else { 0 };
        let riding = self.state.is_some_and(|(.., riding)| riding.is_some());
        1 + self.position.iter().flatten().count() * 4
            + some(self.yaw.is_some(), 2)
            + some(self.pitch.is_some(), 2)
            + some(self.state.is_some(), 1)
            + some(riding, 2)
            + self.stride.map_or(0, |stride| stride.to_bytes().len())
            + some(self.doing.is_some(), 6)
    }

    /// The player now. `before` has to be what [`Self::new`] got.
    pub fn apply(&self, before: Option<&Other>) -> Other {
        let mut now = before.copied().unwrap_or(Other::unknown(self.id));
        let mut position = now.position.to_array();
        for (old, new) in position.iter_mut().zip(self.position) {
            *old = new.unwrap_or(*old);
        }
        now.position = Vec3::from_array(position);
        now.yaw = self.yaw.unwrap_or(now.yaw);
        now.pitch = self.pitch.unwrap_or(now.pitch);
        if let Some(state) = self.state {
            (now.ducked, now.jumps, now.riding) = state;
        }
        now.stride = self.stride.unwrap_or(now.stride);
        now.doing = self.doing.unwrap_or(now.doing);
        now
    }
}

impl Writer {
    /// In the order of their ids.
    pub(super) fn changes(self, changes: &[Change]) -> Self {
        let present = changes
            .iter()
            .fold(0u32, |all, change| all | 1 << change.id);
        changes.iter().fold(self.u32(present), Self::change)
    }

    fn change(self, change: &Change) -> Self {
        let axes = change.position.iter().zip(0..);
        let axes = axes.fold(0, |all, (axis, i)| all | u8::from(axis.is_some()) << i);
        let flag = |is_there: bool, flag| if is_there { flag } else { 0 };
        let mut w = self.u8(axes
            | flag(change.yaw.is_some(), YAW)
            | flag(change.pitch.is_some(), PITCH)
            | flag(change.state.is_some(), STATE)
            | flag(change.stride.is_some(), STRIDE)
            | flag(change.doing.is_some(), DOING));
        for axis in change.position.into_iter().flatten() {
            w = w.f32(axis);
        }
        for angle in [change.yaw, change.pitch].into_iter().flatten() {
            w = w.angle(angle);
        }
        if let Some((ducked, jumps, riding)) = change.state {
            w = w.u8(u8::from(ducked) | u8::from(riding.is_some()) << 1 | jumps << 2);
            if let Some(mover) = riding {
                w = w.u16(mover);
            }
        }
        if let Some(stride) = change.stride {
            w.0.extend(stride.to_bytes());
        }
        if let Some(Doing { act, begun }) = change.doing {
            w = w.u8(act.action).u8(act.number).u32(begun);
        }
        w
    }
}

impl Reader<'_> {
    pub(super) fn changes(&mut self) -> Result<Vec<Change>, Invalid> {
        let present = self.u32()?;
        let ids = (0..MAX_PLAYERS as u8).filter(|id| present & 1 << id != 0);
        ids.map(|id| self.change(id)).collect()
    }

    fn change(&mut self, id: u8) -> Result<Change, Invalid> {
        let flags = self.u8()?;
        let has = |flag: u8| flags & flag != 0;
        let mut position = [None; 3];
        for (i, axis) in position.iter_mut().enumerate() {
            *axis = has(1 << i).then(|| self.f32()).transpose()?;
        }
        Ok(Change {
            id,
            position,
            yaw: has(YAW).then(|| self.angle()).transpose()?,
            pitch: has(PITCH).then(|| self.angle()).transpose()?,
            state: has(STATE).then(|| self.state()).transpose()?,
            stride: has(STRIDE).then(|| self.stride()).transpose()?,
            doing: has(DOING).then(|| self.doing()).transpose()?,
        })
    }

    fn state(&mut self) -> Result<(bool, u8, Option<u16>), Invalid> {
        let flags = self.flags(15)?;
        let riding = (flags & 2 != 0).then(|| self.u16()).transpose()?;
        Ok((flags & 1 != 0, flags >> 2, riding))
    }

    fn stride(&mut self) -> Result<Stride, Invalid> {
        Stride::from_bytes(self.array()?).ok_or(Invalid::Malformed)
    }

    fn doing(&mut self) -> Result<Doing, Invalid> {
        let (action, number) = (self.u8()?, self.u8()?);
        Ok(Doing {
            act: Act { action, number },
            begun: self.u32()?,
        })
    }
}

/// The value of a property of an entity, for the clients, or that there is none any more.
/// It stays until another one arrives.
#[derive(Clone, Debug, PartialEq)]
pub struct Shared {
    entity: String,
    property: String,
    /// `None` if it is gone.
    value: Option<Value>,
}

impl Shared {
    /// In bytes, of the name of an entity and of a property.
    pub const MAX_NAME: usize = 64;
    /// In bytes, of a text.
    pub const MAX_TEXT: usize = 128;

    /// `None` if it is too long, or something that only means something to the server,
    /// such as a reference to an entity.
    pub fn new(entity: &str, property: &str, value: &Value) -> Option<Self> {
        let is_possible = match value {
            Value::Bool(_) => true,
            Value::Number(number) => number.is_finite(),
            Value::Text(text) => text.len() <= Self::MAX_TEXT,
            Value::Vector(vector) => vector.is_finite(),
            Value::Entity(_) => false,
        };
        let value = is_possible.then(|| value.clone())?;
        Self::with(entity, property, Some(value))
    }

    fn with(entity: &str, property: &str, value: Option<Value>) -> Option<Self> {
        let is_name = |name: &str| !name.is_empty() && name.len() <= Self::MAX_NAME;
        (is_name(entity) && is_name(property)).then(|| Self {
            entity: entity.into(),
            property: property.into(),
            value,
        })
    }

    /// Says that the clients should forget this one.
    pub fn gone(&self) -> Self {
        Self {
            value: None,
            ..self.clone()
        }
    }

    pub fn entity(&self) -> &str {
        &self.entity
    }

    pub fn property(&self) -> &str {
        &self.property
    }

    /// `None` if it is gone.
    pub fn value(&self) -> Option<&Value> {
        self.value.as_ref()
    }

    /// The bytes that it takes in a packet.
    pub fn size(&self) -> usize {
        let value = match &self.value {
            None | Some(Value::Bool(_) | Value::Entity(_)) => 0,
            Some(Value::Number(_)) => 8,
            Some(Value::Text(text)) => 1 + text.len(),
            Some(Value::Vector(_)) => 12,
        };
        1 + self.entity.len() + 1 + self.property.len() + 1 + value
    }
}

impl Writer {
    pub(super) fn shared(self, shared: &Shared) -> Self {
        let mut w = self.text(&shared.entity).text(&shared.property);
        match &shared.value {
            Some(Value::Bool(value)) => w.u8((*value).into()),
            Some(Value::Number(number)) => {
                w = w.u8(2);
                w.0.extend(number.to_le_bytes());
                w
            }
            Some(Value::Text(text)) => w.u8(3).text(text),
            Some(Value::Vector(vector)) => w.u8(4).vec3(*vector),
            Some(Value::Entity(_)) => unreachable!("`Shared::new` refuses it"),
            None => w.u8(5),
        }
    }
}

impl Reader<'_> {
    pub(super) fn shared(&mut self) -> Result<Shared, Invalid> {
        let entity = self.text(Shared::MAX_NAME)?;
        let property = self.text(Shared::MAX_NAME)?;
        let value = match self.u8()? {
            0 => Value::Bool(false),
            1 => Value::Bool(true),
            2 => Value::Number(f64::from_le_bytes(self.array()?)),
            3 => Value::Text(self.text(Shared::MAX_TEXT)?.into()),
            4 => Value::Vector(Vec3::new(self.finite()?, self.finite()?, self.finite()?)),
            5 => return Shared::with(entity, property, None).ok_or(Invalid::Malformed),
            _ => return Err(Invalid::Malformed),
        };
        Shared::new(entity, property, &value).ok_or(Invalid::Malformed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn other() -> Other {
        Other {
            id: 5,
            position: Vec3::new(1.0, -2.0, 3.0),
            yaw: Angle::new(0.5),
            pitch: Angle::new(0.1),
            ducked: true,
            jumps: 3,
            riding: Some(7),
            stride: Stride::from_bytes([3, 4, 5, 6]).unwrap(),
            doing: Doing {
                act: Act {
                    action: 2,
                    number: 9,
                },
                begun: 1000,
            },
        }
    }

    fn write(change: &Change) -> Vec<u8> {
        Writer(Vec::new()).change(change).0
    }

    #[test]
    fn a_change_leads_from_one_to_the_other_and_has_only_what_differs() {
        let before = other();
        let moved = Other {
            position: Vec3::new(1.0, -2.5, 3.0),
            ..before
        };
        let turned = Other {
            yaw: Angle::new(3.0),
            ..before
        };
        let left = Other {
            riding: None,
            ..before
        };
        let other_side = Other {
            position: Vec3::new(-0.0, 0.0, 0.0),
            ..before
        };
        let origin = Other {
            position: Vec3::ZERO,
            ..before
        };
        for (from, to, size) in [
            (Some(&before), before, 1),
            (Some(&before), moved, 5),
            (Some(&before), turned, 3),
            (Some(&before), left, 2),
            (Some(&left), before, 4),
            (Some(&origin), other_side, 5),
            (None, before, 30),
            (None, Other::unknown(5), 1),
        ] {
            let change = Change::new(from, &to);
            let bytes = write(&change);
            assert_eq!((bytes.len(), change.size()), (size, size), "{change:?}");
            let read = Reader(&bytes).change(5).unwrap();
            assert_eq!(read, change);
            let now = read.apply(from);
            assert_eq!(now, to);
            assert_eq!(now.position.x.to_bits(), to.position.x.to_bits());
        }
    }

    #[test]
    fn only_values_that_mean_something_elsewhere_are_shared() {
        let long = "x".repeat(Shared::MAX_TEXT + 1);
        let new = |value: Value| Shared::new("gate", "open", &value);
        for good in [
            Value::Bool(true),
            Value::Bool(false),
            Value::Number(-0.1),
            Value::Text(long[1..].into()),
            Value::Vector(Vec3::new(1.0, 2.0, 3e9)),
        ] {
            let shared = new(good).unwrap();
            let bytes = Writer(Vec::new()).shared(&shared).0;
            assert_eq!(bytes.len(), shared.size());
            assert_eq!(Reader(&bytes).shared(), Ok(shared.clone()));
            let gone = shared.gone();
            let bytes = Writer(Vec::new()).shared(&gone).0;
            assert_eq!(bytes.len(), gone.size());
            assert_eq!(Reader(&bytes).shared(), Ok(gone));
        }
        for bad in [
            Value::Entity(None),
            Value::Number(f64::NAN),
            Value::Vector(Vec3::INFINITY),
            Value::Text(long.clone()),
        ] {
            assert_eq!(new(bad.clone()), None, "{bad:?}");
        }
        assert_eq!(Shared::new("", "open", &true.into()), None);
        assert_eq!(Shared::new("gate", &long, &true.into()), None);
    }

    #[test]
    fn hostile_values_are_refused() {
        let start = [&[1][..], b"a", &[1], b"b"].concat();
        let with = |end: &[u8]| Reader(&[&start, end].concat()).shared().is_ok();
        assert!(with(&[1]));
        assert!(with(&[5]));
        assert!(!with(&[6]));
        assert!(!with(&[&[2][..], &f64::INFINITY.to_le_bytes()].concat()));
        assert!(!with(&[3, 200, b'a']));
        for kind in [1, 5] {
            assert!(Reader(&[0, 1, b'b', kind]).shared().is_err());
        }
    }
}
