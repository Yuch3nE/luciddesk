//! Viewport-owned D2D bitmaps and pixel-aligned placeholders.
use super::{
    Frame, Rect, Result, RoundedRect, Vector2, assets, canvas, canvas_result,
    viewport::{ImageBitmap, Viewport},
};
use crate::pane::{Item, layout};
use std::{collections::hash_map::Entry, sync::Arc};

impl Viewport {
    fn bitmap(
        &mut self,
        target: &canvas::DrawPass<'_>,
        image: &Arc<assets::Pixels>,
        extent: f32,
        budget: &mut usize,
        playing: &mut bool,
    ) -> Result<Option<(&windows::canvas::Bitmap, (u32, u32))>> {
        let key = Arc::as_ptr(image) as usize;
        let slot = match self.images.entry(key) {
            Entry::Occupied(entry) if entry.get().extent.to_bits() == extent.to_bits() => {
                let hit = entry.into_mut();
                return Ok(Some((&hit.bitmap, hit.size)));
            }
            slot => slot,
        };
        let ratio = extent / image.width.max(image.height) as f32;
        let size = (
            (image.width as f32 * ratio).round().max(1.0) as u32,
            (image.height as f32 * ratio).round().max(1.0) as u32,
        );
        let slot = match slot {
            Entry::Occupied(entry) if entry.get().size == size => {
                let hit = entry.into_mut();
                hit.extent = extent;
                return Ok(Some((&hit.bitmap, size)));
            }
            slot => slot,
        };
        if *budget == 0 {
            // Scale a previously uploaded bitmap until next frame's upload.
            // New icons use their placeholders during this interval.
            *playing = true;
            return Ok(match slot {
                Entry::Occupied(entry) => Some((&entry.into_mut().bitmap, size)),
                Entry::Vacant(_) => None,
            });
        }
        let pixels = self.scaler.cached(image, size.0, size.1)?;
        let bitmap =
            canvas_result(target.create_bitmap(&pixels.data, pixels.width, pixels.height))?;
        *budget -= 1;
        #[cfg(test)]
        {
            self.image_uploads += 1;
        }
        let entry = slot
            .insert_entry(ImageBitmap::new(image, bitmap, size, extent))
            .into_mut();
        Ok(Some((&entry.bitmap, size)))
    }
}

impl Frame<'_, '_> {
    pub(super) fn icon(
        &mut self,
        view: &mut Viewport,
        item: &Item,
        x: f32,
        y: f32,
        budget: &mut usize,
    ) -> Result<()> {
        let grid = self.grid;
        let list = self.model.is_list();
        let (left, top) = if list {
            let inset = if self.model.folder.is_some() {
                layout::FOLDER_LIST_ICON_INSET
            } else {
                5.0
            };
            (x + inset, y + (grid.cell_height - grid.icon_size) * 0.5)
        } else {
            (
                x + (grid.cell_width - grid.icon_size) * 0.5,
                y + grid.icon_top(),
            )
        };
        // Include rounding at the edges. Label-only changes need no lookup.
        if !self.intersects(Rect::from_xywh(
            left - 1.0,
            top - 1.0,
            grid.icon_size + 2.0,
            grid.icon_size + 2.0,
        )) {
            return Ok(());
        }
        let scale = self.scale;
        let snap = |value: f32| (value * scale).round() / scale;
        let hidden = item.details.hidden;
        if let Some(image) = &item.image
            && let Some((bitmap, (width, height))) = view.bitmap(
                self.target,
                image,
                grid.icon_size * scale,
                budget,
                &mut self.playing,
            )?
        {
            let (iw, ih) = (width as f32 / scale, height as f32 / scale);
            let left = if list {
                left
            } else {
                x + (grid.cell_width - iw) * 0.5
            };
            let top = if list {
                y + (grid.cell_height - ih) * 0.5
            } else {
                top + (grid.icon_size - ih) * 0.5
            };
            self.target.draw_bitmap(
                bitmap,
                &Rect::from_xywh(snap(left), snap(top), iw, ih),
                if hidden { 0.5 } else { 1.0 },
            );
        } else if !item.details.defer_placeholder {
            let (fill, edge) = if hidden {
                (self.colors.hidden_fill, self.colors.hidden_edge)
            } else {
                (self.colors.placeholder_fill, self.colors.placeholder_edge)
            };
            draw_placeholder(
                self.target,
                Rect::from_xywh(snap(left), snap(top), grid.icon_size, grid.icon_size),
                item.details.folder,
                fill,
                edge,
                scale,
            );
        }
        Ok(())
    }
}

// A quiet, font-independent silhouette fills the same slot as the real icon.
// It also remains useful when Shell extraction fails; no perpetual loading animation.
fn draw_placeholder(
    target: &canvas::DrawPass<'_>,
    slot: Rect,
    folder: bool,
    fill: &windows::canvas::Brush,
    edge: &windows::canvas::Brush,
    scale: f32,
) {
    let size = slot.right - slot.left;
    let x = slot.left;
    let y = slot.top;
    let stroke = 1.0 / scale;
    let half = stroke * 0.5;
    let snap = |v: f32| (v * scale).round() / scale;
    let shape = |left: f32, top: f32, width: f32, height: f32| RoundedRect {
        rect: Rect::from_xywh(x + left * size, y + top * size, width * size, height * size),
        radius_x: size * 0.06,
        radius_y: size * 0.06,
    };
    let outline = |source: &RoundedRect| {
        let rect = source.rect;
        RoundedRect {
            rect: Rect::from_xywh(
                snap(rect.left) + half,
                snap(rect.top) + half,
                (snap(rect.right) - snap(rect.left) - stroke).max(0.0),
                (snap(rect.bottom) - snap(rect.top) - stroke).max(0.0),
            ),
            radius_x: (source.radius_x - half).max(0.0),
            radius_y: (source.radius_y - half).max(0.0),
        }
    };
    if folder {
        let tab = shape(0.10, 0.22, 0.38, 0.22);
        target.fill_rounded_rect(&tab, fill);
        target.draw_rounded_rect(&outline(&tab), edge, stroke);
        let body = shape(0.10, 0.34, 0.80, 0.48);
        target.fill_rounded_rect(&body, fill);
        target.draw_rounded_rect(&outline(&body), edge, stroke);
    } else {
        let body = shape(0.22, 0.10, 0.56, 0.80);
        target.fill_rounded_rect(&body, fill);
        target.draw_rounded_rect(&outline(&body), edge, stroke);
        for (top, width) in [(0.55, 0.32), (0.69, 0.22)] {
            let line_y = snap(y + size * top) + half;
            target.draw_line(
                Vector2::new(snap(x + size * 0.34), line_y),
                Vector2::new(snap(x + size * (0.34 + width)), line_y),
                edge,
                stroke,
            );
        }
    }
}
