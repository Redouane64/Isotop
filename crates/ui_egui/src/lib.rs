// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The interface of tools, made with egui and drawn by any of our renderers.
//! `docs/editor.md` says why. Games use the crate `ui`.

mod icons;

use egui::epaint::{ClippedShape, ImageData, Primitive};
use egui::{
    ClippedPrimitive, ColorImage, CursorIcon, FontData, FontDefinitions, FontFamily, LayerId,
    Modifiers, Order, PointerButton, Pos2, RawInput, Rect, TextureId as Picture, TexturesDelta,
    ViewportId, pos2, vec2,
};
use platform_api::{Event, Key, MouseButton, PointerShape};
use render_api::{
    Overlay, OverlayPart, OverlayVertex, RenderError, Renderer, TextureData, TextureId, Wrap,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

pub use egui;
pub use icons::Icon;

type Pictures = HashMap<Picture, (ColorImage, Option<TextureId>)>;

pub struct Egui {
    context: egui::Context,
    /// Of the next frame.
    events: Vec<egui::Event>,
    modifiers: Modifiers,
    /// In pixels.
    pointer: Pos2,
    /// Of the window, in pixels.
    size: [u32; 2],
    scale: f32,
    /// When egui wants to draw again, even if nothing happens until then.
    due: Option<Duration>,
    /// The pictures of egui, whole, because renderers can't change part of one.
    pictures: Pictures,
    overlay: Overlay,
    pointer_shape: PointerShape,
    /// The texts of the last frame with their places in pixels, if someone watches them.
    places: Vec<(String, Rect)>,
}

impl Default for Egui {
    fn default() -> Self {
        let context = egui::Context::default();
        let mut fonts = FontDefinitions::empty();
        for (name, file) in ["sans", "arabic"].into_iter().zip(ui::OWN_FONTS) {
            let data = Arc::new(FontData::from_static(file));
            fonts.font_data.insert(name.into(), data);
            for family in [FontFamily::Proportional, FontFamily::Monospace] {
                fonts.families.entry(family).or_default().push(name.into());
            }
        }
        // First, so that the others only fill in what it lacks.
        let mono = FontData::from_static(include_bytes!("../fonts/jetbrains-mono.ttf"));
        fonts.font_data.insert("mono".into(), Arc::new(mono));
        let family = fonts.families.entry(FontFamily::Monospace).or_default();
        family.insert(0, "mono".into());
        let icons = FontData::from_static(include_bytes!("../fonts/lucide.ttf"));
        fonts.font_data.insert(Icon::FAMILY.into(), Arc::new(icons));
        let family = FontFamily::Name(Icon::FAMILY.into());
        fonts.families.insert(family, vec![Icon::FAMILY.into()]);
        context.set_fonts(fonts);
        Self {
            context,
            events: Vec::new(),
            modifiers: Modifiers::NONE,
            pointer: Pos2::ZERO,
            size: [0; 2],
            scale: 1.0,
            due: None,
            pictures: HashMap::new(),
            overlay: Overlay::default(),
            pointer_shape: PointerShape::default(),
            places: Vec::new(),
        }
    }
}

impl Egui {
    /// Pass every event that is not for something else, such as looking around.
    pub fn event(&mut self, event: &Event) {
        let event = match *event {
            Event::PointerMoved { x, y } => {
                self.pointer = pos2(x, y);
                egui::Event::PointerMoved(self.in_points())
            }
            Event::MouseButton { button, pressed } => egui::Event::PointerButton {
                pos: self.in_points(),
                button: match button {
                    MouseButton::Left => PointerButton::Primary,
                    MouseButton::Right => PointerButton::Secondary,
                    MouseButton::Middle => PointerButton::Middle,
                    MouseButton::Back => PointerButton::Extra1,
                    MouseButton::Forward => PointerButton::Extra2,
                },
                pressed,
                modifiers: self.modifiers,
            },
            Event::Scrolled { dx, dy } => egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(dx, dy) / self.scale,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: self.modifiers,
            },
            Event::Typed(c) if !c.is_control() => egui::Event::Text(c.into()),
            // By the letter on the key, not by its position.
            Event::Shortcut(letter) => {
                let press = self.key(Key::Letter(letter), true);
                self.events.push(press);
                self.key(Key::Letter(letter), false)
            }
            // `Shortcut` comes too.
            Event::Key {
                key: Key::Letter(_),
                pressed: true,
            } if self.modifiers.ctrl => return,
            Event::Key { key, pressed } => {
                match key {
                    Key::Shift => self.modifiers.shift = pressed,
                    Key::Alt => self.modifiers.alt = pressed,
                    Key::Control => {
                        self.modifiers.ctrl = pressed;
                        self.modifiers.command = pressed;
                    }
                    _ => {}
                }
                self.key(key, pressed)
            }
            Event::FocusLost => {
                self.modifiers = Modifiers::NONE;
                self.events
                    .push(egui::Event::ModifiersChanged(self.modifiers));
                egui::Event::PointerGone
            }
            _ => return,
        };
        self.events.push(event);
    }

    fn key(&self, key: Key, pressed: bool) -> egui::Event {
        match translated(key) {
            Some(key) => egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: self.modifiers,
            },
            None => egui::Event::ModifiersChanged(self.modifiers),
        }
    }

    /// Whether keys go to a text field.
    pub fn is_writing(&self) -> bool {
        self.context.text_edit_focused()
    }

    /// Whether a button of the mouse is held.
    pub fn is_pressed(&self) -> bool {
        self.context.input(|input| input.pointer.any_down())
    }

    /// Whether a menu or a list of choices is open.
    pub fn has_menu(&self) -> bool {
        egui::Popup::is_any_open(&self.context)
    }

    /// Remembers from now on where every widget is, for tests.
    pub fn watch_places(&self) {
        self.context.enable_accesskit();
    }

    /// The middle of the widget with this text, or this hint in an empty field, in pixels.
    /// In an open menu, it comes before the same text behind it. An error if there is
    /// none, or more than one.
    pub fn place_of(&self, text: &str) -> Result<[f32; 2], String> {
        let is_meant = |other: &&(String, Rect)| other.0 == text;
        let is_in_menu = |(_, place): &(String, Rect)| {
            let layer = self.context.layer_id_at(place.center() / self.scale);
            layer.is_some_and(|layer| layer.order > Order::Middle)
        };
        let has_menu = self.places.iter().filter(is_meant).any(is_in_menu);
        let found = self.places.iter().filter(is_meant);
        let mut found = found.filter(|place| !has_menu || is_in_menu(place));
        match (found.next(), found.next()) {
            (Some((_, place)), None) => Ok(place.center().into()),
            (None, _) => {
                let texts: Vec<_> = self.places.iter().map(|(other, _)| other).collect();
                Err(format!("no {text:?} among {texts:?}"))
            }
            _ => Err(format!("more than one {text:?}")),
        }
    }

    /// How long the last frame can stay, unless there are events. None if forever.
    pub fn rest(&self, now: Duration) -> Option<Duration> {
        Some(self.due?.saturating_sub(now))
    }

    fn in_points(&self) -> Pos2 {
        self.pointer / self.scale
    }

    /// Draws one frame. `size` is that of the window in pixels, and `scale` how
    /// many of them a point has. Pass the result on in `render_api::Frame`.
    pub fn show(
        &mut self,
        renderer: &mut dyn Renderer,
        size: [u32; 2],
        scale: f32,
        now: Duration,
        content: impl FnMut(&mut egui::Ui),
    ) -> Result<&Overlay, RenderError> {
        if (self.size, self.scale) != (size, scale) {
            // Some parts only fit into their new place in the frame after this one.
            self.context.request_repaint();
        }
        (self.size, self.scale) = (size, scale);
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                vec2(size[0] as f32, size[1] as f32) / scale,
            )),
            time: Some(now.as_secs_f64()),
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        let window = input.viewports.entry(ViewportId::ROOT).or_default();
        window.native_pixels_per_point = Some(scale);
        let mut output = self.context.run_ui(input, content);
        self.pointer_shape = pointer_shape(output.platform_output.cursor_icon);
        self.places =
            output
                .platform_output
                .accesskit_update
                .take()
                .map_or_else(Vec::new, |tree| {
                    let nodes = tree.nodes.iter();
                    nodes
                        .filter_map(|(_, node)| {
                            Some((text_of(node)?, place(node.bounds()?, scale)))
                        })
                        .collect()
                });
        let window = output.viewport_output.get(&ViewportId::ROOT);
        self.due = window.and_then(|window| now.checked_add(window.repaint_delay));
        let mut changes = std::mem::take(&mut output.textures_delta);
        self.change_pictures(&mut changes, renderer)?;
        let shapes = std::mem::take(&mut output.shapes);
        let primitives = self.context.tessellate(shapes, output.pixels_per_point);
        draw(
            &mut self.overlay,
            &self.pictures,
            primitives,
            output.pixels_per_point,
        );
        for id in std::mem::take(&mut changes.free) {
            if let Some((_, Some(shown))) = self.pictures.remove(&id) {
                renderer.destroy_texture(shown);
            }
        }
        Ok(&self.overlay)
    }

    /// What the last frame wants the pointer to look like, for `Window::set_pointer`.
    pub fn pointer_shape(&self) -> PointerShape {
        self.pointer_shape
    }

    /// The last frame, as `show` returned it.
    pub fn overlay(&self) -> &Overlay {
        &self.overlay
    }

    fn change_pictures(
        &mut self,
        changes: &mut TexturesDelta,
        renderer: &mut dyn Renderer,
    ) -> Result<(), RenderError> {
        for (id, changes) in std::mem::take(&mut changes.set) {
            for change in changes {
                let ImageData::Color(part) = change.image;
                let picture = self.pictures.entry(id);
                let (image, _) = picture.or_insert_with(|| ((*part).clone(), None));
                let Some([left, top]) = change.pos else {
                    *image = (*part).clone();
                    continue;
                };
                let [width, height] = part.resolution();
                for (x, y) in (0..height).flat_map(|y| (0..width).map(move |x| (x, y))) {
                    image[(left + x, top + y)] = part[(x, y)];
                }
            }
            let Some((image, shown)) = self.pictures.get_mut(&id) else {
                continue;
            };
            let pixels = image.pixels().iter();
            let rgba: Vec<u8> = pixels.flat_map(|c| c.to_srgba_unmultiplied()).collect();
            let [width, height] = image.resolution().map(|n| n as u32);
            let new = renderer.create_texture(&TextureData {
                width,
                height,
                rgba: &rgba,
                wrap: Wrap::Clamp,
                has_smaller: false,
            })?;
            if let Some(old) = shown.replace(new) {
                renderer.destroy_texture(old);
            }
        }
        Ok(())
    }

    /// The same as `overlay`, of only what [`behind_popups`] found in that frame.
    pub fn overlay_of(&self, shapes: Vec<ClippedShape>) -> Overlay {
        let mut overlay = Overlay::default();
        let primitives = self.context.tessellate(shapes, self.scale);
        draw(&mut overlay, &self.pictures, primitives, self.scale);
        overlay
    }
}

