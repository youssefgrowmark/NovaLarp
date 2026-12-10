//! Unified 16 GB RAM governor & NVIDIA DXCache working-set trimmer (`LARP_RAM_GUARD`,
//! `LARP_DRIVER_CACHE_TRIM`).
//!
//! Synthesizes Gimzzy V4's `drivercache.rs` + `memman.rs` with Funk's `mimalloc`
//! forced purging and `larp-amd`'s released-descriptor-slot flushing:
//! 1. **NVIDIA DXCache Working-Set Trimmer**: NVIDIA drivers memory-map 2-8 GB of
//!    `\NVIDIA\DXCache\*.nvph` shader cache files into the process working set.
//!    `VirtualUnlock` in 64 MiB slices (with 2 ms pauses so page-fault locks stay
//!    stutter-free) moves those mapped pages back to the Windows standby list where
//!    they soft-fault instantaneously if ever re-read, reclaiming gigabytes of RAM.
//! 2. **Proactive 16 GB RAM Pressure Relief**: When available physical RAM drops
//!    below the enter line (default 3200 MiB on <= 20 GiB systems), runs non-blocking
//!    relief passes (at most once per 15 s):
//!    - Purges idle `mimalloc` arenas (`larp_core::allocator::collect_force()`).
//!    - Wakes the released-texture descriptor reaper (`descriptor::flush_released_now()`).
//!    - Re-trims any NVIDIA DXCache pages that crept back into the working set.
//!    - Calls `HeapOptimizeResources` on the OS process heap (auto-disables if slow >30 ms twice).
//!
//! Defaults ON automatically on systems with <= 20 GiB physical RAM (opt out via
//! `LARP_RAM_GUARD=0` or `LARP_DRIVER_CACHE_TRIM=0`; opt in on > 20 GiB via `=1`).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

const PIECE: usize = 64 << 20;
const PAGE: usize = 4096;
/// Enter proactive RAM relief below 3.2 GiB available physical RAM on <= 20 GiB machines.
const ENTER_FREE_BYTES: u64 = 3200 << 20;
/// Aggressive relief threshold below 1.6 GiB available physical RAM.
const RED_FREE_BYTES: u64 = 1600 << 20;

static STARTED: AtomicBool = AtomicBool::new(false);
static RELEASED_BYTES: AtomicU64 = AtomicU64::new(0);
static PASSES: AtomicU64 = AtomicU64::new(0);

#[cfg(windows)]
pub(crate) fn total_ram_bytes() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: zeroed struct with `dwLength` initialized.
    let mut s: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    s.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut s) } != 0 {
        s.ullTotalPhys
    } else {
        0
    }
}

#[cfg(windows)]
pub(crate) fn avail_ram_bytes() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: zeroed struct with `dwLength` initialized.
    let mut s: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    s.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut s) } != 0 {
        s.ullAvailPhys
    } else {
        u64::MAX
    }
}

#[cfg(not(windows))]
pub(crate) fn total_ram_bytes() -> u64 { 0 }
#[cfg(not(windows))]
pub(crate) fn avail_ram_bytes() -> u64 { u64::MAX }

fn env_override(name: &str) -> Option<bool> {
    let v = std::env::var(name).ok()?;
    let s = v.trim();
    if s.is_empty() {
        return None;
    }
    Some(!(s == "0" || s.eq_ignore_ascii_case("off") || s.eq_ignore_ascii_case("false") || s.eq_ignore_ascii_case("no")))
}

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        if let Some(v) = env_override("LARP_RAM_GUARD") {
            return v;
        }
        if let Some(v) = env_override("LARP_DRIVER_CACHE_TRIM") {
            return v;
        }
        // Auto-enable on <= 20 GiB physical RAM (covers all 16 GB PCs/laptops).
        let total = total_ram_bytes();
        total > 0 && total <= (20 << 30)
    })
}

/// Starts the background E-core RAM governor once. Safe to call repeatedly.
pub fn start() {
    #[cfg(windows)]
    {
        if !enabled() || STARTED.swap(true, Relaxed) {
            return;
        }
        let total_mb = total_ram_bytes() >> 20;
        tracing::info!(
            total_ram_mb = total_mb,
            enter_free_mb = ENTER_FREE_BYTES >> 20,
            "ramguard: 16 GB RAM governor + NVIDIA DXCache working-set trimmer active (LARP_RAM_GUARD)"
        );
        let _ = std::thread::Builder::new()
            .name("larp-ramguard".into())
            .spawn(run_loop);
    }
}

