// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

mod agents;
mod assets;
mod colors;
mod commands;
mod controls;
mod conversations;
mod encryption;
mod entities;
mod game_settings;
mod git;
mod interface;
mod known_servers;
mod map_changes;
mod maps;
mod menus;
mod models;
mod packages;
mod packets;
mod programs;
mod questions;
mod recordings;
mod restricted_scripts;
mod saves;
mod scripts;
mod settings;
mod sounds;
mod texts;

use crate::Target;

pub static TARGETS: &[Target] = &[
    maps::TEXT,
    maps::SHAPE_LINE,
    maps::GROUP,
    map_changes::CHANGES,
    maps::BUILD,
    maps::VISIBILITY,
    maps::LEVEL,
    maps::PHYSICS,
    maps::TUMBLING,
    entities::ENTITIES,
    saves::WORLD,
    saves::SERVER,
    saves::FILE,
    recordings::RECORDING,
    assets::PNG,
    assets::JPEG,
    assets::TEXTURE,
    assets::MATERIAL_FILE,
    assets::MATERIAL,
    assets::SURFACE_FILE,
    assets::SURFACE,
    assets::ENGINE_FILE,
    assets::NAME,
    models::GLTF,
    models::GLTF_DESCRIPTION,
    models::MODEL,
    models::LIGHTER,
    models::OUTLINE,
    models::HITBOXES,
    models::ANIMATIONS,
    models::ITEM,
    sounds::WAV,
    sounds::SOUND,
    sounds::MUSIC,
    interface::FONT,
    interface::PLAYER_TEXT,
    menus::MENU,
    controls::CONTROLS,
    commands::INPUT,
    agents::HTTP,
    agents::MESSAGE,
    agents::LINES,
    agents::ANSWER,
    agents::AGENT_NAME,
    settings::SETTINGS,
    known_servers::KNOWN_SERVERS,
    game_settings::GAME_SETTINGS,
    texts::TRANSLATION,
    scripts::SCRIPT,
    scripts::ENTITY_TYPE,
    colors::COLORS,
    git::ANSWERS,
    packages::PACKAGE,
    packages::CONTENT,
    packages::DOWNLOAD,
    programs::PROGRAM,
    scripts::VIEW,
    scripts::ITEM,
    restricted_scripts::ANSWER,
    packets::TO_SERVER,
    packets::TO_CLIENT,
    packets::UDP,
    encryption::NOISE,
    questions::QUESTIONS,
    questions::ABOUT,
    conversations::SERVER,
    conversations::CLIENT,
    conversations::DOWNLOAD,
];
