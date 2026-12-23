//! Jitter buffer between the network thread and the audio capture thread.
//!
//! The phone sends 20 ms frames over TLS (TCP, so ordered). The buffer keeps a
//! small target of audio so network jitter does not starve the capture ring; it
//! caps the backlog so latency never grows without bound.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use safimic_audio::CaptureSource;

/// Samples per 20 ms frame at 48 kHz.
pub const FRAME_SAMPLES: usize = 960;

/// Counters shared with the UI.
#[derive(Debug, Default)]
pub struct LinkStats {
    /// Audio frames accepted from the phone.
    pub frames: AtomicU64,
    /// Samples accepted from the phone.
    pub samples: AtomicU64,
    /// Samples dropped because the buffer was full (the phone is late or fast).
    pub dropped: AtomicU64,
    /// Reads that had to wait for audio (the phone stalled).
    pub underruns: AtomicU64,
    /// Connections that failed the token check.
    pub auth_failures: AtomicU64,
    /// Completed connections.
    pub connections: AtomicU64,
}

/// A consistent copy of [`LinkStats`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct LinkStatsSnapshot {
    pub frames: u64,
    pub samples: u64,
    pub dropped: u64,
    pub underruns: u64,
    pub auth_failures: u64,
    pub connections: u64,
}

impl LinkStats {
    /// Reads all counters.
    pub fn snapshot(&self) -> LinkStatsSnapshot {
        LinkStatsSnapshot {
            frames: self.frames.load(Ordering::Relaxed),
            samples: self.samples.load(Ordering::Relaxed),
            dropped: self.dropped.load(Ordering::Relaxed),
            underruns: self.underruns.load(Ordering::Relaxed),
            auth_failures: self.auth_failures.load(Ordering::Relaxed),
            connections: self.connections.load(Ordering::Relaxed),
        }
    }
}

struct Inner {
    samples: VecDeque<f32>,
    /// Audio kept before playback starts (jitter cushion).
    target: usize,
    /// Hard cap; older audio is dropped beyond it.
    max: usize,
    /// A client is connected and sending.
    streaming: bool,
    /// Successful reads since the target last shrank.
    stable_reads: usize,
    /// Name and address of the connected client.
    client: Option<(String, String)>,
}

/// Shared buffer; the network side produces, the capture side consumes.
pub struct JitterBuffer {
    inner: Mutex<Inner>,
    ready: Condvar,
    stats: LinkStats,
}

/// Default jitter target: 3 frames (60 ms).
pub const DEFAULT_TARGET: usize = 3 * FRAME_SAMPLES;
/// Default cap: 10 frames (200 ms).
pub const DEFAULT_MAX: usize = 10 * FRAME_SAMPLES;
/// Smallest jitter target: 2 frames (40 ms).
pub const MIN_TARGET: usize = 2 * FRAME_SAMPLES;

impl Default for JitterBuffer {
    fn default() -> Self {
        Self::new(DEFAULT_TARGET, DEFAULT_MAX)
    }
}

impl JitterBuffer {
    /// Creates a buffer with a target and a cap in samples.
    pub fn new(target: usize, max: usize) -> Self {
        Self {
            inner: Mutex::new(Inner {
                samples: VecDeque::with_capacity(max),
                target,
                max: max.max(target + 1),
                streaming: false,
                stable_reads: 0,
                client: None,
            }),
            ready: Condvar::new(),
            stats: LinkStats::default(),
        }
    }

    /// Counters for the UI.
    pub fn stats(&self) -> &LinkStats {
        &self.stats
    }

    /// Marks a client as connected (or gone).
    pub fn set_client(&self, client: Option<(String, String)>) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.streaming = client.is_some();
        inner.client = client;
        if !inner.streaming {
            inner.samples.clear();
        }
        self.ready.notify_all();
    }

    /// Name and address of the connected client.
    pub fn client(&self) -> Option<(String, String)> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .client
            .clone()
    }

    /// Queues samples from the network.
    pub fn push(&self, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.samples.extend(samples.iter().copied());
        let overflow = inner.samples.len().saturating_sub(inner.max);
        if overflow > 0 {
            inner.samples.drain(..overflow);
            self.stats
                .dropped
                .fetch_add(overflow as u64, Ordering::Relaxed);
        }
        self.stats
            .samples
            .fetch_add(samples.len() as u64, Ordering::Relaxed);
        self.stats.frames.fetch_add(1, Ordering::Relaxed);
        self.ready.notify_all();
    }

    /// Number of buffered samples.
    pub fn buffered(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .samples
            .len()
    }

    /// Clears buffered audio.
    pub fn reset(&self) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .samples
            .clear();
    }

    fn read(&self, out: &mut [f32], timeout: Duration) -> usize {
        let deadline = Instant::now() + timeout;
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        // Hold a jitter cushion: wait until the target fill is available. The
        // target grows after an underrun and shrinks slowly when stable. With
        // no client the wait still runs (once) so the capture thread does not
        // spin while the phone is away.
        let wanted = out.len().min(inner.target);
        while inner.samples.len() < wanted {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            let (guard, result) = self
                .ready
                .wait_timeout(inner, deadline - now)
                .unwrap_or_else(|e| e.into_inner());
            inner = guard;
            if result.timed_out() && inner.samples.len() < wanted {
                break;
            }
        }
        let count = out.len().min(inner.samples.len());
        for slot in out.iter_mut().take(count) {
            *slot = inner.samples.pop_front().unwrap_or(0.0);
        }
        if inner.streaming {
            if count < wanted {
                self.stats.underruns.fetch_add(1, Ordering::Relaxed);
                inner.target = (inner.target + FRAME_SAMPLES / 2).min(inner.max / 2);
            } else {
                inner.stable_reads += 1;
                if inner.stable_reads >= 500 && inner.target > MIN_TARGET {
                    inner.target -= FRAME_SAMPLES / 2;
                    inner.stable_reads = 0;
                }
            }
        }
        // Beyond the target the phone is ahead of real time: trim the backlog
        // instead of letting latency grow.
        let excess = inner.samples.len().saturating_sub(inner.max);
        if excess > 0 {
            inner.samples.drain(..excess);
            self.stats
                .dropped
                .fetch_add(excess as u64, Ordering::Relaxed);
        }
        count
    }
}

