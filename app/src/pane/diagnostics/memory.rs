//! Collect counters before generating the rest of the report. Never walk pixels on a timer.
use crate::pane::{PaneApp, scaled_icons};
use std::{collections::HashSet, fmt::Write, sync::Arc};
use windows_sys::Win32::{
    Foundation::HANDLE,
    System::{
        ProcessStatus::{
            GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX, PROCESS_MEMORY_COUNTERS_EX2,
        },
        Threading::GetCurrentProcess,
    },
};

pub(in crate::pane) fn counters(process: HANDLE) -> Option<PROCESS_MEMORY_COUNTERS_EX2> {
    let mut memory = PROCESS_MEMORY_COUNTERS_EX2::default();
    let buffer = (&raw mut memory).cast();
    // Older systems may support only the common EX prefix.
    for len in [
        size_of::<PROCESS_MEMORY_COUNTERS_EX2>(),
        size_of::<PROCESS_MEMORY_COUNTERS_EX>(),
    ] {
        memory.cb = len as u32;
        if unsafe { GetProcessMemoryInfo(process, buffer, memory.cb) } != 0 {
            return Some(memory);
        }
    }
    None
}

pub(super) fn append(out: &mut String, app: &PaneApp) {
    if let Some(memory) = counters(unsafe { GetCurrentProcess() }) {
        write!(
            out,
            "Process memory: working_set_bytes={} private_commit_bytes={}",
            memory.WorkingSetSize, memory.PrivateUsage
        )
        .unwrap();
        if memory.PrivateWorkingSetSize > 0 {
            write!(
                out,
                " private_working_set_bytes={}",
                memory.PrivateWorkingSetSize
            )
            .unwrap();
        }
        out.push('\n');
    }
    // Several desktop paths can share the same pixels, including with a folder.
    let mut unique = HashSet::new();
    let bytes: usize = app
        .images
        .values()
        .filter(|image| unique.insert(Arc::as_ptr(image)))
        .map(|image| image.data.capacity())
        .sum();
    writeln!(
        out,
        "Desktop icons: entries={} unique_images={} unique_bytes={}",
        app.images.len(),
        unique.len(),
        bytes
    )
    .unwrap();
    if let Some((count, bytes)) = scaled_icons::usage() {
        writeln!(out, "Scaled icons: entries={count} bytes={bytes}").unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pane::{assets::Pixels, tests::test_state};

    #[test]
    fn report_counts_allocations_once_without_listing_paths() {
        let mut app = test_state();
        let pixels = Arc::new(Pixels {
            width: 2,
            height: 2,
            data: vec![0; 16],
        });
        app.images
            .insert("private-path-a".into(), Arc::clone(&pixels));
        app.images.insert("private-path-b".into(), pixels);
        let mut out = String::new();
        append(&mut out, &app);
        assert!(out.contains("Process memory: working_set_bytes="));
        assert!(out.contains("private_commit_bytes="));
        assert!(out.contains("Desktop icons: entries=2 unique_images=1 unique_bytes=16"));
        assert!(out.contains("Scaled icons: entries="));
        assert!(!out.contains("private-path"));
    }
}
