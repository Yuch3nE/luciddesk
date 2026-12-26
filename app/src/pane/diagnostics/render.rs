//! Bounded support log for the normal rendering path. Logging never selects a renderer.
use crate::system_info::report;
use luciddesk_diagnostics::TraceFile;
use std::{
    fmt::Arguments,
    sync::{LazyLock, Mutex},
};

const MAX_TRACE_LINES: usize = 4000;

static RENDER_TRACE: LazyLock<Option<Mutex<TraceFile>>> = LazyLock::new(|| {
    let path = std::env::var_os("LUCIDDESK_RENDER_TRACE")?;
    TraceFile::create(
        std::path::Path::new(&path),
        env!("CARGO_PKG_VERSION"),
        env!("LUCIDDESK_BUILD_REVISION"),
        &report(),
        MAX_TRACE_LINES,
    )
    .ok()
    .map(Mutex::new)
});

pub(crate) fn render_trace(event: Arguments<'_>) {
    let Some(trace) = RENDER_TRACE.as_ref() else {
        return;
    };
    let Ok(mut trace) = trace.lock() else {
        return;
    };
    let _ = trace.write("pane.render", event);
}
