//! One mutable glass brush per visual. Only the immutable edge tile is shared.
use super::{MaterialResources, coverage, fallback_tint, rim::RimKey};
use crate::composition::NineGridTexture;
use std::{rc::Rc, sync::Arc};
use windows::{
    UI::{
        Color,
        Composition::{CompositionBrush, CompositionColorBrush, CompositionEffectBrush},
    },
    core::{HSTRING, Interface, Result},
};

/// A veil selects a frosted host backdrop. Without one, the initial body
/// is the translucent tint that remains visible until a source is ready.
#[derive(Clone, Copy)]
pub struct GlassStyle {
    pub strength: u8,
    pub dark: bool,
    pub veil: Option<Color>,
}

impl GlassStyle {
    fn tint(self) -> Color {
        self.veil
            .unwrap_or_else(|| fallback_tint(self.dark, self.strength))
    }

    fn opacity(self) -> Color {
        Color {
            A: coverage(self.strength),
            R: 255,
            G: 255,
            B: 255,
        }
    }
}

/// Holds the inputs of one plate, including the surface behind its nine-grid brush.
pub struct GlassPlate {
    resources: Rc<MaterialResources>,
    style: GlassStyle,
    key: RimKey,
    rim: Arc<NineGridTexture>,
    coverage: CompositionColorBrush,
    tint: CompositionColorBrush,
    clear: CompositionBrush,
    source: Option<CompositionBrush>,
    mask: Option<CompositionBrush>,
    effect: CompositionEffectBrush,
    brush: CompositionBrush,
}

impl GlassPlate {
    /// # Errors
    /// Returns a composition error if the body, mask or rim cannot be installed.
    pub fn new(
        resources: Rc<MaterialResources>,
        style: GlassStyle,
        size: [u32; 2],
        radius: f32,
        scale: f32,
        mask_in_effect: bool,
    ) -> Result<Self> {
        let compositor = resources.compositor();
        let (clear, tint) = if let Some(color) = style.veil {
            resources.frosted_glass(color)?
        } else {
            let fill = compositor.CreateColorBrushWithColor(style.tint())?;
            (fill.cast()?, fill)
        };
        let coverage = compositor.CreateColorBrushWithColor(style.opacity())?;
        let mask = mask_in_effect
            .then(|| resources.opaque_mask())
            .transpose()?;
        let key = RimKey::new(size, radius, scale, style);
        let rim = resources.rims.texture(compositor, key)?;
        let effect = resources.glass_plate(&clear, &coverage, mask.as_ref())?;
        effect.SetSourceParameter(&HSTRING::from("Rim"), rim.brush())?;
        Ok(Self {
            resources,
            style,
            key,
            rim,
            coverage,
            tint,
            clear,
            source: None,
            mask,
            brush: effect.cast()?,
            effect,
        })
    }

    #[must_use]
    pub fn brush(&self) -> &CompositionBrush {
        &self.brush
    }

    #[must_use]
    pub fn style(&self) -> GlassStyle {
        self.style
    }

    /// Keep the outgoing texture alive until its crossfade completes.
    #[must_use]
    pub fn rim(&self) -> &Arc<NineGridTexture> {
        &self.rim
    }

    #[must_use]
    pub fn source(&self) -> Option<&CompositionBrush> {
        self.source.as_ref()
    }

    fn set_rim(&mut self, key: RimKey) -> Result<()> {
        if key != self.key {
            let rim = self
                .resources
                .rims
                .texture(self.resources.compositor(), key)?;
            self.effect
                .SetSourceParameter(&HSTRING::from("Rim"), rim.brush())?;
            self.rim = rim;
            self.key = key;
        }
        Ok(())
    }

    /// # Errors
    /// Returns an error if replacing the edge texture fails.
    pub fn resize(&mut self, size: [u32; 2], radius: f32, scale: f32) -> Result<()> {
        self.set_rim(RimKey::new(size, radius, scale, self.style))
    }

