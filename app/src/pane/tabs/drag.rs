//! A held tab stays in its original group until the mouse is released.
use super::*;
use crate::pane::{assets::Pixels, drag_drop::image::DragImage};
use luciddesk_core::PointDip;
use luciddesk_window::{PlacementScreen, control_style::Palette};
use windows_sys::Win32::Foundation::{HWND, SIZE};

mod floating;
#[cfg(test)]
mod tests;

/// Only painting uses these offsets. Pointer hits keep the original geometry,
/// so the gap cannot oscillate underneath a stationary mouse.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::pane) struct Lift {
    pub(in crate::pane) tab: PanelId,
    slot: usize,
    dx: f32,
}

impl Lift {
    pub(in crate::pane) const RISE: f32 = 2.0;

    pub(in crate::pane) fn new(tab: PanelId, slot: usize, dx: f32) -> Self {
        Self { tab, slot, dx }
    }

    pub(in crate::pane) fn arrange(
        self,
        model: &GroupModel,
        strip: &mut TabStrip<'_>,
        width: f32,
        progress: f32,
    ) -> Option<(PanelId, RectDip)> {
        let at = strip.tabs.iter().position(|(id, _)| *id == self.tab)?;
        let start = model.tabs.iter().position(|(id, _)| *id == strip.tabs[0].0)?;
        let gap = self.slot.saturating_sub(start).min(strip.tabs.len());
        let to = gap - usize::from(at < gap);
        let mut lifted = strip.bounds[at];
        if at != to {
            let spacing = strip.bounds[1].x - strip.bounds[0].x - strip.bounds[0].width;
            let shift = lifted.width + spacing;
            if to < at {
                for r in &mut strip.bounds[to..at] {
                    r.x += shift;
                }
            } else {
                for r in &mut strip.bounds[at + 1..=to] {
                    r.x -= shift;
                }
            }
        }
        let inset = layout::HEADER_INSET;
        let right = width - inset - layout::header_right_buttons_width(usize::from(model.tab_left_aligned));
        lifted.x = (lifted.x + self.dx).clamp(inset, (right - lifted.width).max(inset));
        lifted.y -= Self::RISE * progress;
        strip.bounds[at] = lifted;
        Some((self.tab, lifted))
    }
}

/// Use the leading edge, independent of where on the title the press began.
/// A third of the neighbor is enough to start moving it out of the way.
fn reorder_gap(bounds: &[RectDip], at: usize, dx: f32) -> usize {
    let moving = bounds[at];
    if dx > 0.0 {
        let right = moving.x + moving.width + dx;
        at + 1 + bounds[at + 1..].partition_point(|r| right >= r.x + r.width / 3.0)
    } else {
        let left = moving.x + dx;
        bounds[..at].partition_point(|r| left > r.x + r.width * 2.0 / 3.0)
    }
}

/// The slot is a gap in the full group, before removing the dragged tab.
fn insertion(model: &GroupModel, width: f32, x: f32, local: Option<(PanelId, f32)>) -> (usize, f32) {
    let strip = visible_strip(model, width, model.tab_left_aligned);
    let Some((first, _)) = strip.tabs.first() else {
        let (left, span) = layout::title_area(width);
        return if x < left + span / 2.0 { (0, left) } else { (1, left + span) };
    };
    let start = model.tabs.iter().position(|(id, _)| id == first).unwrap();
    let bounds = &strip.bounds;
    let gap = if let Some((tab, grab)) = local
        && let Some(at) = strip.tabs.iter().position(|(id, _)| *id == tab)
    {
        reorder_gap(bounds, at, x - grab)
    } else {
        bounds.partition_point(|r| x >= r.x + r.width / 2.0)
    };
    let line = match (bounds[..gap].last(), bounds.get(gap)) {
        (Some(a), Some(b)) => (a.x + a.width + b.x) / 2.0,
        (Some(a), None) => a.x + a.width,
        _ => bounds[0].x,
    };
    (start + gap, line)
}

