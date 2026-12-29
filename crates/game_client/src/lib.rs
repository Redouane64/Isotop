// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The player's side of the game: input, the connection to a server, and the
//! picture. It only knows interfaces; the program hands it the modules.

mod glide;
pub mod loading;
mod movers;
pub mod scene;
pub mod session;
pub mod view;

use assets::Assets;
use glam::Vec3;
use loading::Loading;
use map_api::Map;
use net_api::Transport;
use physics_api::Command;
use platform_api::*;
use render_api::{Frame, Image, RenderError, Renderer, Target};
use scene::{ProgressBar, Scene};
use session::Session;
use std::collections::HashSet;
use std::error::Error;
use std::f32::consts::{PI, TAU};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use view::View;

/// Radians for each step of the mouse with sensitivity 1, as in Half-Life.
const MOUSE_SPEED: f32 = 0.022 * PI / 180.0;
/// Straight up would leave "forward" undefined.
const MAX_PITCH: f32 = 89.0 * PI / 180.0;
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
    /// The materials and textures of maps.
    pub assets: Assets,
    pub open_renderer: OpenRenderer,
    pub companion: Option<Companion>,
    /// On the scale that Half-Life uses, where 3 is usual.
    pub mouse_sensitivity: f32,
}

pub struct Client {
    session: Session,
    assets: Arc<Assets>,
    open_renderer: OpenRenderer,
    companion: Option<Companion>,
    renderer: Option<Box<dyn Renderer>>,
    progress_bar: Option<ProgressBar>,
    loading: Option<Loading>,
    scene: Option<Scene>,
    held: HashSet<Key>,
    looking: bool,
    /// The width of the window divided by its height.
    aspect: f32,
    mouse_speed: f32,
    yaw: f32,
    pitch: f32,
}

impl Client {
    pub fn new(config: Config) -> Result<Self, getrandom::Error> {
        Ok(Self {
            session: Session::new(
                config.transport,
                config.server,
                config.physics,
                config.load_map,
            )?,
            assets: Arc::new(config.assets),
            open_renderer: config.open_renderer,
            companion: config.companion,
            renderer: None,
            progress_bar: None,
            loading: None,
            scene: None,
            held: HashSet::new(),
            looking: false,
            aspect: 1.0,
            mouse_speed: config.mouse_sensitivity * MOUSE_SPEED,
            yaw: 0.0,
            pitch: 0.0,
        })
    }

    pub fn session(&self) -> &Session {
        &self.session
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

    fn command(&self) -> Command {
        // Nobody should walk before they can see.
        let held = |key| self.scene.is_some() && self.held.contains(&key);
        let speed = if held(Key::Shift) { WALK } else { RUN };
        let axis = |plus, minus| (i8::from(held(plus)) - i8::from(held(minus))) * speed;
        Command {
            forward: axis(Key::Letter('W'), Key::Letter('S')),
            side: axis(Key::Letter('D'), Key::Letter('A')),
            yaw: self.yaw,
            pitch: self.pitch,
            jump: held(Key::Space),
            duck: held(Key::Control),
        }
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
        window.set_title(if looking {
            "Isotope - Esc frees the mouse"
        } else {
            "Isotope - click to look around"
        });
    }
}

impl App for Client {
    fn start(&mut self, window: &mut dyn Window) -> AppResult<()> {
        let target = window.target();
        let (Target::Window { width, height, .. } | Target::Offscreen { width, height }) = target;
        self.aspect = width as f32 / height as f32;
        let mut renderer = (self.open_renderer)(target)?;
        let info = renderer.info();
        tracing::info!(
            renderer = info.backend,
            device = info.device,
            "renderer ready"
        );
        self.progress_bar = Some(ProgressBar::new(renderer.as_mut())?);
        self.renderer = Some(renderer);
        window.set_title("Isotope - connecting");
        Ok(())
    }

    fn event(&mut self, window: &mut dyn Window, event: Event) -> AppResult<Flow> {
        match event {
            Event::Resized { width, height } => {
                self.aspect = width as f32 / height as f32;
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(width, height)?;
                }
            }
            Event::Key {
                key: Key::Escape,
                pressed: true,
            } => self.look(window, false),
            Event::Key { key, pressed: true } => {
                self.held.insert(key);
            }
            Event::Key { key, .. } => {
                self.held.remove(&key);
            }
            Event::MouseButton { pressed: true, .. } if !self.looking => self.look(window, true),
            Event::MouseButton { .. } => {}
            Event::MouseMoved { dx, dy } => {
                if self.looking {
                    // Wrapping keeps the angle precise after many turns.
                    self.yaw = (self.yaw - dx * self.mouse_speed).rem_euclid(TAU);
                    self.pitch = (self.pitch - dy * self.mouse_speed).clamp(-MAX_PITCH, MAX_PITCH);
                }
            }
            Event::FocusLost => {
                self.held.clear();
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
        self.session.update(now, self.command())?;
        self.load(window)?;
        let Some(renderer) = &mut self.renderer else {
            return Ok(Flow::Continue);
        };
        if let Some(scene) = &mut self.scene {
            scene.refresh(renderer.as_mut(), &self.assets)?;
        }
        let (camera, draws) = match (&self.scene, self.session.eye(now)) {
            (Some(scene), Some(eye)) => {
                let camera = scene::camera(eye, self.yaw, self.pitch);
                let view = View::new(&camera, self.aspect);
                let (figures, movers) = (self.session.figures(now), self.session.movers(now));
                (camera, scene.draws(Some(&view), &figures, &movers, now))
            }
            _ => {
                let bar = self.progress_bar.as_ref().zip(self.loading.as_ref());
                let bar = bar.map(|(bar, loading)| bar.draws(loading.progress()).to_vec());
                (scene::camera(Vec3::ZERO, 0.0, 0.0), bar.unwrap_or_default())
            }
        };
        renderer.render(&Frame {
            camera,
            clear: [0.0; 3],
            draws: &draws,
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
