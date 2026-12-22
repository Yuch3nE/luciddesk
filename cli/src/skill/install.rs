//! Offline installation targets one named child of an explicit skills parent.
//! The fixed work directory doubles as a lock and survives interrupted upgrades.
use super::FILES;
use luciddesk_api::Response;
use luciddesk_skill::{Manifest, NAME, bundled, inspect, verify_bundled};
use serde_json::{Value, json};
use std::{fs, io, path::Path};

const WORK: &str = ".luciddesk-control.install";

struct Options<'a> {
    parent: &'a Path,
    source: Option<&'a Path>,
    dry_run: bool,
}

fn parse<'a>(args: &[Option<&'a str>]) -> Result<Options<'a>, &'static str> {
    let mut args = args.iter().copied();
    let mut dest = None;
    let mut source = None;
    let mut dry_run = false;
    while let Some(flag) = args.next() {
        let field = match flag.ok_or("Invalid Unicode path")? {
            "--dry-run" if !dry_run => {
                dry_run = true;
                continue;
            }
            "--dest" if dest.is_none() => &mut dest,
            "--source" if source.is_none() => &mut source,
            _ => return Err("Unknown or duplicate skill install option"),
        };
        let raw = args.next()
            .ok_or("Expected a path after --dest or --source")?
            .ok_or("Invalid Unicode path")?;
        if raw.is_empty() || crate::is_option(raw) {
            return Err("Expected a path after --dest or --source");
        }
        *field = Some(Path::new(raw));
    }
    Ok(Options {
        parent: dest.ok_or("--dest requires an existing Agent skills parent directory")?,
        source,
        dry_run,
    })
}

pub(crate) fn dispatch(args: &crate::OfflineArgs<'_>) -> Option<Response> {
    let [Some("skill"), Some("install"), rest @ ..] = args.words.as_slice() else {
        return None;
    };
    if args.json_count > 1 {
        return Some(crate::next_step::invalid_input("duplicate --json"));
    }
    Some(match parse(rest) {
        Err(message) => crate::next_step::invalid_input(message),
        Ok(options) => match install(&options) {
            Ok(data) => Response::success("offline", Value::Null, data),
            Err(error) => Response::failure("offline", "SKILL_INSTALL_FAILED", error.to_string()),
        },
    })
}

fn exists(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn install(options: &Options<'_>) -> io::Result<Value> {
    install_with_cleanup(options, retire_backup)
}

fn install_with_cleanup(
    options: &Options<'_>,
    retire: impl FnOnce(&Path, &Manifest) -> io::Result<()>,
) -> io::Result<Value> {
    if let Some(source) = options.source {
        verify_bundled(source)
            .map_err(|e| io::Error::other(format!("Invalid source {}: {e}", source.display())))?;
    }
    let parent = options.parent.canonicalize().map_err(|e| {
        io::Error::other(format!(
            "Invalid skills parent {}: {e}",
            options.parent.display()
        ))
    })?;
    if !parent.is_dir()
        || parent
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case(NAME))
    {
        return Err(io::Error::other(
            "Pass the skills parent, not luciddesk-control itself",
        ));
    }
    let target = parent.join(NAME);
    let work = parent.join(WORK);
    if exists(&work)? {
        return Err(io::Error::other(format!(
            "Active or interrupted installation. Inspect {} before continuing",
            work.display()
        )));
    }
    let current = if exists(&target)? {
        Some(
            inspect(&target)
                .map_err(|e| io::Error::other(format!("Preserved {}: {e}", target.display())))?,
        )
    } else {
        None
    };
    let action = match &current {
        None => "install",
        Some(old) if old.skill_version > bundled().skill_version => {
            return Err(io::Error::other(format!(
                "Refusing downgrade from {} to {}",
                old.skill_version,
                bundled().skill_version
            )));
        }
        Some(old) if old.skill_version == bundled().skill_version => {
            verify_bundled(&target)?;
            "unchanged"
        }
        Some(_) => "upgrade",
    };
    let mut data = json!({
        "name":NAME, "action":action, "dry_run":options.dry_run,
        "destination":target, "file_count":FILES.len(), "skill_version":bundled().skill_version,
        "previous_version":current.as_ref().map(|old| &old.skill_version),
        "verified":!options.dry_run || action == "unchanged",
    });
    if !options.dry_run && action != "unchanged" {
        fs::create_dir(&work)
            .map_err(|e| io::Error::other(format!("Cannot reserve {}: {e}", work.display())))?;
        if let Err(error) = publish(&target, &work, current.as_ref(), verify_bundled) {
            // Never recursively clean a failed switch: it may hold the only old copy.
            if fs::remove_dir(&work).is_err() {
                return Err(io::Error::other(format!(
                    "{error}; inspect {} for retained files",
                    work.display()
                )));
            }
            return Err(error);
        }

        // The verified target is live. Cleanup can fail after partial deletion,
        // so never roll back or recommend repeating the switch here.
        let cleanup = current
            .as_ref()
            .map_or(Ok(()), |old| retire(&work.join("previous"), old))
            .and_then(|()| fs::remove_dir(&work));
        if let Err(error) = cleanup {
            data["cleanup_pending"] = json!(true);
            data["work_directory"] = json!(work);
            data["cleanup_error"] = json!(error.to_string());
        }
    }
    Ok(data)
}

fn publish(
    target: &Path,
    work: &Path,
    previous: Option<&Manifest>,
    verify_final: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let staged = tempfile::Builder::new().prefix("next-").tempdir_in(work)?;
    fs::create_dir(staged.path().join("references"))?;
    for &(name, text) in FILES {
        fs::write(staged.path().join(name), text)?;
    }
    verify_bundled(staged.path())?;

    let backup = work.join("previous");
    if previous.is_some() {
        fs::rename(target, &backup)?;
    }
    let switch = || {
        if let Some(expected) = previous
            && &inspect(&backup)? != expected
        {
            return Err(io::Error::other("Installed Skill changed during upgrade"));
        }
        fs::rename(staged.path(), target)?;
        // The directory has moved. The old temporary path no longer belongs to us.
        let _ = staged.keep();
        if let Err(error) = verify_final(target) {
            fs::rename(target, work.join("failed")).map_err(|preserve| {
                io::Error::other(format!(
                    "{error}; could not move failed Skill aside: {preserve}"
                ))
            })?;
            return Err(error);
        }
        Ok(())
    };
    if let Err(error) = switch() {
        if previous.is_some() {
            fs::rename(&backup, target).map_err(|restore| {
                io::Error::other(format!(
                    "{error}; could not restore {}: {restore}",
                    backup.display()
                ))
            })?;
        }
        return Err(error);
    }
    Ok(())
}

fn retire_backup(backup: &Path, expected: &Manifest) -> io::Result<()> {
    if &inspect(backup)? != expected {
        return Err(io::Error::other(
            "Backup changed; preserving it for inspection",
        ));
    }
    for name in expected.files.keys() {
        fs::remove_file(backup.join(name))?;
    }
    fs::remove_file(backup.join(luciddesk_skill::MANIFEST))?;
    fs::remove_dir(backup.join("references"))?;
    fs::remove_dir(backup)
}

#[cfg(test)]
mod tests;
