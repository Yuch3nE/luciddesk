//! Shortcut detection and the system link overlay shared by panels, search and drags.
use super::{
    PaneApp, assets::Pixels, canvas::DrawPass, interface_flags::SHORTCUT_ARROWS,
    scaled_icons::Scaler,
};
use luciddesk_shell::{ShellApartment, ShellEntry};
use std::{
    cell::RefCell,
    path::Path,
    sync::{Arc, Weak, mpsc},
};
use windows::canvas::{Bitmap, Rect};
#[cfg(test)]
use windows::{
    Win32::UI::{
        Controls::IImageList,
        Shell::{
            IDO_SHGIOI_LINK, SHGetIconOverlayIndexW, SHGetImageList, SHIL_EXTRALARGE, SHIL_JUMBO,
            SHIL_LARGE, SHIL_SMALL,
        },
    },
    core::Owned,
};

pub(super) fn has_extension(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        ["lnk", "url", "website"]
            .iter()
            .any(|suffix| ext.eq_ignore_ascii_case(suffix))
    })
}

pub(super) fn is_shortcut(entry: &ShellEntry) -> bool {
    // Shell may report a link to a folder as a folder. Only exclude real directories.
    entry.attributes.filesystem_directory != Some(true)
        && (entry.attributes.link || entry.identity.file_system_path().is_some_and(has_extension))
}

// Shell supplies an entire transparent icon cell for each size. Keep the
// bottom-left anchor (including any inset), trimming only empty rows/columns.
struct Overlay {
    cell: u32,
    pixels: Arc<Pixels>,
}

impl Overlay {
    fn from_cell(image: &Pixels) -> Option<Self> {
        let cell = image.width;
        if cell == 0 || image.height != cell {
            return None;
        }
        let rows = image.data.chunks_exact(cell as usize * 4);
        let side = rows
            .clone()
            .rev()
            .enumerate()
            .filter_map(|(y, row)| {
                let x = row
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .rposition(|pixel| pixel[3] != 0)?;
                Some(x.max(y) + 1)
            })
            .max()?;
        let mut data = Vec::with_capacity(side * side * 4);
        for row in rows.skip(cell as usize - side) {
            data.extend_from_slice(&row[..side * 4]);
        }
        Some(Self {
            cell,
            pixels: Arc::new(Pixels {
                width: side as u32,
                height: side as u32,
                data,
            }),
        })
    }

    fn load() -> Vec<Self> {
        let mut overlays: Vec<_> = luciddesk_shell::icons::shortcut_overlays()
            .iter().filter_map(Self::from_cell).collect();
        overlays.sort_by_key(|overlay| overlay.cell);
        overlays
    }
}

enum Source {
    Off,
    Reload,
    Loading(mpsc::Receiver<Vec<Overlay>>),
    Ready(Vec<Overlay>),
}

thread_local! {
    static SOURCE: RefCell<Source> = const { RefCell::new(Source::Off) };
}

// A new Shell or a reset of the system image lists can change the artwork.
// The next runtime wake will reload it if needed. Coalesce repeated notices.
pub(super) fn invalidate() {
    SOURCE.with_borrow_mut(|source| {
        if matches!(source, Source::Ready(_)) {
            *source = Source::Reload;
        }
    });
}

// Idle runtime wakes must not rescan the workspace for per-panel overrides.
pub(super) fn poll(app: &PaneApp) {
    if SOURCE.with_borrow(|s| matches!(s, Source::Loading(_) | Source::Reload)) {
        sync(app);
    }
}

// The first Shell lookup can take tens of milliseconds. Only the pixels
// cross threads. The normal runtime wake drains completion without a timer.
pub(super) fn sync(app: &PaneApp) {
    let repaint = SOURCE.with_borrow_mut(|source| {
        let enabled = app.workspace.panels().iter().any(|panel| {
            !panel.is_monitor() && SHORTCUT_ARROWS.resolve(panel.display_overrides().shortcut_arrows)
        });
        if !enabled {
            *source = Source::Off;
            return false;
        }
        match source {
            Source::Off | Source::Reload => {
                let (sender, receiver) = mpsc::channel();
                let wake = app.wake.clone();
                let worker = std::thread::Builder::new()
                    .name("shortcut-overlay".into())
                    .spawn(move || {
                        let _done = wake.on_drop();
                        let sender = sender;
                        if let Ok(_sta) = ShellApartment::initialize_sta() {
                            let _ = sender.send(Overlay::load());
                        }
                    });
                *source = if worker.is_ok() {
                    Source::Loading(receiver)
                } else {
                    Source::Ready(Vec::new())
                };
                false
            }
            Source::Loading(receiver) => {
                let overlays = match receiver.try_recv() {
                    Ok(items) => items,
                    Err(mpsc::TryRecvError::Empty) => return false,
                    Err(mpsc::TryRecvError::Disconnected) => Vec::new(),
                };
                *source = Source::Ready(overlays);
                true
            }
            Source::Ready(_) => false,
        }
    });
    if repaint {
        for view in &app.views {
            super::window::common::invalidate(view.window.hwnd().cast());
        }
    }
}

// Limit the source cell to the desktop's large-icon size at the current DPI.
// At 150% a 72px icon uses the native arrow from the 48px cell. Selecting
// the cell before resampling preserves its thinner strokes and border.
pub(super) fn pixels_for_icon(icon_px: u32, scale: f32) -> Option<Arc<Pixels>> {
    const LARGE_ICON_DIP: f32 = 32.0;
    let large_cell = (LARGE_ICON_DIP * scale).round() as u32;
    pixels(icon_px.min(large_cell))
}

