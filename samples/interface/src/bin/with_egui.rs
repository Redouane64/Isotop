// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The panel with egui, drawn by the engine's own renderers: `overlay` turns what
//! egui wants to show into a `render_api::Overlay`.

use egui::epaint::{ImageData, Primitive};
use egui::{Event, Modifiers, PointerButton, TextureId as EguiTexture, pos2, vec2};
use interface_samples::{SIZE, open};
use map_api::Entity;
use render_api::{Overlay, OverlayPart, OverlayVertex, Renderer, TextureData, TextureId, Wrap};
use std::collections::HashMap;

fn panels(ui: &mut egui::Ui, entities: &mut [Entity], chosen: &mut usize) {
    egui::Panel::left("entities")
        .default_size(220.0)
        .show(ui, |ui| {
            ui.heading("Entities");
            egui::ScrollArea::vertical().show(ui, |ui| {
                for (i, entity) in entities.iter().enumerate() {
                    ui.selectable_value(chosen, i, title(entity));
                }
            });
        });
    egui::Panel::right("properties")
        .default_size(280.0)
        .show(ui, |ui| {
            let entity = &mut entities[*chosen];
            ui.heading(&entity.type_name);
            egui::Grid::new("form").num_columns(2).show(ui, |ui| {
                for (name, value) in &mut entity.properties {
                    let label = ui.label(name.as_str());
                    // The engine knows the kind of each property.
                    if value == "true" || value == "false" {
                        let mut on = value == "true";
                        ui.checkbox(&mut on, "").labelled_by(label.id);
                        *value = on.to_string();
                    } else if let Ok(mut number) = value.parse::<f32>() {
                        let drag = egui::DragValue::new(&mut number).speed(0.1);
                        ui.add(drag).labelled_by(label.id);
                        *value = number.to_string();
                    } else {
                        ui.text_edit_singleline(value).labelled_by(label.id);
                    }
                    ui.end_row();
                }
            });
        });
}

fn title(entity: &Entity) -> String {
    let name = entity.properties.iter().find(|(key, _)| key == "name");
    let name = name.map_or("", |(_, name)| name);
    format!("{} {name}", entity.type_name)
}

/// The textures of egui, whole, because our renderers can't change a part of one.
#[derive(Default)]
struct Textures(HashMap<EguiTexture, (egui::ColorImage, Option<TextureId>)>);

impl Textures {
    fn update(&mut self, mut delta: egui::TexturesDelta, renderer: &mut dyn Renderer) {
        let changes = std::mem::take(&mut delta.set).into_iter();
        for (id, change) in changes.flat_map(|(id, all)| all.into_iter().map(move |c| (id, c))) {
            let ImageData::Color(part) = change.image;
            let (image, shown) = self.0.entry(id).or_insert_with(|| ((*part).clone(), None));
            match change.pos {
                None => *image = (*part).clone(),
                Some([left, top]) => {
                    let [width, height] = part.resolution();
                    for (x, y) in (0..height).flat_map(|y| (0..width).map(move |x| (x, y))) {
                        image[(left + x, top + y)] = part[(x, y)];
                    }
                }
            }
            let rgba: Vec<u8> = image
                .pixels()
                .iter()
                .flat_map(|c| c.to_srgba_unmultiplied())
                .collect();
            let new = renderer.create_texture(&TextureData {
                width: image.resolution()[0] as u32,
                height: image.resolution()[1] as u32,
                rgba: &rgba,
                wrap: Wrap::Clamp,
                has_smaller: false,
            });
            if let Some(old) = shown.replace(new.unwrap()) {
                renderer.destroy_texture(old);
            }
        }
    }

    fn overlay(&self, primitives: Vec<egui::ClippedPrimitive>) -> Overlay {
        let mut overlay = Overlay::default();
        for primitive in primitives {
            let Primitive::Mesh(mesh) = primitive.primitive else {
                continue;
            };
            let first = overlay.vertices.len() as u32;
            let start = overlay.indices.len() as u32;
            overlay
                .indices
                .extend(mesh.indices.iter().map(|i| i + first));
            overlay
                .vertices
                .extend(mesh.vertices.iter().map(|v| OverlayVertex {
                    position: [v.pos.x, v.pos.y],
                    uv: [v.uv.x, v.uv.y],
                    color: v.color.to_srgba_unmultiplied(),
                }));
            let clip = primitive.clip_rect;
            let clip = [clip.min.x, clip.min.y, clip.max.x, clip.max.y];
            overlay.parts.push(OverlayPart {
                texture: self.0[&mesh.texture_id].1.unwrap(),
                clip: clip.map(|n| n.round().max(0.0) as u32),
                indices: start..overlay.indices.len() as u32,
            });
        }
        overlay
    }
}

fn main() {
    let mut sample = open();
    let mut entities = sample.map.entities.clone();
    let mut chosen = 0;
    let context = egui::Context::default();
    let mut textures = Textures::default();
    let click = |x, y| {
        let press = |pressed| Event::PointerButton {
            pos: pos2(x, y),
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        vec![Event::PointerMoved(pos2(x, y)), press(true), press(false)]
    };
    let still = || vec![Event::PointerMoved(pos2(600.0, 400.0))];
    let mut overlay = Overlay::default();
    for (i, events) in [vec![], click(60.0, 58.0), still(), still(), still()]
        .into_iter()
        .enumerate()
    {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                pos2(0.0, 0.0),
                vec2(SIZE[0] as f32, SIZE[1] as f32),
            )),
            time: Some(i as f64),
            events,
            ..Default::default()
        };
        let output = context.run_ui(input, |ui| panels(ui, &mut entities, &mut chosen));
        textures.update(output.textures_delta, sample.renderer.as_mut());
        let primitives = context.tessellate(output.shapes, output.pixels_per_point);
        overlay = textures.overlay(primitives);
    }
    sample.save(&overlay, "with_egui.png");
    println!("{:?}", entities[chosen]);
}
