// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The Isotope Editor. So far it has no window, only commands.

pub mod command_line;
mod maps;
mod models;
mod play;
mod reduce;
mod screenshot;

use commands::{Commands, Context, RegisterError};
use modules::{Module, Registry};
use project::Workspace;
use std::path::PathBuf;

/// What this program is made of. Renderers are in order of preference, and Cargo
/// features leave them and the scripting language out.
pub const MODULES: &[&dyn Module] = &[
    #[cfg(feature = "gl")]
    &render_gl::GlModule,
    #[cfg(feature = "soft")]
    &render_soft::SoftModule,
    &net_memory::MemoryModule,
    &physics_classic::ClassicModule,
    &map_text::TextModule,
    &material_toml::MaterialModule,
    &texture_png::PngModule,
    &model_gltf::GltfModule,
    &ui::FontModule,
    &mechanisms::MechanismsModule,
    &mcp::McpModule,
    #[cfg(feature = "luau")]
    &script_luau::LuauModule,
];

/// Every command of this program: those that modules put in the registry, those
/// for projects, and those for maps.
pub fn commands(registry: &mut Registry) -> Result<Commands, RegisterError> {
    let mut commands: Commands = registry.take().unwrap_or_default();
    for command in project::commands().into_iter().chain(maps::commands()) {
        commands.register(command)?;
    }
    Ok(commands)
}

/// What the commands work on. They reach only the projects in `workspace`.
pub fn context(workspace: PathBuf) -> Context {
    let mut context = Context::default();
    context.insert(Workspace::new(workspace, modules::names(MODULES)));
    context
}
