// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A context without a window, through EGL on Linux. Windows has no equivalent,
//! so there only the window target works.

use crate::context::NO_EGL;
use khronos_egl as egl;
use render_api::*;

type Egl = egl::DynamicInstance<egl::EGL1_5>;
const PLATFORM_SURFACELESS_MESA: egl::Enum = 0x31DD;

pub struct Offscreen {
    egl: Egl,
    display: egl::Display,
    context: egl::Context,
}

impl Offscreen {
    fn make_current(&self) -> Result<(), RenderError> {
        self.egl
            .make_current(self.display, None, None, Some(self.context))
            .map_err(|e| RenderError::Device(e.to_string()))
    }
}

impl Drop for Offscreen {
    fn drop(&mut self) {
        let _ = self.egl.make_current(self.display, None, None, None);
        let _ = self.egl.destroy_context(self.display, self.context);
    }
}

impl Offscreen {
    pub fn create() -> Result<(glow::Context, Self), RenderError> {
        let unavailable = |e: egl::Error| RenderError::Unavailable(e.to_string());
        // SAFETY: loads the system's EGL library, whose initialisers we trust.
        let egl = unsafe { Egl::load_required() }.map_err(|error| {
            RenderError::Unavailable(match error {
                egl::LoadError::Library(_) => NO_EGL.into(),
                error => format!("cannot use EGL: {error}"),
            })
        })?;
        // SAFETY: the surfaceless platform takes the default display.
        let display = unsafe {
            egl.get_platform_display(
                PLATFORM_SURFACELESS_MESA,
                egl::DEFAULT_DISPLAY,
                &[egl::ATTRIB_NONE],
            )
        }
        .map_err(unavailable)?;
        egl.initialize(display).map_err(unavailable)?;
        egl.bind_api(egl::OPENGL_API).map_err(unavailable)?;
        let config = egl
            .choose_first_config(
                display,
                &[
                    egl::SURFACE_TYPE,
                    0,
                    egl::RENDERABLE_TYPE,
                    egl::OPENGL_BIT,
                    egl::NONE,
                ],
            )
            .map_err(unavailable)?
            .ok_or_else(|| RenderError::Unavailable("no OpenGL config".into()))?;
        let version = [
            egl::CONTEXT_MAJOR_VERSION,
            3,
            egl::CONTEXT_MINOR_VERSION,
            1,
            egl::NONE,
        ];
        let context = egl
            .create_context(display, config, None, &version)
            .map_err(unavailable)?;
        let guard = Offscreen {
            egl,
            display,
            context,
        };
        guard.make_current()?;
        // SAFETY: the context is current, so its function pointers are valid.
        let gl = unsafe {
            glow::Context::from_loader_function(|name| {
                guard
                    .egl
                    .get_proc_address(name)
                    .map_or(std::ptr::null(), |f| f as *const _)
            })
        };
        Ok((gl, guard))
    }
}
