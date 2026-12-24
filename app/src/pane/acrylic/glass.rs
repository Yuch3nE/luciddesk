//! Clear glass over a transparent window or a refracted wallpaper surface.
//! Only the edge lights and plate coverage are composited here.
use super::Acrylic;
use crate::pane::window::common;
use luciddesk_window::composition::{
    NineGridTexture,
    materials::{graph, mask},
};
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::{Rc, Weak},
};
use windows::{
    Foundation::PropertyValue,
    Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource},
    UI::{
        Color,
        Composition::{
            CompositionBrush, CompositionColorBrush, CompositionColorGradientStop,
            CompositionEffectBrush, CompositionEffectFactory, CompositionEffectSourceParameter,
            CompositionLinearGradientBrush, Compositor,
        },
    },
    Win32::Graphics::Direct2D::CLSID_D2D1Composite,
    core::{HSTRING, Interface, Result},
};
use windows_numerics::Vector2;

#[derive(Default)]
pub(super) struct Cache {
    plate: RefCell<Option<CompositionEffectFactory>>,
    factories: [RefCell<Option<CompositionEffectFactory>>; 2],
    tiles: RefCell<HashMap<(u32, u32, u32), Weak<Tiles>>>,
}

struct Tiles {
    edge: NineGridTexture,
    rim: NineGridTexture,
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

fn coverage_factory(compositor: &Compositor, masked: bool) -> Result<CompositionEffectFactory> {
    let plate = mask(source("Lit")?, source("Strength")?)?;
    if masked {
        return compositor.CreateEffectFactory(&mask(plate.cast()?, source("Mask")?)?);
    }
    compositor.CreateEffectFactory(&plate)
}

fn plate_factory(compositor: &Compositor) -> Result<CompositionEffectFactory> {
    let glint = mask(source("Glint")?, source("Edge")?)?;
    let rim = over(source("Body")?, source("Rim")?)?;
    let result = over(rim.cast()?, glint.cast()?)?;
    compositor.CreateEffectFactory(&result)
}

// Distance inside a rounded rectangle and its outward normal. The outer
// silhouette is clipped once by the existing antialiased panel mask.
pub(in crate::pane) fn profile(
    x: f32,
    y: f32,
    half: [f32; 2],
    radius: f32,
    scale: f32,
) -> (u32, u32) {
    let qx = x.abs() - half[0] + radius;
    let qy = y.abs() - half[1] + radius;
    let norm = qx.max(0.).hypot(qy.max(0.));
    let depth = (radius - norm - qx.max(qy).min(0.)).max(0.) / scale;
    let (nx, ny) = if norm > 0. {
        (qx.max(0.) / norm, qy.max(0.) / norm)
    } else if qx > qy {
        (1., 0.)
    } else {
        (0., 1.)
    };
    let light = -0.6 * nx * x.signum() - 0.8 * ny * y.signum();
    let t = (1. - depth / 12.).clamp(0., 1.);
    let edge = (205. * t * t * (3. - 2. * t)).round() as u32;
    // One specular crest at the silhouette. A low, wide shadow fades
    // beneath it without tracing another bright ring around the pane.
    let arc = light.abs().powi(4);
    let reflection = (0.24 + 0.53 * arc + 0.22 * light.max(0.))
        * (-((depth - 0.6) / 0.77).powi(2)).exp()
        + (0.045 + 0.18 * arc) * (-(depth / 3.8).powi(2)).exp();
    let shadow = (0.04 + 0.045 * (-light).max(0.)) * (-(depth / 4.5).powi(2)).exp();
    let v = ((reflection - shadow).clamp(-1., 1.) * 255.).round() as i32;
    let rim = if v > 0 {
        v as u32 * 0x01010101
    } else {
        v.unsigned_abs() << 24
    };
    (edge * 0x01010101, rim)
}

impl Cache {
    fn tiles(&self, compositor: &Compositor, key: (u32, u32, u32)) -> Result<Rc<Tiles>> {
        let mut cache = self.tiles.borrow_mut();
        if let Some(tiles) = cache.get(&key).and_then(Weak::upgrade) {
            return Ok(tiles);
        }
        let (cap, radius, scale) = key;
        let side = cap * 2 + 2;
        let half = side as f32 / 2.;
        let (edge, rim): (Vec<_>, Vec<_>) = (0..side * side)
            .map(|i| {
                profile(
                    (i % side) as f32 + 0.5 - half,
                    (i / side) as f32 + 0.5 - half,
                    [half; 2],
                    f32::from_bits(radius),
                    f32::from_bits(scale),
                )
            })
            .unzip();
        let tiles = Rc::new(Tiles {
            edge: NineGridTexture::upload(compositor, cap, &edge)?,
            rim: NineGridTexture::upload(compositor, cap, &rim)?,
        });
        cache.retain(|_, value| value.strong_count() > 0);
        cache.insert(key, Rc::downgrade(&tiles));
        Ok(tiles)
    }
}

pub(super) struct Glass {
    pub(super) brush: CompositionBrush,
    coverage: CompositionColorBrush,
    clear: CompositionBrush,
    source: CompositionBrush,
    wallpaper: super::refraction::Refraction,
    effect: CompositionEffectBrush,
    glint: CompositionLinearGradientBrush,
    width: u32,
    key: (u32, u32, u32),
    tiles: Option<Rc<Tiles>>,
}

impl Glass {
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
        let cap = (radius.max(16. * scale).ceil() as u32)
            .min(limit)
            .clamp(1, 256);
        let key = (cap, radius.to_bits(), scale.to_bits());
        if self.key != key {
            let tiles = pane.runtime.glass.tiles(&pane.runtime.compositor, key)?;
            self.effect
                .SetSourceParameter(&HSTRING::from("Edge"), tiles.edge.brush())?;
            self.effect
                .SetSourceParameter(&HSTRING::from("Rim"), tiles.rim.brush())?;
            self.tiles = Some(tiles);
            self.key = key;
        }
        self.width = width;
        Ok(())
    }

