// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The interface must look the same with every renderer, and sharp at every
//! scale. The pictures are kept in `target/tmp`, to look at.

use game_client::scene::camera;
use glam::{Vec3, vec2};
use modules::assemble;
use render_api::*;
use std::collections::HashSet;
use std::io::Write;
use ui::{Align, Cross, TextStyle, Ui};

const LATIN: &str = "Quick brown fox, fjörd, Ångström, naïve, Tiếng Việt. AVATAR 0123456789";
const CYRILLIC: &str = "Съешь же ещё этих мягких французских булок, да выпей чаю";
const ARABIC: &str = "السلام عليكم يا صديقي، لَقَدْ وَصَلْتَ إِلَى ٣ أبواب";
const MIXED: &str = "The player أحمد علي (level 42) opened door 3 in Москва.";

fn backends() -> impl Iterator<Item = Backend> {
    let mut registry = assemble(isotope_editor::MODULES).unwrap();
    let renderers = registry.take::<Renderers>().unwrap().0;
    // On Windows, OpenGL only draws to windows, and tests have none.
    renderers
        .into_iter()
        .filter(|b| b.name != "gl" || !cfg!(windows))
}

fn open(backend: &Backend, [width, height]: [u32; 2]) -> Box<dyn Renderer> {
    (backend.create)(Target::Offscreen { width, height }).unwrap()
}

/// Draws an interface on gray.
fn draw(
    renderer: &mut dyn Renderer,
    ui: &mut Ui,
    size: [u32; 2],
    scale: f32,
    content: impl FnOnce(&mut Ui, ui::Rect),
) -> Image {
    let screen = ui.begin(size, scale);
    content(ui, screen);
    let overlay = ui.finish(renderer).unwrap();
    let frame = Frame {
        camera: camera(Vec3::ZERO, 0.0, 0.0),
        area: None,
        clear: [0.2; 3],
        sky: None,
        fog: None,
        draws: &[],
        sprites: &[],
        overlay,
        lights: &[],
    };
    renderer.render(&frame).unwrap();
    renderer.capture().unwrap()
}

fn save(name: &str, image: &Image) {
    let path = format!("{}/{name}.png", env!("CARGO_TARGET_TMPDIR"));
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(file, image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&image.rgba).unwrap();
}

/// A bit of everything.
fn sample(ui: &mut Ui, screen: ui::Rect, picture: TextureId) {
    let mut panel = screen.shrink(10.0);
    ui.fill(panel, [10, 14, 24, 200]);
    ui.frame(panel, 1.0, [255, 180, 60, 128]);
    panel = panel.shrink(10.0);
    for (text, size) in [
        (LATIN, 13.0),
        (CYRILLIC, 13.0),
        (ARABIC, 20.0),
        (MIXED, 13.0),
    ] {
        let color = [230, 235, 255, 255];
        let style = TextStyle {
            size,
            color,
            ..Default::default()
        };
        let used = ui.text(panel, text, &style);
        panel.cut_top(used.y + 6.0);
    }
    let mut row = panel.cut_top(60.0);
    let box_size = vec2(60.0, 60.0);
    ui.image(row.place(vec2(0.0, 0.0), box_size), picture, [255; 4]);
    let tinted = row.place(vec2(0.2, 0.0), box_size);
    ui.image(tinted, picture, [255, 120, 120, 128]);
    for i in 0..8u8 {
        let from = row.min + vec2(200.0, 30.0);
        let turn = f32::from(i) * std::f32::consts::TAU / 8.0 + 0.2;
        let to = from + vec2(turn.cos(), turn.sin()) * 28.0;
        let thickness = 0.5 + f32::from(i) * 0.5;
        ui.line(from, to, thickness, [90, 255, 120, 60 + i * 24]);
    }
    row.min.x += 250.0;
    ui.clip(row, |ui| {
        let style = TextStyle {
            size: 40.0,
            color: [255, 90, 90, 255],
            align: Align::Center,
            face: ui::Face::NORMAL,
        };
        ui.text(row, "Cut off here, below and on the right", &style);
    });
}

