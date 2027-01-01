// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The menus of the game on the screen, and what they need of the client.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use assets::{Assets, Error, Material, Texture};
use content::Found;
use controls::PlayerControls;
use menus::{Action, Button, Context, Did, Heard, Menus, Picture, Save, Server, Setting, State};
use platform_api::{Event, Key};
use project::ShortName;
use render_api::{Image, RenderError, Renderer, TextureData, TextureId, Wrap};
use requests::Request;
use settings::Settings;
use texts::{Text, Translation};
use ui::{Rect, Ui};
use world::ListedPlayer;

use crate::loading::MAX_TEXTURE_BYTES;
use crate::{LoadMenus, keys, views};

/// How long a message stays.
const MESSAGE_TIME: Duration = Duration::from_secs(6);
/// Characters of a message.
pub(crate) const MAX_MESSAGE: usize = 300;
/// Nobody does more between two frames.
const MAX_EARLY: usize = 64;

pub struct Screens {
    load: LoadMenus,
    menus: Menus,
    saves: Vec<Save>,
    servers: Vec<Server>,
    /// For the saved games with these names, until there is a renderer.
    new_pictures: Vec<(ShortName, Image)>,
    old_pictures: Vec<TextureId>,
    pictures: BTreeMap<String, Shown>,
    /// The action that gets the next key.
    waiting: Option<ShortName>,
    /// What came before the menu on top was drawn, so that nothing knew yet what it
    /// meant.
    early: Vec<Event>,
    message: Option<Message>,
}

/// A file in the folder `textures`, or one of the engine's own.
struct Shown {
    file: Found<Texture>,
    texture: TextureId,
}

struct Message {
    text: Text,
    /// `None` until it was on the screen.
    end: Option<Duration>,
}

/// What menus show of the client.
pub struct Known<'a> {
    pub state: State,
    pub loading: f32,
    pub settings: &'a Settings,
    pub controls: &'a PlayerControls,
    pub translation: &'a Translation,
    /// See [`Session::players`](crate::session::Session::players).
    pub players: &'a [ListedPlayer],
    /// See [`Session::heard`](crate::session::Session::heard).
    pub heard: Heard<'a>,
}

impl Screens {
    pub fn new(load: LoadMenus) -> Self {
        Self {
            menus: Menus::new(load()),
            load,
            saves: Vec::new(),
            servers: Vec::new(),
            new_pictures: Vec::new(),
            old_pictures: Vec::new(),
            pictures: BTreeMap::new(),
            waiting: None,
            early: Vec::new(),
            message: None,
        }
    }

    pub fn menus(&self) -> &Menus {
        &self.menus
    }

    /// See [`Menus::buttons`].
    pub fn buttons(&self, known: Known) -> Vec<Button> {
        self.menus.buttons(&View {
            known,
            waiting: self.waiting.as_deref(),
            saves: &self.saves,
            servers: &self.servers,
            pictures: &self.pictures,
        })
    }

    /// While none is open, their files can change.
    fn read_again(&mut self) {
        if !self.menus.is_open() {
            self.menus.replace((self.load)());
        }
    }

    /// See [`Menus::show_only`].
    pub fn show_only(&mut self, name: Option<&ShortName>, stays: bool) -> bool {
        if name.is_some() {
            self.read_again();
        }
        self.menus.show_only(name.map(|name| &**name), stays)
    }

    /// See [`Menus::handle`].
    pub fn handle(&mut self, request: &Request) -> bool {
        if matches!(request, Request::Open(_)) {
            self.read_again();
        }
        self.menus.handle(request)
    }

    /// A menu opened or the last one closed: what was held down before means nothing now.
    pub fn start_anew(&mut self, ui: &mut Ui) {
        ui.event(&Event::FocusLost);
        self.waiting = None;
        if !self.menus.is_open() {
            self.early.clear();
        }
    }

    /// The action that gets the next key.
    pub fn waiting(&self) -> Option<&ShortName> {
        self.waiting.as_ref()
    }

    pub fn wait_for_key(&mut self, ui: &mut Ui, action: ShortName) {
        // What is held now is let go without `ui` noticing.
        ui.event(&Event::FocusLost);
        self.waiting = Some(action);
    }

    /// Takes an event while a menu is open. Returns the action that gets a key, if this
    /// was what the person had to press for it.
    pub fn event(&mut self, ui: &mut Ui, event: &Event) -> Option<(ShortName, controls::Key)> {
        let escape = Event::Key {
            key: Key::Escape,
            pressed: true,
        };
        if self.waiting.is_some() {
            if [escape, Event::FocusLost].contains(event) {
                self.waiting = None;
                return None;
            }
            let key = keys::pressed_key(event)?;
            return Some((self.waiting.take()?, key));
        }
        if !self.menus.is_new() {
            ui.event(event);
        } else if self.early.len() < MAX_EARLY {
            self.early.push(*event);
        }
        None
    }

    pub fn tell(&mut self, text: Text) {
        self.message = Some(Message { text, end: None });
    }

    /// Someone pressed something, so they have seen the message.
    pub fn hide_message(&mut self) {
        self.message.take_if(|message| message.end.is_some());
    }

    pub fn set_saves(&mut self, saves: Vec<Save>) {
        let old = std::mem::replace(&mut self.saves, saves).into_iter();
        let old = old.filter_map(|save| save.picture);
        self.old_pictures.extend(old.map(|picture| picture.texture));
        self.new_pictures.clear();
    }

    pub fn set_servers(&mut self, servers: Vec<Server>) {
        self.servers = servers;
    }

