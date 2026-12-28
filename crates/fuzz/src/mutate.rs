// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Damages valid inputs in ways that keep most of their structure, because
//! random bytes rarely get past a reader's first check.

/// How an input is built, and so which parts can be damaged on their own.
#[derive(Clone, Copy)]
pub enum Shape {
    /// One packet.
    Packet,
    /// `Frame`s, one after the other.
    Frames,
    /// Lines of words. The words here are mixed into it.
    Text(&'static [&'static str]),
}

/// One step of a conversation: a number that says what the target does with it,
/// the length of the content as two bytes, and the content.
pub struct Frame<'a> {
    pub kind: u8,
    pub content: &'a [u8],
}

/// Any bytes are some list of frames: the last one is cut short if need be.
pub fn frames(mut input: &[u8]) -> Vec<Frame<'_>> {
    let mut frames = Vec::new();
    while let Some((&[kind, low, high], rest)) = input.split_first_chunk() {
        let length = usize::from(u16::from_le_bytes([low, high])).min(rest.len());
        let (content, rest) = rest.split_at(length);
        frames.push(Frame { kind, content });
        input = rest;
    }
    frames
}

pub fn frame(kind: u8, content: &[u8]) -> Vec<u8> {
    let content = &content[..content.len().min(usize::from(u16::MAX))];
    let mut bytes = vec![kind];
    bytes.extend((content.len() as u16).to_le_bytes());
    bytes.extend(content);
    bytes
}

/// SplitMix64.
pub struct Random(pub u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, end: usize) -> usize {
        (self.next() % end as u64) as usize
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }
}

pub fn mutate(shape: Shape, pool: &[Vec<u8>], random: &mut Random) -> Vec<u8> {
    let mut input = random.pick(pool).clone();
    let other = random.pick(pool);
    for _ in 0..=random.below(4) {
        input = match shape {
            Shape::Packet => bytes(input, other, random),
            _ if random.one_in(16) => bytes(input, other, random),
            Shape::Frames => frame_list(&input, other, random),
            Shape::Text(words) => lines(&input, other, words, random),
        };
    }
    input
}

fn bytes(mut input: Vec<u8>, other: &[u8], random: &mut Random) -> Vec<u8> {
    let at = random.below(input.len() + 1);
    let mut overwrite = |new: &[u8]| {
        for (old, new) in input[at..].iter_mut().zip(new) {
            *old = *new;
        }
    };
    match random.below(8) {
        0 => overwrite(&[random.next() as u8]),
        1 => overwrite(&[*random.pick(&[0, 1, 2, 3, 31, 32, 33, 127, 128, 255])]),
        2 => overwrite(&random.next().to_le_bytes()[..random.below(9)]),
        3 => {
            let n = *random.pick(&[
                0.0,
                -0.0,
                f32::MIN_POSITIVE,
                1e5,
                -1e5,
                100_001.0,
                f32::MAX,
                f32::INFINITY,
                f32::NAN,
            ]);
            overwrite(&n.to_le_bytes());
        }
        4 => overwrite(
            &random
                .pick(&[1u32, u32::MAX, u32::MAX - 1, 1 << 31])
                .to_le_bytes(),
        ),
        5 => input.truncate(at),
        6 => {
            input.truncate(at);
            input.extend(&other[random.below(other.len() + 1)..]);
        }
        _ => {
            let new = random.next().to_le_bytes();
            let new = &new[..random.below(9)];
            input.splice(at..at, new.iter().copied());
        }
    }
    input
}

/// Removes, repeats, moves or borrows a whole part. `false` leaves the list as
/// it was, and asks for a change inside a part.
fn parts<T: Clone>(list: &mut Vec<T>, other: &[T], random: &mut Random) -> bool {
    let at = random.below(list.len() + 1);
    match random.below(10) {
        0 if at < list.len() => {
            list.remove(at);
        }
        1 if at < list.len() => {
            // Rarely very often, to get to the limits on numbers.
            let most = *random.pick(&[2, 2, 2, 40, 40, 1000, 10_000]);
            let times = 1 + random.below(most);
            let part = list[at].clone();
            list.splice(at..at, std::iter::repeat_n(part, times));
        }
        2 if at < list.len() => {
            let to = random.below(list.len());
            list.swap(at, to);
        }
        3 if !other.is_empty() => list.insert(at, random.pick(other).clone()),
        _ => return false,
    }
    true
}

