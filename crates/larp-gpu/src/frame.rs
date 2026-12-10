//! Frame pacing: the title sets a frame interval and waits for each frame
//! to begin. Ours is a clock started by the first interval set, ticking
//! once per interval; the token is the frame number.
//!
//! NovaLarp unified pacer combining:
//! - `RATE_FLOOR_US` (`set_rate_floor`) from funk-larp: prevents light/indoor
//!   scenes from fast-forwarding above the configured `frame_rate` cap while
//!   preserving 30 FPS cutscenes.
//! - Sub-millisecond hybrid `sleep_precise` (`timeBeginPeriod(1)` + 1.5 ms
//!   spin-wait tail) so locked 30/40/60 FPS avoids Windows 1-15 ms timer jitter.
//! - `LARP_EVEN_PACING` (default ON; `0`/`off` disables): after a late frame,
//!   paces the next frame at least one full interval later instead of dumping a
//!   short catch-up frame (`45 ms -> 14 ms` judder).
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::object::{HRESULT, S_FALSE, S_OK, This};

/// What a wait returns when its time is up first.
const TIMEOUT: HRESULT = S_FALSE;
/// The frame-origin event: the one that starts frames and makes tokens.
const ORIGIN: u32 = 0;
/// Make the frame's token even if the wait times out (the title starts the
/// frame early).
const TOKEN_ON_TIMEOUT: u32 = 2;
const SIXTIETH: Duration = Duration::from_micros(16_667);

/// Final spin-wait tail for sub-millisecond frame pacing on Windows.
const PACE_SPIN_TAIL: Duration = Duration::from_micros(1_500);

struct Clock {
    start: Instant,
    /// Interval the title passed to `set_interval` (before [`RATE_FLOOR_US`]).
    asked_interval: Duration,
    /// Effective interval (`asked_interval.max(rate_floor)`).
    interval: Duration,
    /// The tick number at `start` (ticks go on across interval changes).
    first: u64,
}

static CLOCK: Mutex<Option<Clock>> = Mutex::new(None);
static FRAME: AtomicU64 = AtomicU64::new(0);
/// Minimum frame interval in microseconds enforced from the title's `frame_rate` setting.
static RATE_FLOOR_US: AtomicU64 = AtomicU64::new(0);
/// When the last frame began, for even pacing ([`even_pacing`]).
static LAST_BEGIN: Mutex<Option<Instant>> = Mutex::new(None);

/// `LARP_EVEN_PACING`: default ON (disable with `0`/`off`/`false`).
/// Ensures each frame begins at least one interval after the last, eliminating
/// post-hitch short-frame catch-up judder at 30/40 FPS.
fn even_pacing() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = match std::env::var("LARP_EVEN_PACING") {
            Ok(v) => {
                let s = v.trim();
                !(s == "0"
                    || s.eq_ignore_ascii_case("off")
                    || s.eq_ignore_ascii_case("false")
                    || s.eq_ignore_ascii_case("no"))
            }
            Err(_) => true,
        };
        tracing::info!(
            even_pacing = on,
            "frame pacing: sub-ms hybrid pacer active (LARP_EVEN_PACING)"
        );
        on
    })
}

#[cfg(windows)]
fn ensure_timer_resolution_1ms() {
    static SET: OnceLock<()> = OnceLock::new();
    SET.get_or_init(|| {
        #[link(name = "winmm")]
        unsafe extern "system" {
            fn timeBeginPeriod(uperiod: u32) -> u32;
        }
        // SAFETY: requests 1 ms OS wait timer granularity for the coarse sleep
        // phase preceding the 1.5 ms spin tail.
        let _ = unsafe { timeBeginPeriod(1) };
    });
}

#[cfg(not(windows))]
fn ensure_timer_resolution_1ms() {}

