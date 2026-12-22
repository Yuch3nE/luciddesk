//! Explorer sort compensation is independent of visibility recovery.
use super::*;

impl LayoutState {
    // AddObject appends. An equivalent tie-breaker forces Explorer to re-sort
    // without reversing the direction. Never accumulate temporary columns.
    pub(super) fn refresh_sort(
        &mut self,
        view: &mut impl View,
        live: &[SORTCOLUMN],
        added: bool,
    ) -> Result<()> {
        if let Some(original) = self.pending_sort.take() {
            if live.split_last() == original.last().map(|last| (last, original.as_slice())) {
                return self.restore_columns(view, original, live);
            }
            // A new user sort supersedes our pending write.
        }
        if !added || live.len() >= 64 {
            return Ok(());
        }
        let Some(&last) = live.last() else {
            return Ok(());
        };
        // Some providers expose a sort specification they refuse to write.
        // Validate the unmodified list before introducing any temporary key.
        if view.set_sort_columns(live).is_err() {
            if view.sort_columns() != live {
                return Ok(());
            }
            view.set_sort_columns(live)?;
        }
        let mut equivalent = live.to_vec();
        equivalent.push(last);
        let mut refresh = view.set_sort_columns(&equivalent);
        if refresh.is_err() && view.sort_columns() == live {
            refresh = view.set_sort_columns(&equivalent);
        }
        // A failed call may still have written the temporary columns.
        self.restore_columns(view, live.to_vec(), &equivalent)?;
        refresh
    }

    fn restore_columns(
        &mut self,
        view: &mut impl View,
        original: Vec<SORTCOLUMN>,
        temporary: &[SORTCOLUMN],
    ) -> Result<()> {
        if let Err(error) = view.set_sort_columns(&original) {
            if view.sort_columns() != temporary {
                return Err(error);
            }
            if let Err(retry) = view.set_sort_columns(&original) {
                self.pending_sort = Some(original);
                return Err(retry);
            }
        }
        Ok(())
    }
}
