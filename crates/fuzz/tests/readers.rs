// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Every reader of outside data must have a fuzz target.
//!
//! A function counts as a reader if it is public, or part of a public type or
//! an interface, and takes bytes or what was read from a map; or if it reads a
//! file or receives a packet itself. This works on the text of the source, so
//! it misses a reader that gets its data in some other form.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use syn::visit::{self, Visit};

/// Functions that look like readers, and why nothing has to fuzz them.
const NOT_READERS: &[(&str, &str)] = &[
    (
        "isotope_editor::agents::place::Alone::start",
        "waits for the address that another thread of this program made",
    ),
    (
        "isotope_editor::agents::helper::run",
        "leaves the lines to mcp::stdio::read, and the messages to mcp::protocol::read",
    ),
    (
        "server_list::search::Search::receive",
        "leaves the packets to ask::read_answer and About::decode",
    ),
    (
        "isotope_server::remote::conversation::Conversation::receive",
        "leaves the packets to ToClient::decode",
    ),
    (
        "isotope_server::terminal::listen",
        "only takes lines apart, and leaves them to commands::line",
    ),
    (
        "game_server::falling::Server::let_fall",
        "leaves the map to rigid_small::Small::new",
    ),
    (
        "game_server::next_map::Nowhere::receive",
        "never receives anything",
    ),
    (
        "game_shared::health::Types::of",
        "takes a map that was checked, and only looks for its entities",
    ),
    (
        "game_server::next_map::Nowhere::send",
        "never sends anything",
    ),
    (
        "project::own_files::replace_private_file",
        "writes our own files",
    ),
    (
        "isotope_server::remote::password",
        "takes the first line of the person's own file",
    ),
    (
        "isotope_server::remote::run",
        "sends what the person types as it is",
    ),
    (
        "net_api::call::call",
        "only takes apart the address that the person writes",
    ),
    (
        "controllers::linux::Device::read",
        "reads numbers that the kernel wrote, and only compares them",
    ),
    (
        "controllers::linux::new_files",
        "only looks which files are there",
    ),
    (
        "platform_winit::wayland_pictures::Pictures::wait",
        "leaves the events to the system's Wayland library, and only looks which came",
    ),
    (
        "platform_winit::wayland_clipboard::WaylandClipboard::text",
        "leaves the bytes to String::from_utf8_lossy",
    ),
    (
        "platform_winit::wayland_clipboard::listen",
        "leaves the messages of the system to wayland-client",
    ),
    (
        "platform_winit::wayland_clipboard::read_all",
        "copies bytes as they are, up to a limit",
    ),
    (
        "controllers::linux::watch",
        "waits for controllers and leaves them to Device::read",
    ),
    (
        "measurements::memory::used",
        "reads what the system says about this program",
    ),
    (
        "blender::read_model",
        "leaves the file to model_gltf::import",
    ),
    (
        "blender::read_report",
        "reads what our own script writes, with serde_json",
    ),
    (
        "git::read_list",
        "copies bytes as they are, and leaves them to git::answers",
    ),
    ("outside_program::run::collect", "copies bytes as they are"),
    (
        "outside_program::run::end_all",
        "only starts and ends programs",
    ),
    ("outside_program::run::run", "copies what a program writes"),
    (
        "audio_mixer::Mixer::read_streams",
        "leaves the file to music_ogg::Music",
    ),
    (
        "audio_mixer::player::read",
        "leaves the file to music_ogg::Music",
    ),
    (
        "audio_mixer::player::Player::start",
        "only waits until the game uses it",
    ),
    (
        "audio_mixer::source::Source::read",
        "leaves the file to music_ogg::Music",
    ),
    (
        "game_client::sounds::open_music",
        "leaves the file to music_ogg::Music::open",
    ),
    (
        "audio_program::Errors::wait",
        "copies what a program writes, up to a limit",
    ),
    (
        "audio_program::Playing::play_with",
        "gives a program what a Stream has read",
    ),
    (
        "audio_program::feed",
        "writes what a Stream has read, whatever it is",
    ),
    (
        "isotope_editor::agents::announce::parse",
        "reads with serde_json what our own program wrote, in a folder that only its owner can change",
    ),
    (
        "isotope_editor::agents::announce::read_small",
        "copies bytes as they are, up to a limit",
    ),
    (
        "isotope_editor::agents::remembered::recall",
        "reads with serde_json what our own program wrote, in a folder that only its owner can change",
    ),
    (
        "isotope_editor::window::hearing::Measured::read",
        "counts what a Stream has read",
    ),
    (
        "isotope_editor::window::model_view::Drawer::follow",
        "leaves the files to Assets::load, reduce::lighter and Body::with_file",
    ),
    (
        "isotope_editor::sound_details::music_details",
        "leaves the file to music_ogg::Music::open",
    ),
    (
        "script_process::code::Reader::new",
        "only keeps the bytes for script_process::message::Answer::decode",
    ),
    (
        "script_process::message::Asked::decode",
        "reads in the restricted process what the game itself wrote",
    ),
    (
        "script_process::message::Outgoing::add",
        "sends our own messages",
    ),
    (
        "script_process::message::next_message",
        "copies bytes as they are, up to a limit",
    ),
    (
        "script_process::process::Process::start",
        "waits for a thread of ours",
    ),
    (
        "script_process::system::unix::Child::start",
        "only starts this same program",
    ),
    ("assets::cache::key", "adds up bytes, whatever they mean"),
    ("assets::engine_file::write", "writes our own files"),
    ("assets::live::derived_file", "writes our own files"),
    ("map_build::file::light_file", "writes our own files"),
    (
        "game_client::loading::Contents::light_file",
        "writes our own files",
    ),
    (
        "packages::content::pack_content",
        "copies files as they are, and leaves the settings to project::settings::parse",
    ),
    (
        "packages::downloads::Downloads::start",
        "only adds up bytes, whatever they mean",
    ),
    (
        "packages::downloads::Partial::add",
        "copies and adds up bytes, whatever they mean",
    ),
    (
        "packages::installed::add_up",
        "adds up bytes, whatever they mean",
    ),
    (
        "isotope_server::find_all",
        "only looks whether the maps are there",
    ),
    (
        "isotope_editor::exports::read_program",
        "leaves the file to programs::inspect",
    ),
    (
        "assets::importer::Importer::new",
        "takes the function that reads",
    ),
    (
        "assets::live::Assets::derive",
        "leaves what it finds to assets::engine_file::read",
    ),
    (
        "assets::loader::Loader::origin",
        "adds up bytes, whatever they mean",
    ),
    (
        "assets::importer::Importer::with_others",
        "takes the function that reads",
    ),
    (
        "assets::importer::Importers::import",
        "leaves the file to an importer",
    ),
    ("assets::live::Assets::read", "copies files as they are"),
    (
        "isotope_editor::window::Editor::check",
        "leaves the map to content::parse",
    ),
    (
        "isotope_editor::terminal::person",
        "takes the function that reads",
    ),
    (
        "isotope_editor::terminal::read_lines",
        "only compares what the person writes with one word",
    ),
    (
        "isotope_editor::maps::flickers",
        "leaves the map to map_build::flickers",
    ),
    (
        "isotope_editor::maps::other_problems",
        "compares the names in a map that map_text::parse accepted",
    ),
    (
        "editor_api::names::new_name",
        "compares the names in a map that map_text::parse accepted",
    ),
    (
        "script_luau::checks::add",
        "reads what Luau's compiler just wrote, and the target `script` goes through it",
    ),
    (
        "shape_tools::owner::owners",
        "compares the names in a map that map_text::parse accepted",
    ),
    (
        "isotope_editor::script_names::check",
        "compares the names in calls that Languages::calls found, which the target `script` reads",
    ),
    (
        "isotope_editor::rides::Found::warnings",
        "only writes down what rides::hits found",
    ),
    (
        "isotope_editor::rides::Ride::outlines",
        "takes a checked map, and only adds and multiplies",
    ),
    (
        "isotope_editor::rides::hits",
        "takes a checked map, and a test of its own shows that it stops in time",
    ),
    (
        "isotope_editor::rides::rides",
        "asks the types of a world that the target `entities` also makes",
    ),
    (
        "isotope_editor::still_lights::lights_of",
        "asks the types of a world that the target `entities` also makes",
    ),
    (
        "isotope_editor::window::links::Known::arrows",
        "compares the names in a map that map_text::parse accepted",
    ),
    (
        "isotope_editor::window::links::Known::follow",
        "compares the names in a map that map_text::parse accepted",
    ),
    (
        "isotope_editor::window::links::Known::new",
        "compares the names in a map that map_text::parse accepted",
    ),
    (
        "isotope_editor::window::properties::Editor::try_to_edit",
        "leaves the map to map_text::parse, and its lines to map_text::with_property and \
         map_text::with_option",
    ),
    (
        "isotope_editor::window::flat::Drawing::new",
        "takes a checked map, and only adds and multiplies",
    ),
    (
        "isotope_editor::window::views::Views::follow",
        "takes a checked map, and only adds and multiplies",
    ),
    (
        "isotope_editor::window::views::Views::show",
        "takes a checked map, and only adds and multiplies",
    ),
    (
        "isotope_editor::window::look::Look::at",
        "takes a checked map, and only adds and multiplies",
    ),
    (
        "isotope_editor::window::marks::Marks::follow",
        "draws what editor_api::marks finds, which the target shape_line checks",
    ),
    (
        "shape_tools::aim::targets",
        "compares the mouse with places and shapes that map_text checked",
    ),
    (
        "shape_tools::light::Turning::drag",
        "compares the mouse with shapes that map_text checked",
    ),
    (
        "shape_tools::aim::brushes",
        "takes a checked map, and only looks for shapes",
    ),
    (
        "shape_tools::solid::Solid::of",
        "takes a checked map, and only looks for shapes",
    ),
    (
        "shape_tools::aim::hits",
        "takes a checked map, and only adds and multiplies",
    ),
    ("shape_tools::aim::hits_with_models", "the same"),
    ("shape_tools::aim::hits_with_everything", "the same"),
    (
        "entity_tools::place::find",
        "takes a checked map, and only looks where the mouse meets it",
    ),
    (
        "entity_tools::place::end",
        "only counts the lines of the map",
    ),
    (
        "entity_tools::place::Here::new",
        "takes the first player start of a checked map",
    ),
    (
        "shape_tools::select::outline",
        "leaves the line to shape_tools::ShapeLine",
    ),
    (
        "isotope_editor::import::BlendFile::mark",
        "adds up bytes, whatever they mean",
    ),
    (
        "isotope_editor::import::BlendFile::place",
        "only asks whether there is a file",
    ),
    (
        "isotope_editor::import::BlendFile::present",
        "leaves the file to model_gltf::mark",
    ),
    (
        "isotope_editor::reduce::fit",
        "leaves the model to model_gltf::import_source",
    ),
    (
        "isotope_editor::reduce::reduce_model",
        "leaves the file to model_gltf::import_source",
    ),
    (
        "isotope_editor::reduce::Heavy::read",
        "leaves the file to model_gltf::import_source",
    ),
    (
        "isotope_editor::reduce::Limits::new",
        "leaves the file to model_gltf::mark",
    ),
    (
        "isotope_editor::library::size",
        "leaves the file to model_gltf::import and model_gltf::mark",
    ),
    (
        "isotope_editor::window::limits::Reader::run",
        "leaves the file to model_gltf::import_source",
    ),
    (
        "isotope_editor::packs::problems",
        "leaves the files to their formats, importers and languages",
    ),
    (
        "assets::live::Entry::reload",
        "only looks whether the file can be read",
    ),
    (
        "assets::loader::Loader::cached",
        "leaves what it finds to assets::engine_file::read",
    ),
    (
        "assets::loader::Loader::load",
        "leaves the file to assets::loader::Loader::convert",
    ),
    ("assets::source::Sources::read", "copies files as they are"),
    ("assets::source::read_open", "copies files as they are"),
    (
        "content::maps::parse",
        "leaves the map to its format and to physics_api::check_spawns",
    ),
    (
        "content::materials::has_material",
        "only asks whether a file exists, and reads none of it",
    ),
    (
        "content::materials::has_picture",
        "only asks whether a file exists, and reads none of it",
    ),
    (
        "content::models::place_models",
        "leaves the files to the importer and to content::outline::ModelOutline::decode",
    ),
    (
        "isotope_editor::edit::read_version",
        "copies lines as they are",
    ),
    ("isotope_editor::edit::read_map", "copies lines as they are"),
    (
        "isotope_editor::edited::compare",
        "leaves the map to game_server::create_entities, and textures to their importers",
    ),
    (
        "isotope_editor::events::Watcher::change_map",
        "takes a map that was checked, and only looks for its entities",
    ),
    (
        "isotope_editor::events::Watcher::new",
        "takes a map that was checked, and only looks for its entities",
    ),
    (
        "isotope_editor::renames::changes",
        "leaves the texts to the readers that the game has for them, and to toml_edit",
    ),
    (
        "isotope_editor::renames::read",
        "leaves the text to the reader that the game has for it",
    ),
    (
        "isotope_editor::renames::rename",
        "copies files as they are",
    ),
    (
        "project_texts::editor::TextEditor::file",
        "shows lines as they are, which the window has read",
    ),
    ("isotope_editor::edit::lines", "copies lines as they are"),
    (
        "isotope_editor::edit::Version::new",
        "adds up bytes, whatever they mean",
    ),
    (
        "isotope_editor::files::read_file",
        "copies lines as they are",
    ),
    ("project::history::Kept::read", "copies files as they are"),
    (
        "project::history::Workspace::write_all",
        "copies files as they are",
    ),
    ("project::copies::Found::add", "copies files as they are"),
    (
        "project::copies::Workspace::copy_project",
        "copies files as they are, and leaves an isotope.toml of at most 64 KiB to toml_edit",
    ),
    (
        "isotope_editor::files::refuse_present",
        "only asks whether there is a file",
    ),
    (
        "isotope_editor::import::is_imported",
        "leaves the file to model_gltf::mark",
    ),
    (
        "project::history::Workspace::replace",
        "copies files as they are",
    ),
    (
        "isotope_editor::names::in_lines",
        "takes the map of a file that was read, and only looks for names",
    ),
    (
        "project::groups::Project::read_group",
        "leaves the file to shape_tools::Group::read",
    ),
    (
        "project::groups::Workspace::create_group",
        "copies files as they are",
    ),
    (
        "project::history::Workspace::change",
        "copies files as they are",
    ),
    (
        "project::history::Workspace::create",
        "copies files as they are",
    ),
    (
        "project::history::Workspace::read",
        "copies files as they are",
    ),
    (
        "project::history::Workspace::steps",
        "adds up bytes, whatever they mean",
    ),
    ("project::private::Writer::write", "writes our own files"),
    (
        "controls::file::load",
        "leaves the file to controls::file::Controls::read",
    ),
    (
        "isotope_editor::names::has_file",
        "looks only whether the file is there",
    ),
    (
        "menus::load::read",
        "leaves the file to menus::file::Menu::read",
    ),
    (
        "isotope_editor::texts::List::of_controls",
        "leaves the file to controls::Controls::read",
    ),
    (
        "isotope_editor::texts::without_letters",
        "leaves each font to ui::font::import, and each line to ui::missing_letters, which \
         the targets font and player_text run",
    ),
    (
        "texts::load::load",
        "leaves each file to texts::TranslationFile::read",
    ),
    (
        "isotope_editor::names::in_controls",
        "leaves the file to controls::file::Controls::read",
    ),
    ("project::own_files::replace_file", "writes our own files"),
    ("saves::file::encode", "writes our own files"),
    ("saves::folder::Folder::write", "writes our own files"),
    ("saves::folder::read_up_to", "copies files as they are"),
    (
        "project::history::Workspace::step",
        "copies files as they are",
    ),
    (
        "project::history::renaming::Workspace::finish_renaming",
        "copies files as they are",
    ),
    (
        "project::history::revision",
        "adds up bytes, whatever they mean",
    ),
    (
        "audio_mixer::player::run",
        "receives events from inside the program",
    ),
    (
        "diagnostics::watch::read_part",
        "reads what this same program sends, and only copies it",
    ),
    (
        "diagnostics::watch::Told::collect",
        "takes what read_part has read",
    ),
    (
        "diagnostics::watch::Watched::start",
        "only starts a process",
    ),
    (
        "diagnostics::watch::Watched::watch",
        "gives the input to read_part",
    ),
    ("diagnostics::opening::open_folder", "only starts a process"),
    ("diagnostics::watch::last_lines", "copies our own log"),
    (
        "diagnostics::Diagnostics::take_untold_crash",
        "only compares a text with the name of our own file",
    ),
    ("diagnostics::FileWriter::write", "writes our own log"),
    ("diagnostics::History::write", "writes our own log"),
    (
        "game_client::air::Lit::new",
        "takes a level that Level::decode checked",
    ),
    (
        "game_client::air::Lit::relight",
        "takes a level that Level::decode checked",
    ),
    (
        "render_api::TextureShape::rows",
        "takes rows of a lightmap that map_build::Mixer made, and only compares sizes",
    ),
    (
        "render_gl::GlRenderer::update_texture_rows",
        "leaves the sizes to render_api::TextureShape::rows",
    ),
    (
        "render_gl::context::Attached::update_texture_rows",
        "the same",
    ),
    (
        "render_soft::Soft::update_texture_rows",
        "leaves the sizes to render_api::TextureShape::rows",
    ),
    (
        "isotope_editor::things::bounds_of_lights",
        "takes a checked map, and only looks for lights",
    ),
    (
        "game_client::loading::Contents::lit",
        "leaves the map to map_build::relight",
    ),
    (
        "game_client::loading::Contents::relight",
        "leaves the map to map_build::relight",
    ),
    (
        "game_client::loading::Contents::load",
        "leaves the map to map_build",
    ),
    (
        "game_client::props::Props::new",
        "only copies names and places, which map_text checked",
    ),
    (
        "game_client::loading::Loading::start",
        "leaves the map to map_build",
    ),
    (
        "animations::usable",
        "leaves the file to the importer and to assets::model::Model",
    ),
    (
        "animations::Look::of",
        "leaves the files to animations::AnimationSet::change and to the importer",
    ),
    (
        "game_client::item_file::ItemPlace::load",
        "leaves the file to game_client::item_file::ItemPlace::parse",
    ),
    (
        "hitboxes::Body::with_file",
        "leaves the file to hitboxes::Body::change",
    ),
    (
        "game_client::scene::Scene::load",
        "leaves the map to map_build",
    ),
    (
        "game_client::sky::Backdrop::for_map",
        "takes a map that was checked, and leaves its picture to content",
    ),
    (
        "game_client::sounds::Sounds::follow",
        "takes a map that was checked, and only looks where its shapes are",
    ),
    (
        "game_client::turning::Turning::follow",
        "takes a map that was checked, and the target client has packets for it",
    ),
    (
        "game_server::create_entities",
        "leaves the entities to world::World::create_from_map",
    ),
    (
        "game_server::lamps::Switches::new",
        "takes a map that was checked, and only looks for its entities",
    ),
    ("game_shared::checksum", "adds up bytes, whatever they mean"),
    (
        "isotope_editor::answer",
        "leaves standard input to commands::parse",
    ),
    (
        "isotope_editor::command_line::parse",
        "leaves standard input to commands::parse",
    ),
    (
        "isotope_editor::command_line::read_input",
        "leaves the text to commands::parse",
    ),
    (
        "game_start::saver::Saver::finish",
        "only hears what became of saved games",
    ),
    (
        "game_start::shell::Shell::start_saved",
        "leaves the file to saves and the state to game_server",
    ),
    (
        "game_start::local_server",
        "leaves the map to game_server and physics_classic",
    ),
    (
        "isotope_editor::installs::hidden_texture",
        "only asks which files are there",
    ),
    (
        "isotope_editor::library::exists",
        "only asks which files are there",
    ),
    (
        "isotope_editor::names::in_animations",
        "leaves the file to animations::AnimationSet::change",
    ),
    (
        "isotope_editor::names::in_map",
        "leaves the map to map_text",
    ),
    (
        "isotope_editor::command_line::end_with_input",
        "only waits for the end of the input",
    ),
    (
        "isotope_editor::together::Together::start",
        "waits for a thread of ours",
    ),
    (
        "isotope_editor::trial::Trial::start",
        "reads what this same program wrote",
    ),
    (
        "isotope_editor::trial::Trial::end",
        "reads what this same program wrote",
    ),
    (
        "isotope_editor::trial::read",
        "reads what this same program wrote",
    ),
    ("mcp::Timed::read", "copies bytes as they are"),
    ("mcp::Timed::write", "copies bytes as they are"),
    ("mcp::client::Patient::read", "copies bytes as they are"),
    (
        "net_memory::Endpoint::receive",
        "copies packets as they are",
    ),
    ("net_memory::Endpoint::send", "copies packets as they are"),
    (
        "net_memory::Network::send_from",
        "copies packets as they are",
    ),
    (
        "editor_api::map_scripts::map_scripts",
        "compares the types in a map that map_text::parse accepted",
    ),
    (
        "isotope_editor::alter::change_things",
        "leaves the map to map_text::parse, and its changes to shape_tools::change, shape_tools::alter and map_text::with_value",
    ),
    (
        "project_texts::explorer::file_menu",
        "only takes the version of a file that the window has read",
    ),
    (
        "isotope_editor::offers::Repository::read",
        "passes on what `git::answers` and `packages` read, which have targets",
    ),
    (
        "isotope_editor::offers::Shelf::find",
        "passes files on to `packages::Package`, which has a target",
    ),
    (
        "isotope_editor::used_files::used_files",
        "compares the names in a map that content::parse accepted with words of scripts",
    ),
    (
        "isotope_editor::scripts::read_map",
        "leaves the map to content::parse",
    ),
    (
        "isotope_editor::things::Opened::new",
        "leaves the map to content::parse",
    ),
    (
        "isotope_editor::window::entities::bounds_on",
        "takes a checked map, and only looks for a line",
    ),
    (
        "editor_api::marks::Mark::edges",
        "takes a checked map, and draws lines around its things",
    ),
    (
        "isotope_editor::window::path_rows::length",
        "takes a checked map, and only looks for a line",
    ),
    (
        "shape_tools::surface_under",
        "leaves the map to shape_tools::aim::hits_with_models",
    ),
    (
        "isotope_editor::window::light::with",
        "leaves the line to map_text::with_option, and takes a checked map",
    ),
    (
        "isotope_editor::window::properties::Properties::drafts",
        "leaves the lines to map_text::with_value and map_text::with_side",
    ),
    (
        "isotope_editor::window::sheet::changed",
        "leaves the line to map_text::with_value and map_text::with_side",
    ),
    (
        "project::history::Workspace::read_file",
        "copies files as they are",
    ),
    (
        "project_texts::editor::TextEditor::of_package",
        "shows a text that the project has read",
    ),
    (
        "shape_tools::change::things",
        "leaves the lines to shape_tools::ShapeLine",
    ),
    (
        "shape_tools::pull::Pull::draw",
        "draws lines around a checked map, and changes nothing",
    ),
    (
        "shape_tools::hold::owners",
        "takes a checked map, and only looks for lines",
    ),
    (
        "project::open_from",
        "leaves the settings to project::settings::parse",
    ),
    (
        "programs::marker::open",
        "reads 24 bytes of the running program's own file, and its tests damage them",
    ),
    ("project::Project::read_map", "leaves the map to map_text"),
    (
        "project::Project::read_own",
        "leaves the file to whoever asks for it",
    ),
    ("project::settings::line_at", "counts lines"),
    (
        "project::Project::read_folder",
        "leaves the files to game_scripts::register",
    ),
    (
        "assets::source::Sources::real_name",
        "only looks whether there is a file",
    ),
    (
        "project::Project::package_of",
        "only looks whether there is a file",
    ),
    (
        "packages::installed::use_together",
        "only looks whether there is a file",
    ),
    (
        "project::read_settings_file",
        "leaves the settings to project::settings::parse",
    ),
    ("packages::read", "copies files as they are"),
    (
        "packages::change::Change::check",
        "takes a package that was checked, and adds up its bytes",
    ),
    (
        "packages::installed::Locked::new",
        "adds up bytes, whatever they mean",
    ),
    (
        "packages::build::build",
        "copies files as they are, and leaves the settings to project::settings::parse",
    ),
    (
        "map_build::file::light",
        "leaves the map to map_build::build, and what is kept to Level::decode",
    ),
    (
        "net_api::slow::Endpoint::receive",
        "copies packets as they are",
    ),
    (
        "net_api::slow::Endpoint::send",
        "copies packets as they are",
    ),
    ("net_udp::Udp::send", "sends our own packets"),
    ("net_noise::channel::Channel::seal", "sends our own packets"),
    ("net_noise::guest::Guest::send", "sends our own packets"),
    ("net_noise::host::Host::send", "sends our own packets"),
    (
        "net_noise::host::Host::tell_about",
        "keeps what our own server says",
    ),
    ("net_api::ask::answer", "puts our own packets together"),
    ("net_noise::keys::ServerKey::create", "reads our own file"),
    (
        "net_noise::keys::read",
        "reads our own files, up to a fixed size",
    ),
    (
        "net_noise::keys::fingerprint",
        "adds up bytes, whatever they mean",
    ),
    (
        "benchmarks::work::encryption",
        "leaves packets to net_noise::Host and Guest",
    ),
];

