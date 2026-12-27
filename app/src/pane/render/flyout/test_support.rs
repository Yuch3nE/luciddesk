//! Pixel readback for the menu rendering regression suite.
use super::*;

impl FlyoutRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(in crate::pane) fn flyout_with_bar(
        &self,
        width: u32,
        height: u32,
        scale: f32,
        rows: &[menu::Entry],
        selected: Option<usize>,
        action_bar: Option<&menu::ActionBar>,
        selected_action: Option<usize>,
        native: bool,
        dark: bool,
    ) -> Result<Vec<u8>> {
        let device = crate::pane::native_graphics::gpu_device()?;
        let bitmap = canvas::Offscreen::new(&device, width, height)?;
        let highlights: Vec<_> = (0..rows.len())
            .map(|i| if selected == Some(i) { 1.0 } else { 0.0 })
            .collect();
        let action_highlights: Vec<_> = action_bar.map_or_else(Vec::new, |bar| {
            (0..bar.buttons.len())
                .map(|i| if selected_action == Some(i) { 1.0 } else { 0.0 })
                .collect()
        });
        let metrics = menu::RowMetrics::new(rows, action_bar, action_bar.is_some(), scale);
        self.paint(
            &bitmap.target,
            &FlyoutFrame {
                layout: &self.measure(rows, action_bar, metrics.win11),
                size: (width, height),
                rows,
                highlights: &highlights,
                action_bar,
                action_highlights: &action_highlights,
                metrics,
                native,
                dark,
                immersive: None,
                glass: false,
                composition_clip: false,
            },
            &mut FlyoutShadow::default(),
        )?;
        bitmap.pixels()
    }
}
