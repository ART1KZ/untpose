//! A ceiling for memory. A typo in a script must stop this program, not the computer it runs on.
use std::{
    alloc::{GlobalAlloc, Layout},
    cell::Cell,
    sync::atomic::{AtomicIsize, Ordering::Relaxed},
};

#[cfg(target_family = "wasm")]
use crate::pool::Pool as System;
#[cfg(not(target_family = "wasm"))]
use std::alloc::System;

pub struct Capped;
static USED: AtomicIsize = AtomicIsize::new(0);
/// Three gigabytes do not fit into the numbers of a browser page: there the page itself is the ceiling.
static MOST: AtomicIsize = AtomicIsize::new(if usize::BITS > 32 { 3 << 30 } else { isize::MAX });

/// `UNTPOSE_MEMORY_MB` raises or lowers the ceiling, 3072 by default.
pub fn read_limit() {
    if let Some(m) = std::env::var("UNTPOSE_MEMORY_MB").ok().and_then(|x| x.parse::<usize>().ok()) {
        MOST.store((m.clamp(64, 1 << 20) as isize) << 20, Relaxed);
    }
}

/// Twenty threads that write one number wait for each other. So every thread counts for itself and tells the sum only when it is
/// worth telling: the ceiling is then a few megabytes less exact.
const PURSE: isize = 256 << 10;
thread_local! { static OWN: Cell<isize> = const { Cell::new(0) }; }

/// Counts what is taken, or given back when it is less than nothing. Tells whether it still fits.
fn count(by: isize) -> bool {
    let sum = OWN
        .try_with(|o| {
            let sum = o.get() + by;
            o.set(if sum.abs() < PURSE { sum } else { 0 });
            sum
        })
        .unwrap_or(by);
    if sum.abs() < PURSE {
        return true;
    }
    let before = USED.fetch_add(sum, Relaxed);
    if by <= 0 || before.saturating_add(sum) <= MOST.load(Relaxed) {
        return true;
    }
    USED.fetch_sub(by, Relaxed);
    false
}

// SAFETY: every call is passed on to the system allocator unchanged; a refused one returns null, as the contract allows.
unsafe impl GlobalAlloc for Capped {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if !count(l.size() as isize) {
            return std::ptr::null_mut();
        }
        let p = unsafe { System.alloc(l) };
        if p.is_null() {
            count(-(l.size() as isize));
        }
        p
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        if !count(l.size() as isize) {
            return std::ptr::null_mut();
        }
        let p = unsafe { System.alloc_zeroed(l) };
        if p.is_null() {
            count(-(l.size() as isize));
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        count(-(l.size() as isize));
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        let more = new as isize - l.size() as isize;
        if !count(more) {
            return std::ptr::null_mut();
        }
        let q = unsafe { System.realloc(p, l, new) };
        if q.is_null() {
            count(-more);
        }
        q
    }
}

/// Frames of a clip, or a clear reason why it cannot be made.
pub fn frames(seconds: f32, fps: f32, bones: usize) -> Result<usize, String> {
    if !seconds.is_finite() || !fps.is_finite() || seconds < 0.0 || fps <= 0.0 {
        return Err(format!("{seconds} s at {fps} fps is not a length"));
    }
    let n = (seconds as f64 * fps as f64).round() + 1.0;
    // 48 bytes per bone and frame, and most steps hold a few copies.
    let most = (200_000_000.0 / (48.0 * bones.max(20) as f64)).min(36_000.0);
    if n > most {
        return Err(format!("{seconds:.0} s is too long: this model allows {:.0} s in one clip", most / fps as f64));
    }
    Ok(n as usize)
}

#[cfg(test)]
mod tests {
    use super::frames;
    #[test]
    fn what_is_too_much_is_refused() {
        use super::{Capped, GlobalAlloc, Layout, count};
        let big = Layout::from_size_align(4 << 30, 16).unwrap();
        // SAFETY: a refused piece of memory is null and never touched.
        for _ in 0..3 {
            assert!(unsafe { Capped.alloc(big) }.is_null());
        }
        // Taken and given back in small pieces, it is all there again.
        for _ in 0..3 {
            for _ in 0..5000 {
                assert!(count(1 << 20));
                assert!(count(-(1 << 20)));
            }
        }
    }
    #[test]
    fn absurd_lengths_are_refused() {
        for s in [1e9, f32::NAN, f32::INFINITY, -1.0] {
            assert!(frames(s, 30.0, 60).is_err(), "{s}");
        }
        assert_eq!(frames(2.0, 30.0, 60), Ok(61));
        assert!(frames(600.0, 30.0, 137).is_ok());
    }
}
