// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A platform without a screen: it plays a script of input at a fixed frame
//! rate, as fast as the computer can go. Its clock stands still while the app
//! loads something. For tests and coding agents.

use modules::{Module, Provides, RegisterError, Registry};
use platform_api::*;
use render_api::Target;
use std::ops::Range;
use std::time::Duration;

#[derive(Clone)]
pub struct Scripted {
    pub frame_time: Duration,
    /// The app is stopped after this many frames.
    pub frames: u32,
    /// Each event is sent just before the frame it is listed with.
    pub events: Vec<(u32, Event)>,
    /// What `Window::scale` returns.
    pub scale: f32,
}

impl Module for Scripted {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "platform_test",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Only("platform")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.provide::<Box<dyn Platform>>(Box::new(self.clone()))
    }
}

struct Offscreen {
    width: u32,
    height: u32,
    scale: f32,
    /// Its own, so that tests don't change that of the computer.
    clipboard: Option<String>,
    is_unsaved: bool,
}

impl Window for Offscreen {
    fn target(&self) -> Target {
        Target::Offscreen {
            width: self.width,
            height: self.height,
        }
    }
    fn scale(&self) -> f32 {
        self.scale
    }
    fn set_title(&mut self, _title: &str) {}
    fn set_unsaved(&mut self, is_unsaved: bool) {
        self.is_unsaved = is_unsaved;
    }
    fn is_unsaved(&self) -> bool {
        self.is_unsaved
    }
    fn capture_mouse(&mut self, _captured: bool) {}
    fn clipboard(&mut self) -> Option<String> {
        self.clipboard.clone()
    }
    fn set_clipboard(&mut self, text: &str) {
        self.clipboard = Some(text.into());
    }
}

impl Platform for Scripted {
    fn run(
        self: Box<Self>,
        options: WindowOptions,
        app: &mut dyn App,
    ) -> Result<(), PlatformError> {
        let interrupted = Interrupted {
            script: *self,
            unseen: Vec::new(),
            freezes: Vec::new(),
        };
        Box::new(interrupted).run(options, app)
    }
}

/// The same, but nobody sees the window for a while, or the whole program stands still.
#[derive(Clone)]
pub struct Interrupted {
    pub script: Scripted,
    /// Instead of these frames, the app hears that nobody sees them.
    pub unseen: Vec<Range<u32>>,
    /// Before these frames, this much time passes in which nothing runs, as if the computer
    /// slept.
    pub freezes: Vec<(u32, Duration)>,
}

impl Module for Interrupted {
    fn info(&self) -> modules::Info {
        self.script.info()
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.provide::<Box<dyn Platform>>(Box::new(self.clone()))
    }
}

impl Platform for Interrupted {
    fn run(
        self: Box<Self>,
        options: WindowOptions,
        app: &mut dyn App,
    ) -> Result<(), PlatformError> {
        let script = &self.script;
        let mut window = Offscreen {
            width: options.width,
            height: options.height,
            scale: script.scale,
            clipboard: None,
            is_unsaved: false,
        };
        app.start(&mut window).map_err(PlatformError::App)?;
        for frame in 0..script.frames {
            for &(_, event) in script.events.iter().filter(|(at, _)| *at == frame) {
                if let Event::Resized { width, height } = event {
                    (window.width, window.height) = (width, height);
                }
                if app.event(&mut window, event).map_err(PlatformError::App)? == Flow::Exit {
                    return Ok(());
                }
            }
            let frozen = self.freezes.iter().filter(|(at, _)| *at <= frame);
            let frozen: Duration = frozen.map(|(_, time)| *time).sum();
            let now = script.frame_time * frame + frozen;
            if self.unseen.iter().any(|frames| frames.contains(&frame)) {
                if app.unseen(&mut window, now).map_err(PlatformError::App)? == Flow::Exit {
                    return Ok(());
                }
                continue;
            }
            loop {
                if app.frame(&mut window, now).map_err(PlatformError::App)? == Flow::Exit {
                    return Ok(());
                }
                if !app.is_loading() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        Ok(())
    }
}
