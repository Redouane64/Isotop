// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The player's side of the game: input, the connection to a server, and the
//! picture. One window can play one game after another. It only knows interfaces; the
//! program hands it the modules.

mod air;
mod arms;
mod cameras;
mod choices;
pub mod effects;
mod fire;
pub mod flights;
mod glide;
pub mod hands;
pub mod item_file;
mod keys;
pub mod loading;
pub mod model;
pub mod movers;
mod news;
pub mod outlines;
pub mod pieces;
pub mod scene;
pub mod session;
mod shapes;
mod sky;
mod sounds;
pub mod view;
pub mod views;
mod water;

use animations::Look;
use assets::Assets;
use audio_api::{Audio, MusicFormats};
use camera_api::{Aim, Cameras, Placement, Player};
use cameras::Chosen;
use choices::Choices;
use content::Found;
use controls::{Does, PlayerControls, Refused};
use effects::Effects;
use flights::Shown;
use glam::{Vec3, vec2};
use hands::Hands;
use keys::Keys;
use loading::Loading;
use map_api::Map;
use net_api::Transport;
use physics_api::Command;
use pieces::Pieces;
use platform_api::*;
use project::ShortName;
use render_api::{Frame, Image, RenderError, Renderer, Target};
use requests::Request;
use scene::{Figure, Scene};
use session::{Session, SessionError};
use settings::Settings;
use sounds::Sounds;
use std::collections::BTreeMap;
use std::error::Error;
use std::f32::consts::{PI, TAU};
use std::net::SocketAddr;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use ui::{Font, Ui};
use view::View;
use view_scripts::ViewScripts;
use views::DebugView;
use weapons::Weapon;

pub use keys::{OwnActions, pressed_key};
pub use sounds::own_sounds;
pub use views::crosshair;

/// Straight up would leave "forward" undefined.
const MAX_PITCH: f32 = 89.0 * PI / 180.0;
/// Shows or hides the debug view.
const DEBUG_KEY: Key = Key::Function(3);
const RUN: i8 = 127;
const WALK: i8 = 50;

pub type OpenRenderer = Box<dyn Fn(Target) -> Result<Box<dyn Renderer>, RenderError>>;
/// Finds a map by the name a server gives, with its `game_shared::checksum`.
/// Nothing is sent before it returns, so it must not take seconds.
pub type LoadMap = Box<dyn Fn(&str) -> Result<(Map, u64), Box<dyn Error>>>;
/// Something to run along with the client, such as a server for playing alone.
pub type Companion = Box<dyn FnMut(Duration)>;
/// Loads the scripts that run in this client while a map is open, by the name a server
/// gives. The connection waits meanwhile, so it must not take many seconds.
pub type LoadViewScripts = Box<dyn Fn(&str) -> ViewScripts>;
/// Loads the keys for a map, by the name a server gives, or those for all maps.
pub type LoadControls = Box<dyn Fn(Option<&str>) -> PlayerControls>;

/// What stays the same from one game to the next.
pub struct Config {
    /// What the window is called.
    pub title: String,
    pub physics: physics_api::Backend,
    pub load_map: LoadMap,
    /// The materials and textures of maps, the font and the sounds.
    pub assets: Assets,
    pub open_renderer: OpenRenderer,
    pub audio: Box<dyn Audio>,
    /// The types of files that music can have.
    pub music: MusicFormats,
    pub settings: Settings,
    pub load_view_scripts: LoadViewScripts,
    pub load_controls: LoadControls,
    /// Those that the player can choose from. The first game starts with the first.
    pub cameras: Cameras,
}

/// To the server of a game to join.
pub struct Connection {
    pub transport: Box<dyn Transport>,
    pub server: SocketAddr,
    pub companion: Option<Companion>,
    /// Those of the project, by name. The player hears their own weapon at once if it is
    /// among them, and otherwise when the server says so.
    pub weapons: BTreeMap<String, Weapon>,
}

/// Everything that ends with a game.
struct Present {
    session: Session,
    companion: Option<Companion>,
    /// The time of the last frame, and for how long the game has stood still.
    last_frame: Duration,
    stood_still: Duration,
    view_scripts: ViewScripts,
    loading: Option<Loading>,
    scene: Option<Scene>,
    pieces: Pieces,
    flights: Shown,
    effects: Effects,
    hands: Hands,
}