#[derive(Clone, Copy, PartialEq)]
struct Marker {
    x: i32,
    y: i32,
    height: i32,
    width: i32,
    color: u32,
}

struct Target {
    active: PanelId,
    slot: usize,
    marker: Marker,
}

fn target(s: &PaneApp, point: POINT, from: PanelId, tab: PanelId, grab: PointDip) -> Option<Target> {
    // Both preview windows are hit-test transparent. Respect occlusion by
    // other applications and panes, including non-tabbable ones.
    let hwnd = unsafe { GetAncestor(WindowFromPoint(point), GA_ROOT) };
    let view = s.views.iter().find(|v| v.window.hwnd().cast() == hwnd)?;
    let mut bounds = RECT::default();
    let dpi = window::common::dpi(hwnd);
    if !s.workspace.panel(view.id)?.supports_tabs()
        || unsafe { GetWindowRect(hwnd, &raw mut bounds) } == 0
        || !header_contains(bounds, dpi, point)
    {
        return None;
    }
    let scale = dpi as f32 / 96.0;
    let model = view.model.borrow();
    let (slot, x) = insertion(
        &model,
        (bounds.right - bounds.left) as f32 / scale,
        (point.x - bounds.left) as f32 / scale,
        (view.id == from).then_some((tab, grab.x)),
    );
    Some(Target {
        active: view.id,
        slot,
        marker: Marker {
            x: bounds.left + (x * scale).round() as i32,
            y: bounds.top + ((layout::HEADER_INSET + 2.0) * scale).round() as i32,
            width: (3.0 * scale).round().max(2.0) as i32,
            height: ((layout::HEADER_BUTTON_SIZE - 4.0) * scale).round().max(4.0) as i32,
            color: Palette::defaults(crate::pane::theme::effective_tab_dark(
                model.backdrop,
                model.dark,
                model.presented_light.unwrap_or(model.dark),
            ))
            .ink,
        },
    })
}

fn placement(rect: RectDip, point: POINT, grab: PointDip, screen: PlacementScreen) -> Destination {
    let scale = screen.scale();
    let work = screen.work;
    let width = (rect.width * scale).round().min((work.right - work.left) as f32);
    let height = (rect.height * scale).round().min((work.bottom - work.top) as f32);
    let x = (point.x as f32 - grab.x * scale).round().clamp(work.left as f32, work.right as f32 - width);
    let y = (point.y as f32 - grab.y * scale).round().clamp(work.top as f32, work.bottom as f32 - height);
    Destination::Desktop {
        logical: RectDip::from_bounds(x / scale, y / scale, width / scale, height / scale),
        physical: RectDip::from_bounds(x, y, width, height),
    }
}

pub(in crate::pane) fn finish(
    state: &Rc<RefCell<PaneApp>>,
    from: PanelId,
    moved: PanelId,
    point: POINT,
    grab: PointDip,
) -> Result<(), String> {
    let s = state.borrow();
    let Some(group) = s.workspace.tab_group(from).filter(|g| g.active == from) else {
        return Ok(());
    };
    let Some(index) = group.members.iter().position(|id| *id == moved) else {
        return Ok(());
    };
    let panel = s.workspace.panel(from).unwrap();
    let destination = match target(&s, point, from, moved, grab) {
        Some(Target { active, slot, .. }) if active == from => {
            let at = slot - usize::from(index < slot);
            let Some(&to) = group.members.get(at).filter(|&&to| to != moved) else {
                return Ok(());
            };
            drop(s);
            return reorder(state, from, moved, to);
        }
        _ if panel.locked() => return Ok(()),
        Some(Target { active, slot, .. }) => Destination::Group { active, slot },
        None => {
            let Some(screen) = PlacementScreen::at(point) else {
                return Ok(());
            };
            placement(panel.rect(), point, grab, screen)
        }
    };
    drop(s);
    relocate(state, moved, destination)
}

