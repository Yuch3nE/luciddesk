use super::*;

#[test]
fn elevated_controls_prioritize_disabled_then_focus_then_hover() {
    let bounds = Bounds::new(0.0, 0.0, 120.0, style::HEIGHT);
    for (enabled, focused, expected) in [
        (false, true, (1.0, Tone::DisabledBorder)),
        (true, true, (style::FOCUS_STROKE, Tone::Accent)),
        (true, false, (1.0, Tone::HoverBorder)),
    ] {
        let state = State {
            enabled,
            active: true,
            focused,
        };
        let mut canvas = RecordingCanvas::default();
        TextField::paint(&mut canvas, bounds, state);
        BackButton::paint(&mut canvas, bounds, "Back", 8.0, state, 1.0, 0.0);
        ButtonKind::Secondary.paint(&mut canvas, bounds, "OK", state);
        assert_eq!(canvas.borders, [expected; 3]);
    }
}

#[test]
fn checkbox_uses_a_font_glyph_for_its_check_mark() {
    let bounds = Bounds::new(0.0, 0.0, 120.0, style::HEIGHT);
    let state = State {
        enabled: true,
        active: false,
        focused: false,
    };
    let mut checked = RecordingCanvas::default();
    CheckBox::paint(&mut checked, bounds, "Enabled", state, true);
    assert_eq!(checked.icons, [style::CHECK_MARK]);
    let mut unchecked = RecordingCanvas::default();
    CheckBox::paint(&mut unchecked, bounds, "Enabled", state, false);
    assert!(unchecked.icons.is_empty());
}

#[test]
fn fields_distinguish_hover_focus_and_disabled_without_moving_content() {
    let bounds = Bounds::new(0.0, 0.0, 160.0, style::HEIGHT);
    let mut field = RecordingCanvas::default();
    let hover = State {
        enabled: true,
        active: true,
        focused: false,
    };
    TextField::paint(&mut field, bounds, hover);
    assert_eq!(field.fills, [(bounds, Tone::Surface)]);
    assert_eq!(field.borders, [(1.0, Tone::HoverBorder)]);

    let mut open = RecordingCanvas::default();
    ComboBox::paint(&mut open, bounds, "Group", hover, true);
    assert_eq!(open.fills, [(bounds, Tone::Hover)]);
    assert_eq!(open.borders[0], (1.0, Tone::HoverBorder));
    assert_eq!(open.icons, [style::CHEVRON_UP]);
    // Pointer-opened dropdowns stay in WinUI's PointerFocused state: no highlight ring.
    assert_eq!(open.strokes.len(), 1);
    assert!(open.washes.is_empty());

    let mut focused = RecordingCanvas::default();
    let keyboard = State {
        enabled: true,
        active: false,
        focused: true,
    };
    ComboBox::paint(&mut focused, bounds, "Group", keyboard, false);
    let ring = style::COMBO_FOCUS_INSET;
    assert_eq!(focused.fills, [(bounds, Tone::Surface)]);
    assert_eq!(
        focused.strokes[1],
        (
            Bounds::new(
                bounds.x - ring,
                bounds.y - ring,
                bounds.width + 2.0 * ring,
                bounds.height + 2.0 * ring
            ),
            style::FOCUS_STROKE
        )
    );
    assert_eq!(
        focused.washes,
        [Bounds::new(
            bounds.x + 1.0,
            bounds.y + (bounds.height - style::PILL_HEIGHT) / 2.0,
            style::PILL_WIDTH,
            style::PILL_HEIGHT
        )]
    );

    let mut disabled = RecordingCanvas::default();
    let state = State {
        enabled: false,
        active: true,
        focused: true,
    };
    ComboBox::paint(&mut disabled, bounds, "Group", state, true);
    assert_eq!(disabled.fills, [(bounds, Tone::DisabledSurface)]);
    assert_eq!(disabled.borders, [(1.0, Tone::DisabledBorder)]);
    assert_eq!(open.labels[0].0, disabled.labels[0].0);
    assert_eq!(open.labels[1].0, disabled.labels[1].0);
    assert!(
        disabled
            .labels
            .iter()
            .all(|(_, tone)| *tone == Tone::Disabled)
    );
}

