//! Column proportions keep a folder list inside its pane at any size or DPI.
use luciddesk_api::FolderColumn;

pub(super) const ORDER: [FolderColumn; 4] = [
    FolderColumn::Name,
    FolderColumn::Type,
    FolderColumn::Modified,
    FolderColumn::Size,
];

pub(super) fn index(column: FolderColumn) -> u8 {
    ORDER.iter().position(|&entry| entry == column).unwrap() as u8
}

pub(super) fn bit(column: FolderColumn) -> u8 {
    1 << index(column)
}

pub(super) fn label(column: FolderColumn) -> &'static str {
    crate::i18n::text(match column {
        FolderColumn::Name => "ui-name",
        FolderColumn::Type => "ui-type",
        FolderColumn::Modified => "ui-modified",
        FolderColumn::Size => "ui-size",
    })
}

pub(super) fn valid(widths: [f32; 4]) -> bool {
    widths
        .iter()
        .all(|value| *value > 0.0 && *value < 1.0)
        && (widths.into_iter().map(f64::from).sum::<f64>() - 1.0).abs() < 0.001
}

pub(super) fn encode(widths: [f32; 4]) -> String {
    // Match the f32-to-REAL widening used by structured folder updates.
    widths.map(|value| f64::from(value).to_string()).join(",")
}

pub(super) fn decode(value: &str) -> Option<[f32; 4]> {
    let mut values = value.split(',');
    let mut widths = [0.0; 4];
    for width in &mut widths {
        *width = values.next()?.parse().ok()?;
    }
    if values.next().is_some() { return None; }
    valid(widths).then_some(widths)
}

pub(super) fn visible_bounds(width: f32, proportions: Option<[f32; 4]>, visible: u8) -> [f32; 5] {
    if !width.is_finite() || width <= 0.0 {
        return [0.0; 5];
    }
    let defaults = super::layout::list_columns(width);
    let visible = visible | 1;
    // Normalize before converting to pixel edges. Subtracting rounded edges
    // can erase both remaining columns when the large ones are hidden.
    let mut weights = match proportions.filter(|p| valid(*p)) {
        Some(values) => values.map(f64::from),
        None if visible & 15 == 15 => return defaults,
        None => std::array::from_fn(|i| f64::from(defaults[i + 1] - defaults[i])),
    };
    for (i, weight) in weights.iter_mut().enumerate() {
        if visible & (1 << i) == 0 { *weight = 0.0; }
    }
    let total = weights.iter().sum::<f64>();
    let left = f64::from(defaults[0]);
    let mut result = [defaults[0]; 5];
    let mut prefix = 0.0;
    for (i, weight) in weights.into_iter().enumerate() {
        prefix += weight;
        result[i + 1] = if prefix >= total { width } else {
            (left + (f64::from(width) - left) * (prefix / total)) as f32
        };
    }
    result
}

