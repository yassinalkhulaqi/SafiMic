//! Proves that the audio callbacks never allocate.
//!
//! This is a dedicated test binary with a counting global allocator and a
//! single test, so no other thread can disturb the counter.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use ringbuf::traits::{Producer, Split};
use ringbuf::HeapRb;
use safimic_audio::callbacks::{capture_samples, playback_samples};
use safimic_audio::engine::EngineStats;

struct CountingAllocator;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc_zeroed(layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

#[test]
fn callbacks_do_not_allocate() {
    let (mut capture, _capture_out) = HeapRb::<f32>::new(64).split();
    let (mut filled, mut playback) = HeapRb::<f32>::new(64).split();
    for i in 0..32 {
        filled.try_push(i as f32).unwrap();
    }
    let stats = EngineStats::default();
    let input = vec![0.25f32; 32];
    let mut output = vec![0.0f32; 32];

    ALLOCATIONS.store(0, Ordering::SeqCst);
    capture_samples(&input, &mut capture, &stats, 2);
    playback_samples(&mut output, &mut playback, &stats, 1);
    playback_samples(&mut output, &mut playback, &stats, 1);
    let allocations = ALLOCATIONS.load(Ordering::SeqCst);

    assert_eq!(allocations, 0, "the audio callbacks must not allocate");
    assert_eq!(stats.captured_frames.load(Ordering::Relaxed), 16);
    assert_eq!(stats.played_frames.load(Ordering::Relaxed), 32);
    assert_eq!(stats.playback_underruns.load(Ordering::Relaxed), 32);
    assert!(output.iter().all(|s| s.is_finite()));
}