#[cfg(windows)]
fn run_loop() {
    crate::host::background_thread();
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    // SAFETY: lowers only this background worker thread's priority.
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
    // Wait briefly for initial device & shader cache mapping before first trim pass.
    std::thread::sleep(Duration::from_secs(25));
    let mut trimmed_views: Vec<(usize, usize)> = Vec::new();
    let mut heap_opt_slow = 0u32;
    let mut tick = 0u64;

    loop {
        tick += 1;
        let avail = avail_ram_bytes();
        let under_pressure = avail < ENTER_FREE_BYTES;
        let red = avail < RED_FREE_BYTES;

        // Trim any newly mapped NVIDIA DXCache views every cycle for the first 5 min,
        // or whenever RAM drops below ENTER_FREE_BYTES (also re-trimming existing views).
        if tick <= 12 || under_pressure {
            let views = find_driver_cache_views();
            let mut released_this_pass = 0u64;
            for &(base, len) in &views {
                let already = trimmed_views.contains(&(base, len));
                if !already || under_pressure {
                    let before = if already { 0 } else { len as u64 };
                    let skipped = take_out_working_set(base, len);
                    if !already && skipped == 0 {
                        trimmed_views.push((base, len));
                        released_this_pass += before;
                    }
                }
            }
            if released_this_pass > 0 {
                RELEASED_BYTES.fetch_add(released_this_pass, Relaxed);
                tracing::info!(
                    views = views.len(),
                    trimmed_mb = released_this_pass >> 20,
                    avail_ram_mb = avail_ram_bytes() >> 20,
                    "ramguard: trimmed NVIDIA DXCache mapped views out of working set"
                );
            }
        }

        if under_pressure {
            let pass = PASSES.fetch_add(1, Relaxed) + 1;
            larp_core::allocator::collect_force();
            crate::descriptor::flush_released_now();
            if heap_opt_slow < 2 {
                let t0 = Instant::now();
                optimize_process_heap();
                if t0.elapsed() > Duration::from_millis(30) {
                    heap_opt_slow += 1;
                }
            }
            if pass <= 8 || pass % 6 == 0 || red {
                tracing::info!(
                    pass,
                    red,
                    avail_before_mb = avail >> 20,
                    avail_after_mb = avail_ram_bytes() >> 20,
                    total_dxcache_trimmed_mb = RELEASED_BYTES.load(Relaxed) >> 20,
                    "ramguard: reclaimed idle allocator/heap/descriptor memory under RAM pressure"
                );
            }
        } else {
            // Light non-blocking mimalloc sweep on steady state.
            larp_core::allocator::collect();
        }

        std::thread::sleep(Duration::from_secs(if red { 12 } else { 20 }));
    }
}

#[cfg(windows)]
fn optimize_process_heap() {
    use windows_sys::Win32::System::Memory::{GetProcessHeap, HeapSetInformation};
    const HEAP_OPTIMIZE_RESOURCES: i32 = 3;
    #[repr(C)]
    struct HeapOptimizeResourcesInfo {
        version: u32,
        flags: u32,
    }
    let info = HeapOptimizeResourcesInfo { version: 1, flags: 0 };
    // SAFETY: valid process heap handle and HeapOptimizeResourcesInfo v1 struct.
    unsafe {
        let heap = GetProcessHeap();
        if !heap.is_null() {
            let _ = HeapSetInformation(
                heap,
                HEAP_OPTIMIZE_RESOURCES,
                (&info as *const HeapOptimizeResourcesInfo).cast(),
                size_of::<HeapOptimizeResourcesInfo>(),
            );
        }
    }
}

#[cfg(windows)]
fn is_driver_cache(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.contains("\\nvidia\\dxcache\\") || lower.contains("\\nvidia\\glcache\\")
}

#[cfg(windows)]
fn query_mem(at: usize) -> Option<windows_sys::Win32::System::Memory::MEMORY_BASIC_INFORMATION> {
    use windows_sys::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery};
    // SAFETY: plain struct filled by VirtualQuery.
    let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    (unsafe { VirtualQuery(at as *const _, &mut m, size_of_val(&m)) } != 0).then_some(m)
}

#[cfg(windows)]
fn find_driver_cache_views() -> Vec<(usize, usize)> {
    use windows_sys::Win32::System::Memory::MEM_MAPPED;
    use windows_sys::Win32::System::ProcessStatus::K32GetMappedFileNameW;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut views = Vec::new();
    let mut at = 0usize;
    let mut name = [0u16; 1024];
    while let Some(m) = query_mem(at) {
        let base = m.BaseAddress as usize;
        if m.Type == MEM_MAPPED && m.AllocationBase as usize == base {
            // SAFETY: queries mapped file path for our own process into stack buffer.
            let n = unsafe {
                K32GetMappedFileNameW(
                    GetCurrentProcess(),
                    base as *const _,
                    name.as_mut_ptr(),
                    name.len() as u32,
                )
            };
            if n > 0 && is_driver_cache(&String::from_utf16_lossy(&name[..n as usize])) {
                let mut end = base;
                while let Some(r) = query_mem(end) {
                    if r.AllocationBase as usize != base {
                        break;
                    }
                    let next = r.BaseAddress as usize + r.RegionSize;
                    if next <= end {
                        break;
                    }
                    end = next;
                }
                if end > base + PAGE {
                    views.push((base, end - base));
                }
            }
        }
        match base.checked_add(m.RegionSize) {
            Some(next) if next > at => at = next,
            _ => break,
        }
    }
    views
}

#[cfg(windows)]
fn take_out_working_set(base: usize, len: usize) -> u64 {
    use windows_sys::Win32::System::Memory::{MEM_MAPPED, VirtualUnlock};
    let mut at = base;
    let mut skipped = 0u64;
    while at < base + len {
        let n = PIECE.min(base + len - at);
        let still = query_mem(at).is_some_and(|m| {
            m.Type == MEM_MAPPED && m.AllocationBase as usize == base
        });
        if !still {
            skipped += (base + len - at).div_ceil(PIECE) as u64;
            break;
        }
        // SAFETY: unlocked mapped view verified still present; VirtualUnlock moves
        // pages from working set to Windows standby list without freeing the mapping.
        unsafe { VirtualUnlock(at as *const _, n) };
        at += n;
        std::thread::sleep(Duration::from_millis(2));
    }
    skipped
}