impl Present {
    /// The time in the game. It stands still while the map is loading, if the server is
    /// inside this program: the world then waits for whoever plays alone.
    fn time(&mut self, now: Duration) -> Duration {
        if self.companion.is_some() && self.loading.is_some() {
            self.stood_still += now.saturating_sub(self.last_frame);
        }
        self.last_frame = now;
        now.saturating_sub(self.stood_still)
    }
}

pub struct Client {
    title: String,
    physics: physics_api::Backend,
    load_map: Rc<LoadMap>,
    load_view_scripts: LoadViewScripts,
    load_controls: LoadControls,
    game: Option<Present>,
    /// The window has not been told yet that a game began or ended.
    is_new: bool,
    assets: Arc<Assets>,
    open_renderer: OpenRenderer,
    renderer: Option<Box<dyn Renderer>>,
    sounds: Sounds,
    /// Of the picture, in pixels.
    size: [u32; 2],
    ui: Ui,
    font: Found<Font>,
    debug_view: DebugView,
    camera: Chosen,
    keys: Keys,
    looking: bool,
    /// See [`Client::end_on_escape`].
    is_trial: bool,
    chosen: Choices,
    yaw: f32,
    pitch: f32,
}

impl Client {
    /// Without a game, the window stays black until [`Client::join`].
    pub fn new(config: Config) -> Result<Self, Box<dyn Error>> {
        let own_font = (*Font::built_in()).clone();
        let font = Found::new(&config.assets, Font::NAME.into(), Some(own_font));
        let mut ui = Ui::new();
        ui.set_font(font.get().clone());
        let mut sounds = Sounds::new(config.audio, config.music, &config.assets)?;
        let chosen = Choices::new(config.settings, &mut sounds);
        Ok(Self {
            title: config.title,
            physics: config.physics,
            load_map: Rc::new(config.load_map),
            load_view_scripts: config.load_view_scripts,
            keys: Keys::new((config.load_controls)(None)),
            load_controls: config.load_controls,
            game: None,
            is_new: true,
            sounds,
            assets: Arc::new(config.assets),
            open_renderer: config.open_renderer,
            renderer: None,
            size: [1; 2],
            ui,
            font,
            debug_view: DebugView::default(),
            camera: Chosen::new(&config.cameras),
            looking: false,
            is_trial: false,
            chosen,
            yaw: 0.0,
            pitch: 0.0,
        })
    }

    /// Starts to join a game, instead of the present one. What the player holds down and
    /// the camera they chose stay. After an error, the present game goes on.
    ///
    /// Later problems come from [`App::frame`]. If one is a [`SessionError`], only the
    /// game has ended: the client can [`leave`](Self::leave) or join another.
    pub fn join(&mut self, game: Connection) -> Result<(), Box<dyn Error>> {
        let load_map = self.load_map.clone();
        let load_map: LoadMap = Box::new(move |name| load_map(name));
        let mut session = Session::new(game.transport, game.server, self.physics, load_map)?;
        session.set_animations(Look::load(&self.assets).animations);
        session.set_weapons(game.weapons);
        self.end_game();
        self.game = Some(Present {
            session,
            companion: game.companion,
            last_frame: Duration::ZERO,
            stood_still: Duration::ZERO,
            view_scripts: ViewScripts::default(),
            loading: None,
            scene: None,
            pieces: Pieces::default(),
            flights: Shown::default(),
            effects: Effects::default(),
            hands: Hands::default(),
        });
        Ok(())
    }

    /// Ends the present game, if there is one. The window stays.
    pub fn leave(&mut self) {
        self.end_game();
        self.keys.release_all();
        self.keys.controls = (self.load_controls)(None);
        self.looking = false;
    }

    /// Tells the server that the player leaves, and stores their settings. What they saw
    /// last stays known.
    fn say_goodbye(&mut self) {
        // Not every system lets a program end by itself after this.
        self.chosen.settings.save();
        if let Some(game) = &mut self.game {
            game.session.leave();
        }
    }

    fn end_game(&mut self) {
        let Some(mut game) = self.game.take() else {
            return;
        };
        game.session.leave();
        if let (Some(scene), Some(renderer)) = (game.scene, &mut self.renderer) {
            scene.destroy(renderer.as_mut());
        }
        self.sounds.end_game();
        self.camera.restart();
        self.keys.end_game();
        (self.yaw, self.pitch) = (0.0, 0.0);
        self.is_new = true;
    }

