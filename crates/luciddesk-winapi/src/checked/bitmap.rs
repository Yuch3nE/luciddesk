//! A top-down, 32-bit DIB. The Shell takes ownership of a bare HBITMAP,
//! whereas window presentation temporarily selects it into a memory DC.
use crate::{
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG},
        Graphics::Gdi::*,
    },
    core::{Error, Owned, Result},
};

pub struct DibSection {
    bitmap: Owned<HBITMAP>,
    bits: *mut [u32],
}

impl DibSection {
    pub fn new(width: i32, height: i32) -> Result<Self> {
        let invalid = || Error::from_hresult(E_INVALIDARG);
        if width <= 0 || height <= 0 {
            return Err(invalid());
        }
        let length = (width as usize)
            .checked_mul(height as usize)
            .filter(|&len| len <= (isize::MAX as usize).min(u32::MAX as usize) / 4)
            .ok_or_else(invalid)?;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        unsafe {
            let bitmap = Owned::new(CreateDIBSection(None, &info, DIB_RGB_COLORS, &raw mut bits, None, 0)?);
            if bits.is_null() {
                return Err(Error::from_hresult(E_FAIL));
            }
            let bits = bits.cast::<u32>();
            bits.write_bytes(0, length);
            Ok(Self { bitmap, bits: std::ptr::slice_from_raw_parts_mut(bits, length) })
        }
    }

    pub fn handle(&self) -> HBITMAP {
        *self.bitmap
    }

    /// Finish any pending DC writes before accessing the mapped pixels.
    pub fn pixels(&mut self) -> &mut [u32] {
        // The mapping belongs to the bitmap and cannot outlive this borrow.
        unsafe { &mut *self.bits }
    }

    pub fn bytes(&mut self) -> &mut [u8] {
        let pixels = self.pixels();
        unsafe { std::slice::from_raw_parts_mut(pixels.as_mut_ptr().cast(), std::mem::size_of_val(pixels)) }
    }

    pub fn into_bitmap(self) -> Owned<HBITMAP> {
        self.bitmap
    }
}
