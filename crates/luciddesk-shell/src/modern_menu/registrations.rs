//! Identify Explorer commands and their traditional providers by registration.
use super::{SelectionItemKind, parse_guid, registry::Key};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use windows::core::GUID;

/// Unpackaged `IExplorerCommand` registrations use the key name as the verb.
/// Shell remains responsible for visibility, `AppliesTo`, state and invocation.
#[derive(Default)]
pub(crate) struct ExplorerVerbs {
    named: HashMap<String, GUID>,
    classes: BTreeSet<String>,
}

impl ExplorerVerbs {
    pub(crate) fn for_items(items: &[crate::ShellIdentity]) -> Self {
        let kinds = items
            .iter()
            .map(SelectionItemKind::from_identity)
            .collect::<Vec<_>>();
        Self::for_kinds(&kinds)
    }

    pub(crate) fn background() -> Self {
        let mut verbs = Self::default();
        verbs.add_class(r"Directory\Background");
        verbs
    }

    pub(super) fn for_kinds(kinds: &[SelectionItemKind]) -> Self {
        let mut verbs = Self::default();
        let mut classes = BTreeSet::new();
        for kind in kinds {
            match kind {
                SelectionItemKind::Namespace => continue,
                SelectionItemKind::Folder => classes.extend(["Directory", "Folder"]),
                SelectionItemKind::Drive => classes.extend(["Drive", "Folder"]),
                SelectionItemKind::File(ext) | SelectionItemKind::UnknownPath(ext) => {
                    classes.insert("*");
                    if let Some(ext) = ext {
                        classes.insert(ext.as_str());
                    }
                }
            }
            classes.insert("AllFilesystemObjects");
        }
        for class in classes {
            verbs.add_class(class);
            if class.starts_with('.') {
                verbs.add_class(&format!(r"SystemFileAssociations\{class}"));
                let ext = Key::classes(class);
                let choice = Key::user(&format!(
                    r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{class}\UserChoice"
                ));
                if let Some(prog_id) = choice
                    .and_then(|key| key.string("ProgId"))
                    .or_else(|| ext.as_ref().and_then(|k| k.string("")))
                {
                    verbs.add_class(&prog_id);
                }
                if let Some(kind) = ext.and_then(|k| k.string("PerceivedType")) {
                    verbs.add_class(&format!(r"SystemFileAssociations\{kind}"));
                }
            }
        }
        verbs
    }

    fn add_class(&mut self, class: &str) {
        if !self.classes.insert(class.to_owned()) {
            return;
        }
        let Some(shell) = Key::classes(&format!(r"{class}\shell")) else {
            return;
        };
        for name in shell.subkeys() {
            if !basic_verb(&name)
                && let Some(key) = shell.subkey(&name)
                && let Some(handler) = key.string("ExplorerCommandHandler")
                && let Some(id) = parse_guid(&handler)
            {
                self.named.insert(name.to_ascii_lowercase(), id);
            }
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.named.is_empty()
    }

    pub(super) fn handler(&self, verb: &str) -> Option<GUID> {
        self.named.get(&verb.to_ascii_lowercase()).copied()
    }

    pub(crate) fn is_extension(&self, verb: &str) -> bool {
        self.matches(verb, |id| {
            Key::classes(&format!(r"PackagedCom\ClassIndex\{{{id:?}}}")).is_some()
        })
    }

    // Packaged Shell commands expose the class ID as their canonical verb,
    // including on the parent of a lazy cascade. Do not hide arbitrary GUIDs.
    fn matches(&self, verb: &str, registered: impl FnOnce(GUID) -> bool) -> bool {
        self.handler(verb).is_some() || parse_guid(verb).is_some_and(registered)
    }

    // Only look up servers when two live commands might overlap. Don't load a
    // second copy of a handler or query it again with the user's selection.
    pub(crate) fn classic_providers(&self) -> ClassicProviders<'_> {
        let mut ids = HashSet::new();
        for class in &self.classes {
            let Some(root) = Key::classes(&format!(r"{class}\shellex\ContextMenuHandlers")) else {
                continue;
            };
            for name in root.subkeys() {
                let id = parse_guid(&name).or_else(|| parse_guid(&root.subkey(&name)?.string("")?));
                if let Some(id) = id {
                    ids.insert(id);
                }
            }
        }
        ClassicProviders {
            verbs: self,
            servers: ids.into_iter().filter_map(inproc_server).collect(),
        }
    }
}

pub(crate) struct ClassicProviders<'a> {
    verbs: &'a ExplorerVerbs,
    servers: Vec<PathBuf>,
}

