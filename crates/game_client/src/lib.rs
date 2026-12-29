// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The player's side of the game: input, the connection to a server, and the
//! picture. It only knows interfaces; the program hands it the modules.

pub mod scene;
pub mod session;

use assets::Assets;
use map_api::Map;
use net_api::Transport;
use physics_api::Command;
use platform_api::*;
use render_api::{Frame, Image, RenderError, Renderer, Target};
use scene::Scene;
use session::Session;
use std::collections::HashSet;
use std::error::Error;
use std::f32::consts::{PI, TAU};
use std::net::SocketAddr;
use std::time::Duration;

/// Radians for each step of the mouse with sensitivity 1, as in Half-Life.
const MOUSE_SPEED: f32 = 0.022 * PI / 180.0;
/// Straight up would leave "forward" undefined.
const MAX_PITCH: f32 = 89.0 * PI / 180.0;
const RUN: i8 = 127;
const WALK: i8 = 50;

pub type OpenRenderer = Box<dyn Fn(Target) -> Result<Box<dyn Renderer>, RenderError>>;
/// Finds a map by the name a server gives, with its `game_shared::checksum`.
pub type LoadMap = Box<dyn Fn(&str) -> Result<(Map, u64), Box<dyn Error>>>;
/// Something to run along with the client, such as a server for playing alone.
pub type Companion = Box<dyn FnMut(Duration)>;

pub struct Config {
    pub transport: Box<dyn Transport>,
    pub server: SocketAddr,
    pub physics: physics_api::Backend,
    pub load_map: LoadMap,
    /// The textures of maps.
    pub assets: Assets,
    pub open_renderer: OpenRenderer,
    pub companion: Option<Companion>,
    /// On the scale that Half-Life uses, where 3 is usual.
    pub mouse_sensitivity: f32,
}

pub struct Client {
    session: Session,
    assets: Assets,
    open_renderer: OpenRenderer,
    companion: Option<Companion>,
    renderer: Option<Box<dyn Renderer>>,
    scene: Option<Scene>,
    held: HashSet<Key>,
    looking: bool,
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
            assets: config.assets,
            open_renderer: config.open_renderer,
            companion: config.companion,
            renderer: None,
            scene: None,
            held: HashSet::new(),
            looking: false,
            mouse_speed: config.mouse_sensitivity * MOUSE_SPEED,
            yaw: 0.0,
            pitch: 0.0,
        })
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    /// The last picture, for tests and coding agents.
    pub fn capture(&mut self) -> Option<Result<Image, RenderError>> {
        self.renderer.as_mut().map(|r| r.capture())
    }

    fn command(&self) -> Command {
        let held = |key| self.held.contains(&key);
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
        let renderer = (self.open_renderer)(window.target())?;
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
        let Some(renderer) = &mut self.renderer else {
            return Ok(Flow::Continue);
        };
        if self.scene.is_none()
            && let Some((map, yaw)) = self.session.map()
        {
            self.scene = Some(Scene::load(renderer.as_mut(), map, &self.assets)?);
            self.yaw = yaw;
            self.look(window, self.looking);
        }
        let Some(renderer) = &mut self.renderer else {
            return Ok(Flow::Continue);
        };
        if let Some(scene) = &mut self.scene {
            scene.refresh(renderer.as_mut())?;
        }
        let draws = match (&self.scene, self.session.eye(now)) {
            (Some(scene), Some(eye)) => Some((eye, scene.draws(&self.session.figures(now)))),
            _ => None,
        };
        let (eye, draws) = draws.unwrap_or_default();
        renderer.render(&Frame {
            camera: scene::camera(eye, self.yaw, self.pitch),
            clear: [0.0; 3],
            draws: &draws,
        })?;
        renderer.present()?;
        Ok(Flow::Continue)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.session.leave();
    }
}
