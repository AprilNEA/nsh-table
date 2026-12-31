//! One measurement source per build; allocation instrumentation is absent in
//! timing builds. Counts are cumulative and sampled without resetting.

#[cfg(feature = "alloc")]
mod allocations {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    struct Meter;

    #[global_allocator]
    static ALLOCATOR: Meter = Meter;
    static CALLS: AtomicUsize = AtomicUsize::new(0);

    // SAFETY: All memory operations are delegated unchanged to System. The
    // counter uses allocation-free atomics and never accesses allocated memory.
    unsafe impl GlobalAlloc for Meter {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            // SAFETY: The caller supplies a valid GlobalAlloc layout.
            let ptr = unsafe { System.alloc(layout) };
            if !ptr.is_null() {
                CALLS.fetch_add(1, Relaxed);
            }
            ptr
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            // SAFETY: The caller supplies a System allocation and its layout.
            unsafe { System.dealloc(ptr, layout) };
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            // SAFETY: GlobalAlloc's caller guarantees the pointer, original
            // layout, and new size satisfy System's reallocation contract.
            let ptr = unsafe { System.realloc(ptr, layout, new_size) };
            if !ptr.is_null() {
                CALLS.fetch_add(1, Relaxed);
            }
            ptr
        }
    }

    // GlobalAlloc's default alloc_zeroed calls our alloc, so it counts once.
    // Deallocation, failed calls, byte totals, and peaks are not counted.
    pub(crate) fn tick() -> u64 {
        CALLS.load(Relaxed) as u64
    }
}

#[cfg(feature = "alloc")]
pub(crate) use allocations::tick;

#[cfg(all(not(feature = "alloc"), target_os = "macos"))]
mod cpu {
    // Darwin <time.h>: CLOCK_PROCESS_CPUTIME_ID = 12 (clockid_t is u32).
    // This measures CPU consumed by the whole process, not elapsed wall time.
    const CLOCK_PROCESS_CPUTIME_ID: u32 = 12;

    unsafe extern "C" {
        fn clock_gettime_nsec_np(clock_id: u32) -> u64;
    }

    pub(crate) fn tick() -> u64 {
        // SAFETY: The function takes no pointers; 12 is Darwin's valid process
        // CPU clock ID. Keep the original clock_gettime_nsec_np boundary.
        unsafe { clock_gettime_nsec_np(CLOCK_PROCESS_CPUTIME_ID) }
    }
}

#[cfg(all(
    not(feature = "alloc"),
    target_os = "linux",
    target_pointer_width = "64",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod cpu {
    use std::ffi::{c_int, c_long};

    // Linux <time.h>: CLOCK_PROCESS_CPUTIME_ID = 2. Only the known 64-bit
    // x86_64/aarch64 ABIs are supported here: time_t and long are both 64-bit.
    const CLOCK_PROCESS_CPUTIME_ID: c_int = 2;

    #[repr(C)]
    struct Timespec {
        tv_sec: c_long,
        tv_nsec: c_long,
    }

    unsafe extern "C" {
        fn clock_gettime(clock_id: c_int, time: *mut Timespec) -> c_int;
    }

    pub(crate) fn tick() -> u64 {
        let mut time = Timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: time points to a writable, correctly aligned C timespec for
        // these ABIs. The process CPU clock is valid; no pointer is retained.
        let status = unsafe { clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &mut time) };
        if status != 0 {
            panic!("clock_gettime failed: {}", std::io::Error::last_os_error());
        }
        let seconds = u64::try_from(time.tv_sec).expect("negative process CPU seconds");
        let nanos = u64::try_from(time.tv_nsec).expect("negative process CPU nanoseconds");
        seconds
            .checked_mul(1_000_000_000)
            .and_then(|value| value.checked_add(nanos))
            .expect("process CPU nanoseconds overflow")
    }
}

#[cfg(all(
    not(feature = "alloc"),
    not(any(
        target_os = "macos",
        all(
            target_os = "linux",
            target_pointer_width = "64",
            any(target_arch = "x86_64", target_arch = "aarch64")
        )
    ))
))]
compile_error!("CPU timing supports macOS and 64-bit x86_64/aarch64 Linux only");

#[cfg(not(feature = "alloc"))]
pub(crate) use cpu::tick;
