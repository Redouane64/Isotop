// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The player's side of the game: input, the connection to a server, and the
//! picture. It only knows interfaces; the program hands it the modules.

mod air;
mod arms;
mod cameras;
pub mod effects;
mod fire;
pub mod flights;
mod glide;
pub mod hands;
pub mod item_file;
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

use assets::Assets;
use audio_api::{Audio, MusicFormats};
use camera_api::{Aim, Cameras, Placement, Player};
use cameras::Chosen;
use content::Found;
use effects::Effects;
use flights::Shown;
use glam::{Vec3, vec2};
use hands::Hands;
use loading::Loading;
use map_api::Map;
use net_api::Transport;
use physics_api::Command;
use pieces::Pieces;
use platform_api::*;
use render_api::{Frame, Image, RenderError, Renderer, Target};
use scene::{Figure, Scene};
use session::Session;
use sounds::Sounds;
use std::collections::{BTreeMap, HashSet};
use std::error::Error;
use std::f32::consts::{PI, TAU};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use ui::{Font, Ui};
use view::View;
use view_scripts::ViewScripts;
use views::DebugView;
use weapons::Weapon;

pub use sounds::own_sounds;
pub use views::crosshair;

/// Radians for each step of the mouse with sensitivity 1, as in Half-Life.
const MOUSE_SPEED: f32 = 0.022 * PI / 180.0;
/// Straight up would leave "forward" undefined.
const MAX_PITCH: f32 = 89.0 * PI / 180.0;
/// Shows or hides the debug view.
const DEBUG_KEY: Key = Key::Function(3);
const USE_KEY: Key = Key::Letter('E');
const RELOAD_KEY: Key = Key::Letter('R');
/// Chooses the next camera.
const CAMERA_KEY: Key = Key::Letter('V');
const RUN: i8 = 127;
const WALK: i8 = 50;

pub type OpenRenderer = Box<dyn Fn(Target) -> Result<Box<dyn Renderer>, RenderError>>;
/// Finds a map by the name a server gives, with its `game_shared::checksum`.
/// Nothing is sent before it returns, so it must not take seconds.
pub type LoadMap = Box<dyn Fn(&str) -> Result<(Map, u64), Box<dyn Error>>>;
/// Something to run along with the client, such as a server for playing alone.
pub type Companion = Box<dyn FnMut(Duration)>;

pub struct Config {
    pub transport: Box<dyn Transport>,
    pub server: SocketAddr,
    pub physics: physics_api::Backend,
    pub load_map: LoadMap,
    /// The materials and textures of maps, the font and the sounds.
    pub assets: Assets,
    pub open_renderer: OpenRenderer,
    pub audio: Box<dyn Audio>,
    /// The types of files that music can have.
    pub music: MusicFormats,
    pub companion: Option<Companion>,
    /// On the scale that Half-Life uses, where 3 is usual.
    pub mouse_sensitivity: f32,
    /// Shows when something can be used.
    pub use_hint: bool,
    /// Those of the project, by name. The player hears their own weapon at once if it is
    /// among them, and otherwise when the server says so.
    pub weapons: BTreeMap<String, Weapon>,
    /// Those of the project, which run in this client.
    pub view_scripts: ViewScripts,
    /// Those that the player can choose from. The game starts with the first.
    pub cameras: Cameras,
}

pub struct Client {
    session: Session,
    assets: Arc<Assets>,
    open_renderer: OpenRenderer,
    companion: Option<Companion>,
    renderer: Option<Box<dyn Renderer>>,
    sounds: Sounds,
    /// Of the picture, in pixels.
    size: [u32; 2],
    ui: Ui,
    font: Found<Font>,
    debug_view: DebugView,
    view_scripts: ViewScripts,
    loading: Option<Loading>,
    scene: Option<Scene>,
    pieces: Pieces,
    flights: Shown,
    effects: Effects,
    camera: Chosen,
    hands: Hands,
    held: HashSet<Key>,
    /// The left mouse button is held.
    fires: bool,
    /// It was pressed, and no command has said so yet.
    clicked: bool,
    looking: bool,
    /// See [`Client::end_on_escape`].
    is_trial: bool,
    mouse_speed: f32,
    use_hint: bool,
    yaw: f32,
    pitch: f32,
}

