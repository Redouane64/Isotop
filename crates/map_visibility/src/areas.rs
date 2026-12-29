// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::MAX_AREAS;

/// A set of areas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Areas([u64; MAX_AREAS / 64]);

impl Areas {
    pub(crate) fn add(&mut self, area: usize) {
        self.0[area / 64] |= 1 << (area % 64);
    }

    pub fn has(&self, area: usize) -> bool {
        self.0[area / 64] & 1 << (area % 64) != 0
    }

    pub fn count(&self) -> usize {
        self.0.iter().map(|word| word.count_ones() as usize).sum()
    }

    pub fn overlaps(&self, other: &Self) -> bool {
        self.and(other) != Self::default()
    }

    fn combine(&self, other: &Self, how: impl Fn(u64, u64) -> u64) -> Self {
        Self(std::array::from_fn(|i| how(self.0[i], other.0[i])))
    }

    pub(crate) fn and(&self, other: &Self) -> Self {
        self.combine(other, |a, b| a & b)
    }

    /// What is in either of them.
    pub fn or(&self, other: &Self) -> Self {
        self.combine(other, |a, b| a | b)
    }

    pub(crate) fn has_more_than(&self, other: &Self) -> bool {
        self.combine(other, |a, b| a & !b) != Self::default()
    }

    /// One bit for each of `count` areas, in whole bytes.
    pub fn encode(&self, count: usize) -> impl Iterator<Item = u8> {
        let bytes = self.0.into_iter().flat_map(u64::to_le_bytes);
        bytes.take(count.div_ceil(8))
    }

    /// `None` if there are areas beyond `count`, or not as many bytes as it takes.
    pub fn decode(bytes: &[u8], count: usize) -> Option<Self> {
        let mut words = [0; MAX_AREAS];
        let mut areas = Self::default();
        words.get_mut(..bytes.len())?.copy_from_slice(bytes);
        for (word, bytes) in areas.0.iter_mut().zip(words.as_chunks().0) {
            *word = u64::from_le_bytes(*bytes);
        }
        let fits = |area| area < count || !areas.has(area);
        (bytes.len() == count.div_ceil(8) && (0..MAX_AREAS).all(fits)).then_some(areas)
    }
}

/// Of areas that are below `MAX_AREAS`.
impl FromIterator<usize> for Areas {
    fn from_iter<T: IntoIterator<Item = usize>>(list: T) -> Self {
        let mut areas = Self::default();
        list.into_iter().for_each(|area| areas.add(area));
        areas
    }
}
