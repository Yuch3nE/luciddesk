//! Result viewport, selection, keyboard focus and footer text.
use super::*;

impl Search {
    // Changing the result set or its selection invalidates deferred item commands.
    pub(super) fn selection_mut(&mut self) -> &mut BTreeSet<usize> {
        self.menu_selection = None;
        &mut self.selection
    }
    pub(super) fn height(&self) -> f32 {
        if self.query.is_empty() {
            TOP
        } else if self.entries.is_empty() {
            TOP + 96.0
        } else {
            TOP + ROW_INSET + ROW * self.entries.len().min(self.visible_rows) as f32 + FOOTER
        }
    }
    pub(super) fn select(&mut self, index: usize, ctrl: bool, shift: bool) {
        let count = self.entries.len();
        if index >= count {
            return;
        }
        if ctrl && self.selection.last().is_some_and(|&i| i >= count) {
            self.selection_mut().retain(|&i| i < count);
        }
        if shift {
            let anchor = self.anchor.filter(|&i| i < count).unwrap_or(index);
            self.anchor = Some(anchor);
            let selection = self.selection_mut();
            if !ctrl {
                selection.clear();
            }
            selection.extend(anchor.min(index)..=anchor.max(index));
        } else {
            let selection = self.selection_mut();
            if ctrl {
                if !selection.remove(&index) {
                    selection.insert(index);
                }
            } else {
                selection.clear();
                selection.insert(index);
            }
            self.anchor = Some(index);
        }
        self.focused = Some(index);
        self.reveal(index);
    }
    pub(super) fn reveal(&mut self, index: usize) {
        if index < self.scroll {
            self.scroll = index;
        } else if index >= self.scroll + self.visible_rows {
            self.scroll = index + 1 - self.visible_rows;
        }
        self.scroll = self.scroll.min(self.entries.len().saturating_sub(self.visible_rows));
    }
    pub(super) fn selected(&self) -> Vec<ShellIdentity> {
        if self.replacing {
            return Vec::new();
        }
        self.selection
            .iter()
            .filter_map(|i| self.entries.get(*i))
            .map(|e| ShellIdentity::from_path(&e.path))
            .collect()
    }
    pub(super) fn move_focus(&mut self, index: usize, ctrl: bool, shift: bool) {
        if ctrl && !shift {
            if index < self.entries.len() {
                self.focused = Some(index);
                self.anchor = Some(index);
                self.reveal(index);
            }
        } else {
            self.select(index, ctrl, shift);
        }
    }

    pub(super) fn row_at(&self, y: f32) -> Option<usize> {
        let y = y - TOP - ROW_INSET;
        if self.replacing || y < 0.0 || y >= ROW * self.entries.len().min(self.visible_rows) as f32 {
            return None;
        }
        Some(self.scroll + (y / ROW) as usize).filter(|i| *i < self.entries.len())
    }

    pub(super) fn footer(&self) -> String {
        if self.copied {
            return crate::i18n::text("ui-copied").into();
        }
        if self.busy {
            return if self.replacing {
                crate::i18n::text("ui-searching")
            } else {
                crate::i18n::text("ui-loading-more")
            }
            .into();
        }
        if self.failed {
            return crate::i18n::text("ui-loading-failed-click-to-retry").into();
        }
        if self.selection.is_empty() {
            crate::i18n::format("ui-results", &[("count", format!("{}", self.total))])
        } else {
            crate::i18n::format(
                "ui-results-selected",
                &[("total", format!("{}", self.total)), ("selected", format!("{}", self.selection.len()))],
            )
        }
    }
}
