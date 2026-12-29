//! Resolve package checksums from the official, GitHub release or its CNB mirror.
use semver::Version;
use serde::Deserialize;

const REPOSITORY: &str = "Yuch3nE/luciddesk";
const MAX_PACKAGE_SIZE: u64 = 512 * 1024 * 1024;
pub(super) const ROUTE_ENV: &str = "LUCIDDESK_UPDATE_ROUTE";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Source {
    #[default]
    Cnb,
    GitHub,
}

impl Source {
    pub(super) fn host(self) -> &'static str {
        match self { Self::Cnb => "cnb.cool", Self::GitHub => "github.com" }
    }

    pub(super) fn prefix(self) -> &'static str {
        match self {
            Self::Cnb => "/yuchen95/luciddesk/-/releases",
            Self::GitHub => "/Yuch3nE/luciddesk/releases",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Route {
    pub first: Source,
    pub automatic: bool,
}

impl Route {
    pub(super) fn new(key: &str, preferred: Source) -> Self {
        match key {
            "github" => Self { first: Source::GitHub, automatic: false },
            "cnb" => Self { first: Source::Cnb, automatic: false },
            _ => Self { first: preferred, automatic: true },
        }
    }

    pub(super) fn token(self) -> &'static str {
        match (self.automatic, self.first) {
            (true, Source::GitHub) => "auto-github",
            (true, Source::Cnb) => "auto",
            (false, Source::GitHub) => "github",
            (false, Source::Cnb) => "cnb",
        }
    }

    pub(super) fn alternate(self) -> Option<Source> {
        self.automatic.then_some(match self.first {
            Source::Cnb => Source::GitHub,
            Source::GitHub => Source::Cnb,
        })
    }

    pub(super) fn sources(self) -> impl Iterator<Item = Source> {
        std::iter::once(self.first).chain(self.alternate())
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<ReleaseAsset>,
}

#[derive(Deserialize)]
struct ReleaseAsset {
    name: String,
    size: u64,
    state: String,
    digest: Option<String>,
}

pub(super) struct Asset {
    pub(super) size: u64,
    pub(super) sha256: String,
}

fn package_name_matches(name: &str, prefix: &str, kind: &str) -> bool {
    let Some(suffix) = name.strip_prefix(prefix) else {
        return false;
    };
    match kind {
        "installed" => suffix == "windows-x64-setup.exe",
        "portable" => suffix == "windows-x64-portable.zip",
        "green" if suffix == "windows-x64-standard.zip" => true,
        // Older standard ZIP names included the build revision and timestamp.
        "green" => {
            let Some((revision, stamp)) = suffix
                .strip_suffix(".zip")
                .and_then(|suffix| suffix.split_once("-windows-x64-"))
            else {
                return false;
            };
            (7..=40).contains(&revision.len())
                && revision.bytes().all(|byte| byte.is_ascii_hexdigit())
                && stamp.split('-').all(|part| {
                    !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())
                })
        }
        _ => false,
    }
}

fn checksum(bytes: &[u8], name: &str) -> Result<String, String> {
    if bytes.len() > 512 {
        return Err("Invalid release SHA-256 file".into());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "Invalid release SHA-256 file")?;
    let mut fields = text.split_ascii_whitespace();
    if let (Some(hash), Some(filename), None) = (fields.next(), fields.next(), fields.next())
        && filename.strip_prefix('*').unwrap_or(filename) == name
        && hash.len() == 64
        && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Ok(hash.to_ascii_lowercase());
    }
    Err("Invalid release SHA-256 file".into())
}

pub(super) fn find_asset(
    route: Route,
    version: &str,
    kind: &str,
    cancel: &impl Fn() -> bool,
) -> Result<Option<(Source, String, Asset)>, String> {
    validate_version(version)?;
    let mut result = Ok(None);
    for source in route.sources() {
        if cancel() { return Err("Update canceled".into()); }
        let found = match source {
            Source::Cnb => cnb_asset(version, kind,
                |path| super::http::get(source.host(), path, cancel),
                |path| super::http::head_size(source.host(), path, cancel)),
            Source::GitHub => find_asset_with(version, kind, |host, path| super::http::get(host, path, cancel)),
        };
        match found {
            Ok(Some((path, asset))) => return Ok(Some((source, path, asset))),
            Ok(None) => {}
            Err(error) => result = Err(error),
        }
    }
    result
}

