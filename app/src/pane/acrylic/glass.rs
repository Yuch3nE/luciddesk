//! Clear or frosted liquid glass over a refracted wallpaper or live host backdrop.
//! Only the static Apple-style directional rim and plate coverage are composited here.
use super::{Acrylic, FloatingGlass};
use crate::pane::window::common;
use luciddesk_window::composition::{
    NineGridTexture,
    materials::{graph, mask},
};
use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{Arc, Weak},
    time::{Duration, Instant},
};
use windows::{
    Foundation::PropertyValue,
    Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource},
    UI::{
        Color,
        Composition::{
            CompositionBrush, CompositionColorBrush, CompositionEffectBrush,
            CompositionEffectFactory, CompositionEffectSourceParameter, Compositor,
        },
    },
    Win32::{Foundation::HWND, Graphics::Direct2D::CLSID_D2D1Composite},
    core::{GUID, HSTRING, Interface, Result},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

// D2D1 SaturationEffect CLSID ({5CB2D9CF-327D-459F-A0CE-40C0B2086BF7}).
const CLSID_D2D1_SATURATION: GUID = GUID::from_u128(0x5cb2_d9cf_327d_459f_a0ce_40c0_b208_6bf7);

#[derive(Default)]
pub(super) struct Cache {
    frosted: RefCell<Option<CompositionEffectFactory>>,
    factories: [RefCell<Option<CompositionEffectFactory>>; 2],
    tiles: RefCell<HashMap<(u32, u32, u32, bool, bool), Weak<NineGridTexture>>>,
}

fn source(name: &str) -> Result<IGraphicsEffectSource> {
    CompositionEffectSourceParameter::Create(&HSTRING::from(name))?.cast()
}

fn over(bottom: IGraphicsEffectSource, top: IGraphicsEffectSource) -> Result<IGraphicsEffect> {
    graph(
        HSTRING::new(),
        CLSID_D2D1Composite,
        vec![PropertyValue::CreateUInt32(0)?.cast()?],
        vec![bottom, top],
    )
}

const FROSTED_SATURATION: f32 = 1.55;

// Vibrant frosted glass body for floating windows (Settings, flyouts) that
// overlap other windows and cannot rely on wallpaper-only refraction.
fn frosted_factory(compositor: &Compositor) -> Result<CompositionEffectFactory> {
    let vibrant = graph(
        HSTRING::new(),
        CLSID_D2D1_SATURATION,
        vec![PropertyValue::CreateSingle(FROSTED_SATURATION)?.cast()?],
        vec![source("Backdrop")?],
    )?;
    let veiled = over(vibrant.cast()?, source("Veil")?)?;
    compositor.CreateEffectFactory(&veiled)
}

// Single <=4-source Composition graph: Strength scales only the specular rim so
// an opaque refracted wallpaper body never ghosts against the desktop behind it.
fn plate_factory(compositor: &Compositor, masked: bool) -> Result<CompositionEffectFactory> {
    let lit_rim = mask(source("Rim")?, source("Strength")?)?;
    let plate = over(source("Body")?, lit_rim.cast()?)?;
    if masked {
        return compositor.CreateEffectFactory(&mask(plate.cast()?, source("Mask")?)?);
    }
    compositor.CreateEffectFactory(&plate)
}

/// Piecewise-linear 3-point curve mapping UI strength `0 (-50)` / `50 (0)` / `100 (+50)`
/// to `low` / `mid` / `high`. Shared across desktop glass, floating glass, and contrast backing.
pub(in crate::pane) fn strength_ramp(strength: u8, low: f32, mid: f32, high: f32) -> f32 {
    let u = f32::from(strength.min(100)) * 0.01;
    if u <= 0.5 {
        low + (mid - low) * (u * 2.0)
    } else {
        mid + (high - mid) * ((u - 0.5) * 2.0)
    }
}

