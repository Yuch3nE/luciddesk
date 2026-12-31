//! Checked Win32 resources with explicit ownership transfers.
mod bitmap;
mod task_mem;
pub use bitmap::DibSection;
pub use task_mem::{Pidl, TaskMemWide};

use crate::{
    Win32::{
        Foundation::{E_INVALIDARG, HANDLE, HGLOBAL, HWND},
        Graphics::Gdi::{HRGN, SetWindowRgn},
        System::{
            Com::{
                DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
            },
            DataExchange::{
                CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW,
                SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{CF_UNICODETEXT, ReleaseStgMedium},
        },
        UI::WindowsAndMessaging::{CreatePopupMenu, HMENU},
    },
    core::{Error, Owned, PCWSTR, Result},
};

/// # Errors
/// Returns the system error if Windows cannot create a popup menu.
pub fn create_popup_menu() -> Result<Owned<HMENU>> {
    unsafe { Ok(Owned::new(CreatePopupMenu()?)) }
}

/// Transfer a new clipping region to the window on success. A failed allocation
/// must leave the existing clip intact, since a null region would remove it.
#[must_use]
pub fn set_window_region(hwnd: HWND, region: Owned<HRGN>) -> bool {
    if region.is_invalid() || unsafe { SetWindowRgn(hwnd, Some(*region), true) } == 0 {
        return false;
    }
    let _ = Owned::into_raw(region);
    true
}

fn global_copy<T: Copy>(value: &[T]) -> Result<Owned<HGLOBAL>> {
    let bytes = std::mem::size_of_val(value);
    if bytes == 0 {
        return Err(Error::from_hresult(E_INVALIDARG));
    }
    unsafe {
        let memory = Owned::new(GlobalAlloc(GMEM_MOVEABLE, bytes)?);
        let target = GlobalLock(*memory);
        if target.is_null() {
            return Err(Error::from_thread());
        }
        std::ptr::copy_nonoverlapping(value.as_ptr().cast::<u8>(), target.cast(), bytes);
        let _ = GlobalUnlock(*memory);
        Ok(memory)
    }
}

/// Copy a NUL-terminated UTF-16 string, keeping the old clipboard until allocation succeeds.
///
/// # Errors
/// Rejects unterminated input and propagates allocation and clipboard write failures.
pub fn copy_wide_text(owner: HWND, text: &[u16]) -> Result<()> {
    if text.last() != Some(&0) {
        return Err(Error::from_hresult(E_INVALIDARG));
    }
    let memory = global_copy(text)?;
    unsafe {
        OpenClipboard(Some(owner))?;
        let result = EmptyClipboard().and_then(|()| {
            SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(memory.0)))?;
            // The clipboard owns the allocation from this point on.
            let _ = Owned::into_raw(memory);
            Ok(())
        });
        let _ = CloseClipboard();
        result
    }
}

/// # Errors
/// Returns any allocation or clipboard write error from [`copy_wide_text`].
pub fn copy_text(owner: HWND, text: &str) -> Result<()> {
    copy_wide_text(owner, &text.encode_utf16().chain([0]).collect::<Vec<_>>())
}

/// # Errors
/// Returns an error if Windows cannot register a valid clipboard format ID.
///
/// # Safety
/// `name` must point to a NUL-terminated clipboard format name.
pub unsafe fn global_format(name: PCWSTR) -> Result<FORMATETC> {
    let id = unsafe { RegisterClipboardFormatW(name) };
    if id == 0 {
        return Err(Error::from_thread());
    }
    Ok(FORMATETC {
        cfFormat: u16::try_from(id).map_err(|_| Error::from_hresult(E_INVALIDARG))?,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    })
}

/// Copy a fixed-size prefix of a Shell data object, releasing the medium on every path.
///
/// # Safety
/// `name` must be NUL-terminated. The requested format must contain initialized
/// bytes and every bit pattern must be valid for the pointer-free type `T`.
pub unsafe fn read_global_data<T: Copy>(data: &IDataObject, name: PCWSTR, out: &mut [T]) -> Option<()> {
    let format = unsafe { global_format(name) }.ok()?;
    let mut medium = unsafe { data.GetData(&raw const format) }.ok()?;
    let bytes = std::mem::size_of_val(out);
    let mut copied = None;
    unsafe {
        if medium.tymed == format.tymed && GlobalSize(medium.u.hGlobal) >= bytes {
            let source = GlobalLock(medium.u.hGlobal);
            if !source.is_null() {
                std::ptr::copy_nonoverlapping(source.cast::<u8>(), out.as_mut_ptr().cast(), bytes);
                let _ = GlobalUnlock(medium.u.hGlobal);
                copied = Some(());
            }
        }
        ReleaseStgMedium(&raw mut medium);
    }
    copied
}

/// # Errors
/// Propagates failures from format registration, memory allocation and `IDataObject::SetData`.
///
/// # Safety
/// `name` must name a registered format using a NUL-terminated string.
/// `value` must be the format's complete, pointer-free binary representation.
pub unsafe fn set_global_data<T: Copy>(data: &IDataObject, name: PCWSTR, value: T) -> Result<()> {
    let format = unsafe { global_format(name)? };
    let memory = global_copy(std::slice::from_ref(&value))?;
    let medium = STGMEDIUM {
        tymed: format.tymed,
        u: STGMEDIUM_0 { hGlobal: *memory },
        ..Default::default()
    };
    unsafe { data.SetData(&raw const format, &raw const medium, true)? };
    // fRelease transfers the HGLOBAL to the data object on success.
    let _ = Owned::into_raw(memory);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movable_memory_contains_the_full_utf16_buffer() {
        let text: Vec<_> = "文件📂\r\n\0".encode_utf16().collect();
        let memory = global_copy(&text).unwrap();
        unsafe {
            assert!(GlobalSize(*memory) >= std::mem::size_of_val(text.as_slice()));
            let data = GlobalLock(*memory).cast::<u16>();
            assert!(!data.is_null());
            let actual = std::slice::from_raw_parts(data, text.len()).to_vec();
            let _ = GlobalUnlock(*memory);
            assert_eq!(actual, text);
        }
    }

    #[test]
    fn empty_or_unterminated_text_fails_before_opening_the_clipboard() {
        for text in [&[][..], &[65u16][..]] {
            let error = copy_wide_text(HWND::default(), text).unwrap_err();
            assert_eq!(error.code(), E_INVALIDARG);
        }
    }
}
