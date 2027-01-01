// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which version of a model to draw: the whole one, or a lighter one where it is so far
//! away that nobody sees the difference.

use std::cell::RefCell;

/// The largest share of the height of a picture that a model may fill for each of its
/// lighter versions, however well it would fit. `model_reduce` makes them for this.
pub(crate) const SHARES: [f32; 2] = [0.25, 0.1];
/// How far the outline of a model may seem to move.
const MAX_PIXELS: f32 = 1.0;
/// A model has to be this much smaller than the limit to become lighter. It changes back
/// at the limit itself, so small steps back and forth change nothing.
const MARGIN: f32 = 1.15;

/// Where a lighter version may be drawn.
pub(crate) struct Limit {
    /// One of [`SHARES`].
    pub share: f32,
    /// [`assets::LighterVersion::change`]. 0 if nobody measured it.
    pub change: f32,
}

impl Limit {
    /// Whether nobody sees the difference where the longest side of the model fills this
    /// share of the height of a picture with so many rows.
    fn allows(&self, share: f32, rows: f32) -> bool {
        share <= self.share && share * rows * self.change <= MAX_PIXELS
    }
}

/// 0 for the whole model, or else the position in `limits` plus 1. `limits` are those of
/// the lighter versions, the lightest one last. `last` is what the picture before showed,
/// or 0.
pub(crate) fn choose(limits: &[Limit], share: f32, rows: f32, last: usize) -> usize {
    let lightest = limits.iter().enumerate().rposition(|(index, limit)| {
        let margin = if index < last { 1.0 } else { MARGIN };
        limit.allows(share * margin, rows)
    });
    lightest.map_or(0, |index| index + 1)
}

/// Which versions the last picture of a camera showed. Each camera needs its own. It can
/// stay when the map changes: a version that is remembered is still drawn only within its
/// limits.
#[derive(Default)]
pub struct LastVersions(RefCell<Vec<u8>>);

impl LastVersions {
    pub(crate) fn get(&self, place: usize) -> usize {
        self.0.borrow().get(place).copied().unwrap_or(0).into()
    }

    pub(crate) fn set(&self, place: usize, version: usize) {
        let mut versions = self.0.borrow_mut();
        if versions.len() <= place {
            versions.resize(place + 1, 0);
        }
        versions[place] = version as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROWS: f32 = 1000.0;
    /// The first one may fill 200 pixels, and the second one 100, whatever its change is.
    const LIMITS: [Limit; 2] = [
        Limit {
            share: SHARES[0],
            change: 1.0 / 200.0,
        },
        Limit {
            share: SHARES[1],
            change: 0.0,
        },
    ];

    #[test]
    fn a_version_is_chosen_only_where_nobody_sees_the_difference() {
        let choose = |pixels: f32, last| super::choose(&LIMITS, pixels / ROWS, ROWS, last);
        for (pixels, without, after_the_lightest) in [
            (f32::INFINITY, 0, 0),
            (f32::NAN, 0, 0),
            (201.0, 0, 0),
            (199.0, 0, 1),
            (173.0, 1, 1),
            (101.0, 1, 1),
            (99.0, 1, 2),
            (86.0, 2, 2),
            (0.0, 2, 2),
        ] {
            let found = [choose(pixels, 0), choose(pixels, 2)];
            assert_eq!(found, [without, after_the_lightest], "{pixels}");
            for last in 0..3 {
                let chosen = choose(pixels, last);
                assert_eq!(choose(pixels, chosen), chosen, "asked twice");
            }
        }
        // Twice as many rows show twice as much.
        assert_eq!(super::choose(&LIMITS, 0.11, ROWS * 2.0, 2), 0);
        assert_eq!(super::choose(&[], 0.0, ROWS, 2), 0);
    }
}
