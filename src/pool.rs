//! Memory in a browser. All threads there share one heap with one lock, and half of them would stand and wait: so every thread keeps the small pieces
//! it gives back and takes them again without asking anybody.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::UnsafeCell,
};

pub struct Pool;

/// Pieces of 16 bytes, 32, 48, 64, 96, 128 and so on up to 32 KB; what is larger is rare and goes to the heap.
const SIZES: usize = 23;
const LARGEST: usize = 32 << 10;
/// So much is taken from the heap at once and cut up.
const LOAF: usize = 128 << 10;

struct Shelf {
    /// The first free piece of every size. A free piece holds the address of the next one.
    free: [*mut u8; SIZES],
    loaf: *mut u8,
    left: usize,
}

thread_local! {
    static OWN: UnsafeCell<Shelf> = const { UnsafeCell::new(Shelf { free: [std::ptr::null_mut(); SIZES], loaf: std::ptr::null_mut(), left: 0 }) };
}

/// Which shelf a piece belongs to, and how large all pieces there are.
fn shelf(l: Layout) -> Option<(usize, usize)> {
    if l.size() > LARGEST || l.align() > 16 {
        return None;
    }
    let n = l.size().max(16);
    // Two shelves for every doubling: the power of two and one and a half of it.
    let up = usize::BITS as usize - (n - 1).leading_zeros() as usize;
    let (whole, half) = (1 << up, 3 << (up - 2));
    Some(if n <= half && up > 5 { (2 * up - 9, half) } else { (2 * up - 8, whole) })
}

// SAFETY: a piece is on one shelf or with one owner, never both; a shelf is touched only by its thread. All pieces lie on 16 bytes, for every size is
// a multiple of 16 and a loaf begins on one.
unsafe impl GlobalAlloc for Pool {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let Some((i, size)) = shelf(l) else { return unsafe { System.alloc(l) } };
        OWN.try_with(|s| unsafe {
            let s = &mut *s.get();
            let p = s.free[i];
            if !p.is_null() {
                s.free[i] = p.cast::<*mut u8>().read();
                return p;
            }
            if s.left < size {
                let new = System.alloc(Layout::from_size_align_unchecked(LOAF, 16));
                if new.is_null() {
                    return new;
                }
                (s.loaf, s.left) = (new, LOAF);
            }
            let p = s.loaf;
            (s.loaf, s.left) = (p.add(size), s.left - size);
            p
        })
        .unwrap_or(std::ptr::null_mut())
    }

    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        let Some((i, _)) = shelf(l) else { return unsafe { System.dealloc(p, l) } };
        let _ = OWN.try_with(|s| unsafe {
            let s = &mut *s.get();
            p.cast::<*mut u8>().write(s.free[i]);
            s.free[i] = p;
        });
    }

    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        let to = unsafe { Layout::from_size_align_unchecked(new, l.align()) };
        match (shelf(l), shelf(to)) {
            (None, None) => unsafe { System.realloc(p, l, new) },
            (a, b) if a == b => p,
            _ => unsafe {
                let q = self.alloc(to);
                if !q.is_null() {
                    std::ptr::copy_nonoverlapping(p, q, l.size().min(new));
                    self.dealloc(p, l);
                }
                q
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_size_has_its_shelf() {
        let mut last = 0;
        for n in 1..=LARGEST {
            let (i, size) = shelf(Layout::from_size_align(n, 8).unwrap()).unwrap();
            assert!(size >= n && size % 16 == 0 && i < SIZES && i >= last, "{n}: {i} {size}");
            assert!(n < 64 || size * 2 <= n * 3 + 32, "{n} wastes too much in {size}");
            last = i;
        }
        assert_eq!(last, SIZES - 1);
        assert!(shelf(Layout::from_size_align(LARGEST + 1, 8).unwrap()).is_none());
    }

    #[test]
    fn pieces_keep_what_is_in_them() {
        let l = |n| Layout::from_size_align(n, 8).unwrap();
        // SAFETY: every piece is given back with the layout it was taken with, and only its own bytes are touched.
        unsafe {
            let all: Vec<(usize, *mut u8)> = (1..4000)
                .map(|k| (k * 7 % 5000 + 1, k))
                .map(|(n, k)| {
                    let p = Pool.alloc(l(n));
                    p.write_bytes(k as u8, n);
                    (n, p)
                })
                .collect();
            for (k, (n, p)) in all.iter().enumerate() {
                assert_eq!(*p as usize % 16, 0);
                assert!((0..*n).all(|i| *p.add(i) == (k + 1) as u8));
            }
            for (k, (n, p)) in all.into_iter().enumerate() {
                let q = Pool.realloc(p, l(n), n * 9);
                assert!((0..n).all(|i| *q.add(i) == (k + 1) as u8));
                Pool.dealloc(q, l(n * 9));
            }
        }
    }
}