fn frame_list(input: &[u8], other: &[u8], random: &mut Random) -> Vec<u8> {
    let split = |input| -> Vec<Vec<u8>> {
        let frames = frames(input).into_iter();
        frames.map(|f| frame(f.kind, f.content)).collect()
    };
    let (mut list, others) = (split(input), split(other));
    if !parts(&mut list, &others, random) && !list.is_empty() {
        let at = random.below(list.len());
        let old = &list[at];
        let kind = if random.one_in(8) {
            random.next() as u8
        } else {
            old[0]
        };
        let borrowed = others.get(random.below(others.len() + 1));
        let content = bytes(old[3..].to_vec(), borrowed.map_or(&[], |b| &b[3..]), random);
        list[at] = frame(kind, &content);
    }
    list.concat()
}

fn lines(input: &[u8], other: &[u8], words: &[&str], random: &mut Random) -> Vec<u8> {
    let (input, other) = (
        String::from_utf8_lossy(input),
        String::from_utf8_lossy(other),
    );
    let mut list: Vec<String> = input.lines().map(String::from).collect();
    let others: Vec<String> = other.lines().map(String::from).collect();
    if !parts(&mut list, &others, random) && !list.is_empty() {
        let at = random.below(list.len());
        let mut line: Vec<String> = list[at].split_whitespace().map(String::from).collect();
        let borrowed = others.get(random.below(others.len() + 1));
        let borrowed: Vec<String> = borrowed
            .map_or("", |line| line)
            .split_whitespace()
            .map(String::from)
            .collect();
        if !parts(&mut line, &borrowed, random) && !line.is_empty() {
            let at = random.below(line.len());
            // Mostly numbers for numbers, so that the line stays valid.
            let is_number = line[at].parse::<f32>().is_ok();
            line[at] = if is_number != random.one_in(8) {
                number(random)
            } else {
                random.pick(words).to_string()
            };
        }
        list[at] = line.join(" ");
    }
    list.join("\n").into_bytes()
}

fn number(random: &mut Random) -> String {
    match random.below(4) {
        0 => random
            .pick(&[
                "0",
                "-0",
                "1",
                "-1",
                "0.01",
                "0.001",
                "0.0001",
                "1e-30",
                "90",
                "45",
                "360",
                "-360",
                "255",
                "999.999",
                "1000",
                "-1000",
                "1000.0001",
                "1e38",
                "1e39",
                "inf",
                "NaN",
                "1e",
                "+1",
            ])
            .to_string(),
        1 => (random.below(2001) as i32 - 1000).to_string(),
        // Close to other shapes, where rounding matters.
        2 => format!("{:.3}", random.below(20_001) as f32 / 1000.0 - 10.0),
        _ => f32::from_bits(random.next() as u32).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_can_start_from_anything() {
        let pool = [vec![], vec![0], b"\n\n".into(), vec![255; 40]];
        let mut random = Random(1);
        for shape in [Shape::Packet, Shape::Frames, Shape::Text(&["word"])] {
            for _ in 0..5000 {
                mutate(shape, &pool, &mut random);
            }
        }
    }

    #[test]
    fn frames_survive_the_trip() {
        let input = [frame(1, b"abc"), frame(2, b""), frame(3, b"x")].concat();
        let read: Vec<_> = frames(&input).iter().map(|f| (f.kind, f.content)).collect();
        assert_eq!(read, [(1, &b"abc"[..]), (2, b""), (3, b"x")]);
        let cut = frames(&input[..5]);
        assert_eq!((cut.len(), cut[0].content), (1, &b"ab"[..]));
    }
}
