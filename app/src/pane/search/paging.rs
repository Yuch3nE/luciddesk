//! Validate overlapping pages and restore selection only against verified results.
use super::*;

impl Search {
    fn replace_results(&mut self, page: Page) {
        let focus_was_visible =
            self.focused.is_some_and(|index| (self.scroll..self.scroll + self.visible_rows).contains(&index));
        // Keep a verified prefix in place when a later chunk has changed.
        let start = if page.total == 0 { 0 } else { page.offset as usize };
        self.total = page.total;
        self.snapshot_id = luciddesk_api::request_id();
        if self.preserve_selection {
            let selected: BTreeSet<_> = self
                .selection
                .range(start..)
                .filter_map(|&i| self.entries.get(i).map(|entry| &entry.path))
                .collect();
            let restored: Vec<_> = page
                .entries
                .iter()
                .enumerate()
                .filter_map(|(i, entry)| selected.contains(&entry.path).then_some(start + i))
                .collect();
            let selection = self.selection_mut();
            selection.retain(|&i| i < start);
            selection.extend(restored);
            let find = |i| {
                if i < start {
                    return Some(i);
                }
                let entry: &Entry = self.entries.get(i)?;
                page.entries.iter().position(|e| e.path == entry.path).map(|j| start + j)
            };
            self.focused = self.focused.and_then(find);
            self.anchor = self.anchor.and_then(find);
        } else {
            self.selection_mut().clear();
            self.focused = None;
            self.anchor = None;
        }
        if start == 0 {
            self.entries = page.entries;
        } else {
            self.entries.truncate(start);
            self.entries.extend(page.entries);
        }
        self.scroll = self.scroll.min(self.entries.len().saturating_sub(self.visible_rows));
        if focus_was_visible && let Some(index) = self.focused {
            self.reveal(index);
        }
    }

    fn rows_changed(&mut self, page: &Page, expected_total: u32) -> bool {
        let start = page.offset as usize;
        let end = start + page.entries.len();
        // A long list is checked in bounded chunks with a one-row overlap.
        // If the boundary shifted mid-check, retry from the beginning.
        if start > 0 && (page.total != expected_total || page.entries.first() != self.entries.get(start)) {
            self.due = Some(Instant::now() + QUERY_DELAY);
            return false;
        }
        if self.entries.get(start..end) == Some(page.entries.as_slice()) {
            if end < self.entries.len().min(page.total as usize) && page.entries.len() > 1 {
                self.check_results((end - 1) as u32, page.total);
                return false;
            }
            if end == self.entries.len() {
                self.total = page.total;
                return false;
            }
        }
        true
    }

    pub(super) fn accept(&mut self, generation: u64, result: Result<Page, String>) -> bool {
        if generation != self.generation || self.query.is_empty() {
            return false;
        }
        self.busy = false;
        let check_total = self.check_total.take();
        match result {
            Ok(page) => {
                if let Some(total) = check_total {
                    if !self.rows_changed(&page, total) {
                        return false;
                    }
                    self.preserve_selection = true;
                    self.replace_results(page);
                } else if page.offset == 0 || page.total == 0 {
                    self.replace_results(page);
                } else if page.total == self.total
                    && page.offset as usize == self.entries.len().saturating_sub(1)
                    && page.entries.len() > 1
                    && page.entries.first() == self.entries.last()
                {
                    self.entries.extend(page.entries.into_iter().skip(1));
                } else {
                    // The index changed between pages. Block old actions and
                    // cursors, then reload once under the same query generation.
                    self.snapshot_id.clear();
                    self.menu_selection = None;
                    self.replacing = true;
                    self.preserve_selection = true;
                    self.hovered = None;
                    self.status = Some(crate::i18n::text("ui-searching").into());
                    self.request(0);
                    return true;
                }
                self.replacing = false;
                self.failed = false;
                self.hovered = None;
                self.status = if self.entries.is_empty() {
                    Some(crate::i18n::text("ui-no-matching-files").into())
                } else {
                    None
                };
            }
            Err(error) => {
                crate::error_report::log("search.query", &error);
                self.failed = true;
                if self.replacing {
                    self.entries = Vec::new();
                    self.selection_mut().clear();
                    self.focused = None;
                    self.anchor = None;
                    self.total = 0;
                }
                self.replacing = false;
                self.status = Some(error);
            }
        }
        true
    }
    pub(super) fn load_more(&mut self) -> Result<(), &'static str> {
        if self.busy {
            return Err("search is busy");
        }
        if self.failed {
            return Err("search failed; refresh before loading more");
        }
        if !self.query.is_empty() && self.entries.len() < self.total as usize {
            self.request(self.entries.len() as u32);
        }
        Ok(())
    }
    pub(super) fn more(&mut self) {
        if self.scroll + self.visible_rows >= self.entries.len() {
            let _ = self.load_more();
        }
    }
}
