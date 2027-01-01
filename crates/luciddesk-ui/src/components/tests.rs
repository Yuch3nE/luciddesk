use super::*;
use windows::canvas::Rect;

fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 0.001, "{a} != {b}");
}

fn card() -> SettingsCard<'static> {
    SettingsCard {
        title: "Theme",
        description: "",
        wrap_description: false,
        action_width: 200.0,
        badge_width: None,
        activity: false,
    }
}

#[test]
fn short_heading_fits_beside_actions_until_the_last_dip() {
    let layout = |width| card().layout(10.0, 8.0, width, |_, _| 50.0, |_, _, _| 20.0);
    let inline = layout(298.0);
    close(inline.action.left, inline.title.right + INSET);
    close(inline.action.right, inline.bounds.right - INSET);
    let stacked = layout(297.0);
    close(stacked.action.left, stacked.title.left);
    close(stacked.action.top, stacked.title.bottom + 12.0);
    close(stacked.action.bottom, stacked.bounds.bottom - 14.0);
}

#[test]
fn long_badge_moves_below_heading_and_preserves_activity_space() {
    let layout = SettingsCard {
        description: "Details",
        badge_width: Some(500.0),
        activity: true,
        ..card()
    }
    .layout(0.0, 0.0, 260.0, |_, _| 160.0, |_, _, _| 48.0);
    let badge = layout.badge.unwrap();
    let description = layout.description.unwrap();
    close(badge.top, layout.title.bottom + 4.0);
    close(badge.right, layout.activity.unwrap().left);
    close(description.top, badge.bottom + 3.0);
    close(
        description.bottom - description.top,
        SettingsCard::DESCRIPTION_HEIGHT,
    );
    assert!(description.bottom < layout.action.top);
}

#[test]
fn activity_and_inline_action_have_separate_slots() {
    let layout = SettingsCard {
        activity: true,
        ..card()
    }
    .layout(0.0, 0.0, 500.0, |_, _| 50.0, |_, _, _| 20.0);
    let indicator = layout.activity.unwrap();
    close(layout.title.right, indicator.left);
    close(indicator.right + INSET, layout.action.left);
}

#[test]
fn description_without_action_uses_measured_height() {
    let layout = SettingsCard {
        action_width: 0.0,
        description: "Details",
        ..card()
    }
    .layout(0.0, 0.0, 240.0, |_, _| 50.0, |_, _, _| 54.0);
    let description = layout.description.unwrap();
    close(description.bottom - description.top, 54.0);
    assert!(description.bottom < layout.bounds.bottom);
}

#[test]
fn buttons_reserve_the_widest_label_and_fall_back_as_one_group() {
    let widths = [24.0, 100.0];
    assert!(ButtonGroup::fit(widths.into_iter(), 271.0).is_none());
    assert!(ButtonGroup::fit(std::iter::empty(), 400.0).is_none());
    let buttons = ButtonGroup::fit(widths.into_iter(), 272.0).unwrap();
    close(buttons.width(), 272.0);
    let slot = Rect::from_xywh(10.0, 0.0, 272.0, 32.0);
    let cells: Vec<_> = buttons.buttons(slot).collect();
    close(cells[0].right + GAP, cells[1].left);
    close(cells[1].right, slot.right);
    close(ButtonGroup::pager().width(), 232.0);
}

#[test]
fn resource_tiles_wrap_and_separators_follow_row_height() {
    for (width, columns) in [(496.0, 3), (495.0, 2), (330.0, 1)] {
        let grid = ResourceGrid::new(10.0, 8.0, width, false, [40.0; 5].into_iter());
        let cells: Vec<_> = grid.tiles().collect();
        close(cells[columns].top, cells[0].bottom + 6.0);
        close(grid.separators().next().unwrap().top, cells[0].bottom + 3.0);
        close(grid.bounds.bottom, cells[4].bottom + 6.0);
        assert_eq!(grid.separators().count(), 5usize.div_ceil(columns) - 1);
    }
    let grid = ResourceGrid::new(0.0, 0.0, 496.0, true, [40.0, 120.0, 40.0].into_iter());
    assert_eq!(grid.separators().count(), 1);
    close(grid.bounds.bottom, 86.0);
}

#[test]
fn checkbox_labels_control_columns_and_card_bottom() {
    let card = Rect::from_xywh(12.0, 10.0, 324.0, 64.0);
    let group = CheckboxGroup::new(card, [40.0; 3].into_iter());
    let cells: Vec<_> = group.checkboxes().collect();
    close(cells[0].right + GAP, cells[1].left);
    close(cells[2].top, cells[0].top + 36.0);
    close(group.bottom(), cells[2].bottom + 12.0);
    let narrow = CheckboxGroup::new(card, [40.0, 105.0, 40.0].into_iter());
    close(narrow.bottom(), group.bottom() + 36.0);
}

#[test]
fn toggle_group_keeps_gap_between_label_and_switch() {
    let group = ToggleGroup::new(8.0, 10.0, 368.0, [50.0; 3].into_iter());
    let rows: Vec<_> = group.items().collect();
    close(rows[0].label.right + INSET, rows[0].toggle.left);
    close(rows[0].bounds.right + GAP, rows[1].bounds.left);
    close(rows[2].bounds.bottom + GAP, group.next_y());
    let narrow = ToggleGroup::new(8.0, 10.0, 368.0, [100.0; 3].into_iter());
    close(narrow.next_y(), group.next_y() + 56.0);
}

#[test]
fn slider_readout_is_centered_and_ends_at_slot_edge() {
    for readout_width in [52.0, 114.0] {
        let row = SliderRow { readout_width };
        let slot = Rect::from_xywh(24.0, 14.0, row.width(), 32.0);
        let track = row.track(slot);
        let readout = row.readout(track);
        close(track.right, 220.0);
        close(track.right + GAP, readout.left);
        close(readout.right, slot.right);
        close(readout.top + readout.bottom, track.top + track.bottom);
    }
}
