//! Discover packaged Shell commands and start matching local servers. Only
//! registration metadata crosses threads. The menu STA binds the live commands.
use super::{SelectionItemKind, parse_guid, registry::Key};
use std::{
    collections::{HashMap, HashSet},
    hash::{Hash, Hasher},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
};
use windows::{
    Win32::System::Com::{CLSCTX_LOCAL_SERVER, CoGetClassObject},
    core::{GUID, IUnknown},
};

type Catalog = (Arc<[PackagedVerbGroup]>, Vec<PathBuf>);

pub(super) struct PackageScan(mpsc::Receiver<Catalog>);

pub(super) enum FactoryPrefetch {
    None,
    Matching(SelectionItemKind),
    Image(String),
}

impl PackageScan {
    pub(super) fn start(prefetch: FactoryPrefetch) -> Self {
        let (send, receive) = mpsc::sync_channel(1);
        let _ = std::thread::Builder::new()
            .name("menu-packages".into())
            .spawn(move || {
                let (packages, roots) = Self::discover();
                // Publish before touching COM. A cancelled query needs no prefetch.
                if send.send((Arc::clone(&packages), roots)).is_err() {
                    return;
                }
                let classes = match prefetch {
                    FactoryPrefetch::None => return,
                    FactoryPrefetch::Matching(kind) => compact_factories(&packages, &kind),
                    FactoryPrefetch::Image(ext) => image_factories(&packages, &ext),
                };
                request_factory_groups(&classes);
            });
        Self(receive)
    }

    fn discover() -> Catalog {
        (discover_packaged_groups(), enumerate_sync_roots())
    }

    pub(super) fn finish(self) -> Catalog {
        self.0.recv().unwrap_or_else(|_| Self::discover())
    }
}

#[derive(Clone, Debug)]
pub(super) struct PackagedVerbGroup {
    pub(super) package_full_name: String,
    pub(super) display_name: Option<String>,
    pub(super) logo_rel: Option<String>,
    pub(super) package_root: PathBuf,
    pub(super) external_location: Option<PathBuf>,
    pub(super) explorer_verbs: Vec<(GUID, Vec<String>)>,
    pub(super) cloud_verbs: Vec<GUID>,
}

struct ExtensionCache {
    fingerprint: u64,
    groups: Arc<[PackagedVerbGroup]>,
}

static EXTENSION_CACHE: Mutex<Option<ExtensionCache>> = Mutex::new(None);

// Start at most one matching local server per package in declaration order.
// Only the item kind crosses threads. Cloud-only and background entries are
// never candidates, and the menu STA still binds and checks each live verb.
fn compact_factories(packages: &[PackagedVerbGroup], kind: &SelectionItemKind) -> Vec<GUID> {
    let mut seen = HashSet::new();
    packages
        .iter()
        .filter_map(|pkg| {
            pkg.explorer_verbs.iter().find_map(|(id, types)| {
                types
                    .iter()
                    .any(|ty| kind.matches_item_type(ty))
                    .then_some(*id)
            })
        })
        .filter(|id| seen.insert(*id))
        .take(16)
        .collect()
}

// Only request factories for explicitly matched out-of-process image verbs.
// The caller still binds commands and queries their state on its original STA.
fn image_factories(packages: &[PackagedVerbGroup], extension: &str) -> Vec<GUID> {
    let mut seen = HashSet::new();
    packages
        .iter()
        .flat_map(|pkg| &pkg.explorer_verbs)
        .filter(|(id, types)| {
            types.iter().any(|ty| ty.eq_ignore_ascii_case(extension)) && seen.insert(*id)
        })
        .map(|(id, _)| *id)
        .take(8)
        .collect()
}

// The classic executable warm-up already exercises generic file handlers. One
// explicitly registered folder verb per remaining package is sufficient to
// start its local server. Do not activate background, cloud or file commands.
fn directory_factories(packages: &[PackagedVerbGroup]) -> Vec<GUID> {
    let mut seen = HashSet::new();
    packages
        .iter()
        .filter_map(|package| {
            let verbs = &package.explorer_verbs;
            if verbs.iter().flat_map(|(_, types)| types).any(|ty| {
                ty == "*"
                    || ty.eq_ignore_ascii_case("AllFilesystemObjects")
                    || ty.eq_ignore_ascii_case(".exe")
            }) {
                return None;
            }
            verbs.iter().find_map(|(id, types)| {
                types
                    .iter()
                    .any(|ty| {
                        ty.eq_ignore_ascii_case("Directory") || ty.eq_ignore_ascii_case("Folder")
                    })
                    .then_some(*id)
            })
        })
        .filter(|id| seen.insert(*id))
        .take(8)
        .collect()
}

