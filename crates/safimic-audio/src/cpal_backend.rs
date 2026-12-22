//! cpal device backend: ALSA/PipeWire/PulseAudio on Linux, WASAPI on Windows.

use std::sync::Arc;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig};

use ringbuf::{HeapCons, HeapProd};

use crate::callbacks::{capture_samples, playback_samples};
use crate::engine::{Backend, BackendHandle, EngineStats, StartedBackend};
use crate::Error;

fn device_error(err: cpal::StreamError) -> String {
    err.to_string()
}

/// Lists the default host's input and output devices.
pub fn list_devices() -> Vec<String> {
    let host = cpal::default_host();
    let mut out = Vec::new();
    if let Ok(inputs) = host.input_devices() {
        for device in inputs {
            if let Ok(name) = device.name() {
                out.push(format!("input:  {name}"));
            }
        }
    }
    if let Ok(outputs) = host.output_devices() {
        for device in outputs {
            if let Ok(name) = device.name() {
                out.push(format!("output: {name}"));
            }
        }
    }
    out
}

/// The real device backend.
#[derive(Default)]
pub struct CpalBackend {
    /// Input device name; `None` uses the default input.
    pub input: Option<String>,
    /// Output device name; `None` uses the default output.
    pub output: Option<String>,
}

impl CpalBackend {
    /// Uses the default input and output devices.
    pub fn new() -> Self {
        Self::default()
    }

    /// Uses specific devices by name.
    pub fn with_devices(input: Option<String>, output: Option<String>) -> Self {
        Self { input, output }
    }
}

fn pick_device(
    devices: impl Iterator<Item = cpal::Device>,
    name: Option<&str>,
    kind: &str,
) -> Result<cpal::Device, Error> {
    let mut all: Vec<cpal::Device> = devices.collect();
    match name {
        Some(wanted) => {
            let found = all.iter().position(|d| {
                d.name()
                    .map(|n| n == wanted || n.contains(wanted))
                    .unwrap_or(false)
            });
            match found {
                Some(index) => Ok(all.swap_remove(index)),
                None => Err(Error::Device(format!(
                    "no {kind} device matches {wanted:?}"
                ))),
            }
        }
        None => all
            .into_iter()
            .next()
            .ok_or_else(|| Error::Device(format!("no {kind} device available"))),
    }
}

/// Streams kept alive by the engine until shutdown.
struct CpalHandle {
    _input: cpal::Stream,
    _output: cpal::Stream,
}

impl BackendHandle for CpalHandle {}

impl Backend for CpalBackend {
    fn start(
        &mut self,
        capture: HeapProd<f32>,
        playback: HeapCons<f32>,
        stats: Arc<EngineStats>,
    ) -> Result<StartedBackend, Error> {
        let host = cpal::default_host();
        let output = match self.output.as_deref() {
            Some(name) => pick_device(
                host.output_devices()
                    .map_err(|e| Error::Device(e.to_string()))?,
                Some(name),
                "output",
            )?,
            None => host
                .default_output_device()
                .ok_or_else(|| Error::Device("no default output device".into()))?,
        };
        let input = match self.input.as_deref() {
            Some(name) => pick_device(
                host.input_devices()
                    .map_err(|e| Error::Device(e.to_string()))?,
                Some(name),
                "input",
            )?,
            None => host
                .default_input_device()
                .ok_or_else(|| Error::Device("no default input device".into()))?,
        };

        let output_supported = output
            .default_output_config()
            .map_err(|e| Error::Device(format!("output config: {e}")))?;
        let sample_rate = output_supported.sample_rate().0;
        // The rings carry one rate for both directions: keep the input at the
        // output's rate, or fail with a clear message instead of playing
        // pitch-shifted audio.
        let input_default = input
            .default_input_config()
            .map_err(|e| Error::Device(format!("input config: {e}")))?;
        let input_supported = if input_default.sample_rate().0 == sample_rate {
            input_default
        } else {
            input
                .supported_input_configs()
                .map_err(|e| Error::Device(format!("input configs: {e}")))?
                .find(|c| c.min_sample_rate().0 <= sample_rate && sample_rate <= c.max_sample_rate().0)
                .map(|c| c.with_sample_rate(cpal::SampleRate(sample_rate)))
                .ok_or_else(|| {
                    Error::Device(format!(
                        "the input device cannot run at {sample_rate} Hz (the output rate);                          change the output device or its sample rate"
                    ))
                })?
        };
        let input_config = StreamConfig {
            channels: input_supported.channels(),
            sample_rate: input_supported.sample_rate(),
            buffer_size: cpal::BufferSize::Default,
        };
        let output_config = StreamConfig {
            channels: output_supported.channels(),
            sample_rate: output_supported.sample_rate(),
            buffer_size: cpal::BufferSize::Default,
        };

        let input_format = input_supported.sample_format();
        let input_stream = match input_format {
            SampleFormat::F32 => build_input::<f32>(&input, &input_config, capture, stats.clone()),
            SampleFormat::I16 => build_input::<i16>(&input, &input_config, capture, stats.clone()),
            SampleFormat::U16 => build_input::<u16>(&input, &input_config, capture, stats.clone()),
            other => Err(Error::Device(format!(
                "unsupported input sample format {other:?}"
            ))),
        }?;
        let output_stream = match output_supported.sample_format() {
            SampleFormat::F32 => build_output::<f32>(&output, &output_config, playback, stats),
            SampleFormat::I16 => build_output::<i16>(&output, &output_config, playback, stats),
            SampleFormat::U16 => build_output::<u16>(&output, &output_config, playback, stats),
            other => Err(Error::Device(format!(
                "unsupported output sample format {other:?}"
            ))),
        }?;
        input_stream
            .play()
            .map_err(|e| Error::Device(format!("input stream: {e}")))?;
        output_stream
            .play()
            .map_err(|e| Error::Device(format!("output stream: {e}")))?;

        Ok(StartedBackend {
            sample_rate,
            handle: Box::new(CpalHandle {
                _input: input_stream,
                _output: output_stream,
            }),
        })
    }
}

