//! Editable global preferences. The application preference API is adapted to named TOML fields.
use super::{StoreError, WorkspaceStore};
use luciddesk_core::{Classification, GraphicsPreferences, RenderMode};
use std::{borrow::Cow, cell::RefCell, collections::BTreeMap, io::Write, sync::{Arc, LazyLock}};
use std::{
    fmt,
    path::{Path, PathBuf},
};
use toml_edit::{DocumentMut, Item, value};

pub(super) const KEYS: &[&str] = &[
    "language",
    "log_level",
    "graphics_mode",
    "graphics_adapter",
    "cli_enabled",
    "auto_check_updates",
    "update_route",
    "appearance",
    "panel_theme",
    "accent_color",
    "pane_options",
    "solid_style",
    "material_strength_acrylic",
    "material_strength_liquid_glass",
    "material_strength_mica",
    "search_enabled",
    "show_panels_enabled",
    "show_panels_hotkey",
    "desktop_double_click_hide",
    "peek",
];
// Missing fields in existing config files and backups keep their historical
// defaults (including Mica). New workspaces use the current material below.
const DEFAULTS: &str = r##"# LucidDesk global settings. Reload from Settings after editing.
config_version = 1
language = "system"

[cli]
enabled = true

[updates]
auto_check = true
download_route = "auto"

[desktop]
double_click_hide = false
classification = '{"enabled":false,"rules":[]}'

[diagnostics]
level = "error"

[graphics]
mode = "auto"
adapter = "auto"

[appearance]
theme = "system"
panel_theme = "app"
material = "mica"
accent = "system"

[appearance.acrylic]
strength = 50

[appearance.liquid_glass]
strength = 50

[appearance.mica]
strength = 50

[appearance.translucent]
opacity = 0.86

[appearance.solid]
color = "#202020"
opacity = 0.85

[panel_defaults]
corner_radius = 6.0
grid_scale = 100.0
border = true
snap = true
text = "auto"
adaptive_text = "panel"
text_protection = false
text_shadow = "auto"
text_shadow_style = "windows"

[show_panels]
enabled = false
shortcut = "Ctrl+Shift+D"

[search]
enabled = false

[preview]
enabled = false
provider = "peek"
shortcut = "Space"
"##;

static DEFAULT_DOCUMENT: LazyLock<DocumentMut> = LazyLock::new(|| DEFAULTS.parse().unwrap());

fn error(message: impl Into<String>) -> StoreError {
    StoreError::InvalidData(message.into())
}
fn io(error: impl fmt::Display) -> StoreError {
    self::error(format!("config.toml: {error}"))
}
fn get<'a>(doc: &'a DocumentMut, path: &[&str]) -> Option<&'a Item> {
    let mut item = doc.as_item();
    for part in path {
        item = item.get(part)?;
    }
    Some(item)
}
fn set(doc: &mut DocumentMut, path: &[&str], new: Item) {
    let mut item = doc.as_item_mut();
    for part in path {
        item = &mut item[*part];
    }
    if let (Some(old), Some(next)) = (item.as_value(), new.as_value()) {
        let mut next = next.clone();
        *next.decor_mut() = old.decor().clone();
        *item = Item::Value(next);
    } else {
        *item = new;
    }
}
fn field<'a>(doc: &'a DocumentMut, defaults: &'a DocumentMut, path: &[&str]) -> &'a Item {
    get(doc, path).unwrap_or_else(|| get(defaults, path).unwrap())
}
fn string(doc: &DocumentMut, defaults: &DocumentMut, path: &[&str]) -> Result<String, StoreError> {
    field(doc, defaults, path)
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| error(format!("{} must be a string", path.join("."))))
}
fn boolean(doc: &DocumentMut, defaults: &DocumentMut, path: &[&str]) -> Result<bool, StoreError> {
    field(doc, defaults, path)
        .as_bool()
        .ok_or_else(|| error(format!("{} must be true or false", path.join("."))))
}
// All numeric settings are bounded well within i32, which converts to f64 exactly.
fn numeric_value(item: &Item) -> Option<f64> {
    item.as_float()
        .or_else(|| i32::try_from(item.as_integer()?).ok().map(f64::from))
}

