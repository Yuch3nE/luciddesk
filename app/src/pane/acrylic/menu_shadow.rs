//! File menu shadow. The transparent host extends past the visual edges
//! without enlarging the menu's input or layout bounds.
use super::Acrylic;
use crate::window_visibility::HiddenWindow;
use luciddesk_window::composition::{NineGridTexture, RevealClip};
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::{Rc, Weak},
};
use windows::UI::Composition::{
    Compositor, ContainerVisual, Desktop::DesktopWindowTarget, ScalarKeyFrameAnimation,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::core::{Error, HSTRING, Interface, Result};
use windows_numerics::{Vector2, Vector3};
use windows_sys::Win32::{Foundation::RECT, UI::WindowsAndMessaging::*};

thread_local! {
    static SHADOW_CACHE: RefCell<HashMap<(u32, u32), Weak<NineGridTexture>>> =
        RefCell::new(HashMap::new());
}

fn rounded_rect_sdf(px: f32, py: f32, left: f32, top: f32, right: f32, bottom: f32, r: f32) -> f32 {
    let cx = (left + right) * 0.5;
    let cy = (top + bottom) * 0.5;
    let hx = ((right - left) * 0.5).max(0.0);
    let hy = ((bottom - top) * 0.5).max(0.0);
    let r = r.min(hx).min(hy).max(0.0);
    let qx = (px - cx).abs() - hx + r;
    let qy = (py - cy).abs() - hy + r;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

fn rounded_rect_coverage(
    x: u32,
    y: u32,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    r: f32,
) -> f32 {
    // 4x4 supersampled interior coverage for smooth rounded cutouts at any DPI.
    let mut inside = 0.0_f32;
    for sy in 0..4 {
        let py = y as f32 + (sy as f32 + 0.5) * 0.25;
        for sx in 0..4 {
            let px = x as f32 + (sx as f32 + 0.5) * 0.25;
            if rounded_rect_sdf(px, py, left, top, right, bottom, r) <= 0.0 {
                inside += 1.0;
            }
        }
    }
    inside / 16.0
}

// Pre-render a hollow outer-only Gaussian drop shadow into a NineGrid texture.
// Keeping the menu's interior 100% transparent prevents HostBackdropBrush on
// translucent Liquid Glass file menus from sampling their own drop shadow.
fn hollow_shadow_pixels(scale: f32, radius_dip: f32) -> ([u32; 4], Vec<u32>) {
    let pad = Padding::at_scale(scale);
    let radius = (radius_dip * scale).max(0.0);
    let r_px = radius.ceil() as u32;
    let insets = [
        pad.side as u32 + r_px,
        pad.top as u32 + r_px,
        pad.side as u32 + r_px,
        pad.bottom as u32 + r_px,
    ];
    let width = (insets[0] + insets[2] + 2) as usize;
    let height = (insets[1] + insets[3] + 2) as usize;

    // Exact menu silhouette inside the nine-grid texture.
    let hole_l = pad.side as f32;
    let hole_t = pad.top as f32;
    let hole_r = width as f32 - pad.side as f32;
    let hole_b = height as f32 - pad.bottom as f32;

    // Caster silhouette shifted softly downward for Win11 menu elevation.
    let caster_inset = 1.5 * scale;
    let caster_l = hole_l + caster_inset;
    let caster_r = hole_r - caster_inset;
    let caster_t = (hole_t + 6.0 * scale).min(hole_b - 2.0);
    let caster_b = hole_b + 5.0 * scale;
    let caster_r_rad = (radius - caster_inset).max(0.0);

    let mut mask = vec![0.0_f32; width * height];
    for y in 0..height {
        for x in 0..width {
            mask[y * width + x] = rounded_rect_coverage(
                x as u32,
                y as u32,
                caster_l,
                caster_t,
                caster_r,
                caster_b,
                caster_r_rad,
            );
        }
    }

    // Separable 2-pass Gaussian blur matching DWM/Composition 17 DIP shadow softness.
    let sigma = (6.8 * scale).max(1.0);
    let k_rad = (sigma * 3.0).ceil() as usize;
    let mut kernel = Vec::with_capacity(k_rad * 2 + 1);
    let mut sum = 0.0_f32;
    for i in 0..=(k_rad * 2) {
        let d = i as f32 - k_rad as f32;
        let w = (-0.5 * (d / sigma).powi(2)).exp();
        kernel.push(w);
        sum += w;
    }
    for w in &mut kernel {
        *w /= sum;
    }

    let mut temp = vec![0.0_f32; width * height];
    for y in 0..height {
        let row = y * width;
        for x in 0..width {
            let mut acc = 0.0_f32;
            for (ki, &kw) in kernel.iter().enumerate() {
                let sx = x as isize + ki as isize - k_rad as isize;
                if sx >= 0 && (sx as usize) < width {
                    acc += mask[row + sx as usize] * kw;
                }
            }
            temp[row + x] = acc;
        }
    }

    let mut pixels = vec![0u32; width * height];
    let shadow_opacity = 0.255_f32;
    for y in 0..height {
        for x in 0..width {
            let hole = rounded_rect_coverage(
                x as u32,
                y as u32,
                hole_l,
                hole_t,
                hole_r,
                hole_b,
                radius,
            );
            if hole >= 1.0 {
                continue;
            }
            let mut acc = 0.0_f32;
            for (ki, &kw) in kernel.iter().enumerate() {
                let sy = y as isize + ki as isize - k_rad as isize;
                if sy >= 0 && (sy as usize) < height {
                    acc += temp[sy as usize * width + x] * kw;
                }
            }
            // Fade smoothly to zero at outer host window edges to prevent hard clips.
            let edge_x = (x.min(width - 1 - x) as f32 / (2.0 * scale).max(1.0)).clamp(0.0, 1.0);
            let edge_y = (y.min(height - 1 - y) as f32 / (2.0 * scale).max(1.0)).clamp(0.0, 1.0);
            let alpha = (acc * shadow_opacity * (1.0 - hole) * edge_x * edge_y).clamp(0.0, 1.0);
            pixels[y * width + x] = ((alpha * 255.0).round() as u32) << 24;
        }
    }
    (insets, pixels)
}

pub(super) fn clear_thread_cache() {
    SHADOW_CACHE.with(|cache| cache.borrow_mut().clear());
}

fn shared_shadow(
    compositor: &Compositor,
    scale: f32,
    radius_dip: f32,
) -> Result<Rc<NineGridTexture>> {
    let key = (scale.to_bits(), radius_dip.to_bits());
    SHADOW_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(existing) = cache.get(&key).and_then(Weak::upgrade) {
            return Ok(existing);
        }
        let (insets, pixels) = hollow_shadow_pixels(scale, radius_dip);
        let texture = Rc::new(NineGridTexture::upload_insets(
            compositor, insets, true, &pixels,
        )?);
        cache.retain(|_, weak| weak.strong_count() > 0);
        cache.insert(key, Rc::downgrade(&texture));
        Ok(texture)
    })
}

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
    _texture: Rc<NineGridTexture>,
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
        let texture = shared_shadow(compositor, scale, crate::pane::menu::CORNER_RADIUS)?;
        caster.SetSize(Vector2 {
            x: host_width as f32,
            y: host_height as f32,
        })?;
        caster.SetBrush(texture.brush())?;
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
            _texture: texture,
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

    #[test]
    fn hollow_shadow_keeps_menu_interior_completely_clear() {
        for scale in [1.0_f32, 1.5, 2.0] {
            let (insets, pixels) = super::hollow_shadow_pixels(scale, 8.0);
            let width = (insets[0] + insets[2] + 2) as usize;
            let height = (insets[1] + insets[3] + 2) as usize;
            // Center 2x2 stretchable interior must be completely transparent so
            // HostBackdropBrush never samples dark shadow behind translucent glass.
            for y in insets[1] as usize..insets[1] as usize + 2 {
                for x in insets[0] as usize..insets[0] as usize + 2 {
                    assert_eq!(pixels[y * width + x], 0, "interior pixel ({x},{y}) not transparent");
                }
            }
            // Pixels just outside the bottom edge must carry a soft outer drop shadow.
            let pad = Padding::at_scale(scale);
            let bottom_y = height - pad.bottom as usize + (2.0 * scale).round() as usize;
            let mid_x = width / 2;
            let alpha = pixels[bottom_y * width + mid_x] >> 24;
            assert!(alpha >= 10, "expected outer drop shadow below menu, got alpha={alpha}");
        }
    }
}
