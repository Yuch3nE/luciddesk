//! A swap chain and replayable draw owned by a single output surface.
use super::{GlassFrame, Image, Region, valid_size};
use std::rc::Rc;
use windows::{
    UI::Composition::{CompositionBrush, Compositor},
    Win32::{
        Foundation::E_INVALIDARG,
        Graphics::{
            Direct3D11::{ID3D11CommandList, ID3D11Device, ID3D11ShaderResourceView},
            Dxgi::{
                Common::DXGI_FORMAT_UNKNOWN, DXGI_ERROR_WAS_STILL_DRAWING,
                DXGI_PRESENT_DO_NOT_WAIT, DXGI_SWAP_CHAIN_FLAG, IDXGISwapChain1,
            },
        },
        System::WinRT::Composition::ICompositorInterop,
    },
    core::{Interface, Result},
};

/// The output reports a busy swap chain to its host. Window invalidation and
/// retry scheduling are the host's responsibility.
pub struct Output {
    device: ID3D11Device,
    brush: CompositionBrush,
    swap: IDXGISwapChain1,
    size: (u32, u32),
    last: Option<(usize, GlassFrame, ID3D11ShaderResourceView)>,
    regions: Option<Rc<[Region]>>,
    recorded: Option<ID3D11CommandList>,
}

impl Output {
    /// # Errors
    /// Returns an error if the compositor cannot display the swap chain.
    pub fn new(compositor: &Compositor, image: &Image, w: u32, h: u32) -> Result<Self> {
        if !valid_size([w, h]) {
            return Err(E_INVALIDARG.into());
        }
        let swap = image.pipeline.gpu.create_swap_chain(w, h)?;
        let interop: ICompositorInterop = compositor.cast()?;
        let surface = unsafe { interop.CreateCompositionSurfaceForSwapChain(&swap)? };
        let brush = compositor.CreateSurfaceBrushWithSurface(&surface)?.cast()?;
        Ok(Self {
            device: image.pipeline.gpu.d3d_device().clone(),
            brush,
            swap,
            size: (w, h),
            last: None,
            regions: None,
            recorded: None,
        })
    }

    /// The initial transparent surface is never exposed to callers.
    #[must_use]
    pub fn presented_brush(&self) -> Option<CompositionBrush> {
        self.last.as_ref().map(|_| self.brush.clone())
    }

    /// Return the last brush for an unchanged frame, or None if the GPU is busy.
    /// A busy presentation does not advance the displayed frame.
    ///
    /// # Errors
    /// Returns an error on a device mismatch, failed draw or failed presentation.
    pub fn update(
        &mut self,
        index: usize,
        image: &Image,
        params: GlassFrame,
        regions: Option<Rc<[Region]>>,
    ) -> Result<Option<CompositionBrush>> {
        self.update_with(index, image, params, regions, |swap| unsafe {
            swap.Present(0, DXGI_PRESENT_DO_NOT_WAIT)
        })
    }

    fn update_with(
        &mut self,
        index: usize,
        image: &Image,
        params: GlassFrame,
        regions: Option<Rc<[Region]>>,
        present: impl FnOnce(&IDXGISwapChain1) -> windows::core::HRESULT,
    ) -> Result<Option<CompositionBrush>> {
        if &self.device != image.pipeline.gpu.d3d_device()
            || !params.drawable(regions.as_deref().unwrap_or_default())
        {
            return Err(E_INVALIDARG.into());
        }
        let repeat = self.regions == regions
            && self
                .last
                .as_ref()
                .is_some_and(|(_, previous, view)| *previous == params && *view == image.view);
        if repeat && self.last.as_ref().is_some_and(|(last, ..)| *last == index) {
            return Ok(self.presented_brush());
        }
        if !repeat {
            self.recorded = None;
        }
        let [w, h] = params.size;
        if self.size != (w, h) {
            // Recorded commands retain the render target view of buffer zero.
            self.recorded = None;
            unsafe {
                self.swap.ResizeBuffers(
                    0,
                    w,
                    h,
                    DXGI_FORMAT_UNKNOWN,
                    DXGI_SWAP_CHAIN_FLAG::default(),
                )?;
            }
            // ResizeBuffers discards the previously presented buffers, even
            // if the next request happens to return to the old dimensions.
            self.last = None;
            self.regions = None;
            self.size = (w, h);
        }
        let swap = &self.swap;
        if let Some(commands) = &self.recorded {
            unsafe { image.pipeline.immediate.ExecuteCommandList(commands, true) };
        } else {
            let commands = image.pipeline.draw_regions(
                swap,
                &image.view,
                &params,
                regions.as_deref().unwrap_or_default(),
            )?;
            if repeat {
                self.recorded = Some(commands);
            }
        }
        let result = present(swap);
        if result == DXGI_ERROR_WAS_STILL_DRAWING {
            return Ok(None);
        }
        result.ok()?;
        self.last = Some((index, params, image.view.clone()));
        self.regions = regions;
        Ok(self.presented_brush())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        composition::{ComApartment, compositor, gpu_device},
        materials::glass::shader::Pipeline,
    };

    #[test]
    fn busy_frames_do_not_advance_and_replay_requires_the_same_image_and_layout() {
        let _sta = ComApartment::enter();
        let pipeline = Pipeline::shared(gpu_device().unwrap()).unwrap();
        let first = pipeline.upload(64, 64, &[255; 64 * 64 * 4]).unwrap();
        let second = pipeline.upload(64, 64, &[0; 64 * 64 * 4]).unwrap();
        let mut out = Output::new(&compositor().unwrap(), &first, 64, 64).unwrap();
        let mut params = GlassFrame::new([64, 64], 8., 1., [0., 0., 64., 64.]);
        let busy = |_: &IDXGISwapChain1| DXGI_ERROR_WAS_STILL_DRAWING;
        assert!(
            out.update_with(1, &first, params, None, busy)
                .unwrap()
                .is_none()
        );
        assert!(out.presented_brush().is_none());
        let ok = |_: &IDXGISwapChain1| windows::Win32::Foundation::S_OK;
        let shown = out
            .update_with(1, &first, params, None, ok)
            .unwrap()
            .unwrap();
        let same = out
            .update_with(1, &first, params, None, |_| panic!("duplicate draw"))
            .unwrap();
        assert_eq!(same, Some(shown));
        assert!(out.recorded.is_none());
        out.update_with(2, &first, params, None, ok).unwrap();
        assert!(out.recorded.is_some());
        out.update_with(2, &second, params, None, ok).unwrap();
        assert!(out.recorded.is_none());
        out.update_with(3, &second, params, None, ok).unwrap();
        assert!(out.recorded.is_some());
        let bad = GlassFrame {
            size: [0, 64],
            ..params
        };
        assert!(
            out.update_with(4, &second, bad, None, |_| panic!("invalid resize"))
                .is_err()
        );
        assert!(out.presented_brush().is_some());
        assert!(out.recorded.is_some());
        params.size[0] = 80;
        assert!(
            out.update_with(4, &second, params, None, busy)
                .unwrap()
                .is_none()
        );
        assert!(out.recorded.is_none());
        assert!(out.presented_brush().is_none());
        assert!(
            out.update_with(4, &second, params, None, ok)
                .unwrap()
                .is_some()
        );
    }
}
