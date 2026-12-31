// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes a heavy model from a light one, to try `reduce-model` with it. This
//! splits every triangle into 14 times 14:
//!
//!     cargo run -p model_reduce --example heavy_model -- LIGHT.glb 14 HEAVY.glb

#[path = "../tests/heavier/mod.rs"]
mod heavier;

use assets::Importers;
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [light, parts, heavy] = &arguments[..] else {
        return Err("expected LIGHT.glb, a number and HEAVY.glb".into());
    };
    let mut modules = modules::assemble(&[&texture_png::PngModule])?;
    let importers: Importers = modules.take()?;
    let light = model_gltf::import(&std::fs::read(light)?, &importers);
    let model = light.map_err(|mistake| mistake.message)?;
    let model = heavier::heavier(&model, parts.parse()?);
    std::fs::write(heavy, model_gltf::write(&model, None))?;
    Ok(())
}