pub(in crate::pane) struct Preview {
    owner: HWND,
    tab: PanelId,
    grab: PointDip,
    pub(in crate::pane) lift: Option<Lift>,
    remaining: Option<Rc<RefCell<GroupModel>>>,
    floating: Option<floating::Pane>,
    marker: Option<(Marker, DragImage)>,
}

impl Preview {
    pub(in crate::pane) fn new(owner: HWND, tab: PanelId, grab: PointDip) -> Self {
        Self { owner, tab, grab, lift: None, remaining: None, floating: None, marker: None }
    }

    pub(in crate::pane) fn source(&self) -> Option<Rc<RefCell<GroupModel>>> {
        if self.lift.is_none() { self.remaining.clone() } else { None }
    }

    pub(in crate::pane) fn update(&mut self, s: &PaneApp, from: PanelId, point: POINT) {
        let Some(group) =
            s.workspace.tab_group(from).filter(|g| g.active == from && g.members.contains(&self.tab))
        else {
            return;
        };
        let Some(panel) = s.workspace.panel(from) else {
            return;
        };
        let hit = target(s, point, from, self.tab, self.grab);
        if panel.locked() || hit.as_ref().is_some_and(|t| t.active == from) {
            let mut local = point;
            if unsafe { ScreenToClient(self.owner, &raw mut local) } == 0 {
                return;
            }
            let scale = window::common::scale(self.owner);
            let x = local.x as f32 / scale;
            let slot = match hit {
                Some(t) if t.active == from => t.slot,
                _ => {
                    let Some(view) = s.views.iter().find(|v| v.id == from) else {
                        return;
                    };
                    insertion(
                        &view.model.borrow(),
                        window::common::client(self.owner).right as f32 / scale,
                        x,
                        Some((self.tab, self.grab.x)),
                    )
                    .0
                }
            };
            self.marker = None;
            if let Some(pane) = &mut self.floating {
                pane.hide();
            }
            let lift = Lift::new(self.tab, slot, x - self.grab.x);
            match self.lift.replace(lift) {
                // Returning from a detached preview also restores the page content.
                None if self.remaining.is_some() => window::common::invalidate(self.owner),
                Some(previous) if previous == lift => {}
                _ => {
                    let width = window::common::client(self.owner).right;
                    let header = crate::pane::render::Redraw::header_rect(width, scale);
                    unsafe {
                        InvalidateRect(self.owner, &raw const header, 0);
                    }
                }
            }
            return;
        }

        let Some(screen) = PlacementScreen::at(point) else {
            return;
        };
        let Destination::Desktop { mut physical, .. } = placement(panel.rect(), point, self.grab, screen)
        else {
            return;
        };
        let marker = hit.map(|t| t.marker);
        // Leave the receiving header and insertion point visible, including
        // when the receiving window sits at the bottom of its monitor.
        if let Some(mark) = marker {
            let gap = mark.width * 3;
            let below = (mark.y + mark.height + gap) as f32;
            let above = (mark.y - gap) as f32 - physical.height;
            let work = screen.work;
            physical.y = if below + physical.height <= work.bottom as f32 {
                below
            } else if above >= work.top as f32 {
                above
            } else {
                physical.y
            };
        }
        let starting = self.floating.is_none();
        if starting {
            let next = replacement_tab(group, self.tab).unwrap_or(from);
            let Some(mut remaining) = snapshot(s, from, next) else {
                return;
            };
            remaining.tabs.retain(|(id, _)| *id != self.tab);
            if remaining.tabs.len() == 1 {
                remaining.tabs.clear();
            }
            let Some(mut moved) = snapshot(s, from, self.tab) else {
                return;
            };
            moved.tabs.clear();
            let Some(pane) = floating::Pane::new(moved, physical, screen.scale()) else {
                return;
            };
            self.remaining = Some(Rc::new(RefCell::new(remaining)));
            self.floating = Some(pane);
        }
        if let Some(pane) = &mut self.floating {
            pane.follow(physical, screen.scale(), marker.is_some());
        }
        if self.lift.take().is_some() || starting {
            window::common::invalidate(self.owner);
        }

        if self.marker.as_ref().map(|(m, _)| *m) == marker {
            return;
        }
        self.marker = marker.and_then(|m| {
            let w = m.width.max(2) as u32;
            let h = m.height.max(4) as u32;
            let pad = (w / 2).clamp(1, 3);
            let pixels = marker_pixels(w, h, m.color, pad);
            let total_w = pixels.width as i32;
            let total_h = pixels.height as i32;
            let point = POINT { x: m.x - total_w / 2, y: m.y - pad as i32 };
            let size = SIZE { cx: total_w, cy: total_h };
            DragImage::new(self.owner, &pixels, point, POINT::default(), size).map(|image| (m, image))
        });
    }
}

