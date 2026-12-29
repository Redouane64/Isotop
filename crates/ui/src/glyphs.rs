// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Pictures of letters, side by side in a few textures. Each is drawn for the
//! size it is shown at, so that it stays sharp.

use crate::font::Font;
use glam::Vec2;
use harfrust::GlyphId;
use harfrust::font::glyph::outline::{ControlBoundsSink, DrawMemory, DrawOptions, PathSink};
use render_api::{RenderError, Renderer, TextureData, TextureId, Wrap};
use std::collections::HashMap;
use zeno::{Command, Mask};

pub const PAGE_SIZE: u32 = 512;
/// 16 MiB. When they are full, the next frame starts with empty ones.
const MAX_PAGES: usize = 16;
/// The middle of a white corner of the first page, for boxes and lines.
pub const WHITE: Vec2 = Vec2::splat(1.5 / PAGE_SIZE as f32);
const WHITE_SIZE: u32 = 3;
/// Letters start at one of so many places within a pixel, so that the gaps
/// between small ones look even.
const PLACES: f32 = 4.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    font: usize,
    id: GlyphId,
    size: u32,
    place: u32,
}

/// Where the picture of a letter is, and where to put it.
#[derive(Clone, Copy, Debug)]
pub struct Picture {
    pub page: usize,
    /// In pixels of the page.
    pub corner: [u32; 2],
    pub size: [u32; 2],
    /// From the letter's place on the baseline to the top left corner.
    pub offset: [i32; 2],
}

struct Page {
    pixels: Vec<u8>,
    texture: Option<TextureId>,
    is_changed: bool,
    /// The next free place, and where the row below starts.
    next: [u32; 2],
    row_end: u32,
}

impl Page {
    fn new() -> Self {
        Self {
            pixels: [255, 255, 255, 0].repeat((PAGE_SIZE * PAGE_SIZE) as usize),
            texture: None,
            is_changed: true,
            next: [0; 2],
            row_end: 0,
        }
    }

    /// With a gap to its neighbors, because renderers blend pixels.
    fn find_place(&mut self, [width, height]: [u32; 2]) -> Option<[u32; 2]> {
        if self.next[0] + width > PAGE_SIZE {
            self.next = [0, self.row_end];
        }
        let place = self.next;
        if place[0] + width > PAGE_SIZE || place[1] + height > PAGE_SIZE {
            return None;
        }
        self.next[0] += width + 1;
        self.row_end = self.row_end.max(place[1] + height + 1);
        Some(place)
    }

    fn write(&mut self, [left, top]: [u32; 2], width: u32, alpha: &[u8]) {
        for (y, row) in (top..).zip(alpha.chunks_exact(width as usize)) {
            let start = ((y * PAGE_SIZE + left) * 4) as usize;
            let pixels = self.pixels[start..].as_chunks_mut::<4>().0;
            for (pixel, alpha) in pixels.iter_mut().zip(row) {
                pixel[3] = *alpha;
            }
        }
        self.is_changed = true;
    }
}

pub struct Glyphs {
    pages: Vec<Page>,
    /// `None` for one without a picture, such as a space.
    known: HashMap<Key, Option<Picture>>,
    is_full: bool,
}

impl Glyphs {
    pub fn new() -> Self {
        let mut glyphs = Self {
            pages: Vec::new(),
            known: HashMap::new(),
            is_full: false,
        };
        glyphs.clear();
        glyphs
    }

    /// Forgets every letter. The textures stay until others replace them.
    pub fn clear(&mut self) {
        let mut textures = self.pages.drain(..).map(|page| page.texture);
        let mut first = Page {
            texture: textures.next().flatten(),
            ..Page::new()
        };
        let rest: Vec<Page> = textures
            .map(|texture| Page {
                texture,
                ..Page::new()
            })
            .collect();
        let white = first.find_place([WHITE_SIZE; 2]).expect("it is empty");
        first.write(
            white,
            WHITE_SIZE,
            &[255; (WHITE_SIZE * WHITE_SIZE) as usize],
        );
        self.pages.push(first);
        self.pages.extend(rest);
        self.known.clear();
        self.is_full = false;
    }

    pub fn next_frame(&mut self) {
        if self.is_full {
            self.clear();
        }
    }