/// Types that hold outside data.
const DATA: &[&str] = &["Read", "BufRead", "Map", "MapEntity", "Call"];
/// Functions that fetch it.
const FETCH: &[&str] = &[
    "read",
    "read_to_end",
    "read_to_string",
    "recv",
    "recv_from",
    "receive",
    "from_slice",
    "from_str",
    "from_reader",
    "stdin",
];

struct Finder {
    path: Vec<String>,
    found: BTreeSet<String>,
}

impl Finder {
    fn check(&mut self, public: bool, signature: &syn::Signature, body: Option<&syn::Block>) {
        let mut outside = Outside(false);
        if public {
            signature
                .inputs
                .iter()
                .for_each(|i| outside.visit_fn_arg(i));
            outside.visit_generics(&signature.generics);
        }
        if let Some(body) = body {
            Fetches(&mut outside.0).visit_block(body);
        }
        if outside.0 {
            let path = self.path.join("::");
            self.found.insert(format!("{path}::{}", signature.ident));
        }
    }

    fn inside(&mut self, name: String, visit: impl FnOnce(&mut Self)) {
        self.path.push(name);
        visit(self);
        self.path.pop();
    }
}

fn is_test(attributes: &[syn::Attribute]) -> bool {
    let is_test = |a: &syn::Attribute| {
        a.path().is_ident("cfg")
            && a.parse_args::<syn::Ident>()
                .is_ok_and(|condition| condition == "test")
    };
    attributes.iter().any(is_test)
}