pub(super) fn resize_visible(bounds: [f32; 5], divider: usize, x: f32,
    proportions: [f32; 4], visible: u8) -> [f32; 4] {
    const MIN_WIDTH: f32 = 48.0;
    if !(1..4).contains(&divider) || visible & (1 << divider) == 0 {
        return proportions;
    }
    let left = (0..divider).rfind(|i| (visible | 1) & (1 << i) != 0).unwrap();
    let start = bounds[left];
    let end = bounds[divider + 1];
    let span = end - start;
    if span <= 0.0 {
        return proportions;
    }
    // When both minimum widths cannot fit, computing the midpoint from
    // opposite ends can round the lower bound above the upper bound.
    let fraction = if span <= 2.0 * MIN_WIDTH {
        0.5
    } else {
        (x - start).clamp(MIN_WIDTH, span - MIN_WIDTH) / span
    };
    let pair = proportions[left] + proportions[divider];
    let mut resized = proportions;
    resized[left] = pair * fraction;
    resized[divider] = pair * (1.0 - fraction);
    if valid(resized) { resized } else { proportions }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(width: f32, proportions: Option<[f32; 4]>) -> [f32; 5] {
        visible_bounds(width, proportions, 15)
    }

    fn resize(bounds: [f32; 5], divider: usize, x: f32) -> [f32; 4] {
        let content = bounds[4] - bounds[0];
        let proportions = std::array::from_fn(|i| (bounds[i + 1] - bounds[i]) / content);
        resize_visible(bounds, divider, x, proportions, 15)
    }

    #[test]
    fn collapsed_column_bounds_preserve_proportions() {
        let proportions = [0.4, 0.2, 0.25, 0.15];
        let empty = visible_bounds(0.0, Some(proportions), 15);
        assert_eq!(empty, [0.0; 5]);
        assert_eq!(resize_visible(empty, 1, 1.0, proportions, 15), proportions);
        let tiny = [1e-12, 0.5, 0.25, 0.25];
        assert_eq!(visible_bounds(600.0, Some(tiny), 1), [30.0, 600.0, 600.0, 600.0, 600.0]);
    }

    #[test]
    fn tiny_visible_columns_share_space_even_when_hidden_columns_dominate() {
        let proportions = [1e-12, 0.5, 1e-12, 0.5];
        assert!(valid(proportions));
        let bounds = visible_bounds(600.0, Some(proportions), 0b0101);
        assert_eq!(bounds, [30.0, 315.0, 315.0, 600.0, 600.0]);
        for mask in 0..=15 {
            for width in [1.0, 90.5, 600.0, 3840.0] {
                let bounds = visible_bounds(width, Some(proportions), mask);
                assert!(bounds.windows(2).all(|p| p[0] <= p[1]));
                assert_eq!(bounds[4], width);
            }
        }
    }

    #[test]
    fn narrow_column_pairs_split_evenly_at_fractional_dpi() {
        let proportions = [0.4, 0.2, 0.25, 0.15];
        for width in [133.0, 156.0 / 1.25, 188.0 / 1.5, 221.0 / 1.75, 251.0 / 2.0] {
            let bounds = visible_bounds(width, None, 15);
            for x in [0.0, width] {
                let changed = resize_visible(bounds, 1, x, proportions, 15);
                assert!(valid(changed));
                assert_eq!(changed[0], changed[1]);
                assert_eq!(changed[2..], proportions[2..]);
            }
        }
    }

    #[test]
    fn optional_columns_fill_the_pane_and_resize_across_hidden_neighbors() {
        let proportions = [0.4, 0.2, 0.25, 0.15];
        for visible in (1..=15).step_by(2) {
            let bounds = visible_bounds(600.0, Some(proportions), visible);
            assert_eq!(bounds[4], 600.0);
            for column in 0..4 {
                assert_eq!(bounds[column + 1] > bounds[column], visible & (1 << column) != 0);
            }
            for divider in (1..4).filter(|i| visible & (1 << i) != 0) {
                let changed = resize_visible(bounds, divider, bounds[divider] + 10.0, proportions, visible);
                assert!(valid(changed));
                for hidden in (0..4).filter(|i| visible & (1 << i) == 0) {
                    assert_eq!(changed[hidden], proportions[hidden]);
                }
                let resized = visible_bounds(600.0, Some(changed), visible);
                assert!((resized[divider] - bounds[divider] - 10.0).abs() < 0.001);
            }
        }
        assert_eq!(visible_bounds(600.0, Some(proportions), 0), [30.0, 600.0, 600.0, 600.0, 600.0]);
    }
    #[test]
    fn resizing_changes_only_neighbors_and_survives_resizing_and_persistence() {
        let original = bounds(600.0, None);
        for divider in 1..4 {
            let widths = resize(original, divider, original[divider] + 20.0);
            assert!(valid(widths));
            let changed = bounds(600.0, Some(widths));
            for index in 0..5 {
                if index != divider {
                    assert!((changed[index] - original[index]).abs() < 0.001);
                }
            }
            assert!((changed[divider] - original[divider] - 20.0).abs() < 0.001);
            let encoded = encode(widths);
            let restored = decode(&encoded).unwrap();
            assert_eq!(restored, widths);
            for width in [180.0, 400.0, 1200.0] {
                let resized = bounds(width, Some(restored));
                assert_eq!(resized[4], width);
                assert!(resized.windows(2).all(|pair| pair[0] < pair[1]));
            }
            for edge in [-1000.0, 10000.0] {
                let clamped = bounds(600.0, Some(resize(original, divider, edge)));
                assert!(clamped[divider] - clamped[divider - 1] >= 47.99);
                assert!(clamped[divider + 1] - clamped[divider] >= 47.99);
            }
        }
    }
    #[test]
    fn malformed_saved_widths_fall_back_to_defaults() {
        for value in ["", "0.5,0.5", "0,0,0,1", "NaN,0.2,0.3,0.5", "-1,1,0.5,0.5"] {
            assert!(decode(value).is_none());
        }
    }
}
