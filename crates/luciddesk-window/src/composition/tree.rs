//! An HWND composition target with a material below optional swap-chain content.
use super::{GeometricClip, RevealClip, RoundedMask, material_resources};
use crate::materials::{MaterialResources, MaterialTransition};
use std::rc::Rc;
use windows::{
    UI::Composition::{
        CompositionBorderMode, CompositionBrush, CompositionMaskBrush, Compositor, ContainerVisual,
        Desktop::DesktopWindowTarget, SpriteVisual, Visual,
    },
    Win32::{
        Foundation::{E_INVALIDARG, HWND},
        Graphics::Dxgi::IDXGISwapChain1,
        System::WinRT::Composition::ICompositorDesktopInterop,
    },
    core::{Error, Interface, Result},
};
use windows_numerics::Vector2;

mod motion;

struct Content {
    visual: SpriteVisual,
    brush: CompositionBrush,
    mask: Option<CompositionMaskBrush>,
}

impl Content {
    fn clear_mask(&self) {
        if let Some(mask) = &self.mask {
            let _ = mask.SetSource(None::<&CompositionBrush>);
            let _ = mask.SetMask(None::<&CompositionBrush>);
        }
    }
}

/// A material target, optional foreground content and an overlay stack.
/// Keep this on the compositor thread and drop it before destroying the HWND.
pub struct VisualTree {
    target: DesktopWindowTarget,
    root: ContainerVisual,
    backdrop: SpriteVisual,
    transition: MaterialTransition,
    content: Option<Content>,
    rounded: Option<RoundedMask>,
    #[cfg(test)]
    fail_next_mask: bool,
    geometric: GeometricClip,
    reveal_clip: RevealClip,
    resources: Rc<MaterialResources>,
}

impl VisualTree {
    /// A topmost target draws over native child controls. Set `mask_in_effect`
    /// when the platform needs the mask inside an effect graph.
    ///
    /// # Errors
    /// Returns an error if the window cannot host the new composition target.
    pub fn new(
        hwnd: HWND,
        initial_opacity: f32,
        topmost: bool,
        mask_in_effect: bool,
    ) -> Result<Self> {
        let resources = material_resources()?;
        let compositor = resources.compositor();
        let interop: ICompositorDesktopInterop = compositor.cast()?;
        // The target layer determines whether native child controls appear
        // above or below the composition visuals.
        let target = unsafe { interop.CreateDesktopWindowTarget(hwnd, topmost)? };
        let root = compositor.CreateContainerVisual()?;
        root.SetOpacity(initial_opacity)?;
        root.SetBorderMode(CompositionBorderMode::Soft)?;
        root.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        let backdrop = compositor.CreateSpriteVisual()?;
        backdrop.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        let transition = MaterialTransition::new(Rc::clone(&resources), &backdrop, mask_in_effect)?;
        root.Children()?.InsertAtBottom(&backdrop)?;
        target.SetRoot(&root)?;
        Ok(Self {
            target,
            root,
            backdrop,
            transition,
            resources,
            content: None,
            rounded: Some(RoundedMask::default()),
            #[cfg(test)]
            fail_next_mask: false,
            geometric: GeometricClip::default(),
            reveal_clip: RevealClip::default(),
        })
    }

    #[must_use]
    pub fn resources(&self) -> &Rc<MaterialResources> {
        &self.resources
    }

    #[must_use]
    pub fn compositor(&self) -> &Compositor {
        self.resources.compositor()
    }

    #[must_use]
    pub fn transition(&self) -> &MaterialTransition {
        &self.transition
    }

    #[must_use]
    pub fn root(&self) -> &ContainerVisual {
        &self.root
    }

    #[must_use]
    pub fn backdrop(&self) -> &SpriteVisual {
        &self.backdrop
    }

    #[must_use]
    pub fn content(&self) -> Option<&SpriteVisual> {
        self.content.as_ref().map(|content| &content.visual)
    }

    /// # Errors
    /// Returns an error if the native target has closed.
    pub fn above_children(&self) -> Result<bool> {
        self.target.IsTopmost()
    }

    /// None means that the entire tree uses a geometric clip.
    #[must_use]
    pub fn rounded_mask(&self) -> Option<&RoundedMask> {
        self.rounded.as_ref()
    }

