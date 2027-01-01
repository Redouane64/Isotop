// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Draws text, pictures, boxes and lines on top of the 3D view.
//! `docs/interface.md` describes it.
//!
//! Every frame says anew what is on the screen:
//!
//! ```
//! use glam::vec2;
//! use ui::{TextStyle, Ui};
//!
//! let mut ui = Ui::new();
//! // For a window of 1920 x 1080 pixels at a scale of 150%.
//! let screen = ui.begin([1920, 1080], 1.5);
//! let panel = screen.place(vec2(0.5, 1.0), vec2(200.0, 40.0));
//! ui.fill(panel, [0, 0, 0, 160]);
//! ui.text(panel.shrink(8.0), "Score 100", &TextStyle::default());
//! // `ui.finish(renderer)` returns what `render_api::Frame` needs.
//! ```

mod field;
mod font;
mod glyphs;
mod input;
mod rect;
mod round;
mod scroll;
mod text;
mod widgets;

pub use font::{Face, Font, FontModule, OWN_FONTS, import};
pub use input::Response;
pub use rect::Rect;
pub use scroll::ViewMoves;
pub use text::{Align, MAX_CHARS, missing_letters, starts_right, untrusted};

use field::{Field, Outside};
use glam::{Vec2, Vec4, vec2};
use glyphs::{Glyphs, PAGE_SIZE, WHITE};
use input::Input;
use render_api::{Overlay, OverlayPart, OverlayVertex, RenderError, Renderer, TextureId};
use std::rc::Rc;
use std::sync::Arc;
use text::{Block, Letters, Shaper};

/// Red, green, blue and alpha.
pub type Color = [u8; 4];

/// A window always shows at least so many units. In a smaller one, everything
/// becomes smaller instead of being cut off.
pub const MIN_SCREEN: Vec2 = vec2(480.0, 270.0);
/// In pixels. Larger letters would not fit in a texture.
const TEXT_SIZES: std::ops::RangeInclusive<f32> = 1.0..=256.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    /// The height that capital letters and the space around them take, in units.
    pub size: f32,
    pub color: Color,
    pub align: Align,
    pub face: Face,
}

/// A piece of a text with a look of its own, such as a bold name in front of what someone
/// wrote.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part<'a> {
    pub text: &'a str,
    /// The `align` of the first part counts for all.
    pub style: TextStyle,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            size: 16.0,
            color: [255; 4],
            align: Align::Start,
            face: Face::NORMAL,
        }
    }
}

/// Four arms around an open middle, such as a crosshair.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cross {
    /// From the middle to where each arm starts, in units.
    pub gap: f32,
    pub length: f32,
    pub thickness: f32,
    pub color: Color,
    /// Of a line around each arm, one unit wide.
    pub edge: Color,
}

#[derive(Clone, Copy, PartialEq)]
enum Source {
    /// Letters, or white for everything that has only a color.
    Page(usize),
    Texture(TextureId),
}

/// The interface of one window.
pub struct Ui {
    shaper: Shaper,
    /// The names of the faces after the first two.
    faces: Vec<String>,
    glyphs: Glyphs,
    scale: f32,
    /// In pixels.
    clip: Rect,
    overlay: Overlay,
    /// For each part of the overlay.
    sources: Vec<Source>,
    input: Input,
    /// The text field that has the focus.
    field: Option<Field>,
    outside: Outside,
    /// What just got the focus and has to come into sight.
    wanted: Option<Rect>,
}

/// Gives the fonts to a shaper, and returns the names of the faces after the first two.
fn set_fonts(
    shaper: &mut Shaper,
    fonts: impl IntoIterator<Item = (String, Arc<Font>)>,
) -> Vec<String> {
    let (mut normal, mut bold) = (None, None);
    let (mut names, mut others) = (Vec::new(), Vec::new());
    for (name, font) in fonts {
        match &*name {
            Face::NORMAL_NAME => normal = Some(font),
            Face::BOLD_NAME => bold = Some(font),
            _ if others.len() + 2 == Face::MAX => {
                tracing::warn!(font = name, "left out a font, because there are too many");
            }
            _ => {
                names.push(name);
                others.push(font);
            }
        }
    }
    shaper.set_fonts(normal, bold, others);
    names
}

