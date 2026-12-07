//! Isolated Shell selection for native menus. Never adds items to the desktop.
mod callback;
mod classic;
mod commands;
mod cursor;
mod lifecycle;
mod presenter;
mod selection;
#[cfg(test)]
mod recovery_tests;

pub mod worker;
use super::wire::MenuContext;
use luciddesk_menu::session::{self, CLOSED as MENU_CLOSED, INVOCATION as MENU_INVOCATION};
use selection::ResolvedTargets;
use std::{
    cell::{Cell, RefCell},
    ptr::null_mut,
    rc::Rc,
    sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering}},
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG, HWND, RECT},
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Ole::IObjectWithSite,
        },
        UI::Shell::*,
    },
    core::{IUnknown, Interface, Result},
};
use windows_sys::Win32::UI::{
    Controls::*,
    Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
    WindowsAndMessaging::*,
};
const SUBCLASS: usize = 0x4c504d48;
static NEXT_INVOCATION: AtomicUsize = AtomicUsize::new(1);

fn publish_invocation(hwnd: windows_sys::Win32::Foundation::HWND) -> Result<()> {
    let id = NEXT_INVOCATION.try_update(Ordering::Relaxed, Ordering::Relaxed, |id| {
        Some(id.wrapping_add(1).max(1))
    }).unwrap();
    unsafe {
        for property in [MENU_CLOSED, session::EXPANDING, session::OPEN_ERROR, session::DISMISS_REQUESTED,
            session::ROUTING_COMMAND, session::COMMAND_STARTED, session::RENAME] {
            RemovePropW(hwnd, property);
        }
        if SetPropW(hwnd, MENU_INVOCATION, id as _) == 0 {
            return Err(windows::core::Error::from_thread());
        }
    }
    Ok(())
}

fn compact_available(owner: windows_sys::Win32::Foundation::HWND) -> bool {
    !cfg!(feature = "menu-diagnostics") || unsafe {
        GetPropW(owner, windows_sys::w!("LucidDesk.Test.ForceClassic")).is_null()
    }
}

fn inspectable(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_APPWINDOW as isize != 0 }
}

pub struct MenuHost {
    browser: IExplorerBrowser,
    hwnd: windows_sys::Win32::Foundation::HWND,
    view: Option<IShellView>,
    presenter: Option<presenter::NativePresenter>,
    callbacks: Option<Rc<MenuCallbacks>>,
    names: Vec<String>,
}
struct MenuCallbacks {
    first: Rc<Cell<Option<u32>>>,
    open_message: u32,
    dismiss_message: u32,
    busy: Cell<bool>,
    view: IShellView,
    context: Cell<MenuContext>,
    presenter: Option<presenter::NativePresenter>,
    invocation: lifecycle::Invocation,
    retired: Cell<bool>,
    classic: RefCell<Option<IContextMenu>>,
    native_popup: RefCell<Option<luciddesk_menu::MenuFrame>>,
    #[cfg(test)]
    previous_test_command: RefCell<Option<lifecycle::Ticket>>,
}
impl MenuCallbacks {
    fn release_native_popup(&self) {
        let frame = self.native_popup.borrow_mut().take();
        drop(frame);
    }