    /// For someone who tries out a map: they look around as soon as they see it, and
    /// Escape ends the game once the mouse is free.
    pub fn start_trial(&mut self) {
        self.end_on_escape();
        self.looking = true;
    }

    /// Escape ends the game once the mouse is free.
    pub fn end_on_escape(&mut self) {
        self.is_trial = true;
    }

    /// What the player chose. The next frame applies what changes.
    pub fn settings(&self) -> &Settings {
        &self.chosen.settings
    }

    pub fn settings_mut(&mut self) -> &mut Settings {
        &mut self.chosen.settings
    }

    /// What the window is called.
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn assets(&self) -> &Assets {
        &self.assets
    }

    /// The connection of the present game.
    pub fn session(&self) -> Option<&Session> {
        self.game.as_ref().map(|game| &game.session)
    }

    /// The actions of the present map and their keys. Before the first game and between
    /// two, those for all maps.
    pub fn controls(&self) -> &PlayerControls {
        &self.keys.controls
    }

    /// See [`PlayerControls::change_key`]. [`pressed_key`] says which one a player
    /// presses.
    pub fn change_key(
        &mut self,
        action: &ShortName,
        key: controls::Key,
    ) -> Result<Option<ShortName>, Refused> {
        self.keys.controls.change_key(action, key)
    }

    /// Returns to the keys that the game chose.
    pub fn reset_controls(&mut self) {
        self.keys.controls.reset();
    }

    /// Presses and releases an action, whether or not it has a key. The next command to
    /// the server carries it.
    pub fn press(&mut self, action: &ShortName) -> AppResult<()> {
        if self.game.is_none() {
            return Ok(());
        }
        let does = self.keys.tap(action);
        self.begin(does)
    }

    /// What the player asked for with keys since the last time, for the program to do.
    pub fn take_requests(&mut self) -> Vec<Request> {
        self.keys.take_requests()
    }

    /// What the player does now of the actions that only the game knows.
    pub fn own_actions(&self) -> OwnActions {
        match self.scene() {
            Some(_) => self.keys.own(),
            None => OwnActions::default(),
        }
    }

    /// What the player notices as soon as they press a key.
    fn begin(&mut self, does: Option<Does>) -> AppResult<()> {
        match does.filter(|_| self.scene().is_some()) {
            Some(Does::Use) => self.sounds.use_key()?,
            Some(Does::NextCamera) => self.camera.next(),
            _ => {}
        }
        Ok(())
    }

    /// What the player sees of the map, once it is loaded.
    fn scene(&self) -> Option<&Scene> {
        self.game.as_ref()?.scene.as_ref()
    }

