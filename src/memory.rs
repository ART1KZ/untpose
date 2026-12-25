//! A ceiling for memory. A typo in a script must stop this program, not the computer it runs on.
use std::{alloc::{GlobalAlloc, Layout, System}, sync::atomic::{AtomicUsize, Ordering::Relaxed}};

pub struct Capped;
static USED: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(3 << 30);

/// `LIVEBONE_MEMORY_MB` raises or lowers the ceiling, 3072 by default.
pub fn read_limit() { if let Some(m) = std::env::var("LIVEBONE_MEMORY_MB").ok().and_then(|x| x.parse::<usize>().ok()) { MOST.store(m.clamp(64, 1 << 20) << 20, Relaxed); } }

fn fits(more: usize) -> bool {
    let before = USED.fetch_add(more, Relaxed);
    if before.saturating_add(more) <= MOST.load(Relaxed) { return true; }
    USED.fetch_sub(more, Relaxed);
    false
}

// SAFETY: every call is passed on to the system allocator unchanged; a refused one returns null, as the contract allows.
unsafe impl GlobalAlloc for Capped {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if !fits(l.size()) { return std::ptr::null_mut(); }
        let p = unsafe { System.alloc(l) };
        if p.is_null() { USED.fetch_sub(l.size(), Relaxed); }
        p
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        if !fits(l.size()) { return std::ptr::null_mut(); }
        let p = unsafe { System.alloc_zeroed(l) };
        if p.is_null() { USED.fetch_sub(l.size(), Relaxed); }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) { unsafe { System.dealloc(p, l) }; USED.fetch_sub(l.size(), Relaxed); }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        let more = new.saturating_sub(l.size());
        if more > 0 && !fits(more) { return std::ptr::null_mut(); }
        let q = unsafe { System.realloc(p, l, new) };
        if q.is_null() { USED.fetch_sub(more, Relaxed); } else if new < l.size() { USED.fetch_sub(l.size() - new, Relaxed); }
        q
    }
}

/// Frames of a clip, or a clear reason why it cannot be made.
pub fn frames(seconds: f32, fps: f32, bones: usize) -> Result<usize, String> {
    if !seconds.is_finite() || !fps.is_finite() || seconds < 0.0 || fps <= 0.0 { return Err(format!("{seconds} s at {fps} fps is not a length")); }
    let n = (seconds as f64 * fps as f64).round() + 1.0;
    // 40 bytes per bone and frame, and most steps hold a few copies.
    let most = (200_000_000.0 / (40.0 * bones.max(20) as f64)).min(36_000.0);
    if n > most { return Err(format!("{seconds:.0} s is too long: this model allows {:.0} s in one clip", most / fps as f64)); }
    Ok(n as usize)
}

#[cfg(test)]
mod tests {
    use super::frames;
    #[test]
    fn absurd_lengths_are_refused() {
        for s in [1e9, f32::NAN, f32::INFINITY, -1.0] { assert!(frames(s, 30.0, 60).is_err(), "{s}"); }
        assert_eq!(frames(2.0, 30.0, 60), Ok(61));
        assert!(frames(600.0, 30.0, 137).is_ok());
    }
}
