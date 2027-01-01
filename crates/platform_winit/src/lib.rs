// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Windows on desktop systems, through winit.

use modules::{Module, Provides, RegisterError, Registry};
use pace::Pace;
use platform_api::*;
use render_api::{NativeWindow, Target};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key as Logical, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};
use winit::window::{CursorGrabMode, CursorIcon, Fullscreen, WindowId};

mod clipboard;
mod composing;
#[cfg(target_os = "linux")]
mod libraries;
#[cfg(target_os = "macos")]
mod macos;
mod pace;
#[cfg(target_os = "linux")]
mod wayland_clipboard;
#[cfg(target_os = "linux")]
mod wayland_pictures;

/// Pixels for each step of a wheel, about three lines of text.
const LINE: f32 = 50.0;

struct Winit {
    controllers: ControllerReaders,
}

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
        let controllers = registry.slot::<ControllerReaders>().clone();
        registry.provide::<Box<dyn Platform>>(Box::new(Winit { controllers }))
    }
}

impl Platform for Winit {
    fn run(
        self: Box<Self>,
        options: WindowOptions,
        app: &mut dyn App,
    ) -> Result<(), PlatformError> {
        #[cfg(target_os = "linux")]
        libraries::check().map_err(PlatformError::Unavailable)?;
        let event_loop = EventLoop::new().map_err(|error| {
            unavailable(
                error,
                "the screen can't be reached. Start the program on a desktop, as the user who \
                 is signed in there",
            )
        })?;
        #[cfg(target_os = "macos")]
        macos::ask_before_quitting();
        let mut runner = Runner {
            options,
            app,
            controllers: self.controllers,
            window: None,
            modifiers: ModifiersState::empty(),
            held_before_focus: HashSet::new(),
            held: Default::default(),
            has_focus: false,
            started: Instant::now(),
            has_news: false,
            pace: Pace::default(),
            is_occluded: false,
            result: Ok(()),
        };
        event_loop.run_app(&mut runner).map_err(|error| {
            tracing::debug!(%error, "winit stopped");
            PlatformError::Lost
        })?;
        runner.result
    }
}

/// The texts of winit name its source files, so they are only for the log.
fn unavailable(error: impl std::error::Error, why: &str) -> PlatformError {
    tracing::debug!(%error, "winit has no window");
    PlatformError::Unavailable(why.into())
}

fn icon(icon: Icon) -> Option<winit::window::Icon> {
    let made = winit::window::Icon::from_rgba(icon.rgba, icon.size, icon.size);
    made.inspect_err(|error| tracing::warn!(%error, "the window has no icon"))
        .ok()
}

/// The window as renderers know it. Field order matters: the window must outlive what
/// belongs to it.
struct Native {
    /// Only with Wayland.
    #[cfg(target_os = "linux")]
    pictures: Option<wayland_pictures::WaylandPictures>,
    window: winit::window::Window,
}

impl Native {
    fn new(window: winit::window::Window) -> Self {
        Self {
            #[cfg(target_os = "linux")]
            pictures: pictures(&window),
            window,
        }
    }

    /// Whether the screen doesn't show what the window gets.
    fn is_unseen(&self) -> bool {
        #[cfg(target_os = "linux")]
        return self.pictures.as_ref().is_some_and(|p| p.is_hidden());
        #[cfg(not(target_os = "linux"))]
        false
    }
}

#[cfg(target_os = "linux")]
fn pictures(window: &winit::window::Window) -> Option<wayland_pictures::WaylandPictures> {
    use winit::raw_window_handle::{RawDisplayHandle, RawWindowHandle};
    let (display, surface) = (window.display_handle().ok()?, window.window_handle().ok()?);
    let (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(surface)) =
        (display.as_raw(), surface.as_raw())
    else {
        return None;
    };
    let (display, surface) = (display.display.as_ptr(), surface.surface.as_ptr());
    // SAFETY: `Native` drops this before the window, which both belong to.
    unsafe { wayland_pictures::WaylandPictures::new(display, surface) }
        .inspect_err(|error| tracing::warn!(%error, "a hidden window may stop the program"))
        .ok()
}