fn is_public(visibility: &syn::Visibility) -> bool {
    matches!(visibility, syn::Visibility::Public(_))
}

impl<'a> Visit<'a> for Finder {
    fn visit_item_mod(&mut self, item: &'a syn::ItemMod) {
        if !is_test(&item.attrs) {
            self.inside(item.ident.to_string(), |s| visit::visit_item_mod(s, item));
        }
    }

    fn visit_item_fn(&mut self, item: &'a syn::ItemFn) {
        self.check(is_public(&item.vis), &item.sig, Some(&item.block));
    }

    fn visit_item_impl(&mut self, item: &'a syn::ItemImpl) {
        let syn::Type::Path(own) = &*item.self_ty else {
            return;
        };
        let name = own.path.segments.last().unwrap().ident.to_string();
        self.inside(name, |s| {
            for inner in &item.items {
                if let syn::ImplItem::Fn(f) = inner {
                    let public = is_public(&f.vis) || item.trait_.is_some();
                    s.check(public, &f.sig, Some(&f.block));
                }
            }
        });
    }
}

/// Whether a signature takes outside data.
struct Outside(bool);

impl<'a> Visit<'a> for Outside {
    fn visit_type_slice(&mut self, slice: &'a syn::TypeSlice) {
        if let syn::Type::Path(element) = &*slice.elem {
            self.0 |= element.path.is_ident("u8");
        }
        visit::visit_type_slice(self, slice);
    }