    /// Physical bounds of the currently active corner treatment.
    #[must_use]
    pub fn bounds(&self) -> Option<(u32, u32, f32)> {
        match &self.rounded {
            Some(mask) => mask.bounds(),
            None => self.geometric.bounds(),
        }
    }

    /// Round the material and content. If an effect rejects its mask, switch
    /// the whole tree to a geometric clip, preserving the reveal animation.
    ///
    /// # Errors
    /// Returns an error only when the fallback itself fails.
    pub fn round_corners(
        &mut self,
        width: u32,
        height: u32,
        radius: f32,
        on_fallback: impl FnOnce(Error),
    ) -> Result<()> {
        if let Some(mask) = &mut self.rounded {
            let failed = self.transition.mask_failed();
            #[cfg(test)]
            let failed = failed || std::mem::take(&mut self.fail_next_mask);
            let result = if failed {
                Err(E_INVALIDARG.into())
            } else {
                Self::apply_mask(
                    mask,
                    self.resources.compositor(),
                    &self.transition,
                    self.content.as_mut(),
                    [width, height],
                    radius,
                )
            };
            match result {
                Ok(()) => return Ok(()),
                Err(error) => on_fallback(error),
            }
            self.use_geometric_clip()?;
        }
        self.geometric.apply(
            self.resources.compositor(),
            &self.root,
            width,
            height,
            radius,
        )
    }

    fn apply_mask(
        mask: &mut RoundedMask,
        compositor: &Compositor,
        transition: &MaterialTransition,
        content: Option<&mut Content>,
        [width, height]: [u32; 2],
        radius: f32,
    ) -> Result<()> {
        if !mask.update(compositor, width, height, radius)? {
            return Ok(());
        }
        transition.apply_mask(mask.mask_brush())?;
        if let Some(content) = content {
            mask.apply_to_visual(
                compositor,
                &content.visual,
                &mut content.mask,
                Some(&content.brush),
            )?;
            if !mask.active() {
                content.mask = None;
            }
        }
        Ok(())
    }

    /// Use a root clip on hosts that cannot compose per-layer masks. The next
    /// `round_corners` call sets the geometric bounds, even during a reveal.
    ///
    /// # Errors
    /// Returns an error if an active root reveal cannot be removed.
    pub fn use_geometric_clip(&mut self) -> Result<()> {
        let Some(mut rounded) = self.rounded.take() else {
            return Ok(());
        };
        rounded.detach();
        let _ = self.transition.apply_mask(None);
        if let Some(content) = &mut self.content {
            content.clear_mask();
            content.mask = None;
            let _ = content.visual.SetBrush(&content.brush);
        }
        self.reveal_clip.clear(&self.root)
    }

