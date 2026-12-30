// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The panel with the engine's own `ui`.

use glam::vec2;
use interface_samples::{SIZE, open};
use map_api::Entity;
use platform_api::{Event, Key, MouseButton};
use ui::{Color, Rect, TextStyle, Ui};

const PANEL: Color = [24, 27, 33, 245];
const DIM: Color = [150, 158, 170, 255];

fn heading(ui: &mut Ui, panel: &mut Rect, text: &str) {
    let style = TextStyle {
        color: DIM,
        ..Default::default()
    };
    ui.text(panel.cut_top(24.0), text, &style);
}

fn panels(ui: &mut Ui, screen: Rect, entities: &mut [Entity], chosen: &mut usize) {
    let mut list = screen.place(vec2(0.0, 0.0), vec2(220.0, screen.size().y));
    ui.fill(list, PANEL);
    list = list.shrink(8.0);
    heading(ui, &mut list, "Entities");
    for (i, entity) in entities.iter().enumerate() {
        let row = list.cut_top(28.0);
        if ui.button(&format!("entity {i}"), row.shrink(1.0), &title(entity)) {
            *chosen = i;
        }
    }
    let mut form = screen.place(vec2(1.0, 0.0), vec2(280.0, screen.size().y));
    ui.fill(form, PANEL);
    form = form.shrink(8.0);
    let entity = &mut entities[*chosen];
    heading(ui, &mut form, &entity.type_name);
    for (name, value) in &mut entity.properties {
        let mut row = form.cut_top(36.0);
        ui.text(row.shrink(6.0), name, &TextStyle::default());
        row.min.x += 90.0;
        ui.text_field(&format!("property {name}"), row.shrink(2.0), value, 64);
    }
}

fn title(entity: &Entity) -> String {
    let name = entity.properties.iter().find(|(key, _)| key == "name");
    let name = name.map_or("", |(_, name)| name);
    format!("{} {name}", entity.type_name)
}

fn main() {
    let mut sample = open();
    let mut entities = sample.map.entities.clone();
    let mut chosen = 0;
    let mut ui = Ui::new();
    // Chooses the second entity, then types in its third field.
    let click = |x, y| {
        let press = |pressed| Event::MouseButton {
            button: MouseButton::Left,
            pressed,
        };
        vec![Event::PointerMoved { x, y }, press(true), press(false)]
    };
    let typed = vec![
        Event::Key {
            key: Key::Backspace,
            pressed: true,
        },
        Event::Typed('\u{8}'),
        Event::Typed('5'),
    ];
    for events in [
        vec![],
        click(80.0, 72.0),
        click(1200.0, 125.0),
        typed,
        vec![],
        vec![],
    ] {
        for event in &events {
            ui.event(event);
        }
        let screen = ui.begin(SIZE, 1.0);
        panels(&mut ui, screen, &mut entities, &mut chosen);
        ui.finish(sample.renderer.as_mut()).unwrap();
    }
    let screen = ui.begin(SIZE, 1.0);
    panels(&mut ui, screen, &mut entities, &mut chosen);
    let overlay = ui.finish(sample.renderer.as_mut()).unwrap();
    let overlay = overlay.clone();
    sample.save(&overlay, "own.png");
    println!("{:?}", entities[chosen]);
}