/// `faces` are the names of those after the first two.
fn face(faces: &[String], name: &str) -> Option<Face> {
    match name {
        Face::NORMAL_NAME => Some(Face::NORMAL),
        Face::BOLD_NAME => Some(Face::BOLD),
        _ => {
            let place = faces.iter().position(|face| face == name)?;
            Some(Face(place as u8 + 2))
        }
    }
}

/// The scale of a frame for a window of so many pixels, where the platform says `scale`.
fn scale_for(pixels: Vec2, scale: f32) -> f32 {
    let largest = (pixels / MIN_SCREEN).min_element();
    // Also when a platform reports nonsense.
    scale.clamp(0.5, 8.0).min(largest).max(0.01)
}

/// In whole pixels, because letters are drawn for exactly one size.
fn text_size(size: f32, scale: f32) -> u32 {
    let size = (size * scale).round();
    size.clamp(*TEXT_SIZES.start(), *TEXT_SIZES.end()) as u32
}

/// Tells how wide texts are where a [`Ui`] with the same fonts and scale draws them, for
/// whoever has to know that without the `Ui` itself.
pub struct Measurer {
    shaper: Shaper,
    /// The names of the faces after the first two.
    faces: Vec<String>,
}

impl Default for Measurer {
    fn default() -> Self {
        Self::new()
    }
}

impl Measurer {
    /// With the engine's own fonts.
    pub fn new() -> Self {
        Self {
            shaper: Shaper::new(),
            faces: Vec::new(),
        }
    }

    /// As [`Ui::set_fonts`].
    pub fn set_fonts(&mut self, fonts: impl IntoIterator<Item = (String, Arc<Font>)>) {
        self.faces = set_fonts(&mut self.shaper, fonts);
    }

    /// As [`Ui::face`].
    pub fn face(&self, name: &str) -> Option<Face> {
        face(&self.faces, name)
    }

    /// Forgets the texts that nobody asked for since the last call. Call it now and then,
    /// such as once for every frame.
    pub fn next_frame(&mut self) {
        self.shaper.next_frame();
    }

    /// The width of a text in units, as [`Ui::measure`] tells it for lines that are never
    /// broken. `scale` is [`Ui::scale`] of the frame that draws the text.
    pub fn width(&mut self, text: &str, size: f32, face: Face, scale: f32) -> f32 {
        let scale = if scale.is_finite() {
            scale.clamp(0.01, 8.0)
        } else {
            1.0
        };
        let letters = Letters {
            size: text_size(size, scale),
            face,
        };
        let block = self
            .shaper
            .block([(text, letters)], f32::INFINITY, Align::Start);
        block.width / scale
    }
}

impl Default for Ui {
    fn default() -> Self {
        Self::new()
    }
}

impl Ui {
    pub fn new() -> Self {
        Self {
            shaper: Shaper::new(),
            faces: Vec::new(),
            glyphs: Glyphs::new(),
            scale: 1.0,
            clip: Rect::default(),
            overlay: Overlay::default(),
            sources: Vec::new(),
            input: Input::default(),
            field: None,
            outside: Outside::default(),
            wanted: None,
        }
    }

    /// Uses this font for all text. Letters that it lacks come from the engine's
    /// own fonts. Call it between two frames.
    pub fn set_font(&mut self, font: Arc<Font>) {
        self.set_fonts([(Face::NORMAL_NAME.into(), font)]);
    }

    /// Uses these fonts, each with the name that [`Ui::face`] finds it by, and forgets those
    /// from before. [`Face::NORMAL_NAME`] and [`Face::BOLD_NAME`] replace the engine's own.
    /// Letters that a font lacks come from the normal one, and then from the engine's. Call
    /// it between two frames.
    pub fn set_fonts(&mut self, fonts: impl IntoIterator<Item = (String, Arc<Font>)>) {
        self.faces = set_fonts(&mut self.shaper, fonts);
        self.glyphs.clear();
    }