impl Client {
    pub fn new(config: Config) -> Result<Self, Box<dyn Error>> {
        let own_font = (*Font::built_in()).clone();
        let font = Found::new(&config.assets, Font::NAME.into(), Some(own_font));
        let mut ui = Ui::new();
        ui.set_font(font.get().clone());
        // What the players look like is known once the scene is there.
        let mut session = Session::new(
            config.transport,
            config.server,
            config.physics,
            config.load_map,
        )?;
        session.set_weapons(config.weapons);
        Ok(Self {
            sounds: Sounds::new(config.audio, config.music, &config.assets)?,
            assets: Arc::new(config.assets),
            session,
            open_renderer: config.open_renderer,
            companion: config.companion,
            renderer: None,
            size: [1; 2],
            ui,
            font,
            debug_view: DebugView::default(),
            view_scripts: config.view_scripts,
            loading: None,
            scene: None,
            pieces: Pieces::default(),
            flights: Shown::default(),
            effects: Effects::default(),
            camera: Chosen::new(&config.cameras),
            hands: Hands::default(),
            held: HashSet::new(),
            fires: false,
            clicked: false,
            looking: false,
            is_trial: false,
            mouse_speed: config.mouse_sensitivity * MOUSE_SPEED,
            use_hint: config.use_hint,
            yaw: 0.0,
            pitch: 0.0,
        })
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

    /// How far up the player looks, in radians.
    pub fn look_up(&mut self, pitch: f32) {
        self.pitch = pitch.clamp(-MAX_PITCH, MAX_PITCH);
    }

    pub fn session(&self) -> &Session {
        &self.session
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
        let ground = self.session.ground()?;
        self.scene.as_ref()?.made_of(ground)
    }

    /// The last picture, for tests and coding agents.
    pub fn capture(&mut self) -> Option<Result<Image, RenderError>> {
        self.renderer.as_mut().map(|r| r.capture())
    }

    /// Places the camera for this moment. Returns the eyes of this player too,
    /// and how others would see them. `None` until there is something to see.
    fn see(&mut self, now: Duration) -> Option<(Vec3, Placement, Figure)> {
        self.scene.as_ref()?;
        let figure = self.session.own_figure(now, self.yaw)?;
        let player = Player {
            feet: figure.position,
            eye: self.session.eye(now)?,
            yaw: self.yaw,
            pitch: self.pitch,
        };
        let placement = self.camera.place(&player, self.session.physics()?, now);
        Some((player.eye, placement, figure))
    }

    fn command(&self) -> Command {
        // Nobody should walk before they can see.
        let held = |key| self.scene.is_some() && self.held.contains(&key);
        let speed = if held(Key::Shift) { WALK } else { RUN };
        let axis = |plus, minus| (i8::from(held(plus)) - i8::from(held(minus))) * speed;
        let command = Command {
            forward: axis(Key::Letter('W'), Key::Letter('S')),
            side: axis(Key::Letter('D'), Key::Letter('A')),
            yaw: self.yaw,
            pitch: self.pitch,
            jump: held(Key::Space),
            duck: held(Key::Control),
            use_key: held(USE_KEY),
            fire: self.scene.is_some() && (self.fires || self.clicked),
            reload: held(RELOAD_KEY),
        };
        let aims = command.use_key || command.fire && self.session.weapon().is_some();
        match self.aim().filter(|_| aims) {
            Some(aim) => looking(command, aim.yaw, aim.pitch),
            None => command,
        }
    }

    /// What is under the crosshair, for a camera that is not at the eyes.
    fn aim(&self) -> Option<Aim> {
        let eye = self.session.player()?.eye();
        self.camera.aim(eye, self.session.physics()?)
    }

    /// Starts to prepare the map once it is known, shows how far that is, and
    /// opens the map when it is done.
    fn load(&mut self, window: &mut dyn Window) -> AppResult<()> {
        if self.scene.is_none()
            && self.loading.is_none()
            && let Some((map, yaw)) = self.session.map()
        {
            self.yaw = yaw;
            self.loading = Some(Loading::start(map.clone(), self.assets.clone())?);
        }
        if let Some(loading) = self.loading.take_if(|loading| loading.is_finished()) {
            let contents = loading.finish()?;
            if let Some(renderer) = &mut self.renderer {
                self.scene = Some(Scene::new(renderer.as_mut(), contents)?);
            }
            self.look(window, self.looking);
        } else if let Some(percent) = self.loading.as_mut().and_then(Loading::new_percent) {
            window.set_title(&format!("Isotope - loading {percent}%"));
        }
        Ok(())
    }

    fn look(&mut self, window: &mut dyn Window, looking: bool) {
        self.looking = looking;
        window.capture_mouse(looking);
        window.set_title(match (looking, self.is_trial) {
            (true, _) => "Isotope - Esc frees the mouse",
            (false, false) => "Isotope - click to look around",
            (false, true) => "Isotope - click to look around, Esc returns to the editor",
        });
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
        window.set_title("Isotope - connecting");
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
            } => {
                if self.is_trial && !self.looking {
                    self.session.leave();
                    return Ok(Flow::Exit);
                }
                self.look(window, false);
            }
            Event::Key {
                key: DEBUG_KEY,
                pressed: true,
            } => self.debug_view.is_on = !self.debug_view.is_on,
            Event::Key { key, pressed: true } => {
                // Holding a key down can send it many times.
                let is_new = self.held.insert(key);
                if is_new && key == USE_KEY && self.scene.is_some() {
                    self.sounds.use_key()?;
                }
                if is_new && key == CAMERA_KEY && self.scene.is_some() {
                    self.camera.next();
                }
            }
            Event::Key { key, .. } => {
                self.held.remove(&key);
            }
            Event::MouseButton { pressed: true, .. } if !self.looking => self.look(window, true),
            Event::MouseButton {
                button: MouseButton::Left,
                pressed,
            } => {
                self.fires = pressed;
                self.clicked |= pressed;
            }
            Event::MouseButton { .. }
            | Event::PointerMoved { .. }
            | Event::Scrolled { .. }
            | Event::Typed(_)
            | Event::Shortcut(_)
            | Event::Controller { .. } => {}
            Event::MouseMoved { dx, dy } => {
                if self.looking {
                    // Wrapping keeps the angle precise after many turns.
                    self.yaw = (self.yaw - dx * self.mouse_speed).rem_euclid(TAU);
                    self.look_up(self.pitch - dy * self.mouse_speed);
                }
            }
            Event::FocusLost => {
                self.held.clear();
                self.fires = false;
                self.clicked = false;
                if self.looking {
                    self.look(window, false);
                }
            }
            Event::CloseRequested => {
                self.session.leave();
                return Ok(Flow::Exit);
            }
        }
        Ok(Flow::Continue)
    }

    fn frame(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        if let Some(companion) = &mut self.companion {
            companion(now);
        }
        let last = self.session.last_command();
        self.session.update(now, self.command())?;
        if self.session.last_command() != last || self.session.is_waiting(now) {
            self.clicked = false;
        }
        self.load(window)?;
        if let (Some(scene), Some(renderer)) = (&mut self.scene, &mut self.renderer) {
            scene.refresh(renderer.as_mut(), &self.assets)?;
            // Both have to mean the same by the number of an action.
            self.session.set_animations(scene.animations());
        }
        let seen = self.see(now);
        let Some(renderer) = &mut self.renderer else {
            return Ok(Flow::Continue);
        };
        self.sounds.refresh()?;
        if self.font.refresh() {
            self.ui.set_font(self.font.get().clone());
        }
        let screen = self.ui.begin(self.size, window.scale());
        let posed;
        let (camera, draws) = match (&mut self.scene, seen) {
            (Some(scene), Some((eye, placement, own_figure))) => {
                self.effects.follow(&mut self.session, now);
                self.effects.draw_flash(&mut self.ui, screen, now);
                views::crosshair(&mut self.ui, screen);
                if self.use_hint && self.session.usable().is_some() {
                    // At once, before the server knows of the key.
                    let is_held = self.held.contains(&USE_KEY);
                    views::use_hint(&mut self.ui, screen, is_held);
                }
                let gun = views::loaded_gun(&self.session);
                let taken = gun.map_or(0.0, |gun| views::ammunition(&mut self.ui, screen, &gun));
                views::texts(&mut self.ui, screen, self.session.texts(), taken);
                if self.view_scripts.is_due(now)
                    && let Some(known) = views::known(&self.session)
                {
                    self.view_scripts.run(known, now);
                }
                views::shapes(&mut self.ui, screen, self.view_scripts.shapes());
                self.effects.draw_messages(&mut self.ui, screen, now);
                // The player hears with their own ears, whatever the camera does.
                if let Some(physics) = self.session.physics() {
                    self.sounds.listen(eye, self.yaw, physics, now);
                }
                self.sounds.play_music(&self.assets, self.session.music())?;
                if let Some((map, movers)) = self.session.machines() {
                    self.sounds.follow(self.session.physics(), map, movers)?;
                }
                for sound in self.session.take_sounds() {
                    self.sounds
                        .play(self.session.physics(), &self.assets, &sound)?;
                }
                for name in self.view_scripts.take_sounds() {
                    self.sounds.play_alone(&self.assets, &name)?;
                }
                for (sound, at) in self.session.take_steps(now) {
                    self.sounds
                        .step(self.session.physics(), &self.assets, &sound, at)?;
                }
                let made_of = |texture| scene.made_of(texture);
                for (kind, at) in self.pieces.follow(&mut self.session, now, made_of) {
                    self.sounds.shatter(self.session.physics(), kind, at)?;
                }
                let camera = self.effects.camera(eye, &placement, now);
                let [width, height] = self.size.map(|n| n as f32);
                let view = View::new(&camera, width / height);
                let (mut figures, movers) = (self.session.figures(now), self.session.movers(now));
                let own = std::slice::from_ref(&own_figure);
                scene.load_items(renderer.as_mut(), &self.assets, own)?;
                scene.load_items(renderer.as_mut(), &self.assets, &figures)?;
                self.flights.follow(&self.session, now);
                scene.load_projectiles(renderer.as_mut(), &self.assets, &self.flights)?;
                let item = own_figure.item.as_ref();
                self.hands
                    .follow(item, self.session.armed(), self.yaw, self.pitch, now);
                let held = scene.held_draws(&self.hands, &own_figure, eye, &placement, &camera);
                figures.extend(placement.shows_player.then_some(own_figure));
                let scene = &*scene;
                posed = scene.pose(&figures);
                let mut draws = scene.draws(Some(&view), &posed, &movers, now);
                draws.extend(held);
                draws.extend(scene.piece_draws(Some(&view), &self.pieces));
                draws.extend(scene.flight_draws(Some(&view), &self.flights));
                (camera, draws)
            }
            _ => {
                // Whoever still waits for the map hears and sees nothing.
                self.session.take_sounds();
                self.session.take_steps(now);
                self.session.take_breaks();
                self.session.take_effects();
                if let Some(loading) = &self.loading {
                    views::loading(&mut self.ui, screen, loading.progress());
                }
                (scene::camera(Vec3::ZERO, 0.0, 0.0), Vec::new())
            }
        };
        self.debug_view.count_frame(now);
        let position = self.session.player().map(|player| player.position);
        self.debug_view.draw(&mut self.ui, screen, position);
        let overlay = self.ui.finish(renderer.as_mut())?;
        renderer.render(&Frame {
            camera,
            fog: self.scene.as_ref().and_then(|s| s.fog(camera.position)),
            area: None,
            clear: [0.0; 3],
            sky: self.scene.as_ref().and_then(|scene| scene.sky),
            draws: &draws,
            overlay,
        })?;
        renderer.present()?;
        Ok(Flow::Continue)
    }

    fn is_loading(&self) -> bool {
        self.loading.is_some()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.session.leave();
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
