// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A sound device asks for samples at a moment when waiting for memory could be
//! heard, so mixing must not touch the allocator.

use audio_api::*;
use audio_mixer::{MAX_VOICES, Mixer};
use glam::Vec3;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static USES: Cell<u32> = const { Cell::new(0) };
    static BYTES: Cell<isize> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: passes everything on to the allocator of the system.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        USES.set(USES.get() + 1);
        BYTES.set(BYTES.get() + layout.size() as isize);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        USES.set(USES.get() + 1);
        BYTES.set(BYTES.get() - layout.size() as isize);
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Ends after two parts.
struct Short(u32);

impl Stream for Short {
    fn rate(&self) -> u32 {
        22_050
    }
    fn read(&mut self, out: &mut Vec<[i16; 2]>) {
        if self.0 < 2 {
            self.0 += 1;
            out.extend([[1000; 2]; 200]);
        }
    }
    fn rewind(&mut self) {}
}

#[test]
fn mixing_neither_allocates_nor_frees() {
    let mut mixer = Mixer::new(48_000).unwrap();
    let mut out = [[0.0; 2]; 480];
    let mut uses = 0;
    for round in 0..10 {
        mixer.set_echo(f32::from(round % 3) / 2.0);
        let data = SoundData {
            rate: 22_050,
            samples: &[1000; 300],
        };
        for _ in 0..3 {
            let stream = Box::new(Short(0));
            mixer.play_stream(stream, Group::Music, false).unwrap();
        }
        mixer.read_streams();
        let sound = mixer.create_sound(&data).unwrap();
        for i in 0..2 * MAX_VOICES {
            let play = Play {
                sound,
                place: (i % 3 == 0).then_some(Place {
                    position: Vec3::X,
                    range: 10.0,
                }),
                volume: 1.0,
                group: Group::Effects,
                priority: round,
                repeat: i % 2 == 0,
                muffled: 0.0,
            };
            mixer.play(&play).unwrap();
        }
        // The last use of the samples may then be while they fade out.
        let destroy_after = round % 3;
        for block in 0..4 {
            if block == destroy_after {
                mixer.destroy_sound(sound);
            }
            let before = USES.get();
            mixer.mix(&mut out);
            uses += USES.get() - before;
        }
    }
    assert_eq!(uses, 0);
    assert_ne!(USES.get(), 0, "nothing is counted");
}

#[test]
fn music_that_changes_again_and_again_needs_no_more_memory() {
    let mut mixer = Mixer::new(48_000).unwrap();
    let mut out = [[0.0; 2]; 480];
    let mut most = 0;
    for round in 0..50 {
        let stream = Box::new(Short(0));
        let id = mixer.play_stream(stream, Group::Music, true).unwrap();
        mixer.read_streams();
        mixer.mix(&mut out);
        mixer.stop(id);
        mixer.mix(&mut out);
        if round < 5 {
            most = most.max(BYTES.get());
        }
    }
    assert!(BYTES.get() <= most, "{} {most}", BYTES.get());
}
