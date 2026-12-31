"""Replace release packages with a verified, successful Build CI artifact."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import zipfile


def gh(*args):
    return subprocess.check_output(["gh", *args], encoding="utf-8")


def standard_zip_pattern(version):
    return rf"LucidDesk-{re.escape(version)}-(?:windows-x64-standard|[0-9a-f]{{7,40}}-windows-x64-[0-9-]+)\.zip"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(stream):
    sha = hashlib.sha256()
    for block in iter(lambda: stream.read(1024 * 1024), b""):
        sha.update(block)
    return sha.hexdigest()


def file_digest(path):
    with path.open("rb") as stream:
        return digest(stream)


def verify_zip(archive, version, sha):
    with zipfile.ZipFile(archive) as zipped:
        names = [item.filename for item in zipped.infolist() if not item.is_dir()]
        manifests = [name for name in names if name.endswith("/build.json")]
        require(len(manifests) == 1, f"{archive.name}: expected one build.json")
        contents = set(names)
        require(len(contents) == len(names), f"{archive.name}: duplicate ZIP entry")
        manifest = json.loads(zipped.read(manifests[0]).decode("utf-8-sig"))
        require(manifest["version"] == version, f"{archive.name}: version mismatch")
        revision = manifest["revision"]
        require(re.fullmatch(r"[0-9a-f]{7,40}", revision) and sha.startswith(revision),
                f"{archive.name}: revision mismatch")
        require(manifest["uncommittedChanges"] is False, f"{archive.name}: dirty build")
        require(manifest["portable"] is archive.name.endswith("-portable.zip"),
                f"{archive.name}: edition mismatch")
        prefix = manifests[0].removesuffix("build.json")
        listed = {manifests[0]}
        for entry in manifest["files"]:
            name = prefix + entry["file"]
            require(name not in listed, f"{archive.name}: duplicate manifest entry {name}")
            require(name in contents, f"{archive.name}: missing ZIP entry {name}")
            listed.add(name)
            with zipped.open(name) as stream:
                require(digest(stream) == entry["sha256"], f"{archive.name}: hash mismatch for {name}")
        # Older builds did not inventory the manuals and portable marker.
        if manifest.get("completeFileList"):
            require(contents == listed, f"{archive.name}: ZIP contents differ from build.json")


def verify_packages(root, tag, sha):
    version = tag.removeprefix("v")
    files = sorted(path for path in root.rglob("*") if path.is_file())
    archives = [path for path in files if path.name.endswith((".zip", "-setup.exe", ".msi"))]
    # CI contains two ZIPs and EXE; optionally accept builds that also include MSI.
    require(len(archives) in (3, 4) and len(files) == 2 * len(archives),
            "Expected packages and matching checksums")
    expected_names = [
        standard_zip_pattern(version),
        rf"LucidDesk-{re.escape(version)}-windows-x64-portable\.zip",
        rf"LucidDesk-{re.escape(version)}-windows-x64-setup\.exe",
    ]
    if len(archives) == 4:
        expected_names.append(rf"LucidDesk-{re.escape(version)}-windows-x64\.msi")
    for pattern in expected_names:
        require(sum(bool(re.fullmatch(pattern, path.name)) for path in archives) == 1,
                f"Expected one package matching {pattern}")
    for archive in archives:
        checksum = archive.with_name(archive.name + ".sha256")
        expected, filename = checksum.read_text(encoding="utf-8-sig").strip().split(maxsplit=1)
        require(filename.lstrip(" *") == archive.name, f"{checksum.name}: checksum filename mismatch")
        require(file_digest(archive) == expected.lower(), f"{archive.name}: checksum mismatch")
        if archive.suffix == ".zip":
            verify_zip(archive, version, sha)
    return files


def main():
    tag, run_id, sha = (os.environ[name] for name in ("RELEASE_TAG", "SOURCE_RUN_ID", "SOURCE_SHA"))
    require(re.fullmatch(r"v?[0-9]+\.[0-9]+\.[0-9]+", tag), "Invalid version tag")
    require(re.fullmatch(r"[0-9]+", run_id) and re.fullmatch(r"[0-9a-f]{40}", sha), "Invalid source build")
    run = json.loads(gh("api", f"repos/{{owner}}/{{repo}}/actions/runs/{run_id}"))
    require(run["status"] == "completed" and run["conclusion"] == "success", "Build did not succeed")
    require(run["head_sha"] == sha and run["path"] == ".github/workflows/build.yml", "Unexpected source build")
    require(run["head_repository"]["full_name"] == os.environ["GH_REPO"], "Unexpected source repository")
    release = json.loads(gh("api", f"repos/{{owner}}/{{repo}}/releases/tags/{tag}"))
    require(not release["draft"], "Expected a published release")
    if any(asset["name"] == "update.json" for asset in release["assets"]):
        raise ValueError("Refreshing these packages would invalidate a legacy signed update manifest")
    files = verify_packages(Path("artifacts"), tag, sha)
    # Replace matching names first; remove obsolete packages only after upload verification.
    gh("release", "upload", tag, *(str(path) for path in files), "--clobber")
    # A refresh may target an older release than the workspace checkout.
    version_file = Path("release-metadata/version.json")
    version_file.parent.mkdir(exist_ok=True)
    version_file.write_text(json.dumps({"version": tag.removeprefix("v")}, indent=2) + "\n", encoding="utf-8")
    gh("release", "upload", tag, str(version_file), "--clobber")
    files.append(version_file)
    published = json.loads(gh("api", f"repos/{{owner}}/{{repo}}/releases/tags/{tag}"))
    by_name = {asset["name"]: asset for asset in published["assets"]}
    for path in files:
        asset = by_name[path.name]
        require(asset["size"] == path.stat().st_size, f"{path.name}: published size mismatch")
        require(asset["digest"] == "sha256:" + file_digest(path), f"{path.name}: published digest mismatch")
    note = (f"<!-- refreshed-build -->\n"
            f"下载包已更新 / Packages refreshed: [`{sha[:7]}`](https://github.com/{os.environ['GH_REPO']}/commit/{sha})"
            f" · [CI #{run_id}]({run['html_url']})\n<!-- /refreshed-build -->")
    body = re.sub(r"\n*<!-- refreshed-build -->.*?<!-- /refreshed-build -->", "", release["body"] or "", flags=re.S)
    Path("release-notes.md").write_text(body.rstrip() + "\n\n" + note + "\n", encoding="utf-8")
    gh("release", "edit", tag, "--notes-file", "release-notes.md")
    old_pattern = standard_zip_pattern(tag.removeprefix("v")) + r"(?:\.sha256)?"
    uploaded = {path.name for path in files}
    for asset in release["assets"]:
        if asset["name"] not in uploaded and re.fullmatch(old_pattern, asset["name"]):
            gh("release", "delete-asset", tag, asset["name"], "--yes")
    print(f"Updated {tag} with {len(files)} verified assets from {sha}. Tag unchanged.")


if __name__ == "__main__":
    main()
