//! An independently clipped material window below the redirected Win32 dialog.
use super::material;
use luciddesk_core::BackdropKind;
use luciddesk_window::composition::{self, RoundedMask, host::HostBackdrop, materials};
use std::ptr::{null, null_mut};
use windows::{
    Foundation::PropertyValue,
    UI::Composition::{
        CompositionBrush, CompositionEffectSourceParameter, CompositionMaskBrush, Compositor,
        ContainerVisual, Desktop::DesktopWindowTarget, SpriteVisual, Visual,
    },
    Win32::{
        Foundation::{E_FAIL, HWND as NativeHwnd},
        Graphics::Direct2D::CLSID_D2D1Composite,
        System::WinRT::Composition::ICompositorDesktopInterop,
    },
    core::{GUID, HSTRING, Interface, Result},
};

const CLSID_D2D1_SATURATION: GUID = GUID::from_u128(0x5cb2_d9cf_327d_459f_a0ce_40c0_b208_6bf7);

fn liquid_glass_brush(
    compositor: &Compositor,
    backdrop: &CompositionBrush,
    dark: bool,
) -> Result<CompositionBrush> {
    let source =
        |name: &str| CompositionEffectSourceParameter::Create(&HSTRING::from(name))?.cast();
    let vibrant = materials::graph(
        HSTRING::new(),
        CLSID_D2D1_SATURATION,
        vec![PropertyValue::CreateSingle(1.55)?.cast()?],
        vec![source("Backdrop")?],
    )?;
    let veiled = materials::graph(
        HSTRING::new(),
        CLSID_D2D1Composite,
        vec![PropertyValue::CreateUInt32(0)?.cast()?],
        vec![vibrant.cast()?, source("Veil")?],
    )?;
    let factory = compositor.CreateEffectFactory(&veiled)?;
    let brush = factory.CreateBrush()?;
    let veil = compositor.CreateColorBrushWithColor(materials::window_glass_veil(dark))?;
    brush.SetSourceParameter(&HSTRING::from("Backdrop"), backdrop)?;
    brush.SetSourceParameter(&HSTRING::from("Veil"), &veil)?;
    brush.cast()
}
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
    root: ContainerVisual,
    visual: SpriteVisual,
    brush: CompositionBrush,
    masked: Option<CompositionMaskBrush>,
    mask: RoundedMask,
    position: Option<[i32; 4]>,
    opacity: u8,
}