    /// Reuse this brush for a slider or theme change. Returns false if the
    /// new style needs a different kind of body.
    ///
    /// # Errors
    /// Returns an error if the rim or a color input cannot be updated.
    pub fn restyle(&mut self, style: GlassStyle) -> Result<bool> {
        if self.style.veil.is_some() != style.veil.is_some() {
            return Ok(false);
        }
        self.set_rim(self.key.themed(style.dark))?;
        self.coverage.SetColor(style.opacity())?;
        self.tint.SetColor(style.tint())?;
        self.style = style;
        Ok(true)
    }

    /// Passing None restores the original tint or frosted backdrop.
    ///
    /// # Errors
    /// Returns an error if the composition graph rejects the new source.
    pub fn set_source(&mut self, source: Option<&CompositionBrush>) -> Result<()> {
        if self.source.as_ref() != source {
            self.effect
                .SetSourceParameter(&HSTRING::from("Body"), source.unwrap_or(&self.clear))?;
            self.source = source.cloned();
        }
        Ok(())
    }

    /// Prepare a second plate for a crossfade, leaving the displayed source intact.
    /// Both plates use the same tint, strength and edge texture during the fade.
    ///
    /// # Errors
    /// Returns an error if the replacement graph could not be composed.
    pub fn with_source(&self, source: &CompositionBrush) -> Result<Self> {
        let effect = self
            .resources
            .glass_plate(source, &self.coverage, self.mask.as_ref())?;
        effect.SetSourceParameter(&HSTRING::from("Rim"), self.rim.brush())?;
        Ok(Self {
            resources: Rc::clone(&self.resources),
            style: self.style,
            key: self.key,
            rim: Arc::clone(&self.rim),
            coverage: self.coverage.clone(),
            tint: self.tint.clone(),
            clear: self.clear.clone(),
            mask: self.mask.clone(),
            source: Some(source.clone()),
            brush: effect.cast()?,
            effect,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::composition::{ComApartment, material_resources};

    #[test]
    fn plates_share_only_the_tile_and_replacements_leave_the_old_body_intact() {
        let _sta = ComApartment::enter();
        let resources = material_resources().unwrap();
        let style = GlassStyle {
            strength: 50,
            dark: false,
            veil: None,
        };
        let make =
            || GlassPlate::new(Rc::clone(&resources), style, [220, 128], 8., 1.5, false).unwrap();
        let mut first = make();
        let second = make();
        let weak = Arc::downgrade(first.rim());
        assert!(Arc::ptr_eq(first.rim(), second.rim()));
        assert_ne!(first.coverage, second.coverage);
        assert_ne!(first.tint, second.tint);
        first.resize([300, 260], 8., 1.5).unwrap();
        assert!(
            first
                .restyle(GlassStyle {
                    dark: true,
                    strength: 80,
                    ..style
                })
                .unwrap()
        );
        assert!(Arc::ptr_eq(first.rim(), second.rim()));
        assert_eq!(second.coverage.Color().unwrap(), style.opacity());
        assert_eq!(first.coverage.Color().unwrap().A, coverage(80));
        assert!(
            !first
                .restyle(GlassStyle {
                    veil: Some(Color::default()),
                    ..style
                })
                .unwrap()
        );
        let body = resources.opaque_mask().unwrap();
        let mut next = first.with_source(&body).unwrap();
        assert_ne!(first.brush(), next.brush());
        assert_eq!(next.source(), Some(&body));
        assert!(first.source().is_none());
        next.set_source(None).unwrap();
        assert_eq!(
            next.effect
                .GetSourceParameter(&HSTRING::from("Body"))
                .unwrap(),
            first.clear
        );
        drop((first, second));
        assert!(weak.upgrade().is_some());
        next.resize([300, 260], 9., 1.5).unwrap();
        assert!(weak.upgrade().is_none());
    }
}
