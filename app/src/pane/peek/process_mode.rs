//! Recognize Peek listeners started by the PowerToys runner.
use std::{
    ffi::OsString,
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, OwnedHandle},
    },
    ptr::{null_mut, read_unaligned},
};
use windows::{
    Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation},
    Win32::{
        Foundation::{HANDLE, HLOCAL, UNICODE_STRING},
        UI::Shell::CommandLineToArgvW,
    },
    core::{Owned, PCWSTR},
};

pub(super) fn is_runner_peek(process: &OwnedHandle) -> Option<bool> {
    let args = command_line(HANDLE(process.as_raw_handle()))?;
    runner_arguments(args.get(1..)?, |pid| {
        super::app_discovery::process_name_in_session(pid, "PowerToys.exe")
    })
}

fn runner_arguments(
    args: &[OsString],
    is_runner: impl FnOnce(u32) -> Option<bool>,
) -> Option<bool> {
    let pid = match args {
        [pid] => pid,
        [flag, pid] if flag.eq_ignore_ascii_case("--runner-pid") => pid,
        _ => return Some(false),
    };
    match pid.to_str().and_then(|value| value.parse().ok()) {
        Some(pid) => is_runner(pid),
        None => Some(false),
    }
}

fn command_line(process: HANDLE) -> Option<Vec<OsString>> {
    // This information class reads a copy of the target's command line without
    // reading its address space. The kernel returns an in-buffer UNICODE_STRING.
    let mut length = 0;
    unsafe {
        let _ = NtQueryInformationProcess(
            process,
            ProcessCommandLineInformation,
            null_mut(),
            0,
            &raw mut length,
        );
    }
    let capacity = length as usize;
    if !(size_of::<UNICODE_STRING>()..=128 * 1024).contains(&capacity) {
        return None;
    }
    let mut buffer = vec![0usize; capacity.div_ceil(size_of::<usize>())];
    let status = unsafe {
        NtQueryInformationProcess(
            process,
            ProcessCommandLineInformation,
            buffer.as_mut_ptr().cast(),
            length,
            &raw mut length,
        )
    };
    if status.0 < 0 || length as usize > capacity || (length as usize) < size_of::<UNICODE_STRING>()
    {
        return None;
    }
    let text = unsafe { read_unaligned(buffer.as_ptr().cast::<UNICODE_STRING>()) };
    let offset = (text.Buffer.as_ptr() as usize).checked_sub(buffer.as_ptr() as usize)?;
    let byte_count = usize::from(text.Length);
    if byte_count == 0
        || offset % 2 != 0
        || byte_count % 2 != 0
        || offset < size_of::<UNICODE_STRING>()
        || offset.checked_add(byte_count)? > length as usize
    {
        return None;
    }
    let mut wide = unsafe {
        std::slice::from_raw_parts(
            buffer.as_ptr().cast::<u8>().add(offset).cast::<u16>(),
            byte_count / 2,
        )
    }
    .to_vec();
    wide.push(0);
    let mut count = 0;
    let args = unsafe { CommandLineToArgvW(PCWSTR(wide.as_ptr()), &raw mut count) };
    if args.is_null() {
        return None;
    }
    // CommandLineToArgvW allocates the array and strings in a single local block.
    let _allocation = unsafe { Owned::new(HLOCAL(args.cast())) };
    (count > 0).then(|| unsafe {
        std::slice::from_raw_parts(args, count as usize)
            .iter()
            .map(|arg| OsString::from_wide(arg.as_wide()))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_file_preview_and_runner_arguments() {
        let args = |values: &[&str]| values.iter().map(OsString::from).collect::<Vec<_>>();
        let runner = |id| if id == 99 { None } else { Some(id == 42) };
        assert_eq!(runner_arguments(&[], runner), Some(false));
        assert_eq!(runner_arguments(&args(&["42"]), runner), Some(true));
        assert_eq!(
            runner_arguments(&args(&["--runner-pid", "42"]), runner),
            Some(true)
        );
        assert_eq!(
            runner_arguments(&args(&[r"C:\Files\preview.png"]), runner),
            Some(false)
        );
        assert_eq!(runner_arguments(&args(&["123"]), runner), Some(false));
        assert_eq!(
            runner_arguments(&args(&["--runner-pid", "123"]), runner),
            Some(false)
        );
        assert_eq!(
            runner_arguments(&args(&["--runner-pid", "99"]), runner),
            None
        );
    }

    #[test]
    fn process_query_can_read_the_current_windows_command_line() {
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let args = command_line(HANDLE(unsafe { GetCurrentProcess() })).unwrap();
        let expected: Vec<_> = std::env::args_os().skip(1).collect();
        assert_eq!(args.get(1..).unwrap(), expected);
    }
}
