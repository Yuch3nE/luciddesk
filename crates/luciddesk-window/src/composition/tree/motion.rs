//! Animate the root so content, overlays and the material stay synchronized.
use super::VisualTree;
use crate::{composition::time_span, materials::ease_out};
use std::time::Duration;
use windows::{
    UI::Composition::ScalarKeyFrameAnimation,
    core::{HSTRING, Result},
};
use windows_numerics::{Vector2, Vector3};

impl VisualTree {
    /// Stop any pending animation before applying the exact requested opacity.
    ///
    /// # Errors
    /// Returns a composition error if the root cannot be updated.
    pub fn opacity(&self, opacity: f32) -> Result<()> {
        self.root.StopAnimation(&HSTRING::from("Opacity"))?;
        self.root.SetOpacity(opacity)
    }

    fn opacity_curve(
        &self,
        from: Option<f32>,
        to: f32,
        duration: Duration,
        midpoint: Option<(f32, f32)>,
    ) -> Result<ScalarKeyFrameAnimation> {
        let animation = self.compositor().CreateScalarKeyFrameAnimation()?;
        if let Some(start) = from {
            animation.InsertKeyFrame(0.0, start)?;
        }
        if let Some((time, opacity)) = midpoint {
            animation.InsertKeyFrame(time, opacity)?;
            animation.InsertKeyFrame(1., to)?;
        } else {
            animation.InsertKeyFrameWithEasingFunction(1., to, &ease_out(self.compositor())?)?;
        }
        animation.SetDuration(time_span(duration))?;
        Ok(animation)
    }

    /// # Errors
    /// Returns a composition error if the opacity animation cannot start.
    pub fn animate_opacity(&self, from: Option<f32>, to: f32, duration: Duration) -> Result<()> {
        let animation = self.opacity_curve(from, to, duration, None)?;
        self.root.SetOpacity(to)?;
        self.root
            .StartAnimation(&HSTRING::from("Opacity"), &animation)
    }

    /// Fade from zero to one. A supplied midpoint replaces the ease-out curve.
    ///
    /// # Errors
    /// Returns a composition error if the fade cannot start.
    pub fn fade_in(&self, duration: Duration, midpoint: Option<(f32, f32)>) -> Result<()> {
        let animation = self.opacity_curve(Some(0.), 1., duration, midpoint)?;
        self.root
            .StartAnimation(&HSTRING::from("Opacity"), &animation)
    }

    /// Prepare companion visuals with the same curve before starting the root
    /// animation so they all enter in the same compositor commit.
    ///
    /// # Errors
    /// Returns a composition error if the slide cannot start.
    #[expect(
        clippy::cast_precision_loss,
        reason = "Composition uses f32 for physical window offsets"
    )]
    pub fn slide_in<T>(
        &self,
        from_y: i32,
        duration: Duration,
        prepare: impl FnOnce(&ScalarKeyFrameAnimation) -> T,
    ) -> Result<T> {
        const FIRST_SAMPLE: f32 = 0.0325;
        let compositor = self.compositor();
        let animation = compositor.CreateScalarKeyFrameAnimation()?;
        // Use the same split-open curve as the picker, evaluated by Composition.
        let easing = compositor.CreateCubicBezierEasingFunction(
            Vector2 { x: 0.0, y: 0.0 },
            Vector2 { x: 0.0, y: 1.0 },
        )?;
        // Composition advances before presentation. Hold the initial position
        // for the first sample so the steep start of the curve stays visible.
        let start = from_y as f32;
        animation.InsertKeyFrame(0.0, start)?;
        animation.InsertKeyFrame(FIRST_SAMPLE, start)?;
        animation.InsertKeyFrameWithEasingFunction(1.0, 0.0, &easing)?;
        animation.SetDuration(time_span(duration))?;
        let property = HSTRING::from("Offset.Y");
        let companion = prepare(&animation);
        self.root.StartAnimation(&property, &animation)?;
        Ok(companion)
    }

    /// # Errors
    /// Returns an error if the root cannot be returned to its resting position.
    pub fn finish_slide(&self) -> Result<()> {
        self.root.StopAnimation(&HSTRING::from("Offset.Y"))?;
        self.root.SetOffset(Vector3::default())
    }
}
