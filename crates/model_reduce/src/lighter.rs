// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes the versions of a model for places far away.

use assets::{Importer, Importers, Lighter, LighterVersion, Mistake, Model};
use modules::{Module, Provides, RegisterError, Registry};

use crate::looks::{Change, Looks};
use crate::{SIMPLIFY_PERMISSIVE, SIMPLIFY_PRUNE, Whole, check_crowds};

/// What a version is for.
struct Goal {
    /// It is used where the model is at most this long or high in the picture, in pixels.
    pixels: f32,
    /// Shares of the triangles of the model. The first one that looks the same is taken.
    shares: &'static [f32],
}

/// A quarter and a tenth of a picture with 1080 rows.
const GOALS: [Goal; 2] = [
    Goal {
        pixels: 270.0,
        shares: &[0.35, 0.5, 0.7],
    },
    Goal {
        pixels: 108.0,
        shares: &[0.1, 0.2, 0.35, 0.5],
    },
];

/// How far the outline may be from where it was. With one pixel, the default player would
/// have no version with half of its triangles.
const MAX_PIXELS: f32 = 1.1;

/// The largest share of the model that may have another color. A higher one lets half of a
/// thin bar vanish.
const MAX_SURFACE: f32 = 0.25;

/// Smaller models cost nearly nothing anyway.
const MIN_TRIANGLES: usize = 64;

pub struct LighterModule;

impl Module for LighterModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "model_reduce",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Choice("importer")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        // Raise the version also with that of the importer in `model_gltf`, which reads the
        // model.
        let importer = Importer::with_others("lighter", 5, &["glb"], import);
        Ok(registry.slot::<Importers>().add(importer)?)
    }
}

fn import(file: &[u8], importers: &Importers) -> Result<Lighter, Mistake> {
    let model = importers.import::<Model>("glb", file);
    Ok(lighter(&model.ok_or("this program can't read models")??))
}

/// Two versions with fewer triangles, which look the same from far away. Their points keep
/// their colors, weights and shape keys. Leaves out a version that would look different, and both
/// if finding out would take too long.
pub fn lighter(model: &Model) -> Lighter {
    let count = model.triangles();
    if count < MIN_TRIANGLES || check_crowds(model).is_err() {
        return Lighter::none();
    }
    let Some(looks) = Looks::new(model) else {
        return Lighter::none();
    };
    let whole = Whole::new(model);
    let mut before = count;
    Lighter::new(GOALS.map(|goal| {
        let targets = goal
            .shares
            .iter()
            .map(|share| (count as f32 * share) as usize);
        let mut targets = targets.filter(|target| *target < before);
        let version = targets.find_map(|target| version(&whole, &looks, target, &goal));
        let version = version.unwrap_or_default();
        if !version.meshes.is_empty() {
            before = version.triangles();
        }
        version
    }))
}

/// `None` if it would look different.
fn version(whole: &Whole, looks: &Looks, triangles: usize, goal: &Goal) -> Option<LighterVersion> {
    // Across the edges of the texture too: few triangles are left between them.
    let left = whole.simplified(triangles, SIMPLIFY_PRUNE | SIMPLIFY_PERMISSIVE);
    let left = left.ok()?;
    if left.is_empty() || left.len() > triangles {
        return None;
    }
    let meshes = whole.meshes(&left);
    let Change { outline, surface } = looks.change(&meshes)?;
    let is_same = outline * goal.pixels <= MAX_PIXELS && surface <= MAX_SURFACE;
    is_same.then_some(LighterVersion {
        meshes,
        change: outline,
    })
}
