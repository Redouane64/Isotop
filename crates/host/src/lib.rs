// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The only crate that knows which renderers exist. Cargo features choose what
//! is compiled in; `open` chooses among those at run time.

use render_api::{Backend, RenderError, Renderer, Target};

/// In order of preference.
pub const BACKENDS: &[Backend] = &[
    #[cfg(feature = "gl")]
    render_gl::BACKEND,
    #[cfg(feature = "soft")]
    render_soft::BACKEND,
];

/// `None` takes the first backend that works here. A named one never falls back.
pub fn open(name: Option<&str>, target: Target) -> Result<Box<dyn Renderer>, RenderError> {
    let mut reasons = Vec::new();
    for backend in BACKENDS.iter().filter(|b| name.is_none_or(|n| n == b.name)) {
        match (backend.create)(target.clone()) {
            Err(RenderError::Unavailable(why)) => {
                tracing::warn!(renderer = backend.name, why, "renderer unavailable");
                reasons.push(format!("{}: {why}", backend.name));
            }
            other => return other,
        }
    }
    if reasons.is_empty() {
        reasons.push("no such renderer in this build".into());
    }
    Err(RenderError::Unavailable(reasons.join("; ")))
}