// Shared desktop Liquid Glass base tint alpha across -50 (0), 0 (50), and +50 (100):
// Dark: 8% -> 28% -> 52%; Light: 10% -> 30% -> 54%.
pub(in crate::pane) fn tint_alpha(strength: u8, dark: bool) -> f32 {
    if dark {
        strength_ramp(strength, 0.08, 0.28, 0.52)
    } else {
        strength_ramp(strength, 0.10, 0.30, 0.54)
    }
}

pub(in crate::pane) fn menu_veil(dark: bool) -> Color {
    // Standard menus keep their default tint even across a panel edge.
    let mut veil = luciddesk_window::composition::materials::window_glass_veil(dark);
    veil.A = if dark { 222 } else { 204 };
    veil
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

struct EdgeGeometry {
    depth: f32,
    nx: f32,
    ny: f32,
    key: f32,
    back: f32,
}

// Shared corner-continuous SDF normal & 45-degree directional lighting for both
// desktop and floating Liquid Glass NineGrid optical rims.
fn edge_geometry(
    x: f32,
    y: f32,
    half: [f32; 2],
    radius: f32,
    scale: f32,
    band: f32,
    corner_ratio: f32,
) -> Option<EdgeGeometry> {
    let qx = x.abs() - half[0] + radius;
    let qy = y.abs() - half[1] + radius;
    let norm = qx.max(0.).hypot(qy.max(0.));
    let depth = (radius - norm - qx.max(qy).min(0.)).max(0.) / scale;
    if depth >= band {
        return None;
    }
    let qx_dip = qx / scale;
    let qy_dip = qy / scale;
    let norm_dip = norm / scale;
    let blend = smoothstep(-band, band, qx_dip - qy_dip);
    let (cx, cy) = if norm_dip > 1e-4 {
        (qx_dip.max(0.) / norm_dip, qy_dip.max(0.) / norm_dip)
    } else {
        (blend, 1. - blend)
    };
    let corner_w = smoothstep(0., band * corner_ratio, norm_dip);
    let raw_nx = blend + (cx - blend) * corner_w;
    let raw_ny = (1. - blend) + (cy - (1. - blend)) * corner_w;
    let nlen = raw_nx.hypot(raw_ny).max(1e-4);
    let (nx, ny) = (raw_nx / nlen, raw_ny / nlen);
    let light = -0.64 * nx * x.signum() - 0.77 * ny * y.signum();
    Some(EdgeGeometry {
        depth,
        nx,
        ny,
        key: light.max(0.),
        back: (-light).max(0.),
    })
}

// Crisp, static Apple-style directional specular rim around a rounded rectangle.
// Returns premultiplied BGRA8 (positive = white highlight, negative = dark depth).
pub(in crate::pane) fn profile(
    x: f32,
    y: f32,
    half: [f32; 2],
    radius: f32,
    scale: f32,
) -> u32 {
    let Some(EdgeGeometry {
        depth, key, back, ..
    }) = edge_geometry(x, y, half, radius, scale, 6.0, 0.7)
    else {
        return 0;
    };
    // Razor-sharp 1px Apple dual-arc specular rim: crisp cut-crystal highlight
    // concentrated on the 45-degree top-left & bottom-right arcs, with a
    // whisper-thin neutral edge and minimal dark recess (no thick plastic bevel).
    let dual_arc = key.powi(3) + 0.58 * back.powi(4);
    let crest = (0.07 + 0.54 * dual_arc + 0.22 * key)
        * (-((depth - 0.50) / 0.56).powi(2)).exp();
    let inner = (0.025 * key.powi(2) + 0.015 * back.powi(3))
        * (-(depth / 1.3).powi(2)).exp();
    let recess = (0.016 + 0.032 * (1. - key) * (1. - 0.5 * back.powi(2)))
        * (-((depth - 1.8) / 1.1).powi(2)).exp();
    let v = ((crest + inner - recess).clamp(-1., 1.) * 255.).round() as i32;
    if v > 0 {
        v as u32 * 0x01010101
    } else {
        v.unsigned_abs() << 24
    }
}

// 20 DIP Apple Liquid Glass optical bevel for floating windows (Menus & Settings):
// combines a crisp 45-degree dual-arc specular crest, curved Fresnel bevel sheen,
// subtle corner prismatic dispersion caustics, and a tight glass-thickness recess.
pub(in crate::pane) fn floating_profile(
    x: f32,
    y: f32,
    half: [f32; 2],
    radius: f32,
    scale: f32,
    dark: bool,
) -> u32 {
    let band = 20.0_f32;
    let Some(EdgeGeometry {
        depth,
        nx,
        ny,
        key,
        back,
    }) = edge_geometry(x, y, half, radius, scale, band, 0.65)
    else {
        return 0;
    };
    let dual_arc = key.powi(3) + 0.62 * back.powi(4);

    // 1) Razor-sharp 1px luminous crystal crest at the outer lip.
    let crest_scale = if dark { 1.0 } else { 0.88 };
    let crest = crest_scale
        * (0.08 + 0.56 * dual_arc + 0.22 * key)
        * (-((depth - 0.50) / 0.56).powi(2)).exp();

    // 2) Apple circleMap convex bevel sheen across the curved rim.
    let t = (1.0 - depth / band).clamp(0.0, 1.0);
    let curve = 1.0 - (1.0 - t * t).sqrt();
    let bevel = (if dark { 0.065 } else { 0.10 })
        * curve
        * (0.28 + 0.72 * key + 0.32 * back);

    // 3) Subtle Fresnel prismatic corner dispersion (cool cyan-sapphire outer
    // fringe transitioning to warm champagne/rose inner caustic).
    let corner = (nx.abs() * ny.abs() * 4.0).clamp(0.0, 1.0);
    let prism_env = (-((depth - 3.2) / 3.2).powi(2)).exp() * (0.20 + 0.80 * corner);
    let prism_strength = if dark { 0.12 } else { 0.09 };
    let outer_w = smoothstep(5.2, 0.9, depth);
    let inner_w = smoothstep(1.8, 6.2, depth);
    let cool = prism_strength * prism_env * (0.35 + 0.65 * key) * outer_w;
    let warm = prism_strength * prism_env * (0.30 + 0.70 * (back + 0.4 * key).min(1.0)) * inner_w;

    let lit_r = (crest + bevel + cool * 0.35 + warm * 1.00).clamp(0.0, 1.0);
    let lit_g = (crest + bevel + cool * 0.86 + warm * 0.68).clamp(0.0, 1.0);
    let lit_b = (crest + bevel + cool * 1.00 + warm * 0.88).clamp(0.0, 1.0);
    let lit_a = lit_r.max(lit_g).max(lit_b).clamp(0.0, 1.0);

    // 4) Delicate glass-thickness recess inside the neutral/shadowed lip, plus a
    // whisper-thin cool-slate outer silhouette in Light mode so floating menus and
    // settings remain cleanly separated even over bright white wallpapers.
    let recess_a = (if dark { 0.035 } else { 0.055 })
        * (1.0 - 0.65 * key)
        * (-((depth - 2.6) / 1.8).powi(2)).exp();
    let light_outline_a = if dark {
        0.0
    } else {
        0.14 * (1.0 - 0.55 * key) * (-((depth - 0.55) / 0.52).powi(2)).exp()
    };
    let dark_a = (recess_a + light_outline_a * (1.0 - recess_a)).clamp(0.0, 1.0);

    let out_a = (lit_a + dark_a * (1.0 - lit_a)).clamp(0.0, 1.0);
    let dark_w = dark_a * (1.0 - lit_a);
    let a = (out_a * 255.0).round() as u32;
    let r = ((lit_r + dark_w * 0.08).min(out_a) * 255.0).round() as u32;
    let g = ((lit_g + dark_w * 0.12).min(out_a) * 255.0).round() as u32;
    let b = ((lit_b + dark_w * 0.20).min(out_a) * 255.0).round() as u32;
    (a << 24) | (r << 16) | (g << 8) | b
}

impl Cache {
    fn rim(
        &self,
        compositor: &Compositor,
        key: (u32, u32, u32, bool, bool),
    ) -> Result<Arc<NineGridTexture>> {
        let mut cache = self.tiles.borrow_mut();
        if let Some(tile) = cache.get(&key).and_then(Weak::upgrade) {
            return Ok(tile);
        }
        let (cap, radius, scale, frosted, dark) = key;
        let side = cap * 2 + 2;
        let half = side as f32 / 2.;
        let rim: Vec<u32> = (0..side * side)
            .map(|i| {
                let x = (i % side) as f32 + 0.5 - half;
                let y = (i / side) as f32 + 0.5 - half;
                if frosted {
                    floating_profile(
                        x,
                        y,
                        [half; 2],
                        f32::from_bits(radius),
                        f32::from_bits(scale),
                        dark,
                    )
                } else {
                    profile(
                        x,
                        y,
                        [half; 2],
                        f32::from_bits(radius),
                        f32::from_bits(scale),
                    )
                }
            })
            .collect();
        let tile = Arc::new(NineGridTexture::upload(compositor, cap, &rim)?);
        cache.retain(|_, value| value.strong_count() > 0);
        cache.insert(key, Arc::downgrade(&tile));
        Ok(tile)
    }
}

fn fallback_tint(dark: bool, strength: u8) -> Color {
    let alpha = (tint_alpha(strength, dark) * 255.0).round().clamp(18.0, 150.0) as u8;
    if dark {
        Color {
            A: alpha,
            R: 14,
            G: 17,
            B: 24,
        }
    } else {
        Color {
            A: alpha,
            R: 247,
            G: 249,
            B: 254,
        }
    }
}

// A paused player might never deliver its first frame. Wake the normal paint
// path once to crossfade to the tinted fallback instead of waiting indefinitely.
struct FirstFrameWait {
    hwnd: HWND,
    deadline: Instant,
}

impl FirstFrameWait {
    const TIMER: usize = 0x4c5204;
    const TIMEOUT: Duration = Duration::from_millis(350);

    fn new(hwnd: HWND) -> Option<Self> {
        unsafe extern "system" fn wake(
            hwnd: windows_sys::Win32::Foundation::HWND,
            _: u32,
            id: usize,
            _: u32,
        ) {
            unsafe { KillTimer(hwnd, id) };
            common::invalidate(hwnd);
        }
        let deadline = Instant::now() + Self::TIMEOUT;
        let timer = unsafe {
            SetTimer(hwnd.0, Self::TIMER, Self::TIMEOUT.as_millis() as u32, Some(wake))
        };
        (timer != 0).then_some(Self { hwnd, deadline })
    }
}

impl Drop for FirstFrameWait {
    fn drop(&mut self) {
        unsafe { KillTimer(self.hwnd.0, Self::TIMER) };
    }
}

pub(super) struct Glass {
    pub(super) brush: CompositionBrush,
    coverage: CompositionColorBrush,
    veil: Option<CompositionColorBrush>,
    fallback: Option<CompositionColorBrush>,
    strength: u8,
    dark: bool,
    clear: CompositionBrush,
    source: CompositionBrush,
    wallpaper: super::refraction::Refraction,
    plate: CompositionEffectBrush,
    key: (u32, u32, u32, bool, bool),
    pub(super) rim: Option<Arc<NineGridTexture>>,
    pending: Option<FirstFrameWait>,
}

impl Glass {
    pub(super) fn defer_transition(&mut self, hwnd: HWND, entering: bool) -> bool {
        if !entering {
            self.pending = None;
        } else if self.pending.is_none() {
            self.pending = FirstFrameWait::new(hwnd);
        }
        self.pending.is_some()
    }

    pub(super) fn resize(
        &mut self,
        pane: &Acrylic,
        width: u32,
        height: u32,
        radius: f32,
    ) -> Result<()> {
        let scale = common::scale(pane.hwnd.0);
        let limit = width.min(height).saturating_sub(2) / 2;
        let radius = radius.clamp(0., limit as f32);
        let frosted = self.veil.is_some();
        let min_cap = if frosted { 22.0 * scale } else { 10.0 * scale };
        let cap = (radius.max(min_cap).ceil() as u32)
            .min(limit)
            .clamp(1, 256);
        let key = (cap, radius.to_bits(), scale.to_bits(), frosted, self.dark);
        if self.key != key {
            let rim = pane.runtime.glass.rim(&pane.runtime.compositor, key)?;
            self.plate
                .SetSourceParameter(&HSTRING::from("Rim"), rim.brush())?;
            self.rim = Some(rim);
            self.key = key;
        }
        Ok(())
    }
}

// Change the amount of visible optics, never the wallpaper's color.
pub(in crate::pane) fn coverage(strength: u8) -> u8 {
    let s = strength.min(100) as f32 * 0.01;
    (255. * (0.14 + 0.86 * s * (2. - s))).round() as u8
}

// Scale shader refraction, dispersion, blur and Fresnel continuously with
// strength. 50 matches the reference Apple Regular lens (1.0).
pub(in crate::pane) fn optics_scale(strength: u8) -> f32 {
    strength_ramp(strength, 0.30, 1.00, 1.30)
}

impl Acrylic {
    pub(in crate::pane) fn glass_sample(&self) -> Option<super::refraction::Sample> {
        self.glass.borrow().as_ref()?.wallpaper.sample()
    }

    pub(super) fn glass_ink_material(&self) -> Option<luciddesk_core::Backdrop> {
        let slot = self.glass.borrow();
        let glass = slot.as_ref()?;
        Some(if glass.source == glass.clear {
            // With refraction off we still sample for ink, but the actual
            // desktop is covered only by the flat fallback tint.
            super::material::solid_backdrop(fallback_tint(glass.dark, glass.strength))
        } else {
            luciddesk_core::Backdrop::LiquidGlass.with_strength(glass.strength)
        })
    }

    pub(in crate::pane) fn resize_glass(&self, width: u32, height: u32, radius: f32) -> Result<()> {
        self.last_corner_radius.set(radius);
        if let Some(glass) = self.glass.borrow_mut().as_mut() {
            glass.resize(self, width, height, radius)?;
        }
        Ok(())
    }

    pub(in crate::pane) fn awaiting_first_glass(&self) -> bool {
        self.target_material.get().is_none()
            && self.glass.borrow().as_ref().is_some_and(|glass| glass.pending.is_some())
    }

    pub(in crate::pane) fn awaiting_glass_switch(&self) -> bool {
        self.target_material.get().is_some()
            && self.glass.borrow().as_ref().is_some_and(|glass| glass.pending.is_some())
    }

    pub(in crate::pane) fn update_refraction(
        &self,
        enabled: bool,
        auto_ink: bool,
        w: u32,
        h: u32,
        radius: f32,
    ) -> Result<bool> {
        let mut slot = self.glass.borrow_mut();
        let Some(glass) = slot.as_mut() else {
            return Ok(false);
        };
        let strength = optics_scale(glass.strength);
        let dark = glass.dark;
        let next = if enabled || auto_ink {
            glass
                .wallpaper
                .update(
                    enabled.then_some(&self.runtime.compositor),
                    self.hwnd,
                    w,
                    h,
                    radius,
                    strength,
                    dark,
                    enabled,
                )
                .unwrap_or_else(|error| {
                    crate::pane::render_trace(format_args!(
                        "glass output unavailable: {error}"
                    ));
                    glass.wallpaper.disable_until_reload();
                    None
                })
        } else {
            glass.wallpaper = Default::default();
            None
        };
        if enabled && next.is_none() && glass.wallpaper.awaiting_frame() {
            // Reloads replace the decoder/stream before the next output exists.
            // The installed surface brush still owns the last presented image.
            if glass.source != glass.clear || glass.pending.as_ref()
                .is_some_and(|wait| Instant::now() < wait.deadline)
            {
                return Ok(false);
            }
        }
        let source = next.as_ref().unwrap_or(&glass.clear);
        if source == &glass.source && glass.pending.is_none() {
            return Ok(next.is_some());
        }
        // A new swap chain replaces a wallpaper (or upgrades the post-timeout
        // clear tint), while ordinary video frames reuse the existing brush.
        // Fade only replacements, keeping the same rim and strength.
        if let Some(source) = next.as_ref()
            && source != &glass.source
            && glass.pending.is_none() && self.animate_material()
            && let Some(rim) = glass.rim.as_ref()
            && let Ok(plate) = self.glass_plate(source, &glass.coverage)
            && plate.SetSourceParameter(&HSTRING::from("Rim"), rim.brush()).is_ok()
        {
            let brush: CompositionBrush = plate.cast()?;
            let background = super::material::Background { brush: brush.clone(), host: None };
            drop(slot);
            self.replace_background(background, luciddesk_core::Backdrop::LiquidGlass, true)?;
            if let Some(glass) = self.glass.borrow_mut().as_mut() {
                glass.plate = plate;
                glass.brush = brush;
                glass.source = source.clone();
            }
            return Ok(true);
        }
        if source != &glass.source {
            glass
                .plate
                .SetSourceParameter(&HSTRING::from("Body"), source)?;
            glass.source = source.clone();
        }
        if glass.pending.is_some() {
            let background = super::material::Background { brush: glass.brush.clone(), host: None };
            drop(slot);
            self.replace_background(background, luciddesk_core::Backdrop::LiquidGlass, self.animate_material())?;
            self.visible(true)?;
            if let Some(glass) = self.glass.borrow_mut().as_mut() {
                glass.pending = None;
            }
        }
        Ok(next.is_some())
    }

    fn glass_plate(
        &self,
        body: &CompositionBrush,
        coverage: &CompositionColorBrush,
    ) -> Result<CompositionEffectBrush> {
        let mut factory = self.runtime.glass.factories[usize::from(self.mask_in_effect)].borrow_mut();
        if factory.is_none() {
            *factory = Some(plate_factory(&self.runtime.compositor, self.mask_in_effect)?);
        }
        let plate = factory.as_ref().unwrap().CreateBrush()?;
        plate.SetSourceParameter(&HSTRING::from("Body"), body)?;
        plate.SetSourceParameter(&HSTRING::from("Strength"), coverage)?;
        if self.mask_in_effect {
            plate.SetSourceParameter(&HSTRING::from("Mask"), &self.runtime.opaque_mask()?)?;
        }
        Ok(plate)
    }

    pub(super) fn glass_brush(
        &self,
        strength: u8,
        dark: bool,
    ) -> Result<CompositionBrush> {
        // Pin both the body and the rim, including when reusing an existing brush.
        let (strength, veil_color) = match self.floating_glass {
            Some(FloatingGlass::Window) => (
                50,
                Some(luciddesk_window::composition::materials::window_glass_veil(dark)),
            ),
            Some(FloatingGlass::Menu) => (50, Some(menu_veil(dark))),
            Some(FloatingGlass::Immersive) => (strength, Some(fallback_tint(dark, strength))),
            None => (strength, None),
        };
        let mut slot = self.glass.borrow_mut();
        let opacity = Color {
            A: coverage(strength),
            R: 255,
            G: 255,
            B: 255,
        };
        if let Some(glass) = slot.as_mut()
            && glass.veil.is_some() == veil_color.is_some()
        {
            let theme_changed = glass.dark != dark;
            glass.strength = strength;
            glass.dark = dark;
            glass.coverage.SetColor(opacity)?;
            if let (Some(veil), Some(color)) = (&glass.veil, veil_color) {
                veil.SetColor(color)?;
            }
            if let Some(fallback) = &glass.fallback {
                fallback.SetColor(fallback_tint(dark, strength))?;
            }
            if theme_changed && veil_color.is_some() {
                let rect = common::client(self.hwnd.0);
                let (w, h, r) = self
                    .rounded_mask
                    .bounds()
                    .unwrap_or((rect.right as u32, rect.bottom as u32, 0.));
                glass.resize(self, w, h, r)?;
            }
            return Ok(glass.brush.clone());
        }
        let compositor = &self.runtime.compositor;
        let cache = &self.runtime.glass;
        let (clear, veil, fallback): (
            CompositionBrush,
            Option<CompositionColorBrush>,
            Option<CompositionColorBrush>,
        ) = if let Some(color) = veil_color {
            let backdrop: CompositionBrush = compositor.CreateHostBackdropBrush()?.cast()?;
            let veil_brush = compositor.CreateColorBrushWithColor(color)?;
            let mut factory = cache.frosted.borrow_mut();
            if factory.is_none() {
                *factory = Some(frosted_factory(compositor)?);
            }
            let body = factory.as_ref().unwrap().CreateBrush()?;
            body.SetSourceParameter(&HSTRING::from("Backdrop"), &backdrop)?;
            body.SetSourceParameter(&HSTRING::from("Veil"), &veil_brush)?;
            (body.cast()?, Some(veil_brush), None)
        } else {
            // A subtle theme-matched translucent fill keeps the interior
            // hit-testable before the first refracted wallpaper frame arrives.
            let fill = compositor.CreateColorBrushWithColor(fallback_tint(dark, strength))?;
            (fill.cast()?, None, Some(fill))
        };
        let coverage = compositor.CreateColorBrushWithColor(opacity)?;
        let plate = self.glass_plate(&clear, &coverage)?;
        let brush: CompositionBrush = plate.cast()?;
        let rect = common::client(self.hwnd.0);
        let (w, h, r) = self.rounded_mask.bounds().unwrap_or((
            rect.right as u32,
            rect.bottom as u32,
            self.last_corner_radius.get(),
        ));
        let mut glass = Glass {
            brush: brush.clone(),
            coverage,
            veil,
            fallback,
            strength,
            dark,
            source: clear.clone(),
            clear,
            wallpaper: Default::default(),
            plate,
            key: (0, 0, 0, false, false),
            rim: None,
            pending: None,
        };
        glass.resize(self, w, h, r)?;
        *slot = Some(glass);
        Ok(brush)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_immersive_glass_menus_follow_the_panel_tint_and_rim() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{WS_EX_NOREDIRECTIONBITMAP, WS_POPUP};
        let _sta = crate::pane::test_support::apartment();
        let window = windows_window::Window::new("Glass strength")
            .size(160, 96)
            .style(WS_POPUP)
            .ex_style(WS_EX_NOREDIRECTIONBITMAP)
            .create().unwrap();
        let mut tree = Acrylic::new_with_opacity(HWND(window.hwnd().cast()), 1.0).unwrap();
        for role in [FloatingGlass::Window, FloatingGlass::Menu, FloatingGlass::Immersive] {
            tree.floating_glass = Some(role);
            for dark in [false, true] {
                for strength in [0, 50, 100] {
                    tree.glass_brush(strength, dark).unwrap();
                    let slot = tree.glass.borrow();
                    let glass = slot.as_ref().unwrap();
                    let (expected, alpha) = match role {
                        FloatingGlass::Window => (
                            luciddesk_window::composition::materials::window_glass_veil(dark), coverage(50),
                        ),
                        FloatingGlass::Menu => (menu_veil(dark), coverage(50)),
                        FloatingGlass::Immersive => (fallback_tint(dark, strength), coverage(strength)),
                    };
                    assert_eq!(glass.veil.as_ref().unwrap().Color().unwrap(), expected);
                    assert_eq!(glass.coverage.Color().unwrap().A, alpha);
                }
            }
        }
    }

    #[test]
    fn lens_has_clear_center_and_directional_rim() {
        assert_eq!(profile(0., 0., [30.; 2], 18., 1.), 0);
        // Sample the 1px physical rim crest (depth = 0.5 DIP) on top vs bottom.
        let top = profile(0., -29.5, [30.; 2], 18., 1.);
        let bottom = profile(0., 29.5, [30.; 2], 18., 1.);
        assert!(top > bottom && (top >> 24) >= 100, "top={top:#x} bottom={bottom:#x}");
        assert_eq!(
            profile(0., -29.5, [30.; 2], 18., 1.),
            profile(0., -59.0, [60.; 2], 36., 2.)
        );
    }

    #[test]
    fn small_radius_corner_normal_is_continuous_and_has_tight_recess() {
        // Default 6 DIP corner radius must not show a 45-degree seam across x == y.
        let a = profile(-28.2, -28.0, [30.; 2], 6., 1.);
        let b = profile(-28.0, -28.2, [30.; 2], 6., 1.);
        assert!((a >> 24).abs_diff(b >> 24) <= 6, "diagonal seam: {a:#x} vs {b:#x}");
        // Neutral inner edge (depth ~2.5 DIP) carries a subtle tight recess without milky haze.
        let shaded = profile(26.5, -26.5, [30.; 2], 6., 1.);
        assert_eq!(shaded & 0x00ff_ffff, 0);
        assert!((shaded >> 24) >= 4, "expected tight recessed shadow, got {shaded:#x}");
        // Beyond 6 DIPs from the edge the rim is completely clear (no wide cloudy halo).
        assert_eq!(profile(0., -23.0, [30.; 2], 6., 1.), 0);
    }

    #[test]
    fn optics_scale_is_monotonic_and_unit_at_default() {
        assert!((optics_scale(50) - 1.0).abs() < 1e-6);
        assert!(optics_scale(0) > 0.0 && optics_scale(0) < 0.5);
        assert!(optics_scale(100) > 1.2);
        for s in 1..=100 {
            assert!(optics_scale(s) >= optics_scale(s - 1));
        }
    }

    #[test]
    fn floating_profile_has_20_dip_prismatic_bevel_and_clear_center() {
        assert_eq!(floating_profile(0., 0., [40.; 2], 8., 1., true), 0);
        let crest = floating_profile(0., -39.4, [40.; 2], 8., 1., true);
        let bevel = floating_profile(-36.0, -36.0, [40.; 2], 8., 1., true);
        assert!((crest >> 24) >= 120, "expected crisp top specular crest, got {crest:#x}");
        assert!((bevel >> 24) >= 10, "expected curved corner optical bevel, got {bevel:#x}");
        // Outer top-left corner caustic carries subtle cool-blue/cyan dispersion (B > R).
        let r = (bevel >> 16) & 255;
        let b = bevel & 255;
        assert!(b >= r, "expected cool corner dispersion, got r={r} b={b}");
        // Light mode floating glass adds a crisp cool-slate neutral edge silhouette.
        let dark_neutral = floating_profile(39.4, -39.4, [40.; 2], 8., 1., true);
        let light_neutral = floating_profile(39.4, -39.4, [40.; 2], 8., 1., false);
        assert!(
            (light_neutral >> 24) > (dark_neutral >> 24),
            "expected stronger light-mode outer edge separation: light={light_neutral:#x} dark={dark_neutral:#x}"
        );
    }
}