/// Keeps the capture stream at the playback rate.
///
/// The rings carry a single sample rate for both directions. If the input's
/// default rate differs from `target_rate`, the first supported range that
/// contains it is used; otherwise the caller gets a clear error instead of
/// pitch-shifted audio.
fn pick_input_config(
    default: cpal::SupportedStreamConfig,
    ranges: impl Iterator<Item = cpal::SupportedStreamConfigRange>,
    target_rate: u32,
) -> Result<cpal::SupportedStreamConfig, Error> {
    if default.sample_rate().0 == target_rate {
        return Ok(default);
    }
    ranges
        .filter(|c| c.min_sample_rate().0 <= target_rate && target_rate <= c.max_sample_rate().0)
        .max_by_key(|c| c.channels())
        .map(|c| c.with_sample_rate(cpal::SampleRate(target_rate)))
        .ok_or_else(|| {
            Error::Device(format!(
                "the input device cannot run at {target_rate} Hz (the output rate); \
                 change the output device or its sample rate"
            ))
        })
}

fn build_input<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    capture: HeapProd<f32>,
    stats: Arc<EngineStats>,
) -> Result<cpal::Stream, Error>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = config.channels as usize;
    let mut capture = capture;
    device
        .build_input_stream::<T, _, _>(
            config,
            move |data: &[T], _| capture_samples(data, &mut capture, &stats, channels),
            move |err| {
                let _ = device_error(err);
                // No logging here: the error callback may run on the audio thread.
            },
            None,
        )
        .map_err(|e| Error::Device(format!("input stream: {e}")))
}

fn build_output<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    playback: HeapCons<f32>,
    stats: Arc<EngineStats>,
) -> Result<cpal::Stream, Error>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels as usize;
    let mut playback = playback;
    device
        .build_output_stream::<T, _, _>(
            config,
            move |data: &mut [T], _| playback_samples(data, &mut playback, &stats, channels),
            move |err| {
                let _ = device_error(err);
            },
            None,
        )
        .map_err(|e| Error::Device(format!("output stream: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_config_follows_the_playback_rate() {
        use cpal::{SampleFormat, SampleRate, SupportedBufferSize, SupportedStreamConfig};
        let range = |min, max| {
            cpal::SupportedStreamConfigRange::new(
                1,
                SampleRate(min),
                SampleRate(max),
                SupportedBufferSize::Range { min: 64, max: 4096 },
                SampleFormat::F32,
            )
        };
        let default = SupportedStreamConfig::new(
            1,
            SampleRate(44_100),
            SupportedBufferSize::Range { min: 64, max: 4096 },
            SampleFormat::F32,
        );
        let picked =
            pick_input_config(default.clone(), [range(8_000, 96_000)].into_iter(), 48_000).unwrap();
        assert_eq!(picked.sample_rate().0, 48_000);
        // The default is kept when it already matches.
        let same = SupportedStreamConfig::new(
            1,
            SampleRate(48_000),
            SupportedBufferSize::Range { min: 64, max: 4096 },
            SampleFormat::F32,
        );
        assert_eq!(
            pick_input_config(same, std::iter::empty(), 48_000)
                .unwrap()
                .sample_rate()
                .0,
            48_000
        );
        // No range contains the target: a clear error, not pitch-shifted audio.
        let err = pick_input_config(default, [range(8_000, 41_000)].into_iter(), 48_000);
        assert!(matches!(err, Err(Error::Device(msg)) if msg.contains("48000 Hz")));
    }

    #[test]
    fn devices_are_listed_without_panicking() {
        // No assertion on content: CI machines may have no audio device.
        let _ = list_devices();
    }
}
