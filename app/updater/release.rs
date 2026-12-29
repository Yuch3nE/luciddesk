use crate::{
    Result, handoff::Stage, http,
    assets::{self, Asset},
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
    let (path, asset) = assets::find_asset(version, kind, canceled)?
        .ok_or("Missing official release. Use the release page to update manually.")?;
    let mut sources: Vec<(&str, String)> = Vec::with_capacity(2);
    if let Some(proxy_path) = assets::proxy_download_path(&path) {
        sources.push((assets::PROXY_HOST, proxy_path));
    }
    sources.push(("github.com", path));
    download_and_verify(&sources, destination, &asset, canceled, progress, |host, target, file, on_bytes| {
        http::download(host, target, canceled, asset.size, file, on_bytes)
    })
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
        let _ = std::fs::remove_file(destination);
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
        match download_result {
            Ok(true) => {
                progress(Stage::Verifying);
                match verified_file(destination, asset, canceled) {
                    Ok(file) => return Ok(file),
                    Err(error) if canceled() => {
                        let _ = std::fs::remove_file(destination);
                        return Err(error);
                    }
                    Err(error) => {
                        last_error = Some(error);
                    }
                }
            }
            Ok(false) => {
                last_error = Some("Missing release asset".into());
            }
            Err(error) if canceled() => {
                let _ = std::fs::remove_file(destination);
                return Err(error.into());
            }
            Err(error) => {
                last_error = Some(error.into());
            }
        }
    }
    let _ = std::fs::remove_file(destination);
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
    #[ignore = "Downloads and verifies production release assets; requires network access to GitHub Releases"]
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
    fn find_asset_prefers_proxy_and_falls_back_to_github() {
        let release = release_with_assets("v99.0.1");
        let checksum = format!("{HASH}  {GREEN}");
        let mut calls = Vec::new();
        let (path, asset) = assets::find_asset_with_fallback(VERSION, "green", &|| false, |host, path| {
            calls.push((host.to_owned(), path.to_owned()));
            if host == assets::PROXY_HOST && path == "/dl/releases/tags/v99.0.1" {
                Ok(Some(serde_json::to_vec(&release).unwrap()))
            } else if host == assets::PROXY_HOST && path == format!("/dl/releases/v99.0.1/{GREEN}.sha256") {
                Ok(Some(checksum.as_bytes().to_vec()))
            } else {
                panic!("Unexpected request {host}{path}")
            }
        })
        .unwrap()
        .unwrap();
        assert_eq!(path, format!("/Yuch3nE/luciddesk/releases/download/v99.0.1/{GREEN}"));
        assert_eq!(asset.sha256, HASH);
        assert_eq!(calls.len(), 2);

        let (fallback_path, fallback_asset) =
            assets::find_asset_with_fallback(VERSION, "green", &|| false, |host, path| match host {
                h if h == assets::PROXY_HOST => Err("proxy timeout".into()),
                "api.github.com" if path.ends_with("/v99.0.1") => Ok(Some(serde_json::to_vec(&release).unwrap())),
                "github.com" => Ok(Some(checksum.as_bytes().to_vec())),
                _ => panic!("Unexpected request {host}{path}"),
            })
            .unwrap()
            .unwrap();
        assert_eq!(fallback_path, path);
        assert_eq!(fallback_asset.sha256, HASH);
    }

    #[test]
    fn download_falls_back_to_github_when_proxy_fails_or_corrupts_data() {
        use std::io::Write as _;
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("package.download");
        let asset = Asset { size: 3, sha256: HASH.to_owned() };
        let sources = vec![
            (assets::PROXY_HOST, format!("/dl/releases/v99.0.1/{GREEN}")),
            ("github.com", format!("/Yuch3nE/luciddesk/releases/download/v99.0.1/{GREEN}")),
        ];
        let mut attempted = Vec::new();
        let mut file = download_and_verify(&sources, &destination, &asset, &|| false, |_| {}, |host, _, out, on_bytes| {
            attempted.push(host.to_owned());
            if host == assets::PROXY_HOST {
                // Simulate a corrupted response from the proxy; SHA-256 check must trigger GitHub fallback.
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
        assert_eq!(attempted, vec![assets::PROXY_HOST, "github.com"]);
    }
}