    /// The font with this name, if there is one.
    pub fn face(&self, name: &str) -> Option<Face> {
        face(&self.faces, name)
    }

    /// Starts a frame with nothing on it. `scale` is what the platform says:
    /// 1.5 for 150%. Returns the whole screen.
    pub fn begin(&mut self, pixels: [u32; 2], scale: f32) -> Rect {
        let pixels = Vec2::from(pixels.map(|p| p as f32));
        self.scale = scale_for(pixels, scale);
        self.clip = Rect::new(Vec2::ZERO, pixels);
        self.shaper.next_frame();
        self.glyphs.next_frame();
        self.overlay.vertices.clear();
        self.overlay.indices.clear();
        self.overlay.parts.clear();
        self.sources.clear();
        self.wanted = None;
        self.outside.caret = None;
        Rect::new(Vec2::ZERO, pixels / self.scale)
    }

    /// How many pixels a unit has in this frame.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Fills a box. Its edges move to whole pixels, so that they are sharp.
    pub fn fill(&mut self, rect: Rect, color: Color) {
        let rect = self.to_pixels(rect);
        self.push_box(Source::Page(0), rect, [WHITE; 2], color);
    }

    /// Draws the four sides of a box, inside of it.
    pub fn frame(&mut self, rect: Rect, thickness: f32, color: Color) {
        let Rect { min, max } = self.to_pixels(rect);
        let t = (thickness * self.scale).round().max(1.0);
        // The sides don't overlap, or a see-through color would show twice.
        for (a, b) in [
            (min, vec2(max.x, min.y + t)),
            (vec2(min.x, max.y - t), max),
            (vec2(min.x, min.y + t), vec2(min.x + t, max.y - t)),
            (vec2(max.x - t, min.y + t), vec2(max.x, max.y - t)),
        ] {
            let side = Rect { min: a, max: b };
            self.push_box(Source::Page(0), side, [WHITE; 2], color);
        }
    }

    /// Draws a line in any direction, with smooth edges.
    pub fn line(&mut self, from: Vec2, to: Vec2, thickness: f32, color: Color) {
        let (from, to) = (from * self.scale, to * self.scale);
        let along = (to - from).normalize_or_zero();
        let side = along.perp();
        let half = (thickness * self.scale).max(1.0) / 2.0;
        let clear = [color[0], color[1], color[2], 0];
        // Across the line, the color fades in and out within one pixel each.
        let across = [
            (-half - 0.5, clear),
            (-half + 0.5, color),
            (half - 0.5, color),
            (half + 0.5, clear),
        ];
        for pair in across.windows(2) {
            let [(a, a_color), (b, b_color)] = [pair[0], pair[1]];
            let corners = [
                (from + side * a, a_color),
                (to + side * a, a_color),
                (to + side * b, b_color),
                (from + side * b, b_color),
            ];
            self.push(
                Source::Page(0),
                corners.map(|(at, color)| (at, WHITE, color)),
            );
        }
    }

    /// Draws a cross in the middle of `area`. Unlike with boxes of these sizes,
    /// its arms are equally long and equally far away at any scale, down to the
    /// pixel.
    pub fn cross(&mut self, area: Rect, cross: &Cross) {
        let Rect { min, max } = self.to_pixels(area);
        let pixels = |units: f32| (units * self.scale).round().max(1.0);
        // Only something as even or odd as the area can be exactly in its middle.
        let centered = |width: f32| (max - min).map(|side| width + (side - width).rem_euclid(2.0));
        let half = centered(pixels(cross.thickness)) / 2.0;
        let near = centered(2.0 * pixels(cross.gap)) / 2.0;
        let far = near + pixels(cross.length);
        let middle = (min + max) / 2.0;
        for (edge, color) in [(pixels(1.0), cross.edge), (0.0, cross.color)] {
            for (a, b) in [
                (vec2(-far.x, -half.y), vec2(-near.x, half.y)),
                (vec2(near.x, -half.y), vec2(far.x, half.y)),
                (vec2(-half.x, -far.y), vec2(half.x, -near.y)),
                (vec2(-half.x, near.y), vec2(half.x, far.y)),
            ] {
                let arm = Rect {
                    min: middle + a - edge,
                    max: middle + b + edge,
                };
                self.push_box(Source::Page(0), arm, [WHITE; 2], color);
            }
        }
    }

