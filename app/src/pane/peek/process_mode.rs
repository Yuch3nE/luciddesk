//! Recognize Peek listeners started by the PowerToys runner.
use std::{
    ffi::{OsString, c_void},
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, OwnedHandle},
    },
    ptr::{null_mut, read_unaligned},
};
use windows_sys::{
    Win32::Foundation::{HANDLE, LocalFree},
    core::PCWSTR,
};

windows_link::link!("ntdll.dll" "system" fn NtQueryInformationProcess(
    process: HANDLE, class: u32, data: *mut c_void, length: u32, returned: *mut u32
) -> i32);
windows_link::link!("shell32.dll" "system" fn CommandLineToArgvW(
    command_line: PCWSTR, argc: *mut i32
) -> *mut *mut u16);

#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *const u16,
}

pub(super) fn is_runner_peek(process: &OwnedHandle) -> Option<bool> {
    let args = command_line(process.as_raw_handle())?;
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
    const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
    let mut length = 0;
    unsafe {
        NtQueryInformationProcess(
            process,
            PROCESS_COMMAND_LINE_INFORMATION,
            null_mut(),
            0,
            &mut length,
        );
    }
    let capacity = length as usize;
    if !(size_of::<UnicodeString>()..=128 * 1024).contains(&capacity) {
        return None;
    }
    let mut buffer = vec![0usize; capacity.div_ceil(size_of::<usize>())];
    if unsafe {
        NtQueryInformationProcess(
            process,
            PROCESS_COMMAND_LINE_INFORMATION,
            buffer.as_mut_ptr().cast(),
            length,
            &mut length,
        )
    } < 0
        || length as usize > capacity
        || (length as usize) < size_of::<UnicodeString>()
    {
        return None;
    }
    let text = unsafe { read_unaligned(buffer.as_ptr().cast::<UnicodeString>()) };
    let offset = (text.buffer as usize).checked_sub(buffer.as_ptr() as usize)?;
    let byte_count = usize::from(text.length);
    if byte_count == 0
        || offset % 2 != 0
        || byte_count % 2 != 0
        || offset < size_of::<UnicodeString>()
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
    let args = unsafe { CommandLineToArgvW(wide.as_ptr(), &mut count) };
    if args.is_null() {
        return None;
    }
    let result = (count > 0).then(|| unsafe {
        std::slice::from_raw_parts(args, count as usize)
            .iter()
            .map(|arg| {
                let len = (0..).take_while(|&i| *arg.add(i) != 0).count();
                OsString::from_wide(std::slice::from_raw_parts(*arg, len))
            })
            .collect()
    });
    unsafe {
        LocalFree(args.cast());
    }
    result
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
        let args = command_line(unsafe { GetCurrentProcess() }).unwrap();
        let expected: Vec<_> = std::env::args_os().skip(1).collect();
        assert_eq!(args.get(1..).unwrap(), expected);
    }
}
