//! Only geometry changes remeasure the grid. Scroll animation and new images
//! update visible positions and texture residency without reshaping labels.
use super::{GroupModel, assets, formats::FontKey, tabview::ScrollMotion};
use crate::pane::layout::{Grid, HEADER};
use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::Instant;
use windows::canvas::Bitmap;

const MAX_BUFFERED_IMAGES: usize = 64;

// An icon can be shared by many cells. A single visible occurrence wins
// over all appearances in the surrounding band, regardless of scan order.
#[derive(Default)]
enum Residency {
    #[default]
    Outside,
    Nearby,
    Visible,
}

pub(super) struct ImageBitmap {
    // The weak reference prevents reuse of the address used as our map key.
    _source: Weak<assets::Pixels>,
    pub bitmap: Bitmap,
    pub size: (u32, u32),
    pub extent: f32,
    residency: Residency,
}

impl ImageBitmap {
    pub(super) fn new(
        source: &Arc<assets::Pixels>,
        bitmap: Bitmap,
        size: (u32, u32),
        extent: f32,
    ) -> Self {
        Self {
            _source: Arc::downgrade(source),
            bitmap,
            size,
            extent,
            residency: Residency::Outside,
        }
    }

    fn observe(&mut self, visible: bool) {
        if visible {
            self.residency = Residency::Visible;
        } else if matches!(self.residency, Residency::Outside) {
            self.residency = Residency::Nearby;
        }
    }

    fn retain(&mut self, spare: &mut usize) -> bool {
        // Clear the mark for the next viewport scan. Between scans all
        // textures remain usable without writing to the map on cache hits.
        match std::mem::take(&mut self.residency) {
            Residency::Visible => true,
            Residency::Nearby if *spare > 0 => {
                *spare -= 1;
                true
            }
            _ => false,
        }
    }
}

#[derive(PartialEq)]
enum ViewMode {
    List,
    Icons { fixed: bool, free: bool },
}

#[derive(PartialEq)]
struct LayoutKey {
    width: u32,
    height: u32,
    scale: f32,
    mode: ViewMode,
    folder: bool,
    icon_size: f32,
    grid_scale: f32,
    icon_display: luciddesk_core::IconDisplay,
    items: (usize, usize, u64),
    tab: luciddesk_core::PanelId,
    font: FontKey,
}

#[derive(PartialEq)]
pub(super) struct ViewportKey {
    layout: LayoutKey,
    scroll: usize,
    scroll_x: f32,
    image_revision: u64,
}

impl ViewportKey {
    pub fn new(width: u32, height: u32, scale: f32, model: &GroupModel) -> Self {
        Self {
            layout: LayoutKey {
                width,
                height,
                scale,
                mode: if model.is_list() {
                    ViewMode::List
                } else {
                    ViewMode::Icons {
                        fixed: model.fixed_grid,
                        free: model.free_layout,
                    }
                },
                folder: model.folder.is_some(),
                icon_size: model.icon_size,
                grid_scale: model.options.grid_scale,
                icon_display: model.icon_display,
                items: (
                    model.items.as_ptr() as usize,
                    model.items.len(),
                    model.items_revision,
                ),
                tab: model.active_tab,
                font: FontKey::current(),
            },
            scroll: model.scroll,
            scroll_x: model.scroll_x,
            image_revision: model.image_revision,
        }
    }

    pub fn font(&self) -> FontKey {
        self.layout.font
    }
}

struct Snapshot {
    key: ViewportKey,
    grid: Grid,
    position: f32,
}

#[derive(Default)]
pub(super) struct Viewport {
    snapshot: Option<Snapshot>,
    motion: ScrollMotion,
    pub visible_items: Vec<(usize, f32, f32)>,
    pub images: HashMap<usize, ImageBitmap>,
    pub scaler: crate::pane::scaled_icons::Scaler,
    #[cfg(test)]
    pub image_uploads: usize,
}

impl Viewport {
    pub fn reset(&mut self) {
        self.images.clear();
        self.scaler = crate::pane::scaled_icons::Scaler::default();
        self.snapshot = None;
        self.visible_items.clear();
    }

    pub fn frame_scroll(&self) -> Option<f32> {
        self.snapshot.as_ref().map(|s| s.position)
    }

    pub fn matches(&self, key: &ViewportKey) -> bool {
        self.snapshot.as_ref().is_some_and(|s| s.key == *key)
    }

    pub fn sample_scroll(&mut self, key: &ViewportKey, now: Instant, animate: bool) -> (f32, bool) {
        let continuous = animate
            && self
                .snapshot
                .as_ref()
                .is_some_and(|s| s.key.layout == key.layout);
        self.motion.sample(key.scroll as f32, now, continuous)
    }

    pub fn sync(
        &mut self,
        key: ViewportKey,
        model: &GroupModel,
        scroll_visual: f32,
    ) -> (Grid, bool, f32) {
        let list = matches!(key.layout.mode, ViewMode::List);
        let width_dip = key.layout.width as f32 / key.layout.scale;
        let height_dip = key.layout.height as f32 / key.layout.scale;
        let grid = match &self.snapshot {
            Some(previous)
                if previous.position.to_bits() == scroll_visual.to_bits()
                    && previous.key == key =>
            {
                return (
                    previous.grid,
                    true,
                    model.content_shift(previous.grid, scroll_visual),
                );
            }
            Some(previous)
                if previous.key.scroll == key.scroll && previous.key.layout == key.layout =>
            {
                previous.grid
            }
            _ => model.grid(width_dip, height_dip),
        };
        let content_dy = model.content_shift(grid, scroll_visual);
        self.snapshot = Some(Snapshot {
            key,
            grid,
            position: scroll_visual,
        });
        self.visible_items.clear();
        if height_dip <= HEADER + 1.0 {
            self.images.clear();
            return (grid, false, content_dy);
        }
        // Retain already-uploaded textures one cell beyond the viewport. Do not
        // pre-upload hidden icons; cap the spare cache even for overlapping items
        // in free layouts, while never evicting a currently visible texture.
        let visible_top = if list { grid.content_top } else { HEADER };
        // Project this frame back into the target's coordinates. A Home/End
        // jump must never enqueue textures for the entire intervening list.
        let live_top = visible_top - content_dy;
        let live_bottom = height_dip - content_dy;
        let scan_top = live_top - grid.cell_height;
        let scan_bottom = live_bottom + grid.cell_height;
        for index in model.visible_indices(grid, scan_top, scan_bottom) {
            let (x, y) = model.cell(grid, index);
            if y + grid.cell_height * 2.0 <= scan_top
                || y >= scan_bottom
                || x + grid.cell_width <= 6.0 - grid.cell_width
                || x >= width_dip - 6.0 + grid.cell_width
            {
                continue;
            }
            let visible = x + grid.cell_width > 6.0
                && x < width_dip - 6.0
                && y + grid.cell_height > live_top
                && y < live_bottom;
            if visible {
                self.visible_items.push((index, x, y));
            }
            if let Some(image) = &model.items[index].image
                && let Some(cached) = self.images.get_mut(&(Arc::as_ptr(image) as usize))
            {
                cached.observe(visible);
            }
        }
        let mut spare = MAX_BUFFERED_IMAGES;
        self.images.retain(|_, image| image.retain(&mut spare));
        (grid, false, content_dy)
    }
}
