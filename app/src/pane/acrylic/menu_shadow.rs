//! File menu shadow. The transparent host extends past the visual edges
//! without enlarging the menu's input or layout bounds.
use super::Acrylic;
use crate::window_visibility::HiddenWindow;
use luciddesk_window::composition::RevealClip;
use windows::UI::Composition::{
    ContainerVisual, Desktop::DesktopWindowTarget, ScalarKeyFrameAnimation,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::core::{Error, HSTRING, Interface, Result};
use windows_numerics::{Vector2, Vector3};
use windows_sys::Win32::{Foundation::RECT, UI::WindowsAndMessaging::*};

// The lower edge has a longer falloff than the sides. These margins
// include the faint tail of the blur, rounded outward at fractional DPI.
#[derive(Clone, Copy)]
struct Padding {
    side: i32,
    top: i32,
    bottom: i32,
}

impl Padding {
    fn at_scale(scale: f32) -> Self {
        Self {
            side: (13.0 * scale).ceil() as i32,
            top: (4.0 * scale).ceil() as i32,
            bottom: (22.0 * scale).ceil() as i32,
        }
    }

    fn reveal(self, height: i32, from_y: i32) -> (i32, i32) {
        if from_y < 0 {
            (self.top, height + self.bottom)
        } else {
            (0, height + self.top)
        }
    }
}

pub(super) struct MenuShadow {
    viewport: ContainerVisual,
    motion: ContainerVisual,
    clip: RevealClip,
    _target: DesktopWindowTarget,
    _window: HiddenWindow,
}

impl MenuShadow {
    pub(super) fn opacity(&self, opacity: f32) -> Result<()> {
        self.viewport.SetOpacity(opacity)
    }

    pub(super) fn settle(&mut self) -> Result<()> {
        self.motion.StopAnimation(&HSTRING::from("Offset.Y"))?;
        self.motion.SetOffset(Vector3::default())?;
        self.clip.clear(&self.viewport)
    }
}

impl Acrylic {
    pub(super) fn create_menu_shadow(
        &self,
        slide: Option<(i32, &ScalarKeyFrameAnimation)>,
    ) -> Result<MenuShadow> {
        let mut area = RECT::default();
        if unsafe { GetWindowRect(self.hwnd.0, &raw mut area) } == 0 {
            return Err(Error::from_thread());
        }
        let scale = crate::pane::window::common::scale(self.hwnd.0);
        let pad = Padding::at_scale(scale);
        let width = area.right - area.left;
        let height = area.bottom - area.top;
        let host_width = width + 2 * pad.side;
        let host_height = height + pad.top + pad.bottom;
        let window = HiddenWindow::create(
            "",
            (host_width, host_height),
            WS_POPUP,
            WS_EX_NOACTIVATE
                | WS_EX_TOOLWINDOW
                | WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_TOPMOST,
            unsafe { GetWindow(self.hwnd.0, GW_OWNER) },
            |_, msg, _, _| match msg {
                WM_NCHITTEST => Some(HTTRANSPARENT as isize),
                WM_MOUSEACTIVATE => Some(MA_NOACTIVATE as isize),
                WM_ERASEBKGND | WM_NCCALCSIZE => Some(0),
                _ => None,
            },
        )
        .map_err(|_| Error::from_thread())?;
        // HTTRANSPARENT alone only passes hits to windows on our thread.
        // A transparent layered window also lets Explorer receive the original
        // press through the shadow. Composition owns the visual opacity.
        if unsafe { SetLayeredWindowAttributes(window.hwnd(), 0, 255, LWA_ALPHA) } == 0 {
            return Err(Error::from_thread());
        }
        let compositor = &self.runtime.compositor;
        let interop: ICompositorDesktopInterop = compositor.cast()?;
        let target = unsafe { interop.CreateDesktopWindowTarget(HWND(window.hwnd()), true)? };
        // Keep the stationary edge clipped until the last frame, even if
        // the submenu is forced to slide upward near the bottom of the screen.
        let viewport = compositor.CreateContainerVisual()?;
        let mut clip = RevealClip::default();
        if let Some((from_y, _)) = slide {
            let (top, extent) = pad.reveal(height, from_y);
            clip.apply(
                compositor,
                &viewport,
                host_width as f32,
                top as f32,
                extent as f32,
            )?;
        }
        let motion = compositor.CreateContainerVisual()?;
        let caster = compositor.CreateSpriteVisual()?;
        // Inset the caster independently of the menu mask. The silhouette
        // starts 15 DIPs below the top and ends 7 DIPs past the bottom.
        let inset = 1.5 * scale;
        caster.SetSize(Vector2 {
            x: (width as f32 - 2.0 * inset).max(1.0),
            y: (height as f32 - 8.0 * scale).max(1.0),
        })?;
        caster.SetOffset(Vector3 {
            x: pad.side as f32 + inset,
            y: pad.top as f32 + 15.0 * scale,
            z: 0.0,
        })?;
        let shadow = compositor.CreateDropShadow()?;
        shadow.SetBlurRadius(17.0 * scale)?;
        shadow.SetOpacity(0.255)?;
        if let Some(mask) = self.rounded_mask.mask_brush() {
            shadow.SetMask(&mask)?;
        }
        caster.SetShadow(&shadow)?;
        motion.Children()?.InsertAtBottom(&caster)?;
        viewport.Children()?.InsertAtBottom(&motion)?;
        target.SetRoot(&viewport)?;
        if let Some((_, animation)) = slide {
            motion.StartAnimation(&HSTRING::from("Offset.Y"), animation)?;
        }
        let shown = unsafe {
            SetWindowPos(
                window.hwnd(),
                self.hwnd.0,
                area.left - pad.side,
                area.top - pad.top,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
            )
        };
        if shown == 0 {
            return Err(Error::from_thread());
        }
        Ok(MenuShadow {
            viewport,
            motion,
            clip,
            _target: target,
            _window: window,
        })
    }

    #[cfg(test)]
    pub(in crate::pane) fn menu_shadow_opacity(&self) -> Option<f32> {
        self.menu_shadow.as_ref()?.viewport.Opacity().ok()
    }

    #[cfg(test)]
    pub(in crate::pane) fn menu_shadow_window(
        &self,
    ) -> Option<windows_sys::Win32::Foundation::HWND> {
        self.menu_shadow
            .as_ref()
            .map(|shadow| shadow._window.hwnd())
    }
}

#[cfg(test)]
mod tests {
    use super::Padding;

    #[test]
    fn shadow_padding_rounds_outward_at_fractional_dpi() {
        for (scale, expected) in [
            (1.0, (13, 4, 22)),
            (1.25, (17, 5, 28)),
            (1.5, (20, 6, 33)),
            (1.75, (23, 7, 39)),
            (2.0, (26, 8, 44)),
        ] {
            let pad = Padding::at_scale(scale);
            assert_eq!((pad.side, pad.top, pad.bottom), expected);
        }
    }

    #[test]
    fn shadow_reveal_preserves_the_moving_edges_full_padding() {
        let pad = Padding::at_scale(1.5);
        for height in [54, 525] {
            let distance = (height + 1) / 2;
            let (top, extent) = pad.reveal(height, -distance);
            assert_eq!(top, pad.top);
            assert_eq!(top + extent, pad.top + height + pad.bottom);
            assert_eq!(pad.reveal(height, distance), (0, pad.top + height));
        }
    }
}
