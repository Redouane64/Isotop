// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The properties of entities that the server shares.

use game_shared::protocol::{MAX_SHARED_VALUES, Shared};
use std::mem;
use std::sync::Arc;
use view_scripts::SharedValues;
use world::Value;

/// What the server said last about each.
#[derive(Default)]
pub struct Sharing {
    /// Scripts keep them for a while too.
    values: Arc<SharedValues>,
    count: usize,
    was_full: bool,
}

impl Sharing {
    /// A server only shares so many at a time. Beyond that, new ones are left out.
    pub fn hear(&mut self, news: &[Shared]) {
        for shared in news {
            let (entity, property) = (shared.entity(), shared.property());
            let known = self.get(entity, property);
            // They are repeated until the server knows that they arrived.
            if known == shared.value() {
                continue;
            }
            let is_new = known.is_none();
            if is_new && self.count == MAX_SHARED_VALUES {
                if !mem::replace(&mut self.was_full, true) {
                    tracing::warn!(
                        most = MAX_SHARED_VALUES,
                        "the server shares too many values, so some are missing"
                    );
                }
                continue;
            }
            let values = Arc::make_mut(&mut self.values);
            let Some(value) = shared.value() else {
                if let Some(of_entity) = values.get_mut(entity) {
                    of_entity.remove(property);
                    if of_entity.is_empty() {
                        values.remove(entity);
                    }
                }
                self.count -= 1;
                continue;
            };
            self.count += usize::from(is_new);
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

        let lamp = Shared::new("lamp7", "charge", &2.0.into()).unwrap();
        // It is repeated, and only counts once.
        sharing.hear(&[lamp.gone(), lamp.gone()]);
        assert_eq!(sharing.get("lamp7", "charge"), None);
        assert!(!sharing.values().contains_key("lamp7"));
        let more = ["one more", "too many"];
        let more = more.map(|name| Shared::new(name, "charge", &1.0.into()).unwrap());
        sharing.hear(&more);
        assert!(sharing.get("one more", "charge").is_some());
        assert_eq!(sharing.get("too many", "charge"), None);
    }
}