    fn visit_path_segment(&mut self, segment: &'a syn::PathSegment) {
        // `Map<String, Value>` is a JSON object that something else has read.
        let other_map = segment.ident == "Map" && !segment.arguments.is_none();
        self.0 |= !other_map && DATA.iter().any(|name| segment.ident == name);
        visit::visit_path_segment(self, segment);
    }
}

/// Whether a body fetches outside data.
struct Fetches<'b>(&'b mut bool);

impl<'a> Visit<'a> for Fetches<'_> {
    fn visit_expr_call(&mut self, call: &'a syn::ExprCall) {
        if let syn::Expr::Path(function) = &*call.func {
            let mut names = function.path.segments.iter().rev().map(|s| &s.ident);
            let name = names.next().unwrap();
            // Others may well call a function of their own `read`.
            let other_read = name == "read" && names.next().is_none_or(|module| module != "fs");
            *self.0 |= !other_read && FETCH.iter().any(|f| name == f);
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'a syn::ExprMethodCall) {
        // The function that `self.receive()` calls is found by itself.
        let own = matches!(&*call.receiver, syn::Expr::Path(p) if p.path.is_ident("self"));
        *self.0 |= !own && FETCH.iter().any(|f| call.method == f);
        visit::visit_expr_method_call(self, call);
    }
}

