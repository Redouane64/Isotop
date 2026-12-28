// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Counts the memory that a reader uses, by standing in for the allocator.

use crate::Target;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

#[global_allocator]
static ALLOCATOR: Counting = Counting;

thread_local! {
    /// Only the thread that called `measure` counts, and only until it returns.
    static MEASURED: Cell<Option<&'static Target>> = const { Cell::new(None) };
    static USED: Cell<usize> = const { Cell::new(0) };
    static PEAK: Cell<usize> = const { Cell::new(0) };
}

/// Ends the process if `run` has more memory in use at once than the target may.
/// Otherwise returns its result and the most it had in use.
pub fn measure<T>(target: &'static Target, run: impl FnOnce() -> T) -> (T, usize) {
    USED.set(0);
    PEAK.set(0);
    MEASURED.set(Some(target));
    let result = run();
    MEASURED.set(None);
    (result, PEAK.get())
}

fn grow(by: usize) {
    let Some(target) = MEASURED.get() else { return };
    let used = USED.get().saturating_add(by);
    // The report of a panic may take what it needs.
    if used > target.max_memory && !std::thread::panicking() {
        MEASURED.set(None);
        crate::die(target.name, "reading one input took too much memory");
    }
    USED.set(used);
    PEAK.set(PEAK.get().max(used));
}

fn shrink(by: usize) {
    if MEASURED.get().is_some() {
        // Memory from before `measure` may be freed as well.
        USED.set(USED.get().saturating_sub(by));
    }
}

// SAFETY: every call goes to the system's allocator unchanged. Counting uses
// only thread-local cells without destructors, so it never allocates.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        grow(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        grow(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        shrink(layout.size());
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // Growing may need the old and the new block at once.
        grow(size);
        shrink(layout.size());
        unsafe { System.realloc(pointer, layout, size) }
    }
}
