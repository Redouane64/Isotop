// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Windows on desktop systems, through winit.

use modules::{Module, Provides, RegisterError, Registry};
use platform_api::*;
use render_api::{NativeWindow, Target};
use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{DeviceEvent, DeviceId, ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, WindowId};

struct Winit;

pub struct WinitModule;

impl Module for WinitModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "platform_winit",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Only("platform")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.provide::<Box<dyn Platform>>(Box::new(Winit))
    }
}

impl Platform for Winit {
    fn run(
        self: Box<Self>,
        options: WindowOptions,
        app: &mut dyn App,
    ) -> Result<(), PlatformError> {
        let unavailable =
            |e: winit::error::EventLoopError| PlatformError::Unavailable(e.to_string());
        let event_loop = EventLoop::new().map_err(unavailable)?;
        event_loop.set_control_flow(ControlFlow::Poll);
        let mut runner = Runner {
            options,
            app,
            window: None,
            started: Instant::now(),
            result: Ok(()),
        };
        event_loop.run_app(&mut runner).map_err(unavailable)?;
        runner.result
    }
}

struct Desktop {
    window: Arc<winit::window::Window>,
    captured: bool,
}

impl Window for Desktop {
    fn target(&self) -> Target {
        let size = self.window.inner_size();
        Target::Window {
            window: self.window.clone() as Arc<dyn NativeWindow>,
            width: size.width.max(1),
            height: size.height.max(1),
        }
    }

    fn set_title(&mut self, title: &str) {
        self.window.set_title(title);
    }

    fn capture_mouse(&mut self, captured: bool) {
        if captured {
            // Each system supports only one of the two.
            let grabbed = self
                .window
                .set_cursor_grab(CursorGrabMode::Locked)
                .or_else(|_| self.window.set_cursor_grab(CursorGrabMode::Confined));
            if let Err(error) = grabbed {
                tracing::warn!(%error, "the pointer cannot be kept in the window");
            }
        } else {
            let _ = self.window.set_cursor_grab(CursorGrabMode::None);
        }
        self.window.set_cursor_visible(!captured);
        self.captured = captured;
    }
}

struct Runner<'a> {
    options: WindowOptions,
    app: &'a mut dyn App,
    window: Option<Desktop>,
    started: Instant,
    result: Result<(), PlatformError>,
}

impl Runner<'_> {
    fn finish(&mut self, event_loop: &ActiveEventLoop, result: AppResult<Flow>) {
        match result {
            Ok(Flow::Continue) => return,
            Ok(Flow::Exit) => {}
            Err(error) => self.result = Err(PlatformError::App(error)),
        }
        event_loop.exit();
    }

    fn send(&mut self, event_loop: &ActiveEventLoop, event: Event) {
        if event_loop.exiting() {
            return;
        }
        if let Some(window) = &mut self.window {
            let result = self.app.event(window, event);
            self.finish(event_loop, result);
        }
    }
}