    /// Stretches a picture over a box. `tint` multiplies it; white leaves it as
    /// it is.
    pub fn image(&mut self, rect: Rect, texture: TextureId, tint: Color) {
        let rect = self.to_pixels(rect);
        let whole = [Vec2::ZERO, Vec2::ONE];
        self.push_box(Source::Texture(texture), rect, whole, tint);
    }

    /// Writes text from the top of `area`, and breaks lines that are wider. Text
    /// can go on below `area`; use [`Ui::clip`] to cut it off. Returns the size
    /// that it takes.
    ///
    /// Any text is safe to draw. If it has parts from other players, pass those
    /// through [`untrusted`] first.
    pub fn text(&mut self, area: Rect, text: &str, style: &TextStyle) -> Vec2 {
        self.parts(
            area,
            &[Part {
                text,
                style: *style,
            }],
        )
    }

    /// The same for a text whose parts look different. They share their lines, which break
    /// between words, and stand on the same height. Letters of different parts don't join.
    ///
    /// Parts from other players can't reach into others if they passed [`untrusted`].
    pub fn parts(&mut self, area: Rect, parts: &[Part]) -> Vec2 {
        let block = self.block(parts, area.size().x);
        let sizes = parts.iter().map(|part| self.text_size(&part.style));
        let sizes: Vec<u32> = sizes.collect();
        let largest = sizes.iter().max().copied().unwrap_or_default() as f32;
        let area = self.to_pixels(area);
        // All letters of what is out of sight would cost time and memory.
        let above = self.clip.min.y - area.min.y - 2.0 * largest;
        let below = self.clip.max.y - area.min.y + 2.0 * largest;
        let shown = block.glyphs.iter().filter(|g| g.y > above && g.y < below);
        for glyph in shown {
            let font = (self.shaper.font(glyph.font), glyph.font);
            let (picture, x) =
                self.glyphs
                    .picture(font, glyph.id, sizes[glyph.run], area.min.x + glyph.x);
            let Some(picture) = picture else { continue };
            let [left, top] = picture.offset.map(|p| p as f32);
            let min = vec2(x + left, area.min.y + glyph.y.round() + top);
            let rect = Rect::new(min, Vec2::from(picture.size.map(|p| p as f32)));
            let corner = Vec2::from(picture.corner.map(|p| p as f32));
            let uv = [corner, corner + rect.size()].map(|p| p / PAGE_SIZE as f32);
            self.push_box(
                Source::Page(picture.page),
                rect,
                uv,
                parts[glyph.run].style.color,
            );
        }
        vec2(block.width, block.height) / self.scale
    }

    /// The size that text takes if no line may be wider than `max_width`.
    pub fn measure(&mut self, text: &str, style: &TextStyle, max_width: f32) -> Vec2 {
        self.measure_parts(
            &[Part {
                text,
                style: *style,
            }],
            max_width,
        )
    }

    /// The size that [`Ui::parts`] take if no line may be wider than `max_width`.
    pub fn measure_parts(&mut self, parts: &[Part], max_width: f32) -> Vec2 {
        let block = self.block(parts, max_width);
        vec2(block.width, block.height) / self.scale
    }

