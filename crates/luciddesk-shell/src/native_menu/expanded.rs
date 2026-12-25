//! Explorer's classic "Show more options" menu. Only the explicit expansion
//! uses this optional Shell service. It never selects anything on the desktop.
use crate::{ShellIdentity, desktop, namespace::Pidl};
use std::{ffi::OsString, os::windows::ffi::OsStringExt, ptr};
use windows::{
    Win32::{
        Foundation::{
            E_ABORT, E_INVALIDARG, E_NOINTERFACE, E_NOTIMPL, E_POINTER, ERROR_CANCELLED, HWND,
            POINT,
        },
        System::{
            Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance, IDispatch},
            Variant::VARIANT,
        },
        UI::Shell::{
            CMF_EXTENDEDVERBS, CMF_ITEMMENU, COPYENGINE_E_USER_CANCELLED, IContextMenu,
            IContextMenuSite, IParentAndItem, IShellDispatch, IShellFolderViewDual, IShellView,
            IShellWindows, SVGIO_BACKGROUND, ShellWindows,
        },
    },
    core::{BSTR, Interface, Result},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetShellWindow, GetWindowThreadProcessId, SetForegroundWindow,
};

// IShellFolder::GetUIObjectOf requires children of one folder. Never send
// partial search results, ambiguous parsing names or drive roots to Explorer.
fn common_parent(items: &[ShellIdentity]) -> Option<&str> {
    let first = items.first()?.file_system_path()?;
    let parent = first.parent()?;
    if !parent.is_absolute()
        || !items.iter().all(|item| {
            item.file_system_path().is_some_and(|path| {
                path.parent() == Some(parent) && path.file_name().and_then(|s| s.to_str()).is_some()
            })
        })
    {
        return None;
    }
    parent.to_str()
}

// A locally bound IContextMenu can display verbs but cannot pin to the
// taskbar. Obtain both the parent folder and the context in Explorer's STA.
fn context(view: &IShellView, parent: &str, items: &[ShellIdentity]) -> Result<IContextMenu> {
    unsafe {
        let background: IDispatch = view.GetItemObject(SVGIO_BACKGROUND)?;
        let automation: IShellFolderViewDual = background.cast()?;
        let shell: IShellDispatch = automation.Application()?.cast()?;
        let folder = shell.NameSpace(&VARIANT::from(parent))?;
        let mut children = Vec::with_capacity(items.len());
        let mut source = None;
        for item in items {
            let path = item.file_system_path().ok_or(E_INVALIDARG)?;
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or(E_INVALIDARG)?;
            let entry = folder.ParseName(&BSTR::from(name))?;
            // ParseName can also accept display names with hidden extensions.
            let actual = OsString::from_wide(&entry.Path()?);
            if !actual.eq_ignore_ascii_case(path.as_os_str()) {
                return Err(E_INVALIDARG.into());
            }
            let pair: IParentAndItem = entry.cast()?;
            let mut child = ptr::null_mut();
            pair.GetParentAndItem(
                None,
                source.is_none().then_some(&raw mut source),
                Some(&raw mut child),
            )?;
            children.push(Pidl::new(child)?);
        }
        let pointers: Vec<_> = children.iter().map(Pidl::as_ptr).collect();
        source
            .ok_or(E_POINTER)?
            .GetUIObjectOf(HWND::default(), &pointers, None)
    }
}

struct ExplorerMenu {
    site: IContextMenuSite,
    context: IContextMenu,
    desktop: HWND,
}

fn prepare(parent: &str, items: &[ShellIdentity]) -> Result<ExplorerMenu> {
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let view = desktop::shell_view(&windows)?;
        let site = view.cast()?;
        let mut process = 0;
        let mut shell = 0;
        let desktop = HWND(GetAncestor(view.GetWindow()?.0, GA_ROOT));
        GetWindowThreadProcessId(desktop.0, &raw mut process);
        GetWindowThreadProcessId(GetShellWindow(), &raw mut shell);
        if process == 0 || process != shell {
            return Err(E_NOINTERFACE.into());
        }
        Ok(ExplorerMenu {
            site,
            context: context(&view, parent, items)?,
            desktop,
        })
    }
}

