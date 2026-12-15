//! Standalone single-threaded allocation & audio callback timing test (A1).
//!
//! Wraps the system allocator ONLY inside this test binary so normal application builds incur
//! zero allocator instrumentation overhead.

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use nemora_audio::dsp::Chain;
use nemora_audio::excerpt::{Command, Voice};
use nemora_audio::output::{Control, Output};
use nemora_audio::parametric::{Filter, Kind, Profile};
use nemora_audio::reverb::Size;

mod common;

struct CountingAlloc;

static ALLOC_COUNT: AtomicU64 = AtomicU64::new(0);
static ALLOC_BYTES: AtomicU64 = AtomicU64::new(0);
static DEALLOC_COUNT: AtomicU64 = AtomicU64::new(0);
static DEALLOC_BYTES: AtomicU64 = AtomicU64::new(0);

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        ALLOC_BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        DEALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        DEALLOC_BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        ALLOC_BYTES.fetch_add(new_size as u64, Ordering::Relaxed);
        DEALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        DEALLOC_BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

#[derive(Debug, Clone, Copy)]
struct AllocStats {
    allocs: u64,
    alloc_bytes: u64,
    deallocs: u64,
    dealloc_bytes: u64,
    elapsed_us: u64,
}

fn measure_allocs(f: impl FnOnce()) -> AllocStats {
    ALLOC_COUNT.store(0, Ordering::SeqCst);
    ALLOC_BYTES.store(0, Ordering::SeqCst);
    DEALLOC_COUNT.store(0, Ordering::SeqCst);
    DEALLOC_BYTES.store(0, Ordering::SeqCst);
    let t0 = Instant::now();
    f();
    let elapsed_us = t0.elapsed().as_micros() as u64;
    let allocs = ALLOC_COUNT.load(Ordering::SeqCst);
    let alloc_bytes = ALLOC_BYTES.load(Ordering::SeqCst);
    let deallocs = DEALLOC_COUNT.load(Ordering::SeqCst);
    let dealloc_bytes = DEALLOC_BYTES.load(Ordering::SeqCst);
    AllocStats { allocs, alloc_bytes, deallocs, dealloc_bytes, elapsed_us }
}

fn pct(sorted: &[u64], p: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = ((sorted.len() as f64 * p).ceil() as usize).saturating_sub(1).min(sorted.len() - 1);
    sorted[idx]
}