    /// The same style with letters that are small enough for the text to fit into
    /// `area`, on one line or several. Below half their size, nobody can read them, so
    /// they don't become smaller than that.
    pub fn fit(&mut self, area: Vec2, text: &str, style: &TextStyle) -> TextStyle {
        let mut fitting = *style;
        for share in [1.0, 0.9, 0.8, 0.7, 0.6, 0.5] {
            fitting.size = style.size * share;
            // An area that was made for the text can be off by a tiny bit.
            if self.measure(text, &fitting, area.x).y <= area.y + 0.5 {
                break;
            }
        }
        fitting
    }

    /// Cuts off whatever `draw` draws outside of `rect`.
    pub fn clip<T>(&mut self, rect: Rect, draw: impl FnOnce(&mut Self) -> T) -> T {
        let outer = self.clip;
        self.clip = self.to_pixels(rect).overlap(&outer);
        let result = draw(self);
        self.clip = outer;
        result
    }

    /// Hands new letters to the renderer, always the same one, and returns
    /// everything that was drawn since `begin`.
    pub fn finish(&mut self, renderer: &mut dyn Renderer) -> Result<&Overlay, RenderError> {
        self.input.end_frame();
        let pages = self.glyphs.textures(renderer)?;
        for (part, source) in self.overlay.parts.iter_mut().zip(&self.sources) {
            part.texture = match *source {
                Source::Page(page) => pages[page],
                Source::Texture(texture) => texture,
            };
        }
        Ok(&self.overlay)
    }

    fn block(&mut self, parts: &[Part], max_width: f32) -> Rc<Block> {
        // An area that was made for the text can be off by a tiny bit.
        let max = (max_width * self.scale).round();
        let align = parts.first().map_or(Align::Start, |part| part.style.align);
        let parts: Vec<_> = parts
            .iter()
            .map(|part| (part.text, self.letters(&part.style)))
            .collect();
        self.shaper.block(parts, max, align)
    }

    fn letters(&self, style: &TextStyle) -> Letters {
        Letters {
            size: self.text_size(style),
            face: style.face,
        }
    }

    fn text_size(&self, style: &TextStyle) -> u32 {
        text_size(style.size, self.scale)
    }

    fn to_pixels(&self, rect: Rect) -> Rect {
        let pixels = |p: Vec2| (p * self.scale).round();
        Rect {
            min: pixels(rect.min),
            max: pixels(rect.max),
        }
    }

    fn push_box(&mut self, source: Source, rect: Rect, uv: [Vec2; 2], color: Color) {
        let Rect { min, max } = rect;
        let seen = rect.overlap(&self.clip).size();
        if min.cmpge(max).any() || seen.min_element() <= 0.0 {
            return;
        }
        let corners = [
            (min, uv[0]),
            (vec2(max.x, min.y), vec2(uv[1].x, uv[0].y)),
            (max, uv[1]),
            (vec2(min.x, max.y), vec2(uv[0].x, uv[1].y)),
        ];
        self.push(source, corners.map(|(at, uv)| (at, uv, color)));
    }

    /// Adds a shape with four corners, in the order around it.
    fn push(&mut self, source: Source, corners: [(Vec2, Vec2, Color); 4]) {
        let far = Vec2::splat(Overlay::MAX_POSITION);
        // Also refuses what is not a number.
        if !corners.iter().all(|(at, ..)| at.abs().cmple(far).all()) {
            return;
        }
        let clip = Vec4::from((self.clip.min, self.clip.max));
        let clip = clip.to_array().map(|edge| edge as u32);
        let Overlay {
            vertices,
            indices,
            parts,
        } = &mut self.overlay;
        let start = indices.len() as u32;
        let first = vertices.len() as u32;
        vertices.extend(corners.map(|(at, uv, color)| OverlayVertex {
            position: at.into(),
            uv: uv.into(),
            color,
        }));
        indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
        let end = indices.len() as u32;
        match parts.last_mut() {
            Some(last) if last.clip == clip && self.sources.last() == Some(&source) => {
                last.indices.end = end;
            }
            _ => {
                self.sources.push(source);
                parts.push(OverlayPart {
                    texture: TextureId(0), // `finish` knows it.
                    clip,
                    indices: start..end,
                });
            }
        }
    }
}
