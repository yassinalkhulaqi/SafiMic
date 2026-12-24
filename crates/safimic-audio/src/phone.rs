//! Playback-only backend for an external capture source (the phone link).
//!
//! The capture half of the engine is fed by a [`CaptureSource`] on a plain
//! thread; the playback half is a normal cpal output stream. The audio
//! callback itself stays allocation-free and lock-free.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, SizedSample, StreamConfig};
use ringbuf::traits::Producer;
use ringbuf::HeapProd;

use crate::capture_source::CaptureSource;
use crate::engine::{Backend, BackendHandle, EngineStats, StartedBackend};
use crate::Error;

/// How long the capture thread waits for the source before looping again.
const READ_TIMEOUT: Duration = Duration::from_millis(20);

/// Reads the source into the capture ring until the handle is dropped.
struct SourceHandle {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl BackendHandle for SourceHandle {}

impl Drop for SourceHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A backend whose input comes from a [`CaptureSource`].
pub struct PhoneBackend {
    source: Arc<dyn CaptureSource>,
    /// Output device name; `None` uses the default output.
    pub output: Option<String>,
}

impl PhoneBackend {
    /// Creates the backend over `source`, playing into `output`.
    pub fn new(source: Arc<dyn CaptureSource>, output: Option<String>) -> Self {
        Self { source, output }
    }
}

fn pick_output(
    host: &cpal::Host,
    name: Option<&str>,
) -> Result<(cpal::Device, cpal::SupportedStreamConfig), Error> {
    let device = match name {
        Some(wanted) => host
            .output_devices()
            .map_err(|e| Error::Device(e.to_string()))?
            .find(|d| {
                d.name()
                    .map(|n| n == wanted || n.contains(wanted))
                    .unwrap_or(false)
            })
            .ok_or_else(|| Error::Device(format!("no output device matches {wanted:?}")))?,
        None => host
            .default_output_device()
            .ok_or_else(|| Error::Device("no default output device".into()))?,
    };
    let supported = device
        .default_output_config()
        .map_err(|e| Error::Device(format!("output config: {e}")))?;
    Ok((device, supported))
}

/// Keeps the output stream at 48 kHz so the phone audio is not pitch-shifted.
fn config_at_48k(
    device: &cpal::Device,
    default: cpal::SupportedStreamConfig,
) -> Result<cpal::SupportedStreamConfig, Error> {
    const RATE: u32 = 48_000;
    if default.sample_rate().0 == RATE {
        return Ok(default);
    }
    device
        .supported_output_configs()
        .map_err(|e| Error::Device(e.to_string()))?
        .filter(|c| c.min_sample_rate().0 <= RATE && RATE <= c.max_sample_rate().0)
        .max_by_key(|c| c.channels())
        .map(|c| c.with_sample_rate(cpal::SampleRate(RATE)))
        .ok_or_else(|| {
            Error::Device(format!(
                "the output device cannot run at {RATE} Hz, which the phone link needs"
            ))
        })
}

fn build_output<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    playback: ringbuf::HeapCons<f32>,
    stats: Arc<EngineStats>,
) -> Result<cpal::Stream, Error>
where
    T: SizedSample + cpal::FromSample<f32>,
{
    let channels = config.channels as usize;
    let mut playback = playback;
    use ringbuf::traits::Consumer;
    device
        .build_output_stream::<T, _, _>(
            config,
            move |data: &mut [T], _| {
                for frame in data.chunks_mut(channels) {
                    let sample = match playback.try_pop() {
                        Some(sample) => {
                            stats.played_frames.fetch_add(1, Ordering::Relaxed);
                            sample
                        }
                        None => {
                            stats.playback_underruns.fetch_add(1, Ordering::Relaxed);
                            0.0
                        }
                    };
                    for out in frame.iter_mut() {
                        *out = T::from_sample(sample);
                    }
                }
            },
            |_err| {},
            None,
        )
        .map_err(|e| Error::Device(format!("output stream: {e}")))
}

impl Backend for PhoneBackend {
    fn start(
        &mut self,
        capture: HeapProd<f32>,
        playback: ringbuf::HeapCons<f32>,
        stats: Arc<EngineStats>,
    ) -> Result<StartedBackend, Error> {
        let host = cpal::default_host();
        let (device, supported) = pick_output(&host, self.output.as_deref())?;
        let supported = config_at_48k(&device, supported)?;
        let config = StreamConfig {
            channels: supported.channels(),
            sample_rate: supported.sample_rate(),
            buffer_size: cpal::BufferSize::Default,
        };
        let stream = match supported.sample_format() {
            SampleFormat::F32 => build_output::<f32>(&device, &config, playback, stats),
            SampleFormat::I16 => build_output::<i16>(&device, &config, playback, stats),
            SampleFormat::U16 => build_output::<u16>(&device, &config, playback, stats),
            other => Err(Error::Device(format!(
                "unsupported output sample format {other:?}"
            ))),
        }?;
        stream
            .play()
            .map_err(|e| Error::Device(format!("output stream: {e}")))?;

        let stop = Arc::new(AtomicBool::new(false));
        let thread = spawn_capture(self.source.clone(), capture, stop.clone())
            .map_err(|e| Error::Device(format!("cannot spawn the capture thread: {e}")))?;

        Ok(StartedBackend {
            sample_rate: 48_000,
            handle: Box::new(SourceHandle {
                stop,
                thread: Some(thread),
            }),
        })
    }
}

/// Reads `source` into `capture` until `stop` is set.
fn spawn_capture(
    source: Arc<dyn CaptureSource>,
    capture: HeapProd<f32>,
    stop: Arc<AtomicBool>,
) -> std::io::Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("safimic-phone-capture".into())
        .spawn(move || {
            let mut capture = capture;
            let mut buffer = vec![0.0f32; 960];
            while !stop.load(Ordering::SeqCst) {
                let read = source.read(&mut buffer, READ_TIMEOUT);
                for &sample in &buffer[..read] {
                    if capture.try_push(sample).is_err() {
                        break;
                    }
                }
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ringbuf::traits::{Consumer, Split};
    use std::sync::Mutex;

    struct SineSource {
        phase: Mutex<f32>,
        reads: Mutex<usize>,
    }

    impl CaptureSource for SineSource {
        fn read(&self, out: &mut [f32], _timeout: Duration) -> usize {
            let mut phase = self.phase.lock().unwrap();
            for sample in out.iter_mut() {
                *sample = phase.sin() * 0.1;
                *phase = (*phase + 0.1) % std::f32::consts::TAU;
            }
            *self.reads.lock().unwrap() += 1;
            out.len()
        }

        fn reset(&self) {
            *self.phase.lock().unwrap() = 0.0;
        }

        fn name(&self) -> String {
            "test sine".into()
        }
    }

    #[test]
    fn capture_thread_feeds_the_ring_and_stops() {
        let source = Arc::new(SineSource {
            phase: Mutex::new(0.0),
            reads: Mutex::new(0),
        });
        let ring = ringbuf::HeapRb::<f32>::new(4096);
        let (capture, mut consumer) = ring.split();
        let stop = Arc::new(AtomicBool::new(false));
        let thread = spawn_capture(source.clone(), capture, stop.clone()).unwrap();

        let mut got = 0;
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while got < 960 && std::time::Instant::now() < deadline {
            if consumer.try_pop().is_some() {
                got += 1;
            } else {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        assert!(got >= 960, "only {got} samples arrived");
        assert!(*source.reads.lock().unwrap() > 0);

        stop.store(true, Ordering::SeqCst);
        thread.join().unwrap();
        assert_eq!(source.name(), "test sine");
    }
}
