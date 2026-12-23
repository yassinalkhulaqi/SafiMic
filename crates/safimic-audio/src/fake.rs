//! Deterministic fake audio device for engine tests.
//!
//! The fake device has its own capture and playback "callbacks" running on
//! plain threads: capture emits a sine wave in device-sized blocks, playback
//! drains the processed samples into a recording ring the test can inspect.
//! There is no hardware and no real clock; pacing is a fixed short sleep so the
//! worker thread has time to keep up, and stalls can be injected on purpose.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};

use crate::engine::{Backend, BackendHandle, EngineStats, StartedBackend};
use crate::Error;

/// A fake capture/playback device.
pub struct FakeBackend {
    sample_rate: u32,
    blocks: usize,
    frames_per_block: usize,
    capture_stall_ms: u64,
    speed: f64,
    recorded: Option<HeapProd<f32>>,
}

impl FakeBackend {
    /// Creates a device that runs `blocks` blocks of `frames_per_block` frames.
    ///
    /// The returned consumer yields the playback output; drain it after the
    /// engine has stopped.
    pub fn new(sample_rate: u32, blocks: usize, frames_per_block: usize) -> (Self, HeapCons<f32>) {
        let recorded = HeapRb::<f32>::new(blocks * frames_per_block + 1);
        let (recorded, recorded_out) = recorded.split();
        (
            Self {
                sample_rate,
                blocks,
                frames_per_block,
                capture_stall_ms: 0,
                speed: 1.0,
                recorded: Some(recorded),
            },
            recorded_out,
        )
    }

    /// Makes the capture thread stall once, so the capture ring overflows.
    pub fn with_capture_stall(mut self, milliseconds: u64) -> Self {
        self.capture_stall_ms = milliseconds;
        self
    }

    /// Runs the fake clock faster than real time (1.0 is real time).
    ///
    /// Useful to smoke-test the app loop without waiting: the DSP still has to
    /// keep up with `speed` times real time.
    pub fn with_speed(mut self, speed: f64) -> Self {
        self.speed = speed.max(0.001);
        self
    }
}

struct FakeHandle {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl BackendHandle for FakeHandle {}

impl Drop for FakeHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

impl Backend for FakeBackend {
    fn start(
        &mut self,
        mut capture: HeapProd<f32>,
        mut playback: HeapCons<f32>,
        stats: Arc<EngineStats>,
    ) -> Result<StartedBackend, Error> {
        let mut recorded = self
            .recorded
            .take()
            .ok_or_else(|| Error::Device("fake backend started twice".into()))?;
        let stop = Arc::new(AtomicBool::new(false));
        let frames = self.frames_per_block;
        let blocks = self.blocks;
        let stall = self.capture_stall_ms;
        let rate = self.sample_rate;
        let block_time = Duration::from_secs_f64(frames as f64 / rate as f64 / self.speed);

        let capture_stop = stop.clone();
        let capture_stats = stats.clone();
        let capture_thread = std::thread::spawn(move || {
            let mut phase = 0.0f32;
            let step = 2.0 * std::f32::consts::PI * 440.0 / rate as f32;
            for block in 0..blocks {
                if capture_stop.load(Ordering::SeqCst) {
                    break;
                }
                if stall > 0 && block == blocks / 2 {
                    std::thread::sleep(Duration::from_millis(stall));
                }
                for _ in 0..frames {
                    let sample = 0.1 * phase.sin();
                    phase = (phase + step) % (2.0 * std::f32::consts::PI);
                    if capture.try_push(sample).is_ok() {
                        capture_stats
                            .captured_frames
                            .fetch_add(1, Ordering::Relaxed);
                    } else {
                        capture_stats
                            .capture_overflows
                            .fetch_add(1, Ordering::Relaxed);
                    }
                }
                // A device block takes `frames / rate` seconds; pacing at that rate
                // keeps the fake deterministic and the worker able to keep up.
                std::thread::sleep(block_time);
            }
        });

        let playback_stop = stop.clone();
        let playback_stats = stats;
        let playback_thread = std::thread::spawn(move || {
            for _ in 0..blocks {
                if playback_stop.load(Ordering::SeqCst) {
                    break;
                }
                for _ in 0..frames {
                    let sample = match playback.try_pop() {
                        Some(sample) => {
                            playback_stats.played_frames.fetch_add(1, Ordering::Relaxed);
                            sample
                        }
                        None => {
                            playback_stats
                                .playback_underruns
                                .fetch_add(1, Ordering::Relaxed);
                            0.0
                        }
                    };
                    let _ = recorded.try_push(sample);
                }
                std::thread::sleep(block_time);
            }
        });

        Ok(StartedBackend {
            sample_rate: self.sample_rate,
            handle: Box::new(FakeHandle {
                stop,
                threads: vec![capture_thread, playback_thread],
            }),
        })
    }
}