/// Everything drawn so far in this frame, except menus, hints and whatever else is in
/// front of the panels.
pub fn behind_popups(context: &egui::Context) -> Vec<ClippedShape> {
    context.graphics(|layers| {
        let list = layers.get(LayerId::background());
        list.map_or_else(Vec::new, |list| list.all_entries().cloned().collect())
    })
}

fn draw(overlay: &mut Overlay, pictures: &Pictures, primitives: Vec<ClippedPrimitive>, scale: f32) {
    let Overlay {
        vertices,
        indices,
        parts,
    } = overlay;
    vertices.clear();
    indices.clear();
    parts.clear();
    for ClippedPrimitive {
        clip_rect,
        primitive,
    } in primitives
    {
        // Nothing here asks egui to call us back while it draws.
        let Primitive::Mesh(mesh) = primitive else {
            continue;
        };
        let Some((_, Some(texture))) = pictures.get(&mesh.texture_id) else {
            continue;
        };
        let (first, start) = (vertices.len() as u32, indices.len() as u32);
        indices.extend(mesh.indices.iter().map(|i| i + first));
        let furthest = Overlay::MAX_POSITION;
        vertices.extend(mesh.vertices.iter().map(|vertex| OverlayVertex {
            position: [vertex.pos.x, vertex.pos.y].map(|n| (n * scale).clamp(-furthest, furthest)),
            uv: [vertex.uv.x, vertex.uv.y],
            color: vertex.color.to_srgba_unmultiplied(),
        }));
        let Rect { min, max } = clip_rect;
        parts.push(OverlayPart {
            texture: *texture,
            clip: [min.x, min.y, max.x, max.y].map(|n| (n * scale).round() as u32),
            indices: start..indices.len() as u32,
        });
    }
}