/// Start only local class factories for the first real folder request on the
/// disposable host. The menu STA never waits for this speculative work and
/// never shares an interface or the selected path with the discovery thread.
pub(super) fn prewarm_classic_folder_handlers() {
    let _ = std::thread::Builder::new()
        .name("menu-folder".into())
        .spawn(|| {
            let groups = indexed_folder_packages()
                .map_or_else(discover_packaged_groups, read_packaged_groups);
            let classes = directory_factories(&groups);
            request_factory_groups(&classes);
        });
}

struct FactoryQueue<'a> {
    classes: &'a [GUID],
    next: AtomicUsize,
}

impl FactoryQueue<'_> {
    fn take(&self) -> Option<&GUID> {
        // The slice is immutable. Only the index needs to be unique.
        self.classes.get(self.next.fetch_add(1, Ordering::Relaxed))
    }

    fn drain(&self) {
        let Ok(_sta) = crate::ShellApartment::initialize_sta() else {
            return;
        };
        while let Some(id) = self.take() {
            // The factory is released on the same STA that acquired it.
            let _ = unsafe { CoGetClassObject::<IUnknown>(id, CLSCTX_LOCAL_SERVER, None) };
        }
    }
}

// The discovery thread and at most one helper share the work. A slow
// server or a failed helper start cannot hold up the rest of its batch.
fn request_factory_groups(classes: &[GUID]) {
    if classes.is_empty() {
        return;
    }
    let queue = FactoryQueue {
        classes,
        next: AtomicUsize::new(0),
    };
    if classes.len() == 1 {
        return queue.drain();
    }
    std::thread::scope(|scope| {
        let helper = std::thread::Builder::new()
            .name("menu-factory".into())
            .spawn_scoped(scope, || queue.drain());
        queue.drain();
        if let Ok(job) = helper {
            let _ = job.join();
        }
    });
}

pub(super) fn discover_packaged_groups() -> Arc<[PackagedVerbGroup]> {
    let packages = enumerate_installed_packages();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    packages.hash(&mut hasher);
    let fingerprint = hasher.finish();

    if let Ok(guard) = EXTENSION_CACHE.lock()
        && let Some(cache) = guard.as_ref()
        && cache.fingerprint == fingerprint
    {
        return Arc::clone(&cache.groups);
    }

    let groups = read_packaged_groups(packages);
    if let Ok(mut guard) = EXTENSION_CACHE.lock() {
        *guard = Some(ExtensionCache {
            fingerprint,
            groups: Arc::clone(&groups),
        });
    }
    groups
}

type PackageLocation = (String, PathBuf, Option<PathBuf>);

