// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Any program on this computer can send requests that are refused, as many as it
//! likes. The log gets only their number.

use std::collections::BTreeMap;
use std::mem;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const BETWEEN: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Refusals(Mutex<Counted>);

#[derive(Default)]
struct Counted {
    /// For each status and reason. There are few, and none has text from a request.
    counts: BTreeMap<(u16, &'static str), u64>,
    logged: Option<Instant>,
}

impl Refusals {
    pub fn add(&self, status: u16, why: &'static str) {
        *self.counted().counts.entry((status, why)).or_default() += 1;
    }

    /// Logs a line for each reason since the last time, at most once a minute.
    pub fn log(&self, now: Instant) {
        let mut counted = self.counted();
        let is_early = counted.logged.is_some_and(|last| now < last + BETWEEN);
        if is_early || counted.counts.is_empty() {
            return;
        }
        counted.logged = Some(now);
        drop(counted);
        self.log_all();
    }

    pub fn log_all(&self) {
        let counts = mem::take(&mut self.counted().counts);
        for ((status, why), count) in counts {
            tracing::info!(
                status,
                why,
                count,
                "refused requests to the agent connection"
            );
        }
    }

    fn counted(&self) -> MutexGuard<'_, Counted> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{self, Guard};
    use std::io::{self, Write};
    use std::net::{Ipv4Addr, SocketAddr};
    use std::sync::Arc;

    #[derive(Clone, Default)]
    struct Log(Arc<Mutex<Vec<u8>>>);

    impl Write for Log {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().write(bytes)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_flood_of_refused_requests_writes_few_lines() {
        let secret = "0123456789abcdef";
        let guard = Guard::new(SocketAddr::from((Ipv4Addr::LOCALHOST, 5000)), secret);
        let head = "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:5000\r\nAuthorization: Bearer";
        let requests = [
            format!("{head} {secret}0\r\n\r\n"),
            format!("{head} {secret}\r\nOrigin: {secret}\r\n\r\n"),
        ];
        let (log, refusals) = (Log::default(), Refusals::default());
        let writer = log.clone();
        let subscriber = tracing_subscriber::fmt()
            .json()
            .with_writer(move || writer.clone())
            .finish();
        let start = Instant::now();
        tracing::subscriber::with_default(subscriber, || {
            // During 100 seconds.
            for i in 0..100_000 {
                let refused = http::read(requests[i % 2].as_bytes(), &guard)
                    .err()
                    .unwrap();
                refusals.add(refused.status, refused.why);
                refusals.log(start + Duration::from_millis(i as u64));
            }
            refusals.log_all();
        });
        let text = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
        assert!(!text.contains(secret));
        let count = |line: &str| {
            let line: serde_json::Value = serde_json::from_str(line).unwrap();
            line["fields"]["count"].as_u64().unwrap()
        };
        let counts: Vec<_> = text.lines().map(count).collect();
        // The very first, those of the first minute, and the rest, for two reasons.
        assert_eq!(counts, [1, 30_000, 30_000, 19_999, 20_000]);
    }
}
