// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A program of its own: the real game, on another list of modules, so that it
//! needs no screen, no graphics card and no network.

use isotope_game::{Options, start};
use modules::{Module, assemble};
use platform_api::{Platform, WindowOptions};
use platform_test::Scripted;
use std::collections::HashSet;
use std::time::Duration;

const MODULES: &[&dyn Module] = &[
    &render_soft::SoftModule,
    &Scripted {
        frame_time: Duration::from_millis(16),
        frames: 20,
        events: Vec::new(),
    },
    &net_memory::MemoryModule,
    &physics_classic::ClassicModule,
    &map_text::TextModule,
];

#[test]
fn the_game_runs_on_other_modules() {
    let mut registry = assemble(MODULES).unwrap();
    let mut client = start(&mut registry, Options::default(), |_| {}).unwrap();
    let platform: Box<dyn Platform> = registry.take().unwrap();
    let window = WindowOptions {
        title: String::new(),
        width: 160,
        height: 90,
    };
    platform.run(window, &mut client).unwrap();
    assert!(client.session().player().is_some());
    let picture = client.capture().unwrap().unwrap();
    let colors: HashSet<_> = picture.rgba.as_chunks::<4>().0.iter().collect();
    assert!(
        colors.len() > 100,
        "the picture has {} colors",
        colors.len()
    );
}

#[test]
fn a_module_that_is_left_out_is_named_at_startup() {
    let error = |modules: &[&dyn Module], options| {
        let mut registry = assemble(modules).unwrap();
        start(&mut registry, options, |_| {})
            .err()
            .unwrap()
            .to_string()
    };
    for (left_out, needed) in [
        (0, "render_api::Renderers"),
        (2, "net_api::LocalNetwork"),
        (3, "physics_api::Backend"),
        (4, "map_api::Format"),
    ] {
        let mut modules = MODULES.to_vec();
        modules.remove(left_out);
        assert_eq!(
            error(&modules, Options::default()),
            format!("no module in the list registered a `{needed}`")
        );
    }
    let online = Options {
        connect: Some("127.0.0.1".into()),
        ..Options::default()
    };
    assert_eq!(
        error(MODULES, online),
        "no module in the list registered a `net_api::OnlineNetwork`"
    );
}

#[test]
fn the_modules_of_the_real_game_fit_together() {
    let mut registry = assemble(isotope_game::MODULES).unwrap();
    assert!(registry.take::<Box<dyn Platform>>().is_ok());
    start(&mut registry, Options::default(), |_| {}).unwrap();
}