impl HasWindowHandle for Native {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        self.window.window_handle()
    }
}

impl HasDisplayHandle for Native {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        self.window.display_handle()
    }
}

impl NativeWindow for Native {
    #[cfg(target_os = "linux")]
    fn keeps_pace(&self) -> bool {
        self.pictures.is_some()
    }

    /// `pre_present_notify` of winit would hold back the next frame until the screen has
    /// shown this one, which leaves too little time to draw it.
    #[cfg(target_os = "linux")]
    fn before_present(&self) {
        if let Some(pictures) = &self.pictures {
            pictures.before_present();
        }
    }
}

struct Desktop {
    window: Arc<Native>,
    captured: bool,
    is_unsaved: bool,
    pointer: PointerShape,
    clipboard: clipboard::Clipboard,
    composition: composing::Composition,
}

impl Window for Desktop {
    fn target(&self) -> Target {
        let size = self.window.window.inner_size();
        Target::Window {
            window: self.window.clone() as Arc<dyn NativeWindow>,
            width: size.width.max(1),
            height: size.height.max(1),
        }
    }

    fn scale(&self) -> f32 {
        self.window.window.scale_factor() as f32
    }

    fn set_title(&mut self, title: &str) {
        self.window.window.set_title(title);
    }

    fn set_unsaved(&mut self, is_unsaved: bool) {
        if std::mem::replace(&mut self.is_unsaved, is_unsaved) != is_unsaved {
            #[cfg(target_os = "macos")]
            macos::set_unsaved(&self.window.window, is_unsaved);
        }
    }

    fn is_unsaved(&self) -> bool {
        self.is_unsaved
    }

    fn capture_mouse(&mut self, captured: bool) {
        if captured {
            // Each system supports only one of the two.
            let grabbed = self
                .window
                .window
                .set_cursor_grab(CursorGrabMode::Locked)
                .or_else(|_| self.window.window.set_cursor_grab(CursorGrabMode::Confined));
            if let Err(error) = grabbed {
                tracing::warn!(%error, "the pointer cannot be kept in the window");
            }
        } else {
            let _ = self.window.window.set_cursor_grab(CursorGrabMode::None);
        }
        self.window.window.set_cursor_visible(!captured);
        self.captured = captured;
    }

    fn set_pointer(&mut self, shape: PointerShape) {
        if std::mem::replace(&mut self.pointer, shape) != shape {
            self.window.window.set_cursor(match shape {
                PointerShape::Arrow => CursorIcon::Default,
                PointerShape::Text => CursorIcon::Text,
                PointerShape::Grab => CursorIcon::Grab,
                PointerShape::Grabbing => CursorIcon::Grabbing,
                PointerShape::ResizeHorizontal => CursorIcon::EwResize,
                PointerShape::ResizeVertical => CursorIcon::NsResize,
            });
        }
    }

    fn set_full_screen(&mut self, is_on: bool) {
        let fullscreen = is_on.then_some(Fullscreen::Borderless(None));
        self.window.window.set_fullscreen(fullscreen);
    }

    fn is_full_screen(&self) -> bool {
        self.window.window.fullscreen().is_some()
    }

    fn clipboard(&mut self) -> Option<String> {
        self.clipboard.text(&self.window.window)
    }

    fn set_clipboard(&mut self, text: &str) {
        self.clipboard.set_text(&self.window.window, text);
    }

    fn set_caret(&mut self, place: Option<[f32; 4]>) {
        self.composition.set_caret(&self.window.window, place);
    }

    fn composing(&self) -> Option<Composing> {
        self.composition.now().cloned()
    }
}