    pub fn set_save_picture(&mut self, save: ShortName, picture: Image) {
        self.new_pictures.push((save, picture));
    }

    /// Draws the menu on top and the message, and returns what the person did.
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        screen: Rect,
        renderer: &mut dyn Renderer,
        assets: &Assets,
        known: Known,
        now: Duration,
    ) -> Result<Vec<Did>, RenderError> {
        let _time = measurements::time("menus");
        self.follow_pictures(renderer, assets)?;
        self.follow_saves(renderer);
        let view = View {
            known,
            waiting: self.waiting.as_deref(),
            saves: &self.saves,
            servers: &self.servers,
            pictures: &self.pictures,
        };
        let did = self.menus.draw(ui, screen, &view);
        if let Some(Message { text, end }) = &mut self.message {
            // It can name something that a stranger wrote.
            let text = text.translated(&|text| view.translate(text).into());
            let text = ui::untrusted(&text, MAX_MESSAGE);
            views::message(ui, screen, &text);
            let end = *end.get_or_insert(now + MESSAGE_TIME);
            if now >= end {
                self.message = None;
            }
        }
        Ok(did)
    }

    /// After a whole frame: now it is known what the early events are for.
    pub fn end_frame(&mut self, ui: &mut Ui) {
        if !self.menus.is_new() {
            self.early.drain(..).for_each(|event| ui.event(&event));
        }
    }

    /// Keeps the pictures of the open menus, and only those.
    fn follow_pictures(
        &mut self,
        renderer: &mut dyn Renderer,
        assets: &Assets,
    ) -> Result<(), RenderError> {
        let wanted: BTreeSet<&str> = self.menus.pictures().collect();
        for (_, old) in self
            .pictures
            .extract_if(.., |name, _| !wanted.contains(&**name))
        {
            renderer.destroy_texture(old.texture);
        }
        for shown in self.pictures.values_mut() {
            if shown.file.refresh() {
                let new = create_texture(renderer, shown.file.get())?;
                renderer.destroy_texture(std::mem::replace(&mut shown.texture, new));
            }
        }
        let bytes = |shown: &Shown| shown.file.get().rgba.len();
        let mut all: usize = self.pictures.values().map(bytes).sum();
        for name in wanted {
            if self.pictures.contains_key(name) || all > MAX_TEXTURE_BYTES {
                continue;
            }
            let file = content::texture(assets, &Material::plain(name));
            let texture = create_texture(renderer, file.get())?;
            let shown = Shown { file, texture };
            all += bytes(&shown);
            self.pictures.insert(name.into(), shown);
        }
        Ok(())
    }

    fn follow_saves(&mut self, renderer: &mut dyn Renderer) {
        for old in self.old_pictures.drain(..) {
            renderer.destroy_texture(old);
        }
        for (name, image) in self.new_pictures.drain(..) {
            let Some(save) = self.saves.iter_mut().find(|save| save.name == name) else {
                continue;
            };
            let size = [image.width, image.height];
            let data = TextureData {
                width: image.width,
                height: image.height,
                rgba: &image.rgba,
                wrap: Wrap::Clamp,
                has_smaller: false,
            };
            match renderer.create_texture(&data) {
                Ok(texture) => {
                    let old = save.picture.replace(Picture { texture, size });
                    if let Some(old) = old {
                        renderer.destroy_texture(old.texture);
                    }
                }
                Err(error) => tracing::warn!(save = &*name, %error, "no picture of a saved game"),
            }
        }
    }
}

fn create_texture(
    renderer: &mut dyn Renderer,
    texture: &Texture,
) -> Result<TextureId, RenderError> {
    renderer.create_texture(&TextureData {
        width: texture.width,
        height: texture.height,
        rgba: &texture.rgba,
        wrap: Wrap::Clamp,
        has_smaller: true,
    })
}

struct View<'a> {
    known: Known<'a>,
    waiting: Option<&'a str>,
    saves: &'a [Save],
    servers: &'a [Server],
    pictures: &'a BTreeMap<String, Shown>,
}

impl Context for View<'_> {
    fn state(&self) -> State {
        self.known.state
    }

    fn setting(&self, name: &str) -> Option<Setting> {
        self.known.settings.get(name)
    }

    fn is_trying_settings(&self) -> bool {
        self.known.settings.trial().is_some()
    }

    fn action(&self, name: &str) -> Option<Action> {
        let name = ShortName::new(name)?;
        let action = self.known.controls.now().get(&name)?;
        let keys = action.keys.iter().map(|key| self.translate(key.name()));
        let keys: Vec<_> = keys.collect();
        Some(Action {
            label: action.label.clone(),
            key: keys.join(", "),
        })
    }

    fn players(&self) -> &[ListedPlayer] {
        self.known.players
    }

    fn heard(&self) -> Heard<'_> {
        self.known.heard
    }

    fn waiting_action(&self) -> Option<&str> {
        self.waiting
    }

    fn saves(&self) -> &[Save] {
        self.saves
    }

    fn servers(&self) -> &[Server] {
        self.servers
    }

    fn loading(&self) -> f32 {
        self.known.loading
    }

    fn picture(&self, name: &str) -> Option<Picture> {
        let shown = self.pictures.get(name)?;
        if matches!(shown.file.problem(), Some((_, Error::Missing))) {
            return None;
        }
        let texture = shown.file.get();
        Some(Picture {
            texture: shown.texture,
            size: [texture.width, texture.height],
        })
    }

    fn translate<'a>(&'a self, text: &'a str) -> Cow<'a, str> {
        self.known.translation.translate(text)
    }
}
