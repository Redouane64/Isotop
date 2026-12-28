// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The parts of the screenshot program that its tests need as well.

use modules::Module;

/// What this program is made of. Renderers are in order of preference, and Cargo
/// features leave them out.
pub const MODULES: &[&dyn Module] = &[
    #[cfg(feature = "gl")]
    &render_gl::GlModule,
    #[cfg(feature = "soft")]
    &render_soft::SoftModule,
    &map_text::TextModule,
];