fn rings(renderer: &mut dyn Renderer) -> TextureId {
    let pixels = (0..32 * 32).flat_map(|i: i32| {
        let (x, y) = (i % 32 - 16, i / 32 - 16);
        let ring = ((x * x + y * y) / 8 % 32 * 8) as u8;
        [255, ring, 0, 255 - ring / 2]
    });
    let texture = TextureData {
        width: 32,
        height: 32,
        rgba: &pixels.collect::<Vec<_>>(),
        wrap: Wrap::Clamp,
        has_smaller: false,
    };
    renderer.create_texture(&texture).unwrap()
}

#[test]
fn renderers_draw_the_same_interface_at_every_scale() {
    for percent in [100, 150, 200] {
        let size = [480 * percent / 100, 270 * percent / 100];
        let mut reference: Option<Image> = None;
        let mut backends: Vec<_> = backends().collect();
        backends.sort_by_key(|b| b.name != "soft");
        for backend in backends {
            let mut renderer = open(&backend, size);
            let picture = rings(renderer.as_mut());
            let mut ui = Ui::new();
            let image = draw(
                renderer.as_mut(),
                &mut ui,
                size,
                percent as f32 / 100.0,
                |ui, screen| sample(ui, screen, picture),
            );
            save(&format!("interface-{}-{percent}", backend.name), &image);
            let reference = reference.get_or_insert_with(|| {
                let distinct: HashSet<_> = image.rgba.as_chunks::<4>().0.iter().collect();
                assert!(distinct.len() > 300, "the picture is nearly blank");
                image.clone()
            });
            let report = format!("{} at {percent}%", backend.name);
            assert_same(&image, reference, &report);
        }
    }
}

/// A menu, with the focus on its text field.
fn menu(ui: &mut Ui, screen: ui::Rect, name: &mut String) {
    let mut panel = screen.place(vec2(0.5, 0.5), vec2(240.0, 200.0));
    ui.fill(panel, [10, 14, 24, 220]);
    panel = panel.shrink(12.0);
    ui.button("play", panel.cut_top(32.0), "Играть");
    panel.cut_top(8.0);
    ui.text_field("name", panel.cut_top(32.0), name, 60);
    panel.cut_top(8.0);
    ui.button("options", panel.cut_top(32.0), "الإعدادات");
    panel.cut_top(8.0);
    ui.button(
        "quit",
        panel.cut_top(32.0),
        "A label that is too long to fit into it",
    );
}

#[test]
fn renderers_draw_the_same_menu_at_every_scale() {
    let names = [
        ("short", "Ångström"),
        ("arabic", "أحمد علي"),
        ("long", "A name that is much too long for its field"),
    ];
    for percent in [100, 150, 200] {
        let size = [480 * percent / 100, 270 * percent / 100];
        for (kind, name) in names {
            let mut backends: Vec<_> = backends().collect();
            backends.sort_by_key(|b| b.name != "soft");
            let mut reference: Option<Image> = None;
            for backend in backends {
                let mut renderer = open(&backend, size);
                let mut ui = Ui::new();
                ui.set_focus("name");
                let scale = percent as f32 / 100.0;
                let content = |ui: &mut Ui, screen| menu(ui, screen, &mut name.into());
                let image = draw(renderer.as_mut(), &mut ui, size, scale, content);
                let what = format!("menu-{kind}-{}-{percent}", backend.name);
                save(&what, &image);
                let reference = reference.get_or_insert_with(|| image.clone());
                assert_same(&image, reference, &what);
            }
        }
    }
}

/// Allows for the rounding of colors. The corners of lines may differ more.
fn assert_same(image: &Image, reference: &Image, what: &str) {
    let pixels = image.rgba.as_chunks::<4>().0;
    let pairs = pixels.iter().zip(reference.rgba.as_chunks::<4>().0);
    let differs = |(a, b): &(&[u8; 4], &[u8; 4])| (0..4).any(|i| a[i].abs_diff(b[i]) > 4);
    let share = pairs.filter(differs).count() as f64 / pixels.len() as f64;
    let report = format!("{what}: {:.3}% differs\n", share * 100.0);
    std::io::stderr().write_all(report.as_bytes()).unwrap();
    assert!(share < 0.001, "{report}");
}

