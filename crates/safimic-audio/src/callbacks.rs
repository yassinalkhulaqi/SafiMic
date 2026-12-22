//! Device callback bodies, shared by the real and fake backends.
//!
//! These run on the audio thread: they must not allocate, lock or block.
//! `tests/no_alloc.rs` proves that with a counting allocator.

use std::sync::atomic::Ordering;

use cpal::{FromSample, SizedSample};
use ringbuf::traits::{Consumer, Producer};
use ringbuf::{HeapCons, HeapProd};

use crate::engine::EngineStats;

/// Capture callback body: downmix interleaved frames to mono and push them.
pub fn capture_samples<T>(
    data: &[T],
    capture: &mut HeapProd<f32>,
    stats: &EngineStats,
    channels: usize,
) where
    T: SizedSample,
    f32: FromSample<T>,
{
    if channels == 0 {
        return;
    }
    for frame in data.chunks_exact(channels) {
        let mut mono = 0.0f32;
        for sample in frame {
            mono += sample.to_sample::<f32>();
        }
        mono /= channels as f32;
        if capture.try_push(mono).is_ok() {
            stats.captured_frames.fetch_add(1, Ordering::Relaxed);
        } else {
            stats.capture_overflows.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Playback callback body: pop mono samples and fan them out to every channel.
pub fn playback_samples<T>(
    data: &mut [T],
    playback: &mut HeapCons<f32>,
    stats: &EngineStats,
    channels: usize,
) where
    T: SizedSample + FromSample<f32>,
{
    if channels == 0 {
        return;
    }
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
        for slot in frame {
            *slot = T::from_sample(sample);
        }
    }
}
