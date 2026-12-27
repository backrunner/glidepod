//! Hardware-composited `IOSurface` + `CALayer` presentation for 120 Hz Android app windows.
//!
//! `IOSurfaceRing` is thread-safe (`Send`) so background frame workers write directly from
//! shared memory into triple-buffered kernel `IOSurface`s without heap allocations.
//! `SurfaceLayer` stays on the AppKit main thread (`!Send`, `!Sync`) and swaps `CALayer.contents`
//! directly for `WindowServer` scanout without forcing GPUI full-window redraws.

use std::{ffi::c_void, marker::PhantomData, ptr::NonNull, rc::Rc};

unsafe extern "C" {
    fn glidepod_iosurface_create_bgra(
        width: u32,
        height: u32,
        out_bytes_per_row: *mut usize,
    ) -> *mut c_void;
    fn glidepod_iosurface_lock_write(
        raw_surface: *mut c_void,
        out_bytes_per_row: *mut usize,
        out_alloc_size: *mut usize,
    ) -> *mut u8;
    fn glidepod_iosurface_unlock_write(raw_surface: *mut c_void);
    fn glidepod_iosurface_is_in_use(raw_surface: *mut c_void) -> bool;
    fn glidepod_iosurface_retain(raw_surface: *mut c_void) -> *mut c_void;
    fn glidepod_iosurface_release(raw_surface: *mut c_void);

    fn glidepod_surface_layer_new(raw_view: *mut c_void) -> *mut c_void;
    fn glidepod_surface_layer_configure(
        raw_host: *mut c_void,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        visible: bool,
    );
    fn glidepod_surface_layer_present(raw_host: *mut c_void, raw_surface: *mut c_void);
    fn glidepod_surface_layer_free(raw_host: *mut c_void);
}

/// Retained `IOSurfaceRef` handle safe to transfer from the frame worker thread to the UI thread.
pub struct SharedIOSurface {
    raw: NonNull<c_void>,
    pub width: u32,
    pub height: u32,
    pub bytes_per_row: usize,
}

// SAFETY: `IOSurfaceRef` is a thread-safe CoreFoundation / Mach kernel object with atomic refcounting.
unsafe impl Send for SharedIOSurface {}
unsafe impl Sync for SharedIOSurface {}

impl Clone for SharedIOSurface {
    fn clone(&self) -> Self {
        let retained = unsafe { glidepod_iosurface_retain(self.raw.as_ptr()) };
        Self {
            raw: NonNull::new(retained).expect("CFRetain returned null"),
            width: self.width,
            height: self.height,
            bytes_per_row: self.bytes_per_row,
        }
    }
}

impl Drop for SharedIOSurface {
    fn drop(&mut self) {
        unsafe { glidepod_iosurface_release(self.raw.as_ptr()) };
    }
}

/// Quad-buffered BGRA `IOSurface` ring owned by a window's background frame worker.
/// Four slots allow one active `CALayer` scanout surface, one `WindowServer`-retiring
/// VSync surface, one queued `PendingFrame`, and one free worker write slot without
/// mutating an `IOSurface` currently marked in-use by `WindowServer`.
#[derive(Default)]
pub struct IOSurfaceRing {
    width: u32,
    height: u32,
    slots: Option<[SharedIOSurface; 4]>,
    next_index: usize,
}

impl IOSurfaceRing {
    pub fn new() -> Self {
        Self::default()
    }

    fn ensure_dimensions(&mut self, width: u32, height: u32) -> Result<(), String> {
        if self.slots.is_some() && self.width == width && self.height == height {
            return Ok(());
        }
        self.slots = None;
        let create_one = || -> Result<SharedIOSurface, String> {
            let mut bpr = 0usize;
            let ptr = unsafe { glidepod_iosurface_create_bgra(width, height, &mut bpr) };
            let raw = NonNull::new(ptr)
                .ok_or_else(|| format!("Could not allocate {width}x{height} BGRA IOSurface"))?;
            Ok(SharedIOSurface {
                raw,
                width,
                height,
                bytes_per_row: bpr,
            })
        };
        let s0 = create_one()?;
        let s1 = create_one()?;
        let s2 = create_one()?;
        let s3 = create_one()?;
        self.width = width;
        self.height = height;
        self.next_index = 0;
        self.slots = Some([s0, s1, s2, s3]);
        Ok(())
    }

