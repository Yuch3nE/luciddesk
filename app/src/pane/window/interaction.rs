//! Drag state shared by pointer messages, tab changes and cancellation.
use super::GroupModel;
use crate::pane::drag_drop::image::DragImage;
use crate::pane::tabs::drag::Preview;
use luciddesk_core::{PanelId, PointDip, ShellIdentity};
use std::{cell::RefCell, rc::Rc, time::{Duration, Instant}};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    UI::WindowsAndMessaging::{KillTimer, SetTimer},
};

const HOLD_MS: u32 = 300;
pub(super) const TAB_HOLD: usize = 0x4c50_5442;

pub(super) struct TabPress {
    pub tab: PanelId,
    pub origin: POINT,
    pub grab: PointDip,
    pub preview: Option<Rc<RefCell<Preview>>>,
    pub moved: bool,
    owner: HWND,
    started: Instant,
}

impl TabPress {
    pub fn new(owner: HWND, tab: PanelId, origin: POINT, scale: f32) -> Self {
        let started = Instant::now();
        if !owner.is_null() {
            unsafe { SetTimer(owner, TAB_HOLD, HOLD_MS, None); }
        }
        Self {
            tab,
            origin,
            grab: PointDip::new(origin.x as f32 / scale, origin.y as f32 / scale),
            preview: None,
            moved: false,
            owner,
            started,
        }
    }

    pub fn held(&self, now: Instant) -> bool {
        now.duration_since(self.started) >= Duration::from_millis(u64::from(HOLD_MS))
    }

    pub fn track(&mut self, point: POINT) -> super::Event {
        let preview = self.preview.get_or_insert_with(|| {
            unsafe { KillTimer(self.owner, TAB_HOLD); }
            Rc::new(RefCell::new(Preview::new(self.owner, self.tab, self.grab)))
        });
        super::Event::PreviewTabDrag(point, preview.clone())
    }
}

impl Drop for TabPress {
    fn drop(&mut self) {
        if !self.owner.is_null() {
            unsafe { KillTimer(self.owner, TAB_HOLD); }
            if self.preview.is_some() { super::invalidate(self.owner); }
        }
    }
}

#[derive(Default)]
pub(super) struct ItemDrag {
    pub press: Option<(usize, POINT, bool)>,
    pub offset: PointDip,
    pub identity: Option<ShellIdentity>,
    pub image: Option<DragImage>,
}

impl ItemDrag {
    /// Release the preview before releasing capture. Capture loss must retain
    /// the identity until the mouse-up handler resolves the current item index.
    pub fn finish_preview(&mut self) -> Option<(usize, POINT, bool)> {
        let press = self.press.take();
        self.image = None;
        press
    }

    /// Explicit cancellation and OLE handoff also discard the target identity.
    pub fn cancel(&mut self) {
        self.press = None;
        self.identity = None;
        self.image = None;
    }

    pub fn take_target(&mut self, model: &RefCell<GroupModel>) -> Option<usize> {
        let identity = self.identity.take()?;
        model
            .borrow()
            .items
            .iter()
            .position(|item| item.identity == identity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_is_held_at_300_ms_and_preserves_the_grab_point_in_dips() {
        let press = TabPress::new(std::ptr::null_mut(), PanelId::new(1), POINT { x: 90, y: 30 }, 1.5);
        assert!(!press.held(press.started + Duration::from_millis(299)));
        assert!(press.held(press.started + Duration::from_millis(300)));
        assert_eq!(press.grab, PointDip::new(60.0, 20.0));
    }

    #[test]
    fn hold_timer_lifts_before_motion_and_release_still_selects() {
        use crate::pane::{Event, test_support::apartment, tests::test_model, window};
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let _sta = apartment();
        let [a, b] = [1, 2].map(PanelId::new);
        let mut model = test_model("A");
        model.active_tab = a;
        model.tabs = vec![(a, "A".into()), (b, "B".into())];
        let model = Rc::new(RefCell::new(model));
        let actions = Rc::new(RefCell::new(Vec::new()));
        let observed = actions.clone();
        let pane = window::create(luciddesk_core::RectDip::default(), model.clone(), move |event| {
            match event {
                Event::PreviewTabDrag(..) => observed.borrow_mut().push("lift"),
                Event::SelectTab(tab) if tab == b => observed.borrow_mut().push("select"),
                Event::DropTab(..) => observed.borrow_mut().push("drop"),
                _ => {}
            }
            false
        }).unwrap();
        let hwnd = pane.hwnd().cast();
        let scale = window::common::scale(hwnd);
        let width = window::common::client(hwnd).right as f32 / scale;
        let second = crate::pane::tabs::strip(&model.borrow(), width)[1].1;
        let x = ((second.x + second.width / 2.) * scale) as isize;
        let pos = x | (((20. * scale) as isize) << 16);
        unsafe { SendMessageW(hwnd, WM_LBUTTONDOWN, 1, pos); }
        std::thread::sleep(Duration::from_millis(310));
        unsafe {
            SendMessageW(hwnd, WM_TIMER, TAB_HOLD, 0);
            SendMessageW(hwnd, WM_LBUTTONUP, 0, pos);
            SendMessageW(hwnd, WM_TIMER, TAB_HOLD, 0);
        }
        assert_eq!(&*actions.borrow(), &["lift", "select"]);
    }

    #[test]
    fn capture_loss_preserves_mouse_up_target_across_inventory_reorder() {
        let state = crate::pane::tests::test_state();
        let model = RefCell::new(
            crate::pane::create_model(&state, luciddesk_core::PanelId::new(1)).unwrap(),
        );
        let mut drag = ItemDrag {
            press: Some((0, POINT::default(), true)),
            identity: Some(model.borrow().items[0].identity.clone()),
            ..Default::default()
        };
        let press = drag.finish_preview();
        assert!(matches!(press, Some((0, _, true))));
        // ReleaseCapture can synchronously dispatch another cancellation message.
        assert!(drag.finish_preview().is_none());
        model.borrow_mut().items.swap(0, 1);
        assert_eq!(drag.take_target(&model), Some(1));
        assert_eq!(drag.take_target(&model), None);
    }

    #[test]
    fn explicit_cancel_and_removed_targets_cannot_produce_a_drop() {
        let state = crate::pane::tests::test_state();
        let model = RefCell::new(
            crate::pane::create_model(&state, luciddesk_core::PanelId::new(1)).unwrap(),
        );
        let mut drag = ItemDrag {
            press: Some((0, POINT::default(), true)),
            identity: Some(model.borrow().items[0].identity.clone()),
            ..Default::default()
        };
        drag.cancel();
        assert!(drag.press.is_none());
        {
            // No identity means no model borrow, even during reentrant cleanup.
            let _borrow = model.borrow_mut();
            assert_eq!(drag.take_target(&model), None);
        }
        drag.identity = Some(model.borrow().items[0].identity.clone());
        model.borrow_mut().items.remove(0);
        assert_eq!(drag.take_target(&model), None);
    }
}