/// Anti-aliased neutral vertical capsule with a subtle opposite-tone soft halo
/// so cross-panel drop slots stay crisp over dark, light, and glass headers.
fn marker_pixels(width: u32, height: u32, color: u32, pad: u32) -> Pixels {
    let total_w = width + pad * 2;
    let total_h = height + pad * 2;
    let core_c = (color & 255) as f32 / 255.0;
    let bright_core = core_c >= 0.5;
    let halo_c = if bright_core { 0.0 } else { 1.0 };
    let halo_peak = if bright_core { 0.30 } else { 0.36 };
    let cx = total_w as f32 * 0.5;
    let cy = total_h as f32 * 0.5;
    let radius = width as f32 * 0.5;
    let half_h = (height as f32 * 0.5 - radius).max(0.0);
    let halo_spread = (pad as f32).max(1.0);
    let mut data = Vec::with_capacity((total_w * total_h * 4) as usize);
    for y in 0..total_h {
        let dy = (y as f32 + 0.5 - cy).abs();
        let qy = (dy - half_h).max(0.0);
        for x in 0..total_w {
            let dx = (x as f32 + 0.5 - cx).abs();
            let dist = dx.hypot(qy) - radius;
            let core_a = (0.5 - dist).clamp(0.0, 1.0) * 0.94;
            let outside = dist.max(0.0);
            let halo_a = if outside < halo_spread + 0.75 {
                (-((outside / halo_spread).powi(2) * 2.2)).exp() * halo_peak
            } else {
                0.0
            };
            // Premultiplied source-over: core over halo, strictly neutral R==G==B.
            let out_a = (core_a + halo_a * (1.0 - core_a)).clamp(0.0, 1.0);
            let premul = (core_c * core_a + halo_c * halo_a * (1.0 - core_a)).clamp(0.0, out_a);
            let a = (out_a * 255.0).round() as u8;
            let c = (premul * 255.0).round() as u8;
            data.extend_from_slice(&[c, c, c, a]);
        }
    }
    Pixels { width: total_w, height: total_h, data }
}

/// Project real tab contents without selecting a tab, changing a drop target
/// or taking the model out of the cache. The original stays live underneath.
fn snapshot(s: &PaneApp, from: PanelId, id: PanelId) -> Option<GroupModel> {
    let live = s.views.iter().find(|v| v.id == from)?.model.borrow();
    let mut model = if from == id {
        live.clone()
    } else if let Some(cached) = s.tab_models.get(&id) {
        let mut model = cached.clone();
        if let Some(items) = desktop_items_for(s, id, Some(&model.items)) {
            model.replace_items(items);
        }
        model
    } else {
        create_model(s, id).ok()?
    };
    decorate(&s.workspace, id, &mut model);
    let panel = s.workspace.panel(id)?;
    model.title = panel.title().to_owned();
    model.list_view = panel.list_view();
    model.collapsed = live.collapsed;
    model.reveal = live.reveal;
    model.locked = live.locked;
    model.hovered_tab = None;
    model.hovered_item = None;
    model.hovered_button = None;
    model.pressed_button = None;
    model.title_editing = None;
    model.renaming = None;
    model.merge_preview.clear();
    model.merge_occluded = false;
    model.focused = false;
    Some(model)
}