#[test]
fn actions_fields_and_rows_render_their_fluent_icons() {
    let mut canvas = RecordingCanvas::default();
    let active = State {
        enabled: true,
        active: true,
        focused: false,
    };
    BackButton::paint(
        &mut canvas,
        Bounds::new(0.0, 70.0, 96.0, 32.0),
        "Back",
        12.0,
        active,
        1.0,
        0.0,
    );
    FooterLink::paint(
        &mut canvas,
        Bounds::new(0.0, 110.0, 200.0, 32.0),
        "Reset",
        LinkIcon::Reset,
        active,
        1.0,
    );
    SearchField::paint(
        &mut canvas,
        Bounds::new(0.0, 150.0, 220.0, 32.0),
        "Search fonts",
        true,
        active,
    );
    InfoBanner::paint(&mut canvas, Bounds::new(0.0, 190.0, 200.0, 32.0), "Saved");
    ForwardRow::paint(
        &mut canvas,
        Bounds::new(0.0, 230.0, 96.0, 32.0),
        "Open",
        active,
        1.0,
    );
    ListRow::paint(
        &mut canvas,
        Bounds::new(0.0, 270.0, 220.0, 36.0),
        "Segoe UI",
        true,
        Some(("Default", 44.0)),
        active,
        1.0,
        0.5,
    );
    IconBadge::paint(
        &mut canvas,
        Bounds::new(0.0, 316.0, 36.0, 36.0),
        style::SYNC_ICON,
        BadgeTone::Accent,
    );
    MetaPill::paint(&mut canvas, Bounds::new(44.0, 324.0, 80.0, 22.0), true);
    ResourceTile::paint(
        &mut canvas,
        Bounds::new(0.0, 360.0, 220.0, 42.0),
        style::GLOBE_ICON,
        "Homepage",
        active,
        1.0,
        0.0,
    );
    assert!(canvas.icons.contains(&style::BACK_ARROW.to_owned()));
    assert!(canvas.icons.contains(&style::RESET_ICON.to_owned()));
    assert!(canvas.icons.contains(&style::SEARCH_ICON.to_owned()));
    assert!(canvas.icons.contains(&style::CLEAR_ICON.to_owned()));
    assert!(canvas.icons.contains(&style::CHEVRON_RIGHT.to_owned()));
    assert!(canvas.icons.contains(&style::CHECK_MARK.to_owned()));
    assert!(canvas.icons.contains(&style::SYNC_ICON.to_owned()));
    assert!(canvas.icons.contains(&style::GLOBE_ICON.to_owned()));
    assert!(canvas.icons.contains(&style::EXTERNAL_LINK.to_owned()));
}

#[test]
fn long_field_labels_leave_icons_clear_in_compact_and_regular_layouts() {
    let label = "Vollständige Bezeichnung der Anzeigeeinstellungen";
    for width in [100.0, 112.0, 240.0] {
        let bounds = Bounds::new(5.0, 3.0, width, style::HEIGHT);
        let state = State {
            enabled: true,
            active: true,
            focused: false,
        };
        let mut search = RecordingCanvas::default();
        SearchField::paint(&mut search, bounds, label, true, state);
        let text = search.labels[0].0;
        let icon = search.labels[1].0;
        let clear = search.labels[2].0;
        assert!(icon.x + icon.width <= text.x);
        assert!(text.x + text.width <= clear.x);
        for open in [false, true] {
            let mut combo = RecordingCanvas::default();
            ComboBox::paint_animated(&mut combo, bounds, label, state, open, 1.0, 1.0);
            let label = combo.labels[0].0;
            let arrow = combo.labels[1].0;
            assert!(label.width > 0.0);
            assert!(label.x + label.width + style::ICON_GAP <= arrow.x);
            assert!(arrow.x + arrow.width <= bounds.x + width);
        }
    }
}
