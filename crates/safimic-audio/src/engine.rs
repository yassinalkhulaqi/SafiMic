//! The device-agnostic engine: rings, worker thread and statistics.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};

use crate::Error;

/// Default ring capacity in mono frames (100 ms at 48 kHz).
pub const DEFAULT_RING_FRAMES: usize = 4800;

/// Engine sizing.
#[derive(Clone, Copy, Debug)]
pub struct EngineConfig {
    /// Frames the DSP worker processes at a time.
    pub block_frames: usize,
    /// Capacity of each ring in mono frames; must hold at least two blocks.
    pub ring_frames: usize,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            block_frames: 480,
            ring_frames: DEFAULT_RING_FRAMES,
        }
    }
}

impl EngineConfig {
    fn validate(&self) -> Result<(), Error> {
        if self.block_frames == 0 {
            return Err(Error::Config("block_frames must be positive".into()));
        }
        if self.ring_frames < 2 * self.block_frames {
            return Err(Error::Config(format!(
                "ring_frames ({}) must hold at least two blocks ({})",
                self.ring_frames,
                2 * self.block_frames
            )));
        }
        Ok(())
    }
}

/// Statistics shared by the audio callbacks and the worker.
#[derive(Debug, Default)]
pub struct EngineStats {
    /// Mono frames pushed by the capture callback.
    pub captured_frames: AtomicU64,
    /// Mono frames popped by the playback callback.
    pub played_frames: AtomicU64,
    /// Capture frames dropped because the capture ring was full.
    pub capture_overflows: AtomicU64,
    /// Playback frames lost because the playback ring was full.
    pub playback_overflows: AtomicU64,
    /// Silence frames inserted because the playback ring was empty.
    pub playback_underruns: AtomicU64,
    /// DSP blocks processed.
    pub processed_blocks: AtomicU64,
    /// Errors reported by the device streams.
    pub device_errors: AtomicU64,
}

/// A consistent copy of [`EngineStats`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EngineSnapshot {
    pub captured_frames: u64,
    pub played_frames: u64,
    pub capture_overflows: u64,
    pub playback_overflows: u64,
    pub playback_underruns: u64,
    pub processed_blocks: u64,
    pub device_errors: u64,
}

impl EngineStats {
    /// Reads all counters.
    pub fn snapshot(&self) -> EngineSnapshot {
        EngineSnapshot {
            captured_frames: self.captured_frames.load(Ordering::Relaxed),
            played_frames: self.played_frames.load(Ordering::Relaxed),
            capture_overflows: self.capture_overflows.load(Ordering::Relaxed),
            playback_overflows: self.playback_overflows.load(Ordering::Relaxed),
            playback_underruns: self.playback_underruns.load(Ordering::Relaxed),
            processed_blocks: self.processed_blocks.load(Ordering::Relaxed),
            device_errors: self.device_errors.load(Ordering::Relaxed),
        }
    }
}

/// Processing callback, created and run on the audio worker thread.
///
/// The DSP chain is `!Send` (DeepFilterNet holds `Rc`s), so the engine takes a
/// factory and calls it inside the worker thread; nothing is shared across threads.
pub trait Processor: 'static {
    /// Processes one block in place.
    fn process(&mut self, block: &mut [f32]);
}

impl<F: FnMut(&mut [f32]) + 'static> Processor for F {
    fn process(&mut self, block: &mut [f32]) {
        self(block)
    }
}

/// Creates the processor; runs on the worker thread.
pub type ProcessorFactory = Box<dyn FnOnce() -> Box<dyn Processor> + Send>;

/// What the backend must keep alive (streams, threads). Dropped on the
/// thread that started the backend.
pub trait BackendHandle {}

/// Returned by [`Backend::start`].
pub struct StartedBackend {
    /// Rate of the opened device streams, in hertz.
    pub sample_rate: u32,
    /// Owner of the streams; kept alive until the engine stops.
    pub handle: Box<dyn BackendHandle>,
}

/// The device side of the engine.
///
/// `start` runs on the backend's own thread; the streams and the handle are
/// dropped on that same thread when the engine stops.
pub trait Backend: Send + 'static {
    /// Opens the streams. `capture` is filled by the capture callback,
    /// `playback` is drained by the playback callback.
    fn start(
        &mut self,
        capture: HeapProd<f32>,
        playback: HeapCons<f32>,
        stats: Arc<EngineStats>,
    ) -> Result<StartedBackend, Error>;
}

/// A running full-duplex engine.
pub struct AudioEngine {
    stop: Arc<AtomicBool>,
    stats: Arc<EngineStats>,
    worker: Option<JoinHandle<()>>,
    owner: Option<JoinHandle<()>>,
    owner_stop: Option<mpsc::Sender<()>>,
    sample_rate: u32,
    config: EngineConfig,
}