    /// Inset only the backdrop, leaving the content's outer silhouette intact.
    ///
    /// # Errors
    /// Returns an error if the compositor cannot apply the inset clip.
    #[expect(
        clippy::cast_precision_loss,
        reason = "Composition uses f32 for physical window coordinates"
    )]
    pub fn inset_backdrop(&self, width: u32, height: u32, inset: f32, radius: f32) -> Result<()> {
        let compositor = self.compositor();
        let inner = compositor.CreateRoundedRectangleGeometry()?;
        inner.SetOffset(Vector2 { x: inset, y: inset })?;
        inner.SetSize(Vector2 {
            x: (width as f32 - 2.0 * inset).max(0.0),
            y: (height as f32 - 2.0 * inset).max(0.0),
        })?;
        inner.SetCornerRadius(Vector2 {
            x: radius,
            y: radius,
        })?;
        self.backdrop
            .SetClip(&compositor.CreateGeometricClipWithGeometry(&inner)?)
    }

    /// Clip to the same physical rows as the foreground painter.
    ///
    /// # Errors
    /// Returns an error if the reveal clip cannot be updated.
    #[expect(
        clippy::cast_precision_loss,
        reason = "Composition uses f32 for physical window coordinates"
    )]
    pub fn reveal(&mut self, width: u32, height: u32, band: &std::ops::Range<i32>) -> Result<()> {
        // With geometric corners the root already has a clip. The painter clips the
        // content, so apply the same band to the backdrop without replacing the corners.
        let visual = if self.rounded.is_some() {
            &self.root
        } else {
            &self.backdrop.cast::<ContainerVisual>()?
        };
        if band.start == 0 && u32::try_from(band.end) == Ok(height) {
            return self.reveal_clip.clear(visual);
        }
        self.reveal_clip.apply(
            self.resources.compositor(),
            visual,
            width as f32,
            band.start as f32,
            band.len() as f32,
        )
    }

    fn swap_brush(&self, swap: &IDXGISwapChain1) -> Result<CompositionBrush> {
        use windows::UI::Composition::CompositionStretch;
        use windows::Win32::System::WinRT::Composition::ICompositorInterop;
        let compositor = self.compositor();
        let interop: ICompositorInterop = compositor.cast()?;
        let surface = unsafe { interop.CreateCompositionSurfaceForSwapChain(swap)? };
        let surface_brush = compositor.CreateSurfaceBrushWithSurface(&surface)?;
        // The window can resize before the next frame arrives. Keep the previous
        // buffer at its original pixel size and client origin until it is replaced.
        surface_brush.SetStretch(CompositionStretch::None)?;
        surface_brush.SetHorizontalAlignmentRatio(0.0)?;
        surface_brush.SetVerticalAlignmentRatio(0.0)?;
        surface_brush.cast()
    }

    fn swap_visual(&self, swap: &IDXGISwapChain1) -> Result<Content> {
        let brush = self.swap_brush(swap)?;
        let visual = self.compositor().CreateSpriteVisual()?;
        visual.SetRelativeSizeAdjustment(Vector2 { x: 1., y: 1. })?;
        let mut mask = None;
        if let Some(rounded) = &self.rounded {
            rounded.apply_to_visual(self.compositor(), &visual, &mut mask, Some(&brush))?;
        } else {
            visual.SetBrush(&brush)?;
        }
        Ok(Content {
            visual,
            brush,
            mask,
        })
    }

    /// Bind the foreground swap chain once. Its native size and origin stay
    /// fixed while the window resizes ahead of the next presented frame.
    ///
    /// # Errors
    /// Returns an error on a second attachment or a failed composition call.
    pub fn attach_content(&mut self, swap: &IDXGISwapChain1) -> Result<()> {
        if self.content.is_some() {
            return Err(E_INVALIDARG.into());
        }
        let content = self.swap_visual(swap)?;
        self.root.Children()?.InsertAtTop(&content.visual)?;
        self.content = Some(content);
        Ok(())
    }

    /// Add an initially transparent overlay with the current corner mask.
    /// Recreate the overlay when the size or corner radius changes.
    ///
    /// # Errors
    /// Returns an error if the swap surface cannot be attached.
    pub fn add_overlay(&self, swap: &IDXGISwapChain1) -> Result<SpriteVisual> {
        let overlay = self.swap_visual(swap)?;
        overlay.visual.SetOpacity(0.)?;
        self.root.Children()?.InsertAtTop(&overlay.visual)?;
        Ok(overlay.visual)
    }

    /// # Errors
    /// Returns a composition error for a visual outside this tree.
    pub fn remove_overlay(&self, visual: &SpriteVisual) -> Result<()> {
        self.root.Children()?.Remove(visual)
    }

    /// # Errors
    /// Returns an error if the compositor cannot schedule a commit.
    pub fn commit_ready(&self) -> Result<Box<dyn Fn() -> bool>> {
        super::commit_ready(self.compositor())
    }

    /// Disconnect surfaces before the host releases or replaces its graphics device.
    ///
    /// # Errors
    /// Returns the first failure while detaching or requesting a commit.
    pub fn detach(&self) -> Result<()> {
        if let Some(content) = &self.content {
            content.clear_mask();
            content.visual.SetBrush(None::<&CompositionBrush>)?;
        }
        self.transition.clear()?;
        self.transition.apply_mask(None)?;
        self.target.SetRoot(None::<&Visual>)?;
        self.compositor().RequestCommitAsync()?;
        Ok(())
    }
}

impl Drop for VisualTree {
    fn drop(&mut self) {
        let _ = self.target.SetRoot(None::<&Visual>);
        let _ = self.transition.clear();
        if let Some(rounded) = &mut self.rounded {
            rounded.detach();
        }
    }
}

#[cfg(test)]
mod tests;
