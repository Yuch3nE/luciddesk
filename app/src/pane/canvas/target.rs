//! Direct2D targets for the selected adapter. Both paths use premultiplied BGRA.
use crate::pane::native_graphics::GpuDevice;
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

pub(super) fn bitmap_properties(options: D2D1_BITMAP_OPTIONS) -> D2D1_BITMAP_PROPERTIES1 {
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
    pub drawing: ID2D1DeviceContext,
    pub swap: IDXGISwapChain1,
    pub size: (u32, u32),
}

impl SwapTarget {
    pub fn new(device: &GpuDevice, width: u32, height: u32) -> Result<Self> {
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

    pub fn resize(&mut self, width: u32, height: u32) -> Result<()> {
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
    pub(super) image: ID2D1Bitmap1,
    pub target: ID2D1DeviceContext,
}

impl Offscreen {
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

    pub fn pixels(&self) -> Result<Vec<u8>> {
        let props =
            bitmap_properties(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW);
        unsafe {
            let size = self.image.GetPixelSize();
            let staging = self.target.CreateBitmap(size, None, 0, &raw const props)?;
            self.target.SetTarget(None::<&ID2D1Image>);
            let copied = staging.CopyFromBitmap(None, &self.image, None);
            self.target.SetTarget(&self.image);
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
