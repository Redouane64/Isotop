// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A context without a window, through EGL on Linux. Windows and macOS get
//! theirs with the platform module.

use crate::GlRenderer;
use khronos_egl as egl;
use render_api::*;

pub const BACKEND: Backend = Backend { name: "gl", create };

type Egl = egl::DynamicInstance<egl::EGL1_5>;
const PLATFORM_SURFACELESS_MESA: egl::Enum = 0x31DD;

/// Field order matters: the renderer frees its objects before the context goes.
struct Offscreen {
    renderer: GlRenderer,
    _context: ContextGuard,
}

struct ContextGuard {
    egl: Egl,
    display: egl::Display,
    context: egl::Context,
}

impl ContextGuard {
    fn make_current(&self) -> Result<(), RenderError> {
        self.egl
            .make_current(self.display, None, None, Some(self.context))
            .map_err(|e| RenderError::Device(e.to_string()))
    }
}

impl Drop for ContextGuard {
    fn drop(&mut self) {
        let _ = self.egl.make_current(self.display, None, None, None);
        let _ = self.egl.destroy_context(self.display, self.context);
    }
}

fn create(target: Target) -> Result<Box<dyn Renderer>, RenderError> {
    let Target::Offscreen { width, height } = target;
    let unavailable = |e: egl::Error| RenderError::Unavailable(e.to_string());
    // SAFETY: loads the system's EGL library, whose initialisers we trust.
    let egl = unsafe { Egl::load_required() }
        .map_err(|e| RenderError::Unavailable(format!("cannot load EGL: {e}")))?;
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
    let guard = ContextGuard {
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
    let renderer = GlRenderer::new(gl, width, height)?;
    Ok(Box::new(Offscreen {
        renderer,
        _context: guard,
    }))
}

impl Renderer for Offscreen {
    fn info(&self) -> Info {
        self.renderer.info()
    }
    fn create_mesh(&mut self, data: &MeshData) -> Result<MeshId, RenderError> {
        self.renderer.create_mesh(data)
    }
    fn create_texture(&mut self, data: &TextureData) -> Result<TextureId, RenderError> {
        self.renderer.create_texture(data)
    }
    fn destroy_mesh(&mut self, id: MeshId) {
        self.renderer.destroy_mesh(id);
    }
    fn destroy_texture(&mut self, id: TextureId) {
        self.renderer.destroy_texture(id);
    }
    fn render(&mut self, frame: &Frame) -> Result<(), RenderError> {
        self.renderer.render(frame)
    }
    fn capture(&mut self) -> Result<Image, RenderError> {
        self.renderer.capture()
    }
}