    fn show_popup(
        &self,
        hwnd: windows_sys::Win32::Foundation::HWND,
        menu: &IContextMenu,
        context: MenuContext,
    ) -> Result<()> {
        let invocation = self.invocation.ticket(hwnd);
        if let Some(presenter) = &self.presenter {
            let error = match self.view.cast::<IContextMenuSite>() {
                Ok(site) => {
                    // CDefView can open a classic popup directly, including
                    // after the original call returns for Show more options.
                    let frame = luciddesk_menu::MenuFrame::follow_system_theme(hwnd);
                    *self.native_popup.borrow_mut() = frame;
                    let shown = unsafe {
                        #[cfg(test)]
                        let force_failure = !RemovePropW(hwnd, recovery_tests::FORCE_OPEN_ERROR).is_null();
                        #[cfg(not(test))]
                        let force_failure = false;
                        if force_failure {
                            Err(windows::Win32::Foundation::E_NOINTERFACE.into())
                        } else {
                            site.DoContextMenuPopup(menu, CMF_ITEMMENU | CMF_CANRENAME,
                                windows::Win32::Foundation::POINT { x: context.x, y: context.y }).ok()
                        }
                    };
                    let Err(error) = shown else { return Ok(()); };
                    let no_classic = self.native_popup.borrow().as_ref().is_some_and(|frame| !frame.saw_popup());
                    self.release_native_popup();
                    let interacted = [MENU_CLOSED, session::EXPANDING, session::COMMAND_STARTED]
                        .into_iter().any(|property| unsafe { !GetPropW(hwnd, property).is_null() });
                    if presenter.attempted_show() || !no_classic || interacted {
                        return Err(error);
                    }
                    error
                }
                Err(error) => error,
            };
            // No popup or command has started. Close the failed presenter before
            // retrying with the same validated selection and the public API.
            if !invocation.active() {
                return Err(error);
            }
            invocation.set(session::EXPANDING, 1);
            if presenter.close().is_err() {
                return Err(error);
            }
            self.retired.set(true);
            invocation.set(windows_sys::w!("LucidDesk.Menu.PresenterError"), error.code().0 as u32 as usize);
            invocation.set(windows_sys::w!("LucidDesk.Menu.Presenter"), 2);
        }
        let result = classic::show(hwnd, menu, context, &self.classic, &self.invocation);
        unsafe { RemovePropW(hwnd, session::EXPANDING) };
        result
    }
}
impl MenuHost {
    fn create(
        targets: &ResolvedTargets,
        context: MenuContext,
        cancelled: Arc<AtomicBool>,
    ) -> Result<Self> {
        Self::create_impl(targets, context, cancelled, compact_available(context.owner as _))
    }
    fn create_impl(
        targets: &ResolvedTargets,
        context: MenuContext,
        cancelled: Arc<AtomicBool>,
        compact_available: bool,
    ) -> Result<Self> {
        let names = &targets.names;
        let items = &targets.items;
        unsafe {
            if names.is_empty() || IsWindow(context.owner as _) == 0 {
                return Err(E_INVALIDARG.into());
            }
            let open_message = RegisterWindowMessageW(session::OPEN);
            let dismiss_message = RegisterWindowMessageW(session::DISMISS);
            if open_message == 0 || dismiss_message == 0 {
                return Err(windows::core::Error::from_thread());
            }
            let browser: IExplorerBrowser =
                CoCreateInstance(&ExplorerBrowser, None, CLSCTX_INPROC_SERVER)?;
            // A clipped native host supplies DPI/focus/selection context. No desktop
            // icons are drawn here; only the separate system popup is presented.
            let mut instance = null_mut();
            windows_sys::Win32::System::LibraryLoader::GetModuleHandleExW(
                windows_sys::Win32::System::LibraryLoader::GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | windows_sys::Win32::System::LibraryLoader::GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                (host_messages as *const ()).cast(), &raw mut instance);
            let class = windows_sys::w!("LucidDesk.IsolatedShellHost.v1");
            let definition = WNDCLASSW {
                lpfnWndProc: Some(host_messages),
                hInstance: instance,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                lpszClassName: class,
                ..Default::default()
            };
            RegisterClassW(&definition);
            // LUCIDDESK_INSPECT marks the test Pane as APPWINDOW. Carry that
            // inspectability to its menu host without changing its empty region.
            let inspect = inspectable(context.owner as _);
            let hwnd = CreateWindowExW(
                (if inspect {
                    WS_EX_APPWINDOW
                } else {
                    WS_EX_TOOLWINDOW
                }) | WS_EX_NOACTIVATE,
                class,
                windows_sys::w!("LucidDesk Menu Host"),
                WS_POPUP,
                context.x.saturating_sub(32),
                context.y.saturating_sub(32),
                640,
                480,
                null_mut(),
                null_mut(),
                instance,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return Err(windows::core::Error::from_thread());
            }
            let region = windows_sys::Win32::Graphics::Gdi::CreateRectRgn(0, 0, 0, 0);
            if windows_sys::Win32::Graphics::Gdi::SetWindowRgn(hwnd, region, 0) == 0 {
                windows_sys::Win32::Graphics::Gdi::DeleteObject(region);
                DestroyWindow(hwnd);
                return Err(windows::core::Error::from_thread());
            }
            let mut host = Self {
                browser,
                hwnd,
                view: None,
                presenter: None,
                callbacks: None,
                names: names.to_vec(),
            };
            host.browser
                .Initialize(
                    HWND(hwnd),
                    &RECT {
                        left: 0,
                        top: 0,
                        right: 640,
                        bottom: 480,
                    },
                    Some(&FOLDERSETTINGS {
                        ViewMode: FVM_ICON as u32,
                        fFlags: FWF_AUTOARRANGE as u32,
                    }),
                )
                .ok().map_err(|e| {
                    windows::core::Error::new(e.code(), format!("独立视图初始化失败：{e}"))
                })?;
            host.browser
                .SetOptions(EBO_NAVIGATEONCE | EBO_NOTRAVELLOG).ok()?;
            host.browser
                .FillFromObject(None::<&IUnknown>, EBF_NODROPTARGET)
                .ok().map_err(|e| {
                    windows::core::Error::new(e.code(), format!("独立集合初始化失败：{e}"))
                })?;
            let folder: IFolderView2 = host.browser.GetCurrentView().map_err(|e| {
                windows::core::Error::new(e.code(), format!("获取独立视图失败：{e}"))
            })?;
            let results: IResultsFolder = folder.GetFolder().map_err(|e| {
                windows::core::Error::new(e.code(), format!("获取独立集合失败：{e}"))
            })?;
            for item in items {
                results.AddItem(item).ok()?;
            }
            selection::wait_for_targets(&folder, items)?;
            // Select the isolated result set, including mixed folders and namespace
            // items. Validate identities before any menu can invoke a command.
            selection::select_all(&folder, items.len())?;
            let selected: IShellItemArray = folder.Items(SVGIO_SELECTION as u32)?;
            if !selection::contains_all(&selected, items)? {
                return Err(windows::core::Error::new(E_FAIL, "独立菜单目标校验失败"));
            }
            let view: IShellView = folder.cast()?;
            let first = Rc::new(Cell::new(None));
            let invocation = lifecycle::Invocation::new(cancelled);

            let presenter = if compact_available {
                presenter::NativePresenter::create(
                    &view,
                    HWND(hwnd),
                    first.clone(),
                    &invocation,
                )
                .and_then(|presenter| {
                    let site: IObjectWithSite = host.browser.cast()?;
                    site.SetSite(&presenter.service()).ok()?;
                    Ok(presenter)
                })
                .inspect_err(|_error| {
                    if let Ok(hwnd) = view.GetWindow() {
                        SetPropW(hwnd.0, windows_sys::w!("LucidDesk.Menu.PresenterError"), _error.code().0 as u32 as usize as _);
                    }
                })
                .ok()
            } else {
                None
            };
            // A missing private capability affects only the compact presenter.
            // The validated Shell selection still supplies a public classic menu.
            host.presenter = presenter.clone();
            let view_hwnd = view.GetWindow()?.0;
            publish_invocation(view_hwnd)?;
            SetPropW(view_hwnd, windows_sys::w!("LucidDesk.Menu.Presenter"),
                if presenter.is_some() { 1usize } else { 2usize } as _);
            let callbacks = Rc::new(MenuCallbacks {
                first,
                open_message,
                dismiss_message,
                busy: Cell::new(false),
                view: view.clone(),
                context: Cell::new(context),
                presenter,
                invocation,
                retired: Cell::new(false),
                classic: RefCell::new(None),
                native_popup: RefCell::new(None),
                #[cfg(test)]
                previous_test_command: RefCell::new(None),
            });
            let registered = Rc::into_raw(Rc::clone(&callbacks));
            if SetWindowSubclass(
                view_hwnd,
                Some(menu_messages),
                SUBCLASS,
                registered as usize,
            ) == 0
            {
                let error = windows::core::Error::from_thread();
                drop(Rc::from_raw(registered));
                return Err(error);
            }
            host.callbacks = Some(callbacks);
            host.view = Some(view);
            Ok(host)
        }
    }
    pub fn is_busy(&self) -> bool {
        self.callbacks
            .as_ref()
            .is_some_and(|callbacks| callbacks.busy.get())
    }
    /// Reuse only an idle host whose complete live identity set still matches.
    /// A disappeared/renamed target must never invoke a cached, stale selection.
    fn reprepare(
        &mut self,
        targets: &ResolvedTargets,
        context: MenuContext,
        cancelled: Arc<AtomicBool>,
    ) -> Result<bool> {
        if self.is_busy() || self.has_owned_windows() {
            return Ok(false);
        }
        unsafe {
            let callbacks = self.callbacks.as_ref().ok_or(E_FAIL)?;
            if callbacks.retired.get() {
                return Ok(false);
            }
            let owner = context.owner as _;
            if IsWindow(owner) == 0 || !compact_available(owner)
                || inspectable(self.hwnd) != inspectable(owner)
            {
                return Ok(false);
            }
            let items = &targets.items;
            let folder: IFolderView2 = callbacks.view.cast()?;
            if self.names != targets.names {
                // Preserve the native presenter and Shell view across target changes.
                // A partially updated collection must never be used for commands.
                callbacks.retired.set(true);
                let results: IResultsFolder = folder.GetFolder()?;
                results.RemoveAll().ok().map_err(|e| windows::core::Error::new(e.code(), format!("清空菜单集合失败：{e}")))?;
                for item in items { results.AddItem(item).ok().map_err(|e| windows::core::Error::new(e.code(), format!("更新菜单集合失败：{e}")))?; }
                selection::wait_for_targets(&folder, items).map_err(|e| windows::core::Error::new(e.code(), format!("等待替换菜单集合失败：{e}")))?;
            }
            else {
                let live: IShellItemArray = folder.Items(SVGIO_ALLVIEW as u32)?;
                if !selection::contains_all(&live, items)? {
                    return Ok(false);
                }
            }
            selection::select_all(&folder, items.len()).map_err(|e| windows::core::Error::new(e.code(), format!("选中新菜单集合失败：{e}")))?;
            let selected: IShellItemArray = folder.Items(SVGIO_SELECTION as u32).map_err(|e| windows::core::Error::new(e.code(), format!("读取新菜单选择失败：{e}")))?;
            if !selection::contains_all(&selected, items)? {
                return Err(windows::core::Error::new(E_FAIL, "切换菜单后选择目标不一致"));
            }
            let view_hwnd = self.view_hwnd()? as _;
            publish_invocation(view_hwnd)?;
            self.names.clone_from(&targets.names);
            callbacks.retired.set(false);
            callbacks.context.set(context);
            callbacks.invocation.reset(cancelled);
            SetWindowPos(
                self.hwnd,
                null_mut(),
                context.x.saturating_sub(32),
                context.y.saturating_sub(32),
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
            );
            Ok(true)
        }
    }
    pub fn finish(&self, cancel: bool) -> Result<()> {
        if let Some(callbacks) = &self.callbacks {
            callbacks.invocation.cancel();
            let result = if cancel {
                callbacks.retired.set(true);
                callbacks.presenter.as_ref().map_or(Ok(()), presenter::NativePresenter::close)
            } else {
                Ok(())
            };
            callbacks.release_native_popup();
            result?;
            callbacks.busy.set(false);
        }
        Ok(())
    }
    fn invalidate(&self) {
        if let Some(callbacks) = &self.callbacks {
            callbacks.retired.set(true);
            callbacks.invocation.cancel();
        }
    }
    pub fn has_owned_windows(&self) -> bool {
        struct Search {
            root: windows_sys::Win32::Foundation::HWND,
            found: bool,
        }
        unsafe extern "system" fn visit(
            hwnd: windows_sys::Win32::Foundation::HWND,
            data: isize,
        ) -> i32 {
            unsafe {
                let search = &mut *(data as *mut Search);
                if hwnd != search.root
                    && IsWindowVisible(hwnd) != 0
                    && GetAncestor(hwnd, GA_ROOTOWNER) == search.root
                {
                    search.found = true;
                    return 0;
                }
                1
            }
        }
        let mut search = Search {
            root: self.hwnd,
            found: false,
        };
        unsafe {
            EnumWindows(Some(visit), (&raw mut search) as isize);
        }
        search.found
    }
    pub fn view_hwnd(&self) -> Result<isize> {
        unsafe { Ok(self.view.as_ref().ok_or(E_FAIL)?.GetWindow()?.0 as isize) }
    }
}