    fn highlight(&self, fraction: f32) -> Result<()> {
        self.glint.SetStartPoint(Vector2 {
            x: fraction - 0.58,
            y: 0.35,
        })?;
        self.glint.SetEndPoint(Vector2 {
            x: fraction + 0.58,
            y: 0.65,
        })
    }
}

// Change the amount of visible optics, never the wallpaper's color.
pub(in crate::pane) fn coverage(strength: u8) -> u8 {
    let s = strength.min(100) as f32 * 0.01;
    (255. * (0.12 + 0.88 * s * (2. - s))).round() as u8
}

impl Acrylic {
    pub(in crate::pane) fn glass_sample(&self) -> Option<super::refraction::Sample> {
        self.glass.borrow().as_ref()?.wallpaper.sample()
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
        let next = if enabled || auto_ink {
            glass
                .wallpaper
                .update(
                    enabled.then_some(&self.runtime.compositor),
                    self.hwnd,
                    w,
                    h,
                    radius,
                    enabled,
                )
                .unwrap_or_else(|error| {
                    crate::pane::render_debug::render_trace(format_args!(
                        "glass output unavailable: {error}"
                    ));
                    glass.wallpaper.disable_until_reload();
                    None
                })
        } else {
            glass.wallpaper = Default::default();
            None
        };
        let source = next.as_ref().unwrap_or(&glass.clear);
        if source != &glass.source {
            glass
                .effect
                .SetSourceParameter(&HSTRING::from("Body"), source)?;
            glass.source = source.clone();
        }
        Ok(next.is_some())
    }

    pub(in crate::pane) fn glass_pointer(&self, x: Option<i32>) {
        if let Some(glass) = self.glass.borrow().as_ref() {
            let fraction = x.map_or(0.26, |v| {
                (v as f32 / glass.width.max(1) as f32).clamp(0., 1.)
            });
            let _ = glass.highlight(fraction);
        }
    }

    pub(super) fn glass_brush(&self, strength: u8) -> Result<CompositionBrush> {
        let mut slot = self.glass.borrow_mut();
        let opacity = Color {
            A: coverage(strength),
            R: 255,
            G: 255,
            B: 255,
        };
        if let Some(glass) = slot.as_ref() {
            glass.coverage.SetColor(opacity)?;
            return Ok(glass.brush.clone());
        }
        let compositor = &self.runtime.compositor;
        let cache = &self.runtime.glass;
        // A nearly transparent fill leaves the actual desktop visible while
        // keeping the interior hit-testable even before the first frame.
        let clear: CompositionBrush = compositor
            .CreateColorBrushWithColor(Color {
                A: 3,
                R: 255,
                G: 255,
                B: 255,
            })?
            .cast()?;
        let mut inner = cache.plate.borrow_mut();
        if inner.is_none() {
            *inner = Some(plate_factory(compositor)?);
        }
        let effect = inner.as_ref().unwrap().CreateBrush()?;
        effect.SetSourceParameter(&HSTRING::from("Body"), &clear)?;
        let mut outer = cache.factories[usize::from(self.mask_in_effect)].borrow_mut();
        if outer.is_none() {
            *outer = Some(coverage_factory(compositor, self.mask_in_effect)?);
        }
        let plate = outer.as_ref().unwrap().CreateBrush()?;
        let coverage = compositor.CreateColorBrushWithColor(opacity)?;
        plate.SetSourceParameter(&HSTRING::from("Strength"), &coverage)?;
        plate.SetSourceParameter(&HSTRING::from("Lit"), &effect)?;
        if self.mask_in_effect {
            plate.SetSourceParameter(&HSTRING::from("Mask"), &self.runtime.opaque_mask()?)?;
        }
        let brush: CompositionBrush = plate.cast()?;
        let glint = compositor.CreateLinearGradientBrush()?;
        let stops = glint
            .ColorStops()?
            .cast::<windows_collections::IVector<CompositionColorGradientStop>>()?;
        for (offset, alpha) in [
            (0., 0),
            (0.28, 0),
            (0.47, 33),
            (0.5, 59),
            (0.57, 17),
            (0.72, 0),
            (1., 0),
        ] {
            let color = Color {
                A: alpha,
                R: 255,
                G: 255,
                B: 255,
            };
            stops.Append(&compositor.CreateColorGradientStopWithOffsetAndColor(offset, color)?)?;
        }
        effect.SetSourceParameter(&HSTRING::from("Glint"), &glint)?;
        let mut glass = Glass {
            brush: brush.clone(),
            coverage,
            source: clear.clone(),
            clear,
            wallpaper: Default::default(),
            effect,
            glint,
            width: 0,
            key: (0, 0, 0),
            tiles: None,
        };
        let rect = common::client(self.hwnd.0);
        let (w, h, r) =
            self.rounded_mask
                .bounds()
                .unwrap_or((rect.right as u32, rect.bottom as u32, 0.));
        glass.resize(self, w, h, r)?;
        glass.highlight(0.26)?;
        *slot = Some(glass);
        Ok(brush)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lens_has_clear_center_and_directional_rim() {
        assert_eq!(profile(0., 0., [30.; 2], 18., 1.), (0, 0));
        let (edge, top) = profile(0., -29., [30.; 2], 18., 1.);
        let (_, bottom) = profile(0., 29., [30.; 2], 18., 1.);
        assert!(edge > 0x80000000 && top > bottom);
        assert_eq!(
            profile(0., -29., [30.; 2], 18., 1.),
            profile(0., -58., [60.; 2], 36., 2.)
        );
    }
}