fn find(source: &str, module: Vec<String>) -> BTreeSet<String> {
    let mut finder = Finder {
        path: module,
        found: BTreeSet::new(),
    };
    finder.visit_file(&syn::parse_file(source).unwrap());
    finder.found
}

fn source_files(directory: &Path, module: &[String]) -> Vec<(PathBuf, Vec<String>)> {
    let mut files = Vec::new();
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        let mut module = module.to_vec();
        let name = path.file_stem().unwrap().to_str().unwrap();
        if !["lib", "main", "mod"].contains(&name) {
            module.push(name.into());
        }
        if path.is_dir() {
            files.extend(source_files(&path, &module));
        } else if path.extension().is_some_and(|e| e == "rs") {
            files.push((path, module));
        }
    }
    files
}

#[test]
fn every_reader_has_a_fuzz_target() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut found = BTreeSet::new();
    for entry in fs::read_dir(crates).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        if name == "fuzz" || !entry.path().join("src").is_dir() {
            continue;
        }
        for (path, module) in source_files(&entry.path().join("src"), &[name]) {
            found.extend(find(&fs::read_to_string(path).unwrap(), module));
        }
    }
    let fuzzed = fuzz::TARGETS.iter().flat_map(|t| t.readers.iter().copied());
    let known: BTreeSet<String> = fuzzed
        .chain(NOT_READERS.iter().map(|(name, _)| *name))
        .map(String::from)
        .collect();
    let missing: Vec<_> = found.difference(&known).collect();
    assert!(
        missing.is_empty(),
        "these read outside data without a fuzz target (docs/fuzzing.md): {missing:#?}"
    );
    let gone: Vec<_> = known.difference(&found).collect();
    assert!(gone.is_empty(), "these no longer exist: {gone:#?}");
}

#[test]
fn readers_are_recognised() {
    let source = "
        pub fn bytes(a: &[u8]) {}
        pub fn any(a: impl std::io::Read) {}
        pub fn bounded<R: Read>(a: R) {}
        pub fn map(a: &map_api::Map) {}
        pub fn object(a: &Map<String, Value>) { schema::read(a) }
        fn fetches() { let a = std::fs::read(name); }
        pub fn numbers(a: &[u32]) {}
        fn private(a: &[u8]) {}
        impl Transport for Udp { fn receive(&mut self, a: &mut [u8]) {} }
        impl Udp { fn private(&self, a: &[u8]) {} fn polls(&self) { self.0.recv_from(b) }
            fn calls(&self) { self.polls(); self.receive(b) } }
        mod inner { pub fn bytes(a: &[u8]) {} }
        #[cfg(test)] mod tests { pub fn bytes(a: &[u8]) {} }";
    let found = find(source, vec!["x".into()]);
    let expected = [
        "x::Udp::polls",
        "x::Udp::receive",
        "x::any",
        "x::bounded",
        "x::bytes",
        "x::fetches",
        "x::inner::bytes",
        "x::map",
    ];
    assert_eq!(found, expected.map(String::from).into());
}
