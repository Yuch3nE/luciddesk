//! Discover packaged Shell commands and start matching local servers. Only
//! registration metadata crosses threads. The menu STA binds the live commands.
use super::{format_guid_braced, parse_guid, registry::Key};
use std::{
    collections::{HashMap, HashSet},
    ffi::c_void,
    hash::{Hash, Hasher},
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
};
use windows::{
    Win32::System::Com::CLSCTX_LOCAL_SERVER,
    core::{GUID, HRESULT, Interface},
};

type Catalog = (Arc<[PackagedVerbGroup]>, Vec<PathBuf>);

pub(super) struct PackageScan(mpsc::Receiver<Catalog>);

impl PackageScan {
    pub(super) fn start(folder: bool, image: Option<String>) -> Self {
        let (send, receive) = mpsc::sync_channel(1);
        let _ = std::thread::Builder::new()
            .name("menu-packages".into())
            .spawn(move || {
                let (packages, roots) = Self::discover();
                let classes = if folder {
                    directory_factories(&packages)
                } else {
                    image
                        .as_deref()
                        .map_or_else(Vec::new, |ext| image_factories(&packages, ext))
                };
                // Publish before touching COM. A cancelled query needs no prefetch.
                if send.send((packages, roots)).is_err() {
                    return;
                }
                if folder {
                    request_factory_groups(&classes);
                } else if classes.len() >= 2 {
                    prime_image_factories(&classes);
                }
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

// The executable warm-up already exercises generic file handlers. One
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

fn request_factories(classes: &[GUID]) {
    windows_core::link!("ole32.dll" "system" fn CoGetClassObject(
        clsid: *const GUID, context: u32, server: *mut c_void, iid: *const GUID,
        factory: *mut *mut c_void,
    ) -> HRESULT);
    let Ok(_sta) = crate::ShellApartment::initialize_sta() else {
        return;
    };
    for id in classes {
        let mut ptr = std::ptr::null_mut();
        // SAFETY: No remote server info is supplied. A successful call transfers
        // one IUnknown reference, released here before the apartment goes away.
        unsafe {
            let result = CoGetClassObject(
                std::ptr::from_ref(id),
                CLSCTX_LOCAL_SERVER.0,
                std::ptr::null_mut(),
                std::ptr::from_ref(&windows_core::IUnknown::IID),
                &raw mut ptr,
            );
            if result.is_ok() && !ptr.is_null() {
                drop(windows_core::IUnknown::from_raw(ptr));
            }
        }
    }
}

fn prime_image_factories(classes: &[GUID]) {
    // Spend at most one extra short-lived worker on the first image menu.
    static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if STARTED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    request_factory_groups(classes);
}

// At most two short-lived STAs. Joining here never blocks the menu STA.
fn request_factory_groups(classes: &[GUID]) {
    if classes.len() < 2 {
        if !classes.is_empty() {
            request_factories(classes);
        }
        return;
    }
    std::thread::scope(|scope| {
        let (a, b) = classes.split_at(classes.len() / 2);
        let other = std::thread::Builder::new()
            .name("menu-factory".into())
            .spawn_scoped(scope, || request_factories(a));
        request_factories(b);
        if let Ok(job) = other {
            let _ = job.join();
        }
    });
}

pub(super) fn discover_packaged_groups() -> Arc<[PackagedVerbGroup]> {
    let packages = enumerate_installed_packages();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for (name, root, ext) in &packages {
        name.hash(&mut hasher);
        root.hash(&mut hasher);
        ext.hash(&mut hasher);
    }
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
    for (pkg_name, root, external_location) in packages {
        let manifest_path = root.join("AppxManifest.xml");
        let Ok(xml) = std::fs::read_to_string(&manifest_path) else {
            continue;
        };
        let has_explorer =
            xml.contains("FileExplorerContextMenus") || xml.contains("fileExplorerContextMenus");
        let has_cloud =
            xml.contains("CloudFilesContextMenus") || xml.contains("cloudFilesContextMenus");
        if !has_explorer && !has_cloud {
            continue;
        }

        let cleaned_xml = strip_xml_comments(&xml);
        let explorer_parsed = if has_explorer {
            parse_file_explorer_context_menus(&cleaned_xml)
        } else {
            Vec::new()
        };
        let mut by_clsid: HashMap<GUID, Vec<String>> = HashMap::new();
        let mut order = Vec::new();
        for (item_type, clsid) in explorer_parsed {
            if !is_clsid_registered(&pkg_name, &clsid) {
                continue;
            }
            if !by_clsid.contains_key(&clsid) {
                order.push(clsid);
            }
            let types = by_clsid.entry(clsid).or_default();
            if !types.iter().any(|t| t.eq_ignore_ascii_case(&item_type)) {
                types.push(item_type);
            }
        }
        let explorer_verbs: Vec<(GUID, Vec<String>)> = order
            .into_iter()
            .filter_map(|clsid| by_clsid.remove(&clsid).map(|types| (clsid, types)))
            .collect();

        let mut cloud_verbs = Vec::new();
        if has_cloud {
            for clsid in parse_cloud_files_context_menus(&cleaned_xml) {
                if is_clsid_registered(&pkg_name, &clsid) && !cloud_verbs.contains(&clsid) {
                    cloud_verbs.push(clsid);
                }
            }
        }

        if explorer_verbs.is_empty() && cloud_verbs.is_empty() {
            continue;
        }

        let (display_name, logo_rel) = parse_package_properties(&cleaned_xml);
        groups.push(PackagedVerbGroup {
            package_full_name: pkg_name,
            display_name,
            logo_rel,
            package_root: root,
            external_location,
            explorer_verbs,
            cloud_verbs,
        });
    }

    // Sort by Package DisplayName (falling back to vendor-stripped package name when
    // DisplayName is an unresolved ms-resource: URI), matching Windows 11 `LoadAppGroupMenu`.
    groups.sort_by(|a, b| {
        package_sort_key(a).cmp(&package_sort_key(b)).then_with(|| {
            a.package_full_name
                .to_ascii_lowercase()
                .cmp(&b.package_full_name.to_ascii_lowercase())
        })
    });

    groups.into()
}

/// Sort key matching Windows 11 `LoadAppGroupMenu` ordering: prefer the package's resolved
/// `DisplayName`; when absent (e.g. unresolved `ms-resource:`), strip any vendor prefix from
/// the package name (`Microsoft.WindowsNotepad_...` -> `windowsnotepad`).
fn package_sort_key(pkg: &PackagedVerbGroup) -> String {
    if let Some(name) = pkg
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return name.to_ascii_lowercase();
    }
    let base = pkg
        .package_full_name
        .split('_')
        .next()
        .unwrap_or(pkg.package_full_name.as_str());
    let tail = base.rsplit('.').next().unwrap_or(base);
    tail.to_ascii_lowercase()
}

/// Parses `<*:CloudFilesContextMenus>` verb CLSIDs in manifest declaration order.
fn parse_cloud_files_context_menus(xml: &str) -> Vec<GUID> {
    const TAG_CLOUD: &str = "cloudfilescontextmenus";

    let cleaned = strip_xml_comments(xml);
    let xml = cleaned.as_str();
    let lower = xml.to_ascii_lowercase();
    let mut results = Vec::new();
    let mut cursor = 0;

    while let Some((block_start, block_end, next_cursor)) =
        find_xml_element_body(&lower, TAG_CLOUD, cursor)
    {
        let block = &xml[block_start..block_end];
        for clsid_str in extract_all_xml_attrs(block, "Clsid") {
            if let Some(guid) = parse_guid(&clsid_str) {
                results.push(guid);
            }
        }
        cursor = next_cursor;
    }
    results
}

/// Parses `<Properties><DisplayName>` and `<Properties><Logo>` from an `AppxManifest.xml`.
fn parse_package_properties(xml: &str) -> (Option<String>, Option<String>) {
    let lower = xml.to_ascii_lowercase();
    let mut display_name = None;
    let mut has_package_name = false;
    let mut logo = None;
    if let Some((props_start, props_end, _)) = find_xml_element_body(&lower, "properties", 0) {
        let props = &xml[props_start..props_end];
        let props_lower = &lower[props_start..props_end];
        if let Some((s, e, _)) = find_xml_element_body(props_lower, "displayname", 0) {
            let val = props[s..e].trim();
            has_package_name = !val.is_empty();
            if !val.is_empty() && !val.to_ascii_lowercase().starts_with("ms-resource:") {
                display_name = Some(val.to_owned());
            }
        }
        if let Some((s, e, _)) = find_xml_element_body(props_lower, "logo", 0) {
            let val = props[s..e].trim();
            if !val.is_empty() {
                logo = Some(val.to_owned());
            }
        }
    }
    // For unresolved package resources keep the package identity as the
    // sort key. A later DisplayName attribute may describe a helper app.
    if !has_package_name
        && let Some(val) = extract_all_xml_attrs(xml, "DisplayName")
            .into_iter()
            .find(|v| !v.trim().is_empty() && !v.to_ascii_lowercase().starts_with("ms-resource:"))
    {
        display_name = Some(val.trim().to_owned());
    }
    (display_name, logo)
}

/// Parses `<*:FileExplorerContextMenus>` blocks inside an `AppxManifest.xml` without external XML crates.
fn parse_file_explorer_context_menus(xml: &str) -> Vec<(String, GUID)> {
    const TAG_MENUS: &str = "fileexplorercontextmenus";
    const TAG_ITEM_TYPE: &str = "itemtype";

    let cleaned = strip_xml_comments(xml);
    let xml = cleaned.as_str();
    let mut results = Vec::new();
    let lower = xml.to_ascii_lowercase();
    let mut cursor = 0;

    while let Some((block_start, block_end, next_cursor)) =
        find_xml_element_body(&lower, TAG_MENUS, cursor)
    {
        let block = &xml[block_start..block_end];
        let block_lower = &lower[block_start..block_end];
        let mut icur = 0;

        while let Some((tag_open, body_start, body_end, next_icur)) =
            find_xml_element_with_tag(block_lower, TAG_ITEM_TYPE, icur)
        {
            let it_tag = &block[tag_open..body_start];
            let it_body = &block[body_start..body_end];
            if let Some(item_type) = extract_xml_attr(it_tag, "Type") {
                for clsid_str in extract_all_xml_attrs(it_body, "Clsid") {
                    if let Some(guid) = parse_guid(&clsid_str) {
                        results.push((item_type.clone(), guid));
                    }
                }
            }
            icur = next_icur;
        }

        cursor = next_cursor;
    }

    results
}

fn strip_xml_comments(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 4..];
        if let Some(end) = after.find("-->") {
            rest = &after[end + 3..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn find_xml_element_body(
    lower: &str,
    local_name: &str,
    from: usize,
) -> Option<(usize, usize, usize)> {
    let (_, body_start, body_end, next) = find_xml_element_with_tag(lower, local_name, from)?;
    Some((body_start, body_end, next))
}

/// Finds the next `<[prefix:]local_name ...>body</[prefix:]local_name>` in lowercase XML.
/// Returns `(open_tag_start, body_start, body_end, after_close_tag)`.
fn find_xml_element_with_tag(
    lower: &str,
    local_name: &str,
    mut from: usize,
) -> Option<(usize, usize, usize, usize)> {
    let bytes = lower.as_bytes();
    while let Some(rel) = lower[from..].find(local_name) {
        let name_start = from + rel;
        let name_end = name_start + local_name.len();
        from = name_end;

        // Character right after the element name must be '>' or whitespace (not '"' or attribute text).
        let Some(&after) = bytes.get(name_end) else {
            break;
        };
        if after != b'>' && !after.is_ascii_whitespace() {
            continue;
        }
        // Preceding character must be '<' or ':' (optional XML namespace prefix).
        let Some(&before) = name_start.checked_sub(1).and_then(|i| bytes.get(i)) else {
            continue;
        };
        if before != b'<' && before != b':' {
            continue;
        }
        let Some(tag_open) = lower[..name_start].rfind('<') else {
            continue;
        };
        // Reject closing tags `</...>` or text containing `"`/`=`/`>` between `<` and element name.
        if bytes.get(tag_open + 1) == Some(&b'/') {
            continue;
        }
        let prefix = &lower[tag_open + 1..name_start];
        if !prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b':' || b == b'_' || b == b'-')
        {
            continue;
        }
        let Some(open_end_rel) = lower[name_end..].find('>') else {
            break;
        };
        let open_end = name_end + open_end_rel;
        // Skip self-closing tags `<.../>`.
        if bytes.get(open_end.saturating_sub(1)) == Some(&b'/') {
            from = open_end + 1;
            continue;
        }
        let body_start = open_end + 1;

        // Find matching closing tag `</[prefix:]local_name>`.
        let mut close_search = body_start;
        while let Some(c_rel) = lower[close_search..].find(local_name) {
            let c_start = close_search + c_rel;
            let c_end = c_start + local_name.len();
            close_search = c_end;
            let Some(c_open) = lower[..c_start].rfind("</") else {
                continue;
            };
            let c_prefix = &lower[c_open + 2..c_start];
            if !c_prefix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b':' || b == b'_' || b == b'-')
            {
                continue;
            }
            if let Some(c_gt_rel) = lower[c_end..].find('>') {
                let tail = &lower[c_end..c_end + c_gt_rel];
                if tail.bytes().all(|b| b.is_ascii_whitespace()) {
                    return Some((tag_open, body_start, c_open, c_end + c_gt_rel + 1));
                }
            }
        }
    }
    None
}

fn extract_xml_attr(tag: &str, attr: &str) -> Option<String> {
    extract_all_xml_attrs(tag, attr).into_iter().next()
}

fn extract_all_xml_attrs(fragment: &str, attr: &str) -> Vec<String> {
    let mut values = Vec::new();
    let lower = fragment.to_ascii_lowercase();
    let needle = format!("{}=", attr.to_ascii_lowercase());
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find(&needle) {
        let start = pos + rel;
        // Ensure word boundary before attribute name
        if start > 0 {
            let prev = fragment.as_bytes()[start - 1];
            if !prev.is_ascii_whitespace() && prev != b'<' {
                pos = start + needle.len();
                continue;
            }
        }
        let after_eq = start + needle.len();
        let bytes = fragment.as_bytes();
        let Some(&quote) = bytes.get(after_eq) else {
            break;
        };
        if quote != b'"' && quote != b'\'' {
            pos = after_eq;
            continue;
        }
        let val_start = after_eq + 1;
        let Some(end_rel) = fragment[val_start..].find(quote as char) else {
            break;
        };
        values.push(fragment[val_start..val_start + end_rel].to_owned());
        pos = val_start + end_rel + 1;
    }
    values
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
    let braced = format_guid_braced(clsid);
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
