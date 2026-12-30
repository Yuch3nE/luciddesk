//! Viewport-owned D2D bitmaps and pixel-aligned placeholders.
use super::{
    Frame, Rect, Result, RoundedRect, Vector2, assets, canvas,
    viewport::{ImageBitmap, Viewport},
};
use crate::pane::canvas::{inside_edge, snap_rect};
use crate::pane::Item;
use std::{collections::hash_map::Entry, sync::Arc};

impl Frame<'_, '_> {
    fn bitmap<'a>(
        &mut self,
        view: &'a mut Viewport,
        image: &Arc<assets::Pixels>,
    ) -> Result<Option<(&'a windows::canvas::Bitmap, (u32, u32))>> {
        let extent = self.layout.grid.icon_size * self.scale;
        let slot = view.images.entry(Arc::as_ptr(image) as usize);
        match slot {
            Entry::Occupied(entry) if entry.get().extent.to_bits() == extent.to_bits() => {
                let hit = entry.into_mut();
                return Ok(Some((&hit.bitmap, hit.size)));
            }
            _ => {}
        }
        let size = image.icon_dimensions(extent);
        match slot {
            Entry::Occupied(entry) if entry.get().size == size => {
                let hit = entry.into_mut();
                hit.extent = extent;
                return Ok(Some((&hit.bitmap, size)));
            }
            _ if self.uploads_left == 0 => {
                // Reuse the old bitmap at the new size until we can upload the replacement.
                self.playing = true;
                return Ok(match slot {
                    Entry::Occupied(entry) => Some((&entry.into_mut().bitmap, size)),
                    Entry::Vacant(_) => None,
                });
            }
            _ => {}
        }
        let pixels = view.scaler.cached(image, size.0, size.1)?;
        let bitmap = self.target.create_bitmap(
            &pixels.data,
            pixels.width,
            pixels.height,
        )?;
        self.uploads_left -= 1;
        #[cfg(test)]
        {
            view.image_uploads += 1;
        }
        let entry = slot
            .insert_entry(ImageBitmap::new(image, bitmap, size, extent))
            .into_mut();
        Ok(Some((&entry.bitmap, size)))
    }

    pub(super) fn icon(&mut self, view: &mut Viewport, item: &Item, x: f32, y: f32) -> Result<()> {
        let grid = self.layout.grid;
        let list = self.model.is_list();
        let origin = |width, height| {
            let (dx, dy) = grid.icon_origin(list, width, height);
            (x + dx, y + dy)
        };
        let (left, top) = origin(grid.icon_size, grid.icon_size);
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
        let slot = if let Some(image) = &item.image
            && let Some((bitmap, (width, height))) = self.bitmap(view, image)?
        {
            let (iw, ih) = (width as f32 / scale, height as f32 / scale);
            let (left, top) = origin(iw, ih);
            let slot = Rect::from_xywh(snap(left), snap(top), iw, ih);
            self.target.draw_bitmap(bitmap, &slot, if hidden { 0.5 } else { 1.0 });
            slot
        } else if !item.details.defer_placeholder {
            let (fill, edge) = if hidden {
                (self.colors.hidden_fill, self.colors.hidden_edge)
            } else {
                (self.colors.placeholder_fill, self.colors.placeholder_edge)
            };
            let slot = Rect::from_xywh(snap(left), snap(top), grid.icon_size, grid.icon_size);
            draw_placeholder(self.target, slot, item.details.folder, fill, edge, scale);
            slot
        } else {
            return Ok(());
        };
        if item.details.shortcut && crate::pane::interface_flags::SHORTCUT_ARROWS.get() {
            crate::pane::shortcut::draw_arrow(self.target, slot, scale, hidden)?;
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
    let radius = size * 0.06;
    let part = |left: f32, top: f32, width: f32, height: f32| {
        let rect = Rect::from_xywh(x + left * size, y + top * size, width * size, height * size);
        target.fill_rounded_rect(&RoundedRect::uniform(rect, radius), fill);
        let outline = inside_edge(snap_rect(rect, scale), radius, stroke);
        target.draw_rounded_rect(&outline, edge, stroke);
    };
    if folder {
        part(0.10, 0.22, 0.38, 0.22);
        part(0.10, 0.34, 0.80, 0.48);
    } else {
        part(0.22, 0.10, 0.56, 0.80);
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