fn number(
    doc: &DocumentMut,
    defaults: &DocumentMut,
    path: &[&str],
    max: f64,
) -> Result<f64, StoreError> {
    let item = field(doc, defaults, path);
    numeric_value(item)
        .filter(|n| (0.0..=max).contains(n))
        .ok_or_else(|| error(format!("{} must be between 0 and {max}", path.join("."))))
}
fn shortcut(raw: &str, search: bool) -> Result<(u16, u8), StoreError> {
    let mut parts: Vec<_> = raw.split('+').map(str::trim).collect();
    let key = parts.pop().unwrap_or_default();
    let key = if key.eq_ignore_ascii_case("Space") {
        32
    } else if key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric() {
        u16::from(key.as_bytes()[0].to_ascii_uppercase())
    } else if let Some(n) = key
        .strip_prefix('F')
        .and_then(|n| n.parse::<u16>().ok())
        .filter(|n| (1..=24).contains(n))
    {
        111 + n
    } else {
        return Err(error("invalid shortcut key"));
    };
    let mut bits = 0;
    for part in parts {
        let bit = match part.to_ascii_lowercase().as_str() {
            "ctrl" => 1,
            "shift" => 2,
            "alt" => 4,
            _ => return Err(error("invalid shortcut modifier")),
        };
        if bits & bit != 0 {
            return Err(error("duplicate shortcut modifier"));
        }
        bits |= bit;
    }
    if (bits & 4 != 0 && matches!(key, 32 | 115)) || (search && (bits & 5 == 0 || key == 123)) {
        return Err(error("shortcut is reserved or missing Ctrl/Alt"));
    }
    if (bits == 1 && matches!(key, 32 | 65 | 67 | 86 | 88))
        || (bits == 0 && matches!(key, 113 | 116))
        || (bits == 2 && key == 121)
    {
        return Err(error("shortcut conflicts with a file operation"));
    }
    Ok((key, bits))
}
fn shortcut_label(key: &str, bits: &str) -> Result<String, StoreError> {
    let key: u16 = key.parse().map_err(io)?;
    let bits: u8 = bits.parse().map_err(io)?;
    let mut parts = Vec::new();
    for (bit, name) in [(1, "Ctrl"), (2, "Shift"), (4, "Alt")] {
        if bits & bit != 0 {
            parts.push(name.to_owned());
        }
    }
    parts.push(match key {
        32 => "Space".into(),
        112..=135 => format!("F{}", key - 111),
        48..=57 | 65..=90 => char::from_u32(u32::from(key)).unwrap().to_string(),
        _ => return Err(error("invalid shortcut key")),
    });
    Ok(parts.join("+"))
}

fn classification_text(doc: &DocumentMut) -> Result<&str, StoreError> {
    field(doc, &DEFAULT_DOCUMENT, &["desktop", "classification"])
        .as_str()
        .ok_or_else(|| error("desktop.classification must be a string"))
}

fn validate_sections(doc: &DocumentMut) -> Result<(), StoreError> {
    if get(doc, &["config_version"]).and_then(Item::as_integer) != Some(1) {
        return Err(error("unsupported config_version (expected 1)"));
    }
    // A scalar in place of a table is an error, not a missing configuration section.
    for path in [
        &["cli"][..],
        &["updates"],
        &["desktop"],
        &["show_panels"],
        &["diagnostics"],
        &["graphics"],
        &["appearance"],
        &["panel_defaults"],
        &["search"],
        &["preview"],
        &["appearance", "acrylic"],
        &["appearance", "liquid_glass"],
        &["appearance", "mica"],
        &["appearance", "solid"],
        &["appearance", "translucent"],
    ] {
        if get(doc, path).is_some_and(|i| !i.is_table_like()) {
            return Err(error(format!("{} must be a table", path.join("."))));
        }
    }
    Ok(())
}