    /// `x` is the exact place of a letter from the left. Returns its picture and
    /// the whole pixel that it is for.
    pub fn picture(
        &mut self,
        (font, index): (&Font, usize),
        id: GlyphId,
        size: u32,
        x: f32,
    ) -> (Option<Picture>, f32) {
        let steps = (x * PLACES).round();
        let pixel = (steps / PLACES).floor();
        let place = steps - pixel * PLACES;
        let key = Key {
            font: index,
            id,
            size,
            place: place as u32,
        };
        if let Some(known) = self.known.get(&key) {
            return (*known, pixel);
        }
        let picture = draw(font, id, size as f32, place / PLACES)
            .and_then(|(alpha, size, offset)| self.add(&alpha, size, offset));
        if !self.is_full {
            self.known.insert(key, picture);
        }
        (picture, pixel)
    }

    fn add(&mut self, alpha: &[u8], size: [u32; 2], offset: [i32; 2]) -> Option<Picture> {
        let mut pages = self.pages.iter_mut().enumerate();
        let mut found = pages.find_map(|(i, page)| Some((i, page.find_place(size)?)));
        if found.is_none() && self.pages.len() < MAX_PAGES {
            let mut page = Page::new();
            found = page
                .find_place(size)
                .map(|corner| (self.pages.len(), corner));
            self.pages.push(page);
        }
        let Some((page, corner)) = found else {
            self.is_full = true;
            return None;
        };
        self.pages[page].write(corner, size[0], alpha);
        Some(Picture {
            page,
            corner,
            size,
            offset,
        })
    }

    /// Hands new letters to the renderer. Returns the texture of each page.
    pub fn textures(&mut self, renderer: &mut dyn Renderer) -> Result<Vec<TextureId>, RenderError> {
        let mut textures = Vec::new();
        for page in &mut self.pages {
            let texture = match page.texture {
                Some(texture) if !page.is_changed => texture,
                old => {
                    let new = renderer.create_texture(&TextureData {
                        width: PAGE_SIZE,
                        height: PAGE_SIZE,
                        rgba: &page.pixels,
                        wrap: Wrap::Clamp,
                        has_smaller: false,
                    })?;
                    if let Some(old) = old {
                        renderer.destroy_texture(old);
                    }
                    page.is_changed = false;
                    *page.texture.insert(new)
                }
            };
            textures.push(texture);
        }
        Ok(textures)
    }
}

/// How much of each pixel a letter covers, its width and height, and where its
/// top left corner is. `None` if there is nothing to see, or if it is larger
/// than a page, as only a damaged font makes it.
fn draw(font: &Font, id: GlyphId, size: f32, right: f32) -> Option<(Vec<u8>, [u32; 2], [i32; 2])> {
    let outline = font.font.outline_glyphs().get(id)?;
    let options = DrawOptions::new().with_ppem(Some(size));
    let mut path = Path {
        right,
        commands: Vec::new(),
        bounds: ControlBoundsSink::new(),
    };
    outline
        .draw(&options, DrawMemory::Scratch, &mut path)
        .ok()?;
    let bounds = path.bounds.bounding_box()?;
    let (left, top) = (bounds.x_min.floor(), bounds.y_min.floor());
    let (width, height) = (bounds.x_max.ceil() - left, bounds.y_max.ceil() - top);
    let sizes = 1.0..=PAGE_SIZE as f32;
    if !sizes.contains(&width) || !sizes.contains(&height) {
        return None;
    }
    let (width, height) = (width as u32, height as u32);
    let mut alpha = vec![0; (width * height) as usize];
    Mask::new(&path.commands[..])
        .size(width, height)
        .offset((-left, -top))
        .render_into(&mut alpha, None);
    Some((alpha, [width, height], [left as i32, top as i32]))
}

/// Collects an outline, with down as positive.
struct Path {
    right: f32,
    commands: Vec<Command>,
    bounds: ControlBoundsSink,
}

impl PathSink for Path {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = (x + self.right, -y);
        self.bounds.move_to(x, y);
        self.commands.push(Command::MoveTo([x, y].into()));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = (x + self.right, -y);
        self.bounds.line_to(x, y);
        self.commands.push(Command::LineTo([x, y].into()));
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (cx, cy, x, y) = (cx + self.right, -cy, x + self.right, -y);
        self.bounds.quad_to(cx, cy, x, y);
        let (control, to) = ([cx, cy].into(), [x, y].into());
        self.commands.push(Command::QuadTo(control, to));
    }

    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let (ax, bx, x) = (ax + self.right, bx + self.right, x + self.right);
        let (ay, by, y) = (-ay, -by, -y);
        self.bounds.curve_to(ax, ay, bx, by, x, y);
        let (a, b, to) = ([ax, ay].into(), [bx, by].into(), [x, y].into());
        self.commands.push(Command::CurveTo(a, b, to));
    }

    fn close(&mut self) {
        self.commands.push(Command::Close);
    }
}
