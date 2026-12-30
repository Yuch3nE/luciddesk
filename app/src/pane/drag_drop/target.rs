//! OLE link-style collection drops. A successful drop never requests a source file move.
use luciddesk_core::{PointDip, ShellIdentity};
use std::{cell::RefCell, rc::Rc};
use windows::{
    Win32::{
        Foundation::{HWND, POINT, POINTL},
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IDataObject},
            Ole::*,
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::Shell::{CFSTR_SHELLIDLISTOFFSET, CLSID_DragDropHelper, IDropTargetHelper},
    },
    core::{Ref, Result, implement},
};

use super::PaneDrag;

/// Borrow the source only for the synchronous part of `Drop`. `GetData` may pump
/// messages, so read optional offsets after releasing any pane state borrow.
pub(in crate::pane) struct DropPoint<'a> {
    pub screen: POINTL,
    data: Option<&'a IDataObject>,
}

impl DropPoint<'_> {
    pub fn offsets(&self, count: usize, scale: f32) -> Option<Vec<PointDip>> {
        if count < 2 { return None; }
        // drag_shell_identities already bounds the number of Shell items.
        let mut points = vec![POINT::default(); count + 1];
        unsafe { windows::checked::read_global_data(self.data?, CFSTR_SHELLIDLISTOFFSET, &mut points)? };
        // POINT[0] is the source group's screen origin. Anchor the first item
        // at the pointer and retain only differences in the target's DIPs.
        let anchor = points[1];
        let delta = |value: i32, base: i32| {
            let diff = value.checked_sub(base)?;
            (diff.unsigned_abs() <= 1_000_000).then_some(diff as f32 / scale)
        };
        let offsets: Vec<_> = points[1..].iter().map(|p| {
            Some(PointDip::new(delta(p.x, anchor.x)?, delta(p.y, anchor.y)?))
        }).collect::<Option<_>>()?;
        offsets.iter().any(|p| *p != PointDip::default()).then_some(offsets)
    }
}

type Accept = Rc<dyn Fn(&[ShellIdentity], Option<&PaneDrag>, Option<DropPoint<'_>>) -> bool>;

enum DraggedItems {
    Shell(Vec<ShellIdentity>),
    Pane(Rc<PaneDrag>),
}

impl DraggedItems {
    fn accepted(&self, accept: &Accept, drop_point: Option<DropPoint<'_>>) -> bool {
        match self {
            Self::Shell(items) => !items.is_empty() && accept(items, None, drop_point),
            Self::Pane(drag) => accept(&drag.items, Some(drag), drop_point),
        }
    }
}
#[implement(IDropTarget, Agile = false)]
struct ComTarget(windows::apartment::ApartmentState<Target>);

impl From<Target> for IDropTarget {
    fn from(target: Target) -> Self {
        ComTarget(windows::apartment::ApartmentState::new(target)).into()
    }
}

impl IDropTarget_Impl for ComTarget_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, point: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.0.get()?.drag_enter(data, keys, point, effect)
    }
    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, point: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.0.get()?.drag_over(keys, point, effect)
    }
    fn DragLeave(&self) -> Result<()> {
        self.0.get()?.drag_leave()
    }
    fn Drop(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, point: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.0.get()?.drop_items(data, keys, point, effect)
    }
}