    /// The name of the camera that the player has chosen.
    pub fn camera(&self) -> &'static str {
        self.camera.name()
    }

    /// Where the camera of the last picture was. `None` before the first one.
    pub fn placement(&self) -> Option<&Placement> {
        self.camera.last()
    }

    /// What the player stands on, such as `metal`, for sounds and effects.
    pub fn stands_on(&self) -> Option<&str> {
        let ground = self.session()?.ground()?;
        self.scene()?.made_of(ground)
    }

    /// The last picture, for tests and coding agents.
    pub fn capture(&mut self) -> Option<Result<Image, RenderError>> {
        self.renderer.as_mut().map(|r| r.capture())
    }

    /// Places the camera for this moment. Returns the eyes of this player too,
    /// and how others would see them. `None` until there is something to see.
    fn see(&mut self, now: Duration) -> Option<(Vec3, Placement, Figure)> {
        self.scene()?;
        let session = &self.game.as_ref()?.session;
        let figure = session.own_figure(now, self.yaw)?;
        let player = Player {
            feet: figure.position,
            eye: session.eye(now)?,
            yaw: self.yaw,
            pitch: self.pitch,
        };
        let placement = self.camera.place(&player, session.physics()?, now);
        Some((player.eye, placement, figure))
    }

    fn command(&self) -> Command {
        // Nobody should walk before they can see.
        let on = |does| self.scene().is_some() && self.keys.is_on(does);
        let speed = if on(Does::Walk) { WALK } else { RUN };
        let axis = |plus, minus| (i8::from(on(plus)) - i8::from(on(minus))) * speed;
        let command = Command {
            forward: axis(Does::Forward, Does::Back),
            side: axis(Does::Right, Does::Left),
            yaw: self.yaw,
            pitch: self.pitch,
            jump: on(Does::Jump),
            duck: on(Does::Duck),
            use_key: on(Does::Use),
            fire: on(Does::Fire),
            reload: on(Does::Reload),
        };
        let aims =
            command.use_key || command.fire && self.session().is_some_and(|s| s.weapon().is_some());
        match self.aim().filter(|_| aims) {
            Some(aim) => looking(command, aim.yaw, aim.pitch),
            None => command,
        }
    }

    /// What is under the crosshair, for a camera that is not at the eyes.
    fn aim(&self) -> Option<Aim> {
        let session = self.session()?;
        let eye = session.player()?.eye();
        self.camera.aim(eye, session.physics()?)
    }

    /// Starts to prepare the map once it is known, shows how far that is, and
    /// opens the map when it is done.
    fn load(&mut self, window: &mut dyn Window) -> AppResult<()> {
        let Some(game) = &mut self.game else {
            return Ok(());
        };
        if game.scene.is_none()
            && game.loading.is_none()
            && let (Some((map, [yaw, pitch])), Some(name)) =
                (game.session.map(), game.session.map_name())
        {
            (self.yaw, self.pitch) = (yaw, pitch.clamp(-MAX_PITCH, MAX_PITCH));
            game.view_scripts = (self.load_view_scripts)(name);
            self.keys.controls = (self.load_controls)(Some(name));
            let loading = Loading::start(map.clone(), self.assets.clone());
            game.loading = Some(loading.map_err(|e| SessionError::Loading(e.to_string()))?);
        }
        if let Some(loading) = game.loading.take_if(|loading| loading.is_finished()) {
            let contents = loading.finish().map_err(SessionError::Loading)?;
            if let Some(renderer) = &mut self.renderer {
                game.scene = Some(Scene::new(renderer.as_mut(), contents)?);
            }
            self.look(window, self.looking);
        } else if let Some(percent) = game.loading.as_mut().and_then(Loading::new_percent) {
            window.set_title(&format!("{} - loading {percent}%", self.title));
        }
        Ok(())
    }

    fn look(&mut self, window: &mut dyn Window, looking: bool) {
        self.looking = looking;
        window.capture_mouse(looking);
        let hint = match (looking, self.is_trial) {
            (true, _) => "Esc frees the mouse",
            (false, false) => "click to look around",
            (false, true) => "click to look around, Esc returns to the editor",
        };
        window.set_title(&format!("{} - {hint}", self.title));
    }

    /// Tells the window once when a game begins or ends.
    fn announce(&mut self, window: &mut dyn Window) {
        if !std::mem::take(&mut self.is_new) {
            return;
        }
        if self.game.is_some() {
            window.set_title(&format!("{} - connecting", self.title));
        } else {
            window.capture_mouse(false);
            window.set_title(&self.title);
        }
    }

    /// The picture without a game.
    fn show_nothing(&mut self, window: &dyn Window) -> Result<(), RenderError> {
        let Some(renderer) = &mut self.renderer else {
            return Ok(());
        };
        self.ui
            .begin(self.size, window.scale() * self.chosen.text_size);
        let overlay = self.ui.finish(renderer.as_mut())?;
        renderer.render(&Frame {
            camera: scene::camera(Vec3::ZERO, 0.0, 0.0),
            fog: None,
            area: None,
            clear: [0.0; 3],
            sky: None,
            draws: &[],
            overlay,
        })?;
        renderer.present()
    }
}

/// The same command for a player who looks elsewhere but walks the same way.
fn looking(command: Command, yaw: f32, pitch: f32) -> Command {
    let (sin, cos) = (command.yaw - yaw).sin_cos();
    let way = vec2(command.forward.into(), command.side.into());
    // Diagonally, both can be at their most. No player gets faster by that.
    let way = way.clamp_length_max(RUN.into());
    Command {
        forward: (way.x * cos + way.y * sin).round() as i8,
        side: (way.y * cos - way.x * sin).round() as i8,
        yaw,
        pitch,
        ..command
    }
}

impl App for Client {
    fn start(&mut self, window: &mut dyn Window) -> AppResult<()> {
        let target = window.target();
        self.size = target.size();
        let renderer = (self.open_renderer)(target)?;
        let info = renderer.info();
        tracing::info!(
            renderer = info.backend,
            device = info.device,
            "renderer ready"
        );
        self.renderer = Some(renderer);
        self.announce(window);
        Ok(())
    }