impl Backdrop {
    pub(super) fn requested(kind: BackdropKind) -> bool {
        composition::transient_backdrop_enabled()
            && matches!(
                kind,
                BackdropKind::Mica
                    | BackdropKind::MicaAlt
                    | BackdropKind::Acrylic
                    | BackdropKind::LiquidGlass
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
        let (brush, host) = if kind == BackdropKind::LiquidGlass {
            let host = HostBackdrop::enable(NativeHwnd(hwnd))?;
            let source: CompositionBrush = compositor.CreateHostBackdropBrush()?.cast()?;
            let brush = liquid_glass_brush(&compositor, &source, dark).or_else(|_| {
                let factory = materials::factory(&compositor)?;
                let (luminosity, tint) = materials::acrylic_palette(dark);
                materials::brush(&compositor, &factory, &source, luminosity, tint)
            })?;
            (brush, Some(host))
        } else {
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
            (brush, host)
        };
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
        })
    }

    pub(super) fn set_opacity(&mut self, opacity: u8) -> Result<()> {
        if self.opacity != opacity {
            self.root.SetOpacity(f32::from(opacity) / 255.0)?;
            self.opacity = opacity;
        }
        Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::{Dwm::DwmFlush, Gdi::*};

    #[test]
    #[ignore = "Samples native window alpha over a live Composition backdrop"]
    fn native_dialog_fades_in_place_above_live_backdrop() {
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
                40,
                40,
                360,
                240,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            assert!(!white.is_null());
            let dlg = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                windows_sys::w!("STATIC"),
                null(),
                WS_POPUP,
                40,
                40,
                120,
                80,
                white,
                null_mut(),
                null_mut(),
                null(),
            );
            assert!(!dlg.is_null());
            material::configure_frame(dlg, true);
            assert!(redirect_foreground(dlg, true));
            let mut backdrop = Backdrop::new(dlg, BackdropKind::Acrylic, true).unwrap();
            // A modal dialog starts at its owner's origin and moves to the center
            // during layout, while its backdrop is still a hidden 1x1 window.
            SetWindowPos(
                dlg,
                null_mut(),
                160,
                120,
                120,
                80,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let style = GetWindowLongW(dlg, GWL_EXSTYLE) as u32;
            SetWindowLongW(dlg, GWL_EXSTYLE, (style | WS_EX_LAYERED) as i32);
            assert_ne!(SetLayeredWindowAttributes(dlg, 0, 0, LWA_ALPHA), 0);
            ShowWindow(dlg, SW_SHOWNOACTIVATE);
            pump();
            let dc_w = GetDC(white);
            let brush_w = CreateSolidBrush(0x00ff_ffff);
            FillRect(
                dc_w,
                &RECT {
                    left: 0,
                    top: 0,
                    right: 360,
                    bottom: 240,
                },
                brush_w,
            );
            DeleteObject(brush_w);
            ReleaseDC(white, dc_w);
            // Paint left half transparent [0,0,0,0], right half opaque bright green [0,255,0,255].
            let dc = GetDC(dlg);
            let renderer =
                super::super::render::Renderer::new(super::super::wide("Segoe UI")).unwrap();
            let palette = crate::control_style::Palette::for_theme(true);
            let rect = RECT {
                left: 0,
                top: 0,
                right: 120,
                bottom: 80,
            };
            renderer
                .draw(dc, rect, 1.0, &palette, [0.0; 4], &|canvas, local| {
                    canvas.background(RECT { left: 60, ..local }, [0.0, 1.0, 0.0, 1.0]);
                })
                .unwrap();
            ReleaseDC(dlg, dc);
            backdrop.sync(dlg, 8.0).unwrap();
            assert_eq!(backdrop.position, Some([160, 120, 120, 80]));
            assert_ne!(SetLayeredWindowAttributes(dlg, 0, 255, LWA_ALPHA), 0);
            backdrop.set_opacity(255).unwrap();
            for _ in 0..8 {
                pump();
                let _ = DwmFlush();
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let screen = GetDC(null_mut());
            let left_px = GetPixel(screen, 185, 160);
            let right_px = GetPixel(screen, 245, 160);
            backdrop.set_opacity(128).unwrap();
            assert_ne!(SetLayeredWindowAttributes(dlg, 0, 128, LWA_ALPHA), 0);
            for _ in 0..8 {
                pump();
                let _ = DwmFlush();
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let left_mid = GetPixel(screen, 185, 160);
            let right_mid = GetPixel(screen, 245, 160);
            // The foreground must not appear a second owner-relative offset away.
            let displaced = GetPixel(screen, 245 + 120, 160 + 80);
            ReleaseDC(null_mut(), screen);
            eprintln!(
                "direct: left255={left_px:#08x} left128={left_mid:#08x} right255={right_px:#08x} right128={right_mid:#08x}"
            );
            drop(backdrop);
            DestroyWindow(dlg);
            DestroyWindow(white);
            windows_sys::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(prior_dpi);
            assert_eq!(displaced, 0x00ff_ffff);
            // Right half must show green foreground above dark acrylic!
            let [r, g, b, _] = right_px.to_le_bytes();
            assert!(
                g > 200 && r < 50 && b < 50,
                "expected green foreground above backdrop, got {right_px:#08x}"
            );
            // Left half must NOT be green or pure white; it should be dark acrylic over white!
            let [lr, lg, lb, _] = left_px.to_le_bytes();
            assert!(
                lg < 160 && lr < 160 && lb < 160,
                "expected dark acrylic on transparent half, got {left_px:#08x}"
            );
            // At opacity=128, green should be blended with the white background (so r & b increase)!
            let [mr, mg, mb, _] = right_mid.to_le_bytes();
            assert!(
                mr > 60 && mb > 60 && mg > 150,
                "expected translucent green at opacity=128, got {right_mid:#08x}"
            );
        }
    }
}
