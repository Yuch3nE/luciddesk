use super::*;

#[test]
fn link_controls_share_the_label_and_icon_grid_even_at_narrow_widths() {
    for width in [32.0, 160.0] {
        let bounds = Bounds::new(12.0, 5.0, width, style::HEIGHT);
        let state = State {
            enabled: true,
            active: false,
            focused: false,
        };
        let mut inline = RecordingCanvas::default();
        let mut footer = RecordingCanvas::default();
        InlineControl::Link(style::EXTERNAL_LINK).paint(&mut inline, bounds, "Docs", state);
        FooterLink::paint(&mut footer, bounds, "Docs", LinkIcon::External, state, 0.0);
        assert_eq!(inline.labels, footer.labels);
        assert_eq!(
            inline.labels,
            [
                (
                    Bounds::new(20.0, 5.0, (width - 40.0).max(1.0), style::HEIGHT),
                    Tone::AccentInk
                ),
                (
                    Bounds::new(12.0 + width - 24.0, 5.0, 16.0, style::HEIGHT),
                    Tone::AccentInk
                ),
            ]
        );
    }
}

#[test]
fn disabled_links_ignore_hover_and_enabled_links_limit_icon_travel() {
    let bounds = Bounds::new(0.0, 0.0, 120.0, style::HEIGHT);
    for (enabled, hover, dx, tone) in [
        (false, 1.0, 0.0, Tone::Disabled),
        (true, -0.5, 0.0, Tone::AccentInk),
        (true, 2.0, 2.5, Tone::AccentInk),
    ] {
        let state = State {
            enabled,
            active: true,
            focused: false,
        };
        let mut canvas = RecordingCanvas::default();
        FooterLink::paint(&mut canvas, bounds, "Open", LinkIcon::Forward, state, hover);
        assert_eq!(canvas.labels[0].1, tone);
        assert_eq!(
            canvas.labels[1],
            (Bounds::new(96.0 + dx, 0.0, 16.0, style::HEIGHT), tone)
        );
        assert_eq!(canvas.colors.is_empty(), dx == 0.0);
    }
}

#[test]
fn inline_selection_keeps_icon_grid() {
    let bounds = Bounds::new(16.0, 24.0, 148.0, style::HEIGHT);
    let active = State {
        enabled: true,
        active: false,
        focused: false,
    };
    let mut expanded = RecordingCanvas::default();
    InlineControl::Disclosure {
        expanded: true,
        tinted: true,
    }
    .paint(&mut expanded, bounds, "Rules", active);
    assert_eq!(expanded.fills, [(bounds, Tone::Selection)]);
    assert_eq!(
        expanded.labels[1].0.x,
        bounds.x + InlineControl::DISCLOSURE_LABEL_INSET
    );

    let grip = Bounds::new(bounds.x, bounds.y, style::HEIGHT, style::HEIGHT);
    for (hover, selected, surface, ink) in [
        (false, false, None, Tone::Ink),
        (true, false, Some(Tone::Hover), Tone::Ink),
        (true, true, Some(Tone::Selection), Tone::AccentInk),
    ] {
        let mut canvas = RecordingCanvas::default();
        InlineControl::Icon {
            glyph: style::ARROW_UP,
            selected,
        }
        .paint(
            &mut canvas,
            grip,
            "",
            State {
                active: hover,
                ..active
            },
        );
        assert_eq!(canvas.icons, [style::ARROW_UP]);
        assert_eq!(canvas.labels, [(grip, ink)]);
        assert_eq!(
            canvas.fills.first().copied(),
            surface.map(|tone| (grip, tone))
        );
        assert!(canvas.borders.is_empty());
    }
}

#[test]
fn navigation_selection_shares_the_marker_and_disabled_items_do_not_highlight() {
    let bounds = Bounds::new(16.0, 24.0, 148.0, style::HEIGHT);
    let active = State {
        enabled: true,
        active: false,
        focused: false,
    };
    let mut navigation = RecordingCanvas::default();
    NavigationItem {
        icon: "icon",
        selected: true,
    }
    .paint(&mut navigation, bounds, "Rules", active);
    let marker = Bounds::new(
        bounds.x + 3.0,
        bounds.y + (bounds.height - 16.0) / 2.0,
        3.0,
        16.0,
    );
    assert_eq!(
        navigation.fills,
        [(bounds, Tone::Selection), (marker, Tone::Accent)]
    );
    assert_eq!(navigation.icons, ["icon"]);
    assert_eq!(
        navigation.labels[1].0.x,
        bounds.x + NavigationItem::LABEL_INSET
    );
    assert!(
        navigation
            .labels
            .iter()
            .all(|(_, tone)| *tone == Tone::AccentInk)
    );

    let mut sidebar = RecordingCanvas::default();
    NavigationItem {
        icon: "icon",
        selected: true,
    }
    .paint_sidebar_with_indicator(&mut sidebar, bounds, "Rules", active, true);
    assert_eq!(sidebar.fills, navigation.fills);
    assert_eq!(
        sidebar.labels[0].0.x,
        bounds.x + NavigationItem::SIDEBAR_ICON_INSET
    );
    assert_eq!(
        sidebar.labels[1].0.x,
        bounds.x + NavigationItem::SIDEBAR_LABEL_INSET
    );

    let mut disabled = RecordingCanvas::default();
    let state = State {
        enabled: false,
        active: true,
        focused: true,
    };
    NavigationItem {
        icon: "icon",
        selected: true,
    }
    .paint(&mut disabled, bounds, "Rules", state);
    assert!(disabled.fills.is_empty());
    assert!(disabled.borders.is_empty());
    assert!(
        disabled
            .labels
            .iter()
            .all(|(_, tone)| *tone == Tone::Disabled)
    );
}

