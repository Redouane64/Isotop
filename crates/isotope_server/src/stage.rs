// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Loads the maps that the server plays, one after another.

use crate::MODULES;
use assets::Assets;
use content::{LiveScripts, Loaded, Maps, ScriptWatch};
use game_server::{About, Config, Server, SetupError};
use item_scripts::ItemScripts;
use map_api::Map;
use map_visibility::Visibility;
use net_api::Transport;
use script_api::Languages;
use std::collections::BTreeMap;
use std::error::Error;
use std::path::PathBuf;
use std::time::Instant;
use world::{EntityTypes, Value};

/// What all maps share.
pub struct Stage {
    pub maps: Maps,
    pub physics: physics_api::Backend,
    /// Lets players fall, if the program has that.
    pub rigid: Option<rigid_api::Backend>,
    pub format: map_api::Format,
    pub assets: Assets,
    /// How far the camera of a player can be from their eyes, in metres. Infinite if
    /// nobody knows, and then nobody is hidden.
    pub reach: f32,
    pub players: usize,
    /// Whether scripts that change are taken over.
    pub is_live: bool,
    /// Where each map that is played gets a file with all that happened.
    pub recording: Option<Recording>,
}

/// What to record.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    pub folder: PathBuf,
    /// Whether the names of players and what they write belong to it.
    pub has_texts: bool,
}

/// The part of a map that takes longest to prepare. It can be done while a game goes on.
pub struct Ground {
    name: String,
    loaded: Loaded,
    visibility: Option<Visibility>,
}

/// A map that is ready to be played, with its scripts.
pub struct Scene {
    name: String,
    loaded: Loaded,
    entity_types: EntityTypes,
    scripts: Option<LiveScripts>,
    look: Look,
}

/// What a server gets once it has the map.
struct Look {
    visibility: Option<Visibility>,
    item_scripts: ItemScripts,
    actions: Vec<String>,
    /// See [`Maps::rules_checksum`]. Only for a recording.
    rules: u64,
}

impl Stage {
    /// Prepares a map. Its scripts come later, with [`finish`](Self::finish).
    pub fn load(&self, name: &str) -> Result<Ground, project::Error> {
        let (format, physics) = (self.format, self.physics);
        let loaded = self.maps.load(format, physics, &self.assets, name)?;
        let hides = self.reach.is_finite();
        let visibility = hides.then(|| find_visibility(&loaded.map, &self.assets));
        Ok(Ground {
            name: name.into(),
            loaded,
            visibility,
        })
    }

    /// Reads the scripts, and changes nothing if it fails.
    pub fn finish(&self, ground: Ground) -> Result<Scene, Box<dyn Error>> {
        let Ground {
            name,
            loaded,
            visibility,
        } = ground;
        // Each map has its own types and languages.
        let mut registry = modules::assemble(MODULES)?;
        let (_, controls, _) = controls::load(self.maps.project.as_ref(), Some(&name));
        let actions: Vec<_> = controls.own().map(|name| name.to_string()).collect();
        let languages = registry.slot::<Languages>();
        let (item_scripts, _) = self.maps.item_scripts(languages, &actions);
        let watch = self.maps.project.as_ref().filter(|_| self.is_live);
        let watch = watch.map(ScriptWatch::start).transpose()?;
        let types = registry.take().unwrap_or_default();
        let languages = registry.take().unwrap_or_default();
        let (entity_types, scripts) = self.maps.with_live_scripts(types, languages, watch);
        let rules = match self.recording {
            Some(_) => self.maps.rules_checksum(&actions),
            None => 0,
        };
        Ok(Scene {
            name,
            loaded,
            entity_types,
            scripts,
            look: Look {
                visibility,
                item_scripts,
                actions,
                rules,
            },
        })
    }

    /// Starts a server with this map.
    pub fn open(
        &self,
        scene: Scene,
        transport: Box<dyn Transport>,
    ) -> Result<(Server, Option<LiveScripts>), Box<dyn Error>> {
        let config = self.config(scene.name, &scene.loaded, scene.entity_types);
        let mut server = Server::new(transport, self.physics, config)?;
        let rules = scene.look.rules;
        self.dress(&mut server, &scene.loaded.map, scene.look);
        self.record(&mut server, rules)?;
        Ok((server, scene.scripts))
    }

    /// Goes on with this map, and with these values of scripts instead of those that are kept
    /// now. If it fails, the game goes on as it was.
    pub fn change(
        &self,
        server: &mut Server,
        scene: Scene,
        kept: Option<BTreeMap<String, Value>>,
    ) -> Result<Option<LiveScripts>, SetupError> {
        let config = self.config(scene.name, &scene.loaded, scene.entity_types);
        server.change_map_keeping(self.physics, config, kept)?;
        let rules = scene.look.rules;
        self.dress(server, &scene.loaded.map, scene.look);
        if let Err(error) = self.record(server, rules) {
            tracing::warn!(%error, "this map goes on without a recording");
        }
        Ok(scene.scripts)
    }

    fn record(&self, server: &mut Server, content: u64) -> Result<(), Box<dyn Error>> {
        let Some(Recording { folder, has_texts }) = &self.recording else {
            return Ok(());
        };
        let has_talk = *has_texts;
        server.record_in(folder, About { content, has_talk })?;
        Ok(())
    }

    fn config<'a>(
        &self,
        map_name: String,
        loaded: &'a Loaded,
        entity_types: EntityTypes,
    ) -> Config<'a> {
        Config {
            map: &loaded.map,
            map_name,
            map_checksum: loaded.checksum,
            max_players: self.players,
            entity_types,
        }
    }

    fn dress(&self, server: &mut Server, map: &Map, look: Look) {
        if let Some(rigid) = self.rigid {
            server.let_fall(rigid, map);
        }
        if let Some(visibility) = look.visibility {
            server.hide_unseen(visibility, self.reach);
        }
        server.follow_player(hitboxes::Player::follow(&self.assets));
        server.set_item_scripts(look.item_scripts);
        server.set_actions(look.actions);
    }
}

/// What can be seen from where. This can take many seconds on a large map.
fn find_visibility(map: &Map, assets: &Assets) -> Visibility {
    let start = Instant::now();
    let materials = map.textures.iter();
    let materials = materials.map(|name| content::material(assets, name));
    // With a broken file, nobody knows. Then it must not hide anyone.
    let see_through = materials.map(|m| m.problem().is_some() || m.get().is_see_through());
    let see_through: Vec<bool> = see_through.collect();
    let visibility = Visibility::new(map, &see_through);
    tracing::info!(took = ?start.elapsed(), "ready to hide players behind walls");
    visibility
}
