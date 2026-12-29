// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use objc2_app_kit::{NSColorSpace, NSView};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// Without this, macOS shows our colors in the screen's own color space, which
/// makes them too strong on most Macs.
pub fn use_srgb(window: &Window) {
    let Ok(RawWindowHandle::AppKit(handle)) = window.window_handle().map(|h| h.as_raw()) else {
        return;
    };
    // SAFETY: winit's view lives as long as its window, and this is the main
    // thread, because winit gives out the handle nowhere else.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    if let Some(window) = view.window() {
        window.setColorSpace(Some(&NSColorSpace::sRGBColorSpace()));
    }
}