impl ApplicationHandler for Runner<'_> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let size = LogicalSize::new(self.options.width, self.options.height);
        let attributes = winit::window::Window::default_attributes()
            .with_title(&self.options.title)
            .with_inner_size(size);
        let window = match event_loop.create_window(attributes) {
            Ok(window) => window,
            Err(e) => {
                self.result = Err(PlatformError::Unavailable(e.to_string()));
                return event_loop.exit();
            }
        };
        let mut window = Desktop {
            window: Arc::new(window),
            captured: false,
        };
        let result = self.app.start(&mut window).map(|()| Flow::Continue);
        self.window = Some(window);
        self.finish(event_loop, result);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let event = match event {
            WindowEvent::RedrawRequested => {
                if event_loop.exiting() {
                    return;
                }
                if let Some(window) = &mut self.window {
                    let result = self.app.frame(window, self.started.elapsed());
                    self.finish(event_loop, result);
                }
                return;
            }
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => Event::Resized {
                width: size.width,
                height: size.height,
            },
            WindowEvent::KeyboardInput { event, .. } if !event.repeat => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                let Some(key) = key(code) else { return };
                let pressed = event.state == ElementState::Pressed;
                Event::Key { key, pressed }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let button = match button {
                    winit::event::MouseButton::Left => MouseButton::Left,
                    winit::event::MouseButton::Right => MouseButton::Right,
                    winit::event::MouseButton::Middle => MouseButton::Middle,
                    _ => return,
                };
                let pressed = state == ElementState::Pressed;
                Event::MouseButton { button, pressed }
            }
            WindowEvent::Focused(false) => Event::FocusLost,
            WindowEvent::CloseRequested => Event::CloseRequested,
            _ => return,
        };
        self.send(event_loop, event);
    }

    fn device_event(&mut self, event_loop: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        // The system reports the mouse even while another window is in use.
        let captured = self.window.as_ref().is_some_and(|w| w.captured);
        if let DeviceEvent::MouseMotion { delta: (dx, dy) } = event
            && captured
        {
            let (dx, dy) = (dx as f32, dy as f32);
            self.send(event_loop, Event::MouseMoved { dx, dy });
        }
    }

    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        if let Some(window) = &self.window {
            window.window.request_redraw();
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.window = None;
    }
}

fn key(code: KeyCode) -> Option<Key> {
    use KeyCode::*;
    Some(match code {
        KeyA => Key::Letter('A'),
        KeyB => Key::Letter('B'),
        KeyC => Key::Letter('C'),
        KeyD => Key::Letter('D'),
        KeyE => Key::Letter('E'),
        KeyF => Key::Letter('F'),
        KeyG => Key::Letter('G'),
        KeyH => Key::Letter('H'),
        KeyI => Key::Letter('I'),
        KeyJ => Key::Letter('J'),
        KeyK => Key::Letter('K'),
        KeyL => Key::Letter('L'),
        KeyM => Key::Letter('M'),
        KeyN => Key::Letter('N'),
        KeyO => Key::Letter('O'),
        KeyP => Key::Letter('P'),
        KeyQ => Key::Letter('Q'),
        KeyR => Key::Letter('R'),
        KeyS => Key::Letter('S'),
        KeyT => Key::Letter('T'),
        KeyU => Key::Letter('U'),
        KeyV => Key::Letter('V'),
        KeyW => Key::Letter('W'),
        KeyX => Key::Letter('X'),
        KeyY => Key::Letter('Y'),
        KeyZ => Key::Letter('Z'),
        Digit0 => Key::Digit(0),
        Digit1 => Key::Digit(1),
        Digit2 => Key::Digit(2),
        Digit3 => Key::Digit(3),
        Digit4 => Key::Digit(4),
        Digit5 => Key::Digit(5),
        Digit6 => Key::Digit(6),
        Digit7 => Key::Digit(7),
        Digit8 => Key::Digit(8),
        Digit9 => Key::Digit(9),
        F1 => Key::Function(1),
        F2 => Key::Function(2),
        F3 => Key::Function(3),
        F4 => Key::Function(4),
        F5 => Key::Function(5),
        F6 => Key::Function(6),
        F7 => Key::Function(7),
        F8 => Key::Function(8),
        F9 => Key::Function(9),
        F10 => Key::Function(10),
        F11 => Key::Function(11),
        F12 => Key::Function(12),
        ArrowUp => Key::Up,
        ArrowDown => Key::Down,
        ArrowLeft => Key::Left,
        ArrowRight => Key::Right,
        Space => Key::Space,
        ShiftLeft | ShiftRight => Key::Shift,
        ControlLeft | ControlRight => Key::Control,
        AltLeft | AltRight => Key::Alt,
        Tab => Key::Tab,
        Enter => Key::Enter,
        Backspace => Key::Backspace,
        Escape => Key::Escape,
        Backquote => Key::Backquote,
        _ => return None,
    })
}
