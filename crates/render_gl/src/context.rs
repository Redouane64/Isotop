// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Pairs the renderer with the context it draws in.

use crate::GlRenderer;
use crate::offscreen::Offscreen;
use crate::window::Windowed;
use modules::{Module, Provides, RegisterError, Registry};
use render_api::*;

pub const BACKEND: Backend = Backend { name: "gl", create };

/// What to say when the library that gives access to OpenGL can't be opened.
pub const NO_EGL: &str = if cfg!(target_os = "linux") {
    "the system is missing libEGL.so.1. It is in the package libegl1 on Debian and Ubuntu, \
     and in libglvnd-egl on Fedora"
} else {
    "the system has no library called EGL"
};

pub struct GlModule;

impl Module for GlModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "render_gl",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Choice("renderer")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.slot::<Renderers>().0.push(BACKEND);
        Ok(())
    }
}

/// Current for as long as it exists.
enum Context {
    Offscreen { _context: Box<Offscreen> },
    Window(Windowed),
}

/// Field order matters: the renderer frees its objects before the context goes.
struct Attached {
    renderer: GlRenderer,
    context: Context,
}

fn create(target: Target) -> Result<Box<dyn Renderer>, RenderError> {
    let (gl, context, width, height) = match target {
        Target::Offscreen { width, height } => {
            let (gl, context) = Offscreen::create()?;
            let context = Context::Offscreen {
                _context: Box::new(context),
            };
            (gl, context, width, height)
        }
        Target::Window {
            window,
            width,
            height,
        } => {
            let (gl, context) = Windowed::create(window, width, height)?;
            (gl, Context::Window(context), width, height)
        }
    };
    let renderer = GlRenderer::new(gl, width, height)?;
    Ok(Box::new(Attached { renderer, context }))
}

impl Renderer for Attached {
    fn info(&self) -> Info {
        self.renderer.info()
    }
    fn create_mesh(&mut self, data: &MeshData) -> Result<MeshId, RenderError> {
        self.renderer.create_mesh(data)
    }
    fn create_model_mesh(&mut self, data: &ModelMeshData) -> Result<MeshId, RenderError> {
        self.renderer.create_model_mesh(data)
    }
    fn create_texture(&mut self, data: &TextureData) -> Result<TextureId, RenderError> {
        self.renderer.create_texture(data)
    }
    fn update_texture_rows(
        &mut self,
        id: TextureId,
        first_row: u32,
        rgba: &[u8],
    ) -> Result<(), RenderError> {
        self.renderer.update_texture_rows(id, first_row, rgba)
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
    fn present(&mut self) -> Result<(), RenderError> {
        let Context::Window(window) = &self.context else {
            return Ok(());
        };
        window.before_present();
        self.renderer.present()?;
        window.swap()
    }
    fn resize(&mut self, width: u32, height: u32) -> Result<(), RenderError> {
        self.renderer.resize(width, height)?;
        if let Context::Window(window) = &self.context {
            window.resize(width, height);
        }
        Ok(())
    }
    fn capture(&mut self) -> Result<Image, RenderError> {
        self.renderer.capture()
    }
}
