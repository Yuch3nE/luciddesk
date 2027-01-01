<!-- release-doc-version: 0.36.0 -->

# LucidDesk Privacy Policy

[简体中文](PRIVACY.md) · English

Last updated: November 30, 2026 · Maintainer: Yuchen95

This Privacy Policy explains how LucidDesk reads, stores, and handles your data. It applies to the official installer, standard ZIP, and portable builds (as well as MSI / MSIX packages built from the official source). Third-party modified builds may behave differently.

## 1. Data stored locally

LucidDesk **requires no account, contains no ads or usage analytics, and never uploads crash reports automatically**. Desktop organization, folder browsing, and layout saving all happen locally on your computer.

To provide its features, the app reads or stores the following information on your device:

| Information | Purpose |
| --- | --- |
| Interface language, theme, materials, shortcuts, and external tool paths | Remember your preferences |
| Panel names, positions, sizes, folder paths, and desktop icon grouping | Restore your desktop panels and layout |
| File names, attributes, thumbnails, and icons | Browse, search, and display files |
| Windows version, app version, and desktop connection diagnostics | Troubleshooting; exported only if you choose to copy or share them |
| Settings and panel layout backups | Restore configuration and layouts (original files are not included) |

- **Where data is stored:** Installed and standard ZIP builds store data in `%LOCALAPPDATA%\LucidDesk` by default. Portable builds store data in the `data` folder beside the app (you can also override the location with the `LUCIDDESK_DATA_DIR` environment variable). See the [user manual](docs/usage.en.md#backup-and-restore) for backup details. These files and backups may contain local file paths, and they are never uploaded automatically to the maintainer.
- **How files are handled:** Desktop panels and automatic classification store icon grouping references only and never move your original files on disk. Real files are modified only when you explicitly delete, rename, cut, paste, or drop/paste files into a folder panel.
- **Sign-in startup entries:** When you turn on **Settings → General → Start at sign-in** in the installer or portable build, LucidDesk writes its executable path and startup arguments under `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run` and removes its entry when turned off. The app reads Windows `StartupApproved\Run` status to detect whether Windows disabled startup, without modifying Windows disable records. Uninstalling the installer build removes its startup entry for the current user; turn off **Start at sign-in** before deleting or moving a portable folder. In MSIX builds, sign-in startup is managed natively by Windows without writing to the `Run` registry key.

## 2. Network access and third-party tools

- **MSIX updates:** LucidDesk does not query CNB, GitHub or the LucidDesk website for updates. Microsoft Store manages updates for Store installations. Selecting **View in Microsoft Store** opens the LucidDesk listing and falls back to the Microsoft website if the Store cannot be launched. For sideloaded packages, use the original installation source.
- **Non-MSIX updates:** **Automatically check for updates** is on by default and can be turned off anytime in **Settings → About**. When enabled, LucidDesk checks shortly after startup and every six hours thereafter. You can also click **Check for updates**. Auto requests the release manifest over HTTPS from CNB and GitHub in parallel. If GitHub lacks `version.json`, the app tries the GitHub Releases API. For a new version, it retrieves package metadata and the SHA-256 file. On the automatic route, LucidDesk also requests `https://luciddesk.bbkingdom365.com/release.json` in parallel during the package check. Once the source metadata and checksum are available, LucidDesk waits up to 2 more seconds for the website to respond. If the website responds with a matching version, the package file name, size, and SHA-256 are cross-checked and any mismatch stops the update; if the website is unavailable or times out, verification proceeds with the download source's checksum files, and the file is not requested again during download or installation. Selecting CNB or GitHub manually limits update requests to that source. Requests use a `User-Agent` containing the app name and version. No settings, layouts, search terms, or personal files are sent, and versions are compared locally. Selecting **View update** fetches release notes for that version from the update source. **Download update** downloads the matching package over HTTPS, checks its SHA-256 locally, and asks for confirmation before closing, installing, and restarting.
- **External links:** Selecting **Project resources → Changelog** or another web link opens your default browser, which is governed by that website’s and your browser’s privacy settings. See the [GitHub Privacy Statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement) for how GitHub processes web requests.
- **Search and preview tools:** When you enable Everything search or PowerToys Peek / QuickLook preview, LucidDesk sends your search query or selected file path to that local tool, which handles it under its own settings. Windows File Explorer, third-party context-menu extensions, network shares, and cloud-synced folders are likewise governed by their own policies. Installs or updates via Microsoft Store are subject to the [Microsoft Privacy Statement](https://privacy.microsoft.com/privacystatement).

## 3. Command line (CLI) and external AI agents

- `luciddesk-cli.exe` communicates only locally with the running LucidDesk app to read panels, file names, paths, and settings, or to perform organization and backup actions you request.
- LucidDesk **does not include any built-in AI model or chat service**. If you connect an external AI agent, that agent may send queried panel names, file names, paths, or layout details to its provider according to the agent’s own configuration and privacy policy. Setting up or exporting the bundled agent skill does not connect to any service or authorize desktop changes.
- Turning off **Allow CLI and Agent control** in **Settings → General → Automation** blocks any subsequent CLI or agent access immediately, though it cannot undo completed actions or retrieve data already sent to an external agent. Backups created or exported via CLI may include local paths—review them before sharing.

## 4. Diagnostics and information you share

- Diagnostics and debug logs stay on your device. By default, LucidDesk writes essential local error logs and keeps a bounded history for the current session. Raising the log level or enabling tracing captures more detail, and crash or error logs may include local paths or stack details. **LucidDesk never sends logs or crash reports automatically.**
- Information you copy with **Settings → About → Status → Copy diagnostics** or post to public GitHub Issues—such as logs, screenshots, or config files—becomes visible to others. **Before sharing publicly, remove your Windows username, personal file paths, sensitive file names, and anything else you want to keep private.**

## 5. Retention and deletion

- You control your local settings, workspace layouts, and backups. Automatic backups keep the latest 10 snapshots by default (adjustable in **Settings → Backup & restore**); manual backups and exported copies remain yours to manage. To delete all local data, exit LucidDesk (back up anything you need first) and delete its data folder.
- **Uninstalling:** The EXE uninstaller keeps your configuration by default; uncheck **Keep user settings** to remove the current account’s default data folder (`%LOCALAPPDATA%\LucidDesk`). The MSI uninstaller always keeps user settings—delete `%LOCALAPPDATA%\LucidDesk` manually if you want a full cleanup. Custom data folders, portable `data` directories, other user accounts’ data, and manually exported backups must be removed manually. Windows application history, system caches, and data held by third-party services are not removed by the LucidDesk uninstaller.

## 6. Contact and changes

If you have questions about this policy, please open an issue on [GitHub Issues](https://github.com/Yuch3nE/luciddesk/issues)—do not include sensitive personal data in public threads. This policy is updated alongside product changes, with the latest text and revision history maintained in this repository.
