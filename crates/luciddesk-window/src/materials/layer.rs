//! Installs a single material or a fade on a background visual. Composition
//! callbacks use the same mask state as resize, hide and cancellation.
use windows::{
    UI::Composition::{
        CompositionBrush, CompositionEffectBrush, CompositionMaskBrush, Compositor, SpriteVisual,
        VisualCollection,
    },
    Win32::Foundation::E_INVALIDARG,
    core::{HSTRING, Interface, Result},
};

// A child of the background visual stays below the pane's content. Its parent
// owns a reference until we detach it, including cancellation and error paths.
pub(super) struct Overlay {
    children: VisualCollection,
    pub(super) layer: Layer,
}

impl Overlay {
    pub(super) fn attach(&self) -> Result<()> {
        self.children.InsertAtTop(&self.layer.visual)
    }

    pub(super) fn visual(&self) -> &SpriteVisual {
        &self.layer.visual
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        let _ = self.children.Remove(&self.layer.visual);
    }
}

pub(super) struct Layer {
    visual: SpriteVisual,
    compositor: Compositor,
    source: Option<CompositionBrush>,
    // Present only for downlevel graphs with an internal Mask parameter.
    opaque: Option<CompositionBrush>,
    rounded: Option<CompositionBrush>,
    wrapper: Option<CompositionMaskBrush>,
    pub(super) mask_failed: bool,
}

impl Layer {
    pub(super) fn new(
        compositor: &Compositor,
        visual: &SpriteVisual,
        opaque: Option<CompositionBrush>,
    ) -> Result<Self> {
        let initial: CompositionBrush = compositor.CreateColorBrush()?.cast()?;
        visual.SetBrush(&initial)?;
        Ok(Self {
            visual: visual.clone(),
            compositor: compositor.clone(),
            source: Some(initial),
            opaque,
            rounded: None,
            wrapper: None,
            mask_failed: false,
        })
    }

    pub(super) fn overlay(&self, brush: &CompositionBrush) -> Result<Overlay> {
        let visual = self.compositor.CreateSpriteVisual()?;
        visual.SetRelativeSizeAdjustment(windows_numerics::Vector2 { x: 1., y: 1. })?;
        let mut layer = Self::new(&self.compositor, &visual, self.opaque.clone())?;
        layer.rounded.clone_from(&self.rounded);
        layer.install(brush)?;
        if layer.mask_failed {
            return Err(E_INVALIDARG.into());
        }
        Ok(Overlay {
            children: self.visual.Children()?,
            layer,
        })
    }

    pub(super) fn mask_in_effect(&self) -> bool {
        self.opaque.is_some()
    }

    pub(super) fn fade_mask(&self) -> Option<CompositionBrush> {
        let opaque = self.opaque.as_ref()?;
        Some(
            self.rounded
                .as_ref()
                .filter(|_| !self.mask_failed)
                .unwrap_or(opaque)
                .clone(),
        )
    }

    /// Mask only the outer fade. Reset its inputs after it is installed so a
    /// failed replacement cannot strip the previous visual's rounded corners.
    pub(super) fn unmask_inputs(&self, from: &CompositionBrush, to: &CompositionBrush) {
        if let Some(opaque) = &self.opaque {
            for input in [from, to] {
                if let Ok(effect) = input.cast::<CompositionEffectBrush>() {
                    let _ = effect.SetSourceParameter(&HSTRING::from("Mask"), opaque);
                }
            }
        }
    }

    pub(super) fn install(&mut self, brush: &CompositionBrush) -> Result<()> {
        let rounded = self.rounded.as_ref().filter(|_| !self.mask_failed);
        if let Some(opaque) = &self.opaque
            && let Ok(effect) = brush.cast::<CompositionEffectBrush>()
        {
            let name = HSTRING::from("Mask");
            if let Some(mask) = rounded {
                if effect.SetSourceParameter(&name, mask).is_err() {
                    self.mask_failed = true;
                    effect.SetSourceParameter(&name, opaque)?;
                }
            } else {
                effect.SetSourceParameter(&name, opaque)?;
            }
            self.visual.SetBrush(brush)?;
            self.release_wrapper();
        } else if let Some(mask) = rounded {
            let wrapper = match &self.wrapper {
                Some(existing) => existing.clone(),
                None => self.compositor.CreateMaskBrush()?,
            };
            wrapper.SetMask(mask)?;
            wrapper.SetSource(brush)?;
            self.visual.SetBrush(&wrapper)?;
            self.wrapper = Some(wrapper);
        } else {
            self.visual.SetBrush(brush)?;
            self.release_wrapper();
        }
        self.source = Some(brush.clone());
        Ok(())
    }

    pub(super) fn apply_mask(&mut self, mask: Option<CompositionBrush>) -> Result<()> {
        self.rounded = mask;
        if let Some(source) = self.source.clone() {
            self.install(&source)?;
            if self.mask_failed && self.rounded.is_some() {
                return Err(E_INVALIDARG.into());
            }
        }
        Ok(())
    }

    fn release_wrapper(&mut self) {
        if let Some(wrapper) = self.wrapper.take() {
            let _ = wrapper.SetSource(None::<&CompositionBrush>);
            let _ = wrapper.SetMask(None::<&CompositionBrush>);
        }
    }

    pub(super) fn clear(&mut self) -> Result<()> {
        self.visual.SetBrush(None::<&CompositionBrush>)?;
        self.source = None;
        self.release_wrapper();
        Ok(())
    }
}
