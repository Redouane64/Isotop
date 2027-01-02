// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The Isotope Editor: commands, and a window that shows maps while they change.

pub mod agents;
mod alter;
mod begins;
mod blocks;
pub mod command_line;
mod copies;
pub mod crashes;
mod definitions;
mod edit;
mod edited;
mod entity_places;
mod events;
mod exports;
mod files;
mod find;
mod groups;
pub mod import;
mod installs;
mod library;
mod links;
mod maps;
mod measure;
mod menu_picture;
mod models;
mod names;
mod offers;
mod packs;
pub mod plans;
pub mod play;
pub mod play_map;
mod point;
mod reduce;
mod references;
mod renames;
mod replays;
mod rides;
mod screenshot;
mod script_names;
mod scripts;
pub mod serve;
mod shown_texts;
mod small_pictures;
mod sound_details;
mod still_lights;
pub mod terminal;
mod texts;
mod things;
mod together;
mod trial;
mod try_menu;
mod use_key;
mod used_files;
pub mod view;
pub mod window;

use commands::{Command, Commands, Context, RegisterError};
use modules::{Module, Registry};
use project::Workspace;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// What this program is made of. Renderers are in order of preference, and Cargo
/// features leave them and the scripting language out.
pub const MODULES: &[&dyn Module] = &[
    #[cfg(feature = "gl")]
    &render_gl::GlModule,
    #[cfg(feature = "soft")]
    &render_soft::SoftModule,
    &platform_winit::WinitModule,
    &controllers::ControllersModule,
    // The commands also work on servers, where Linux has no library for sound.
    #[cfg(target_os = "linux")]
    &audio_program::ProgramModule,
    #[cfg(not(target_os = "linux"))]
    &audio_device::DeviceModule,
    &audio_mixer::MixerModule,
    &net_memory::MemoryModule,
    &net_udp::UdpModule,
    &physics_classic::ClassicModule,
    &rigid_small::SmallModule,
    &map_text::TextModule,
    &material_toml::MaterialModule,
    &texture_jpeg::JpegModule,
    &texture_png::PngModule,
    &sound_wav::WavModule,
    &music_ogg::OggModule,
    &model_gltf::GltfModule,
    &model_reduce::LighterModule,
    &ui::FontModule,
    &mechanisms::MechanismsModule,
    &body_poses::BodyPosesModule,
    &pushables::PushablesModule,
    &cameras::CamerasModule,
    &console::ConsoleModule,
    &mcp::McpModule,
    &shape_tools::ShapeToolsModule,
    &path_tools::PathToolsModule,
    &entity_tools::EntityToolsModule,
    &asset_browser::AssetBrowserModule,
    &project_texts::ProjectTextsModule,
    &package_panel::PackagePanelModule,
    &highlight_toml::HighlightTomlModule,
    #[cfg(feature = "luau")]
    &script_luau::LuauModule,
];

/// `crates/modules/tests/licenses.rs` writes this file.
const LICENSES: &str = include_str!("../licenses.txt");

#[derive(Deserialize, JsonSchema)]
struct NoInput {}

#[derive(Serialize, JsonSchema)]
struct Licenses {
    /// Each license text, after the names of what it belongs to.
    text: &'static str,
}

/// Every command of this program: those that modules put in the registry, those
/// for projects and maps, and the one for licenses.
pub fn commands(registry: &mut Registry) -> Result<Commands, RegisterError> {
    let mut commands: Commands = registry.take().unwrap_or_default();
    let own = project::commands().into_iter();
    let own = own.chain(maps::commands()).chain([replays::command()]);
    let own = own.chain(edit::commands());
    let own = own.chain(alter::commands());
    let own = own.chain(blocks::commands()).chain(packs::commands());
    let own = own.chain(installs::commands()).chain(groups::commands());
    let own = own.chain(library::commands()).chain(exports::commands());
    let own = own
        .chain(files::commands())
        .chain(menu_picture::commands())
        .chain(try_menu::commands());
    let own = own.chain(texts::commands()).chain(renames::commands());
    let own = own.chain(copies::commands());
    let own = own.chain(import::commands()).chain(scripts::commands());
    let own = own.chain(things::commands()).chain(find::commands());
    let own = own.chain(definitions::commands());
    let own = own.chain(view::commands()).chain(point::commands());
    for command in own {
        commands.register(command)?;
    }
    commands.register(measure::measure_game())?;
    commands.register(crashes::command())?;
    commands.register(Command::read_only(
        "show-licenses",
        "Shows the licenses of this program and of everything it contains. The text is long.",
        |_, _: NoInput| Ok(Licenses { text: LICENSES }),
    ))?;
    Ok(commands)
}

/// What the commands work on. They reach only the projects in `workspace`.
pub fn context(workspace: PathBuf) -> Context {
    let mut context = Context::default();
    // Without its modules, the program does nothing, and says why elsewhere.
    let mut registry = modules::assemble(MODULES).unwrap_or_default();
    let script_endings = packs::script_endings(&mut registry);
    context.insert(
        Workspace::new(workspace, modules::names(MODULES))
            .with_find_uses(|project, files| {
                let outdated = import::outdated(&project.settings, files);
                let unread = project.unread_folder().into_iter();
                let unread = unread.chain(project.font_mistakes());
                let mut broken = names::check_scripts(&project)?;
                let mut uses = names::find_uses(project.clone())?;
                // Those that can't be read are in both.
                broken.retain(|mistake| !uses.mistakes.contains(mistake));
                let without_texture = names::without_texture(&project, &uses);
                let more = without_texture.into_iter().chain(outdated);
                uses.mistakes.extend(more.chain(broken).chain(unread));
                Ok(uses)
            })
            .with_packages(Box::new(move |files, settings| {
                packages::find(files, settings, &script_endings)
            })),
    );
    context
}
