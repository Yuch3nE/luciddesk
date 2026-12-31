# Contributing

[简体中文](CONTRIBUTING.md) · English

Contributions to LucidDesk are welcome—whether through bug reports, feature proposals, UI translations, documentation improvements, or pull requests. Please search existing [issues](https://github.com/Yuch3nE/luciddesk/issues) and [pull requests](https://github.com/Yuch3nE/luciddesk/pulls) first to avoid duplicate work. For usage questions, see the [user manual](docs/usage.en.md); for codebase internals, start with the [development documentation](docs/development/README.md) (detailed developer guides are currently in Chinese).

## 1. Reporting bugs and proposing features

### Bug reports
To help maintainers and contributors reproduce the issue quickly, please include:
- **Environment:** Windows build number (from `winver`), LucidDesk version, and package type (installer, standard ZIP, portable ZIP, or MSIX).
- **Steps to reproduce:** Minimal reproduction steps, expected vs. actual behavior, and whether the issue occurs consistently.
- **Evidence:** Complete error messages and screenshots where helpful. For visual issues, include monitor layout, DPI scaling, app theme, and window material.
- **Related context:** For search, preview, or context-menu issues, list Everything / preview tool versions or third-party Shell extensions; for upgrade issues, include both versions and the installation method.

Use **Settings → About → Copy diagnostics** to gather environment details. For crash or data issues, share minimal reproducible test data and sanitized logs—**never upload private workspace databases, configs containing personal paths, unredacted crash dumps, sensitive screenshots, or credentials** (see the [Privacy Policy](PRIVACY.en.md)).

### Feature proposals
Describe the real-world workflow, what feels difficult today, and the behavior you want. For larger features, architectural changes, or data-compatibility changes, open an issue to discuss scope first. Small bug fixes, translation refinements, and documentation improvements can go straight into a pull request.

## 2. Translations and documentation

- **Interface localization:** UI strings live in `app/locales/` as Fluent `.ftl` files across 7 languages. Before editing or adding strings, review the [localization guide](docs/development/localization.md) (Chinese) and keep message keys, placeholders, and terminology consistent.
- **Documentation:** User-facing guides live in the repository root and `docs/`; developer notes live in `docs/development/`. When updating docs, verify commands, file paths, and local links against the actual implementation.

## 3. Setting up a development environment

Building and testing require **Windows x64**, **PowerShell 7 (`pwsh`)**, `rustup`, Visual Studio C++ Build Tools, and the Windows SDK. `rust-toolchain.toml` pins the Rust version, and the repository script selects the Windows MSVC toolchain and SDK. See the [build guide](docs/development/build.md) for complete setup details.

Clone the repository and build from the root directory:

```powershell
git clone https://github.com/Yuch3nE/luciddesk.git
cd luciddesk
.\tools\use-windows-toolchain.ps1
cargo build -p luciddesk -p luciddesk-explorer --locked
```

After a successful build, exit any running LucidDesk instance and launch the development build with an isolated data directory so it does not overwrite your personal desktop layout:

```powershell
$previousDataDirectory = $env:LUCIDDESK_DATA_DIR
try {
    $env:LUCIDDESK_DATA_DIR = Join-Path $PWD 'target\dev-data'
    Start-Process -FilePath '.\target\debug\luciddesk.exe' -WindowStyle Hidden -Wait
} finally {
    $env:LUCIDDESK_DATA_DIR = $previousDataDirectory
}
```

> [!IMPORTANT]
> - This script waits for the debug app to exit before restoring your terminal’s environment variable. `LUCIDDESK_DATA_DIR` isolates settings and the workspace database only—**it does not isolate Windows Explorer or real file operations**, and launching a second copy still activates the existing instance.
> - `luciddesk.exe` and `luciddesk_explorer.dll` must come from the same build and sit in the same folder.
> - Native desktop tests interact with your live Explorer session. Run them in an environment where interruption is safe, back up any layouts or files you care about beforehand, and restore state afterward.

## 4. Finding your way in the codebase

| Area of change | Read first |
| --- | --- |
| Module boundaries, IPC, and process lifecycle | [Architecture](docs/development/architecture.md), [directory structure](docs/development/structure.md) |
| Win32 handles, COM apartments, and shutdown | [Rust API and resource lifetimes](docs/development/rust-api-review.md) |
| Settings storage, SQLite migrations, and backups | [Configuration and workspace storage](docs/development/storage.md) |
| Translations, language switching, and fonts | [Localization](docs/development/localization.md) |
| Settings UI components, materials, and Direct2D rendering | [Settings components](docs/development/settings-components.md), [rendering](docs/development/rendering.md) |

- Match local code style, Clippy rules, and module ownership boundaries.
- Update generated Win32 bindings via the binding generator rather than editing generated files by hand.
- Keep diagnostic and release outputs in separate target directories so binaries, DLLs, and PDB symbols never get mixed.

## 5. Validating your changes

Run checks matching what you changed—documentation-only PRs do not need a full Rust build. Common entry points (add `--offline` if dependencies are already cached):

```powershell
cargo check --workspace --all-targets --locked
cargo test -p luciddesk-core -p luciddesk-storage --lib --locked
python tools/validation/check-locales.py
python -m unittest discover -s tools/validation -p "test_*.py"
cargo test -p luciddesk --bin luciddesk i18n::tests --locked
```

| Scope | What to verify |
| --- | --- |
| Documentation | Matches implementation; valid commands, paths, local links, and anchors |
| Models and storage | Valid and invalid inputs, state preservation, failed-save handling, and compatibility boundaries |
| Translations and settings | Matching keys and placeholders, language switching, long text, font fallback, and DPI scaling |
| UI and Explorer | Real mouse/keyboard input, cancellation, focus, third-party extensions, and actual file results |
| Lifecycles | Clean exit, Explorer restart reconnection, abnormal recovery, and Explorer DLL unloading |
| Packaging and installers | Same-build provenance, signed manifests, upgrades, uninstall, and user data retention |

> [!NOTE]
> - Run native window tests serially or in isolated processes as documented in the [validation guide](docs/development/validation.md); ignored interactive tests must be invoked explicitly.
> - Always confirm that test filters actually matched and ran tests—a zero-test exit code `0` does not verify behavior.
> - Build CI does not cover all live desktop interactions. Build CI runs by default only on tag pushes or manual triggers (`workflow_dispatch`), and does not run automatically on pull requests or ordinary branch pushes; an absence of CI errors does not mean checks passed.

When reporting validation results, state the exact commands run, observed outcomes, and uncovered scenarios, separating environment blockers, failures, and skipped checks. Offscreen snapshots do not replace live first-frame and input checks, and killing the main process does not validate a real crash path.

## 6. Submitting a pull request

Keep each pull request focused on a single problem and describe the final change clearly:
1. **Context:** The user-facing issue or specific trigger being addressed.
2. **Behavior & design:** What changed and any notable design tradeoffs.
3. **Validation:** Commands executed, results, and remaining limitations (include before/after screenshots for UI changes).
4. **Links & compatibility:** Related issues and any configuration, database, or protocol compatibility impact.

Before opening your PR:
- **Keep the diff clean:** Exclude unrelated formatting, temporary logs, build/test artifacts, personal data, certificates, and private keys. Make sure you have rights to contribute all code and assets under the [MIT License](LICENSE) and third-party licenses.
- **Keep docs and locales in sync:** Update both [user manuals](docs/usage.en.md) for user-visible behavior changes and the relevant development guide for engineering constraints (avoid recording temporary debugging trails in long-term docs). Update all 7 locale files and verify placeholders and layouts for UI string changes.
- **Versioning and changelogs:** Pull requests generally do not need to bump the app version per commit. If adding user-facing release notes, follow the existing structure in [CHANGELOG.md](CHANGELOG.md) and [CHANGELOG.en.md](CHANGELOG.en.md); see the [build guide](docs/development/build.md#版本编号) for versioning rules.
- **Commits and reviews:** Conventional Commit prefixes (`feat`, `fix`, `docs`, `test`, `build`, `ci`, etc.) are recommended. Address review feedback with clear explanations, reproductions, or updates, and keep the PR summary and test results current. Keep discussions respectful and focused on evidence.