impl ClassicProviders<'_> {
    pub(crate) fn overlaps(&self, modern: &str, classic: Option<&str>) -> bool {
        let Some(server) = self.modern_server(modern) else {
            return false;
        };
        // Static association verbs can coexist with an app's packaged command.
        if let Some(verb) = classic {
            if verb.contains('\\') || basic_verb(verb) {
                return false;
            }
            let mut has_command = false;
            for class in &self.verbs.classes {
                let path = format!(r"{class}\shell\{verb}\command");
                if let Some(command) = Key::classes(&path).and_then(|key| key.string("")) {
                    has_command = true;
                    let executable = command
                        .strip_prefix('"')
                        .and_then(|s| s.split_once('"').map(|(exe, _)| exe))
                        .or_else(|| command.split_whitespace().next());
                    if executable.is_some_and(|exe| related_paths(&server, Path::new(exe))) {
                        return true;
                    }
                }
            }
            if has_command {
                return false;
            }
        }
        self.servers.iter().any(|dll| related_paths(&server, dll))
    }

    fn modern_server(&self, verb: &str) -> Option<PathBuf> {
        let id = self.verbs.handler(verb).or_else(|| parse_guid(verb))?;
        let class = format!("{{{id:?}}}");
        if let Some(index) = Key::classes(&format!(r"PackagedCom\ClassIndex\{class}")) {
            for package in index.subkeys() {
                let registration = format!(r"PackagedCom\Package\{package}\Class\{class}");
                let Some(dll) = Key::classes(&registration).and_then(|k| k.string("DllPath"))
                else {
                    continue;
                };
                if Path::new(&dll).is_absolute() {
                    return Some(PathBuf::from(dll));
                }
                let path = format!(
                    r"Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages\{package}"
                );
                if let Some(root) = Key::classes(&path).and_then(|k| k.string("PackageRootFolder"))
                {
                    return Some(Path::new(&root).join(dll));
                }
            }
        }
        inproc_server(id)
    }
}

fn inproc_server(id: GUID) -> Option<PathBuf> {
    let dll = Key::classes(&format!(r"CLSID\{{{id:?}}}\InprocServer32"))?.string("")?;
    Some(PathBuf::from(dll.trim_matches('"')))
}

// Sparse packages often put their DLL in a direct child of the install
// directory. Never use shared ancestors or string prefixes as a match.
fn related_paths(modern: &Path, classic: &Path) -> bool {
    if !modern.is_absolute() || !classic.is_absolute() {
        return false;
    }
    let (Some(a), Some(b)) = (modern.parent(), classic.parent()) else {
        return false;
    };
    let same = |left: &Path, right: &Path| left.as_os_str().eq_ignore_ascii_case(right.as_os_str());
    if same(modern, classic) {
        return true;
    }
    let shared = if same(a, b) || b.parent().is_some_and(|p| same(p, a)) {
        a
    } else if a.parent().is_some_and(|p| same(p, b)) {
        b
    } else {
        return false;
    };
    // A drive root or a common install/system directory can't identify an app.
    shared.file_name().is_some_and(|name| {
        ![
            "Program Files",
            "Program Files (x86)",
            "Common Files",
            "Windows",
            "WindowsApps",
            "System32",
            "SysWOW64",
            "Programs",
            "AppData",
            "Local",
            "Roaming",
        ]
        .iter()
        .any(|dir| name.eq_ignore_ascii_case(std::ffi::OsStr::new(dir)))
    })
}

// File associations can implement even the default action with an Explorer
// command. Keep primary operations on both menus regardless of implementation.
fn basic_verb(verb: &str) -> bool {
    matches!(
        verb.to_ascii_lowercase().as_str(),
        "open"
            | "openas"
            | "explore"
            | "runas"
            | "edit"
            | "print"
            | "properties"
            | "cut"
            | "copy"
            | "paste"
            | "delete"
            | "rename"
            | "link"
            | "copyaspath"
            | "windows.share"
            | "windows.modernshare"
            | "extract"
            | "new"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_paths_require_the_same_install_tree() {
        let traditional = Path::new(r"C:\Apps\Archive\legacy.dll");
        for path in [
            r"c:\apps\archive\modern.dll",
            r"C:\Apps\Archive\data\shell.dll",
        ] {
            assert!(related_paths(Path::new(path), traditional));
        }
        for path in [
            r"C:\Apps\ArchivePlus\modern.dll",
            r"C:\Apps\Other\shell.dll",
            "legacy.dll",
        ] {
            assert!(!related_paths(Path::new(path), traditional));
        }
        assert!(!related_paths(
            Path::new(r"C:\Windows\System32\a.dll"),
            Path::new(r"C:\Windows\System32\b.dll")
        ));
    }

    #[test]
    fn only_registered_class_ids_and_named_handlers_are_extensions() {
        let id = GUID::from_u128(0x76543210_1111_2222_3333_0123456789ab);
        let verbs = ExplorerVerbs {
            named: HashMap::from([("sample.command".into(), id)]),
            ..Default::default()
        };
        let canonical = format!("{{{id:?}}}");
        assert!(verbs.matches(&canonical, |candidate| candidate == id));
        assert!(verbs.matches(&canonical.to_lowercase(), |candidate| candidate == id));
        assert!(!verbs.matches(&canonical, |_| false));
        assert!(verbs.matches("Sample.Command", |_| false));
        for verb in [
            "",
            "openas",
            "other.command",
            "{not-a-class}",
            "sample.command.more",
        ] {
            assert!(!verbs.matches(verb, |_| true), "{verb}");
        }
    }

    #[test]
    fn primary_operations_stay_shared() {
        for verb in [
            "OPEN",
            "rename",
            "Copy",
            "properties",
            "Windows.Share",
            "New",
        ] {
            assert!(basic_verb(verb));
        }
        assert!(!basic_verb("vendor.copy"));
    }
}
