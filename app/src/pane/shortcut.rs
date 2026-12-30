//! Shortcut detection and the optional overlay shared by panels and search.
use super::canvas::{DrawPass, inside_edge};
use luciddesk_shell::ShellEntry;
use std::path::Path;
use windows::canvas::{ColorF, Rect, RoundedRect, Vector2};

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

pub(super) fn arrow_size(size: f32, scale: f32) -> f32 {
    ((size * 0.36).max(9.0).min(size) * scale).round() / scale
}

pub(super) fn draw_arrow(
    target: &DrawPass<'_>,
    slot: Rect,
    scale: f32,
    hidden: bool,
) -> windows::core::Result<()> {
    let extent = (slot.right - slot.left).min(slot.bottom - slot.top);
    let snap = |v: f32| (v * scale).round() / scale;
    let side = arrow_size(extent, scale);
    let tile = Rect::from_xywh(snap(slot.left), snap(slot.bottom) - side, side, side);
    paint(target, tile, scale, hidden)
}

pub(super) fn paint(
    target: &DrawPass<'_>,
    tile: Rect,
    scale: f32,
    hidden: bool,
) -> windows::core::Result<()> {
    let side = tile.right - tile.left;
    let px = 1.0 / scale;
    if side < 5.0 * px {
        return Ok(());
    }
    let snap = |v: f32| (v * scale).round() / scale;
    let (x, y) = (tile.left, tile.top);
    let radius = side * 0.18;
    let alpha = if hidden { 0.5 } else { 1.0 };
    let fill = target.cached_solid_brush(ColorF::new(0.98, 0.99, 1.0, alpha))?;
    let edge = target.cached_solid_brush(ColorF::new(0.12, 0.22, 0.38, 0.42 * alpha))?;
    let ink = target.cached_solid_brush(ColorF::new(0.04, 0.33, 0.72, alpha))?;
    target.fill_rounded_rect(&RoundedRect::uniform(tile, radius), fill.as_ref());
    target.draw_rounded_rect(&inside_edge(tile, radius, px), edge.as_ref(), px);

    // Align the two flat edges of the arrowhead to physical pixels.
    let inset = snap(side * 0.20);
    let stroke = snap(side * 0.12).max(px);
    let tip = Vector2::new(x + side - inset - stroke * 0.5, y + inset + stroke * 0.5);
    let tail = Vector2::new(x + inset + stroke * 0.5, y + side - inset - stroke * 0.5);
    let arm = snap(side * 0.40);
    target.draw_line(tail, tip, ink.as_ref(), stroke);
    target.draw_line(
        Vector2::new(x + side - inset - arm, tip.y),
        Vector2::new(x + side - inset, tip.y),
        ink.as_ref(),
        stroke,
    );
    target.draw_line(
        tip,
        Vector2::new(tip.x, y + inset + arm),
        ink.as_ref(),
        stroke,
    );
    Ok(())
}
