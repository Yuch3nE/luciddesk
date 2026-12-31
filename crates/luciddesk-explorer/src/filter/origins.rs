//! Optional, short-lived side channel for a single SET. Indexed by the exact
//! name order of that request. No paths, PIDLs or pointers in shared memory.
//! An old client / DLL can ignore this without changing the membership protocol.
use super::{diagnostics, wire::MAX_ITEMS};
use std::{
    os::windows::io::{FromRawHandle, OwnedHandle},
    sync::atomic::{AtomicI32, Ordering},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HWND, INVALID_HANDLE_VALUE},
    System::Memory::{
        CreateFileMappingW, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
        OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile,
    },
    UI::WindowsAndMessaging::{GetPropW, RemovePropW, SetPropW},
};

const ORIGINS: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.Filter.Origins.v1");
// The first pair stores (item count, icon size). The DLL publishes REPLIED
// in the size field only after writing the last position in the array.
type Pair = [AtomicI32; 2];
const REPLIED: i32 = -1;

/// Held by the controller until it observes the matching membership ACK.
pub struct OriginExchange {
    address: MEMORY_MAPPED_VIEW_ADDRESS,
    // Closing the last handle removes the name even while a view is mapped.
    _mapping: OwnedHandle,
    count: usize,
    publisher: Option<(HWND, u32)>,
}

impl OriginExchange {
    pub(super) fn publish(
        owner: HWND,
        sequence: u32,
        size: i32,
        points: &[Option<[i32; 2]>],
    ) -> Option<Self> {
        if size <= 0 {
            return None;
        }
        diagnostics::clear_origin_error(owner);
        let mut exchange = Self::map(owner, sequence, points.len(), true, owner)?;
        exchange.pairs()[0][0].store(i32::try_from(points.len()).ok()?, Ordering::Relaxed);
        exchange.write(points.iter().copied(), size);
        if unsafe { SetPropW(owner, ORIGINS, sequence as usize as _) } == 0 {
            diagnostics::origin_failure(owner, sequence, unsafe { GetLastError() });
            return None;
        }
        exchange.publisher = Some((owner, sequence));
        Some(exchange)
    }

    pub(super) fn open(view: HWND, owner: HWND, sequence: u32, count: usize) -> Option<Self> {
        diagnostics::clear_origin_error(view);
        if unsafe { GetPropW(owner, ORIGINS) } as usize != sequence as usize {
            return None;
        }
        let exchange = Self::map(owner, sequence, count, false, view)?;
        (exchange.status() > 0
            && exchange.pairs()[0][0].load(Ordering::Relaxed) == i32::try_from(count).ok()?)
        .then_some(exchange)
    }

    fn map(owner: HWND, sequence: u32, count: usize, create: bool, local: HWND) -> Option<Self> {
        if !(1..=MAX_ITEMS).contains(&count) || owner.is_null() || sequence == 0 {
            return None;
        }
        let name = windows_sys::wide(format!("Local\\LucidDesk.Origins.v1.{owner:p}.{sequence}"));
        let bytes = (count + 1) * size_of::<Pair>();
        unsafe {
            let handle = if create {
                let handle = CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    std::ptr::null(),
                    PAGE_READWRITE,
                    0,
                    u32::try_from(bytes).ok()?,
                    name.as_ptr(),
                );
                if !handle.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
                    CloseHandle(handle);
                    diagnostics::origin_failure(local, sequence, ERROR_ALREADY_EXISTS);
                    return None;
                }
                handle
            } else {
                OpenFileMappingW(FILE_MAP_WRITE, 0, name.as_ptr())
            };
            if handle.is_null() {
                diagnostics::origin_failure(local, sequence, GetLastError());
                return None;
            }
            let mapping = OwnedHandle::from_raw_handle(handle);
            let address = MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, bytes);
            if address.Value.is_null() {
                diagnostics::origin_failure(local, sequence, GetLastError());
                return None;
            }
            Some(Self {
                address,
                _mapping: mapping,
                count,
                publisher: None,
            })
        }
    }

    fn pairs(&self) -> &[Pair] {
        // MapViewOfFile checked the full length, returns a page-aligned start,
        // and the view remains mapped until this handle is dropped.
        unsafe { std::slice::from_raw_parts(self.address.Value.cast(), self.count + 1) }
    }

    fn status(&self) -> i32 {
        self.pairs()[0][1].load(Ordering::Acquire)
    }

    fn write(&self, points: impl Iterator<Item = Option<[i32; 2]>>, status: i32) {
        for (slot, point) in self.pairs()[1..].iter().zip(points) {
            let [x, y] = point.unwrap_or([i32::MAX; 2]);
            slot[0].store(x, Ordering::Relaxed);
            slot[1].store(y, Ordering::Relaxed);
        }
        self.pairs()[0][1].store(status, Ordering::Release);
    }

    pub(super) fn matches_size(&self, size: u32) -> bool {
        u32::try_from(self.status()) == Ok(size)
    }

    pub(super) fn points(&self) -> impl Iterator<Item = Option<[i32; 2]>> + '_ {
        self.pairs()[1..].iter().map(|slot| {
            let point = slot.each_ref().map(|v| v.load(Ordering::Relaxed));
            (!point.contains(&i32::MAX)).then_some(point)
        })
    }

    pub(super) fn reply(self, points: impl Iterator<Item = Option<[i32; 2]>>) {
        self.write(points, REPLIED);
    }

    /// Consume only after a successful poll. A missing reply means no manual layout was captured.
    #[must_use]
    pub fn confirmed(self) -> Option<Vec<Option<[i32; 2]>>> {
        (self.status() == REPLIED).then(|| self.points().collect())
    }
}

