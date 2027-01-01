// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Turns text into placed letters: which font has each one, how they join, and
//! where lines end. Everything is in pixels.

use crate::font::Font;
use harfrust::unicode::script;
use harfrust::{Buffer, Direction, GlyphId, Script, ShapeOptions, ShaperFont, shape};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use unicode_bidi::{BidiClass, Level, ParagraphBidiInfo, bidi_class};

/// The rest of a longer text is not drawn. This bounds the work for one text,
/// wherever it is from. It fills a large screen.
pub const MAX_CHARS: usize = 8192;
/// Marks above and below one letter. Arabic and Vietnamese need two or three;
/// more of them reach into other lines.
const MAX_MARKS: usize = 3;
/// More than any language needs. A damaged font could turn a few letters into
/// millions.
const MAX_GLYPHS_PER_CHAR: usize = 32;

/// Where lines lie between the left and the right side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Align {
    /// On the side where reading starts: on the right for Arabic.
    #[default]
    Start,
    Center,
    End,
}

/// Makes text from other players or servers safe to show in a line with other
/// text. It becomes a single line of at most `max_chars` characters that can't
/// change the order of what is around it.
///
/// ```
/// let name = "bob\u{202e}\nadmin";
/// assert_eq!(ui::untrusted(name, 32), "\u{2068}bob admin\u{2069}");
/// ```
pub fn untrusted(text: &str, max_chars: usize) -> String {
    let safe: String = one_line(text).take(max_chars).collect();
    // These keep the order of the letters inside from reaching outside.
    format!("\u{2068}{safe}\u{2069}")
}

/// What is left of any text in a single line, without what could disturb others.
pub(crate) fn one_line(text: &str) -> impl Iterator<Item = char> {
    let mut marks = 0;
    let allowed = move |c: &char| {
        marks = match bidi_class(*c) {
            BidiClass::NSM => marks + 1,
            BidiClass::BN => marks, // Invisible, and so no way around the limit.
            _ => 0,
        };
        marks <= MAX_MARKS && !is_direction_change(*c)
    };
    let one_line = text.chars().map(|c| if is_break(c) { ' ' } else { c });
    one_line.filter(|c| !c.is_control()).filter(allowed)
}

