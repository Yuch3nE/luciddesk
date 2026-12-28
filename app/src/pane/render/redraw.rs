use super::super::{
    GroupModel,
    layout::{Grid, HEADER},
};
use windows_sys::Win32::Foundation::RECT;

/// One pixel-aligned dirty rectangle shared by hover, wallpaper and animation updates.
#[derive(Clone, Copy, Default)]
pub(in crate::pane) enum Redraw {
    #[default]
    Idle,
    Items(RECT),
    // Only wallpaper-driven animation may use a slower timer.
    Ink(RECT),
    Full,
}

impl Redraw {
    // Match the pixel snapped edge shared by the divider and the content clip.
    pub(super) fn header_height(scale: f32) -> i32 {
        (HEADER * scale).round() as i32
    }

    pub(in crate::pane) fn header_rect(width: i32, scale: f32) -> RECT {
        RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: Self::header_height(scale),
        }
    }

    pub(super) fn covers_header(r: RECT, width: i32, scale: f32) -> bool {
        r.left == 0 && r.top == 0 && r.right == width && r.bottom >= Self::header_height(scale)
    }

    pub(in crate::pane) fn include_header(&mut self, model: &GroupModel, width: f32, scale: f32) {
        if model.tabs.len() >= 2 {
            self.include_rect(Self::header_rect((width * scale).round() as i32, scale));
        } else {
            *self = Self::Full;
        }
    }

    pub(in crate::pane) fn hover(
        model: &GroupModel,
        grid: Grid,
        scale: f32,
        new: Option<usize>,
    ) -> Self {
        let mut redraw = Self::Idle;
        for index in [model.hovered_item, new].into_iter().flatten() {
            if index >= model.items.len() {
                return Self::Full;
            }
            let (x, y) = model.visual_cell(grid, index);
            redraw.include(grid, x, y, scale);
        }
        redraw
    }

    pub(super) fn include(&mut self, grid: Grid, x: f32, y: f32, scale: f32) {
        let rect = RECT {
            left: (x * scale).floor() as i32,
            top: (y * scale).floor() as i32,
            right: ((x + grid.cell_width) * scale).ceil() as i32,
            bottom: ((y + grid.cell_height) * scale).ceil() as i32,
        };
        self.include_rect(rect);
    }

    pub(super) fn include_rect(&mut self, rect: RECT) {
        match self {
            Self::Idle => *self = Self::Items(rect),
            Self::Items(previous) | Self::Ink(previous) => {
                *self = Self::Items(union(*previous, rect));
            }
            Self::Full => {}
        }
    }

    pub(super) fn merge_ink(&mut self, other: Self) {
        match other {
            Self::Idle => {}
            Self::Items(rect) if matches!(self, Self::Idle) => *self = Self::Ink(rect),
            Self::Items(rect) | Self::Ink(rect) => self.include_rect(rect),
            Self::Full => *self = Self::Full,
        }
    }

    pub(in crate::pane) fn region(&self) -> Option<&RECT> {
        if let Self::Items(rect) | Self::Ink(rect) = self {
            Some(rect)
        } else {
            None
        }
    }

    // Pointer input may arrive before the next animation tick. Include every
    // unfinished fade even when the pointer has already moved to another row.
    pub(in crate::pane) fn update(self, paint: RECT, width: i32, height: i32) -> Option<RECT> {
        if paint.left >= paint.right || paint.top >= paint.bottom {
            return None;
        }
        let mut r = match self {
            Self::Idle => paint,
            Self::Items(previous) | Self::Ink(previous) => union(paint, previous),
            Self::Full => return None,
        };
        r.left = r.left.max(0);
        r.top = r.top.max(0);
        r.right = r.right.min(width);
        r.bottom = r.bottom.min(height);
        if r.left >= r.right
            || r.top >= r.bottom
            || (r.left == 0 && r.top == 0 && r.right == width && r.bottom == height)
        {
            return None;
        }
        Some(r)
    }
}

pub(super) fn union(a: RECT, b: RECT) -> RECT {
    RECT {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    }
}

pub(super) fn dip_rect(rect: RECT, scale: f32) -> windows::canvas::Rect {
    windows::canvas::Rect {
        left: rect.left as f32 / scale,
        top: rect.top as f32 / scale,
        right: rect.right as f32 / scale,
        bottom: rect.bottom as f32 / scale,
    }
}