fn sleep_precise(dur: Duration) {
    if dur.is_zero() {
        return;
    }
    ensure_timer_resolution_1ms();
    let deadline = Instant::now() + dur;
    if let Some(coarse) = dur.checked_sub(PACE_SPIN_TAIL)
        && !coarse.is_zero()
    {
        std::thread::sleep(coarse);
    }
    while Instant::now() < deadline {
        std::hint::spin_loop();
    }
}

fn rate_floor_us_for_fps(fps: u32) -> u64 {
    match fps {
        0 => 0,
        30 => 33_333,
        40 => 25_000,
        60 => 16_667,
        n => 1_000_000 / u64::from(n),
    }
}

fn effective_interval(asked: Duration, floor_us: u64) -> Duration {
    if floor_us == 0 {
        asked
    } else {
        asked.max(Duration::from_micros(floor_us))
    }
}

/// Enforces a minimum frame-pacing interval matching the title's `frame_rate`
/// setting (`30`, `40`, `60`, or `0` to clear). Re-anchors an active clock
/// immediately so live F10 rate switches take effect without tick drift.
pub fn set_rate_floor(fps: u32) {
    let floor_us = rate_floor_us_for_fps(fps);
    let prev = RATE_FLOOR_US.swap(floor_us, Ordering::Relaxed);
    if prev == floor_us {
        return;
    }
    let mut guard = clock();
    if let Some(c) = guard.as_mut() {
        let interval = effective_interval(c.asked_interval, floor_us);
        if interval != c.interval {
            let first = LAST
                .iter()
                .map(|t| t.load(Ordering::Relaxed))
                .max()
                .unwrap_or(0);
            *c = Clock {
                start: Instant::now(),
                asked_interval: c.asked_interval,
                interval,
                first,
            };
            *LAST_BEGIN.lock().unwrap_or_else(|e| e.into_inner()) = None;
            tracing::info!(
                fps,
                asked = ?c.asked_interval,
                ?interval,
                "frame interval: updated pacing floor from title frame_rate setting"
            );
        }
    } else if floor_us > 0 {
        tracing::info!(
            fps,
            floor_us,
            "frame interval: armed pacing floor from title frame_rate setting"
        );
    }
}

fn clock() -> std::sync::MutexGuard<'static, Option<Clock>> {
    CLOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Device method: a frame every `length` microseconds.
pub(crate) extern "system" fn set_interval(
    _: This,
    _output: This,
    length: u32,
    _period: u32,
    _flags: u32,
) -> HRESULT {
    let asked_interval = match length {
        0 => SIXTIETH,
        us => Duration::from_micros(u64::from(us)),
    };
    let floor_us = RATE_FLOOR_US.load(Ordering::Relaxed);
    let interval = effective_interval(asked_interval, floor_us);
    if interval != asked_interval {
        tracing::info!(
            asked = ?asked_interval,
            ?interval,
            "frame interval: asked by the title (clamped to frame_rate floor)"
        );
    } else {
        tracing::info!(?interval, "frame interval: asked by the title");
    }
    let first = LAST
        .iter()
        .map(|t| t.load(Ordering::Relaxed))
        .max()
        .unwrap_or(0);
    *clock() = Some(Clock {
        start: Instant::now(),
        asked_interval,
        interval,
        first,
    });
    *LAST_BEGIN.lock().unwrap_or_else(|e| e.into_inner()) = None;
    S_OK
}

/// Device method: events are scheduled at every tick.
pub(crate) extern "system" fn schedule(
    _: This,
    _kind: u32,
    _offset: u32,
    _list: *const u8,
    _flags: u32,
) -> HRESULT {
    S_OK
}

/// Frames begun so far (frame waits that ended).
pub fn current() -> u64 {
    FRAME.load(Ordering::Relaxed)
}

/// Per event kind (origin, vblank, flip and later kinds): the last tick a
/// wait for it ended on.
static LAST: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

fn last(kind: u32) -> &'static AtomicU64 {
    &LAST[(kind as usize).min(LAST.len() - 1)]
}

