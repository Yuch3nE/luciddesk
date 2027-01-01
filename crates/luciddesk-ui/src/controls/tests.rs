use super::*;
use crate::control_style::{self as style, Palette};

#[derive(Default)]
struct RecordingCanvas {
    fills: Vec<(Bounds, Tone)>,
    colors: Vec<(Bounds, [f32; 4])>,
    circles: Vec<(f32, f32, [f32; 4])>,
    glass: bool,
    dark: bool,
    borders: Vec<(f32, Tone)>,
    strokes: Vec<(Bounds, f32)>,
    washes: Vec<Bounds>,
    labels: Vec<(Bounds, Tone)>,
    icons: Vec<String>,
}

impl Canvas for RecordingCanvas {
    fn palette(&self) -> &Palette {
        static LIGHT: Palette = Palette::defaults(false);
        static DARK: Palette = Palette::defaults(true);
        if self.dark { &DARK } else { &LIGHT }
    }
    type Error = std::convert::Infallible;

    fn fill(&mut self, bounds: Bounds, _: f32, tone: Tone) {
        self.fills.push((bounds, tone));
    }

    fn translucent_fills(&self) -> bool {
        self.glass
    }

    fn fill_circle(&mut self, cx: f32, _: f32, radius: f32, rgba: [f32; 4]) {
        self.circles.push((cx, radius, rgba));
    }

    fn fill_rgb(&mut self, bounds: Bounds, _: f32, [r, g, b]: [f32; 3]) -> Result<(), Self::Error> {
        self.colors.push((bounds, [r, g, b, 1.0]));
        Ok(())
    }

    fn stroke(&mut self, bounds: Bounds, _: f32, thickness: f32, tone: Tone) {
        self.strokes.push((bounds, thickness));
        self.borders.push((thickness, tone));
    }

    fn fill_rgba(&mut self, bounds: Bounds, _: f32, rgba: [f32; 4]) {
        self.colors.push((bounds, rgba));
        if rgba[3] >= 0.99 {
            self.washes.push(bounds);
        }
    }

    fn text(&mut self, bounds: Bounds, label: &str, alignment: Alignment, tone: Tone) {
        self.labels.push((bounds, tone));
        if matches!(alignment, Alignment::Icon | Alignment::ActionIcon) {
            self.icons.push(label.into());
        }
    }
}

mod buttons_and_fields;
mod dropdown;
mod links_and_rows;
mod scrollbar;
mod segmented_track;
mod slider;
mod toggle;
mod tone;