// The site displays AND invokes. Only retry for an unavailable service, never
// after a cancellation, successful dispatch or ambiguous command failure.
fn handled(result: Result<()>) -> Result<bool> {
    match result {
        Ok(()) => Ok(true),
        Err(e) if matches!(e.code(), E_NOTIMPL | E_NOINTERFACE) => Ok(false),
        Err(e)
            if matches!(e.code(), E_ABORT | COPYENGINE_E_USER_CANCELLED)
                || e.code() == ERROR_CANCELLED.to_hresult() =>
        {
            Ok(true)
        }
        Err(e) => Err(e),
    }
}

pub(crate) fn try_show(owner: HWND, items: &[ShellIdentity], point: POINT) -> Result<bool> {
    let Some(parent) = common_parent(items) else {
        return Ok(false);
    };
    let menu = match prepare(parent, items) {
        Ok(menu) => menu,
        Err(error) => {
            luciddesk_diagnostics::log(
                luciddesk_diagnostics::Level::Debug,
                "shell.menu.classic",
                &format!("Explorer menu unavailable, using local menu: {error}"),
            );
            return Ok(false);
        }
    };
    unsafe {
        // Otherwise Explorer may leave the popup open on Esc or outside clicks.
        if SetForegroundWindow(menu.desktop.0) == 0 {
            return Ok(false);
        }
        let _focus = super::ReturnFocus {
            owner,
            desktop: menu.desktop,
        };
        // Without EXTENDEDVERBS Explorer can reopen the compact menu. The
        // desktop view does not own the panel's inline rename editor.
        handled(menu.site.DoContextMenuPopup(
            &menu.context,
            CMF_ITEMMENU | CMF_EXTENDEDVERBS,
            point,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::E_FAIL;

    fn file(path: &str) -> ShellIdentity {
        ShellIdentity::FileSystem {
            path: path.into(),
            volume_id: None,
            file_id: None,
        }
    }

    #[test]
    fn requires_one_complete_filesystem_selection() {
        let link = file(r"C:\Apps\工具.lnk");
        let other = file(r"C:\Apps\other.exe");
        assert_eq!(common_parent(std::slice::from_ref(&link)), Some(r"C:\Apps"));
        assert_eq!(common_parent(&[link.clone(), other]), Some(r"C:\Apps"));
        for items in [
            vec![],
            vec![file(r"C:\")],
            vec![file(r"relative\app.lnk")],
            vec![link.clone(), file(r"D:\Apps\other.exe")],
            vec![
                link,
                ShellIdentity::Namespace {
                    parsing_name: "shell:RecycleBinFolder".into(),
                },
            ],
        ] {
            assert_eq!(common_parent(&items), None);
        }
    }

    #[test]
    fn mixed_search_results_take_local_path_before_com_or_focus_changes() {
        let items = [file(r"C:\One\app.lnk"), file(r"C:\Two\app.lnk")];
        assert!(!try_show(HWND::default(), &items, POINT::default()).unwrap());
    }

    #[test]
    fn only_unavailable_sites_allow_a_second_popup() {
        assert!(handled(Ok(())).unwrap());
        for code in [E_NOTIMPL, E_NOINTERFACE] {
            assert!(!handled(Err(code.into())).unwrap());
        }
        for code in [
            E_ABORT,
            ERROR_CANCELLED.to_hresult(),
            COPYENGINE_E_USER_CANCELLED,
        ] {
            assert!(handled(Err(code.into())).unwrap());
        }
        assert_eq!(handled(Err(E_FAIL.into())).unwrap_err().code(), E_FAIL);
    }

    #[test]
    #[ignore = "requires an interactive Windows Explorer desktop"]
    fn explorer_resolves_single_and_multiple_items() {
        let _sta = crate::ShellApartment::initialize_sta().unwrap();
        let root = std::env::var("SystemRoot").unwrap();
        let items = [
            file(&format!(r"{root}\System32\charmap.exe")),
            file(&format!(r"{root}\System32\notepad.exe")),
        ];
        for selection in [&items[..1], &items[..]] {
            let menu = prepare(common_parent(selection).unwrap(), selection).unwrap();
            assert!(!menu.desktop.0.is_null());
        }
    }
}