// Public CNB releases expose versioned files without requiring an API token.
pub(super) fn cnb_asset(
    version: &str,
    kind: &str,
    mut get: impl FnMut(&str) -> Result<Option<Vec<u8>>, String>,
    mut head: impl FnMut(&str) -> Result<Option<u64>, String>,
) -> Result<Option<(String, Asset)>, String> {
    let suffix = match kind {
        "installed" => "setup.exe",
        "portable" => "portable.zip",
        "green" => "standard.zip",
        _ => return Err("Unknown package type".into()),
    };
    let name = format!("LucidDesk-{version}-windows-x64-{suffix}");
    for tag in [format!("v{version}"), version.to_owned()] {
        let path = format!("{}/download/{tag}/{name}", Source::Cnb.prefix());
        let Some(bytes) = get(&format!("{path}.sha256"))? else { continue };
        let sha256 = checksum(&bytes, &name)?;
        let size = head(&path)?.filter(|n| (1..=MAX_PACKAGE_SIZE).contains(n))
            .ok_or("Missing release package or invalid size")?;
        return Ok(Some((path, Asset { size, sha256 })));
    }
    Ok(None)
}

fn validate_version(version: &str) -> Result<(), String> {
    let parsed = Version::parse(version).map_err(|_| "Invalid update version")?;
    if !parsed.pre.is_empty() || !parsed.build.is_empty() {
        return Err("Invalid update version".into());
    }
    Ok(())
}

pub(super) fn find_asset_with(
    version: &str,
    kind: &str,
    mut get: impl FnMut(&str, &str) -> Result<Option<Vec<u8>>, String>,
) -> Result<Option<(String, Asset)>, String> {
    validate_version(version)?;
    let prefix = format!("LucidDesk-{version}-");
    for tag in [format!("v{version}"), version.to_owned()] {
        let Some(body) = get(
            "api.github.com",
            &format!("/repos/{REPOSITORY}/releases/tags/{tag}"),
        )? else {
            continue;
        };
        let release: Release = serde_json::from_slice(&body).map_err(|error| error.to_string())?;
        if release.tag_name != tag || release.draft || release.prerelease {
            return Err("Expected an official stable release matching the update version".into());
        }

        let mut packages = release.assets.iter().filter(|asset| {
            asset.state == "uploaded" && package_name_matches(&asset.name, &prefix, kind)
        });
        let package = packages.next().ok_or("Missing matching release package")?;
        if packages.next().is_some() {
            return Err("Release contains multiple matching packages".into());
        }
        let checksum_name = format!("{}.sha256", package.name);
        if !release.assets.iter().any(|asset| {
            asset.name == checksum_name && asset.state == "uploaded" && (1..=512).contains(&asset.size)
        }) {
            return Err("Missing release SHA-256 file".into());
        }

        let checksum_path = format!("/{REPOSITORY}/releases/download/{tag}/{checksum_name}");
        let bytes = get("github.com", &checksum_path)?
            .ok_or("Missing release SHA-256 file")?;
        let asset = Asset {
            size: package.size,
            sha256: checksum(&bytes, &package.name)?,
        };
        if !(1..=MAX_PACKAGE_SIZE).contains(&asset.size) {
            return Err("Invalid release package size".into());
        }
        if let Some(digest) = &package.digest
            && !digest
                .strip_prefix("sha256:")
                .is_some_and(|hash| hash.eq_ignore_ascii_case(&asset.sha256))
        {
            return Err("Release checksum disagrees with GitHub's asset digest".into());
        }
        let github_path = format!("/{REPOSITORY}/releases/download/{tag}/{}", package.name);
        return Ok(Some((github_path, asset)));
    }
    Ok(None)
}
