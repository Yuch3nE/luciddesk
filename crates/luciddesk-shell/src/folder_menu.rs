//! Native Shell background menu for the current directory.
use crate::native_menu::{
    Menu,
    commands::{
        LAST_SHELL_MENU_COMMAND_ID, menu_invocation, prune_background, shell_menu_command_offset,
    },
    popup::PopupOwner,
    site::SiteBinding,
};
use std::{
    cell::RefCell,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    rc::Rc,
};
use windows::{
    Win32::{
        Foundation::{E_NOINTERFACE, E_NOTIMPL, E_POINTER, HWND, POINT},
        System::{
            Com::{CoTaskMemFree, IServiceProvider, IServiceProvider_Impl},
            Ole::{IOleWindow, IOleWindow_Impl},
        },
        UI::Shell::{
            BHID_SFObject, CMF_EXTENDEDVERBS, CMF_NORMAL, CMF_SYNCCASCADEMENU, Common,
            IContextMenu, INewMenuClient, INewMenuClient_Impl, IShellFolder, IShellItem,
            NMCII_FOLDERS, NMCII_ITEMS, SHCreateItemFromIDList, SHCreateItemFromParsingName,
            SIGDN_FILESYSPATH,
        },
    },
    core::{BOOL, GUID, HSTRING, Interface, PCWSTR, Result, implement},
};
use windows_core::IUnknownImpl;

pub enum FolderMenuResult {
    Cancelled,
    Invoked { created: Option<PathBuf> },
}

#[implement(INewMenuClient, IServiceProvider, IOleWindow, Agile = false)]
struct NewClient(
    windows::apartment::ApartmentState<Rc<RefCell<Option<PathBuf>>>>,
    isize,
);

impl IOleWindow_Impl for NewClient_Impl {
    fn GetWindow(&self) -> Result<HWND> {
        Ok(HWND(self.1 as _))
    }

    fn ContextSensitiveHelp(&self, _: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}

impl INewMenuClient_Impl for NewClient_Impl {
    fn IncludeItems(&self) -> Result<i32> {
        Ok(NMCII_ITEMS.0 | NMCII_FOLDERS.0)
    }
    fn SelectAndEditItem(&self, pidl: *const Common::ITEMIDLIST, _: i32) -> Result<()> {
        let created = self.0.get()?;
        unsafe {
            let item: IShellItem = SHCreateItemFromIDList(pidl)?;
            let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            *created.borrow_mut() =
                Some(PathBuf::from(std::ffi::OsString::from_wide(name.as_wide())));
            CoTaskMemFree(Some(name.0.cast()));
        }
        Ok(())
    }
}
impl IServiceProvider_Impl for NewClient_Impl {
    fn QueryService(
        &self,
        service: *const GUID,
        iid: *const GUID,
        out: *mut *mut std::ffi::c_void,
    ) -> Result<()> {
        unsafe {
            if service.is_null() || iid.is_null() || out.is_null() {
                return Err(E_POINTER.into());
            }
            *out = std::ptr::null_mut();
            if *service != INewMenuClient::IID && *service != IOleWindow::IID {
                return Err(E_NOINTERFACE.into());
            }
            let client = self.to_interface::<INewMenuClient>();
            (client.vtable().base__.QueryInterface)(client.as_raw(), iid, out).ok()
        }
    }
}

fn background_context(owner: HWND, path: &Path) -> Result<IContextMenu> {
    if !path.is_dir() {
        return Err(windows::Win32::Foundation::E_INVALIDARG.into());
    }
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)?;
        let folder: IShellFolder = item.BindToHandler(None, &BHID_SFObject)?;
        folder.CreateViewObject(owner)
    }
}

/// Display the directory menu with modifiers supplied by the pane.
/// # Errors
/// Returns menu construction, readiness callback, or command invocation errors.
pub fn show_folder_menu(
    owner: HWND,
    path: &Path,
    extended: bool,
    theme: luciddesk_core::PanelTheme,
    ready: impl FnOnce(HWND) -> Result<Option<POINT>>,
) -> Result<FolderMenuResult> {
    let _active = crate::native_menu::ActiveMenu::acquire()?;
    let mut popup = PopupOwner::new(owner, theme)?;
    let context = background_context(popup.hwnd, path)?;
    let created = Rc::new(RefCell::new(None));
    let site: INewMenuClient = NewClient(
        windows::apartment::ApartmentState::new(created.clone()),
        popup.hwnd.0 as isize,
    )
    .into();
    let site_binding = SiteBinding::attach(&context, &site);
    unsafe {
        let menu = Menu::new()?;
        context
            .QueryContextMenu(
                menu.0,
                0,
                1,
                LAST_SHELL_MENU_COMMAND_ID,
                CMF_SYNCCASCADEMENU
                    | if extended {
                        CMF_EXTENDEDVERBS
                    } else {
                        CMF_NORMAL
                    },
            )
            .ok()?;
        prune_background(menu.0, &context);
        let Some((chosen, point)) = popup.track(menu.0, Some(&context), ready)? else {
            return Ok(FolderMenuResult::Cancelled);
        };
        let command = shell_menu_command_offset(chosen)
            .map(|offset| menu_invocation(owner, offset, Some(point)));
        let Some(mut command) = command else {
            return Ok(FolderMenuResult::Cancelled);
        };
        let directory = HSTRING::from(path.as_os_str());
        command.lpDirectoryW = PCWSTR(directory.as_ptr());
        let invoked = context.InvokeCommand((&raw const command).cast());
        if !crate::file_command::command_completed(invoked)? {
            return Ok(FolderMenuResult::Cancelled);
        }
        drop(site_binding);
        Ok(FolderMenuResult::Invoked {
            created: created.borrow_mut().take(),
        })
    }
}
