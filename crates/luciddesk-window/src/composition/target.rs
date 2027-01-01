//! Direct2D targets for the selected adapter. Both paths use premultiplied BGRA.
use super::GpuDevice;
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG},
        Graphics::{
            Direct2D::{
                Common::{D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT},
                D2D1_BITMAP_OPTIONS, D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_CPU_READ,
                D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, D2D1_MAP_OPTIONS_READ,
                ID2D1Bitmap1, ID2D1DeviceContext, ID2D1Image,
            },
            Dxgi::{
                Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_UNKNOWN},
                DXGI_SWAP_CHAIN_FLAG, IDXGISurface, IDXGISwapChain1,
            },
        },
    },
    core::Result,
};

/// Native BGRA target or staging bitmap with premultiplied alpha at 96 DPI.
#[must_use]
pub fn bitmap_properties(options: D2D1_BITMAP_OPTIONS) -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: options,
        ..Default::default()
    }
}

pub struct SwapTarget {
    drawing: ID2D1DeviceContext,
    swap: IDXGISwapChain1,
    size: (u32, u32),
}

impl SwapTarget {
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    #[must_use]
    pub fn drawing(&self) -> &ID2D1DeviceContext {
        &self.drawing
    }

    #[must_use]
    pub fn swap(&self) -> &IDXGISwapChain1 {
        &self.swap
    }

    /// # Errors
    /// Returns an error for zero dimensions or if either GPU surface fails.
    pub fn new(device: &GpuDevice, width: u32, height: u32) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(E_INVALIDARG.into());
        }
        let target = Self {
            drawing: device.create_context()?,
            swap: device.create_swap_chain(width, height)?,
            size: (width, height),
        };
        target.bind()?;
        Ok(target)
    }

    fn bind(&self) -> Result<()> {
        let props = bitmap_properties(D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW);
        unsafe {
            let surface: IDXGISurface = self.swap.GetBuffer(0)?;
            let bitmap = self
                .drawing
                .CreateBitmapFromDxgiSurface(&surface, Some(&raw const props))?;
            self.drawing.SetTarget(&bitmap);
            self.drawing.SetDpi(props.dpiX, props.dpiY);
        }
        Ok(())
    }

    /// # Errors
    /// Returns an error for invalid dimensions or if the buffers cannot be rebound.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        if width == 0 || height == 0 {
            return Err(E_INVALIDARG.into());
        }
        if self.size == (width, height) {
            return Ok(());
        }
        // A failed resize must not leave a detached target marked as ready.
        self.size = (0, 0);
        unsafe {
            self.drawing.SetTarget(None::<&ID2D1Image>);
            self.swap.ResizeBuffers(
                0,
                width,
                height,
                DXGI_FORMAT_UNKNOWN,
                DXGI_SWAP_CHAIN_FLAG::default(),
            )?;
        }
        self.bind()?;
        self.size = (width, height);
        Ok(())
    }
}

impl Drop for SwapTarget {
    fn drop(&mut self) {
        // A cached renderer may retain the context after the surface is retired.
        unsafe { self.drawing.SetTarget(None::<&ID2D1Image>) };
    }
}

/// CPU readback for Shell images and tests. Live windows draw directly to swap chains.
pub struct Offscreen {
    image: ID2D1Bitmap1,
    pub target: ID2D1DeviceContext,
}

impl Offscreen {
    /// # Errors
    /// Returns an error on empty dimensions or if the target cannot be created.
    pub fn new(device: &GpuDevice, width: u32, height: u32) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(E_INVALIDARG.into());
        }
        let target = device.create_context()?;
        let props = bitmap_properties(D2D1_BITMAP_OPTIONS_TARGET);
        unsafe {
            let image =
                target.CreateBitmap(D2D_SIZE_U { width, height }, None, 0, &raw const props)?;
            target.SetTarget(&image);
            Ok(Self { image, target })
        }
    }

    /// Restore the bitmap after temporarily detaching the target.
    pub fn bind(&self) {
        unsafe { self.target.SetTarget(&self.image) };
    }

    /// Read tightly packed BGRA rows, excluding any driver padding.
    ///
    /// # Errors
    /// Returns an error on copy, mapping, or invalid row stride.
    pub fn pixels(&self) -> Result<Vec<u8>> {
        let props =
            bitmap_properties(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW);
        unsafe {
            let size = self.image.GetPixelSize();
            let staging = self.target.CreateBitmap(size, None, 0, &raw const props)?;
            self.target.SetTarget(None::<&ID2D1Image>);
            let copied = staging.CopyFromBitmap(None, &self.image, None);
            self.bind();
            copied?;

            let row = (size.width as usize).checked_mul(4).ok_or(E_FAIL)?;
            let height = size.height as usize;
            let mut pixels = Vec::with_capacity(row.checked_mul(height).ok_or(E_FAIL)?);
            let mapped = staging.Map(D2D1_MAP_OPTIONS_READ)?;
            let pitch = mapped.pitch as usize;
            if mapped.bits.is_null() || pitch < row || pitch.checked_mul(height).is_none() {
                staging.Unmap()?;
                return Err(E_FAIL.into());
            }
            // Copy visible pixels only. DXGI may pad each row of a mapped bitmap.
            for y in 0..height {
                pixels
                    .extend_from_slice(std::slice::from_raw_parts(mapped.bits.add(y * pitch), row));
            }
            staging.Unmap()?;
            Ok(pixels)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::composition::ComApartment;

    #[test]
    fn swap_rebinds_after_resize_and_releases_the_context_on_drop() {
        let _sta = ComApartment::enter();
        let gpu = GpuDevice::new_warp().unwrap();
        assert!(SwapTarget::new(&gpu, 0, 12).is_err());
        let mut surface = SwapTarget::new(&gpu, 42, 33).unwrap();
        let ctx = surface.drawing().clone();
        assert!(surface.resize(0, 17).is_err());
        assert_eq!(surface.size(), (42, 33));
        let held: IDXGISurface = unsafe { surface.swap().GetBuffer(0) }.unwrap();
        assert!(surface.resize(81, 17).is_err());
        assert_eq!(surface.size(), (0, 0));
        drop(held);
        surface.resize(42, 33).unwrap();
        surface.resize(81, 17).unwrap();
        assert_eq!(surface.size(), (81, 17));
        let draw = || unsafe {
            ctx.BeginDraw();
            ctx.Clear(None);
            ctx.EndDraw(None, None)
        };
        draw().unwrap();
        drop(surface);
        assert!(draw().is_err());
    }

    #[test]
    fn offscreen_readback_skips_padding_and_keeps_the_next_draw_bound() {
        use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
        let _sta = ComApartment::enter();
        let gpu = GpuDevice::new_warp().unwrap();
        assert!(Offscreen::new(&gpu, 3, 0).is_err());
        let image = Offscreen::new(&gpu, 7, 3).unwrap();
        for (red, channel) in [(1., 255), (0., 0)] {
            let color = D2D1_COLOR_F {
                r: red,
                g: 0.,
                b: 1.,
                a: 1.,
            };
            unsafe {
                image.target.BeginDraw();
                image.target.Clear(Some(&raw const color));
                image.target.EndDraw(None, None).unwrap();
            }
            assert_eq!(image.pixels().unwrap(), [255, 0, channel, 255].repeat(21));
        }
    }
}
