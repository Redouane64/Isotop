// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A context that draws to a window: WGL on Windows, CGL on macOS, EGL elsewhere.

use crate::context::NO_EGL;
use glutin::config::{ConfigSurfaceTypes, ConfigTemplateBuilder};
use glutin::context::{
    ContextApi, ContextAttributesBuilder, NotCurrentGlContext, PossiblyCurrentContext,
    PossiblyCurrentGlContext, Version,
};
use glutin::display::{Display, DisplayApiPreference, GetGlDisplay, GlDisplay};
use glutin::error::{Error, ErrorKind};
use glutin::surface::{GlSurface, Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface};
use render_api::*;
use std::ffi::CString;
use std::fmt;
use std::num::NonZeroU32;
use std::sync::Arc;

/// Field order matters: the window must outlive what draws to it.
pub struct Windowed {
    surface: Surface<WindowSurface>,
    context: PossiblyCurrentContext,
    window: Arc<dyn NativeWindow>,
}

impl Drop for Windowed {
    /// Otherwise some drivers keep the surface for now, and the window can't get another.
    fn drop(&mut self) {
        let _ = self.context.make_not_current_in_place();
    }
}

impl Windowed {
    pub fn before_present(&self) {
        self.window.before_present();
    }

    pub fn swap(&self) -> Result<(), RenderError> {
        self.surface
            .swap_buffers(&self.context)
            .map_err(|e| RenderError::Device(e.to_string()))
    }

    pub fn resize(&self, width: u32, height: u32) {
        if let (Some(w), Some(h)) = (NonZeroU32::new(width), NonZeroU32::new(height)) {
            self.surface.resize(&self.context, w, h);
        }
    }

    pub fn create(
        window: Arc<dyn NativeWindow>,
        width: u32,
        height: u32,
    ) -> Result<(glow::Context, Self), RenderError> {
        let too_old = |why: &dyn fmt::Display| {
            RenderError::Unavailable(format!(
                "{why}. It needs OpenGL 3.1, which a newer graphics driver may have"
            ))
        };
        let unavailable = |error: Error| too_old(&error);
        let no_display = |error: Error| match error.error_kind() {
            ErrorKind::NotFound if cfg!(target_os = "linux") => {
                RenderError::Unavailable(NO_EGL.into())
            }
            _ => unavailable(error),
        };
        let no_handle = |e| RenderError::Unavailable(format!("the window has no handle: {e}"));
        let raw_window = window.window_handle().map_err(no_handle)?.as_raw();
        let raw_display = window.display_handle().map_err(no_handle)?.as_raw();
        let (Some(w), Some(h)) = (NonZeroU32::new(width), NonZeroU32::new(height)) else {
            return Err(RenderError::InvalidData("target size out of range"));
        };

        #[cfg(windows)]
        let api = DisplayApiPreference::Wgl(Some(raw_window));
        #[cfg(target_os = "macos")]
        let api = DisplayApiPreference::Cgl;
        #[cfg(not(any(windows, target_os = "macos")))]
        let api = DisplayApiPreference::Egl;

        // SAFETY: `Windowed` keeps the window, and with it both handles, alive for
        // longer than everything created from them here.
        unsafe {
            let display = Display::new(raw_display, api).map_err(no_display)?;
            // The renderer draws to its own framebuffer, so the window needs no
            // depth buffer.
            let template = ConfigTemplateBuilder::new()
                .with_surface_type(ConfigSurfaceTypes::WINDOW)
                .with_depth_size(0)
                .with_stencil_size(0)
                .compatible_with_native_window(raw_window)
                .build();
            let config = display
                .find_configs(template)
                .map_err(unavailable)?
                .next()
                .ok_or_else(|| too_old(&"it can't draw to this window"))?;

            // macOS has nothing between 2.1 and 3.2; older cards stop at 3.1.
            let context = [(3, 2), (3, 1)]
                .iter()
                .map(|&(major, minor)| {
                    let attributes = ContextAttributesBuilder::new()
                        .with_context_api(ContextApi::OpenGl(Some(Version::new(major, minor))))
                        .build(Some(raw_window));
                    display.create_context(&config, &attributes)
                })
                .reduce(|first, second| first.or(second))
                .expect("the list of versions is not empty")
                .map_err(unavailable)?;

            let attributes =
                SurfaceAttributesBuilder::<WindowSurface>::new().build(raw_window, w, h);
            let surface = display
                .create_window_surface(&config, &attributes)
                .map_err(unavailable)?;
            let context = context.make_current(&surface).map_err(unavailable)?;
            let interval = match window.keeps_pace() {
                true => SwapInterval::DontWait,
                false => SwapInterval::Wait(NonZeroU32::MIN),
            };
            // Without vertical sync the game still runs, only less smoothly.
            if let Err(error) = surface.set_swap_interval(&context, interval) {
                tracing::warn!(%error, ?interval, "the driver keeps its own pace");
            }

            let loader = context.display();
            let gl = glow::Context::from_loader_function(|name| {
                CString::new(name).map_or(std::ptr::null(), |name| loader.get_proc_address(&name))
            });
            let windowed = Windowed {
                surface,
                context,
                window,
            };
            Ok((gl, windowed))
        }
    }
}