    /// Lock the next available `IOSurface` (preferring one not currently in use by
    /// `WindowServer`), invoke `fill(base_ptr, bytes_per_row)`, unlock it, and return
    /// a retained handle ready for `SurfaceLayer::present`.
    pub fn write_next<F>(
        &mut self,
        width: u32,
        height: u32,
        fill: F,
    ) -> Result<SharedIOSurface, String>
    where
        F: FnOnce(*mut u8, usize),
    {
        self.ensure_dimensions(width, height)?;
        let slots = self.slots.as_ref().unwrap();
        let mut chosen = self.next_index % 4;
        for step in 0..4 {
            let candidate = (self.next_index + step) % 4;
            let in_use = unsafe { glidepod_iosurface_is_in_use(slots[candidate].raw.as_ptr()) };
            if !in_use {
                chosen = candidate;
                break;
            }
        }
        let surface = slots[chosen].clone();
        let mut bpr = 0usize;
        let mut alloc_size = 0usize;
        let base = unsafe {
            glidepod_iosurface_lock_write(surface.raw.as_ptr(), &mut bpr, &mut alloc_size)
        };
        if base.is_null() {
            return Err("Could not lock IOSurface for frame update".into());
        }
        let min_bytes = bpr.saturating_mul(height as usize);
        if alloc_size < min_bytes || bpr < (width as usize).saturating_mul(4) {
            unsafe { glidepod_iosurface_unlock_write(surface.raw.as_ptr()) };
            return Err("IOSurface allocation smaller than frame dimensions".into());
        }
        fill(base, bpr);
        unsafe { glidepod_iosurface_unlock_write(surface.raw.as_ptr()) };
        self.next_index = (chosen + 1) % 4;
        Ok(surface)
    }
}

/// Main-thread Core Animation sublayer presenting `SharedIOSurface`s inside a GPUI `NSView`.
pub struct SurfaceLayer {
    handle: NonNull<c_void>,
    _main_thread: PhantomData<Rc<()>>,
}

impl SurfaceLayer {
    /// # Safety
    /// `view` must be a live AppKit `NSView`. Must be created, used, and dropped on the main thread.
    pub unsafe fn new(view: NonNull<c_void>) -> Option<Self> {
        let ptr = unsafe { glidepod_surface_layer_new(view.as_ptr()) };
        NonNull::new(ptr).map(|handle| Self {
            handle,
            _main_thread: PhantomData,
        })
    }

    pub fn configure(&mut self, bounds: [f64; 4], visible: bool) {
        let [x, y, w, h] = bounds;
        unsafe {
            glidepod_surface_layer_configure(self.handle.as_ptr(), x, y, w, h, visible);
        }
    }

    pub fn present(&mut self, surface: &SharedIOSurface) {
        unsafe {
            glidepod_surface_layer_present(self.handle.as_ptr(), surface.raw.as_ptr());
        }
    }
}

impl Drop for SurfaceLayer {
    fn drop(&mut self) {
        unsafe {
            glidepod_surface_layer_free(self.handle.as_ptr());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quad_buffered_iosurface_ring_rotates_resizes_and_drops_off_thread() {
        let mut ring = IOSurfaceRing::new();
        let mut ptrs = Vec::new();
        for i in 0..4u8 {
            let surf = ring
                .write_next(64, 48, |base, bpr| {
                    assert!(bpr >= 64 * 4);
                    unsafe {
                        std::ptr::write_bytes(base, i + 1, bpr * 48);
                    }
                })
                .unwrap();
            assert_eq!((surf.width, surf.height), (64, 48));
            assert!(surf.bytes_per_row >= 64 * 4);
            ptrs.push(surf.raw.as_ptr() as usize);
            // Exercise cross-thread Send + Clone + Drop on SharedIOSurface.
            let cloned = surf.clone();
            std::thread::spawn(move || drop(cloned)).join().unwrap();
        }
        ptrs.sort_unstable();
        ptrs.dedup();
        assert_eq!(
            ptrs.len(),
            4,
            "all 4 ring slots should be distinct when idle"
        );

        // Resizing reallocates cleanly to new dimensions.
        let resized = ring
            .write_next(128, 96, |base, bpr| unsafe {
                std::ptr::write_bytes(base, 0x7f, bpr * 96);
            })
            .unwrap();
        assert_eq!((resized.width, resized.height), (128, 96));
        assert!(resized.bytes_per_row >= 128 * 4);
    }
}
