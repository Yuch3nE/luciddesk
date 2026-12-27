//! Tab lifecycle and drag-merge commands, before borrowing the app.
use super::*;

pub(super) fn route(
    state: &Rc<RefCell<PaneApp>>,
    id: PanelId,
    event: &Event,
) -> Result<Option<bool>, String> {
    // A popup may outlive its tab group. In particular, tabs::close falls
    // back to closing the entire window for an independent panel.
    if let Event::CloseTabId(target) | Event::DetachTab(target) | Event::RenameTab(target)
        | Event::MoveTabId(target, _) = event
        && !state.borrow().workspace.tab_group(id)
            .is_some_and(|group| group.active == id && group.members.contains(target))
    {
        return Ok(Some(false));
    }
    match *event {
        Event::PreviewTabDrag(point, ref preview) => {
            preview.borrow_mut().update(&state.borrow(), id, point);
            return Ok(Some(false));
        }
        Event::DropTab(moved, point, grab) => {
            tabs::drag::finish(state, id, moved, point, grab)?;
            return Ok(Some(false));
        }
        Event::DetachTab(target) => {
            tabs::detach(state, target)?;
            return Ok(Some(false));
        }
        Event::PreviewPaneMove => {
            tabs::preview_merge(&state.borrow(), id);
            return Ok(Some(false));
        }
        Event::FinishPaneMove(commit) => {
            tabs::finish_move(state, id, commit)?;
            return Ok(Some(false));
        }
        Event::RenameTab(target) => {
            let (owner, model) = {
                let s = state.borrow();
                if s.workspace.panel(target).is_none_or(Panel::locked) {
                    return Ok(Some(false));
                }
                let view = s
                    .views
                    .iter()
                    .find(|v| v.id == id)
                    .ok_or(crate::i18n::text("ui-panel-closed"))?;
                (view.window.hwnd().cast(), view.model.clone())
            };
            let state = Rc::clone(state);
            rename::show_tab_title(
                owner,
                model,
                Some(target),
                Box::new(move |title| handle(&state, target, Event::SetTitle(title)).map(|_| ())),
            )?;
            return Ok(Some(false));
        }
        Event::MoveTabId(target, step) => {
            let next = state.borrow().workspace.tab_group(id).and_then(|g| {
                let at = g.members.iter().position(|member| *member == target)?;
                g.members
                    .get(at.checked_add_signed(step as isize)?)
                    .copied()
            });
            if let Some(next) = next {
                tabs::reorder(state, id, target, next)?;
            }
            return Ok(Some(false));
        }
        Event::NewTab => {
            tabs::add(state, id)?;
            return Ok(Some(false));
        }
        Event::SelectTab(to) => {
            tabs::select(state, id, to)?;
            return Ok(Some(false));
        }
        Event::CloseTabId(to) => {
            tabs::close(state, to)?;
            return Ok(Some(false));
        }
        Event::CloseTab => {
            tabs::close(state, id)?;
            return Ok(Some(false));
        }
        _ => {}
    }
    Ok(None)
}