/// The next tick after now and after the last one a wait for `kind` ended
/// on, and how long until it.
fn next_tick(kind: u32) -> (u64, Duration, Duration) {
    let mut clock = clock();
    let c = clock.get_or_insert_with(|| {
        let floor_us = RATE_FLOOR_US.load(Ordering::Relaxed);
        Clock {
            start: Instant::now(),
            asked_interval: SIXTIETH,
            interval: effective_interval(SIXTIETH, floor_us),
            first: 0,
        }
    });
    let elapsed = c.start.elapsed().as_nanos();
    let interval = c.interval;
    let interval_ns = interval.as_nanos().max(1);
    let tick =
        (c.first + (elapsed / interval_ns + 1) as u64).max(last(kind).load(Ordering::Relaxed) + 1);
    let at = u128::from(tick - c.first) * interval_ns;
    (
        tick,
        Duration::from_nanos(at.saturating_sub(elapsed) as u64),
        interval,
    )
}

/// Device method: blocks until the next tick (or the time-out); an origin
/// wait then hands out the new frame's token.
pub(crate) extern "system" fn wait(
    _: This,
    kind: u32,
    timeout_ms: u32,
    _list: *const u8,
    flags: u32,
    token: *mut u64,
) -> HRESULT {
    larp_tracy::title_thread_name("title: waits for frame events");
    let _zones = crate::submitzones::enter(crate::submitzones::Place::FrameWait);
    let origin = kind == ORIGIN;
    let (mut tick, mut wait, interval) = next_tick(kind);
    let limit = Duration::from_millis(u64::from(timeout_ms));
    let _timed = crate::framewaits::call(if limit < interval {
        crate::framewaits::Call::EventPoll
    } else {
        crate::framewaits::Call::EventWait
    });

    let even = origin && even_pacing() && limit >= interval;
    if even {
        let begun = *LAST_BEGIN.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        wait = begun.map_or(Duration::ZERO, |b| (b + interval).saturating_duration_since(now));
    } else if limit >= wait && tick > last(kind).load(Ordering::Relaxed) + 1 {
        tick -= 1;
        wait = Duration::ZERO;
    }

    crate::framewaits::slept(wait.min(limit).as_micros() as u64);
    let hr = if wait > limit {
        sleep_precise(limit);
        TIMEOUT
    } else {
        sleep_precise(wait);
        last(kind).fetch_max(tick, Ordering::Relaxed);
        if even {
            let now = Instant::now();
            let mut begun = LAST_BEGIN.lock().unwrap_or_else(|e| e.into_inner());
            let target = begun.map_or(now, |b| b + interval);
            *begun = Some(if now.saturating_duration_since(target) < Duration::from_millis(2) {
                target
            } else {
                now
            });
        }
        S_OK
    };
    #[cfg(feature = "diagnostics")]
    {
        use crate::copystat::{C, add};
        add(C::PaceWaits, 1);
        add(C::PaceUs, wait.min(limit).as_micros() as u64);
    }
    if origin && (hr == S_OK || flags & TOKEN_ON_TIMEOUT != 0) {
        let frame = FRAME.fetch_add(1, Ordering::Relaxed) + 1;
        larp_tracy::frame_mark_named!("title frame (origin event)");
        crate::host::tick();
        crate::stall::start();
        crate::reflex::submit_begin();
        if !token.is_null() {
            // SAFETY: checked non-null; the title passes its token.
            unsafe { token.write(frame) };
        }
    }
    #[cfg(feature = "diagnostics")]
    tracing::trace!(
        kind,
        timeout_ms,
        flags,
        hr,
        tick,
        wait_us = wait.as_micros() as u64,
        frame = current(),
        "frame wait: returned"
    );
    hr
}

/// Device method: no statistics are kept, so none are returned.
pub(crate) extern "system" fn statistics(
    _: This,
    _token: u64,
    _kinds: u32,
    count: *mut u32,
    _out: *mut u8,
) -> HRESULT {
    if !count.is_null() {
        // SAFETY: checked non-null.
        unsafe { count.write(0) };
    }
    S_OK
}
