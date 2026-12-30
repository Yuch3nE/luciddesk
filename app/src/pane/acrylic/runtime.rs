//! Thread-local composition effect factories and wallpaper brush backed by the shared compositor.
use std::{cell::RefCell, rc::Rc};
use windows::{
    UI::Composition::{CompositionBrush, Compositor},
    core::{Interface, Result},
};

pub(super) struct Runtime {
    pub(super) power: Option<super::power::Monitor>,
    // Release effects before their compositor and dispatcher queue.
    pub(super) glass: super::glass::Cache,
    pub(super) material_factory:
        RefCell<Option<windows::UI::Composition::CompositionEffectFactory>>,
    pub(super) masked_material_factory:
        RefCell<Option<windows::UI::Composition::CompositionEffectFactory>>,
    pub(super) transition_factory:
        RefCell<Option<windows::UI::Composition::CompositionEffectFactory>>,
    pub(super) masked_transition_factory:
        RefCell<Option<windows::UI::Composition::CompositionEffectFactory>>,
    opaque_mask: RefCell<Option<CompositionBrush>>,
    wallpaper_backdrop: RefCell<Option<CompositionBrush>>,
    pub(super) compositor: Compositor,
}

thread_local! {
    static RUNTIME: RefCell<Option<Rc<Runtime>>> = const { RefCell::new(None) };
}

pub(super) fn clear_thread_cache() {
    let runtime = RUNTIME.with(|slot| slot.borrow_mut().take());
    drop(runtime);
}

impl Runtime {
    pub(super) fn shared() -> Result<Rc<Self>> {
        RUNTIME.with(|slot| -> Result<Rc<Runtime>> {
            let mut slot = slot.borrow_mut();
            if let Some(runtime) = slot.as_ref() {
                return Ok(Rc::clone(runtime));
            }
            let runtime = Rc::new(Runtime {
                compositor: luciddesk_window::composition::compositor()?,
                power: super::power::Monitor::for_current_renderer(),
                glass: super::glass::Cache::default(),
                material_factory: RefCell::new(None),
                masked_material_factory: RefCell::new(None),
                transition_factory: RefCell::new(None),
                masked_transition_factory: RefCell::new(None),
                opaque_mask: RefCell::new(None),
                wallpaper_backdrop: RefCell::new(None),
            });
            *slot = Some(Rc::clone(&runtime));
            Ok(runtime)
        })
    }

    pub(super) fn opaque_mask(&self) -> Result<CompositionBrush> {
        let mut cached = self.opaque_mask.borrow_mut();
        if let Some(brush) = cached.as_ref() {
            return Ok(brush.clone());
        }
        let brush: CompositionBrush = self
            .compositor
            .CreateColorBrushWithColor(windows::UI::Color {
                A: 255,
                R: 255,
                G: 255,
                B: 255,
            })?
            .cast()?;
        *cached = Some(brush.clone());
        Ok(brush)
    }

    pub(super) fn wallpaper_backdrop(&self) -> Result<CompositionBrush> {
        let mut cached = self.wallpaper_backdrop.borrow_mut();
        if let Some(brush) = cached.as_ref() {
            return Ok(brush.clone());
        }
        let brush: CompositionBrush = self.compositor.TryCreateBlurredWallpaperBackdropBrush()?.cast()?;
        *cached = Some(brush.clone());
        Ok(brush)
    }
}