fn decode_appearance(
    doc: &DocumentMut,
    map: &mut BTreeMap<String, String>,
) -> Result<(), StoreError> {
    let defaults = &*DEFAULT_DOCUMENT;
    let s = |p: &[&str]| string(doc, defaults, p);
    let n = |p: &[&str], max| number(doc, defaults, p, max);
    let theme = s(&["appearance", "theme"])?;
    if luciddesk_core::PanelTheme::parse(&theme).is_none() {
        return Err(error("invalid appearance.theme"));
    }
    let panel_theme = s(&["appearance", "panel_theme"])?;
    if panel_theme != "app" && luciddesk_core::PanelTheme::parse(&panel_theme).is_none() {
        return Err(error("invalid appearance.panel_theme"));
    }
    let accent = s(&["appearance", "accent"])?;
    let accent = luciddesk_core::AccentColor::parse(&accent)
        .ok_or_else(|| error("invalid appearance.accent"))?
        .encode();
    map.insert("panel_theme".into(), panel_theme);
    for material in ["acrylic", "liquid_glass", "mica"] {
        let strength = n(&["appearance", material, "strength"], 100.0)?;
        if strength.fract() != 0.0 {
            return Err(error("material strength must be an integer"));
        }
        map.insert(
            format!("material_strength_{material}"),
            strength.to_string(),
        );
    }
    let explicit_color = get(doc, &["appearance", "solid", "color"]).is_some();
    let raw_color = s(&["appearance", "solid", "color"])?;
    let mut color = raw_color
        .strip_prefix('#')
        .filter(|v| v.len() == 6)
        .and_then(|v| u32::from_str_radix(v, 16).ok())
        .ok_or_else(|| error("appearance.solid.color must be #RRGGBB"))?;
    let opacity = workspace_number(n(&["appearance", "solid", "opacity"], 1.0)?);
    if !explicit_color
        && let luciddesk_core::Backdrop::Solid { color: default, .. } =
            luciddesk_core::Backdrop::solid_default(theme != "light")
    {
        color = default;
    }
    let translucent = workspace_number(n(&["appearance", "translucent", "opacity"], 1.0)?);
    let material = s(&["appearance", "material"])?;
    // Unselected defaults must not override the live system theme on first selection.
    if explicit_color || material == "solid" {
        map.insert("solid_style".into(), format!("{color}|{opacity}"));
    }
    let appearance = match material.as_str() {
        "acrylic" | "liquid_glass" | "mica" => {
            let strength = &map[&format!("material_strength_{material}")];
            // with_strength(50) resolves to the base material on workspace load.
            if strength == "50" {
                format!("{theme}|{material}|1|")
            } else {
                format!("{theme}|{material}_tuned|{}|", strength.parse::<f32>().map_err(io)? / 100.0)
            }
        }
        "mica_alt" => format!("{theme}|mica_alt|1|"),
        "solid" => format!("{theme}|solid|{opacity}|{color}"),
        "translucent" => format!("{theme}|translucent|{translucent}|"),
        _ => return Err(error("invalid appearance.material")),
    };
    map.insert("appearance".into(), appearance);
    map.insert("accent_color".into(), accent);
    Ok(())
}

fn decode_panel_options(doc: &DocumentMut) -> Result<String, StoreError> {
    let defaults = &*DEFAULT_DOCUMENT;
    let s = |p: &[&str]| string(doc, defaults, p);
    let b = |p: &[&str]| boolean(doc, defaults, p);
    let text = s(&["panel_defaults", "text"])?;
    let adaptive = s(&["panel_defaults", "adaptive_text"])?;
    let shadow = s(&["panel_defaults", "text_shadow"])?;
    let shadow_style = s(&["panel_defaults", "text_shadow_style"])?;
    if !["auto", "on", "off"].contains(&shadow.as_str()) {
        return Err(error("invalid panel_defaults.text_shadow"));
    }
    if !["windows", "soft"].contains(&shadow_style.as_str()) {
        return Err(error("invalid panel_defaults.text_shadow_style"));
    }
    if !["off", "panel", "local"].contains(&adaptive.as_str()) {
        return Err(error("invalid panel_defaults.adaptive_text"));
    }
    if !["auto", "light", "dark"].contains(&text.as_str()) {
        return Err(error("invalid panel_defaults.text"));
    }
    let radius = number(doc, defaults, &["panel_defaults", "corner_radius"], 24.0)?;
    let scale = grid_dimension(doc, defaults, "grid_scale", luciddesk_core::PaneOptions::GRID_SCALE_RANGE)?;
    Ok(format!(
        "{}|{}|{}|{text}|{}|{}|{shadow}|{adaptive}|{shadow_style}",
        workspace_number(radius),
        b(&["panel_defaults", "border"])?,
        b(&["panel_defaults", "snap"])?,
        b(&["panel_defaults", "text_protection"])?,
        workspace_number(scale),
    ))
}

#[cfg(test)]
pub(super) fn decode(doc: &DocumentMut) -> Result<BTreeMap<String, String>, StoreError> {
    decode_config(doc, None).map(|(values, _)| values)
}

