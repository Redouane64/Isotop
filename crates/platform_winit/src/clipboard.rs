// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What people copy and paste. The log never says what it is.

#[cfg(target_os = "linux")]
use crate::wayland_clipboard::WaylandClipboard;
use winit::window::Window;

/// Keep it as long as the window: on Linux, programs keep what was copied themselves and
/// hand it out when another one asks. It has to go before the event loop.
#[derive(Default)]
pub struct Clipboard {
    /// Opened when it is needed first.
    system: Option<System>,
}

enum System {
    /// Windows, macOS and X11.
    Shared(arboard::Clipboard),
    #[cfg(target_os = "linux")]
    Wayland(WaylandClipboard),
}

impl Clipboard {
    pub fn text(&mut self, window: &Window) -> Option<String> {
        let text = match self.open(window)? {
            System::Shared(clipboard) => match clipboard.get_text() {
                Ok(text) => text,
                Err(arboard::Error::ContentNotAvailable) => return None,
                Err(error) => {
                    tracing::warn!(%error, "the clipboard can't be read");
                    return None;
                }
            },
            #[cfg(target_os = "linux")]
            System::Wayland(clipboard) => match clipboard.text() {
                Ok(text) => text?,
                Err(error) => {
                    tracing::warn!(%error, "the clipboard can't be read");
                    return None;
                }
            },
        };
        (!text.is_empty()).then_some(text)
    }

    pub fn set_text(&mut self, window: &Window, text: &str) {
        match self.open(window) {
            Some(System::Shared(clipboard)) => {
                if let Err(error) = clipboard.set_text(text) {
                    tracing::warn!(%error, "nothing was copied to the clipboard");
                }
            }
            #[cfg(target_os = "linux")]
            Some(System::Wayland(clipboard)) => {
                if let Err(error) = clipboard.set_text(text) {
                    tracing::warn!(%error, "nothing was copied to the clipboard");
                }
            }
            None => {}
        }
    }

    /// Tries again the next time if it fails.
    fn open(&mut self, window: &Window) -> Option<&mut System> {
        if self.system.is_none() {
            let opened = open(window);
            self.system = opened
                .inspect_err(|error| tracing::warn!(%error, "there is no clipboard"))
                .ok();
        }
        self.system.as_mut()
    }
}

#[cfg_attr(not(target_os = "linux"), expect(unused_variables))]
fn open(window: &Window) -> Result<System, Box<dyn std::error::Error>> {
    #[cfg(target_os = "linux")]
    {
        use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
        if let RawDisplayHandle::Wayland(handle) = window.display_handle()?.as_raw() {
            // SAFETY: the event loop has the connection. The clipboard goes with `Desktop`,
            // when the event loop says that it ends.
            let clipboard = unsafe { WaylandClipboard::new(handle.display.as_ptr()) }?;
            return Ok(System::Wayland(clipboard));
        }
    }
    Ok(System::Shared(arboard::Clipboard::new()?))
}
