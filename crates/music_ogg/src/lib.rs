// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Plays music from Ogg Vorbis files, a little at a time.

mod codebooks;

use audio_api::{MusicFormat, MusicFormats, SoundData, Stream};
use lewton::audio::{PreviousWindowRight, read_audio_packet_generic};
use lewton::header::{IdentHeader, SetupHeader, read_header_ident, read_header_setup};
use lewton::samples::{InterleavedSamples, Samples};
use modules::{Module, Provides, RegisterError, Registry};
use ogg::PacketReader;
use std::io::Cursor;
use std::sync::Arc;

pub struct OggModule;

impl Module for OggModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "music_ogg",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Choice("music")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let formats = registry.slot::<MusicFormats>();
        formats.0.push(MusicFormat {
            ending: "ogg",
            open: |file| Ok(Box::new(Music::open(file)?)),
        });
        Ok(())
    }
}

type Packets = PacketReader<Cursor<Arc<[u8]>>>;

/// Parts of a file in a row that may hold nothing or be damaged.
const MAX_EMPTY: usize = 64;

/// The first recording in a file. Others after it are left out.
pub struct Music {
    file: Arc<[u8]>,
    ident: IdentHeader,
    setup: SetupHeader,
    /// `None` at the end, until it is rewound.
    packets: Option<Packets>,
    /// Which recording it is.
    serial: u32,
    /// The end of the last part, which fades into the next one.
    last: PreviousWindowRight,
    /// Samples so far.
    position: u64,
}

impl Music {
    /// Reads only the beginning.
    pub fn open(file: Arc<[u8]>) -> Result<Self, String> {
        let mut packets = PacketReader::new(Cursor::new(Arc::clone(&file)));
        let mut next = || {
            let packet = packets.read_packet();
            let packet = packet.map_err(|error| format!("can't be read: {error}"))?;
            packet.ok_or_else(|| "ends too early".to_owned())
        };
        // The second is about the author and the like.
        let [first, _, third] = [next()?, next()?, next()?];
        let wrong = |error| format!("is not Ogg Vorbis: {error}");
        let ident = read_header_ident(&first.data).map_err(wrong)?;
        let (rate, channels) = (ident.audio_sample_rate, ident.audio_channels);
        SoundData::check_rate(rate)
            .map_err(|_| format!("has {rate} samples per second, which can't be played"))?;
        if !(1..=2).contains(&channels) {
            return Err(format!("has {channels} channels, but must have one or two"));
        }
        if !codebooks::are_small(&third.data) {
            return Err("has damaged or too large tables".into());
        }
        let blocks = (ident.blocksize_0, ident.blocksize_1);
        let setup = read_header_setup(&third.data, channels, blocks).map_err(wrong)?;
        Ok(Self {
            file,
            ident,
            setup,
            packets: Some(packets),
            serial: first.stream_serial(),
            last: PreviousWindowRight::new(),
            position: 0,
        })
    }

    /// Returns whether there may be more.
    fn read_part(&mut self, out: &mut Vec<[i16; 2]>) -> bool {
        let Some(Ok(Some(packet))) = self.packets.as_mut().map(PacketReader::read_packet) else {
            return false;
        };
        if packet.stream_serial() != self.serial {
            return false;
        }
        let part = read_audio_packet_generic::<InterleavedSamples<i16>>(
            &self.ident,
            &self.setup,
            &packet.data,
            &mut self.last,
        );
        // What is damaged is left out.
        if let Ok(mut part) = part {
            if packet.last_in_stream() {
                // The last part is longer than the music.
                part.truncate(packet.absgp_page().saturating_sub(self.position) as usize);
            }
            let count = part.num_samples() as u64;
            self.position = self.position.saturating_add(count);
            let ears = |moment: &[i16]| [moment[0], moment[moment.len() - 1]];
            out.extend(part.samples.chunks_exact(part.channel_count).map(ears));
        }
        if packet.last_in_page() {
            self.position = packet.absgp_page();
        }
        true
    }
}

impl Stream for Music {
    fn rate(&self) -> u32 {
        self.ident.audio_sample_rate
    }

    fn read(&mut self, out: &mut Vec<[i16; 2]>) {
        let before = out.len();
        for _ in 0..MAX_EMPTY {
            if !self.read_part(out) {
                break;
            }
            if out.len() > before {
                return;
            }
        }
        self.packets = None;
    }

    fn rewind(&mut self) {
        let mut packets = PacketReader::new(Cursor::new(Arc::clone(&self.file)));
        let begins = (0..3).all(|_| matches!(packets.read_packet(), Ok(Some(_))));
        self.packets = begins.then_some(packets);
        self.last = PreviousWindowRight::new();
        self.position = 0;
    }

    /// From the last page of the recording, each of which says where it ends.
    fn length(&self) -> Option<u64> {
        let end = |page: &[u8]| {
            let (start, rest) = page.split_first_chunk::<4>()?;
            // After the version and the type.
            let (position, rest) = rest.get(2..)?.split_first_chunk()?;
            let (serial, rest) = rest.split_first_chunk()?;
            // After the number of the page and its checksum.
            let (parts, rest) = rest.get(8..)?.split_first()?;
            let (sizes, rest) = rest.split_at_checked(usize::from(*parts))?;
            let size = sizes.iter().map(|size| usize::from(*size)).sum();
            let is_own = start == b"OggS" && u32::from_le_bytes(*serial) == self.serial;
            // Of a file that was cut off, the last page can't be played.
            let is_own = is_own && rest.len() >= size;
            is_own.then(|| u64::from_le_bytes(*position))
        };
        let mut starts = (0..self.file.len()).rev();
        // On a page where no part ends, it is the largest number.
        let length = starts.find_map(|at| end(&self.file[at..]).filter(|end| *end != u64::MAX));
        length.filter(|length| *length > 0)
    }
}
