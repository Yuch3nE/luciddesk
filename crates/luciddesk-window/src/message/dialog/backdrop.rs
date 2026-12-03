//! An independently clipped material window below the redirected Win32 dialog.
use super::material;
use crate::composition::{self, RoundedMask, host::HostBackdrop, materials};
use luciddesk_core::BackdropKind;
use std::ptr::{null, null_mut};
use windows::{
    UI::Composition::{
        CompositionBrush, CompositionMaskBrush, Compositor, ContainerVisual,
        Desktop::DesktopWindowTarget, SpriteVisual, Visual,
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
    Graphics::Dwm::{DWMWA_CLOAK, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute},
    UI::{Controls::MARGINS, Input::KeyboardAndMouse::EnableWindow, WindowsAndMessaging::*},
};

const DWM_TNP_RECTDESTINATION: u32 = 0x0000_0001;
const DWM_TNP_OPACITY: u32 = 0x0000_0004;
const DWM_TNP_VISIBLE: u32 = 0x0000_0008;
const DWM_TNP_SOURCECLIENTAREAONLY: u32 = 0x0000_0010;

#[repr(C, packed(1))]
struct DwmThumbnailProperties {
    flags: u32,
    destination: RECT,
    source: RECT,
    opacity: u8,
    visible: i32,
    source_client_area_only: i32,
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmRegisterThumbnail(dest: HWND, src: HWND, thumb: *mut isize) -> i32;
    fn DwmUnregisterThumbnail(thumb: isize) -> i32;
    fn DwmUpdateThumbnailProperties(thumb: isize, props: *const DwmThumbnailProperties) -> i32;
}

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
    root: ContainerVisual,
    visual: SpriteVisual,
    brush: CompositionBrush,
    masked: Option<CompositionMaskBrush>,
    mask: RoundedMask,
    position: Option<[i32; 4]>,
    opacity: u8,
    thumbnail: Option<isize>,
    cloaked: Option<HWND>,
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
            root,
            visual,
            brush,
            masked: None,
            mask: RoundedMask::default(),
            position: None,
            opacity: 255,
            thumbnail: None,
            cloaked: None,
        })
    }

    pub(super) fn set_opacity(&mut self, opacity: u8) -> Result<()> {
        if self.opacity != opacity {
            self.root.SetOpacity(f32::from(opacity) / 255.0)?;
            self.opacity = opacity;
        }
        if let Some(thumb) = self.thumbnail
            && let Some([_, _, width, height]) = self.position
        {
            update_thumbnail(thumb, width, height, opacity);
        }
        Ok(())
    }

    pub(super) fn attach_fade_proxy(&mut self, dialog: HWND, opacity: u8) -> bool {
        if self.thumbnail.is_some() {
            return self.set_opacity(opacity).is_ok();
        }
        let mut thumb = 0isize;
        if unsafe { DwmRegisterThumbnail(self.window.0, dialog, &raw mut thumb) } < 0 || thumb == 0 {
            return false;
        }
        if let Some([_, _, width, height]) = self.position
            && !update_thumbnail(thumb, width, height, opacity)
        {
            unsafe {
                DwmUnregisterThumbnail(thumb);
            }
            return false;
        }
        if !cloak_window(dialog, true) {
            unsafe {
                DwmUnregisterThumbnail(thumb);
            }
            return false;
        }
        self.thumbnail = Some(thumb);
        self.cloaked = Some(dialog);
        let _ = self.set_opacity(opacity);
        true
    }

    pub(super) fn detach_fade_proxy(&mut self) {
        let _ = self.set_opacity(255);
        if let Some(dialog) = self.cloaked.take() {
            cloak_window(dialog, false);
        }
        if let Some(thumb) = self.thumbnail.take() {
            unsafe {
                DwmUnregisterThumbnail(thumb);
            }
        }
    }

    pub(super) fn has_fade_proxy(&self) -> bool {
        self.thumbnail.is_some()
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
        if let Some(thumb) = self.thumbnail {
            update_thumbnail(thumb, width, height, self.opacity);
        }
        Ok(())
    }
}

impl Drop for Backdrop {
    fn drop(&mut self) {
        self.detach_fade_proxy();
        let _ = self.target.SetRoot(None::<&Visual>);
    }
}

fn cloak_window(hwnd: HWND, hidden: bool) -> bool {
    let value = i32::from(hidden);
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_CLOAK as u32,
            (&raw const value).cast(),
            size_of::<i32>() as u32,
        ) >= 0
    }
}

