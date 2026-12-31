// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Writes saved games beside the running one, because a slow disk would stop the
//! picture.

use crate::says::*;
use crate::shell::failed;
use project::ShortName;
use render_api::Image;
use saves::{Folder, Info, Picture};
use std::io;
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::thread::{Builder, JoinHandle};
use texts::Text;

/// More have to wait, because each needs memory.
const MAX_WAITING: usize = 4;

enum Job {
    Write {
        name: ShortName,
        info: Box<Info>,
        state: Vec<u8>,
        seen: Option<Image>,
    },
    Delete(ShortName),
}

/// Does one thing after another, and everything before it is dropped.
pub struct Saver {
    folder: Folder,
    jobs: Option<SyncSender<Job>>,
    /// What went wrong with each job, if anything.
    done: Receiver<Option<Text>>,
    running: usize,
    thread: Option<JoinHandle<()>>,
}

impl Saver {
    pub fn new(folder: Folder) -> io::Result<Self> {
        let (jobs, next) = sync_channel(MAX_WAITING);
        let (tell, done) = channel();
        let its_folder = folder.clone();
        let work = move || work(&its_folder, &next, &tell);
        Ok(Self {
            folder,
            jobs: Some(jobs),
            done,
            running: 0,
            thread: Some(Builder::new().name("saver".into()).spawn(work)?),
        })
    }

    /// The saved game gets a small copy of what the player has `seen`.
    pub fn write(&mut self, name: ShortName, info: Info, state: Vec<u8>, seen: Option<Image>) {
        let info = Box::new(info);
        self.start(Job::Write {
            name,
            info,
            state,
            seen,
        });
    }

    pub fn delete(&mut self, name: ShortName) {
        self.start(Job::Delete(name));
    }

    fn start(&mut self, job: Job) {
        self.running += 1;
        // If the thread has crashed, `finish` says so.
        let _ = self.jobs.as_ref().map(|jobs| jobs.send(job));
    }

    /// What went wrong since the last call.
    pub fn problems(&mut self) -> Vec<Text> {
        let mut problems = Vec::new();
        for problem in self.done.try_iter() {
            self.running -= 1;
            problems.extend(problem);
        }
        problems
    }

    /// Waits until everything is done. Also returns what went wrong.
    pub fn finish(&mut self) -> Vec<Text> {
        let mut problems = Vec::new();
        while self.running > 0 {
            match self.done.recv() {
                Ok(problem) => {
                    self.running -= 1;
                    problems.extend(problem);
                }
                Err(_) => {
                    self.running = 0;
                    problems.push(SAVING_CRASHED.into());
                }
            }
        }
        problems
    }

    pub fn is_done(&self) -> bool {
        self.running == 0
    }

    /// Up to date only after [`finish`](Self::finish).
    pub fn folder(&self) -> &Folder {
        &self.folder
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        // The thread ends after the last job.
        self.jobs = None;
        let _ = self.thread.take().map(JoinHandle::join);
    }
}

fn work(folder: &Folder, jobs: &Receiver<Job>, tell: &Sender<Option<Text>>) {
    for job in jobs {
        let done = match job {
            Job::Write {
                name,
                mut info,
                state,
                seen,
            } => {
                info.picture = seen.as_ref().and_then(smaller);
                let done = folder.write(&name, &info, &state);
                done.map_err(|why| failed(CANT_SAVE_AS, why).with("name", &*name))
            }
            Job::Delete(name) => {
                (folder.delete(&name)).map_err(|why| failed(CANT_DELETE, why).with("name", &*name))
            }
        };
        if tell.send(done.err()).is_err() {
            return;
        }
    }
}

/// The same picture in the size that a saved game can have. Each pixel is the average of
/// those that it stands for.
fn smaller(image: &Image) -> Option<Picture> {
    let (width, height) = (u64::from(image.width), u64::from(image.height));
    let (most_wide, most_high) = (
        u64::from(Picture::MAX_WIDTH),
        u64::from(Picture::MAX_HEIGHT),
    );
    if width == 0 || height == 0 {
        return None;
    }
    let [wide, high] = if width * most_high > height * most_wide {
        let wide = width.min(most_wide);
        [wide, (height * wide / width).max(1)]
    } else {
        let high = height.min(most_high);
        [(width * high / height).max(1), high]
    };
    let rows: Vec<&[[u8; 4]]> = (image.rgba.as_chunks().0)
        .chunks_exact(width as usize)
        .collect();
    let part = |index, of, all: u64| (index * all / of) as usize..((index + 1) * all / of) as usize;
    let mut pixels = Vec::with_capacity((wide * high * 3) as usize);
    for y in 0..high {
        let rows = rows.get(part(y, high, height))?;
        for x in 0..wide {
            let columns = part(x, wide, width);
            let mut sum = [0; 3];
            for pixel in rows.iter().flat_map(|row| &row[columns.clone()]) {
                for (sum, value) in sum.iter_mut().zip(pixel) {
                    *sum += u64::from(*value);
                }
            }
            let count = (rows.len() * columns.len()) as u64;
            pixels.extend(sum.map(|sum| (sum / count) as u8));
        }
    }
    Some(Picture {
        width: wide as u32,
        height: high as u32,
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_gets_smaller_and_keeps_its_shape() {
        for (size, wanted) in [
            ([1280, 720], [320, 180]),
            ([1000, 1000], [180, 180]),
            ([3000, 100], [320, 10]),
            ([5000, 1], [320, 1]),
            ([1, 5000], [1, 180]),
            ([100, 50], [100, 50]),
            ([321, 181], [319, 180]),
        ] {
            let [width, height] = size;
            // Red on the left half, green at the top, and never blue.
            let pixel = |i: u32| {
                let (x, y) = (i % width, i / width);
                let half = |is| if is { 200 } else { 0 };
                [half(x * 2 < width), half(y * 2 < height), 0, 255]
            };
            let image = Image {
                width,
                height,
                rgba: (0..width * height).flat_map(pixel).collect(),
            };
            let picture = smaller(&image).unwrap();
            assert_eq!([picture.width, picture.height], wanted, "{size:?}");
            let pixels: &[[u8; 3]] = picture.pixels.as_chunks().0;
            assert_eq!(pixels.len() as u32, wanted[0] * wanted[1]);
            if width >= 4 && height >= 4 {
                assert_eq!(pixels[0], [200, 200, 0]);
                assert_eq!(pixels[pixels.len() - 1], [0; 3]);
            }
        }
    }
}
