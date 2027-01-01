use super::{Bounds, Tone, mix_tones};
use crate::control_style::{self as style, Palette};

#[derive(Clone, Copy)]
pub enum Alignment {
    Center,
    SelectedCenter,
    Leading,
    Icon,
    ActionIcon,
    Supporting,
    Pill,
}

pub trait Canvas {
    type Error;

    fn fill(&mut self, bounds: Bounds, radius: f32, tone: Tone);
    fn fill_rgb(&mut self, bounds: Bounds, radius: f32, rgb: [f32; 3]) -> Result<(), Self::Error>;
    fn fill_rgba(&mut self, bounds: Bounds, radius: f32, rgba: [f32; 4]) {
        if rgba[3] >= 0.99 {
            let _ = self.fill_rgb(bounds, radius, [rgba[0], rgba[1], rgba[2]]);
        }
    }
    fn stroke(&mut self, bounds: Bounds, radius: f32, thickness: f32, tone: Tone);
    fn stroke_rgb(
        &mut self,
        bounds: Bounds,
        radius: f32,
        thickness: f32,
        _rgb: [f32; 3],
    ) -> Result<(), Self::Error> {
        self.stroke(bounds, radius, thickness, Tone::Border);
        Ok(())
    }
    fn stroke_rgba(&mut self, bounds: Bounds, radius: f32, thickness: f32, rgba: [f32; 4]) {
        if rgba[3] >= 0.99 {
            let _ = self.stroke_rgb(bounds, radius, thickness, [rgba[0], rgba[1], rgba[2]]);
        } else {
            self.stroke(bounds, radius, thickness, Tone::Border);
        }
    }
    fn elevation_border(
        &mut self,
        bounds: Bounds,
        radius: f32,
        kind: style::ElevationKind,
        hover: f32,
        press: f32,
    ) {
        match kind {
            style::ElevationKind::Accent => {}
            style::ElevationKind::Control | style::ElevationKind::TextField => {
                self.stroke_between(
                    bounds,
                    radius,
                    1.0,
                    Tone::Border,
                    Tone::HoverBorder,
                    hover.max(press),
                );
            }
        }
    }
    fn fill_circle(&mut self, _cx: f32, _cy: f32, _radius: f32, _rgba: [f32; 4]) {}
    fn stroke_circle(
        &mut self,
        _cx: f32,
        _cy: f32,
        _radius: f32,
        _thickness: f32,
        _rgba: [f32; 4],
    ) {
    }
    fn icon_transformed(
        &mut self,
        bounds: Bounds,
        glyph: &str,
        tone: Tone,
        dx: f32,
        dy: f32,
        _radians: f32,
    ) {
        self.text(
            Bounds::new(bounds.x + dx, bounds.y + dy, bounds.width, bounds.height),
            glyph,
            Alignment::Icon,
            tone,
        );
    }
    fn text(&mut self, bounds: Bounds, label: &str, alignment: Alignment, tone: Tone);
    fn palette(&self) -> &Palette;
    fn translucent_fills(&self) -> bool {
        false
    }

    fn stroke_between(
        &mut self,
        bounds: Bounds,
        radius: f32,
        thickness: f32,
        from: Tone,
        to: Tone,
        progress: f32,
    ) {
        if progress <= 0.0 || progress >= 1.0 {
            self.stroke(
                bounds,
                radius,
                thickness,
                if progress <= 0.0 { from } else { to },
            );
            return;
        }
        let rgb = mix_tones(from, to, self.palette(), progress);
        if self.stroke_rgb(bounds, radius, thickness, rgb).is_err() {
            self.stroke(
                bounds,
                radius,
                thickness,
                if progress < 0.5 { from } else { to },
            );
        }
    }

    fn fill_between(&mut self, bounds: Bounds, radius: f32, from: Tone, to: Tone, progress: f32) {
        if progress <= 0.0 || progress >= 1.0 {
            self.fill(bounds, radius, if progress <= 0.0 { from } else { to });
            return;
        }
        let rgb = mix_tones(from, to, self.palette(), progress);
        if self.fill_rgb(bounds, radius, rgb).is_err() {
            self.fill(bounds, radius, if progress < 0.5 { from } else { to });
        }
    }
}