fn decode_config(
    doc: &DocumentMut,
    current: Option<&ConfigFile>,
) -> Result<(BTreeMap<String, String>, Arc<Classification>), StoreError> {
    validate_sections(doc)?;
    let defaults = &*DEFAULT_DOCUMENT;
    let s = |p: &[&str]| string(doc, defaults, p);
    let b = |p: &[&str]| boolean(doc, defaults, p);
    let mut map = BTreeMap::new();
    decode_appearance(doc, &mut map)?;
    map.insert("pane_options".into(), decode_panel_options(doc)?);
    // Changing a theme or hotkey must not recompile every classification regex.
    let raw = classification_text(doc)?;
    let rules = if let Some(active) = current && classification_text(&active.doc)? == raw {
        Arc::clone(&active.classification)
    } else {
        let rules: Classification = serde_json::from_str(raw).map_err(io)?;
        // Check changed settings only. Users must still be able to open and
        // repair a legacy target, or save unrelated settings without touching it.
        if current.is_some() && rules.rules.iter().any(|rule| rule.target_panel >= i64::MAX as u64) {
            return Err(error("classification target panel ID is outside the supported range"));
        }
        rules.validate().map_err(error)?;
        Arc::new(rules)
    };
    let language = s(&["language"])?;
    validate_language(&language)?;
    map.insert("language".into(), language);
    let log_level = s(&["diagnostics", "level"])?;
    validate_log_level(&log_level)?;
    map.insert("log_level".into(), log_level);
    let mode = s(&["graphics", "mode"])?;
    let adapter = s(&["graphics", "adapter"])?;
    graphics_mode(&mode)?;
    if adapter.len() > 8192 || adapter.trim() != adapter || adapter.chars().any(char::is_control) {
        return Err(error("invalid graphics.adapter"));
    }
    map.insert("graphics_mode".into(), mode);
    map.insert("graphics_adapter".into(), adapter);
    map.insert("cli_enabled".into(), b(&["cli", "enabled"])?.to_string());
    let route = s(&["updates", "download_route"])?;
    if !matches!(route.as_str(), "auto" | "github" | "cnb") {
        return Err(error("invalid updates.download_route"));
    }
    map.insert("update_route".into(), route);
    map.insert("auto_check_updates".into(), b(&["updates", "auto_check"])?.to_string());
    map.insert(
        "search_enabled".into(),
        if b(&["search", "enabled"])? { "1" } else { "0" }.into(),
    );
    map.insert("desktop_double_click_hide".into(), if b(&["desktop", "double_click_hide"])? { "1" } else { "0" }.into());
    map.insert("show_panels_enabled".into(), if b(&["show_panels", "enabled"])? { "1" } else { "0" }.into());
    let (key, bits) = shortcut(&s(&["show_panels", "shortcut"])?, true)?;
    map.insert("show_panels_hotkey".into(), format!("{key}:{bits}"));
    let provider = match s(&["preview", "provider"])?.as_str() {
        "peek" => "Peek",
        "quicklook" => "QuickLook",
        _ => return Err(error("invalid preview.provider")),
    };
    let (key, bits) = shortcut(&s(&["preview", "shortcut"])?, false)?;
    map.insert(
        "peek".into(),
        format!(
            "v3\n{}\n{key}\n{bits}\n{provider}",
            u8::from(b(&["preview", "enabled"])?),
        ),
    );
    Ok((map, rules))
}

// Only the comparison keys use workspace precision. Validate the original
// numbers before converting and preserve their full precision in the TOML.
#[expect(clippy::cast_possible_truncation, reason = "matches PaneOptions and Backdrop")]
fn workspace_number(value: f64) -> f32 {
    value as f32
}

fn grid_dimension(doc: &DocumentMut, defaults: &DocumentMut, name: &str, range: (f32, f32)) -> Result<f64, StoreError> {
    let value = number(doc, defaults, &["panel_defaults", name], f64::from(range.1))?;
    if value < f64::from(range.0) { return Err(error(format!("panel_defaults.{name} is too small"))); }
    Ok(value)
}

fn graphics_mode(raw: &str) -> Result<RenderMode, StoreError> {
    RenderMode::parse(raw).ok_or_else(|| error("graphics.mode must be auto, hardware or software"))
}

fn validate_log_level(value: &str) -> Result<(), StoreError> {
    if ["error", "warn", "info", "debug", "trace"].contains(&value) { Ok(()) }
    else { Err(error("unsupported diagnostics.level")) }
}

fn validate_language(value: &str) -> Result<(), StoreError> {
    if ["system", "zh-CN", "zh-TW", "en-US", "ja-JP", "ko-KR", "de-DE", "ru-RU"].contains(&value) { Ok(()) }
    else { Err(error("unsupported language")) }
}

fn decimal(raw: &str) -> Result<f64, StoreError> {
    raw.parse().map_err(io)
}

fn flag(raw: &str) -> Result<bool, StoreError> {
    raw.parse().map_err(io)
}

