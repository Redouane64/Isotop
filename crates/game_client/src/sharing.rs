// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The properties of entities that the server shares.

use game_shared::protocol::{MAX_SHARED_VALUES, Shared};
use std::sync::Arc;
use view_scripts::SharedValues;
use world::Value;

/// What the server said last about each.
#[derive(Default)]
pub struct Sharing {
    /// Scripts keep them for a while too.
    values: Arc<SharedValues>,
    count: usize,
}

impl Sharing {
    /// A server only shares so many at a time. Beyond that, new ones are left out.
    pub fn hear(&mut self, news: &[Shared]) {
        for shared in news {
            let (entity, property, value) = (shared.entity(), shared.property(), shared.value());
            let known = self.get(entity, property);
            // They are repeated until the server knows that they arrived.
            if known == Some(value) || known.is_none() && self.count == MAX_SHARED_VALUES {
                continue;
            }
            self.count += usize::from(known.is_none());
            let values = Arc::make_mut(&mut self.values);
            let of_entity = values.entry(entity.into()).or_default();
            of_entity.insert(property.into(), value.clone());
        }
    }

    pub fn get(&self, entity: &str, property: &str) -> Option<&Value> {
        self.values.get(entity)?.get(property)
    }

    pub fn values(&self) -> &Arc<SharedValues> {
        &self.values
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_cannot_fill_the_memory() {
        let mut sharing = Sharing::default();
        let mut tell = |entity: &str, value: f64| {
            let shared = Shared::new(entity, "charge", &value.into()).unwrap();
            sharing.hear(&[shared]);
            sharing.get(entity, "charge").cloned()
        };
        for i in 0..MAX_SHARED_VALUES {
            assert!(tell(&format!("lamp{i}"), 1.0).is_some());
        }
        assert_eq!(tell("one more", 1.0), None);
        assert_eq!(tell("lamp7", 2.0), Some(2.0.into()));
    }
}