/// Text at 150% has the pixels of text that is 1.5 times as large, so nothing
/// was stretched.
#[test]
fn text_is_drawn_for_the_size_that_it_has_on_the_screen() {
    for backend in backends() {
        let mut renderer = open(&backend, [960, 540]);
        let mut ui = Ui::new();
        for scale in [1.0, 1.5, 2.0] {
            let mut picture = |scale: f32, size: f32| {
                let content = |ui: &mut Ui, screen: ui::Rect| {
                    for (i, text) in [LATIN, CYRILLIC, ARABIC, MIXED].iter().enumerate() {
                        let mut area = screen;
                        area.min.y += i as f32 * size * 2.0;
                        let style = TextStyle {
                            size,
                            ..Default::default()
                        };
                        ui.text(area, text, &style);
                    }
                };
                draw(renderer.as_mut(), &mut ui, [960, 540], scale, content)
            };
            let scaled = picture(scale, 12.0);
            assert!(scaled.rgba == picture(1.0, 12.0 * scale).rgba);
        }
        // Strokes are white, with edges about one pixel wide and not blurred.
        let content = |ui: &mut Ui, screen: ui::Rect| {
            let size = 60.0;
            let style = TextStyle {
                size,
                ..Default::default()
            };
            ui.text(screen, "HELL", &style);
        };
        let image = draw(renderer.as_mut(), &mut ui, [960, 540], 1.5, content);
        let pixels = image.rgba.as_chunks::<4>().0.iter();
        let (white, rest): (Vec<_>, Vec<&[u8; 4]>) = pixels.partition(|p| p[0] == 255);
        let gray = rest.iter().filter(|p| p[0] > 55).count();
        assert!(gray * 3 < white.len(), "{gray} {}", white.len());
    }
}

#[test]
fn a_box_covers_whole_pixels_once() {
    for backend in backends() {
        let mut renderer = open(&backend, [100, 60]);
        let content = |ui: &mut Ui, screen: ui::Rect| {
            // The scale is far below 1 in so small a window.
            assert!(screen.size().cmpge(ui::MIN_SCREEN - 1.0).all());
            let half = screen.place(vec2(0.0, 0.0), screen.size() * vec2(0.5, 1.0));
            ui.fill(half, [255, 255, 255, 128]);
        };
        let image = draw(renderer.as_mut(), &mut Ui::new(), [100, 60], 1.0, content);
        for (i, pixel) in image.rgba.as_chunks::<4>().0.iter().enumerate() {
            // Twice on the line where its two triangles meet would be 204.
            let expected: u8 = if i % 100 < 50 { 153 } else { 51 };
            assert!(
                pixel[0].abs_diff(expected) <= 1,
                "{} {i} {pixel:?}",
                backend.name
            );
        }
    }
}

#[test]
fn a_cross_is_exactly_in_the_middle() {
    let cross = Cross {
        gap: 4.0,
        length: 6.0,
        thickness: 1.0,
        color: [255; 4],
        edge: [0, 0, 0, 255],
    };
    for backend in backends() {
        for (size, scale) in [
            ([960, 540], 1.0),
            ([961, 541], 1.0),
            ([960, 541], 1.5),
            ([961, 540], 1.75),
            ([961, 540], 2.0),
            ([320, 181], 1.0),
        ] {
            let mut renderer = open(&backend, size);
            let content = |ui: &mut Ui, screen| ui.cross(screen, &cross);
            let image = draw(renderer.as_mut(), &mut Ui::new(), size, scale, content);
            let [width, height] = size.map(|n| n as usize);
            let pixel = |x: usize, y: usize| image.rgba[(y * width + x) * 4];
            let mut colors = HashSet::new();
            for (x, y) in (0..height).flat_map(|y| (0..width).map(move |x| (x, y))) {
                let color = pixel(x, y);
                colors.insert(color);
                let mirrored = [pixel(width - 1 - x, y), pixel(x, height - 1 - y)];
                let place = format!("{} {size:?} {scale} at {x}, {y}", backend.name);
                assert_eq!(mirrored, [color; 2], "{place}");
            }
            // The gray behind it can be seen in the middle.
            assert_eq!(colors.len(), 3, "{} {size:?} {scale}", backend.name);
            assert_eq!(pixel(width / 2, height / 2), 51);
        }
    }
}

