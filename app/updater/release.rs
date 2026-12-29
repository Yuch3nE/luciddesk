use crate::{
    Result, handoff::Stage, http,
    assets::{self, Asset, Route, Source},
};
use ring::digest;
use std::{
    fs::{File, OpenOptions},
    io::{Read, Seek},
    os::windows::fs::OpenOptionsExt,
    path::Path,
};

pub fn fetch(version: &str, kind: &str, destination: &Path, canceled: &impl Fn() -> bool,
    progress: impl FnMut(Stage)) -> Result<File> {
    let key = std::env::var(assets::ROUTE_ENV).unwrap_or_else(|_| "auto".into());
    let preferred = if key == "auto-github" { Source::GitHub } else { Source::Cnb };
    let mut route = Route::new(&key, preferred);
    if route.token() != key { return Err("Invalid update route".into()); }
    let (source, path, asset) = assets::find_asset(route, version, kind, canceled)?
        .ok_or("Missing official release. Use the release page to update manually.")?;
    verify_checked_hash(std::env::var_os(assets::SHA256_ENV).as_deref(), &asset.sha256)?;
    route.first = source;
    // Pin the same versioned filename, length and digest across both attempts.
    let relative = path.strip_prefix(source.prefix()).ok_or("Unexpected release path")?;
    let sources: Vec<_> = route.sources()
        .map(|s| (s.host(), format!("{}{relative}", s.prefix()))).collect();
    download_and_verify(&sources, destination, &asset, canceled, progress, |host, target, file, on_bytes| {
        let slow = std::cell::Cell::new(false);
        let mut alternate = sources.get(1).filter(|_| host == source.host());
        let mut window = None;
        http::download(host, target, &|| canceled() || slow.get(), asset.size, file, |bytes| {
            on_bytes(bytes);
            if alternate.is_some() {
                let (started, previous) = *window.get_or_insert((std::time::Instant::now(), bytes));
                let seconds = started.elapsed().as_secs();
                if seconds >= 10 {
                    // Keep the current transfer if the other mirror is missing or unreachable.
                    if too_slow(bytes - previous, seconds, asset.size - bytes)
                        && let Some((other, path)) = alternate.take()
                    {
                        slow.set(http::head_size(other, path, canceled) == Ok(Some(asset.size)));
                    }
                    window = None;
                }
            }
        })
    })
}

// Keep the digest accepted by the app even if the site is now unreachable.
fn verify_checked_hash(expected: Option<&std::ffi::OsStr>, actual: &str) -> Result<()> {
    if expected.is_some_and(|hash| hash != std::ffi::OsStr::new(actual)) {
        return Err("Release SHA-256 changed since the update check".into());
    }
    Ok(())
}

fn too_slow(transferred: u64, seconds: u64, remaining: u64) -> bool {
    let rate = transferred / seconds;
    rate < 128 * 1024 && remaining > rate * 25
}

fn download_and_verify(
    sources: &[(&str, String)],
    destination: &Path,
    asset: &Asset,
    canceled: &impl Fn() -> bool,
    mut progress: impl FnMut(Stage),
    mut download: impl FnMut(&str, &str, &mut File, &mut dyn FnMut(u64)) -> std::result::Result<bool, String>,
) -> Result<File> {
    let mut last_error: Option<Box<dyn std::error::Error>> = None;
    for (host, target) in sources {
        if canceled() {
            return Err("Update canceled".into());
        }
        let download_result = {
            let mut file = File::create_new(destination)?;
            let mut percent = 0;
            progress(Stage::Downloading(percent));
            let mut on_bytes = |bytes: u64| {
                let next = (bytes * 100 / asset.size) as u8;
                if next != percent {
                    percent = next;
                    progress(Stage::Downloading(next));
                }
            };
            download(host, target, &mut file, &mut on_bytes)
        };
        let result = match download_result {
            Ok(true) => {
                progress(Stage::Verifying);
                verified_file(destination, asset, canceled)
            }
            Ok(false) => Err("Missing release asset".into()),
            Err(error) => Err(error.into()),
        };
        match result {
            Ok(file) => return Ok(file),
            Err(error) => {
                let _ = std::fs::remove_file(destination);
                if canceled() { return Err("Update canceled".into()); }
                last_error = Some(error);
            }
        }
    }
    Err(last_error.unwrap_or_else(|| "Missing release asset".into()))
}

