//! Descriptive metadata for the online v1 catalog. Authorization stays in the app.
use crate::{Arguments, COMMANDS, arguments};
use serde::Serialize;
use std::collections::BTreeMap;

// Preserve v1 order for capabilities and help. Every operation must declare
// its effect, including folder operations that only change the live view.
const OPERATION_SCOPES: &[(&str, &str)] = &[
    ("pane.sort", "desktop"),
    ("pane.create", "desktop"),
    ("pane.update", "desktop"),
    ("pane.remove", "desktop"),
    ("pane.geometry", "desktop"),
    ("pane.fit", "desktop"),
    ("pane.snap", "desktop"),
    ("pane.arrange", "desktop"),
    ("item.assign", "desktop"),
    ("item.release", "desktop"),
    ("item.reorder", "desktop"),
    ("item.position", "desktop"),
    ("settings.update", "settings"),
    ("tab.merge", "desktop"),
    ("tab.select", "desktop"),
    ("tab.reorder", "desktop"),
    ("tab.detach", "desktop"),
    ("folder.create", "desktop"),
    ("folder.update", "desktop"),
    ("folder.navigate", "runtime"),
    ("folder.fit", "desktop"),
    ("folder.refresh", "runtime"),
    ("folder.back", "runtime"),
    ("folder.home", "runtime"),
    ("search.query", "runtime"),
    ("search.refresh", "runtime"),
    ("search.more", "runtime"),
    ("startup.set", "startup"),
    ("backup.create", "backup"),
    ("backup.export", "backup"),
    ("backup.restore", "restore"),
];

/// The v1 operation names in discovery order.
pub const OPERATIONS: &[&str] = &{
    let mut names = [""; OPERATION_SCOPES.len()];
    let mut i = 0;
    while i < names.len() {
        names[i] = OPERATION_SCOPES[i].0;
        i += 1;
    }
    names
};

#[derive(Clone, Copy, Debug, Serialize)]
pub struct CommandInfo {
    pub category: &'static str,
    pub effect_scope: &'static str,
}

/// Accept both a resource group and a dotted command name.
#[must_use]
pub fn category(topic: &str) -> Option<&'static str> {
    match topic.split('.').next()? {
        "pane" | "item" | "tab" | "folder" | "organize" => Some("desktop"),
        "settings" | "font" | "backup" | "startup" | "search" => Some("extension"),
        "status" | "capabilities" | "workspace" | "monitor" | "plan" | "request" => {
            Some("protocol")
        }
        _ => None,
    }
}

/// The potential effect of a leaf command without a dry run.
/// For plan.apply the reviewed operations determine the actual scope.
#[must_use]
pub fn command_info(name: &str) -> Option<CommandInfo> {
    let effect_scope = match arguments(name) {
        Some(Arguments::Preview) => "preview",
        Some(Arguments::Apply) => "plan",
        Some(_) => "read",
        None => OPERATION_SCOPES.iter().find(|(op, _)| *op == name)?.1,
    };
    Some(CommandInfo {
        category: category(name)?,
        effect_scope,
    })
}

pub fn online_commands() -> impl Iterator<Item = &'static str> {
    COMMANDS.iter().chain(OPERATIONS).copied()
}

/// # Panics
/// A registered command missing its discovery metadata is a programming error.
#[must_use]
pub fn online_catalog() -> BTreeMap<&'static str, CommandInfo> {
    online_commands()
        .map(|name| {
            (
                name,
                command_info(name).expect("registered command metadata"),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_describes_registered_online_leaves_only() {
        let catalog = online_catalog();
        assert_eq!(catalog.len(), COMMANDS.len() + OPERATIONS.len());
        for &name in COMMANDS {
            let expected = match name {
                "plan.preview" => "preview",
                "plan.apply" => "plan",
                _ => "read",
            };
            assert_eq!(catalog[name].effect_scope, expected, "{name}");
        }
        for &name in OPERATIONS {
            assert_ne!(catalog[name].effect_scope, "read", "{name}");
        }
        for name in ["skill.install", "schema", "pane", "pane.unknown"] {
            assert!(command_info(name).is_none());
        }
        assert_eq!(catalog["organize.preview"].category, "desktop");
        assert_eq!(catalog["folder.navigate"].effect_scope, "runtime");
        assert_eq!(catalog["folder.update"].effect_scope, "desktop");
        assert_eq!(catalog["startup.set"].effect_scope, "startup");
        assert_eq!(catalog["backup.export"].effect_scope, "backup");
        assert_eq!(catalog["backup.restore"].effect_scope, "restore");
    }
}