fn is_break(c: char) -> bool {
    matches!(c, '\n' | '\t' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// Characters that only force a direction on the text after them.
fn is_direction_change(c: char) -> bool {
    matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// What can be drawn of a text. Its lines end with `\n`.
fn clean(text: &str) -> String {
    let mut clean = String::with_capacity(text.len().min(MAX_CHARS));
    for c in text.chars().take(MAX_CHARS) {
        match c {
            '\t' => clean.push_str("    "),
            '\u{2028}' | '\u{2029}' => clean.push('\n'),
            c if c == '\n' || !c.is_control() => clean.push(c),
            _ => {}
        }
    }
    clean
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Glyph {
    /// Its position in `Shaper::fonts`.
    pub font: usize,
    pub id: GlyphId,
    /// From the left end of its line, or of its block once it lies in one.
    pub x: f32,
    /// Down from the top of its block to its baseline.
    pub y: f32,
}

/// Text that is ready to draw.
#[derive(Debug, Default)]
pub(crate) struct Block {
    pub glyphs: Vec<Glyph>,
    /// In whole pixels, as is the height.
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    text: String,
    size: u32,
    /// As the bits of an `f32`.
    max_width: u32,
    align: Align,
}

pub(crate) struct Shaper {
    /// Searched in this order for each character. Never empty.
    fonts: Vec<Arc<Font>>,
    /// Blocks of this frame and the last one, and which frame used them last.
    blocks: HashMap<Key, (Rc<Block>, u64)>,
    frame: u64,
}

/// Letters that are shaped together.
struct Segment {
    range: Range<usize>,
    font: usize,
    script: Option<Script>,
}

/// Letters of one line, from left to right.
#[derive(Default)]
struct Line {
    glyphs: Vec<Glyph>,
    width: f32,
    /// For each letter.
    advances: Vec<Advance>,
}

struct Advance {
    /// Where the character is that it belongs to, in the text.
    at: usize,
    /// How far it moves the next letter.
    width: f32,
    is_rtl: bool,
}

impl Shaper {
    pub fn new() -> Self {
        Self {
            fonts: Font::all_built_in().to_vec(),
            blocks: HashMap::new(),
            frame: 0,
        }
    }

    /// Uses this font first, and the engine's own for what it lacks.
    pub fn set_font(&mut self, font: Arc<Font>) {
        self.fonts = vec![font];
        self.fonts.extend_from_slice(Font::all_built_in());
        self.blocks.clear();
    }

    pub fn font(&self, index: usize) -> &Font {
        &self.fonts[index]
    }

    /// Forgets text that the last frame did not use.
    pub fn next_frame(&mut self) {
        let last = self.frame;
        self.blocks.retain(|_, (_, used)| *used == last);
        self.frame += 1;
    }

    /// `size` is in whole pixels. Lines longer than `max_width` are broken, if
    /// possible between words. `align` places them within it, or within the
    /// longest line if it is infinite.
    pub fn block(&mut self, text: &str, size: u32, max_width: f32, align: Align) -> Rc<Block> {
        // A longer text would only make the key larger.
        let end = text
            .char_indices()
            .nth(MAX_CHARS)
            .map_or(text.len(), |c| c.0);
        let key = Key {
            text: text[..end].into(),
            size,
            max_width: max_width.to_bits(),
            align,
        };
        if let Some((block, used)) = self.blocks.get_mut(&key) {
            *used = self.frame;
            return block.clone();
        }
        let block = Rc::new(self.lay_out(&clean(text), size as f32, max_width, align));
        self.blocks.insert(key, (block.clone(), self.frame));
        block
    }

    fn lay_out(&self, text: &str, size: f32, max_width: f32, align: Align) -> Block {
        let mut lines: Vec<(Line, bool)> = Vec::new();
        for paragraph in text.split('\n') {
            let bidi = ParagraphBidiInfo::new(paragraph, None);
            let is_rtl = bidi.paragraph_level.is_rtl();
            let whole = self.line(&bidi, 0..paragraph.len(), size);
            if whole.width > max_width {
                let ranges = break_lines(paragraph, &whole.advances, max_width);
                let broken = ranges
                    .into_iter()
                    .map(|range| self.line(&bidi, range, size));
                lines.extend(broken.map(|line| (line, is_rtl)));
            } else {
                lines.push((whole, is_rtl));
            }
        }

        let (ascent, descent) = (self.fonts[0].ascent * size, self.fonts[0].descent * size);
        let line_height = (ascent + descent).round();
        let widths = lines.iter().map(|(line, _)| line.width);
        let width = widths.fold(0.0, f32::max).ceil();
        let area = if max_width.is_finite() {
            max_width
        } else {
            width
        };
        let mut glyphs = Vec::new();
        for (i, (line, is_rtl)) in lines.iter().enumerate() {
            let share = match (align, is_rtl) {
                (Align::Center, _) => 0.5,
                (Align::Start, false) | (Align::End, true) => 0.0,
                (Align::Start, true) | (Align::End, false) => 1.0,
            };
            // Whole pixels, so that a centered line does not look different.
            let left = ((area - line.width) * share).round();
            let baseline = (i as f32 * line_height + ascent).round();
            glyphs.extend(line.glyphs.iter().map(|glyph| Glyph {
                x: left + glyph.x,
                y: baseline + glyph.y,
                ..*glyph
            }));
        }
        Block {
            glyphs,
            width,
            height: lines.len() as f32 * line_height,
        }
    }

    /// The letters of a part of a paragraph, as one line.
    fn line(&self, bidi: &ParagraphBidiInfo, range: Range<usize>, size: f32) -> Line {
        let mut line = Line::default();
        if range.is_empty() {
            return line;
        }
        let mut buffer = Buffer::new();
        // `visual_runs` panics if all of a line is at the last level. Only hostile
        // text nests directions so deep.
        let is_deepest = |level: &Level| level.number() == Level::max_implicit_depth();
        let (levels, runs) = match bidi.levels[range.clone()].iter().all(is_deepest) {
            true => (bidi.levels.clone(), vec![range]),
            false => bidi.visual_runs(range),
        };
        for run in runs {
            let is_rtl = levels[run.start].is_rtl();
            let mut segments = self.segments(bidi.text, run);
            if is_rtl {
                segments.reverse();
            }
            for segment in segments {
                self.shape(bidi.text, segment, is_rtl, size, &mut buffer, &mut line);
            }
        }
        line
    }

    /// How far from the left the next letter goes if it is typed at this place in
    /// a single line of text: behind the letter before it.
    pub fn caret(&self, text: &str, at: usize, size: u32) -> f32 {
        let bidi = ParagraphBidiInfo::new(text, None);
        let line = self.line(&bidi, 0..text.len(), size as f32);
        // Several characters can share one letter.
        let clusters = line.advances.iter().map(|a| a.at);
        let last = clusters.filter(|&cluster| cluster < at).max();
        let mut x = 0.0;
        // Where the letter that was looked for starts and ends.
        let mut found: Option<(f32, f32, bool)> = None;
        for advance in &line.advances {
            let end = x + advance.width;
            if Some(advance.at) == last.or(Some(0)) {
                let (start, ..) = found.unwrap_or((x, end, false));
                found = Some((start, end, advance.is_rtl));
            }
            x = end;
        }
        // In front of the first letter, or behind the one before.
        let is_front = last.is_none();
        found.map_or(
            0.0,
            |(start, end, is_rtl)| {
                if is_rtl == is_front { end } else { start }
            },
        )
    }

    /// The place in a single line of text that is nearest to `x`, which is counted from
    /// the left end.
    pub fn place_at(&self, text: &str, x: f32, size: u32) -> usize {
        let bidi = ParagraphBidiInfo::new(text, None);
        let line = self.line(&bidi, 0..text.len(), size as f32);
        // Several letters can stand for one character, and several characters for one
        // letter.
        let mut starts: Vec<usize> = line.advances.iter().map(|a| a.at).collect();
        starts.sort_unstable();
        starts.dedup();
        let (mut left, mut nearest) = (0.0, (f32::INFINITY, 0));
        for advance in &line.advances {
            let next = starts.partition_point(|&start| start <= advance.at);
            let end = starts.get(next).copied().unwrap_or(text.len());
            let right = left + advance.width;
            let (first, last) = match advance.is_rtl {
                true => (right, left),
                false => (left, right),
            };
            for (at, side) in [(advance.at, first), (end, last)] {
                let distance = (side - x).abs();
                if distance < nearest.0 {
                    nearest = (distance, at);
                }
            }
            left = right;
        }
        nearest.1
    }

    /// Where the letters of a part of a single line are: the left and right side of each
    /// piece. There are several if the direction changes.
    pub fn sides(&self, text: &str, part: &Range<usize>, size: u32) -> Vec<(f32, f32)> {
        let bidi = ParagraphBidiInfo::new(text, None);
        let line = self.line(&bidi, 0..text.len(), size as f32);
        let mut sides: Vec<(f32, f32)> = Vec::new();
        let mut left = 0.0;
        for advance in &line.advances {
            let right = left + advance.width;
            if part.contains(&advance.at) {
                match sides.last_mut() {
                    Some((_, end)) if *end == left => *end = right,
                    _ => sides.push((left, right)),
                }
            }
            left = right;
        }
        sides
    }

    /// Splits text where the font or the script changes.
    fn segments(&self, text: &str, range: Range<usize>) -> Vec<Segment> {
        let mut segments: Vec<Segment> = Vec::new();
        for (at, c) in text[range.clone()].char_indices() {
            let at = range.start + at;
            let end = at + c.len_utf8();
            let own = Some(script(c.into()));
            let shared = [Script::COMMON, Script::INHERITED, Script::UNKNOWN];
            let own = own.filter(|script| !shared.contains(script));
            let has = |font: &Font| font.font.charmap().map_unicode(c).is_some();
            let last = segments.last_mut();
            // Spaces, digits and marks stay with the letters before them.
            let kept = last.as_ref().map(|last| last.font);
            let kept = kept.filter(|&font| own.is_none() && has(&self.fonts[font]));
            let font = kept.or_else(|| self.fonts.iter().position(|font| has(font)));
            match last {
                Some(last)
                    if font.is_none_or(|font| font == last.font)
                        && (own.is_none() || last.script.is_none() || own == last.script) =>
                {
                    last.range.end = end;
                    last.script = last.script.or(own);
                }
                _ => segments.push(Segment {
                    range: at..end,
                    font: font.unwrap_or(0),
                    script: own,
                }),
            }
        }
        segments
    }

    /// Adds letters at the right end of a line.
    fn shape(
        &self,
        text: &str,
        segment: Segment,
        is_rtl: bool,
        size: f32,
        buffer: &mut Buffer,
        line: &mut Line,
    ) {
        let Font { font, .. } = &*self.fonts[segment.font];
        buffer.clear();
        for (at, c) in text[segment.range.clone()].char_indices() {
            buffer.push(c.into(), (segment.range.start + at) as u32);
        }
        buffer.set_direction(match is_rtl {
            true => Direction::RightToLeft,
            false => Direction::LeftToRight,
        });
        buffer.set_script(segment.script);
        let most = buffer.len() * MAX_GLYPHS_PER_CHAR;
        let result = shape(&ShaperFont::new(font), buffer, ShapeOptions::new());
        if result.is_err() || buffer.len() > most {
            return; // A damaged font. Its letters are left out.
        }
        let scale = size / f32::from(font.units_per_em());
        let glyphs = buffer.glyph_infos().iter().zip(buffer.glyph_positions());
        for (info, position) in glyphs {
            let advance = position.x_advance as f32 * scale;
            line.glyphs.push(Glyph {
                font: segment.font,
                id: GlyphId::new(info.glyph_id),
                x: line.width + position.x_offset as f32 * scale,
                y: -position.y_offset as f32 * scale,
            });
            line.advances.push(Advance {
                at: info.cluster as usize,
                width: advance,
                is_rtl,
            });
            line.width += advance;
        }
    }
}

/// Where the lines of a paragraph are if none may be wider than `max`. Spaces
/// at the end of a line belong to none. A word that is too long is broken.
fn break_lines(text: &str, advances: &[Advance], max: f32) -> Vec<Range<usize>> {
    let mut widths = vec![0.0; text.len()];
    for advance in advances {
        widths[advance.at] += advance.width;
    }
    let mut lines = Vec::new();
    let (mut start, mut width) = (0, 0.0);
    // The end of the last word, the start of the next, and the width up to there.
    let mut space: Option<(usize, usize, f32)> = None;
    for (at, c) in text.char_indices() {
        if c == ' ' {
            width += widths[at];
            let word_end = match space {
                Some((end, next, _)) if next == at => end,
                _ => at,
            };
            space = Some((word_end, at + 1, width));
            continue;
        }
        // Without a width of its own it belongs to the letter before it.
        while widths[at] > 0.0 && width + widths[at] > max && at > start {
            let (end, next, before) = space.take().unwrap_or((at, at, width));
            lines.push(start..end);
            start = next;
            width -= before;
        }
        width += widths[at];
    }
    lines.push(start..text.trim_end_matches(' ').len().max(start));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lay_out(text: &str, max_width: f32, align: Align) -> Rc<Block> {
        Shaper::new().block(text, 20, max_width, align)
    }

    /// The places in the text of its letters, from left to right.
    fn order(text: &str) -> Vec<usize> {
        let bidi = ParagraphBidiInfo::new(text, None);
        let line = Shaper::new().line(&bidi, 0..text.len(), 20.0);
        line.advances.iter().map(|a| a.at).collect()
    }

    fn ids(text: &str) -> Vec<GlyphId> {
        let block = lay_out(text, f32::INFINITY, Align::Start);
        block.glyphs.iter().map(|g| g.id).collect()
    }

    #[test]
    fn arabic_letters_join_and_run_to_the_left() {
        // The first, middle and last form of one letter, and the form alone.
        let mut all = [ids("ححح"), ids("ح")].concat();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 4);
        assert_eq!(order("ححح"), [4, 2, 0]);
        // The second letter looks different after this one than after others.
        assert_ne!(ids("لا")[0], ids("حا")[0]);
    }

    #[test]
    fn directions_mix_in_one_line() {
        assert_eq!(order("a حح 12 c"), [0, 1, 7, 8, 6, 4, 2, 9, 10]);
    }

    #[test]
    fn the_engine_has_every_letter_of_its_languages() {
        let letters = "AZaz09 ÄÖÜäöüß éèçñå ÇĞİŞı ąęłż řšťž Ăệữ АЯая Ёё ЂЇЄҐ ΑΩαω \
            ءآأؤإئابةتثجحخدذرزسشصضطظعغفقكلمنهوىي ًٌٍَُِّْ پچژگ ؟،؛ ٠٩ «»—–…„“”‘’ €№";
        assert!(ids(letters).iter().all(|id| id.to_u32() != 0));
        // And a box for others, instead of nothing.
        assert_eq!(ids("漢"), [GlyphId::new(0)]);
    }

    #[test]
    fn the_caret_follows_the_direction_of_the_text() {
        let shaper = Shaper::new();
        let caret = |text: &str, at| shaper.caret(text, at, 20);
        let width = |text| lay_out(text, f32::INFINITY, Align::Start).width;
        assert_eq!(caret("", 0), 0.0);
        assert_eq!(caret("abc", 0), 0.0);
        assert!(caret("abc", 1) < caret("abc", 2));
        assert!((caret("abc", 3) - width("abc")).abs() < 1.0);
        assert!((caret("حح", 0) - width("حح")).abs() < 1.0);
        assert!(caret("حح", 2) < caret("حح", 0));
        assert_eq!(caret("حح", 4), 0.0);
        // Typing Arabic after "a " goes on at the left end of the Arabic part.
        assert!((caret("a حح", 6) - caret("a حح", 2)).abs() < 0.1);
    }

    #[test]
    fn a_click_finds_the_place_of_the_caret() {
        let shaper = Shaper::new();
        for text in ["", "abc fi", "حح", "a حح b", "e\u{301}x", "لا"] {
            for (at, _) in text.char_indices().chain([(text.len(), ' ')]) {
                let x = shaper.caret(text, at, 20);
                let found = shaper.place_at(text, x, 20);
                assert!(text.is_char_boundary(found));
                assert!(
                    (shaper.caret(text, found, 20) - x).abs() < 0.1,
                    "{text} {at}"
                );
            }
            assert!(text.is_char_boundary(shaper.place_at(text, -50.0, 20)));
        }
        assert_eq!(shaper.place_at("abc", 1000.0, 20), 3);
        assert_eq!(shaper.place_at("حح", 1000.0, 20), 0);
    }

    #[test]
    fn a_part_can_lie_in_several_pieces() {
        let shaper = Shaper::new();
        assert_eq!(shaper.sides("abc", &(1..1), 20), []);
        let [(left, right)] = shaper.sides("abc", &(1..2), 20)[..] else {
            panic!("one letter is one piece");
        };
        assert_eq!(left, shaper.caret("abc", 1, 20));
        assert_eq!(right, shaper.caret("abc", 2, 20));
        // "a " and the first Arabic letter, which is the right one of the two.
        assert_eq!(shaper.sides("a حح", &(0..4), 20).len(), 2);
    }

    #[test]
    fn lines_break_between_words_and_only_if_they_must() {
        let text = "one two  three ثلاثة أربعة fourfivesix seven";
        let whole = lay_out(text, f32::INFINITY, Align::Start);
        let line = whole.height;
        assert_eq!(lay_out(text, whole.width, Align::Start).height, line);
        for width in [40.0, 90.0, 150.0, 260.0, whole.width - 1.0] {
            let block = lay_out(text, width, Align::Start);
            assert!(block.height > line && block.width <= width, "{width}");
        }
        let (one, two) = ("aa bb", "aa\nbb");
        let width = lay_out("aa b", f32::INFINITY, Align::Start).width;
        let glyphs = |text| lay_out(text, width, Align::Start).glyphs.clone();
        assert_eq!(glyphs(one), glyphs(two));
        // A width that nothing fits in still ends.
        assert_eq!(lay_out("abc", 0.0, Align::Start).height, 3.0 * line);
    }

    #[test]
    fn lines_start_on_the_side_where_reading_starts() {
        let left = |text, align| {
            let block = lay_out(text, 500.0, align);
            block.glyphs.iter().map(|g| g.x).fold(f32::MAX, f32::min)
        };
        assert_eq!(left("abc", Align::Start), 0.0);
        assert!(left("abc", Align::End) > 400.0);
        assert!(left("بب", Align::Start) > 400.0);
        assert_eq!(left("بب", Align::End), 0.0);
        assert!((200.0..300.0).contains(&left("بب", Align::Center)));
    }

    #[test]
    fn untrusted_text_cannot_change_what_is_around_it() {
        let line = |name: &str| order(&format!("{}: hi", untrusted(name, 20)));
        for name in [
            "\u{202e}evil",
            "\u{2069}\u{202e}evil",
            "اسم",
            "evil\u{2067}",
        ] {
            let shown = line(name);
            let end = shown.len() - ": hi".len();
            assert!(shown[end..].is_sorted(), "{name:?} {shown:?}");
            assert!(shown[..end].iter().max() < shown[end..].first(), "{name:?}");
        }
        assert_eq!(
            untrusted("a\r\nb\u{0}\u{1b}[31m", 9),
            "\u{2068}a b[31m\u{2069}"
        );
        assert_eq!(untrusted("abcdef", 3), "\u{2068}abc\u{2069}");
        let marks = "e\u{301}\u{200d}\u{301}\u{34f}".repeat(4) + &"\u{301}".repeat(50);
        let most = untrusted(&marks, 1000);
        assert!(!most.contains("\u{301}\u{301}\u{301}"), "{most:?}");
        assert!(untrusted("لَّا", 9).contains("لَّا"));
    }

    #[test]
    fn long_and_hostile_text_is_cut_off() {
        let block = lay_out(&"a".repeat(MAX_CHARS + 100), f32::INFINITY, Align::Start);
        assert_eq!(block.glyphs.len(), MAX_CHARS);
        for text in ["aب", "\u{2067}a\u{2066}ب", "a\u{301}", "\n", "ب1", "aЯ"] {
            let start = std::time::Instant::now();
            lay_out(&text.repeat(MAX_CHARS), 300.0, Align::Start);
            // It takes about 0.1 seconds here.
            let time = start.elapsed().as_secs();
            assert!(time < 5, "{text:?} takes {time} seconds");
        }
    }

    #[test]
    fn directions_can_be_nested_as_deep_as_anyone_likes() {
        let plain = "a".repeat(100);
        let nested = "\u{2067}".repeat(70) + &plain;
        let height = |text| lay_out(text, 90.0, Align::Start).height;
        assert_eq!(height(&nested), height(&plain));
        assert!(Shaper::new().caret(&nested, nested.len(), 20) > 90.0);
    }

    #[test]
    fn text_is_forgotten_when_it_is_no_longer_shown() {
        let mut shaper = Shaper::new();
        for frame in 0..5 {
            shaper.next_frame();
            shaper.block(&frame.to_string(), 20, 100.0, Align::Start);
            let first = shaper.block("same", 20, 100.0, Align::Start);
            let again = shaper.block("same", 20, 100.0, Align::Start);
            assert!(Rc::ptr_eq(&first, &again));
        }
        assert_eq!(shaper.blocks.len(), 3);
    }
}
