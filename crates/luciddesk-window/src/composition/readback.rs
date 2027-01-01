//! Staging copies for BGRA8 textures. The reader owns the source and its
//! staging texture so the pitch, size and mip cannot get out of sync.
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG},
        Graphics::{
            Direct3D11::{
                D3D11_CPU_ACCESS_READ, D3D11_MAP_FLAG_DO_NOT_WAIT, D3D11_MAP_READ,
                D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
                ID3D11DeviceContext, ID3D11Texture2D,
            },
            Dxgi::{
                Common::DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ERROR_WAS_STILL_DRAWING, IDXGISwapChain1,
            },
        },
    },
    core::Result,
};

/// An asynchronous staging copy of a single mip. Reuse it for a live source.
pub struct BgraReadback {
    context: ID3D11DeviceContext,
    source: ID3D11Texture2D,
    staging: ID3D11Texture2D,
    level: u32,
    width: usize,
    height: usize,
    pending: bool,
}

impl BgraReadback {
    pub(crate) fn new(source: &ID3D11Texture2D, level: u32) -> Result<Self> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe {
            source.GetDesc(&raw mut desc);
        }
        if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM
            || desc.SampleDesc.Count != 1
            || level >= desc.MipLevels
            || level >= u32::BITS
        {
            return Err(E_INVALIDARG.into());
        }
        desc.Width = (desc.Width >> level).max(1);
        desc.Height = (desc.Height >> level).max(1);
        desc.MipLevels = 1;
        desc.ArraySize = 1;
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        desc.MiscFlags = 0;
        let mut staging = None;
        let device = unsafe { source.GetDevice()? };
        unsafe {
            device.CreateTexture2D(&raw const desc, None, Some(&raw mut staging))?;
        }
        Ok(Self {
            context: unsafe { device.GetImmediateContext()? },
            source: source.clone(),
            staging: staging.ok_or(E_FAIL)?,
            width: desc.Width as usize,
            height: desc.Height as usize,
            level,
            pending: false,
        })
    }

    #[must_use]
    pub fn pending(&self) -> bool {
        self.pending
    }

    /// Queue at most one copy. A pending frame must be consumed before reuse.
    pub fn request(&mut self) {
        if !self.pending {
            unsafe {
                self.context.CopySubresourceRegion(
                    &self.staging,
                    0,
                    0,
                    0,
                    0,
                    &self.source,
                    self.level,
                    None,
                );
            }
            self.pending = true;
        }
    }

    /// Return the pending rows without waiting for the GPU. The texture is
    /// unmapped automatically when the returned view goes out of scope.
    ///
    /// # Errors
    /// Returns a driver error other than a still-busy copy.
    pub fn poll(&mut self) -> Result<Option<MappedRows<'_>>> {
        if !self.pending {
            return Ok(None);
        }
        self.map(D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32)
    }

    fn map(&mut self, flags: u32) -> Result<Option<MappedRows<'_>>> {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        let result = unsafe {
            self.context.Map(
                &self.staging,
                0,
                D3D11_MAP_READ,
                flags,
                Some(&raw mut mapped),
            )
        };
        if matches!(&result, Err(e) if e.code() == DXGI_ERROR_WAS_STILL_DRAWING) {
            return Ok(None);
        }
        self.pending = false;
        result?;
        Ok(Some(MappedRows {
            reader: self,
            mapped,
        }))
    }
}

/// Borrowed rows without driver padding. Holds an exclusive map until dropped.
pub struct MappedRows<'a> {
    reader: &'a mut BgraReadback,
    mapped: D3D11_MAPPED_SUBRESOURCE,
}

impl MappedRows<'_> {
    #[must_use]
    pub fn size(&self) -> [usize; 2] {
        [self.reader.width, self.reader.height]
    }

    pub fn rows(&self) -> impl ExactSizeIterator<Item = &[[u8; 4]]> + '_ {
        (0..self.reader.height).map(|y| {
            // The driver mapped our single-sample BGRA8 staging texture. Only
            // initialized pixels in this row are borrowed, never the alignment gap.
            unsafe {
                std::slice::from_raw_parts(
                    self.mapped
                        .pData
                        .cast::<u8>()
                        .add(y * self.mapped.RowPitch as usize)
                        .cast::<[u8; 4]>(),
                    self.reader.width,
                )
            }
        })
    }
}

impl Drop for MappedRows<'_> {
    fn drop(&mut self) {
        unsafe {
            self.reader.context.Unmap(&self.reader.staging, 0);
        }
    }
}

/// Read buffer zero before presentation rotates the swap chain. This blocks
/// for the GPU and is intended for rendering diagnostics and pixel tests.
///
/// # Errors
/// Returns an error for unsupported swap formats or a failed staging copy.
pub fn read_swap_bgra(swap: &IDXGISwapChain1) -> Result<Vec<u8>> {
    let source: ID3D11Texture2D = unsafe { swap.GetBuffer(0)? };
    let mut readback = BgraReadback::new(&source, 0)?;
    readback.request();
    let rows = readback.map(0)?.ok_or(E_FAIL)?;
    let [w, h] = rows.size();
    let mut pixels = Vec::with_capacity(w * h * 4);
    for row in rows.rows() {
        pixels.extend_from_slice(row.as_flattened());
    }
    Ok(pixels)
}
