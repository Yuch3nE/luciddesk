//! CPU-only scaled pixels shared by renderers on the same UI thread.
//! GPU textures remain local to each rendering context and viewport.
use super::assets::{Pixels, copy_pixels};
use super::image_pool::Budget;
use hashlink::LinkedHashMap;
use std::{
    cell::RefCell,
    sync::{Arc, Weak},
};
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapInterpolationModeFant, WICBitmapInterpolationModeHighQualityCubic,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};

const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_ENTRIES: usize = 128;
type Key = (usize, u32, u32);

struct Entry {
    source: Weak<Pixels>,
    pixels: Arc<Pixels>,
}

#[derive(Default)]
struct Cache {
    entries: LinkedHashMap<Key, Entry>,
    bytes: usize,
}

impl Cache {
    fn get(&mut self, key: Key) -> Option<Arc<Pixels>> {
        // An outstanding Weak reserves the source allocation. A live Arc
        // with the same address cannot belong to a different image.
        let entry = self.entries.to_front(&key)?;
        Some(Arc::clone(&entry.pixels))
    }

    fn prune(&mut self, bytes: usize, slots: usize) -> usize {
        let before = self.bytes;
        let mut budget = Budget { bytes, slots };
        self.entries.retain_with_order(|_, entry| {
            entry.source.strong_count() != 0 && budget.keep(&entry.pixels)
        });
        self.bytes = bytes - budget.bytes;
        before - self.bytes
    }

    fn trim(&mut self, pressure: bool) -> usize {
        let divisor = if pressure { 8 } else { 1 };
        self.prune(MAX_BYTES / divisor, MAX_ENTRIES / divisor)
    }

    fn insert(&mut self, key: Key, source: &Arc<Pixels>, pixels: Arc<Pixels>) {
        let bytes = pixels.data.capacity();
        if let Some(old) = self.entries.remove(&key) {
            self.bytes -= old.pixels.data.capacity();
        }
        if bytes > MAX_BYTES {
            return;
        }
        if self.bytes + bytes > MAX_BYTES || self.entries.len() >= MAX_ENTRIES {
            self.prune(MAX_BYTES - bytes, MAX_ENTRIES - 1);
        }
        self.bytes += bytes;
        self.entries.insert_front(
            key,
            Entry {
                source: Arc::downgrade(source),
                pixels,
            },
        );
    }
}

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new(Cache::default());
}

pub(super) fn usage() -> Option<(usize, usize)> {
    CACHE.with(|slot| {
        let cache = slot.try_borrow().ok()?;
        Some((cache.entries.len(), cache.bytes))
    })
}

pub(super) fn trim(pressure: bool) -> usize {
    CACHE.with(|slot| {
        slot.try_borrow_mut()
            .map_or(0, |mut cache| cache.trim(pressure))
    })
}

// The WIC factory belongs to the renderer and its COM apartment. Only CPU
// pixels are shared across renderers, never a device or factory interface.
#[derive(Default)]
pub(super) struct Scaler {
    factory: Option<IWICImagingFactory>,
}

impl Scaler {
    pub fn cached(
        &mut self,
        source: &Arc<Pixels>,
        width: u32,
        height: u32,
    ) -> windows::core::Result<Arc<Pixels>> {
        if (source.width, source.height) == (width, height) {
            return Ok(Arc::clone(source));
        }
        let key = (Arc::as_ptr(source) as usize, width, height);
        if let Some(pixels) = CACHE.with_borrow_mut(|cache| cache.get(key)) {
            return Ok(pixels);
        }
        // WIC may enter COM; never hold a cache borrow across the call.
        let pixels = Arc::new(self.resample(source, width, height)?.into_owned());
        CACHE.with_borrow_mut(|cache| cache.insert(key, source, Arc::clone(&pixels)));
        Ok(pixels)
    }