fn update_thumbnail(thumb: isize, width: i32, height: i32, opacity: u8) -> bool {
    let props = DwmThumbnailProperties {
        flags: DWM_TNP_RECTDESTINATION
            | DWM_TNP_OPACITY
            | DWM_TNP_VISIBLE
            | DWM_TNP_SOURCECLIENTAREAONLY,
        destination: RECT {
            left: 0,
            top: 0,
            right: width.max(1),
            bottom: height.max(1),
        },
        source: RECT::default(),
        opacity,
        visible: 1,
        source_client_area_only: 1,
    };
    unsafe { DwmUpdateThumbnailProperties(thumb, &raw const props) >= 0 }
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

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::{Dwm::DwmFlush, Gdi::*};

    #[test]
    fn dwm_thumbnail_properties_matches_win32_packed_layout() {
        assert_eq!(size_of::<DwmThumbnailProperties>(), 45);
    }

    #[test]
    #[ignore = "Verifies live DWM thumbnail Z-order and alpha over Composition backdrop"]
    fn cloaked_dialog_thumbnail_composites_above_live_backdrop() {
        let _apartment = composition::ComApartment::enter();
        unsafe {
            let prior_dpi = windows_sys::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(
                windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            );
            let pump = || {
                let mut msg = MSG::default();
                while PeekMessageW(&raw mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&raw const msg);
                    DispatchMessageW(&raw const msg);
                }
            };
            let white = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                windows_sys::w!("STATIC"),
                null(),
                WS_POPUP | WS_VISIBLE,
                40, 40, 200, 140,
                null_mut(), null_mut(), null_mut(), null(),
            );
            assert!(!white.is_null());
            let dlg = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                windows_sys::w!("STATIC"),
                null(),
                WS_POPUP,
                60, 60, 120, 80,
                null_mut(), null_mut(), null_mut(), null(),
            );
            assert!(!dlg.is_null());
            material::configure_frame(dlg, true);
            assert!(redirect_foreground(dlg, true));
            let mut backdrop = Backdrop::new(dlg, BackdropKind::Acrylic, true).unwrap();
            ShowWindow(dlg, SW_SHOWNOACTIVATE);
            SetWindowPos(dlg, HWND_TOPMOST, 60, 60, 120, 80, SWP_NOACTIVATE);
            pump();
            let dc_w = GetDC(white);
            let brush_w = CreateSolidBrush(0x00ff_ffff);
            FillRect(dc_w, &RECT { left: 0, top: 0, right: 200, bottom: 140 }, brush_w);
            DeleteObject(brush_w);
            ReleaseDC(white, dc_w);
            // Paint left half transparent [0,0,0,0], right half opaque bright green [0,255,0,255].
            let dc = GetDC(dlg);
            assert!(material::fill_surface(dc, RECT { left: 0, top: 0, right: 60, bottom: 80 }, [0.0; 4]));
            assert!(material::fill_surface(dc, RECT { left: 60, top: 0, right: 120, bottom: 80 }, [0.0, 1.0, 0.0, 1.0]));
            ReleaseDC(dlg, dc);
            backdrop.sync(dlg, 8.0).unwrap();
            let _ = SetWindowPos(backdrop.window.0, HWND_TOPMOST, 60, 60, 120, 80, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            assert!(backdrop.attach_fade_proxy(dlg, 255));
            for _ in 0..8 {
                pump();
                let _ = DwmFlush();
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let screen = GetDC(null_mut());
            let left_px = GetPixel(screen, 85, 100);
            let right_px = GetPixel(screen, 145, 100);
            backdrop.set_opacity(128).unwrap();
            for _ in 0..8 {
                pump();
                let _ = DwmFlush();
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let left_mid = GetPixel(screen, 85, 100);
            let right_mid = GetPixel(screen, 145, 100);
            ReleaseDC(null_mut(), screen);
            eprintln!("direct: left255={left_px:#08x} left128={left_mid:#08x} right255={right_px:#08x} right128={right_mid:#08x}");
            backdrop.detach_fade_proxy();
            drop(backdrop);
            DestroyWindow(dlg);
            DestroyWindow(white);
            windows_sys::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(prior_dpi);
            // Right half must show green foreground above dark acrylic!
            let [r, g, b, _] = right_px.to_le_bytes();
            assert!(g > 200 && r < 50 && b < 50, "expected green foreground above backdrop, got {right_px:#08x}");
            // Left half must NOT be green or pure white; it should be dark acrylic over white!
            let [lr, lg, lb, _] = left_px.to_le_bytes();
            assert!(lg < 160 && lr < 160 && lb < 160, "expected dark acrylic on transparent half, got {left_px:#08x}");
            // At opacity=128, green should be blended with the white background (so r & b increase)!
            let [mr, mg, mb, _] = right_mid.to_le_bytes();
            assert!(mr > 60 && mb > 60 && mg > 150, "expected translucent green at opacity=128, got {right_mid:#08x}");
        }
    }
}