/// The capture source handed to the audio engine.
pub struct PhoneSource {
    buffer: JitterBuffer,
}

impl PhoneSource {
    /// Wraps a buffer.
    pub fn new(buffer: JitterBuffer) -> Self {
        Self { buffer }
    }

    /// The underlying buffer (the network side pushes into it).
    pub fn buffer(&self) -> &JitterBuffer {
        &self.buffer
    }

    /// Counters for the UI.
    pub fn stats(&self) -> &LinkStats {
        self.buffer.stats()
    }

    /// Name and address of the connected client.
    pub fn client(&self) -> Option<(String, String)> {
        self.buffer.client()
    }
}

impl CaptureSource for PhoneSource {
    fn read(&self, out: &mut [f32], timeout: Duration) -> usize {
        self.buffer.read(out, timeout)
    }

    fn reset(&self) {
        self.buffer.reset();
    }

    fn name(&self) -> String {
        match self.buffer.client() {
            Some((name, _)) => format!("Phone ({name})"),
            None => "Phone".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_pushed_samples_in_order() {
        let buffer = JitterBuffer::default();
        buffer.push(&[0.1, 0.2, 0.3]);
        let mut out = [0.0f32; 3];
        assert_eq!(buffer.read(&mut out, Duration::from_millis(10)), 3);
        assert_eq!(out, [0.1, 0.2, 0.3]);
    }

    #[test]
    fn drops_the_oldest_audio_beyond_the_cap() {
        let buffer = JitterBuffer::new(4, 8);
        buffer.push(&[0.0; 5]);
        buffer.push(&[1.0; 5]);
        assert_eq!(buffer.buffered(), 8);
        let mut out = [9.0f32; 8];
        assert_eq!(buffer.read(&mut out, Duration::from_millis(10)), 8);
        // 2 samples of the first push were dropped: 3 zeros then five ones.
        assert_eq!(&out[..3], &[0.0; 3]);
        assert_eq!(&out[3..], &[1.0; 5]);
        assert_eq!(buffer.stats().snapshot().dropped, 2);
    }

    #[test]
    fn read_times_out_when_no_client() {
        let buffer = JitterBuffer::default();
        let mut out = [0.0f32; 10];
        let start = Instant::now();
        assert_eq!(buffer.read(&mut out, Duration::from_millis(30)), 0);
        assert!(
            start.elapsed() >= Duration::from_millis(25),
            "{:?}",
            start.elapsed()
        );
    }

    #[test]
    fn waiting_reader_wakes_on_push() {
        let buffer = std::sync::Arc::new(JitterBuffer::default());
        buffer.set_client(Some(("Pixel".into(), "1.2.3.4".into())));
        let writer = buffer.clone();
        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            writer.push(&[0.5; 4]);
        });
        let mut out = [0.0f32; 4];
        assert_eq!(buffer.read(&mut out, Duration::from_secs(2)), 4);
        assert_eq!(out, [0.5; 4]);
        handle.join().unwrap();
    }

    #[test]
    fn disconnecting_clears_and_unblocks() {
        let buffer = JitterBuffer::default();
        buffer.set_client(Some(("Pixel".into(), "1.2.3.4".into())));
        buffer.push(&[0.5; 4]);
        buffer.set_client(None);
        assert_eq!(buffer.buffered(), 0);
        let mut out = [0.0f32; 4];
        assert_eq!(buffer.read(&mut out, Duration::from_millis(10)), 0);
    }

    #[test]
    fn source_name_follows_the_client() {
        let source = PhoneSource::new(JitterBuffer::default());
        assert_eq!(source.name(), "Phone");
        source
            .buffer()
            .set_client(Some(("Pixel 7".into(), "1.2.3.4".into())));
        assert_eq!(source.name(), "Phone (Pixel 7)");
    }
}