#[test]
fn a1_dsp_chain_and_callback_allocations_and_timing() {
    // Measure the excerpt callback separately from decoding. Include the attack, tail and EOF.
    let wav = common::Wav::new("alloc", 48000, 1, &vec![0.5; 48000]);
    let (mut voice, mut renderer) = Voice::detached(48000, 2, |_| {});
    voice.command(Command::Start { token: 1, path: wav.0.clone(), start: 0.1, length: Some(0.1) });
    voice.pump();
    let mut block = [0.0; 960];
    let mut heard = false;
    let excerpt = measure_allocs(|| {
        for _ in 0..20 {
            renderer.fill(black_box(&mut block));
            heard |= block[0] != 0.0;
        }
    });
    assert!(heard);
    assert!(block.iter().all(|s| *s == 0.0));
    assert_eq!((excerpt.allocs, excerpt.deallocs), (0, 0));

    // 1. Steady-state Chain::process with volume 0.8 (1000 blocks of 480 stereo frames = 960 samples).
    let mut chain = Chain::new(48_000, 2);
    chain.set_volume(0.8);
    let mut block = [0.05f32; 960];
    chain.process(black_box(&mut block)); // warmup

    let steady_vol = measure_allocs(|| {
        for _ in 0..1_000 {
            block.fill(0.05);
            chain.process(black_box(&mut block));
        }
    });
    assert_eq!(steady_vol.allocs, 0, "steady-state volume Chain::process must do 0 allocations");
    assert_eq!(steady_vol.alloc_bytes, 0);
    assert_eq!(steady_vol.deallocs, 0);
    assert_eq!(steady_vol.dealloc_bytes, 0);

    // 2. Steady-state reverb Hall (1000 blocks).
    chain.reverb.set(0.35, Size::Hall);
    block.fill(0.05);
    chain.process(black_box(&mut block)); // warmup
    let steady_reverb = measure_allocs(|| {
        for _ in 0..1_000 {
            block.fill(0.05);
            chain.process(black_box(&mut block));
        }
    });
    assert_eq!(steady_reverb.allocs, 0, "steady-state reverb Chain::process must do 0 allocations");
    assert_eq!(steady_reverb.alloc_bytes, 0);

    // 3. Preset switch: reverb Hall -> Room (single control command).
    let reverb_switch = measure_allocs(|| {
        chain.reverb.set(0.4, Size::Room);
    });

    // 4. Equalizer change: flat -> +1.5dB all bands.
    let eq_switch = measure_allocs(|| {
        chain.equalizer.set_gains([1.5; 10]);
    });

    // 5. Parametric correction profile set (5 bands).
    let profile = Profile {
        preamp_db: -2.0,
        filters: vec![
            Filter { kind: Kind::LowShelf, frequency: 105.0, gain_db: 2.0, q: 0.71 },
            Filter { kind: Kind::Peak, frequency: 250.0, gain_db: -1.5, q: 1.4 },
            Filter { kind: Kind::Peak, frequency: 1_800.0, gain_db: 2.0, q: 2.0 },
            Filter { kind: Kind::Peak, frequency: 6_000.0, gain_db: -3.0, q: 3.5 },
            Filter { kind: Kind::HighShelf, frequency: 10_000.0, gain_db: 1.0, q: 0.71 },
        ],
        skipped: Vec::new(),
    };
    let corr_switch = measure_allocs(|| {
        chain.correction.set(Some(profile.clone()));
    });
    let _ = (reverb_switch.elapsed_us, eq_switch.elapsed_us, corr_switch.elapsed_us);

    // 6. Full Callback::fill over 2000 periods (20s @ 48kHz, 480 frames = 10ms budget) in neutral & active modes.
    let (output, mut cb) = Output::detached(48_000, 2);
    output.shared.paused.store(false, Ordering::SeqCst);
    output.shared.telemetry.expecting_audio.store(true, Ordering::Release);
    const PERIODS: usize = 2_000;
    const SAMPLES_PER_PERIOD: usize = 960;
    output.shared.buffer.lock().unwrap().extend(std::iter::repeat_n(0.25f32, (PERIODS + 2) * SAMPLES_PER_PERIOD));
    let mut out_buf = [0.0f32; SAMPLES_PER_PERIOD];
    cb.fill(&mut out_buf); // warmup

    let mut neutral_durs_ns = Vec::with_capacity(PERIODS);
    let cb_neutral = measure_allocs(|| {
        for _ in 0..PERIODS {
            let t = Instant::now();
            cb.fill(black_box(&mut out_buf));
            neutral_durs_ns.push(t.elapsed().as_nanos() as u64);
        }
    });
    assert_eq!(cb_neutral.allocs, 0, "neutral Callback::fill must do 0 allocations");
    assert!(out_buf.iter().all(|s| s.to_bits() == 0.25f32.to_bits()), "neutral Callback::fill must be bit-exact");

    // Active callback with volume + EQ + Hall reverb + correction (pre-warmed, then 2000 steady periods).
    output.send(Control::Volume(0.8));
    output.send(Control::Equalizer([1.5; 10]));
    output.send(Control::Reverb { amount: 0.35, size: Size::Hall });
    output.send(Control::Correction(Some(profile)));
    output.shared.buffer.lock().unwrap().extend(std::iter::repeat_n(0.25f32, (PERIODS + 4) * SAMPLES_PER_PERIOD));
    cb.fill(&mut out_buf); // apply controls + warmup

    let mut active_durs_ns = Vec::with_capacity(PERIODS);
    let cb_active = measure_allocs(|| {
        for _ in 0..PERIODS {
            let t = Instant::now();
            cb.fill(black_box(&mut out_buf));
            active_durs_ns.push(t.elapsed().as_nanos() as u64);
        }
    });
    assert_eq!(cb_active.allocs, 0, "steady-state active Callback::fill must do 0 allocations");

    // Variable period sizes (256 / 480 / 512 / 1024 frames) at 44.1 kHz
    let (out44, mut cb44) = Output::detached(44_100, 2);
    out44.shared.paused.store(false, Ordering::SeqCst);
    out44.shared.telemetry.expecting_audio.store(true, Ordering::Release);
    out44.send(Control::Volume(0.75));
    out44.shared.buffer.lock().unwrap().extend(std::iter::repeat_n(0.1f32, 200_000));
    let mut b256 = [0.0f32; 512];
    let mut b480 = [0.0f32; 960];
    let mut b512 = [0.0f32; 1024];
    let mut b1024 = [0.0f32; 2048];
    // Warm up largest block (1024 frames) so scratch reaches max size once.
    cb44.fill(&mut b1024);
    let var_blocks = measure_allocs(|| {
        for _ in 0..40 {
            cb44.fill(&mut b256);
            cb44.fill(&mut b480);
            cb44.fill(&mut b512);
            cb44.fill(&mut b1024);
        }
    });
    assert_eq!(var_blocks.allocs, 0, "variable block sizes up to warmed max must do 0 allocations");

    neutral_durs_ns.sort_unstable();
    active_durs_ns.sort_unstable();
    let snap = output.shared.telemetry.snapshot();
    assert_eq!(snap.empty_underrun_events, 0);
    assert_eq!(snap.partial_underrun_events, 0);
    assert_eq!(snap.lock_timeout_events, 0);

    eprintln!(
        "A1 ALLOCATIONS:\n  steady_vol(1000): {:?}\n  steady_reverb(1000): {:?}\n  reverb_switch(Hall->Room): {:?}\n  eq_switch(10 bands): {:?}\n  correction_switch(5 bands): {:?}\n  cb_neutral(2000): allocs={} p50={}ns p95={}ns p99={}ns max={}ns (budget=10_000_000ns)\n  cb_active(2000, vol+EQ+Hall+corr): allocs={} p50={}ns p95={}ns p99={}ns max={}ns (budget=10_000_000ns)\n  cb_var44k(160): allocs={}",
        steady_vol,
        steady_reverb,
        reverb_switch,
        eq_switch,
        corr_switch,
        cb_neutral.allocs,
        pct(&neutral_durs_ns, 0.5),
        pct(&neutral_durs_ns, 0.95),
        pct(&neutral_durs_ns, 0.99),
        neutral_durs_ns.last().copied().unwrap_or(0),
        cb_active.allocs,
        pct(&active_durs_ns, 0.5),
        pct(&active_durs_ns, 0.95),
        pct(&active_durs_ns, 0.99),
        active_durs_ns.last().copied().unwrap_or(0),
        var_blocks.allocs,
    );
}
