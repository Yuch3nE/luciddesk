//! UI-thread control mailbox. Window messages contain no pointers or external payloads.
use super::*;
use luciddesk_api::{MAX_PAGE_LIMIT, MAX_FRAME, PageRequest};
use serde_json::{Value, json};
use std::{collections::HashMap, os::windows::ffi::OsStrExt, rc::Weak};

pub(in crate::pane) type SnapshotError = (&'static str, String);
pub(super) const MESSAGE: u32 = WM_APP + 0x4c5;
#[derive(Clone, Debug)]
pub(in crate::pane) enum Action {
    Query(String),
    Refresh,
    More,
}
#[derive(Default)]
pub(super) struct Mailbox {
    pending: Option<Action>,
    page: Option<PageRequest>,
    result: Option<Result<Value, SnapshotError>>,
}
thread_local! { static MAILBOXES:RefCell<HashMap<isize,Weak<RefCell<Mailbox>>>>=RefCell::new(HashMap::new()); }
pub(super) fn register(hwnd: HWND, mailbox: &Rc<RefCell<Mailbox>>) {
    MAILBOXES.with(|all| {
        all.borrow_mut()
            .insert(hwnd as isize, Rc::downgrade(mailbox));
    });
}
pub(super) fn remove(hwnd: HWND) {
    MAILBOXES.with(|all| {
        all.borrow_mut().remove(&(hwnd as isize));
    });
}
fn mailbox(hwnd: HWND) -> Result<Rc<RefCell<Mailbox>>, String> {
    MAILBOXES
        .with(|all| all.borrow().get(&(hwnd as isize)).and_then(Weak::upgrade))
        .ok_or_else(|| "search window is unavailable".into())
}
fn dispatch(hwnd: HWND, mailbox: &RefCell<Mailbox>) -> Result<Value, SnapshotError> {
    mailbox.borrow_mut().result = None;
    unsafe {
        SendMessageW(hwnd, MESSAGE, 0, 0);
    }
    let mut m = mailbox.borrow_mut();
    m.pending = None;
    m.page = None;
    m.result.take().unwrap_or_else(|| {
        Err((
            "CAPABILITY_UNAVAILABLE",
            "search control message was not handled".into(),
        ))
    })
}

pub(in crate::pane) fn snapshot(
    hwnd: HWND,
    page: Option<&PageRequest>,
) -> Result<Value, SnapshotError> {
    let mailbox = mailbox(hwnd).map_err(|error| ("CAPABILITY_UNAVAILABLE", error))?;
    mailbox.borrow_mut().page = page.cloned();
    dispatch(hwnd, &mailbox)
}
pub(in crate::pane) fn execute(hwnd: HWND, action: Action) -> Result<serde_json::Value, String> {
    let mailbox = mailbox(hwnd)?;
    // SetWindowText synchronously notifies the parent. Do it before entering its search handler.
    if let Action::Query(query) = &action {
        let wide: Vec<u16> = query.encode_utf16().chain(Some(0)).collect();
        if unsafe { SetWindowTextW(edit(hwnd), wide.as_ptr()) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
    }
    mailbox.borrow_mut().pending = Some(action);
    dispatch(hwnd, &mailbox).map_err(|(_, error)| error)
}

fn entry_value(entry: &Entry) -> Value {
    if let Some(path) = entry.path.to_str() {
        json!({"path": path, "is_folder": entry.folder})
    } else {
        // A replacement character can identify a different file. Preserve the
        // exact native code units and never expose a lossy path as actionable.
        let units: Vec<_> = entry.path.as_os_str().encode_wide().collect();
        json!({"path": null, "path_utf16": units, "is_folder": entry.folder})
    }
}

fn page_start(state: &Search, page: &PageRequest) -> Result<(usize, u16), SnapshotError> {
    let Some(cursor) = &page.cursor else {
        return Ok((0, page.limit.expect("validated search page limit")));
    };
    let invalid = || ("INVALID_REQUEST", "invalid search page cursor".into());
    let mut parts = cursor.rsplitn(3, ':');
    let limit = parts
        .next()
        .and_then(|v| v.parse::<u16>().ok())
        .filter(|n| (1..=MAX_PAGE_LIMIT).contains(n))
        .ok_or_else(invalid)?;
    let offset = parts
        .next()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|n| *n > 0)
        .ok_or_else(invalid)?;
    let id = parts
        .next()
        .filter(|id| !id.is_empty())
        .ok_or_else(invalid)?;
    if id != state.snapshot_id || offset >= state.entries.len() {
        return Err((
            "CONFLICT",
            "search results changed; start again without a cursor".into(),
        ));
    }
    Ok((offset, page.limit.unwrap_or(limit)))
}

fn status(state: &Search, input: &str) -> Value {
    json!({
        "query": state.query, "input": input, "generation": state.generation.to_string(),
        "busy": state.busy, "failed": state.failed, "status": state.status,
        "total": state.total, "loaded_count": state.entries.len(), "replacing": state.replacing,
        "has_more": state.entries.len() < state.total as usize, "entries": null
    })
}

fn read_results(
    state: &Search,
    input: &str,
    page: Option<&PageRequest>,
) -> Result<Value, SnapshotError> {
    let mut data = status(state, input);
    let (offset, limit) = match page {
        Some(page) if page.limit == Some(0) || (state.replacing && page.cursor.is_none()) => {
            return Ok(data);
        }
        Some(page) => {
            let (offset, limit) = page_start(state, page)?;
            (offset, usize::from(limit))
        }
        None => (0, state.entries.len()),
    };
    let mut entries = Vec::new();
    // Reserve space for the response envelope and stop building the JSON tree
    // before an unpaged request could monopolize the UI thread.
    let mut remaining = (MAX_FRAME - 64 * 1024).saturating_sub(data.to_string().len());
    let mut buffer = Vec::new();
    for entry in state.entries[offset..].iter().take(limit) {
        let value = entry_value(entry);
        buffer.clear();
        serde_json::to_writer(&mut buffer, &value).expect("JSON value serializes to bytes");
        if buffer.len() + 1 > remaining {
            if page.is_none() || entries.is_empty() {
                return Err((
                    "RESULT_TOO_LARGE",
                    "use search get with --limit to read results in pages".into(),
                ));
            }
            break;
        }
        remaining -= buffer.len() + 1;
        entries.push(value);
    }
    if page.is_some() {
        let next = offset + entries.len();
        let cursor = (next < state.entries.len() && !state.snapshot_id.is_empty())
            .then(|| format!("{}:{next}:{limit}", state.snapshot_id));
        data["page"] = json!({"offset":offset, "limit":limit, "total":state.entries.len(), "next_cursor":cursor});
    }
    data["entries"] = Value::Array(entries);
    Ok(data)
}

pub(super) fn receive(hwnd: HWND, state: &mut Search, mailbox: &Rc<RefCell<Mailbox>>) {
    let action = mailbox.borrow_mut().pending.take();
    let result = if let Some(action) = action {
        let applied = match action {
            Action::Query(query) => {
                if query.trim() != state.query {
                    state.change(query);
                    resize(hwnd, state);
                    invalidate(hwnd);
                }
                Ok(())
            }
            Action::Refresh => {
                state.change(text(edit(hwnd)));
                resize(hwnd, state);
                invalidate(hwnd);
                Ok(())
            }
            Action::More => {
                let result = state.load_more();
                if state.busy && result.is_ok() {
                    state.wake.notify();
                }
                result
            }
        };
        applied
            .map(|()| status(state, &text(edit(hwnd))))
            .map_err(|error| ("CAPABILITY_UNAVAILABLE", error.into()))
    } else {
        let page = mailbox.borrow_mut().page.take();
        read_results(state, &text(edit(hwnd)), page.as_ref())
    };
    mailbox.borrow_mut().result = Some(result);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded(count: u32) -> Search {
        let mut state = Search::new();
        state.change("x".into());
        state.due = None;
        state.accept(
            state.generation,
            Ok(Page {
                offset: 0,
                total: count + 1,
                entries: (0..count)
                    .map(|i| Entry {
                        path: format!("C:\\x{i}").into(),
                        folder: false,
                    })
                    .collect(),
            }),
        );
        state
    }

    #[test]
    fn paged_read_is_local_and_cursors_expire_on_refresh() {
        let mut state = loaded(3);
        let page = |limit, cursor| PageRequest { limit, cursor };
        let status = read_results(&state, "x", Some(&page(Some(0), None))).unwrap();
        assert!(status["entries"].is_null());
        assert_eq!(status["loaded_count"], 3);
        let first = read_results(&state, "x", Some(&page(Some(2), None))).unwrap();
        assert_eq!(first["entries"].as_array().unwrap().len(), 2);
        let next = page(
            None,
            Some(first["page"]["next_cursor"].as_str().unwrap().into()),
        );
        let last = read_results(&state, "x", Some(&next)).unwrap();
        assert_eq!(last["entries"][0]["path"], r"C:\x2");
        assert!(last["page"]["next_cursor"].is_null());
        assert_eq!(last["has_more"], true);
        assert!(!state.busy);
        assert_eq!(
            read_results(&loaded(3), "x", Some(&next)).unwrap_err().0,
            "CONFLICT"
        );
        state.change("x".into());
        assert_eq!(
            read_results(&state, "x", Some(&next)).unwrap_err().0,
            "CONFLICT"
        );
    }

    #[test]
    fn snapshot_keeps_non_unicode_paths_lossless() {
        use std::os::windows::ffi::OsStringExt;
        let mut state = loaded(2);
        let units = [67, 58, 92, 120, 0xd800];
        state.entries[0].path = std::ffi::OsString::from_wide(&units).into();
        let result = read_results(&state, "x", None).unwrap();
        assert_eq!(
            result["entries"][0],
            json!({"path":null, "path_utf16":units, "is_folder":false})
        );
        assert_eq!(result["entries"][1]["path"], r"C:\x1");
    }

    #[test]
    fn large_snapshot_is_bounded_and_can_be_read_in_pages() {
        let mut state = loaded(200);
        for entry in &mut state.entries {
            entry.path = "x".repeat(24000).into();
        }
        assert_eq!(
            read_results(&state, "x", None).unwrap_err().0,
            "RESULT_TOO_LARGE"
        );
        let page = PageRequest {
            limit: Some(500),
            cursor: None,
        };
        let first = read_results(&state, "x", Some(&page)).unwrap();
        assert!(serde_json::to_vec(&first).unwrap().len() < MAX_FRAME);
        let next = PageRequest {
            limit: None,
            cursor: Some(first["page"]["next_cursor"].as_str().unwrap().into()),
        };
        let last = read_results(&state, "x", Some(&next)).unwrap();
        assert_eq!(
            first["entries"].as_array().unwrap().len() + last["entries"].as_array().unwrap().len(),
            200
        );
        assert!(last["page"]["next_cursor"].is_null());
    }
}