fn text_of(node: &egui::accesskit::Node) -> Option<String> {
    // A part of a text that is there too.
    if node.role() == egui::accesskit::Role::TextRun {
        return None;
    }
    // The label of a field can be its tooltip.
    let hint = node.placeholder().filter(|hint| !hint.is_empty());
    hint.or(node.label()).or(node.value()).map(String::from)
}

fn place(bounds: egui::accesskit::Rect, scale: f32) -> Rect {
    let at = |x: f64, y: f64| pos2(x as f32, y as f32) * scale;
    Rect::from_min_max(at(bounds.x0, bounds.y0), at(bounds.x1, bounds.y1))
}

fn translated(key: Key) -> Option<egui::Key> {
    let name = match key {
        Key::Letter(c) => c.to_string(),
        Key::Digit(n) => n.to_string(),
        Key::Function(n) => format!("F{n}"),
        Key::Up => "Up".into(),
        Key::Down => "Down".into(),
        Key::Left => "Left".into(),
        Key::Right => "Right".into(),
        Key::Space => "Space".into(),
        Key::Tab => "Tab".into(),
        Key::Enter => "Enter".into(),
        Key::Backspace => "Backspace".into(),
        Key::Delete => "Delete".into(),
        Key::Escape => "Escape".into(),
        Key::Backquote => "Backtick".into(),
        Key::Shift | Key::Control | Key::Alt => return None,
        // For games. The editor has no use for them.
        Key::Sign(_)
        | Key::Numpad(_)
        | Key::NumpadEnter
        | Key::Insert
        | Key::Home
        | Key::End
        | Key::PageUp
        | Key::PageDown => return None,
    };
    egui::Key::from_name(&name)
}

