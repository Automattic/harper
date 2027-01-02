use harper_core::spell;
use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

static BYTES: AtomicU64 = AtomicU64::new(0);
static COUNT: AtomicU64 = AtomicU64::new(0);
static FREED: AtomicU64 = AtomicU64::new(0);

struct CountingAllocator;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn record_alloc(size: usize) {
    BYTES.fetch_add(size as u64, Relaxed);
    COUNT.fetch_add(1, Relaxed);
}

fn snapshot() -> (u64, u64, u64) {
    (
        BYTES.load(Relaxed),
        COUNT.load(Relaxed),
        FREED.load(Relaxed),
    )
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            record_alloc(layout.size());
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            record_alloc(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { System.dealloc(p, layout) };
        FREED.fetch_add(layout.size() as u64, Relaxed);
    }

    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let p = unsafe { System.realloc(p, layout, size) };
        if !p.is_null() {
            record_alloc(size);
            FREED.fetch_add(layout.size() as u64, Relaxed);
        }
        p
    }
}

fn measure<T>(name: &str, f: impl FnOnce() -> T) -> T {
    let (b0, c0, f0) = snapshot();
    let result = black_box(f());
    let (b1, c1, f1) = snapshot();

    let bytes = b1 - b0;
    let count = c1 - c0;
    let net = bytes as i64 - (f1 - f0) as i64;

    println!("{name},{count},{bytes},{net}");

    result
}

fn main() {
    println!("benchmark,allocations,bytes,net_bytes");

    measure("from_rune_files", || {
        spell::MutableDictionary::from_rune_files(
            black_box(spell::CURATED_DICT_STR),
            black_box(spell::ANNOTATIONS_STR),
        )
    })
    .unwrap();
}