fn update_panel_options(doc: &mut DocumentMut, parts: &[&str]) -> Result<(), StoreError> {
    let radius = match parts[0] {
        "true" => 7.0,
        "false" => 0.0,
        v => decimal(v)?,
    };
    for (name, v) in [
        ("corner_radius", value(radius)),
        ("grid_scale", value(parts.get(5).copied().map(decimal).transpose()?.unwrap_or(100.0))),
        ("border", value(flag(parts[1])?)),
        ("snap", value(flag(parts[2])?)),
        ("text", value(*parts.get(3).unwrap_or(&"auto"))),
        ("adaptive_text", value(*parts.get(7).unwrap_or(&"panel"))),
        ("text_shadow", value(*parts.get(6).unwrap_or(&"auto"))),
        ("text_shadow_style", value(*parts.get(8).unwrap_or(&"windows"))),
        (
            "text_protection",
            value(parts.get(4).copied().map(flag).transpose()?.unwrap_or(false)),
        ),
    ] {
        set(doc, &["panel_defaults", name], v);
    }
    Ok(())
}

fn update_appearance(doc: &mut DocumentMut, parts: &[&str]) -> Result<(), StoreError> {
    set(doc, &["appearance", "theme"], value(parts[0]));
    let material = parts[1].trim_end_matches("_tuned");
    set(doc, &["appearance", "material"], value(material));
    if parts[1].ends_with("_tuned") && material != "mica_alt" {
        let strength = super::codec::rounded_strength(decimal(parts[2])? * 100.0)?;
        set(doc, &["appearance", material, "strength"], value(i64::from(strength)));
    }
    if ["solid", "translucent"].contains(&material) {
        set(
            doc,
            &["appearance", material, "opacity"],
            value(decimal(parts[2])?),
        );
    }
    if material == "solid" {
        let color: u32 = parts
            .get(3)
            .ok_or_else(|| error("missing solid color"))?
            .parse()
            .map_err(io)?;
        set(
            doc,
            &["appearance", "solid", "color"],
            value(format!("#{color:06X}")),
        );
    }
    Ok(())
}

fn update(doc: &mut DocumentMut, key: &str, raw: &str) -> Result<(), StoreError> {
    let parts: Vec<_> = raw.split('|').collect();
    match key {
        "graphics_mode" => set(doc, &["graphics", "mode"], value(raw)),
        "graphics_adapter" => set(doc, &["graphics", "adapter"], value(if raw.is_empty() { "auto" } else { raw })),
        "cli_enabled" => { set(doc, &["cli", "enabled"], value(flag(raw)?)); }
        "update_route" => set(doc, &["updates", "download_route"], value(raw)),
        "auto_check_updates" => { set(doc, &["updates", "auto_check"], value(flag(raw)?)); }
        "log_level" => { validate_log_level(raw)?; set(doc, &["diagnostics", "level"], value(raw)); }
        "language" => { validate_language(raw)?; set(doc, &["language"], value(raw)); }
        "pane_options" if (3..=9).contains(&parts.len()) => update_panel_options(doc, &parts)?,
        "panel_theme" => set(doc, &["appearance", "panel_theme"], value(parts[0])),
        "appearance" if (3..=4).contains(&parts.len()) => update_appearance(doc, &parts)?,
        "accent_color" => {
            let normalized = luciddesk_core::AccentColor::parse(raw)
                .ok_or_else(|| error("invalid appearance.accent"))?
                .encode();
            set(doc, &["appearance", "accent"], value(normalized));
        }
        "solid_style" if parts.len() == 2 => {
            let color: u32 = parts[0].parse().map_err(io)?;
            set(
                doc,
                &["appearance", "solid", "color"],
                value(format!("#{color:06X}")),
            );
            set(
                doc,
                &["appearance", "solid", "opacity"],
                value(decimal(parts[1])?),
            );
        }
        "material_strength_acrylic" | "material_strength_liquid_glass" | "material_strength_mica" => set(
            doc,
            &[
                "appearance",
                key.trim_start_matches("material_strength_"),
                "strength",
            ],
            value(raw.parse::<i64>().map_err(io)?),
        ),
        "desktop_double_click_hide" if ["0", "1"].contains(&raw) => {
            set(doc, &["desktop", "double_click_hide"], value(raw == "1"));
        }
        "show_panels_enabled" if ["0", "1"].contains(&raw) => {
            set(doc, &["show_panels", "enabled"], value(raw == "1"));
        }
        "search_enabled" if ["0", "1"].contains(&raw) => {
            set(doc, &["search", "enabled"], value(raw == "1"));
        }
        "show_panels_hotkey" => {
            let (key, bits) = raw
                .split_once(':')
                .ok_or_else(|| error("invalid shortcut"))?;
            set(
                doc,
                &["show_panels", "shortcut"],
                value(shortcut_label(key, bits)?),
            );
        }
        "peek" => {
            let fields: Vec<_> = raw.splitn(6, '\n').collect();
            let (enabled, key, bits, provider) = match fields.as_slice() {
                ["v3", enabled @ ("0" | "1"), key, bits, provider]
                | ["v2", enabled @ ("0" | "1"), key, bits, provider, _] => {
                    (*enabled, *key, *bits, *provider)
                }
                _ => return Err(error("invalid preview settings")),
            };
            set(doc, &["preview", "enabled"], value(enabled == "1"));
            set(
                doc,
                &["preview", "shortcut"],
                value(shortcut_label(key, bits)?),
            );
            set(
                doc,
                &["preview", "provider"],
                value(provider.to_ascii_lowercase()),
            );
        }
        _ => return Err(error(format!("invalid configuration value for {key}"))),
    }
    Ok(())
}