fn pointer_shape(icon: CursorIcon) -> PointerShape {
    match icon {
        CursorIcon::Text => PointerShape::Text,
        CursorIcon::Grab => PointerShape::Grab,
        CursorIcon::Grabbing => PointerShape::Grabbing,
        CursorIcon::ResizeHorizontal | CursorIcon::ResizeColumn => PointerShape::ResizeHorizontal,
        CursorIcon::ResizeVertical | CursorIcon::ResizeRow => PointerShape::ResizeVertical,
        _ => PointerShape::Arrow,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_is_known_to_egui() {
        let named = [
            Key::Up,
            Key::Down,
            Key::Left,
            Key::Right,
            Key::Space,
            Key::Tab,
            Key::Enter,
            Key::Backspace,
            Key::Delete,
            Key::Escape,
            Key::Backquote,
        ];
        let letters = ('A'..='Z').map(Key::Letter);
        let digits = (0..=9).map(Key::Digit);
        let functions = (1..=12).map(Key::Function);
        for key in letters.chain(digits).chain(functions).chain(named) {
            assert!(translated(key).is_some(), "{key:?}");
        }
    }

    #[test]
    fn every_icon_is_in_the_font() {
        let egui = Egui::default();
        let mut output = egui.context.run_ui(RawInput::default(), |ui| {
            for &icon in Icon::ALL {
                let font = Icon::font(20.0);
                let has = |c| ui.fonts_mut(|fonts| fonts.has_glyph(&font, c));
                assert!(has(icon.letter()) && !has('a'), "{icon:?}");
                assert_eq!(Icon::from_name(icon.name()), Some(icon));
                let same = |other: &&Icon| other.letter() == icon.letter();
                assert_eq!(Icon::ALL.iter().filter(same).count(), 1, "{icon:?}");
            }
        });
        // Nothing draws it, and egui insists that someone notices.
        output.textures_delta.clear();
    }

    #[test]
    fn columns_are_equal_in_the_monospaced_font() {
        let egui = Egui::default();
        let mut output = egui.context.run_ui(RawInput::default(), |ui| {
            ui.fonts_mut(|fonts| {
                let font = egui::FontId::monospace(20.0);
                let width = fonts.glyph_width(&font, 'W');
                assert!(width > 0.0);
                for c in "i0= жλ→│".chars() {
                    assert_eq!(fonts.glyph_width(&font, c), width, "{c:?}");
                }
                // Only the font for Arabic has this one.
                assert!(fonts.has_glyph(&font, 'ع'));
                // Ligatures would make one glyph of two characters.
                let text = "->==!=--";
                let color = egui::Color32::WHITE;
                let lines = fonts.layout_no_wrap(text.into(), font, color);
                let glyphs = &lines.rows[0].glyphs;
                assert_eq!(glyphs.len(), text.len());
                for pair in glyphs.windows(2) {
                    let step = pair[1].pos.x - pair[0].pos.x;
                    assert!((step - width).abs() < 0.1, "{step} {width}");
                }
            });
        });
        output.textures_delta.clear();
    }

    #[test]
    fn a_text_field_gets_shortcuts_by_the_letter() {
        let mut egui = Egui::default();
        // Control+Z on a German keyboard.
        for event in [
            Event::Key {
                key: Key::Control,
                pressed: true,
            },
            Event::Key {
                key: Key::Letter('Y'),
                pressed: true,
            },
            Event::Shortcut('Z'),
        ] {
            egui.event(&event);
        }
        let pressed = egui.events.iter().filter_map(|event| match event {
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => Some((*key, modifiers.command)),
            _ => None,
        });
        assert_eq!(pressed.collect::<Vec<_>>(), [(egui::Key::Z, true)]);
    }
}
