// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

/// What is still to be read of an engine file.
pub struct Rest<'a>(pub &'a [u8]);

impl<'a> Rest<'a> {
    pub fn take(&mut self, count: usize, size: usize) -> Result<&'a [u8], String> {
        let length = count.checked_mul(size);
        let split = length.and_then(|length| self.0.split_at_checked(length));
        let (taken, rest) = split.ok_or("ends too early")?;
        self.0 = rest;
        Ok(taken)
    }

    pub fn number(&mut self) -> Result<usize, String> {
        let bytes = self.take(1, 4)?.as_chunks().0[0];
        Ok(u32::from_le_bytes(bytes) as usize)
    }

    /// `count` groups of `N` numbers.
    pub fn floats<const N: usize>(&mut self, count: usize) -> Result<Vec<[f32; N]>, String> {
        let numbers = self.take(count, N * 4)?.as_chunks::<4>().0;
        let groups = numbers.as_chunks::<N>().0.iter();
        Ok(groups.map(|group| group.map(f32::from_le_bytes)).collect())
    }

    /// Text after its length in a single byte.
    pub fn name(&mut self) -> Result<String, String> {
        let length = self.take(1, 1)?[0];
        let name = self.take(length.into(), 1)?;
        Ok(String::from_utf8(name.into()).map_err(|_| "has a damaged name")?)
    }
}
