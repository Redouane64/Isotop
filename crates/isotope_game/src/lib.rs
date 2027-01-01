// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the game is made of. Tests run it with other modules.

pub use game_start::{
    Games, Options, Shell, UntoldCrash, Visits, load_map, local_server, prepare, start,
};
use modules::Module;

/// What the game is made of. Renderers are in order of preference, and Cargo
/// features leave them and the scripting language out.
pub const MODULES: &[&dyn Module] = &[
    #[cfg(feature = "gl")]
    &render_gl::GlModule,
    #[cfg(feature = "soft")]
    &render_soft::SoftModule,
    &platform_winit::WinitModule,
    &controllers::ControllersModule,
    &audio_device::DeviceModule,
    &audio_mixer::MixerModule,
    &net_udp::UdpModule,
    &net_noise::NoiseModule,
    &net_memory::MemoryModule,
    &physics_classic::ClassicModule,
    &rigid_small::SmallModule,
    &map_text::TextModule,
    &material_toml::MaterialModule,
    &texture_jpeg::JpegModule,
    &texture_png::PngModule,
    &sound_wav::WavModule,
    &music_ogg::OggModule,
    &model_gltf::GltfModule,
    &model_reduce::LighterModule,
    &ui::FontModule,
    &mechanisms::MechanismsModule,
    &body_poses::BodyPosesModule,
    &pushables::PushablesModule,
    &cameras::CamerasModule,
    &console::ConsoleModule,
    // `main` has to call `script_process::serve` first.
    &script_process::ProcessModule,
    #[cfg(feature = "luau")]
    &script_luau::LuauModule,
];