fn mark_popup_closed(hwnd: windows_sys::Win32::Foundation::HWND) {
    unsafe { SetPropW(hwnd, MENU_CLOSED, 1usize as _) };
}
impl Drop for MenuHost {
    fn drop(&mut self) {
        unsafe {
            // Close XAML while its Shell callback and windows are still alive.
            if let Some(presenter) = &self.presenter {
                let _ = presenter.close();
            }
            if let Some(callbacks) = &self.callbacks {
                callbacks.release_native_popup();
            }
            if let (Some(view), Some(callbacks)) = (&self.view, &self.callbacks)
                && let Ok(hwnd) = view.GetWindow()
            {
                let pointer = Rc::as_ptr(callbacks);
                let mut registered = 0;
                if windows_sys::Win32::UI::Shell::GetWindowSubclass(
                    hwnd.0, Some(menu_messages), SUBCLASS, &raw mut registered,
                ) != 0 && registered == pointer as usize
                {
                    detach_menu_messages(hwnd.0, registered as *const MenuCallbacks);
                }
            }
            if let Ok(site) = self.browser.cast::<IObjectWithSite>() {
                let _ = site.SetSite(None::<&IUnknown>);
            }
            let _ = self.browser.Destroy();
            DestroyWindow(self.hwnd);
            // DLL-owned classes are not automatically removed when a DLL unloads.
            // Only the last destroyed host can unregister the shared class.
            unregister_host_class();
        }
    }
}
fn unregister_host_class() {
    unsafe {
        let mut instance = null_mut();
        windows_sys::Win32::System::LibraryLoader::GetModuleHandleExW(
            windows_sys::Win32::System::LibraryLoader::GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS
                | windows_sys::Win32::System::LibraryLoader::GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            (host_messages as *const ()).cast(), &raw mut instance);
        UnregisterClassW(windows_sys::w!("LucidDesk.IsolatedShellHost.v1"), instance);
    }
}
unsafe fn detach_menu_messages(
    hwnd: windows_sys::Win32::Foundation::HWND,
    pointer: *const MenuCallbacks,
) {
    unsafe {
        if RemoveWindowSubclass(hwnd, Some(menu_messages), SUBCLASS) != 0 {
            drop(Rc::from_raw(pointer));
        }
    }
}
unsafe extern "system" fn menu_messages(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    data: usize,
) -> isize {
    unsafe {
        let pointer = data as *const MenuCallbacks;
        Rc::increment_strong_count(pointer);
        let callbacks = Rc::from_raw(pointer);
        if msg == WM_NCDESTROY {
            detach_menu_messages(hwnd, pointer);
        }
        #[cfg(test)]
        if recovery_tests::simulate(hwnd, msg, wp, &callbacks) {
            return 0;
        }
        if let Some(presenter) = &callbacks.presenter
            && presenter.is_command_message(msg)
        {
            let invocation = callbacks.invocation.ticket(hwnd);
            if callbacks.busy.get() && !callbacks.retired.get()
                && presenter.attempted_show() && invocation.active()
            {
                let _routing = invocation.route();
                presenter.invoke(wp);
            }
            return 0;
        }
        let dismiss = msg == callbacks.dismiss_message;
        if dismiss && (wp == 0 || GetPropW(hwnd, MENU_INVOCATION) as usize != wp) {
            return 0;
        }
        if dismiss || (msg == WM_CANCELMODE && callbacks.invocation.cancelled()) {
            callbacks.invocation.cancel();
            if let Some(presenter) = &callbacks.presenter {
                presenter.dismiss();
            }
            EndMenu();
            if dismiss {
                RemovePropW(hwnd, session::EXPANDING);
                mark_popup_closed(hwnd);
            }
            return 0;
        }
        let classic_menu = callbacks.classic.borrow().clone();
        if let Some(menu) = classic_menu
            && let Some(result) = luciddesk_menu::dispatch_shell_menu_message(&menu, msg, wp, lp)
        {
            return result;
        }
        if msg == WM_NOTIFY && lp != 0 {
            let header = &*(lp as *const NMHDR);
            if matches!(header.code, LVN_BEGINLABELEDITA | LVN_BEGINLABELEDITW)
                && GetParent(header.hwndFrom) == hwnd
            {
                let command_started = !GetPropW(hwnd, session::COMMAND_STARTED).is_null()
                    || !GetPropW(hwnd, session::EXPANDING).is_null();
                if callbacks.busy.get() && command_started {
                    let invocation = callbacks.invocation.ticket(hwnd);
                    if invocation.active() && let Err(error) = invocation.rename() {
                        invocation.set(session::OPEN_ERROR, error.code().0 as u32 as usize);
                    }
                }
                return 1;
            }
        }
        // UI activation must happen on the Shell STA, after the app has installed
        // its popup observer and handed foreground permission to Explorer.
        if msg == callbacks.open_message {
            if wp == 0 || GetPropW(hwnd, MENU_INVOCATION) as usize != wp
                || callbacks.invocation.cancelled() || callbacks.retired.get()
            {
                return 0;
            }
            if callbacks.busy.replace(true) {
                return 0;
            }
            let invocation = callbacks.invocation.ticket(hwnd);
            #[cfg(any(debug_assertions, feature = "menu-diagnostics"))]
            let started = std::time::Instant::now();
            let result = (|| -> Result<()> {
                let context = callbacks.context.get();
                let root = GetAncestor(hwnd, GA_ROOT);
                let style = GetWindowLongPtrW(root, GWL_EXSTYLE);
                SetWindowLongPtrW(root, GWL_EXSTYLE, style & !(WS_EX_NOACTIVATE as isize));
                ShowWindow(root, SW_SHOWNOACTIVATE);
                if GetForegroundWindow() != root && SetForegroundWindow(root) == 0
                    && GetForegroundWindow() != root
                {
                    return Err(windows::core::Error::new(windows::Win32::Foundation::E_ACCESSDENIED, "无法激活独立菜单宿主"));
                }
                callbacks.view.UIActivate(SVUIA_ACTIVATE_FOCUS as u32).ok()?;
                cursor::normal_pointer();
                {
                    if let Some(presenter) = &callbacks.presenter {
                        presenter.set_keyboard_invocation(lp != 0, hwnd as isize);
                        #[cfg(any(debug_assertions, feature = "menu-diagnostics"))]
                        for name in [windows_sys::w!("LucidDesk.Menu.PrepareCalled"), windows_sys::w!("LucidDesk.Menu.PrepareResult"), windows_sys::w!("LucidDesk.Menu.ReadyCalled"), windows_sys::w!("LucidDesk.Menu.ReadyResult"), windows_sys::w!("LucidDesk.Menu.ShowCalled")] { RemovePropW(hwnd, name); }
                    }
                    callbacks.first.set(None);
                    let menu: IContextMenu = callbacks.view.GetItemObject(SVGIO_SELECTION as u32)?;
                    cursor::normal_pointer();
                    #[cfg(any(debug_assertions, feature = "menu-diagnostics"))]
                    SetPropW(
                        hwnd,
                        windows_sys::w!("LucidDesk.Menu.GetItemUs"),
                        started.elapsed().as_micros().saturating_add(1) as usize as _,
                    );
                    callbacks.invocation.check()?;
                    let menu = commands::wrap_cancellable(
                        menu,
                        callbacks.first.clone(),
                        callbacks.invocation.ticket(hwnd),
                    );
                    callbacks.show_popup(hwnd, &menu, context)
                }
            })();
            cursor::normal_pointer();
            #[cfg(any(debug_assertions, feature = "menu-diagnostics"))]
            SetPropW(
                hwnd,
                windows_sys::w!("LucidDesk.Menu.BuildUs"),
                started.elapsed().as_micros().saturating_add(1) as usize as _,
            );
            if let Err(error) = result {
                callbacks.release_native_popup();
                callbacks.busy.set(false);
                invocation.set(session::OPEN_ERROR, error.code().0 as u32 as usize);
            }
            return 0;
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

unsafe extern "system" fn host_messages(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wp: usize,
    lp: isize,
) -> isize {
    unsafe {
        if msg == WM_MOUSEACTIVATE {
            return MA_ACTIVATE as isize;
        }
        if msg == WM_SETCURSOR {
            SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
            return 1;
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

#[cfg(test)]
mod fallback_tests {
    use super::*;
    struct ProcessTheme {
        module: windows_sys::Win32::Foundation::HMODULE,
        set: unsafe extern "system" fn(i32) -> i32,
        previous: i32,
    }

    impl ProcessTheme {
        unsafe fn force(mode: i32) -> Self {
            use windows_sys::Win32::System::LibraryLoader::*;
            unsafe {
                let module = LoadLibraryExW(windows_sys::w!("uxtheme.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
                assert!(!module.is_null());
                let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(
                    GetProcAddress(module, 135usize as *const u8).unwrap());
                Self { module, set, previous: set(mode) }
            }
        }
    }

    impl Drop for ProcessTheme {
        fn drop(&mut self) {
            unsafe {
                (self.set)(self.previous);
                windows_sys::Win32::Foundation::FreeLibrary(self.module);
            }
        }
    }
    thread_local! {
        static POPUP_COLOR: Cell<Option<u32>> = const { Cell::new(None) };
        static POPUP_EDGE: Cell<Option<[u32; 6]>> = const { Cell::new(None) };
    }

    unsafe extern "system" fn inspect_popup(hwnd: windows_sys::Win32::Foundation::HWND, _: isize) -> i32 {
        unsafe {
            if GetClassLongPtrW(hwnd, GCW_ATOM) == 32768 && IsWindowVisible(hwnd) != 0 {
                use windows_sys::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
                let mut rect = windows_sys::Win32::Foundation::RECT::default();
                GetClientRect(hwnd, &raw mut rect);
                let dc = GetDC(hwnd);
                if !dc.is_null() {
                    let color = GetPixel(dc, (rect.right - 20).max(1), (rect.bottom / 2).max(1));
                    ReleaseDC(hwnd, dc);
                    if color != u32::MAX { POPUP_COLOR.set(Some(color)); }
                }
                if GetWindowRect(hwnd, &raw mut rect) != 0 {
                    let screen = GetDC(null_mut());
                    if !screen.is_null() {
                        let center_y = i32::midpoint(rect.top, rect.bottom);
                        POPUP_EDGE.set(Some(std::array::from_fn(|i| GetPixel(screen, rect.left + i as i32, center_y))));
                        ReleaseDC(null_mut(), screen);
                    }
                }
            }
        }
        1
    }

    unsafe extern "system" fn inspect_and_cancel(hwnd: windows_sys::Win32::Foundation::HWND, _: u32, timer: usize, _: u32) {
        unsafe {
            KillTimer(hwnd, timer);
            EnumThreadWindows(windows_sys::Win32::System::Threading::GetCurrentThreadId(), Some(inspect_popup), 0);
            EndMenu();
        }
    }

    #[test]
    #[ignore = "opens and automatically cancels a real fallback menu; requires an interactive desktop"]
    fn fallback_popup_matches_current_windows_theme() {
        use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
        unsafe {
            let previous_dpi = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            // Opt-in only: ordinal 135 has a different ABI before Windows 10 1903.
            let prior = std::env::var("LUCIDDESK_TEST_PRIOR_THEME").ok().map(|value| {
                let mode: i32 = value.parse().expect("expected ForceDark=2 or ForceLight=3");
                assert!(matches!(mode, 2 | 3));
                mode
            });
            let process_theme = prior.map(|mode| (ProcessTheme::force(mode), mode));
            windows::Win32::System::Ole::OleInitialize(None).unwrap();
            let owner = CreateWindowExW(0, windows_sys::w!("STATIC"), windows_sys::w!("LucidDesk fallback theme test"),
                WS_OVERLAPPEDWINDOW, 200, 200, 480, 320, null_mut(), null_mut(), null_mut(), std::ptr::null());
            assert!(!owner.is_null());
            let path = std::env::temp_dir().join(format!("luciddesk-theme-test-{}.txt", std::process::id()));
            std::fs::write(&path, b"owned theme fixture").unwrap();
            let observed = {
                let targets = ResolvedTargets::resolve(&[path.to_string_lossy().into_owned()]).unwrap();
                let context = MenuContext { owner: owner as u64, x: 250, y: 250 };
                let host = MenuHost::create_impl(&targets, context, Arc::new(AtomicBool::new(false)), false).unwrap();
                let callbacks = host.callbacks.as_ref().unwrap();
                let hwnd = host.view_hwnd().unwrap() as windows_sys::Win32::Foundation::HWND;
                ShowWindow(owner, SW_SHOW);
                SetForegroundWindow(owner);
                let menu: IContextMenu = callbacks.view.GetItemObject(SVGIO_SELECTION as u32).unwrap();
                POPUP_COLOR.set(None);
                assert_ne!(SetTimer(hwnd, 0x4c505443, 1500, Some(inspect_and_cancel)), 0);
                let result = classic::show(hwnd, &menu, context, &callbacks.classic, &callbacks.invocation);
                KillTimer(hwnd, 0x4c505443);
                result.unwrap();
                let direct = POPUP_COLOR.get();

                // A native Shell view can create a classic popup after the
                // original presenter call returns, bypassing classic::show.
                let sample = || {
                    let popup = CreatePopupMenu();
                    assert!(!popup.is_null());
                    assert_ne!(AppendMenuW(popup, MF_STRING, 1, windows_sys::w!("Native classic menu fixture")), 0);
                    POPUP_COLOR.set(None);
                    POPUP_EDGE.set(None);
                    assert_ne!(SetTimer(hwnd, 0x4c505443, 500, Some(inspect_and_cancel)), 0);
                    TrackPopupMenuEx(popup, TPM_RETURNCMD, context.x, context.y, hwnd, std::ptr::null());
                    KillTimer(hwnd, 0x4c505443);
                    DestroyMenu(popup);
                    POPUP_COLOR.get().expect("the native popup must be visible for color inspection")
                };
                let before = sample();
                println!("native_popup_without_theme_rgb=#{:02X}{:02X}{:02X}", before & 255, (before >> 8) & 255, (before >> 16) & 255);
                let theme_hook = luciddesk_menu::MenuFrame::follow_system_theme(hwnd).unwrap();
                let native = sample();
                // Explorer may discard one popup before creating the final
                // classic menu. Both belong to the same presentation scope.
                let replacement = sample();
                assert_eq!(replacement, native, "the replaced popup must also inherit the Shell menu theme");
                if std::env::var("LUCIDDESK_TEST_EXPECT_DARK").as_deref() == Ok("1") {
                    let edge = POPUP_EDGE.get().expect("the replacement popup edge must be visible");
                    assert!(edge.into_iter().all(|pixel| pixel != u32::MAX && (pixel & 0xff) < 128),
                        "the replacement popup must keep a dark edge: {edge:06x?}");
                    println!("replacement_popup_edge={edge:06x?}");
                }
                if let Some((theme, mode)) = &process_theme {
                    assert_eq!((theme.set)(*mode), *mode, "destroying the popup must restore the process theme");
                }
                drop(theme_hook);
                [direct.expect("the fallback popup must be visible for color inspection"), native]
            };
            DestroyWindow(owner);
            std::fs::remove_file(path).unwrap();
            windows::Win32::System::Ole::OleUninitialize();
            if !previous_dpi.is_null() { SetThreadDpiAwarenessContext(previous_dpi); }
            for (source, color) in ["fallback", "native"].into_iter().zip(observed) {
                println!("{source}_popup_background_rgb=#{:02X}{:02X}{:02X}", color & 255, (color >> 8) & 255, (color >> 16) & 255);
                if let Ok(expected) = std::env::var("LUCIDDESK_TEST_EXPECT_DARK") {
                    let dark = (color & 255) + ((color >> 8) & 255) + ((color >> 16) & 255) < 384;
                    assert_eq!(dark, expected == "1", "{source} popup color must match Windows mode");
                }
            }
        }
    }
    #[test]
    #[ignore = "creates a native Shell view; run separately outside the restricted test sandbox"]
    fn unavailable_presenter_keeps_validated_shell_selection_and_rename_verb() {
        unsafe {
            windows::Win32::System::Ole::OleInitialize(None).unwrap();
            let owner = CreateWindowExW(
                0,
                windows_sys::w!("STATIC"),
                windows_sys::w!(""),
                WS_POPUP,
                0,
                0,
                640,
                480,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            );
            assert!(!owner.is_null());
            let second_owner = CreateWindowExW(
                0, windows_sys::w!("STATIC"), windows_sys::w!(""), WS_POPUP,
                0, 0, 640, 480, null_mut(), null_mut(), null_mut(), std::ptr::null(),
            );
            assert!(!second_owner.is_null());
            let path = std::env::temp_dir().join(format!(
                "luciddesk-classic-capability-{}.txt",
                std::process::id()
            ));
            std::fs::write(&path, b"owned menu fixture").unwrap();
            {
                let targets =
                    ResolvedTargets::resolve(&[path.to_string_lossy().into_owned()]).unwrap();
                let mut host = MenuHost::create_impl(
                    &targets,
                    MenuContext {
                        owner: owner as u64,
                        x: 20,
                        y: 20,
                    },
                    Arc::new(AtomicBool::new(false)),
                    false,
                )
                .unwrap();
                assert!(
                    host.reprepare(
                        &targets,
                        MenuContext {
                            owner: owner as u64,
                            x: 30,
                            y: 30
                        },
                        Arc::new(AtomicBool::new(false)),
                    )
                    .unwrap()
                );
                // A -> B -> A must keep the same host and validate the replacement
                // selection even though all three collections have one item.
                let other_path = path.with_extension("other.txt");
                std::fs::write(&other_path, b"replacement menu fixture").unwrap();
                let original_hwnd = host.view_hwnd().unwrap();
                let view = original_hwnd as _;
                let dismiss = host.callbacks.as_ref().unwrap().dismiss_message;
                for (target_path, next_owner) in [(&other_path, second_owner), (&path, owner)] {
                    let previous = GetPropW(view, MENU_INVOCATION) as usize;
                    assert_ne!(previous, 0);
                    SendMessageW(view, dismiss, previous, 0);
                    assert!(host.callbacks.as_ref().unwrap().invocation.cancelled());
                    assert!(!GetPropW(view, MENU_CLOSED).is_null());

                    let next = ResolvedTargets::resolve(&[target_path.to_string_lossy().into_owned()]).unwrap();
                    assert!(host.reprepare(&next, MenuContext { owner: next_owner as u64, x: 30, y: 30 },
                        Arc::new(AtomicBool::new(false))).unwrap());
                    assert_eq!(host.view_hwnd().unwrap(), original_hwnd);
                    assert_eq!(host.callbacks.as_ref().unwrap().context.get().owner, next_owner as u64);
                    assert_ne!(GetPropW(view, MENU_INVOCATION) as usize, previous);
                    SendMessageW(view, dismiss, previous, 0);
                    assert!(!host.callbacks.as_ref().unwrap().invocation.cancelled());
                    assert!(GetPropW(view, MENU_CLOSED).is_null());
                    let folder: IFolderView2 = host.view.as_ref().unwrap().cast().unwrap();
                    let selected: IShellItemArray = folder.Items(SVGIO_SELECTION as u32).unwrap();
                    assert_eq!(selected.GetCount().unwrap(), 1);
                    assert!(selection::contains_all(&selected, &next.items).unwrap());
                }
                std::fs::remove_file(other_path).unwrap();
                let callbacks = host.callbacks.as_ref().unwrap();
                assert!(callbacks.presenter.is_none());
                let menu: IContextMenu = callbacks.view.GetItemObject(SVGIO_SELECTION as u32).unwrap();
                let menu = commands::wrap(menu, callbacks.first.clone());
                // Exercise the real Shell menu's site contract through the
                // rename wrapper, as CDefView does before compact enumeration.
                let menu_site: IObjectWithSite = menu.cast().unwrap();
                menu_site.SetSite(&callbacks.view).unwrap();
                assert_eq!(
                    menu_site.GetSite::<IUnknown>().unwrap(),
                    callbacks.view.cast::<IUnknown>().unwrap()
                );
                let popup = windows::checked::create_popup_menu().unwrap();
                let count = menu.QueryContextMenu(popup, 0, 1, 0x7fff, CMF_NORMAL | CMF_CANRENAME);
                count.ok().unwrap();
                assert!(
                    (0..(count.0 as usize & 0xffff)).any(|id| commands::is_rename(&menu, id)),
                    "public fallback must keep native rename without a private Presenter"
                );
                windows::Win32::UI::WindowsAndMessaging::DestroyMenu(popup).unwrap();
                menu_site.SetSite(None::<&IUnknown>).unwrap();
            }
            std::fs::remove_file(path).unwrap();
            DestroyWindow(second_owner);
            DestroyWindow(owner);
            windows::Win32::System::Ole::OleUninitialize();
        }
    }
}