/// A scalar application setting. Paths use the named config.toml fields.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingValue {
    Boolean(bool),
    Number(f64),
    Text(String),
}
impl SettingValue {
    fn read(item: &Item) -> Option<Self> {
        if let Some(v) = item.as_bool() { Some(Self::Boolean(v)) }
        else if let Some(v) = item.as_str() { Some(Self::Text(v.to_owned())) }
        else { numeric_value(item).map(Self::Number) }
    }
    fn item(&self) -> Item {
        match self {
            Self::Boolean(v) => value(*v),
            Self::Number(v) => value(*v),
            Self::Text(v) => value(v.clone()),
        }
    }
}
fn settings(doc: &DocumentMut) -> BTreeMap<String, SettingValue> {
    fn visit(doc: &DocumentMut, table: &toml_edit::Table, prefix: &str, out: &mut BTreeMap<String, SettingValue>) {
        for (key, item) in table {
            let path = if prefix.is_empty() { key.to_owned() } else { format!("{prefix}.{key}") };
            if path == "config_version" { continue; }
            if let Some(table) = item.as_table() { visit(doc, table, &path, out); }
            else {
                let parts: Vec<_> = path.split('.').collect();
                let setting = SettingValue::read(get(doc, &parts).unwrap_or(item)).unwrap();
                out.insert(path, setting);
            }
        }
    }
    let defaults = &*DEFAULT_DOCUMENT;
    let mut result = BTreeMap::new();
    visit(doc, defaults.as_table(), "", &mut result);
    if get(doc, &["appearance", "solid", "color"]).is_none() {
        let dark = get(doc, &["appearance", "theme"]).and_then(Item::as_str) != Some("light");
        if let luciddesk_core::Backdrop::Solid { color, .. } = luciddesk_core::Backdrop::solid_default(dark) {
            result.insert("appearance.solid.color".into(), SettingValue::Text(format!("#{color:06X}")));
        }
    }
    result
}
// Both preview and commit validate the completed document through decode_config.
fn patch_settings<'a>(doc: &'a DocumentMut, updates: &BTreeMap<String, SettingValue>) -> Result<Cow<'a, DocumentMut>, StoreError> {
    let current = settings(doc);
    let mut next = Cow::Borrowed(doc);
    for (path, proposed) in updates {
        let old = current.get(path).ok_or_else(|| error(format!("unknown setting: {path}")))?;
        if std::mem::discriminant(old) != std::mem::discriminant(proposed) {
            return Err(error(format!("invalid setting type: {path}")));
        }
        if matches!(proposed, SettingValue::Number(v) if !v.is_finite()) {
            return Err(error(format!("non-finite setting: {path}")));
        }
        let parts: Vec<_> = path.split('.').collect();
        if old != proposed || (path == "appearance.solid.color" && get(doc, &parts).is_none()) {
            set(next.to_mut(), &parts, proposed.item());
        }
    }
    Ok(next)
}

// Only a real settings edit retires old keys. Opening, exporting and restoring
// a workspace must preserve its original configuration verbatim.
fn remove_obsolete_fields(doc: &mut DocumentMut) -> bool {
    // toml_edit removes attached comments with their key. Keep those notes as
    // standalone comments before the document's existing footer.
    let mut notes = String::new();
    let mut keep = |raw: Option<&toml_edit::RawString>| {
        if let Some(text) = raw.and_then(toml_edit::RawString::as_str)
            && text.contains('#')
        {
            notes.push_str(text.trim());
            notes.push('\n');
        }
    };
    let mut changed = false;
    for (section, keys) in [
        ("search", &["shortcut", "everything_path"][..]),
        ("preview", &["peek_path", "quicklook_path"]),
        ("plugins", &["disabled"]),
    ] {
        let Some(table) = doc.get_mut(section).and_then(Item::as_table_like_mut) else { continue };
        if table.is_empty() { continue; }
        for key in keys {
            let Some((name, Item::Value(value))) = table.get_key_value(key) else { continue };
            if value.is_array() || value.is_inline_table()
                || (section == "plugins" && !value.as_str().is_some_and(|s| s.trim().is_empty()))
            {
                continue;
            }
            keep(name.leaf_decor().prefix());
            keep(value.decor().suffix());
            table.remove(key);
            changed = true;
        }
        if table.is_empty()
            && let Some((key, item)) = doc.as_table_mut().remove_entry(section)
        {
            keep(key.leaf_decor().prefix());
            if let Some(table) = item.as_table() {
                keep(table.decor().prefix());
                keep(table.decor().suffix());
            } else if let Some(table) = item.as_inline_table() {
                keep(Some(table.trailing()));
                keep(table.decor().suffix());
            }
        }
    }
    if !notes.is_empty() {
        notes.push_str(doc.trailing().as_str().unwrap_or_default());
        doc.set_trailing(notes);
    }
    changed
}

