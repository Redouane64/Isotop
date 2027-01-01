// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::Problem;
use glam::Vec3;
use world::Value;

/// What is left to read.
pub struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn take(&mut self, count: usize) -> Result<&'a [u8], Problem> {
        let split = self.0.split_at_checked(count);
        let (first, rest) = split.ok_or(Problem::CutOff)?;
        self.0 = rest;
        Ok(first)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], Problem> {
        let (first, rest) = self.0.split_first_chunk().ok_or(Problem::CutOff)?;
        self.0 = rest;
        Ok(*first)
    }

    pub fn u8(&mut self) -> Result<u8, Problem> {
        self.array().map(u8::from_le_bytes)
    }

    pub fn u16(&mut self) -> Result<u16, Problem> {
        self.array().map(u16::from_le_bytes)
    }

    pub fn u32(&mut self) -> Result<u32, Problem> {
        self.array().map(u32::from_le_bytes)
    }

    pub fn u64(&mut self) -> Result<u64, Problem> {
        self.array().map(u64::from_le_bytes)
    }

    pub fn bool(&mut self) -> Result<bool, Problem> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Problem::Wrong),
        }
    }

    pub fn finite(&mut self) -> Result<f32, Problem> {
        let number = f32::from_le_bytes(self.array()?);
        number.is_finite().then_some(number).ok_or(Problem::Wrong)
    }

    pub fn vec3(&mut self) -> Result<Vec3, Problem> {
        Ok(Vec3::new(self.finite()?, self.finite()?, self.finite()?))
    }

    pub fn text(&mut self, most: usize) -> Result<&'a str, Problem> {
        let length = usize::from(self.u16()?);
        if length > most {
            return Err(Problem::Wrong);
        }
        str::from_utf8(self.take(length)?).map_err(|_| Problem::Wrong)
    }

    pub fn value(&mut self) -> Result<Value, Problem> {
        Ok(match self.u8()? {
            0 => Value::Bool(self.bool()?),
            1 => {
                let number = f64::from_le_bytes(self.array()?);
                let number = number.is_finite().then_some(number);
                Value::Number(number.ok_or(Problem::Wrong)?)
            }
            2 => Value::Text(self.text(world::MAX_KEPT_TEXT)?.into()),
            3 => Value::Vector(self.vec3()?),
            _ => return Err(Problem::Wrong),
        })
    }
}
