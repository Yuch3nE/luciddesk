//! Execute validated invocations. Only a shortcut may expand into multiple requests.
use super::{Invocation, Options, Request, Response, Shortcut};
use luciddesk_api::Plan;
use std::time::Duration;

impl Shortcut {
    fn request(&self, command: &str) -> Request {
        Request {
            data_dir: self.data_dir.clone(),
            protocol_version: self.protocol_version,
            ..Request::new(command)
        }
    }
}

pub(super) fn run(
    options: &Options,
    mut call: impl FnMut(&Request, Duration) -> Response,
) -> Response {
    let timeout = options.timeout;
    let finish = |request: &Request, mut response: Response| {
        let shortcut = match &options.invocation {
            Invocation::Shortcut(shortcut) => Some(shortcut),
            _ => None,
        };
        crate::next_step::attach(
            &mut response,
            request,
            timeout,
            shortcut.map(|s| &s.operation),
            match &options.invocation {
                Invocation::Preview(_, id) => id.as_deref(),
                _ => shortcut.map(|s| s.apply_id.as_str()),
            },
        );
        crate::preview_summary::attach(&mut response);
        response
    };

    let shortcut = match &options.invocation {
        Invocation::Query(request) | Invocation::Apply(request) => {
            return finish(request, call(request, timeout));
        }
        Invocation::Preview(request, _) => {
            return finish(request, preview_call(request, timeout, &mut call));
        }
        Invocation::Shortcut(shortcut) => shortcut,
    };

    let query = shortcut.request("status");
    let snapshot = call(&query, timeout);
    if !snapshot.ok {
        return finish(&query, snapshot);
    }
    let Some(context) = snapshot.context() else {
        return finish(
            &query,
            Response::failure(
                &query.request_id,
                "PROTOCOL_MISMATCH",
                "Status response omitted a valid context",
            ),
        );
    };
    let mut preview = shortcut.request("plan.preview");
    preview.plan = Some(Plan {
        protocol_version: shortcut.protocol_version,
        base: context,
        operations: vec![shortcut.operation.clone()],
    });
    let prepared = preview_call(&preview, timeout, &mut call);
    if !prepared.ok || shortcut.dry_run {
        return finish(&preview, prepared);
    }
    let Some(reviewed) = prepared.preview() else {
        return finish(
            &preview,
            Response::failure(
                &preview.request_id,
                "PROTOCOL_MISMATCH",
                "Preview response omitted plan token",
            ),
        );
    };
    let mut apply = shortcut.request("plan.apply");
    apply.request_id.clone_from(&shortcut.apply_id);
    apply.token = Some(reviewed.plan_token.to_owned());
    finish(&apply, call(&apply, timeout))
}

fn preview_call(
    request: &Request,
    timeout: Duration,
    call: &mut impl FnMut(&Request, Duration) -> Response,
) -> Response {
    let deadline = std::time::Instant::now() + timeout;
    let mut last_pending = None;
    loop {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        let response = call(request, remaining);
        match response.error.as_ref().map(|error| error.code.as_str()) {
            Some("SORT_METADATA_PENDING") => {}
            Some("TIMEOUT") => return last_pending.unwrap_or(response),
            _ => return response,
        }
        // The transport call itself consumes budget. Preserve the last pending
        // response (and its continuation plan) instead of dispatching after expiry.
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining <= Duration::from_millis(50) {
            return response;
        }
        std::thread::sleep(Duration::from_millis(50));
        if std::time::Instant::now() >= deadline {
            return response;
        }
        last_pending = Some(response);
    }
}

#[cfg(test)]
mod tests;