pub(super) struct ConfigFile {
    pub path: PathBuf,
    pub source: String,
    pub doc: DocumentMut,
    pub values: BTreeMap<String, String>,
    classification: Arc<Classification>,
    pub changes: u64,
    pub pending_cleanup: bool,
}
impl ConfigFile {
    pub fn parse(path: PathBuf, source: String) -> Result<Self, StoreError> {
        let doc = source.parse::<DocumentMut>().map_err(io)?;
        let (values, classification) = decode_config(&doc, None)?;
        Ok(Self {
            path,
            source,
            doc,
            values,
            classification,
            changes: 0,
            pending_cleanup: false,
        })
    }
    pub fn check_disk(&self) -> Result<(), StoreError> {
        if std::fs::read_to_string(&self.path).map_err(io)? != self.source {
            return Err(error(
                "config.toml 已被外部修改，请先重新加载配置后再保存。",
            ));
        }
        Ok(())
    }
    pub fn save(&mut self, updates: &[(&str, String)]) -> Result<(), StoreError> {
        if updates.iter().all(|(k, v)| self.values.get(*k) == Some(v)) {
            return Ok(());
        }
        let mut doc = self.doc.clone();
        for (key, raw) in updates {
            if self.values.get(*key) != Some(raw) {
                update(&mut doc, key, raw)?;
            }
        }
        self.commit(doc)
    }
    fn commit(&mut self, mut doc: DocumentMut) -> Result<(), StoreError> {
        let (values, classification) = decode_config(&doc, Some(self))?;
        let mut source = doc.to_string();
        if source == self.source {
            return Ok(());
        }
        self.check_disk()?;
        if remove_obsolete_fields(&mut doc) {
            source = doc.to_string();
        }
        atomic_write(&self.path, &source)?;
        self.doc = doc;
        self.values = values;
        self.classification = classification;
        self.source = source;
        self.changes += 1;
        Ok(())
    }
}

pub(super) fn atomic_write(path: &Path, source: &str) -> Result<(), StoreError> {
    let mut file = tempfile::NamedTempFile::new_in(
        path.parent()
            .ok_or_else(|| error("missing config directory"))?,
    )
    .map_err(io)?;
    file.write_all(source.as_bytes()).map_err(io)?;
    file.as_file().sync_all().map_err(io)?;
    file.persist(path).map_err(io)?;
    Ok(())
}

impl WorkspaceStore {
    /// # Errors
    /// Returns an error if the configuration is invalid or the store cannot be read.
    pub fn graphics_preferences(&self) -> Result<GraphicsPreferences, StoreError> {
        let mode = self.preference("graphics_mode")?;
        Ok(GraphicsPreferences {
            mode: graphics_mode(mode.as_deref().unwrap_or("auto"))?,
            adapter: self.preference("graphics_adapter")?
                .filter(|id| id != "auto")
                .unwrap_or_default(),
        })
    }

    // Retire the replay marker before any later TOML write, outside workspace
    // transactions. A rollback of such a transaction must not revive the marker.
    pub(super) fn finish_config_restore(&self) -> Result<(), StoreError> {
        let Some(config) = &self.config else { return Ok(()) };
        let mut config = config.borrow_mut();
        if config.pending_cleanup {
            if self.connection.execute(
                "DELETE FROM metadata WHERE key='pending_config' AND value=?1",
                [&config.source],
            )? != 1 {
                return Err(error("pending configuration changed during restore"));
            }
            config.pending_cleanup = false;
        }
        Ok(())
    }

    /// Reads only the effective classification rules and their original text for conflict checks.
    /// # Errors
    /// Returns an error if the configuration is unavailable or the rules are malformed.
    pub fn classification(&self) -> Result<(String, Classification), StoreError> {
        Ok((self.classification_text()?, (*self.classification_rules()?).clone()))
    }

