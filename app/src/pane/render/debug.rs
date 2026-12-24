//! Explicitly enabled rendering experiments and trace output.
use crate::system_info::report;
use luciddesk_diagnostics::TraceFile;
use std::{
    fmt::Arguments,
    sync::{LazyLock, Mutex},
};

const MAX_TRACE_LINES: usize = 4000;

// Opt-in, process-local switches for the portable rendering comparison pack.
// They never change the stored appearance settings.
pub fn shared_pane_tree() -> bool {
    static ENABLED: LazyLock<bool> = LazyLock::new(|| {
        let override_value = std::env::var("LUCIDDESK_SHARED_PANE_TREE").ok();
        use_shared_pane_tree(
            override_value.as_deref(),
            luciddesk_window::composition::windows_before_11(),
        )
    });
    *ENABLED
}

fn use_shared_pane_tree(override_value: Option<&str>, downlevel: bool) -> bool {
    match override_value {
        Some("0") => false,
        Some("1") => true,
        // Windows 10 can flash the desktop when the shared pane tree is destroyed.
        _ => !downlevel,
    }
}

/// Compare with the normal retained text path without changing saved settings.
/// Animated shadow strengths frequently bypass the cache on live wallpapers.
pub fn text_shadow_cache() -> bool {
    static ENABLED: LazyLock<bool> = LazyLock::new(|| {
        std::env::var("LUCIDDESK_TEXT_SHADOW_CACHE").is_ok_and(|value| value == "1")
    });
    *ENABLED
}

/// Enabled for local live-ink redraws. The retained layer falls back to
/// Direct2D on unsupported layouts or devices. Set to 0 to compare paths.
pub fn text_shadow_shader() -> bool {
    static ENABLED: LazyLock<bool> = LazyLock::new(|| {
        !std::env::var("LUCIDDESK_TEXT_SHADOW_SHADER").is_ok_and(|value| value == "0")
    });
    *ENABLED
}

pub fn disable_backdrop() -> bool {
    static ENABLED: LazyLock<bool> = LazyLock::new(|| {
        std::env::var("LUCIDDESK_DISABLE_BACKDROP").is_ok_and(|value| value == "1")
    });
    *ENABLED
}

static RENDER_TRACE: LazyLock<Option<Mutex<TraceFile>>> = LazyLock::new(|| {
    let path = std::env::var_os("LUCIDDESK_RENDER_TRACE")?;
    let report = format!(
        "{}shared_tree={} disable_backdrop={}",
        report(),
        shared_pane_tree(),
        disable_backdrop(),
    );
    TraceFile::create(
        std::path::Path::new(&path),
        env!("CARGO_PKG_VERSION"),
        env!("LUCIDDESK_BUILD_REVISION"),
        &report,
        MAX_TRACE_LINES,
    )
    .ok()
    .map(Mutex::new)
});

pub fn render_trace(event: Arguments<'_>) {
    let Some(trace) = RENDER_TRACE.as_ref() else {
        return;
    };
    let Ok(mut trace) = trace.lock() else {
        return;
    };
    let _ = trace.write("pane.render", event);
}

#[cfg(test)]
mod tests {
    use super::use_shared_pane_tree;

    #[test]
    fn pane_tree_defaults_to_split_on_windows_10_and_allows_diagnostic_overrides() {
        assert!(!use_shared_pane_tree(None, true));
        assert!(use_shared_pane_tree(None, false));
        for downlevel in [true, false] {
            assert!(!use_shared_pane_tree(Some("0"), downlevel));
            assert!(use_shared_pane_tree(Some("1"), downlevel));
        }
    }
}