impl Drop for OriginExchange {
    fn drop(&mut self) {
        unsafe {
            if let Some((owner, sequence)) = self.publisher
                && GetPropW(owner, ORIGINS) as usize == sequence as usize
            {
                RemovePropW(owner, ORIGINS);
            }
            UnmapViewOfFile(self.address);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter::client::test_windows::Window;

    #[test]
    fn missing_mapping_is_reported_only_when_advertised_for_this_request() {
        let controller = Window::new();
        let desktop = Window::new();
        let (view, owner) = (desktop.hwnd, controller.hwnd);
        assert!(OriginExchange::open(view, owner, 7, 1).is_none());
        assert_eq!(diagnostics::origin_error(view, 7), None);
        unsafe { SetPropW(owner, ORIGINS, 7_usize as _); }
        assert!(OriginExchange::open(view, owner, 7, 1).is_none());
        assert_eq!(diagnostics::origin_error(view, 7), Some(windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND));
        assert_eq!(diagnostics::origin_error(view, 8), None);
        let _exchange = OriginExchange::publish(owner, 8, 32, &[None]).unwrap();
        assert!(OriginExchange::open(view, owner, 8, 1).is_some());
        assert_eq!(diagnostics::origin_error(view, 7), None);
    }

    #[test]
    fn exchange_is_bounded_and_only_consumed_by_the_matching_request() {
        let window = Window::new();
        let owner = window.hwnd;
        let input = [None, Some([0, 0]), Some([55, -2])];
        assert!(OriginExchange::publish(owner, 1, 32, &[]).is_none());
        assert!(OriginExchange::publish(owner, 1, 32, &vec![None; MAX_ITEMS + 1]).is_none());
        let client = OriginExchange::publish(owner, 1, 32, &input).unwrap();
        assert!(OriginExchange::open(owner, owner, 2, 3).is_none());
        assert!(OriginExchange::open(owner, owner, 1, 2).is_none());
        assert!(OriginExchange::publish(owner, 1, 32, &input).is_none());
        assert_eq!(diagnostics::origin_error(owner, 1), Some(ERROR_ALREADY_EXISTS));
        let peer = OriginExchange::open(owner, owner, 1, 3).unwrap();
        assert!(peer.matches_size(32));
        assert!(!peer.matches_size(48));
        assert_eq!(peer.points().collect::<Vec<_>>(), input);
        peer.reply(input.into_iter().rev());
        assert_eq!(client.confirmed().unwrap(), [input[2], input[1], None]);
        assert!(OriginExchange::open(owner, owner, 1, 3).is_none());

        // Old DLLs acknowledge SET without opening the optional exchange.
        let client = OriginExchange::publish(owner, 2, 32, &input).unwrap();
        assert!(client.confirmed().is_none());
        assert!(unsafe { GetPropW(owner, ORIGINS) }.is_null());
    }
}