    /// The exact JSON used for optimistic conflict checks, without copying unrelated settings.
    /// # Errors
    /// Returns an error if the application configuration is unavailable.
    pub fn classification_text(&self) -> Result<String, StoreError> {
        let config = self.config.as_ref().ok_or_else(|| error("application configuration unavailable"))?;
        Ok(classification_text(&config.borrow().doc)?.to_owned())
    }

    /// The immutable, validated rules used by desktop audits. Never retain compiled regexes here.
    /// # Errors
    /// Returns an error if the application configuration is unavailable.
    pub fn classification_rules(&self) -> Result<Arc<Classification>, StoreError> {
        let config = self.config.as_ref().ok_or_else(|| error("application configuration unavailable"))?;
        Ok(Arc::clone(&config.borrow().classification))
    }

    /// Reads effective named settings without disk access. Unknown TOML fields are not exposed.
    /// # Errors
    /// Returns an error for stores without an attached application configuration.
    pub fn settings(&self) -> Result<BTreeMap<String, SettingValue>, StoreError> {
        let config = self.config.as_ref().ok_or_else(|| error("application configuration unavailable"))?;
        Ok(settings(&config.borrow().doc))
    }
    /// Validates a complete settings patch without persisting or changing active values.
    /// # Errors
    /// Rejects unknown fields, wrong types and invalid values.
    pub fn preview_settings(&self, updates: &BTreeMap<String, SettingValue>) -> Result<BTreeMap<String, SettingValue>, StoreError> {
        let config = self.config.as_ref().ok_or_else(|| error("application configuration unavailable"))?;
        let config = config.borrow();
        let next = patch_settings(&config.doc, updates)?;
        decode_config(&next, Some(&config))?;
        Ok(settings(&next))
    }
    /// Saves a validated patch with one atomic replacement and at most one notification.
    /// Same-value patches do not write. Callers must apply the resulting settings to live UI state.
    /// # Errors
    /// Rejects invalid patches, external edits and filesystem failures without changing the cache.
    pub fn save_settings(&self, updates: &BTreeMap<String, SettingValue>) -> Result<(), StoreError> {
        self.finish_config_restore()?;
        let previous = self.raw_change_count();
        {
            let config = self.config.as_ref().ok_or_else(|| error("application configuration unavailable"))?;
            let mut config = config.borrow_mut();
            if let Cow::Owned(next) = patch_settings(&config.doc, updates)? {
                config.commit(next)?;
            }
        }
        self.notify_change(previous);
        Ok(())
    }

    pub(super) fn attach_config(&mut self, path: &Path, new_workspace: bool) -> Result<(), StoreError> {
        if let Some(source) = self.preference("pending_config")? {
            ConfigFile::parse(path.to_owned(), source.clone())?;
            atomic_write(path, &source)?;
            self.connection
                .execute("DELETE FROM metadata WHERE key='pending_config'", [])?;
        }
        let config = match std::fs::read_to_string(path) {
            Ok(source) => ConfigFile::parse(path.to_owned(), source)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut defaults = DEFAULT_DOCUMENT.clone();
                if new_workspace {
                    let (material, _, _) = super::encode_backdrop(luciddesk_core::Backdrop::DEFAULT);
                    defaults["appearance"]["material"] = value(material);
                }
                defaults["appearance"]["solid"].as_table_mut().unwrap().remove("color");
                let config = ConfigFile::parse(path.to_owned(), defaults.to_string())?;
                // Never overwrite a file created by another process while creating the initial config.
                let mut file =
                    tempfile::NamedTempFile::new_in(path.parent().unwrap()).map_err(io)?;
                file.write_all(config.source.as_bytes()).map_err(io)?;
                file.as_file().sync_all().map_err(io)?;
                file.persist_noclobber(path).map_err(io)?;
                config
            }
            Err(e) => return Err(io(e)),
        };
        self.config = Some(RefCell::new(config));
        Ok(())
    }
    /// Reloads a valid externally edited configuration; failures preserve the active settings.
    /// # Errors
    /// Reports read errors, unsupported versions and invalid configuration fields.
    pub fn reload_config(&self) -> Result<(), StoreError> {
        self.finish_config_restore()?;
        let previous = self.raw_change_count();
        if let Some(config) = &self.config {
            let mut config = config.borrow_mut();
            let mut next = ConfigFile::parse(
                config.path.clone(),
                std::fs::read_to_string(&config.path).map_err(io)?,
            )?;
            next.changes = config.changes + 1;
            *config = next;
        }
        self.notify_change(previous);
        Ok(())
    }
    #[must_use]
    pub fn config_path(&self) -> Option<PathBuf> {
        self.config.as_ref().map(|c| c.borrow().path.clone())
    }
}