fn verified_file(destination: &Path, asset: &Asset, canceled: &impl Fn() -> bool) -> Result<File> {
    // Hold this read-only share through extraction or installation, including the confirmation dialog.
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(destination)?;
    if file.metadata()?.len() != asset.size
        || !matches_digest(&file, &asset.sha256, &mut vec![0; 64 * 1024], canceled)?
    {
        return Err("Release asset checksum mismatch".into());
    }
    file.rewind()?;
    Ok(file)
}

pub(super) fn matches_digest(
    mut file: &File,
    expected: &str,
    buffer: &mut [u8],
    canceled: &impl Fn() -> bool,
) -> Result<bool> {
    use std::fmt::Write as _;
    let mut hash = digest::Context::new(&digest::SHA256);
    loop {
        if canceled() {
            return Err("Update canceled".into());
        }
        let count = file.read(buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    let mut actual = String::with_capacity(64);
    for byte in hash.finish().as_ref() {
        write!(actual, "{byte:02x}")?;
    }
    Ok(actual.eq_ignore_ascii_case(expected))
}

#[cfg(test)]
mod tests {
    use super::*;
    use assets::find_asset_with;
    #[test]
    #[ignore = "Downloads and verifies production release assets; requires access to the selected update source"]
    fn live_release_packages_verify() {
        let version = std::env::var("LUCIDDESK_TEST_RELEASE")
            .unwrap_or_else(|_| env!("CARGO_PKG_VERSION").to_owned());
        let dir = tempfile::tempdir().unwrap();
        for kind in ["green", "portable", "installed"] {
            let destination = dir.path().join(format!("{kind}.download"));
            let mut file = fetch(&version, kind, &destination, &|| false, |_| {})
                .unwrap_or_else(|error| panic!("Production release {version}, {kind}: {error}"));
            if kind == "installed" {
                let mut magic = [0; 2];
                file.read_exact(&mut magic).unwrap();
                assert_eq!(&magic, b"MZ");
            } else {
                crate::package::extract(
                    &mut file,
                    &dir.path().join(kind),
                    &version,
                    kind == "portable",
                    &|| false,
                )
                .unwrap();
            }
        }
    }

    const VERSION: &str = "99.0.1";
    const GREEN: &str = "LucidDesk-99.0.1-windows-x64-standard.zip";
    const PORTABLE: &str = "LucidDesk-99.0.1-windows-x64-portable.zip";
    const EXE: &str = "LucidDesk-99.0.1-windows-x64-setup.exe";
    const HASH: &str = "039058c6f2c0cb492c533b0a4d14ef77cc0f78abccced5287d84a1a2011cfb81";

    fn release_with_assets(tag: &str) -> serde_json::Value {
        let mut assets = Vec::new();
        for name in [GREEN, PORTABLE, EXE] {
            assets.push(serde_json::json!({
                "name": name, "size": 3, "state": "uploaded", "digest": format!("sha256:{HASH}")
            }));
            assets.push(serde_json::json!({
                "name": format!("{name}.sha256"), "size": 106, "state": "uploaded"
            }));
        }
        serde_json::json!({
            "tag_name": tag, "draft": false, "prerelease": false, "assets": assets
        })
    }

    fn with_response(
        release: &serde_json::Value,
        hash_file: Option<&str>,
    ) -> std::result::Result<Option<(String, Asset)>, String> {
        find_asset_with(VERSION, "green", |host, _| {
            Ok(if host == "api.github.com" {
                Some(serde_json::to_vec(release).unwrap())
            } else {
                hash_file.map(|text| text.as_bytes().to_vec())
            })
        })
    }

    #[test]
    fn finds_versioned_asset_and_checksum_for_each_distribution() {
        for (kind, name) in [("green", GREEN), ("portable", PORTABLE), ("installed", EXE)] {
            let (path, asset) = find_asset_with(VERSION, kind, |host, path| {
                match host {
                    "api.github.com" if path.ends_with("/v99.0.1") => Ok(None),
                    "api.github.com" => {
                        assert_eq!(path, "/repos/Yuch3nE/luciddesk/releases/tags/99.0.1");
                        Ok(Some(serde_json::to_vec(&release_with_assets(VERSION)).unwrap()))
                    }
                    "github.com" => {
                        assert_eq!(path, format!("/Yuch3nE/luciddesk/releases/download/99.0.1/{name}.sha256"));
                        Ok(Some(format!("{} *{name}\r\n", HASH.to_uppercase()).into_bytes()))
                    }
                    _ => panic!("Unexpected HTTP host"),
                }
            }).unwrap().unwrap();
            assert_eq!(path, format!("/Yuch3nE/luciddesk/releases/download/99.0.1/{name}"));
            assert_eq!(asset.size, 3);
            assert_eq!(asset.sha256, HASH);
        }
        assert!(find_asset_with(VERSION, "green", |_, _| Ok(None)).unwrap().is_none());
        assert!(find_asset_with("../99.0.1", "green", |_, _| panic!("Invalid URL was requested")).is_err());
    }

    #[test]
    fn accepts_legacy_standard_zip_but_rejects_two_standard_packages() {
        let legacy = "LucidDesk-99.0.1-abcdef0-windows-x64-20260101-120000-000.zip";
        let mut release = release_with_assets("v99.0.1");
        let standard = release["assets"][0].clone();
        release["assets"][0]["name"] = legacy.into();
        release["assets"][1]["name"] = format!("{legacy}.sha256").into();
        let checksum = format!("{HASH}  {legacy}");
        assert!(with_response(&release, Some(&checksum)).unwrap().is_some());
        release["assets"].as_array_mut().unwrap().push(standard);
        assert!(with_response(&release, Some(&checksum)).is_err());
    }

    #[test]
    fn rejects_incomplete_wrong_release_and_mismatched_checksums() {
        let checksum = format!("{HASH}  {GREEN}");
        let release = release_with_assets("v99.0.1");
        assert!(with_response(&release, None).is_err());
        for invalid in [
            format!("{HASH}  {EXE}"),
            format!("abc  {GREEN}"),
            format!("{checksum}\n{checksum}"),
            format!("{}  {GREEN}", "f".repeat(64)),
        ] {
            assert!(with_response(&release, Some(&invalid)).is_err());
        }
        let mut updated = release.clone();
        updated["assets"][0].as_object_mut().unwrap().remove("digest");
        assert!(with_response(&updated, Some(&checksum)).unwrap().is_some());
        updated["assets"][0]["size"] = serde_json::json!(u64::MAX);
        assert!(with_response(&updated, Some(&checksum)).is_err());
        let mut invalid = release.clone();
        invalid["assets"][1]["state"] = "new".into();
        assert!(with_response(&invalid, Some(&checksum)).is_err());
        let mut invalid = release.clone();
        let duplicate = invalid["assets"][0].clone();
        invalid["assets"].as_array_mut().unwrap().push(duplicate);
        assert!(with_response(&invalid, Some(&checksum)).is_err());
        for (field, value) in [("prerelease", true.into()), ("draft", true.into()), ("tag_name", "v99.0.2".into())] {
            let mut invalid = release.clone();
            invalid[field] = value;
            assert!(with_response(&invalid, Some(&checksum)).is_err());
        }
    }

    #[test]
    fn verified_file_rejects_changes_and_holds_a_read_only_share() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join(GREEN);
        std::fs::write(&archive, [1, 2, 3]).unwrap();
        let (_, green) = with_response(&release_with_assets("v99.0.1"), Some(&format!("{HASH}  {GREEN}")))
            .unwrap().unwrap();
        let verified = verified_file(&archive, &green, &|| false).unwrap();
        assert!(std::fs::write(&archive, [4, 5, 6]).is_err());
        drop(verified);
        std::fs::write(&archive, [4, 5, 6]).unwrap();
        assert!(verified_file(&archive, &green, &|| false).is_err());
    }

    #[test]
    fn cnb_requires_matching_checksum_and_bounded_package_length() {
        for (kind, name) in [("green", GREEN), ("portable", PORTABLE), ("installed", EXE)] {
            let path = format!("/yuchen95/luciddesk/-/releases/download/v99.0.1/{name}");
            let (actual, asset) = assets::cnb_asset(VERSION, kind, |target| {
                assert_eq!(target, format!("{path}.sha256"));
                Ok(Some(format!("{HASH}  {name}").into_bytes()))
            }, |target| {
                assert_eq!(target, path);
                Ok(Some(3))
            }).unwrap().unwrap();
            assert_eq!(actual, path);
            assert_eq!(asset.sha256, HASH);
        }
        assert!(assets::cnb_asset(VERSION, "green", |_| Ok(Some(format!("{HASH}  {EXE}").into_bytes())),
            |_| panic!()).is_err());
        for size in [None, Some(0), Some(u64::MAX)] {
            assert!(assets::cnb_asset(VERSION, "green", |_| Ok(Some(format!("{HASH}  {GREEN}").into_bytes())),
                |_| Ok(size)).is_err());
        }
    }

    #[test]
    fn updater_rejects_changes_to_the_digest_accepted_by_the_app() {
        let checked = Some(std::ffi::OsStr::new(HASH));
        assert!(verify_checked_hash(checked, HASH).is_ok());
        assert!(verify_checked_hash(checked, &"b".repeat(64)).is_err());
        assert!(verify_checked_hash(None, HASH).is_ok());
    }

    #[test]
    fn slow_download_switches_only_when_substantial_work_remains() {
        assert!(too_slow(640_000, 10, 4_000_000));
        assert!(!too_slow(640_000, 10, 200_000));
        assert!(!too_slow(2_000_000, 10, 10_000_000));
        assert_eq!(Route::new("auto", Source::GitHub).token(), "auto-github");
    }

    #[test]
    fn canceled_download_does_not_retry_or_leave_partial_files() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("package.download");
        let asset = Asset { size: 3, sha256: HASH.into() };
        let sources = [("cnb.cool", GREEN.into()), ("github.com", GREEN.into())];
        let canceled = std::cell::Cell::new(false);
        let result = download_and_verify(&sources, &destination, &asset, &|| canceled.get(), |_| {},
            |host, _, _, _| {
                assert_eq!(host, "cnb.cool");
                canceled.set(true);
                Err("stopped".into())
            });
        assert!(result.is_err());
        assert!(!destination.exists());
    }

    #[test]
    fn download_falls_back_to_github_when_cnb_corrupts_data() {
        use std::io::Write as _;
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("package.download");
        let asset = Asset { size: 3, sha256: HASH.to_owned() };
        let sources = vec![
            ("cnb.cool", format!("/yuchen95/luciddesk/-/releases/download/v99.0.1/{GREEN}")),
            ("github.com", format!("/Yuch3nE/luciddesk/releases/download/v99.0.1/{GREEN}")),
        ];
        let mut attempted = Vec::new();
        let mut file = download_and_verify(&sources, &destination, &asset, &|| false, |_| {}, |host, _, out, on_bytes| {
            attempted.push(host.to_owned());
            if host == "cnb.cool" {
                // Simulate a corrupted response from CNB; SHA-256 check must trigger GitHub fallback.
                out.write_all(&[9, 9, 9]).unwrap();
                on_bytes(3);
                Ok(true)
            } else {
                out.write_all(&[1, 2, 3]).unwrap();
                on_bytes(3);
                Ok(true)
            }
        })
        .unwrap();
        let mut content = Vec::new();
        file.read_to_end(&mut content).unwrap();
        assert_eq!(content, [1, 2, 3]);
        assert_eq!(attempted, vec!["cnb.cool", "github.com"]);
    }
}
