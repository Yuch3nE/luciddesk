//! Thread-local composition resources, released before the dispatcher queue.
use std::{cell::RefCell, rc::Rc};
use windows::{
    System::DispatcherQueueController,
    UI::Composition::{CompositionBrush, Compositor},
    Win32::System::WinRT::{
        CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
        DispatcherQueueOptions,
    },
    core::{Interface, Result},
};

pub(super) struct Runtime {
    // Release effects before their compositor and dispatcher queue.
    pub(super) material_factory:
        RefCell<Option<windows::UI::Composition::CompositionEffectFactory>>,
    pub(super) transition_factory:
        RefCell<Option<windows::UI::Composition::CompositionEffectFactory>>,
    wallpaper_backdrop: RefCell<Option<CompositionBrush>>,
    pub(super) compositor: Compositor,
    _queue: DispatcherQueueController,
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
            let queue = unsafe {
                CreateDispatcherQueueController(DispatcherQueueOptions {
                    dwSize: u32::try_from(size_of::<DispatcherQueueOptions>()).unwrap(),
                    threadType: DQTYPE_THREAD_CURRENT,
                    apartmentType: DQTAT_COM_NONE,
                })?
            };
            let runtime = Rc::new(Runtime {
                compositor: Compositor::new()?,
                _queue: queue,
                material_factory: RefCell::new(None),
                transition_factory: RefCell::new(None),
                wallpaper_backdrop: RefCell::new(None),
            });
            *slot = Some(Rc::clone(&runtime));
            Ok(runtime)
        })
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
