//! An independently clipped material window below the redirected Win32 dialog.
use super::material;
use crate::composition::{self, RoundedMask, host::HostBackdrop, materials};
use luciddesk_core::BackdropKind;
use std::ptr::{null, null_mut};
use windows::{
    UI::Composition::{
        CompositionBrush, CompositionMaskBrush, Compositor, Desktop::DesktopWindowTarget,
        SpriteVisual, Visual,
    },
    Win32::{
        Foundation::{E_FAIL, HWND as NativeHwnd},
        System::WinRT::Composition::ICompositorDesktopInterop,
    },
    core::{Interface, Result},
};
use windows_numerics::Vector2;
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Dwm::DwmExtendFrameIntoClientArea,
    UI::{Controls::MARGINS, Input::KeyboardAndMouse::EnableWindow, WindowsAndMessaging::*},
};

struct Window(HWND);

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

pub(super) struct Backdrop {
    _host: Option<HostBackdrop>,
    window: Window,
    compositor: Compositor,
    target: DesktopWindowTarget,
    visual: SpriteVisual,
    brush: CompositionBrush,
    masked: Option<CompositionMaskBrush>,
    mask: RoundedMask,
    position: Option<[i32; 4]>,
}

impl Backdrop {
    pub(super) fn requested(kind: BackdropKind) -> bool {
        composition::transient_backdrop_enabled() && matches!(
            kind,
            BackdropKind::Mica | BackdropKind::MicaAlt | BackdropKind::Acrylic
        )
    }

    pub(super) fn new(dialog: HWND, kind: BackdropKind, dark: bool) -> Result<Self> {
        if windows::UI::ViewManagement::UISettings::new()
            .and_then(|settings| settings.AdvancedEffectsEnabled())
            .is_ok_and(|enabled| !enabled)
        {
            return Err(E_FAIL.into());
        }
        let compositor = composition::compositor()?;
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
                windows_sys::w!("STATIC"),
                null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                GetWindow(dialog, GW_OWNER),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        if hwnd.is_null() {
            return Err(windows::core::Error::from_thread());
        }
        unsafe {
            EnableWindow(hwnd, 0);
        }
        let window = Window(hwnd);
        material::configure_frame(hwnd, dark);
        let wallpaper = if kind == BackdropKind::Acrylic {
            None
        } else {
            compositor
                .TryCreateBlurredWallpaperBackdropBrush()
                .and_then(|brush| brush.cast())
                .ok()
        };
        let (source, (luminosity, tint), host) = if let Some(wallpaper) = wallpaper {
            (
                wallpaper,
                materials::mica_palette(dark, kind == BackdropKind::MicaAlt),
                None,
            )
        } else {
            let host = HostBackdrop::enable(NativeHwnd(hwnd))?;
            (
                compositor.CreateHostBackdropBrush()?.cast()?,
                materials::acrylic_palette(dark),
                Some(host),
            )
        };
        let factory = materials::factory(&compositor)?;
        let brush = materials::brush(&compositor, &factory, &source, luminosity, tint)?;
        let desktop: ICompositorDesktopInterop = compositor.cast()?;
        let target = unsafe { desktop.CreateDesktopWindowTarget(NativeHwnd(hwnd), false)? };
        let root = compositor.CreateContainerVisual()?;
        let full = Vector2 { x: 1.0, y: 1.0 };
        root.SetRelativeSizeAdjustment(full)?;
        let visual = compositor.CreateSpriteVisual()?;
        visual.SetRelativeSizeAdjustment(full)?;
        visual.SetBrush(&brush)?;
        root.Children()?.InsertAtTop(&visual)?;
        target.SetRoot(&root)?;
        Ok(Self {
            _host: host,
            window,
            compositor,
            target,
            visual,
            brush,
            masked: None,
            mask: RoundedMask::default(),
            position: None,
        })
    }

    pub(super) fn hide(&mut self) {
        if self.position.take().is_some() {
            unsafe {
                ShowWindow(self.window.0, SW_HIDE);
            }
        }
    }

    pub(super) fn sync(&mut self, dialog: HWND, radius: f32) -> Result<()> {
        let mut rect = RECT::default();
        unsafe {
            if IsWindowVisible(dialog) == 0 || GetWindowRect(dialog, &raw mut rect) == 0 {
                self.hide();
                return Ok(());
            }
        }
        let width = (rect.right - rect.left).max(1);
        let height = (rect.bottom - rect.top).max(1);
        if self
            .mask
            .update(&self.compositor, width as u32, height as u32, radius)?
        {
            self.mask.apply_to_visual(
                &self.compositor,
                &self.visual,
                &mut self.masked,
                Some(&self.brush),
            )?;
        }
        let position = [rect.left, rect.top, width, height];
        if self.position == Some(position)
            && unsafe { GetWindow(dialog, GW_HWNDNEXT) } == self.window.0
        {
            return Ok(());
        }
        let flags = SWP_NOACTIVATE
            | SWP_NOOWNERZORDER
            | SWP_SHOWWINDOW
            | if self.position == Some(position) {
                SWP_NOMOVE | SWP_NOSIZE
            } else {
                0
            };
        if unsafe {
            SetWindowPos(
                self.window.0,
                dialog,
                rect.left,
                rect.top,
                width,
                height,
                flags,
            )
        } == 0
        {
            return Err(windows::core::Error::from_thread());
        }
        self.position = Some(position);
        Ok(())
    }
}

impl Drop for Backdrop {
    fn drop(&mut self) {
        let _ = self.target.SetRoot(None::<&Visual>);
    }
}

pub(super) fn redirect_foreground(hwnd: HWND, enabled: bool) -> bool {
    let width = if enabled { -1 } else { 0 };
    let margins = MARGINS {
        cxLeftWidth: width,
        cxRightWidth: width,
        cyTopHeight: width,
        cyBottomHeight: width,
    };
    unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) >= 0 }
}