#[test]
fn many_different_letters_stay_right() {
    for backend in backends() {
        let mut renderer = open(&backend, [960, 540]);
        let style = |size: f32| TextStyle {
            size,
            ..Default::default()
        };
        let small = |ui: &mut Ui, screen: ui::Rect| {
            ui.text(screen, LATIN, &style(16.0));
        };
        let first = draw(renderer.as_mut(), &mut Ui::new(), [960, 540], 1.0, small);
        let mut ui = Ui::new();
        // More than the textures can hold, so that they start again.
        for size in 0..40 {
            let large = |ui: &mut Ui, screen: ui::Rect| {
                for text in [LATIN, CYRILLIC, ARABIC] {
                    ui.text(screen, text, &style(120.0 + size as f32));
                }
            };
            draw(renderer.as_mut(), &mut ui, [960, 540], 1.0, large);
        }
        draw(renderer.as_mut(), &mut ui, [960, 540], 1.0, small);
        let last = draw(renderer.as_mut(), &mut ui, [960, 540], 1.0, small);
        assert!(first.rgba == last.rgba, "{}", backend.name);
    }
}

#[test]
fn renderers_refuse_overlays_that_make_no_sense() {
    for backend in backends() {
        let mut renderer = open(&backend, [16, 16]);
        let texture = rings(renderer.as_mut());
        let corner = |x: f32, y: f32| OverlayVertex {
            position: [x, y],
            uv: [0.5; 2],
            color: [255; 4],
        };
        let good = Overlay {
            vertices: vec![corner(0.0, 0.0), corner(40.0, 0.0), corner(0.0, 40.0)],
            indices: vec![0, 1, 2],
            parts: vec![OverlayPart {
                texture,
                clip: [0, 0, 16, u32::MAX],
                indices: 0..3,
            }],
        };
        let mut render = |change: fn(&mut Overlay)| {
            let mut overlay = good.clone();
            change(&mut overlay);
            renderer.render(&Frame {
                camera: camera(Vec3::ZERO, 0.0, 0.0),
                area: None,
                clear: [0.0; 3],
                sky: None,
                fog: None,
                draws: &[],
                sprites: &[],
                overlay: &overlay,
                lights: &[],
            })
        };
        render(|_| {}).unwrap();
        for change in [
            (|o| o.indices[2] = 3) as fn(&mut Overlay),
            |o| o.parts[0].indices = 0..4,
            |o| o.parts[0].indices = 3..6,
            |o| o.parts[0].indices = 0..2,
            |o| (o.parts[0].indices.start, o.parts[0].indices.end) = (3, 0),
            |o| o.vertices[0].position[0] = f32::NAN,
            |o| o.vertices[0].position[1] = 1e9,
            |o| o.vertices[0].uv[1] = f32::INFINITY,
        ] {
            assert!(matches!(render(change), Err(RenderError::InvalidData(_))));
        }
        let unknown = render(|o| o.parts[0].texture = TextureId(999));
        assert!(matches!(unknown, Err(RenderError::UnknownTexture(_))));
        // An error leaves nothing behind that would spoil the next frame.
        render(|o| o.parts[0].clip = [0, 0, 4, 4]).unwrap();
        render(|_| {}).unwrap();
        let image = renderer.capture().unwrap();
        assert!(image.rgba.as_chunks::<4>().0.iter().all(|p| p[0] > 100));
    }
}