    fn event(&mut self, window: &mut dyn Window, event: Event) -> AppResult<Flow> {
        match event {
            Event::Resized { width, height } => {
                self.size = [width, height];
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(width, height)?;
                }
            }
            Event::Key {
                key: Key::Escape,
                pressed: true,
            } if self.is_trial && !self.looking => {
                self.say_goodbye();
                return Ok(Flow::Exit);
            }
            Event::CloseRequested => {
                self.say_goodbye();
                return Ok(Flow::Exit);
            }
            _ if self.game.is_none() => {}
            Event::Key {
                key: Key::Escape,
                pressed: true,
            } => self.look(window, false),
            Event::Key {
                key: DEBUG_KEY,
                pressed: true,
            } => self.debug_view.is_on = !self.debug_view.is_on,
            Event::MouseButton { pressed: true, .. } if !self.looking => self.look(window, true),
            Event::Key { .. } | Event::MouseButton { .. } | Event::Controller { .. } => {
                match keys::key_of(&event) {
                    Some((key, true)) => {
                        let does = self.keys.press(key);
                        self.begin(does)?;
                    }
                    Some((key, false)) => self.keys.release(key),
                    None => {}
                }
            }
            Event::Scrolled { dy, .. } => {
                if self.looking
                    && let Some(key) = self.keys.turn_wheel(dy)
                {
                    let does = self.keys.press(key);
                    self.keys.release(key);
                    self.begin(does)?;
                }
            }
            Event::PointerMoved { .. } | Event::Typed(_) | Event::Shortcut(_) => {}
            Event::MouseMoved { dx, dy } => {
                if self.looking {
                    // Wrapping keeps the angle precise after many turns.
                    let [turn, tilt] = self.chosen.mouse_speed;
                    self.yaw = (self.yaw - dx * turn).rem_euclid(TAU);
                    self.pitch = (self.pitch - dy * tilt).clamp(-MAX_PITCH, MAX_PITCH);
                }
            }
            Event::FocusLost => {
                self.keys.release_all();
                if self.looking {
                    self.look(window, false);
                }
            }
        }
        Ok(Flow::Continue)
    }

    fn frame(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        self.announce(window);
        self.chosen.apply(window, &mut self.sounds, now);
        let command = self.command();
        let Some(game) = &mut self.game else {
            self.show_nothing(window)?;
            return Ok(Flow::Continue);
        };
        let frame = now;
        let now = game.time(frame);
        if let Some(companion) = &mut game.companion {
            companion(now);
        }
        let last = game.session.last_command();
        game.session.update(now, command)?;
        if game.session.last_command() != last || game.session.is_waiting(now) {
            self.keys.end_taps();
        }
        self.load(window)?;
        let seen = self.see(now);
        let (Some(renderer), Some(game)) = (&mut self.renderer, &mut self.game) else {
            return Ok(Flow::Continue);
        };
        if let Some(scene) = &mut game.scene {
            scene.refresh(renderer.as_mut(), &self.assets)?;
        }
        self.sounds.refresh()?;
        if self.font.refresh() {
            self.ui.set_font(self.font.get().clone());
        }
        let screen = self
            .ui
            .begin(self.size, window.scale() * self.chosen.text_size);
        let posed;
        let (camera, draws) = match (&mut game.scene, seen) {
            (Some(scene), Some((eye, placement, own_figure))) => {
                game.effects.follow(&mut game.session, now);
                game.effects.draw_flash(&mut self.ui, screen, now);
                views::crosshair(&mut self.ui, screen);
                if self.chosen.use_hint
                    && game.session.usable().is_some()
                    && let Some(key) = self.keys.controls.now().key_that(Does::Use)
                {
                    // At once, before the server knows of the key.
                    let is_held = self.keys.is_on(Does::Use);
                    views::use_hint(&mut self.ui, screen, key.name(), is_held);
                }
                let gun = views::loaded_gun(&game.session);
                let taken = gun.map_or(0.0, |gun| views::ammunition(&mut self.ui, screen, &gun));
                views::texts(&mut self.ui, screen, game.session.texts(), taken);
                if game.view_scripts.is_due(now)
                    && let Some(known) = views::known(&game.session)
                {
                    game.view_scripts.run(known, now);
                }
                views::shapes(&mut self.ui, screen, game.view_scripts.shapes());
                game.effects.draw_messages(&mut self.ui, screen, now);
                // The player hears with their own ears, whatever the camera does.
                if let Some(physics) = game.session.physics() {
                    self.sounds.listen(eye, self.yaw, physics, now);
                }
                self.sounds.play_music(&self.assets, game.session.music())?;
                if let Some((map, movers)) = game.session.machines() {
                    self.sounds.follow(game.session.physics(), map, movers)?;
                }
                for sound in game.session.take_sounds() {
                    self.sounds
                        .play(game.session.physics(), &self.assets, &sound)?;
                }
                for name in game.view_scripts.take_sounds() {
                    self.sounds.play_alone(&self.assets, &name)?;
                }
                for (sound, at) in game.session.take_steps(now) {
                    self.sounds
                        .step(game.session.physics(), &self.assets, &sound, at)?;
                }
                let made_of = |texture| scene.made_of(texture);
                for (kind, at) in game.pieces.follow(&mut game.session, now, made_of) {
                    self.sounds.shatter(game.session.physics(), kind, at)?;
                }
                let mut camera = game.effects.camera(eye, &placement, now);
                camera.fov_y = self.chosen.field_of_view;
                let [width, height] = self.size.map(|n| n as f32);
                let view = View::new(&camera, width / height);
                let (mut figures, movers) = (game.session.figures(now), game.session.movers(now));
                let own = std::slice::from_ref(&own_figure);
                scene.load_items(renderer.as_mut(), &self.assets, own)?;
                scene.load_items(renderer.as_mut(), &self.assets, &figures)?;
                game.flights.follow(&game.session, now);
                scene.load_projectiles(renderer.as_mut(), &self.assets, &game.flights)?;
                let item = own_figure.item.as_ref();
                game.hands
                    .follow(item, game.session.armed(), self.yaw, self.pitch, now);
                let held = scene.held_draws(&game.hands, &own_figure, eye, &placement, &camera);
                figures.extend(placement.shows_player.then_some(own_figure));
                let scene = &*scene;
                posed = scene.pose(&figures);
                let mut draws = scene.draws(Some(&view), &posed, &movers, now);
                draws.extend(held);
                draws.extend(scene.piece_draws(Some(&view), &game.pieces));
                draws.extend(scene.flight_draws(Some(&view), &game.flights));
                (camera, draws)
            }
            _ => {
                // Whoever still waits for the map hears and sees nothing.
                game.session.take_sounds();
                game.session.take_steps(now);
                game.session.take_breaks();
                game.session.take_effects();
                if let Some(loading) = &game.loading {
                    views::loading(&mut self.ui, screen, loading.progress());
                }
                (scene::camera(Vec3::ZERO, 0.0, 0.0), Vec::new())
            }
        };
        self.debug_view.count_frame(frame);
        let position = game.session.player().map(|player| player.position);
        self.debug_view.draw(&mut self.ui, screen, position);
        let overlay = self.ui.finish(renderer.as_mut())?;
        renderer.render(&Frame {
            camera,
            fog: game.scene.as_ref().and_then(|s| s.fog(camera.position)),
            area: None,
            clear: [0.0; 3],
            sky: game.scene.as_ref().and_then(|scene| scene.sky),
            draws: &draws,
            overlay,
        })?;
        renderer.present()?;
        Ok(Flow::Continue)
    }

    fn is_loading(&self) -> bool {
        let game = self.game.as_ref();
        game.is_some_and(|game| game.loading.is_some())
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.say_goodbye();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_looks_elsewhere_walks_the_same_way() {
        // As the physics does it.
        let way = |command: &Command| {
            let (sin, cos) = command.yaw.sin_cos();
            let forward = vec2(cos, sin) * f32::from(command.forward);
            let side = vec2(sin, -cos) * f32::from(command.side);
            ((forward + side) / 127.0).clamp_length_max(1.0)
        };
        for (forward, side) in [(127, 0), (0, -127), (127, 127), (-50, 50), (50, 0), (0, 0)] {
            let command = Command {
                forward,
                side,
                yaw: 1.0,
                ..Default::default()
            };
            for yaw in [-3.0, 0.0, 0.8, 1.0, 1.2, 2.5, 6.0] {
                let other = looking(command, yaw, 0.5);
                assert_eq!((other.yaw, other.pitch), (yaw, 0.5));
                assert!(way(&other).distance(way(&command)) < 0.01, "{other:?}");
            }
        }
    }
}
