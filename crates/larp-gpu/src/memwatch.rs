// SPDX-License-Identifier: GPL-3.0-or-later
// Ported to NovaLarp from GimzzyLarp V4.6/V4.7 (2026-12-11).
//! `LARP_MEMORY_WATCH` (on unless `0`): the memory figures in the log when the frame rate
//! falls apart, for reports of "it drops to a few frames and the whole PC gets slow".
//!
//! One thread looks every [`EVERY`]. It says one line a [`CALM`] while things run, and one
//! every look while the title's frames are under [`SLOW`] a second after they had been at
//! [`RUNNING`] or more (so not during the first loading). The lines are warnings so that they
//! are in the log without `detailed_log`. Nothing is on a frame's path.
//!
//! GIMZZY: while the title runs and the PC has under [`LOW_MB`] of memory left to give, a line
//! on screen says so for one look, at most once in [`AGAIN`] (`LARP_MEMORY_WARNING=0`: never).
//!
//! GIMZZY: while the drive of `LARP_CACHE_DIR` has under [`DISK_LOW_MB`] free, a line on screen
//! says so and stays: shaders that cannot be saved are not drawn, which shows as a black world.

use std::sync::Once;
use std::time::{Duration, Instant};

use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const EVERY: Duration = Duration::from_secs(10);
const CALM: Duration = Duration::from_secs(60);
const SLOW: f64 = 10.0;
const RUNNING: f64 = 15.0;
const LOW_MB: u64 = 2048;
const AGAIN: Duration = Duration::from_secs(600);
const DISK_LOW_MB: u64 = 2048;

/// Starts the thread once.
pub(crate) fn start() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if !crate::switch_on("LARP_MEMORY_WATCH") {
            return;
        }
        let _ = std::thread::Builder::new().name("larp-memory-watch".into()).spawn(watch);
    });
}

/// What one look is to say.
#[derive(Debug, PartialEq, Clone, Copy)]
enum Say {
    Nothing,
    Calm,
    Slow,
}

/// `fps` over the last look, whether the title ever ran, and the time since a line.
fn decide(fps: f64, ran: bool, since: Duration) -> Say {
    if ran && fps < SLOW {
        Say::Slow
    } else if since >= CALM {
        Say::Calm
    } else {
        Say::Nothing
    }
}

/// Whether the screen is to say that memory is nearly out: `commit_free` in MB, whether the
/// title ran, and the time since it last said so.
fn warns(commit_free: u64, ran: bool, since: Option<Duration>) -> bool {
    ran && commit_free < LOW_MB && since.is_none_or(|s| s >= AGAIN)
}

fn warning(commit_free: u64) -> crate::overlay::Panel {
    use crate::overlay::{Band, Panel, Row, Span, Tone};
    let line = |text: String, tone| Row { band: Band::Plain, spans: vec![Span { column: 1, text, tone }] };
    Panel {
        columns: 62,
        rows: vec![
            line(format!("PC memory nearly full: {commit_free} MB left."), Tone::Heading),
            line("Close browsers and other programs, or the game may crash.".to_owned(), Tone::Text),
        ],
    }
}

/// Free space in MB for us on the drive that holds the shader cache.
fn disk_free() -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let dir = std::path::PathBuf::from(std::env::var_os("LARP_CACHE_DIR")?);
    // The folder may not be made yet: the nearest one above it that is.
    let there = dir.ancestors().find(|d| d.is_dir())?;
    let wide: Vec<u16> = there.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    // SAFETY: a null-terminated path and a number of ours; the other two are not asked for.
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut())
    };
    (ok != 0).then_some(free >> 20)
}

fn disk_warning(free: u64) -> crate::overlay::Panel {
    use crate::overlay::{Band, Panel, Row, Span, Tone};
    let line = |text: String, tone| Row { band: Band::Plain, spans: vec![Span { column: 1, text, tone }] };
    Panel {
        columns: 62,
        rows: vec![
            line(format!("DISK NEARLY FULL: {free} MB left on the game's drive."), Tone::Heading),
            line("Free some space, or the world may stay black.".to_owned(), Tone::Text),
        ],
    }
}

/// The card's memory by the layer's pools, largest first, as the F9 panel names them.
fn pools() -> String {
    use crate::hostmem::Place;
    let named: Vec<String> =
        crate::hostmem::now().largest(Place::Card).into_iter().filter(|&(_, b)| b >= 64 << 20).map(|(p, b)| format!("{} {} MB", p.name(), b >> 20)).collect();
    named.join(", ")
}