    /// Scale premultiplied BGRA, borrowing unchanged images without copying.
    pub fn resample<'a>(
        &mut self,
        source: &'a Pixels,
        width: u32,
        height: u32,
    ) -> windows::core::Result<std::borrow::Cow<'a, Pixels>> {
        if (source.width, source.height) == (width, height) {
            return Ok(std::borrow::Cow::Borrowed(source));
        }
        unsafe {
            let factory = match &self.factory {
                Some(factory) => factory,
                None => self.factory.insert(CoCreateInstance(
                    &CLSID_WICImagingFactory,
                    None,
                    CLSCTX_INPROC_SERVER,
                )?),
            };
            let image = factory.CreateBitmapFromMemory(
                source.width,
                source.height,
                &GUID_WICPixelFormat32bppPBGRA,
                source.width.checked_mul(4).ok_or(E_INVALIDARG)?,
                &source.data,
            )?;
            let scaler = factory.CreateBitmapScaler()?;
            scaler.Initialize(
                &image,
                width,
                height,
                if width < source.width || height < source.height {
                    WICBitmapInterpolationModeFant
                } else {
                    WICBitmapInterpolationModeHighQualityCubic
                },
            )?;
            let mut data = copy_pixels(&scaler, width, height)?;
            // Cubic kernels can overshoot. Enforce the premultiplied contract at edges.
            for [blue, green, red, alpha] in data.as_chunks_mut::<4>().0 {
                *blue = (*blue).min(*alpha);
                *green = (*green).min(*alpha);
                *red = (*red).min(*alpha);
            }
            Ok(std::borrow::Cow::Owned(Pixels {
                width,
                height,
                data,
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(size: u32) -> Arc<Pixels> {
        Arc::new(Pixels {
            width: size,
            height: size,
            data: vec![255; (size * size * 4) as usize],
        })
    }

    #[test]
    fn repeated_sizes_reuse_exact_pixels_and_changed_sources_do_not() {
        let _sta = crate::pane::test_support::apartment();
        let mut source = pixels(128);
        let mut scaler = Scaler::default();
        assert!(Arc::ptr_eq(
            &source,
            &scaler.cached(&source, 128, 128).unwrap()
        ));
        assert!(scaler.factory.is_none());
        let first = scaler.cached(&source, 48, 48).unwrap();
        let original_factory = scaler.factory.clone().unwrap();
        let other_size = scaler.cached(&source, 64, 64).unwrap();
        assert_eq!(
            first.data,
            Scaler::default().resample(&source, 48, 48).unwrap().data
        );
        assert!(Arc::ptr_eq(
            &first,
            &scaler.cached(&source, 48, 48).unwrap()
        ));
        assert!(!Arc::ptr_eq(&first, &other_size));
        assert_eq!(scaler.factory.as_ref(), Some(&original_factory));
        Arc::make_mut(&mut source).data.fill(0);
        let changed = scaler.cached(&source, 48, 48).unwrap();
        assert!(!Arc::ptr_eq(&first, &changed));
        assert!(changed.data.iter().all(|byte| *byte == 0));
    }

    #[test]
    fn maintenance_reclaims_dead_sources_and_preserves_recent_sizes() {
        let mut cache = Cache::default();
        let source = pixels(128);
        for i in 0..32 {
            cache.insert((1, i, 1), &source, pixels(128));
        }
        let hot = cache.get((1, 0, 1)).unwrap();
        assert_eq!(cache.trim(false), 0);
        assert_eq!(cache.trim(true), MAX_BYTES - MAX_BYTES / 8);
        assert!(Arc::ptr_eq(&hot, &cache.get((1, 0, 1)).unwrap()));
        assert!(cache.get((1, 1, 1)).is_none());
        drop(source);
        assert_eq!(cache.trim(false), MAX_BYTES / 8);
        assert!(cache.entries.is_empty());
        assert_eq!(cache.bytes, 0);
    }

    #[test]
    fn cache_bounds_variants_and_does_not_keep_sources_alive() {
        let mut cache = Cache::default();
        let source = pixels(128);
        for variant in 0..200 {
            cache.insert((1, variant, 1), &source, pixels(128));
            assert!(cache.bytes <= MAX_BYTES);
            assert!(cache.entries.len() <= MAX_ENTRIES);
        }
        let weak = Arc::downgrade(&source);
        drop(source);
        assert!(weak.upgrade().is_none());
        let next = pixels(16);
        cache.insert((2, 8, 8), &next, pixels(8));
        assert_eq!(cache.entries.len(), 1);
        assert_eq!(cache.bytes, 8 * 8 * 4);
        for variant in 0..200 {
            cache.insert((2, variant, 1), &next, pixels(1));
        }
        assert_eq!(cache.entries.len(), MAX_ENTRIES);
        assert!(cache.get((2, 0, 1)).is_none());
        assert!(cache.get((2, 199, 1)).is_some());
        // Reading the oldest surviving variant protects it from eviction.
        let oldest = 200 - MAX_ENTRIES as u32;
        assert!(cache.get((2, oldest, 1)).is_some());
        cache.insert((2, 200, 1), &next, pixels(1));
        assert!(cache.get((2, oldest, 1)).is_some());
        assert!(cache.get((2, oldest + 1, 1)).is_none());
        cache.insert((2, oldest, 1), &next, pixels(2));
        assert_eq!(cache.bytes, (MAX_ENTRIES - 1) * 4 + 16);
    }
}