// This index is only a hint for speculative class-factory requests. The
// system menu always enumerates its own verbs. If the index is unavailable
// or changes while we read it, use the existing discovery path.
fn indexed_folder_packages() -> Option<Vec<PackageLocation>> {
    let cache =
        Key::machine(r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModel\StateRepository\Cache")?;
    let index =
        cache.subkey(r"ApplicationExtension\Index\Category\windows.fileExplorerContextMenus")?;
    let mut seen = HashSet::new();
    let mut packages = Vec::new();
    for key in index.subkeys() {
        let id = u32::from_str_radix(&key, 16).ok()?;
        let extension = cache.subkey(&format!(r"ApplicationExtension\Data\{id:x}"))?;
        let id = extension.dword("Application")?;
        let app = cache.subkey(&format!(r"Application\Data\{id:x}"))?;
        let id = app.dword("Package")?;
        if !seen.insert(id) {
            continue;
        }
        let package = cache.subkey(&format!(r"Package\Data\{id:x}"))?;
        let name = package.string("PackageFullName")?;
        let root = PathBuf::from(package.string("InstalledLocation")?);
        if name.is_empty() || !root.is_absolute() {
            return None;
        }
        // Activation needs only the registered class and its manifest.
        packages.push((name, root, None));
    }
    Some(packages)
}

// Keep partial folder discovery out of the compact menu's complete cache.
fn read_packaged_groups(packages: Vec<PackageLocation>) -> Arc<[PackagedVerbGroup]> {
    let mut groups = Vec::new();
    for package in packages {
        let Ok(xml) = std::fs::read_to_string(package.1.join("AppxManifest.xml")) else {
            continue;
        };
        // Most installed packages have no menu declarations.
        if !xml.contains("ContextMenus") {
            continue;
        }
        let Some(mut group) = parse_manifest(package, &xml) else {
            continue;
        };
        // One class often handles many extensions. Query it once per package.
        let mut registrations = HashMap::new();
        let mut registered = |id: &GUID| {
            *registrations
                .entry(*id)
                .or_insert_with(|| is_clsid_registered(&group.package_full_name, id))
        };
        group.explorer_verbs.retain(|(id, _)| registered(id));
        group.cloud_verbs.retain(registered);
        if !group.explorer_verbs.is_empty() || !group.cloud_verbs.is_empty() {
            groups.push(group);
        }
    }
    groups.sort_by_cached_key(|pkg| {
        (
            package_sort_key(pkg),
            pkg.package_full_name.to_ascii_lowercase(),
        )
    });
    groups.into()
}

/// Sort key matching Windows 11 `LoadAppGroupMenu` ordering: prefer the package's resolved
/// `DisplayName`; when absent (e.g. unresolved `ms-resource:`), strip any vendor prefix from
/// the package name (`Microsoft.WindowsNotepad_...` -> `windowsnotepad`).
fn package_sort_key(pkg: &PackagedVerbGroup) -> String {
    if let Some(name) = &pkg.display_name {
        return name.to_ascii_lowercase();
    }
    let base = pkg.package_full_name.split('_').next().unwrap_or_default();
    base.rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// Stream AppxManifest.xml once. Match local names because schema prefixes vary.
fn parse_manifest(
    (package_full_name, package_root, external_location): PackageLocation,
    xml: &str,
) -> Option<PackagedVerbGroup> {
    use quick_xml::{
        Reader,
        events::{BytesStart, Event},
    };

    fn attr(tag: &BytesStart<'_>, name: &str) -> Option<String> {
        let attr = tag
            .attributes()
            .flatten()
            .find(|a| a.key.as_ref().eq_ignore_ascii_case(name))?;
        Some(attr.value.into_owned())
    }
    fn resolved(value: &str) -> bool {
        const RESOURCE: &str = "ms-resource:";
        !value.is_empty()
            && !value
                .get(..RESOURCE.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(RESOURCE))
    }

    let mut reader = Reader::from_str(xml);
    reader.config_mut().expand_empty_elements = true;
    let mut properties = false;
    let mut explorer = false;
    let mut cloud = false;
    let mut item_type = None;
    let mut display_name = None;
    let mut fallback = None;
    let mut logo_rel = None;
    let mut explorer_verbs: Vec<(GUID, Vec<String>)> = Vec::new();
    let mut cloud_verbs = Vec::new();
    let mut indices = HashMap::new();
    loop {
        let event = reader.read_event().ok()?;
        let (name, start) = match &event {
            Event::Start(tag) => (tag.local_name(), Some(tag)),
            Event::End(tag) => (tag.local_name(), None),
            Event::Eof if properties || explorer || cloud => return None,
            Event::Eof => break,
            _ => continue,
        };
        let name = name.as_ref();
        if name.eq_ignore_ascii_case("Properties") {
            properties = start.is_some();
        } else if name.eq_ignore_ascii_case("FileExplorerContextMenus") {
            explorer = start.is_some();
            continue;
        } else if name.eq_ignore_ascii_case("CloudFilesContextMenus") {
            cloud = start.is_some();
            continue;
        } else if explorer && name.eq_ignore_ascii_case("ItemType") {
            item_type = start.and_then(|tag| attr(tag, "Type"));
            continue;
        }
        let Some(tag) = start else { continue };
        if properties
            && (name.eq_ignore_ascii_case("DisplayName") || name.eq_ignore_ascii_case("Logo"))
        {
            let text = reader.read_text(tag.name()).ok()?;
            let text = text.trim();
            let value = (!text.is_empty()).then(|| text.to_owned());
            if name.eq_ignore_ascii_case("Logo") {
                logo_rel = value;
            } else {
                display_name = value;
            }
        }
        if display_name.is_none() && fallback.is_none() {
            fallback = attr(tag, "DisplayName")
                .map(|v| v.trim().to_owned())
                .filter(|v| resolved(v));
        }
        if !cloud && item_type.is_none() {
            continue;
        }
        let Some(id) = attr(tag, "Clsid").as_deref().and_then(parse_guid) else {
            continue;
        };
        if cloud && !cloud_verbs.contains(&id) {
            cloud_verbs.push(id);
        }
        if let Some(ty) = &item_type {
            // Preserve the first declaration of each handler and item type.
            let index = indices.entry(id).or_insert_with(|| {
                explorer_verbs.push((id, Vec::new()));
                explorer_verbs.len() - 1
            });
            let types = &mut explorer_verbs[*index].1;
            if !types.iter().any(|s| s.eq_ignore_ascii_case(ty)) {
                types.push(ty.clone());
            }
        }
    }
    // An unresolved package name must not be replaced by a helper app's label.
    let display_name = display_name.or(fallback).filter(|s| resolved(s));
    Some(PackagedVerbGroup {
        package_full_name,
        display_name,
        logo_rel,
        package_root,
        external_location,
        explorer_verbs,
        cloud_verbs,
    })
}

fn enumerate_external_locations() -> HashMap<u32, PathBuf> {
    let mut map = HashMap::new();
    let Some(root) = Key::machine(
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModel\StateRepository\Cache\PackageExternalLocation\Data",
    ) else {
        return map;
    };
    for sub in root.subkeys() {
        if let Some(sk) = root.subkey(&sub)
            && let Some(pkg_id) = sk.dword("Package")
            && let Some(path) = sk.string("Path")
            && !path.is_empty()
        {
            map.insert(pkg_id, PathBuf::from(path));
        }
    }
    map
}

fn enumerate_sync_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let Some(mgr) =
        Key::machine(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager")
    else {
        return roots;
    };
    for provider in mgr.subkeys() {
        let user_roots = format!("{provider}\\UserSyncRoots");
        if let Some(sk) = mgr.subkey(&user_roots) {
            for val in sk.string_values() {
                let p = PathBuf::from(val);
                if !roots.contains(&p) {
                    roots.push(p);
                }
            }
        }
    }
    roots
}

fn enumerate_installed_packages() -> Vec<PackageLocation> {
    let external_locations = enumerate_external_locations();
    let mut seen: HashMap<String, (PathBuf, Option<PathBuf>)> = HashMap::new();

    // Primary: StateRepository Package Cache (includes BOTH full MSIX and Sparse packages
    // such as VS Code, PowerToys, Bandizip, OneDrive, Notepad, Terminal, NanaZip, Paint, etc.)
    if let Some(root) = Key::machine(
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModel\StateRepository\Cache\Package\Data",
    ) {
        for sub in root.subkeys() {
            if let Some(sk) = root.subkey(&sub)
                && let Some(full_name) = sk.string("PackageFullName")
                && let Some(location) = sk.string("InstalledLocation")
                && !location.is_empty()
            {
                let ext = u32::from_str_radix(&sub, 16)
                    .ok()
                    .and_then(|id| external_locations.get(&id).cloned());
                seen.entry(full_name)
                    .or_insert_with(|| (PathBuf::from(location), ext));
            }
        }
    }

    // Secondary: Per-user AppModel Repository (merges any user-only registrations)
    if let Some(root) = Key::user(
        r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages",
    ) {
        for pkg_name in root.subkeys() {
            if let Some(sk) = root.subkey(&pkg_name)
                && let Some(location) = sk.string("PackageRootFolder")
                && !location.is_empty()
            {
                seen.entry(pkg_name)
                    .or_insert_with(|| (PathBuf::from(location), None));
            }
        }
    }

    let mut list: Vec<_> = seen
        .into_iter()
        .map(|(name, (root, ext))| (name, root, ext))
        .collect();
    list.sort_by(|a, b| a.0.cmp(&b.0));
    list
}

fn is_clsid_registered(package_full_name: &str, clsid: &GUID) -> bool {
    let braced = format!("{{{clsid:?}}}");
    let pkg_class = format!("PackagedCom\\Package\\{package_full_name}\\Class\\{braced}");
    if Key::classes(&pkg_class).is_some() {
        return true;
    }
    let class_index = format!("PackagedCom\\ClassIndex\\{braced}");
    if Key::classes(&class_index).is_some() {
        return true;
    }
    let classic = format!("CLSID\\{braced}");
    Key::classes(&classic).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(xml: &str) -> Option<PackagedVerbGroup> {
        parse_manifest(("Acme.Tools_1".into(), PathBuf::new(), None), xml)
    }

    #[test]
    fn one_worker_can_finish_all_remaining_factories_while_the_other_is_busy() {
        let classes = [1, 2, 3, 4, 5, 6].map(GUID::from_u128);
        let queue = FactoryQueue {
            classes: &classes,
            next: AtomicUsize::new(0),
        };
        let busy = queue.take();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for expected in &classes[1..] {
                    assert_eq!(queue.take(), Some(expected));
                }
                assert_eq!(queue.take(), None);
            });
        });
        assert_eq!(busy, Some(&classes[0]));
        assert_eq!(queue.take(), None);
    }

    #[test]
    fn compact_factories_match_generic_and_specific_verbs_once_per_package() {
        let group = |verbs: &[(u128, &str)]| PackagedVerbGroup {
            explorer_verbs: verbs
                .iter()
                .map(|(id, ty)| (GUID::from_u128(*id), vec![(*ty).to_owned()]))
                .collect(),
            cloud_verbs: vec![GUID::from_u128(99)],
            ..parse("<Package/>").unwrap()
        };
        let packages = [
            group(&[(1, "*"), (2, "Directory")]),
            group(&[(3, "AllFilesystemObjects"), (4, "Folder")]),
            group(&[(5, ".TXT")]),
            group(&[(3, "*")]),
            group(&[(6, r"Directory\Background")]),
        ];
        assert_eq!(
            compact_factories(&packages, &SelectionItemKind::Folder),
            [2, 3].map(GUID::from_u128)
        );
        assert_eq!(
            compact_factories(&packages, &SelectionItemKind::File(Some(".txt".into()))),
            [1, 3, 5].map(GUID::from_u128)
        );
        let many = (1..=20).map(|id| group(&[(id, "*")])).collect::<Vec<_>>();
        assert_eq!(
            compact_factories(&many, &SelectionItemKind::File(None)).len(),
            16
        );
    }

    #[test]
    fn manifest_groups_handlers_in_declaration_order_and_keeps_types_scoped() {
        let xml = r#"<Package xmlns:a="urn:menu">
            <Properties><DisplayName>ms-resource:Name</DisplayName><Logo> logo.png </Logo></Properties>
            <Application DisplayName="Helper">
                <a:FileExplorerContextMenus>
                    <!-- <a:ItemType Type="*"><a:Verb Clsid="FEEDFACE-1111-2222-3333-000000000000"/></a:ItemType> -->
                    <a:ItemType Type="Directory">
                        <a:Verb Clsid="{11111111-AAAA-BBBB-CCCC-000000000000}"/>
                        <a:Verb Clsid='00000000-0000-0000-0000-000000000002'/>
                    </a:ItemType>
                    <a:ItemType Type="directory"><a:Verb Clsid="11111111-aaaa-bbbb-cccc-000000000000"/></a:ItemType>
                    <a:ItemType Type=".txt"><a:Verb Clsid="11111111-AAAA-BBBB-CCCC-000000000000"/></a:ItemType>
                    <a:Verb Clsid="22222222-0000-0000-0000-000000000000"/>
                </a:FileExplorerContextMenus>
                <a:CloudFilesContextMenus>
                    <a:Verb Clsid="invalid"/>
                    <a:Verb Clsid="00000000-0000-0000-0000-000000000002"/>
                    <a:Verb Clsid="00000000-0000-0000-0000-000000000002"/>
                </a:CloudFilesContextMenus>
            </Application>
        </Package>"#;
        let group = parse(xml).unwrap();
        assert_eq!(group.display_name, None);
        assert_eq!(group.logo_rel.as_deref(), Some("logo.png"));
        let first = GUID::from_u128(0x11111111_aaaa_bbbb_cccc_000000000000);
        let second = GUID::from_u128(2);
        assert_eq!(
            group.explorer_verbs,
            [
                (first, vec!["Directory".to_owned(), ".txt".to_owned()]),
                (second, vec!["Directory".to_owned()])
            ]
        );
        assert_eq!(group.cloud_verbs, [second]);
    }

    #[test]
    fn manifest_uses_a_fallback_name_only_if_the_package_name_is_missing() {
        let group = parse(r#"<Package><App DisplayName=" 工具 "/></Package>"#).unwrap();
        assert_eq!(group.display_name.as_deref(), Some("工具"));
        let group = parse(r#"<Package><Properties><DisplayName>主程序</DisplayName></Properties><App DisplayName="Tool"/></Package>"#).unwrap();
        assert_eq!(group.display_name.as_deref(), Some("主程序"));
        assert!(parse("<Package><FileExplorerContextMenus></Package>").is_none());
        assert!(parse("<Package><CloudFilesContextMenus>").is_none());
    }
}