/// This process's memory: working set and private bytes in MB, page faults so far.
fn process() -> Option<(u64, u64, u32)> {
    // SAFETY: a plain structure of ours, its size given, filled by the call.
    unsafe {
        let mut c: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        c.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let ok = K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast::<PROCESS_MEMORY_COUNTERS>(), c.cb);
        (ok != 0).then(|| (c.WorkingSetSize as u64 >> 20, c.PrivateUsage as u64 >> 20, c.PageFaultCount))
    }
}

/// The PC's memory in MB: free RAM, RAM in all, free commit, commit limit.
fn system() -> Option<[u64; 4]> {
    // SAFETY: a plain structure of ours, its size given, filled by the call.
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut m) != 0)
            .then(|| [m.ullAvailPhys >> 20, m.ullTotalPhys >> 20, m.ullAvailPageFile >> 20, m.ullTotalPageFile >> 20])
    }
}

fn watch() {
    let mut frames = crate::queue::presented();
    let mut looked = Instant::now();
    let mut said = Instant::now();
    let mut faults = process().map_or(0, |p| p.2);
    let mut ran = false;
    let on = crate::switch_on("LARP_MEMORY_WARNING");
    let mut warned: Option<Instant> = None;
    let mut showing = false;
    let mut disk_said = false;
    loop {
        std::thread::sleep(EVERY);
        let now = crate::queue::presented();
        let seconds = looked.elapsed().as_secs_f64().max(1.0);
        let fps = now.saturating_sub(frames) as f64 / seconds;
        (frames, looked) = (now, Instant::now());
        let (working, private, total_faults) = process().unwrap_or_default();
        let faults_a_second = f64::from(total_faults.wrapping_sub(faults)) / seconds;
        faults = total_faults;
        let say = decide(fps, ran, said.elapsed());
        ran |= fps >= RUNNING;
        if showing {
            crate::overlay::hide_top();
            showing = false;
        }
        let low_disk = disk_free().filter(|&mb| mb < DISK_LOW_MB);
        if let Some(mb) = low_disk {
            crate::overlay::show_at_top(disk_warning(mb));
            showing = true;
            if !disk_said {
                tracing::warn!("disk: {mb} MB free on the drive of the shader cache; said on screen");
            }
        }
        disk_said = low_disk.is_some();
        if low_disk.is_none()
            && let Some([_, _, free, _]) = system()
            && on
            && warns(free, ran, warned.map(|w| w.elapsed()))
        {
            crate::overlay::show_at_top(warning(free));
            (showing, warned) = (true, Some(Instant::now()));
            tracing::warn!("memory: {free} MB of commit left; said on screen");
        }
        if say == Say::Nothing {
            continue;
        }
        said = Instant::now();
        let video = crate::host::host().and_then(|h| h.video_memory()).map_or([0; 4], |v| v.map(|b| b >> 20));
        let [ram_free, ram, commit_free, commit] = system().unwrap_or_default();
        tracing::warn!(
            "memory{}: {fps:.1} fps; card {} of {} MB budget, shared {} of {} MB; game {working} MB in RAM, {private} MB \
             private, {faults_a_second:.0} page faults/s; PC RAM free {ram_free} of {ram} MB, commit free {commit_free} \
             of {commit} MB",
            if say == Say::Slow { " (FRAMES COLLAPSED)" } else { "" },
            video[1],
            video[0],
            video[3],
            video[2],
        );
        tracing::warn!("memory: card by pool: {}", pools());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_collapse_is_said_at_once_and_loading_is_not_one() {
        let soon = Duration::from_secs(10);
        assert_eq!(decide(0.5, false, soon), Say::Nothing, "the first loading");
        assert_eq!(decide(0.5, true, soon), Say::Slow);
        assert_eq!(decide(30.0, true, soon), Say::Nothing);
        assert_eq!(decide(30.0, true, CALM), Say::Calm);
        assert_eq!(decide(0.0, false, CALM), Say::Calm);
    }

    #[test]
    fn low_memory_is_said_once_in_a_while() {
        assert!(warns(1000, true, None));
        assert!(!warns(1000, false, None), "the first loading");
        assert!(!warns(5000, true, None));
        assert!(!warns(1000, true, Some(Duration::from_secs(60))));
        assert!(warns(1000, true, Some(AGAIN)));
    }

    #[test]
    fn the_system_answers() {
        assert!(process().is_some_and(|p| p.0 > 0 && p.1 > 0));
        assert!(system().is_some_and(|m| m[1] > 0 && m[3] >= m[2]));
    }
}