struct Runner<'a> {
    options: WindowOptions,
    app: &'a mut dyn App,
    controllers: ControllerReaders,
    window: Option<Desktop>,
    modifiers: ModifiersState,
    /// Keys that were already down when the window got the focus.
    held_before_focus: HashSet<KeyCode>,
    held: composing::Held,
    has_focus: bool,
    started: Instant,
    /// Whether an event came since the last frame was asked for.
    has_news: bool,
    pace: Pace,
    /// The system says that something covers the whole window. Not every system does.
    is_occluded: bool,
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
            self.has_news = true;
            let result = self.app.event(window, event);
            self.finish(event_loop, result);
        }
    }
}

impl Runner<'_> {
    /// Whether the system says that nobody can see the window.
    fn is_hidden(&self) -> bool {
        // A minimized window never has the focus, and some systems take a while to answer.
        let is_minimized = |window: &Native| window.window.is_minimized() == Some(true);
        let window = self.window.as_ref().map(|window| &*window.window);
        self.is_occluded
            || window.is_some_and(|w| w.is_unseen() || !self.has_focus && is_minimized(w))
    }

    /// Asks for a frame if the app wants one. Returns how long the app can rest.
    fn ask_for_frame(&mut self) -> AppResult<Duration> {
        let now = self.started.elapsed();
        let rest = self.app.rest(now)?;
        if (self.has_news || rest.is_zero())
            && let Some(window) = &self.window
        {
            self.pace.await_frame(now);
            if !self.pace.is_hidden() {
                self.has_news = false;
                window.window.window.request_redraw();
            }
        }
        Ok(rest)
    }

    fn draw(&mut self, event_loop: &ActiveEventLoop) {
        if event_loop.exiting() {
            return;
        }
        let Some(window) = &mut self.window else {
            return;
        };
        self.pace.draw();
        let result = self.app.frame(window, self.started.elapsed());
        self.finish(event_loop, result);
        // While someone drags or resizes the window, Windows keeps the loop to itself, and
        // `about_to_wait` doesn't come. Only a frame can ask for the next one then.
        if cfg!(windows)
            && !event_loop.exiting()
            && let Err(error) = self.ask_for_frame()
        {
            self.finish(event_loop, Err(error));
        }
    }

    fn release(&mut self, event_loop: &ActiveEventLoop, keys: Vec<KeyCode>) {
        for key in keys.into_iter().filter_map(key) {
            let pressed = false;
            self.send(event_loop, Event::Key { key, pressed });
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
            .with_window_icon(self.options.icon.take().and_then(icon))
            .with_inner_size(size);
        let window = match event_loop.create_window(attributes) {
            Ok(window) => window,
            Err(error) => {
                self.result = Err(unavailable(error, "the system refused it"));
                return event_loop.exit();
            }
        };
        #[cfg(target_os = "macos")]
        macos::use_srgb(&window);
        let mut window = Desktop {
            window: Arc::new(Native::new(window)),
            captured: false,
            is_unsaved: false,
            pointer: PointerShape::default(),
            clipboard: Default::default(),
            composition: Default::default(),
        };
        let result = self.app.start(&mut window).map(|()| Flow::Continue);
        self.window = Some(window);
        self.finish(event_loop, result);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let event = match event {
            WindowEvent::RedrawRequested => return self.draw(event_loop),
            WindowEvent::Occluded(is_occluded) => {
                self.is_occluded = is_occluded;
                return;
            }
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => Event::Resized {
                width: size.width,
                height: size.height,
            },
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                let pressed = event.state == ElementState::Pressed;
                let composition = self.window.as_ref().map(|window| &window.composition);
                if pressed && composition.is_some_and(|c| c.takes(code, &event.logical_key)) {
                    return;
                }
                if pressed {
                    let text = event.text.as_deref().unwrap_or_default();
                    for c in typed(self.modifiers, code, text) {
                        self.send(event_loop, Event::Typed(c));
                    }
                }
                if event.repeat {
                    return;
                }
                // Such a key was meant for another window. On X11, its next
                // repeat looks like a new press.
                if pressed && is_synthetic {
                    self.held_before_focus.insert(code);
                } else if !pressed {
                    self.held_before_focus.remove(&code);
                }
                if pressed && toggles_fullscreen(self.modifiers, code) {
                    if let Some(window) = &mut self.window
                        && !self.held_before_focus.contains(&code)
                    {
                        window.set_full_screen(!window.is_full_screen());
                    }
                    return;
                }
                let is_new = pressed && !self.held_before_focus.contains(&code);
                // Alone, Alt opens menus. AltGr is for typing.
                let is_meant = |key: &Key| {
                    // On macOS, a letter with Command is only a shortcut.
                    if let Key::Letter(_) = key
                        && cfg!(target_os = "macos")
                        && self.modifiers.super_key()
                    {
                        return !pressed;
                    }
                    *key != Key::Alt
                        || event.logical_key != Logical::Named(NamedKey::AltGraph)
                            && (is_new || !pressed)
                };
                if let Some(key) = key(code).filter(is_meant) {
                    self.held.change(code, pressed);
                    self.send(event_loop, Event::Key { key, pressed });
                }
                let letter = shortcut(self.modifiers, code, &event.key_without_modifiers());
                let Some(letter) = letter.filter(|_| is_new) else {
                    return;
                };
                Event::Shortcut(letter)
            }
            WindowEvent::Ime(event) => {
                let Some(window) = &mut self.window else {
                    return;
                };
                let finished = window.composition.change(event);
                let is_composing = window.composition.now().is_some();
                self.has_news = true;
                if is_composing {
                    let released = self.held.release();
                    self.release(event_loop, released);
                }
                for c in finished {
                    self.send(event_loop, Event::Typed(c));
                }
                return;
            }
            // The window can keep its size in pixels, so `Resized` may not come.
            WindowEvent::ScaleFactorChanged { .. } => {
                self.has_news = true;
                return;
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
                let window = self.window.as_ref();
                if window.is_some_and(|window| window.composition.now().is_some()) {
                    let released = self.held.release_modifiers(self.modifiers);
                    self.release(event_loop, released);
                }
                return;
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let button = match button {
                    winit::event::MouseButton::Left => MouseButton::Left,
                    winit::event::MouseButton::Right => MouseButton::Right,
                    winit::event::MouseButton::Middle => MouseButton::Middle,
                    winit::event::MouseButton::Back => MouseButton::Back,
                    winit::event::MouseButton::Forward => MouseButton::Forward,
                    _ => return,
                };
                let pressed = state == ElementState::Pressed;
                Event::MouseButton { button, pressed }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if self.window.as_ref().is_some_and(|w| w.captured) {
                    return;
                }
                let (x, y) = (position.x as f32, position.y as f32);
                Event::PointerMoved { x, y }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x * LINE, y * LINE),
                    MouseScrollDelta::PixelDelta(by) => (by.x as f32, by.y as f32),
                };
                Event::Scrolled { dx, dy }
            }
            WindowEvent::Focused(has_focus) => {
                // Some systems also say so of a new window, which had none to lose.
                let had_focus = std::mem::replace(&mut self.has_focus, has_focus);
                if has_focus || !had_focus {
                    return;
                }
                if let Some(window) = &mut self.window {
                    window.composition.forget();
                }
                self.held = Default::default();
                Event::FocusLost
            }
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

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if event_loop.exiting() {
            return;
        }
        for event in self.controllers.poll(self.has_focus) {
            self.send(event_loop, event);
        }
        if event_loop.exiting() {
            return;
        }
        self.pace.set_hidden(self.is_hidden());
        let rest = match self.ask_for_frame() {
            Ok(rest) => rest,
            Err(error) => return self.finish(event_loop, Err(error)),
        };
        let now = self.started.elapsed();
        if self.pace.goes_on_unseen(now)
            && let Some(window) = &mut self.window
        {
            let result = self.app.unseen(window, now);
            self.finish(event_loop, result);
        }
        // The frame wakes the loop when it comes.
        let wait = self.pace.wait(self.started.elapsed()).unwrap_or(rest);
        event_loop.set_control_flow(ControlFlow::wait_duration(wait));
    }

    fn exiting(&mut self, event_loop: &ActiveEventLoop) {
        // Command+Q, the Dock and logging out end a program on macOS without
        // asking if nothing is unsaved. After any other end, `send` does nothing.
        self.send(event_loop, Event::CloseRequested);
        self.window = None;
    }
}

