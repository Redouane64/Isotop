// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the log says about a device. Alone in this program, because the log
//! belongs to all of it.

use audio_api::{Audio, Feed, Group, Speakers};
use audio_mixer::Player;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const RETRY: Duration = Duration::from_millis(30);

fn wait_until(what: &str, is_so: impl Fn() -> bool) {
    let start = Instant::now();
    while !is_so() {
        assert!(start.elapsed() < Duration::from_secs(20), "never {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_missing_device_is_reported_once_until_one_works() {
    static LOG: Mutex<Vec<u8>> = Mutex::new(Vec::new());
    struct Log;
    impl std::io::Write for Log {
        fn write(&mut self, text: &[u8]) -> std::io::Result<usize> {
            LOG.lock().unwrap().extend(text);
            Ok(text.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let count = |text| {
        let log = String::from_utf8(LOG.lock().unwrap().clone()).unwrap();
        log.lines().filter(|line| line.contains(text)).count()
    };
    let subscriber = tracing_subscriber::fmt().with_writer(|| Log);
    subscriber.with_ansi(false).init();

    let attempts = Arc::new(AtomicU32::new(0));
    let (sender, opened) = channel();
    let theirs = attempts.clone();
    let open = move |feed: Arc<dyn Feed>| match theirs.fetch_add(1, Ordering::SeqCst) {
        // These two open, but fail at once.
        3 | 4 => {
            feed.fail("fuse 1");
            Ok(Box::new(()) as _)
        }
        7 => {
            sender.send(feed)?;
            Ok(Box::new(()) as _)
        }
        _ => Err("fuse 2".into()),
    };
    let mut player = Player::start(Speakers(Box::new(open)), RETRY).unwrap();
    player.set_volume(Group::Effects, 1.0);
    let feed = opened.recv_timeout(Duration::from_secs(20)).unwrap();
    assert_eq!(count("fuse"), 1);
    wait_until("ready", || count("sound device ready") == 1);
    feed.fail("fuse 3");
    wait_until("tried again", || attempts.load(Ordering::SeqCst) > 10);
    drop(player);
    assert_eq!(count("fuse"), 2);
}