struct Target {
    effect: DROPEFFECT,
    hwnd: HWND,
    helper: Option<IDropTargetHelper>,
    accept: Accept,
    items: RefCell<Option<Rc<DraggedItems>>>,
    description: RefCell<Option<Rc<super::description::QuietDescription>>>,
}
impl Target {
    fn drag_enter(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let screen = POINT {
            x: point.x,
            y: point.y,
        };
        // Explorer has already left its old target. Hand off the existing image
        // before decoding Shell objects, which may synchronously call Explorer.
        // This provisional effect is visual only; update_effect below decides
        // what we return to the source, and Drop validates again before commit.
        let preview_effect = unsafe { *effect & self.effect };
        if let (Some(helper), Some(data)) = (&self.helper, data.as_ref()) {
            unsafe {
                let _ = helper.DragEnter(self.hwnd, data, &raw const screen, preview_effect);
            }
        }
        drop(self.description.take());
        let items = data.as_ref().and_then(|data| {
            if let Some(drag) = super::pane_drag(data) {
                Some(DraggedItems::Pane(drag))
            } else {
                luciddesk_shell::drag_shell_identities(data).ok().map(DraggedItems::Shell)
            }
        });
        *self.items.borrow_mut() = items.map(Rc::new);
        self.update_effect(effect);
        if self.effect == DROPEFFECT_LINK && unsafe { *effect != DROPEFFECT_NONE } {
            *self.description.borrow_mut() = data
                .as_ref()
                .map(|data| Rc::new(super::description::QuietDescription::new(data)));
        }
        let description = self.description.borrow().clone();
        if let Some(description) = description {
            description.suppress();
        }
        // Correct rejected/offered effects and apply the quiet caption without
        // tearing down and recreating the helper's image.
        if let Some(helper) = &self.helper {
            unsafe {
                let _ = helper.DragOver(&raw const screen, *effect);
            }
        }
        let description = self.description.borrow().clone();
        if let Some(description) = description {
            description.suppress();
        }
        Ok(())
    }
    fn drag_over(
        &self,
        _: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        self.update_effect(effect);
        let description = self.description.borrow().clone();
        if let Some(description) = description {
            description.suppress();
        }
        if let Some(helper) = &self.helper {
            let point = POINT {
                x: point.x,
                y: point.y,
            };
            unsafe {
                let _ = helper.DragOver(&raw const point, *effect);
            }
        }
        let description = self.description.borrow().clone();
        if let Some(description) = description {
            description.suppress();
        }
        Ok(())
    }
    fn drag_leave(&self) -> Result<()> {
        let _ = self.items.take();
        if let Some(helper) = &self.helper {
            unsafe {
                let _ = helper.DragLeave();
            }
        }
        drop(self.description.take());
        Ok(())
    }
    fn drop_items(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let items = self.items.take();
        unsafe {
            *effect = if (*effect & self.effect) != DROPEFFECT_NONE
                && items.as_ref().is_some_and(|items| items.accepted(&self.accept, None))
            {
                self.effect
            } else {
                DROPEFFECT_NONE
            };
        }
        if let (Some(helper), Some(data)) = (&self.helper, data.as_ref()) {
            let point = POINT {
                x: point.x,
                y: point.y,
            };
            unsafe {
                let _ = helper.Drop(data, &raw const point, *effect);
            }
        }
        drop(self.description.take());
        // Helper::Drop and restoring IDataObject descriptions can pump messages.
        // Queue the membership change only after both have finished, otherwise
        // our posted action can run while Explorer is still waiting for Drop.
        // Do not make any more outgoing COM calls after committing.
        let drop_point = DropPoint { screen: *point, data: data.as_ref() };
        unsafe {
            if *effect != DROPEFFECT_NONE
                && !items.as_ref().is_some_and(|items| items.accepted(&self.accept, Some(drop_point)))
            {
                *effect = DROPEFFECT_NONE;
            }
        }
        Ok(())
    }
}
impl Target {
    fn update_effect(&self, effect: *mut DROPEFFECT) {
        let items = self.items.borrow().clone();
        unsafe {
            *effect = if (*effect & self.effect) != DROPEFFECT_NONE
                && items.as_ref().is_some_and(|items| items.accepted(&self.accept, None))
            {
                self.effect
            } else {
                DROPEFFECT_NONE
            };
        }
    }
}
pub(in crate::pane) struct Registration {
    hwnd: HWND,
    _target: IDropTarget,
}
impl Registration {
    pub fn window(&self) -> HWND {
        self.hwnd
    }
    pub fn new(
        hwnd: HWND,
        effect: DROPEFFECT,
        accept: impl Fn(&[ShellIdentity], Option<&PaneDrag>, Option<DropPoint<'_>>) -> bool + 'static,
    ) -> Result<Self> {
        let target: IDropTarget = Target {
            effect,
            hwnd,
            helper: unsafe {
                CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok()
            },
            accept: Rc::new(accept),
            items: RefCell::new(None),
            description: RefCell::new(None),
        }
        .into();
        unsafe {
            RegisterDragDrop(hwnd, &target)?;
        }
        Ok(Self {
            hwnd,
            _target: target,
        })
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        let _ = unsafe { RevokeDragDrop(self.hwnd) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Shell::{IDropTargetHelper_Impl, SHCreateDataObject};

    fn registered_target(app: &crate::pane::PaneApp) -> IDropTarget {
        let Registration { _target: target, .. } = &app.drops[0];
        target.clone()
    }

    type HelperEvents = Rc<RefCell<Vec<(&'static str, i32, i32)>>>;

    #[implement(IDropTargetHelper, Agile = false)]
    struct Helper(windows::apartment::ApartmentState<HelperEvents>);
    impl IDropTargetHelper_Impl for Helper_Impl {
        fn DragEnter(
            &self,
            _: HWND,
            _: Ref<IDataObject>,
            p: *const POINT,
            _: DROPEFFECT,
        ) -> Result<()> {
            let p = unsafe { *p };
            self.0.get()?.borrow_mut().push(("enter", p.x, p.y));
            Ok(())
        }
        fn DragOver(&self, p: *const POINT, _: DROPEFFECT) -> Result<()> {
            let p = unsafe { *p };
            self.0.get()?.borrow_mut().push(("over", p.x, p.y));
            Ok(())
        }
        fn DragLeave(&self) -> Result<()> {
            self.0.get()?.borrow_mut().push(("leave", 0, 0));
            Ok(())
        }
        fn Drop(&self, _: Ref<IDataObject>, p: *const POINT, _: DROPEFFECT) -> Result<()> {
            let p = unsafe { *p };
            self.0.get()?.borrow_mut().push(("drop", p.x, p.y));
            Ok(())
        }
        fn Show(&self, _: windows::core::BOOL) -> Result<()> {
            Ok(())
        }
    }

    #[test]
    fn drag_returning_from_an_external_window_uses_the_pane_drop_point() {
        use crate::pane::{create_view, hybrid, items_for, tests::test_state};
        use luciddesk_core::{DesktopItem, DesktopPlacement, GridPosition, PanelId, PointDip};
        use windows_sys::Win32::{
            Foundation::RECT,
            Graphics::Gdi::ClientToScreen,
            UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
        };

        let _apartment = crate::pane::test_support::apartment();
        let directory = tempfile::tempdir().unwrap();
        let identities = ["A", "B", "C"].map(|name| {
            let path = directory.path().join(format!("{name} test.txt"));
            std::fs::write(&path, []).unwrap();
            ShellIdentity::from_path(path)
        });
        let source = PanelId::new(1);
        let mut app = test_state();
        let inventory = identities.iter().zip(["A", "B", "C"]).enumerate()
            .map(|(index, (identity, name))| {
                let mut item = DesktopItem::new(identity.clone(), name);
                item.set_placement(DesktopPlacement::Pane {
                    pane_id: source,
                    position: GridPosition::new(index as u32, 0),
                });
                item
            });
        app.workspace.reconcile_desktop_items(inventory);
        let state = Rc::new(RefCell::new(app));
        create_view(&state, source).unwrap();
        hybrid::register_drop(&state, source).unwrap();
        let (target, hwnd, mut first_cell) = {
            let app = state.borrow();
            let view = &app.views[0];
            let hwnd = view.window.hwnd().cast();
            let mut bounds = RECT::default();
            assert_ne!(unsafe { GetClientRect(hwnd, &raw mut bounds) }, 0);
            let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0;
            let model = view.model.borrow();
            let grid = model.grid(bounds.right as f32 / dpi, bounds.bottom as f32 / dpi);
            let (x, y) = model.cell(grid, 0);
            let point = windows_sys::Win32::Foundation::POINT {
                x: ((x + 8.0) * dpi).round() as i32,
                y: ((y + 8.0) * dpi).round() as i32,
            };
            (registered_target(&app), hwnd, point)
        };
        assert_ne!(unsafe { ClientToScreen(hwnd, &raw mut first_cell) }, 0);
        let point = POINTL { x: first_cell.x, y: first_cell.y };
        let grabbed = identities[2].clone();
        let file_drag = luciddesk_shell::FileDrag::new(std::slice::from_ref(&grabbed)).unwrap();
        let drag = PaneDrag {
            source, items: vec![grabbed.clone()], grabbed, offset: PointDip::new(8.0, 8.0),
        };
        super::super::with_pane_drag(file_drag.data(), drag, || {
            unsafe {
                let mut effect = DROPEFFECT_LINK;
                target.DragEnter(file_drag.data(), Default::default(), point, &raw mut effect)?;
                // OLE sends DragLeave when the pointer crosses into another window.
                target.DragLeave()?;
                effect = DROPEFFECT_LINK;
                target.DragEnter(file_drag.data(), Default::default(), point, &raw mut effect)?;
                assert_eq!(effect, DROPEFFECT_LINK);
                target.Drop(file_drag.data(), Default::default(), point, &raw mut effect)?;
                assert_eq!(effect, DROPEFFECT_LINK);
            }
            Ok(())
        }).unwrap();

        let mut message = MSG::default();
        unsafe {
            while PeekMessageW(&raw mut message, hwnd, 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&message);
            }
        }
        let app = state.borrow();
        let order: Vec<_> = items_for(&app, source).into_iter().map(|item| item.label).collect();
        assert_eq!(order, ["C", "A", "B"]);
        assert_eq!(app.store.load_workspace().unwrap(), app.workspace);
        assert!(super::super::pane_drag(file_drag.data()).is_none());
    }

    #[test]
    fn drop_commits_only_after_shell_helper_cleanup() {
        let _apartment = crate::pane::test_support::apartment();
        for accepted in [true, false] {
            let events = Rc::new(RefCell::new(Vec::new()));
            let observed = events.clone();
            let target: IDropTarget = Target {
                effect: DROPEFFECT_LINK,
                hwnd: HWND::default(),
                helper: Some(Helper(windows::apartment::ApartmentState::new(events.clone())).into()),
                accept: Rc::new(move |_, _, drop_point| {
                    if let Some(point) = drop_point {
                        observed.borrow_mut().push(("commit", point.screen.x, point.screen.y));
                        accepted
                    } else { true }
                }),
                items: RefCell::new(Some(Rc::new(DraggedItems::Shell(vec![ShellIdentity::Namespace {
                    parsing_name: "test:dragged".into(),
                }])))),
                description: RefCell::new(None),
            }.into();
            unsafe {
                let data: IDataObject = SHCreateDataObject(None, None, None).unwrap();
                let mut effect = DROPEFFECT_LINK;
                target.Drop(&data, Default::default(), POINTL { x: 10, y: 20 }, &raw mut effect).unwrap();
                assert_eq!(effect, if accepted { DROPEFFECT_LINK } else { DROPEFFECT_NONE });
            }
            assert_eq!(*events.borrow(), [("drop", 10, 20), ("commit", 10, 20)]);
        }
    }

    #[test]
    fn drag_image_helper_receives_screen_coordinates_and_full_lifecycle() {
        let _apartment = crate::pane::test_support::apartment();
        let events = Rc::new(RefCell::new(Vec::new()));
        let target: IDropTarget = Target {
            effect: DROPEFFECT_LINK,
            hwnd: HWND::default(),
            helper: Some(Helper(windows::apartment::ApartmentState::new(events.clone())).into()),
            accept: Rc::new(|_, _, _| false),
            items: RefCell::new(None),
            description: RefCell::new(None),
        }
        .into();
        unsafe {
            let data: IDataObject = SHCreateDataObject(None, None, None).unwrap();
            let mut effect = DROPEFFECT_LINK;
            let point = POINTL { x: -640, y: 230 };
            target
                .DragEnter(&data, Default::default(), point, &raw mut effect)
                .unwrap();
            target
                .DragOver(
                    Default::default(),
                    POINTL { x: -620, y: 240 },
                    &raw mut effect,
                )
                .unwrap();
            target.DragLeave().unwrap();
            target
                .DragEnter(&data, Default::default(), point, &raw mut effect)
                .unwrap();
            target
                .Drop(&data, Default::default(), point, &raw mut effect)
                .unwrap();
        }
        assert_eq!(
            *events.borrow(),
            [
                ("enter", -640, 230),
                ("over", -640, 230),
                ("over", -620, 240),
                ("leave", 0, 0),
                ("enter", -640, 230),
                ("over", -640, 230),
                ("drop", -640, 230)
            ]
        );
    }

    #[test]
    fn shell_offsets_ignore_absent_truncated_and_degenerate_groups() {
        let _sta = crate::pane::test_support::apartment();
        let data: IDataObject = unsafe { SHCreateDataObject(None, None, None).unwrap() };
        let drop = DropPoint { screen: POINTL::default(), data: Some(&data) };
        assert!(drop.offsets(2, 1.5).is_none());
        let points = [POINT::default(); 3];
        unsafe { windows::checked::set_global_data(&data, CFSTR_SHELLIDLISTOFFSET, points) }.unwrap();
        assert!(drop.offsets(2, 1.5).is_none());
        assert!(drop.offsets(5, 1.5).is_none());
        let points = [POINT { x: -2048, y: 48 }, POINT { x: 150, y: 75 }, POINT { x: 0, y: 225 }];
        unsafe { windows::checked::set_global_data(&data, CFSTR_SHELLIDLISTOFFSET, points) }.unwrap();
        assert_eq!(drop.offsets(2, 1.5).unwrap(), [PointDip::default(), PointDip::new(-100.0, 100.0)]);
    }

    #[test]
    fn external_free_drop_anchors_the_icon_at_the_pointer_after_scrolling() {
        use crate::pane::{create_view, free_layout, hybrid, tests::test_state};
        use luciddesk_core::{DesktopItem, PanelId};
        use windows_sys::Win32::{
            Foundation::POINT as ClientPoint, Graphics::Gdi::ClientToScreen,
            UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
        };
        let _sta = crate::pane::test_support::apartment();
        let dir = tempfile::tempdir().unwrap();
        let ids = ["first.txt", "second.txt"].map(|name| {
            let path = dir.path().join(name);
            std::fs::write(&path, []).unwrap();
            ShellIdentity::from_path(path)
        });
        let pane = PanelId::new(1);
        let mut app = test_state();
        let mut items = app.workspace.desktop_items().to_vec();
        items.extend(ids.iter().map(|id| DesktopItem::new(id.clone(), "Drop")));
        app.workspace.reconcile_desktop_items(items);
        free_layout::toggle(&mut app.workspace, pane).unwrap();
        app.workspace.desktop_items_mut()[0].set_pane_position(Some(PointDip::new(850.0, 900.0)));
        let state = Rc::new(RefCell::new(app));
        create_view(&state, pane).unwrap();
        hybrid::register_drop(&state, pane).unwrap();
        let (target, hwnd, mut at, scale) = {
            let app = state.borrow();
            let view = &app.views[0];
            let mut model = view.model.borrow_mut();
            model.scroll_x = 20.0;
            model.scroll = 80;
            // During a smooth scroll the rendered frame is still at 60 DIP.
            model.scrollbar.presented = Some(60.0);
            let hwnd = view.window.hwnd().cast();
            let scale = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0;
            let at = ClientPoint { x: (208.0 * scale).round() as i32, y: (162.0 * scale).round() as i32 };
            (registered_target(&app), hwnd, at, scale)
        };
        assert_ne!(unsafe { ClientToScreen(hwnd, &raw mut at) }, 0);
        let pt = POINTL { x: at.x, y: at.y };
        let drag = luciddesk_shell::FileDrag::new(&ids).unwrap();
        let offsets = [
            POINT { x: -2000, y: 350 },
            POINT { x: (120.0 * scale).round() as i32, y: 0 },
            POINT { x: 0, y: (100.0 * scale).round() as i32 },
        ];
        unsafe { windows::checked::set_global_data(drag.data(), CFSTR_SHELLIDLISTOFFSET, offsets) }.unwrap();
        let mut effect = DROPEFFECT_LINK;
        unsafe {
            target.DragEnter(drag.data(), MODIFIERKEYS_FLAGS::default(), pt, &raw mut effect).unwrap();
            assert_eq!(effect, DROPEFFECT_LINK);
            target.Drop(drag.data(), MODIFIERKEYS_FLAGS::default(), pt, &raw mut effect).unwrap();
            assert_eq!(effect, DROPEFFECT_LINK);
            let mut msg = MSG::default();
            while PeekMessageW(&raw mut msg, hwnd, 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&raw const msg);
            }
        }
        let saved = state.borrow().store.load_workspace().unwrap();
        let [first, second] = ids.map(|id| saved.desktop_item(&id).unwrap().pane_position().unwrap());
        assert!((first.x - 172.0).abs() < 1.0 && (first.y - 144.0).abs() < 1.0, "{first:?}");
        assert!((second.x - 52.0).abs() < 1.0 && (second.y - 244.0).abs() < 1.0, "{second:?}");
    }
}