/// The usual shortcuts: Control+Command+F on macOS, F11 and Alt+Enter elsewhere.
fn toggles_fullscreen(modifiers: ModifiersState, code: KeyCode) -> bool {
    if cfg!(target_os = "macos") {
        modifiers == ModifiersState::CONTROL | ModifiersState::SUPER && code == KeyCode::KeyF
    } else {
        modifiers.is_empty() && code == KeyCode::F11
            || modifiers == ModifiersState::ALT && code == KeyCode::Enter
    }
}

/// What a key adds to a text field. `text` is what the system says it types.
fn typed(modifiers: ModifiersState, code: KeyCode, text: &str) -> Vec<char> {
    if code == KeyCode::Backspace {
        return vec!['\u{8}']; // macOS types another control character.
    }
    // Control and Alt together type characters on some keyboards.
    let is_shortcut = modifiers.super_key() || modifiers.control_key() && !modifiers.alt_key();
    let allowed = |c: &char| !c.is_control() && !is_shortcut;
    text.chars().filter(allowed).collect()
}

/// The letter that a key stands for while Control is held, or Command on macOS. `on_key`
/// is what is on it.
fn shortcut(modifiers: ModifiersState, code: KeyCode, on_key: &Logical) -> Option<char> {
    let Logical::Character(text) = on_key else {
        return None;
    };
    let c = text.chars().next()?;
    let is_command = cfg!(target_os = "macos") && modifiers.super_key();
    // Together with Alt, it types characters on some keyboards.
    if !(modifiers.control_key() || is_command) || modifiers.alt_key() || !c.is_alphabetic() {
        return None;
    }
    match key(code) {
        _ if c.is_ascii() => Some(c.to_ascii_uppercase()),
        // Keyboards for other scripts, such as Cyrillic, also show the Latin letters,
        // where the US layout has them.
        Some(Key::Letter(letter)) => Some(letter),
        _ => None,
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
        Minus => Key::Sign('-'),
        Equal => Key::Sign('='),
        BracketLeft => Key::Sign('['),
        BracketRight => Key::Sign(']'),
        Backslash => Key::Sign('\\'),
        Semicolon => Key::Sign(';'),
        Quote => Key::Sign('\''),
        Comma => Key::Sign(','),
        Period => Key::Sign('.'),
        Slash => Key::Sign('/'),
        Numpad0 => Key::Numpad('0'),
        Numpad1 => Key::Numpad('1'),
        Numpad2 => Key::Numpad('2'),
        Numpad3 => Key::Numpad('3'),
        Numpad4 => Key::Numpad('4'),
        Numpad5 => Key::Numpad('5'),
        Numpad6 => Key::Numpad('6'),
        Numpad7 => Key::Numpad('7'),
        Numpad8 => Key::Numpad('8'),
        Numpad9 => Key::Numpad('9'),
        NumpadAdd => Key::Numpad('+'),
        NumpadSubtract => Key::Numpad('-'),
        NumpadMultiply => Key::Numpad('*'),
        NumpadDivide => Key::Numpad('/'),
        NumpadDecimal => Key::Numpad('.'),
        NumpadEnter => Key::NumpadEnter,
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
        Insert => Key::Insert,
        Delete => Key::Delete,
        Home => Key::Home,
        End => Key::End,
        PageUp => Key::PageUp,
        PageDown => Key::PageDown,
        Escape => Key::Escape,
        Backquote => Key::Backquote,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_type_what_belongs_in_a_text_field() {
        use KeyCode::{Backspace, Enter, KeyV};
        let none = ModifiersState::empty();
        let (control, alt) = (ModifiersState::CONTROL, ModifiersState::ALT);
        assert_eq!(typed(none, KeyV, "е"), ['е']);
        assert_eq!(typed(none, Backspace, "\u{7f}"), ['\u{8}']);
        assert_eq!(typed(none, Enter, "\r"), []);
        assert_eq!(typed(control, KeyV, "v"), []);
        assert_eq!(typed(ModifiersState::SUPER, KeyV, "v"), []);
        assert_eq!(typed(control | alt, KeyV, "@"), ['@']);
    }

    #[test]
    fn shortcuts_go_by_the_letter_on_the_key() {
        use KeyCode::{BracketLeft, KeyQ, KeyY, KeyZ, Semicolon};
        let control = ModifiersState::CONTROL;
        let with = |modifiers, code, on_key: &str| {
            shortcut(modifiers, code, &Logical::Character(on_key.into()))
        };
        let typed = |code, on_key| with(control, code, on_key);
        assert_eq!(typed(KeyZ, "z"), Some('Z'));
        // German, French and Dvorak.
        assert_eq!(typed(KeyY, "z"), Some('Z'));
        assert_eq!(typed(KeyZ, "y"), Some('Y'));
        assert_eq!(typed(Semicolon, "ö"), None);
        assert_eq!(typed(Semicolon, "m"), Some('M'));
        assert_eq!(typed(KeyQ, "'"), None);
        // Russian.
        assert_eq!(typed(KeyZ, "я"), Some('Z'));
        assert_eq!(typed(BracketLeft, "х"), None);
        let shift = ModifiersState::SHIFT;
        assert_eq!(with(control | shift, KeyY, "z"), Some('Z'));
        assert_eq!(with(shift, KeyY, "z"), None);
        let (command, on_macos) = (ModifiersState::SUPER, cfg!(target_os = "macos"));
        assert_eq!(with(command, KeyY, "z"), on_macos.then_some('Z'));
        assert_eq!(with(command | shift, KeyZ, "я"), on_macos.then_some('Z'));
        assert_eq!(with(command | ModifiersState::ALT, KeyQ, "q"), None);
        assert_eq!(with(control | ModifiersState::ALT, KeyQ, "q"), None);
        let named = Logical::Named(winit::keyboard::NamedKey::Tab);
        assert_eq!(shortcut(control, KeyCode::Tab, &named), None);
    }

    #[test]
    fn only_the_shortcuts_of_the_system_switch_full_screen() {
        use KeyCode::{Enter, F11, KeyD, KeyF};
        let none = ModifiersState::empty();
        let (control, command) = (ModifiersState::CONTROL, ModifiersState::SUPER);
        let (alt, shift) = (ModifiersState::ALT, ModifiersState::SHIFT);
        let macos = cfg!(target_os = "macos");
        assert_eq!(toggles_fullscreen(control | command, KeyF), macos);
        assert_eq!(toggles_fullscreen(none, F11), !macos);
        assert_eq!(toggles_fullscreen(alt, Enter), !macos);
        for (modifiers, code) in [
            (none, KeyF),
            (command, KeyF),
            (control, KeyF),
            (control | command, KeyD),
            (control | command | shift, KeyF),
            (none, Enter),
            (control | alt, Enter),
            (alt, F11),
        ] {
            assert!(
                !toggles_fullscreen(modifiers, code),
                "{modifiers:?} {code:?}"
            );
        }
    }
}
