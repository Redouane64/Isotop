// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A context without a window, through CGL. Unlike the window's, it works on
//! any thread.

use cgl::*;
use render_api::RenderError;
use std::ffi::{CStr, CString};
use std::ptr::{null, null_mut};

/// Apple calls this 3.2, but it gives the newest version there is.
const PROFILE_3_2_CORE: CGLPixelFormatAttribute = 0x3200;

pub struct Offscreen {
    context: CGLContextObj,
}

fn check(code: CGLError) -> Result<(), RenderError> {
    if code == kCGLNoError {
        return Ok(());
    }
    // SAFETY: CGL has a constant text for every code.
    let text = unsafe { CStr::from_ptr(CGLErrorString(code)) };
    Err(RenderError::Unavailable(text.to_string_lossy().into()))
}

impl Offscreen {
    pub fn create() -> Result<(glow::Context, Self), RenderError> {
        let attributes = [
            kCGLPFAAllowOfflineRenderers,
            kCGLPFAOpenGLProfile,
            PROFILE_3_2_CORE,
            0,
        ];
        let (mut format, mut formats) = (null_mut(), 0);
        let mut context = null_mut();
        // SAFETY: the attributes end with 0, and the format is used only if CGL made one.
        unsafe {
            check(CGLChoosePixelFormat(
                attributes.as_ptr(),
                &mut format,
                &mut formats,
            ))?;
            // Finding none is not an error to CGL.
            if format.is_null() {
                return Err(RenderError::Unavailable("no OpenGL 3.2 or later".into()));
            }
            let created = CGLCreateContext(format, null_mut(), &mut context);
            CGLDestroyPixelFormat(format);
            check(created)?;
        }
        let guard = Offscreen { context };
        // SAFETY: the context is current from here on, and its functions are in
        // the OpenGL framework, which `cgl` links.
        let gl = unsafe {
            check(CGLSetCurrentContext(context))?;
            glow::Context::from_loader_function(|name| {
                CString::new(name).map_or(null(), |name| {
                    libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()).cast_const()
                })
            })
        };
        Ok((gl, guard))
    }
}

impl Drop for Offscreen {
    fn drop(&mut self) {
        // SAFETY: nothing uses the context after this.
        unsafe {
            CGLSetCurrentContext(null_mut());
            CGLDestroyContext(self.context);
        }
    }
}