impl AudioEngine {
    /// Starts a backend and the DSP worker.
    pub fn start(
        mut backend: impl Backend,
        config: EngineConfig,
        factory: ProcessorFactory,
    ) -> Result<Self, Error> {
        config.validate()?;
        let capture_ring = HeapRb::<f32>::new(config.ring_frames);
        let (capture_prod, mut capture_cons) = capture_ring.split();
        let playback_ring = HeapRb::<f32>::new(config.ring_frames);
        let (mut playback_prod, playback_cons) = playback_ring.split();
        let stats = Arc::new(EngineStats::default());
        let stop = Arc::new(AtomicBool::new(false));

        // Build the processor first (loading the DeepFilterNet model takes a moment)
        // and start the device only once it is ready, so no block is lost at startup.
        let (ready_tx, ready_rx) = mpsc::channel();
        let stop_flag = stop.clone();
        let worker_stats = stats.clone();
        let block_frames = config.block_frames;
        let worker = std::thread::Builder::new()
            .name("safimic-dsp".into())
            .spawn(move || {
                let mut processor = factory();
                let _ = ready_tx.send(());
                let mut block = vec![0.0f32; block_frames];
                while !stop_flag.load(Ordering::Relaxed) {
                    let mut filled = 0;
                    while filled < block_frames {
                        match capture_cons.try_pop() {
                            Some(sample) => {
                                block[filled] = sample;
                                filled += 1;
                            }
                            None => {
                                if stop_flag.load(Ordering::Relaxed) {
                                    return;
                                }
                                std::thread::sleep(Duration::from_millis(1));
                            }
                        }
                    }
                    processor.process(&mut block);
                    // Drop the whole block rather than half of it: a partial push
                    // would slip the playback stream mid-frame.
                    if playback_prod.vacant_len() >= block_frames {
                        for &sample in &block {
                            let _ = playback_prod.try_push(sample);
                        }
                    } else {
                        worker_stats
                            .playback_overflows
                            .fetch_add(block_frames as u64, Ordering::Relaxed);
                    }
                    worker_stats
                        .processed_blocks
                        .fetch_add(1, Ordering::Relaxed);
                }
            })
            .map_err(|e| Error::Device(format!("cannot spawn the DSP worker: {e}")))?;
        if ready_rx.recv().is_err() {
            return Err(Error::Device("the DSP worker died at startup".into()));
        }

        // The cpal streams are !Send on some platforms, so they are opened and
        // dropped on a dedicated owner thread.
        let (started_tx, started_rx) = mpsc::channel();
        let (owner_stop_tx, owner_stop_rx) = mpsc::channel::<()>();
        let owner_stats = stats.clone();
        let owner = std::thread::Builder::new()
            .name("safimic-audio-owner".into())
            .spawn(move || {
                let started = backend.start(capture_prod, playback_cons, owner_stats);
                let handle = match started {
                    Ok(started) => {
                        let _ = started_tx.send(Ok(started.sample_rate));
                        Some(started.handle)
                    }
                    Err(e) => {
                        let _ = started_tx.send(Err(e.to_string()));
                        None
                    }
                };
                // Park until shutdown, then drop the handle (and its streams)
                // on this thread.
                let _ = owner_stop_rx.recv();
                drop(handle);
            })
            .map_err(|e| Error::Device(format!("cannot spawn the audio owner thread: {e}")))?;

        let sample_rate = match started_rx.recv() {
            Ok(Ok(rate)) => rate,
            Ok(Err(msg)) => {
                let _ = owner_stop_tx.send(());
                let _ = owner.join();
                return Err(Error::Device(msg));
            }
            Err(_) => {
                let _ = owner_stop_tx.send(());
                let _ = owner.join();
                return Err(Error::Device("the audio owner thread died".into()));
            }
        };

        Ok(Self {
            stop,
            stats,
            worker: Some(worker),
            owner: Some(owner),
            owner_stop: Some(owner_stop_tx),
            sample_rate,
            config,
        })
    }

    /// Device sample rate, in hertz.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Engine sizing.
    pub fn config(&self) -> EngineConfig {
        self.config
    }

    /// Reads the shared counters.
    pub fn stats(&self) -> EngineSnapshot {
        self.stats.snapshot()
    }

    /// Stops the worker, closes the device streams and returns the final counters.
    pub fn stop(mut self) -> EngineSnapshot {
        self.shutdown();
        self.stats.snapshot()
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        if let Some(sender) = self.owner_stop.take() {
            let _ = sender.send(());
        }
        if let Some(owner) = self.owner.take() {
            let _ = owner.join();
        }
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeBackend;
    use std::sync::atomic::AtomicUsize;

    fn passthrough_config() -> EngineConfig {
        EngineConfig {
            block_frames: 96,
            ring_frames: 960,
        }
    }

    #[test]
    fn invalid_config_is_rejected() {
        let (backend, _recorded) = FakeBackend::new(48_000, 1, 96);
        let result = AudioEngine::start(
            backend,
            EngineConfig {
                block_frames: 480,
                ring_frames: 480,
            },
            Box::new(|| Box::new(|_: &mut [f32]| {})),
        );
        assert!(matches!(result, Err(Error::Config(_))));
    }

    #[test]
    fn processes_capture_into_playback() {
        let (backend, _recorded) = FakeBackend::new(48_000, 40, 48);
        let engine = AudioEngine::start(
            backend,
            passthrough_config(),
            Box::new(|| {
                Box::new(|block: &mut [f32]| {
                    for sample in block {
                        *sample *= 0.5;
                    }
                })
            }),
        )
        .expect("engine starts");
        // Wait (bounded) until the fake device has run all its blocks.
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while engine.stats().captured_frames < 40 * 48 && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        let stats = engine.stop();
        assert!(stats.processed_blocks > 0, "{stats:?}");
        assert!(stats.captured_frames > 0);
        assert!(stats.played_frames > 0);
        assert_eq!(stats.capture_overflows, 0);
        assert_eq!(stats.device_errors, 0);
    }

    #[test]
    fn processor_factory_runs_on_the_worker_thread() {
        let main_thread = std::thread::current().id();
        let seen = Arc::new(AtomicUsize::new(0));
        let seen_worker = seen.clone();
        let (backend, _recorded) = FakeBackend::new(48_000, 2, 48);
        let engine = AudioEngine::start(
            backend,
            passthrough_config(),
            Box::new(move || {
                if std::thread::current().id() != main_thread {
                    seen_worker.store(1, Ordering::SeqCst);
                }
                Box::new(|_: &mut [f32]| {})
            }),
        )
        .expect("engine starts");
        engine.stop();
        assert_eq!(seen.load(Ordering::SeqCst), 1);
    }
}