#[test]
fn plain_disclosure_uses_only_text_and_focus_to_show_pointer_activity() {
    let bounds = Bounds::new(16.0, 24.0, 148.0, style::HEIGHT);
    for (expanded, glyph) in [(false, style::CHEVRON_RIGHT), (true, style::CHEVRON_DOWN)] {
        for active in [false, true] {
            let mut canvas = RecordingCanvas::default();
            let state = State {
                enabled: true,
                active,
                focused: true,
            };
            InlineControl::Disclosure {
                expanded,
                tinted: false,
            }
            .paint(&mut canvas, bounds, "Skipped icons (1)", state);
            assert!(canvas.fills.is_empty());
            assert_eq!(canvas.icons, [glyph]);
            assert_eq!(canvas.borders, [(style::FOCUS_STROKE, Tone::Accent)]);
            assert_eq!(
                canvas.labels[1].1,
                if active { Tone::AccentInk } else { Tone::Ink }
            );
        }
    }
}

#[test]
fn section_disclosure_uses_a_hover_surface_and_a_thin_focus_outline() {
    let bounds = Bounds::new(16.0, 24.0, 160.0, style::HEIGHT);
    let idle = State {
        enabled: true,
        active: false,
        focused: false,
    };
    let mut expanded = RecordingCanvas::default();
    InlineControl::SectionDisclosure { expanded: true }.paint(
        &mut expanded,
        bounds,
        "Skipped icons",
        idle,
    );
    assert!(expanded.fills.is_empty());
    assert!(expanded.borders.is_empty());
    assert_eq!(expanded.icons, [style::CHEVRON_DOWN]);
    assert_eq!(
        expanded.labels[1].0.x,
        bounds.x
            + InlineControl::DISCLOSURE_LABEL_INSET
            + InlineControl::SECTION_DISCLOSURE_PADDING
    );

    let mut hover = RecordingCanvas::default();
    InlineControl::SectionDisclosure { expanded: false }.paint(
        &mut hover,
        bounds,
        "Skipped icons",
        State {
            active: true,
            ..idle
        },
    );
    assert_eq!(hover.fills, [(bounds, Tone::Hover)]);
    assert!(hover.borders.is_empty());
    assert_eq!(hover.icons, [style::CHEVRON_RIGHT]);

    let mut keyboard = RecordingCanvas::default();
    InlineControl::SectionDisclosure { expanded: true }.paint(
        &mut keyboard,
        bounds,
        "Skipped icons",
        State {
            focused: true,
            ..idle
        },
    );
    assert!(keyboard.fills.is_empty());
    assert_eq!(keyboard.borders, [(1.0, Tone::Accent)]);
}

#[test]
fn selected_choices_use_the_same_tint_and_keep_the_focus_outline() {
    let bounds = Bounds::new(0.0, 0.0, 104.0, style::HEIGHT);
    let mut canvas = RecordingCanvas::default();
    let state = State {
        enabled: true,
        active: true,
        focused: true,
    };
    ButtonKind::Selected.paint(&mut canvas, bounds, "Choice", state);
    assert_eq!(canvas.fills, [(bounds, Tone::Selection)]);
    assert_eq!(canvas.borders, [(style::FOCUS_STROKE, Tone::Accent)]);
    assert_eq!(canvas.labels[0].1, Tone::AccentInk);
}

#[test]
fn inheritance_pills_keep_their_label_clear_of_the_reset_icon() {
    for dark in [true, false] {
        for enabled in [true, false] {
            let mut canvas = RecordingCanvas {
                dark,
                ..Default::default()
            };
            let bounds = Bounds::new(12.0, 8.0, NeutralPill::width(54.0), NeutralPill::HEIGHT);
            NeutralPill::paint(&mut canvas, bounds, "Use global", enabled);
            let [r, g, b, alpha] = canvas.colors[0].1;
            assert!((r - g).abs() < f32::EPSILON && (g - b).abs() < f32::EPSILON);
            assert!(alpha > 0.0 && alpha < 1.0);
            assert_eq!(
                canvas.labels[0].1,
                if enabled { Tone::Muted } else { Tone::Disabled }
            );
            assert_eq!(canvas.icons.len(), 0);

            let bounds = Bounds::new(12.0, 8.0, ResetPill::width(54.0), ResetPill::HEIGHT);
            let state = State {
                enabled,
                active: true,
                focused: true,
            };
            ResetPill::paint(&mut canvas, bounds, "Use global", state, 1.0, 0.0);
            assert_eq!(canvas.icons, [style::RESET_ICON]);
            let (icon, icon_tone) = canvas.labels[1];
            let (text, text_tone) = canvas.labels[2];
            let tone = if enabled {
                Tone::AccentInk
            } else {
                Tone::Disabled
            };
            assert_eq!((icon_tone, text_tone), (tone, tone));
            assert!(icon.x + icon.width < text.x && text.x + text.width <= bounds.x + bounds.width);
            assert_eq!((icon.y, icon.height), (text.y, text.height));
            assert_eq!(!canvas.strokes.is_empty(), enabled);
        }
    }
}