pub(super) fn pixels(extent: u32) -> Option<Arc<Pixels>> {
    if extent == 0 {
        return None;
    }
    let (image, side) = SOURCE.with_borrow(|source| {
        let Source::Ready(items) = source else {
            return None;
        };
        let item = items
            .iter()
            .find(|item| item.cell >= extent)
            .or_else(|| items.last())?;
        let side = (extent
            .checked_mul(item.pixels.width)?
            .checked_add(item.cell / 2)?
            / item.cell)
            .max(1);
        Some((Arc::clone(&item.pixels), side))
    })?;
    Scaler::default().cached(&image, side, side).ok()
}

#[cfg(test)]
pub(super) fn active_for_test() -> bool {
    SOURCE.with_borrow(|s| !matches!(s, Source::Off))
}

#[cfg(test)]
pub(super) fn load_for_test() {
    SOURCE.set(Source::Ready(Overlay::load()));
}

// One texture per rendering context, shared by all visible shortcuts.
#[derive(Default)]
pub(super) struct Arrow(Option<(Weak<Pixels>, Bitmap)>);

impl Arrow {
    pub(super) fn draw(
        &mut self,
        target: &DrawPass<'_>,
        slot: Rect,
        scale: f32,
        hidden: bool,
    ) -> windows::core::Result<()> {
        let extent = (slot.width().min(slot.height()) * scale).round() as u32;
        let Some(image) = pixels_for_icon(extent, scale) else {
            return Ok(());
        };
        let bitmap = match &mut self.0 {
            Some((key, bitmap)) if key.as_ptr() == Arc::as_ptr(&image) => bitmap,
            cache => {
                let bitmap = target.create_bitmap(&image.data, image.width, image.height)?;
                &mut cache.insert((Arc::downgrade(&image), bitmap)).1
            }
        };
        let side = image.width as f32 / scale;
        let snap = |v: f32| (v * scale).round() / scale;
        let tile = Rect::from_xywh(snap(slot.left), snap(slot.bottom) - side, side, side);
        target.draw_bitmap(bitmap, &tile, if hidden { 0.5 } else { 1.0 });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pane::{canvas, drag_drop::image, native_graphics::gpu_device, test_support};
    use windows::canvas::ColorF;

    #[test]
    fn trimming_preserves_inset_and_empty_overlays_stay_hidden() {
        let mut cell = Pixels {
            width: 32,
            height: 32,
            data: vec![0; 32 * 32 * 4],
        };
        assert!(Overlay::from_cell(&cell).is_none());
        let offset = (26 * 32 + 2) * 4;
        cell.data[offset..offset + 4].copy_from_slice(&[44, 22, 11, 80]);
        let overlay = Overlay::from_cell(&cell).unwrap();
        assert_eq!(overlay.pixels.width, 6);
        let mut result = Pixels {
            width: 32,
            height: 32,
            data: vec![0; 32 * 32 * 4],
        };
        image::overlay(&mut result, &overlay.pixels, 0, 32 - overlay.pixels.height);
        assert!(result.data == cell.data);
    }

    #[test]
    fn shortcut_overlay_matches_shell_compositing_at_each_native_size() {
        let _sta = test_support::apartment();
        let device = gpu_device().unwrap();
        load_for_test();
        let slot = unsafe { SHGetIconOverlayIndexW(None, IDO_SHGIOI_LINK.cast_signed()) };
        assert!((1..=15).contains(&slot));
        for kind in [SHIL_SMALL, SHIL_LARGE, SHIL_EXTRALARGE, SHIL_JUMBO] {
            let list = unsafe { SHGetImageList::<IImageList>(kind.cast_signed()).unwrap() };
            let get = |flags| {
                let icon = unsafe { Owned::new(list.GetIcon(0, flags).unwrap()) };
                luciddesk_shell::icons::icon_pixels(*icon).unwrap()
            };
            let mut base = get(0);
            // Have Windows apply the mask itself as an independent reference.
            let reference = get((slot as u32) << 8);
            let edge = base.width;
            let offscreen = canvas::Offscreen::new(&device, edge, edge).unwrap();
            let mut arrow = Arrow::default();
            for (scale, large_cell) in [(1.0, 32), (1.25, 40), (1.5, 48), (1.75, 56), (2.0, 64)] {
                // Desktop icons can be larger than the Shell cell used for their link overlay.
                let desktop = (edge > large_cell).then(|| {
                    let mut icon = base.clone();
                    let badge = pixels(large_cell).unwrap();
                    image::overlay(&mut icon, &badge, 0, edge - badge.height);
                    icon
                });
                let expected = desktop.as_ref().unwrap_or(&reference);
                canvas::draw(&offscreen.target, scale, |frame| {
                    frame.clear(ColorF::new(0., 0., 0., 0.));
                    let bitmap = frame.create_bitmap(&base.data, edge, edge)?;
                    let side = edge as f32 / scale;
                    let cell = Rect::from_xywh(0., 0., side, side);
                    frame.draw_bitmap(&bitmap, &cell, 1.);
                    arrow.draw(frame, cell, scale, false)
                })
                .unwrap();
                let actual = offscreen.pixels().unwrap();
                let delta = actual
                    .iter()
                    .zip(&expected.data)
                    .map(|(a, b)| a.abs_diff(*b))
                    .max()
                    .unwrap();
                assert!(
                    delta <= 2,
                    "Shell and D2D differ by {delta} at {edge}px scale {scale}"
                );
            }
            let badge = pixels(edge).unwrap();
            image::overlay(&mut base, &badge, 0, edge - badge.height);
            assert!(
                base.data
                    .iter()
                    .zip(&reference.data)
                    .all(|(a, b)| a.abs_diff(*b) <= 2)
            );
        }
    }
}
