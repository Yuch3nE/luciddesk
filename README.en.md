<div align="center">

<img src="docs/images/app-icon.png" width="128" height="128" alt="LucidDesk" />

# LucidDesk

[简体中文](README.md) · English

**Turn your Windows desktop into an organized workspace—on your own or with an AI agent.**

Desktop panels · Automatic classification · Folder panels · Everything search · Spacebar preview · Agent integration

[![License: MIT](https://img.shields.io/badge/License-MIT-2EA44F?style=flat-square&labelColor=374151)](LICENSE)
[![CI status](https://img.shields.io/github/actions/workflow/status/Yuch3nE/luciddesk/build.yml?style=flat-square&label=CI&labelColor=374151)](https://github.com/Yuch3nE/luciddesk/actions/workflows/build.yml)
[![Version: 0.32.0](https://img.shields.io/badge/Version-0.32.0-8250DF?style=flat-square&labelColor=374151)](CHANGELOG.en.md)
[![Windows: 10 / 11](https://img.shields.io/badge/Windows-10%20%2F%2011-0078D4?style=flat-square&labelColor=374151)](#compatibility)
[![Arch: x64](https://img.shields.io/badge/Arch-x64-64748B?style=flat-square&labelColor=374151)](docs/portable.md)

<a href="https://apps.microsoft.com/detail/9p8kdkpvhg9j?referrer=appbadge&amp;mode=full" target="_blank" rel="noopener noreferrer">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://get.microsoft.com/images/en-us%20light.svg" />
    <img src="https://get.microsoft.com/images/en-us%20dark.svg" width="200" alt="Get LucidDesk from Microsoft Store" />
  </picture>
</a>

**Free on Microsoft Store (recommended)** · [Other downloads](https://github.com/Yuch3nE/luciddesk/releases/latest)

[🌐 Website](https://luciddesk.bbkingdom365.com/) · [✨ Explore](https://luciddesk.bbkingdom365.com/features/) · [📖 User guide](https://luciddesk.bbkingdom365.com/guide/) · [📋 Changelog](CHANGELOG.en.md)

</div>

LucidDesk is a free, open-source, native desktop organizer for Windows. Group desktop icons into clean panels, sort new items automatically with classification rules, browse your favorite folders right on the desktop, and search or preview files in place—or let an AI agent inspect and organize your workspace safely through the built-in CLI.

![LucidDesk feature illustration: panel tabs, folder browsing, search and Agent integration](docs/images/overview.en.svg)

<sub>Feature illustration. See screenshots below for the actual interface.</sub>

[Get started](#getting-started) · [Features](#features) · [Screenshots](#screenshots) · [Upgrading](#upgrading-and-backups) · [FAQ](#troubleshooting)

## What’s new in 0.32.0

- **New Windows 11 file context menus** keep Cut, Copy and other everyday actions near the pointer in desktop panels, folder panels and search results. When the menu opens upward, the action row moves to the bottom. Apps such as OneDrive can group commands in their own submenus.
- **Arrange panels like browser tabs.** Press and hold a tab until it lifts, then reorder it, move it to another group or drop it on the desktop as a separate panel. Preview the contents as you drag and press `Esc` before releasing to cancel.
- **Per-panel settings** let you give a work folder a solid background or enlarge your favorite app icons while other settings stay in sync. Turn on **Expand on hover** to peek inside a collapsed panel.
- **New Liquid Glass material.** As you drag a panel, the glass edges bend and separate the colors of a still or live wallpaper. With local text colors enabled, even a single filename can appear black over a bright area and white over a dark one.
- **Follow wallpaper** lets panels switch between light and dark while Settings and standard menus follow Windows. You can also apply it to the entire app and pick your own accent color.
- **GPU acceleration is on by default.** Windows chooses the GPU automatically. On a multi-GPU system, you can select a specific GPU without restarting LucidDesk.

[See all changes in 0.32.0](CHANGELOG.en.md#0320--2026-12-29)

<a id="getting-started"></a>

## 🚀 Get started

We recommend **[installing LucidDesk from Microsoft Store](https://apps.microsoft.com/detail/9P8KDKPVHG9J)**. The Store handles installation and updates.

To choose an installation folder, run without installing, or take your settings with you, download one of these packages from [GitHub Releases](https://github.com/Yuch3nE/luciddesk/releases/latest).

| Package | Best for | Settings location |
| --- | --- | --- |
| Installer (`*-setup.exe`) | Guided setup with desktop and Start menu shortcuts plus an uninstall entry | `%LOCALAPPDATA%\LucidDesk` |
| Standard ZIP (`*-standard.zip`) | No installation, keeping settings separate from program files | `%LOCALAPPDATA%\LucidDesk` |
| Portable ZIP (`*-portable.zip`) | Carrying settings inside the app folder for easy portability | The `data` folder beside the app |

**Upgrading from 0.29.3?** The old updater may fail to close the app. Exit from the system tray and manually update once using the matching package. No uninstall is needed. Keep `data` for portable copies.

1. Open the Store edition from the Start menu. For GitHub downloads, run the installer or extract the entire ZIP and launch `luciddesk.exe`.
2. Right-click the LucidDesk icon in the Windows notification area, choose **New panel**, and drag desktop icons into it.
3. Drag the header to move a panel and its edges to resize it. Click **…** in the header (or right-click empty panel space) to adjust view, sorting, and icon arrangement.

To browse a folder directly on the desktop, choose **New folder panel…** from the tray menu. Closing Settings does not exit the app; choose **Exit LucidDesk** in the tray menu to quit.

See the [user manual](docs/usage.en.md) for everyday workflows, and the [online installation guide](https://luciddesk.bbkingdom365.com/installation/) for package and migration details.

<a id="features"></a>

## ✨ Features

| Feature | What you can do |
| --- | --- |
| Desktop panels and tabs | Group icons by project, merge or detach panels, and choose **Tab** or **Button** styling with **Fill** or **Left aligned** placement |
| Automatic classification | Sort new icons automatically by extension, keyword, regex, or icon type; includes built-in templates, a dedicated **Organize now** preview window, and **Undo last organization** |
| Arrangement and sorting | Use **Auto arrange icons**, **Align to grid**, or free placement; sort by name, modified date, type, or size |
| Per-panel settings | Open **… → Settings for this panel** to change the layout, choose a view (**Icons and names**, **Icons only**, or **List**), or override the theme and material independently. Set a custom icon size while keeping the arrangement in sync with global settings |
| Folder panels | Browse folders and subfolders directly on the desktop, syncing File Explorer's hidden-item and extension settings, with optional **Colored folder icon** headers and automatic refresh |
| Search and preview | Find local files with Everything and press Space to preview a selection with QuickLook or PowerToys Peek |
| Liquid Glass and text | Toggle static and live wallpaper refraction separately. Under **Settings → Theme & materials → Panel text**, choose **Wallpaper (Panel)** for one text color or **Wallpaper (Local)** to adapt each file name to its background |
| Context menu style | **Standard** uses the app theme at a fixed strength. Choose **Immersive** to match the panel’s background and text colors |
| Appearance and focus | Customize the accent color, materials, corners, fonts, bold titles and edge snapping. Lock panels, keep them on top, auto-collapse them or expand them on hover |
| GPU acceleration | On by default. In **Settings → General → Graphics**, let Windows choose the GPU, select one yourself, or turn acceleration off for CPU rendering |
| File context menus | Open a file with another app, compress it, or copy its path from the Windows 11 menu. Choose **Show more options** or hold **Shift** and right-click for the classic menu |
| Double-click to hide | Enable under **Settings → General → Desktop actions**, then double-click empty desktop space to hide or restore icons and panels |
| Start at sign-in | Manage startup in **Settings → General → Startup**. If Windows has disabled the entry, open Windows Startup Apps from there to re-enable it |
| Backup and restore | Back up settings and panel layouts automatically or manually, export copies, restore from history, and **Undo this restore** |
| Agents and CLI | Let an external AI agent inspect your workspace, preview organization or layout changes, and apply them safely—or automate panels and backups from scripts |

> [!NOTE]
> **Desktop panels and automatic classification only group icon references—they never move your files on disk.** Drag icons back to the desktop to remove them, and closing a panel never deletes files. File-menu actions such as Delete, Rename, and Cut—as well as dropping or pasting files into a folder panel—act on the real files.

### Search and preview

Both features are off by default and rely on separately installed tools:

| Feature | Setup |
| --- | --- |
| File search | Install and run Everything (version 1.4 or newer with IPC enabled), then turn it on in **Settings → Everything search** |
| Spacebar preview | Start QuickLook or enable Peek in PowerToys, then choose your app and enable preview under **Settings → File preview** |

These tools are not bundled with LucidDesk and may have higher Windows version requirements (for example, current [PowerToys](https://learn.microsoft.com/windows/powertoys/install) requires Windows 10 2004 or later, even though LucidDesk itself runs on 1809).

### Agents and the command line

Connect an external AI agent in two steps:

1. Open **Settings → General → Automation** and make sure **Allow CLI and Agent control** is on (enabled by default).
2. Click **Copy prompt** under **Set up Agent skills** and paste it into your agent to install or update the skill. The app verifies the bundled files before copying. Copying the prompt leaves the desktop unchanged.

After updating the app, repeat this step to update the agent's separate copy. You can also [copy the entire skill directory manually](skills/luciddesk-control/references/installation.md) or preview installation with the matching CLI using `skill install --dest <skills-parent> --dry-run --json`. Compare and back up any unversioned or locally modified copy first.

From the application folder, you can run read-only checks directly:

```powershell
.\luciddesk-cli.exe status --json
.\luciddesk-cli.exe pane list --json
```

Preview changes before applying them. For example, this previews creating a new panel without saving:

```powershell
.\luciddesk-cli.exe pane create --title "Work" --dry-run --json
```

- **Preview before applying:** Passing `--dry-run` returns a change summary and diff without touching your desktop; omitting `--dry-run` previews and applies right away.
- **Ready out of the box:** Includes structured JSON output and optional diagnostic logs, with no built-in LLM or API keys required in LucidDesk.
- **Safety and privacy:** See the [CLI quick start](docs/cli.md#english-quick-start) for full commands and recovery guidance, or the [bundled skill](skills/luciddesk-control/SKILL.md) for agent integration. External agents may send filenames and paths to their providers; see the [privacy policy](PRIVACY.en.md).

<a id="screenshots"></a>

## 📸 Screenshots

Select **Light** or **Dark** to open the full-size screenshot (1920 × 1080).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="screenshot/en/pane.webp" />
  <img src="screenshot/en/pane-light.webp" width="100%" alt="Desktop panels with tools, quick access, local search and project files" />
</picture>

<p align="center"><strong>Desktop overview</strong> · <a href="screenshot/en/pane-light.webp">Light</a> · <a href="screenshot/en/pane.webp">Dark</a></p>

<table>
  <tr>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/en/folder.webp" />
        <img src="screenshot/en/folder-light.webp" width="100%" alt="Project folders in icon and list views" />
      </picture><br />
      <strong>Folder panels</strong> · <a href="screenshot/en/folder-light.webp">Light</a> · <a href="screenshot/en/folder.webp">Dark</a>
    </td>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/en/search.webp" />
        <img src="screenshot/en/search-light.webp" width="100%" alt="Local file search results for Design" />
      </picture><br />
      <strong>Everything search</strong> · <a href="screenshot/en/search-light.webp">Light</a> · <a href="screenshot/en/search.webp">Dark</a>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/en/setting.webp" />
        <img src="screenshot/en/setting-light.webp" width="100%" alt="Theme settings with all five materials, the Liquid Glass preview and effect strength slider" />
      </picture><br />
      <strong>Theme &amp; materials</strong> · <a href="screenshot/en/setting-light.webp">Light</a> · <a href="screenshot/en/setting.webp">Dark</a>
    </td>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/en/folder-settings.webp" />
        <img src="screenshot/en/folder-settings-light.webp" width="100%" alt="Folder navigation, views and list columns" />
      </picture><br />
      <strong>Folder panel settings</strong> · <a href="screenshot/en/folder-settings-light.webp">Light</a> · <a href="screenshot/en/folder-settings.webp">Dark</a>
    </td>
  </tr>
</table>

### Compare panel materials

The desktop overview uses Acrylic, the default. The four examples below keep the layout and wallpaper the same. You can also [switch materials on the website](https://luciddesk.bbkingdom365.com/#screenshots) to compare desktop, folder and search panels.

<table>
  <tr>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/en/liquid-glass.webp" />
        <img src="screenshot/en/liquid-glass-light.webp" width="100%" alt="Liquid Glass panels refract the blue wallpaper along their edges" />
      </picture><br />
      <strong>Liquid Glass</strong> · <a href="screenshot/en/liquid-glass-light.webp">Light</a> · <a href="screenshot/en/liquid-glass.webp">Dark</a>
    </td>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/en/solid.webp" />
        <img src="screenshot/en/solid-light.webp" width="100%" alt="Solid panels at the default 85% opacity" />
      </picture><br />
      <strong>Solid</strong> · <a href="screenshot/en/solid-light.webp">Light</a> · <a href="screenshot/en/solid.webp">Dark</a>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/en/mica.webp" />
        <img src="screenshot/en/mica-light.webp" width="100%" alt="Mica panels with a subtle tint from the wallpaper" />
      </picture><br />
      <strong>Mica</strong> · <a href="screenshot/en/mica-light.webp">Light</a> · <a href="screenshot/en/mica.webp">Dark</a>
    </td>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/en/mica-alt.webp" />
        <img src="screenshot/en/mica-alt-light.webp" width="100%" alt="Mica Alt panels with a deeper wallpaper tint" />
      </picture><br />
      <strong>Mica Alt</strong> · <a href="screenshot/en/mica-alt-light.webp">Light</a> · <a href="screenshot/en/mica-alt.webp">Dark</a>
    </td>
  </tr>
</table>

<sub>Mica and Mica Alt require Windows 11. These examples simulate wallpaper blur. The effect varies with your wallpaper and system settings.</sub>

<a id="upgrading-and-backups"></a>

## 🔄 Upgrading and backups

Before upgrading, save a backup in **Settings → Backup & restore**.

**Microsoft Store** manages updates for the Store edition. Select **Settings → About → View in Microsoft Store** to open the listing.

**GitHub editions** support manual and automatic update checks in **Settings → About**. Select **View update** to read the release notes, then choose **Download update**. Once LucidDesk verifies the package, choose **Install and restart**. To upgrade manually, follow the steps for your package below.

- **Installer:** Exit the app and run the new installer using the same install scope and folder.
- **Standard ZIP:** Exit the app and replace all program files; your settings directory stays intact.
- **Portable:** Exit the app and replace program files while keeping the `data` folder and extensionless `portable` marker.

**Backups contain settings and panel layouts, not your original files.** When moving to another PC, transfer the referenced files separately. See [backup and restore](docs/usage.en.md#backup-and-restore).

<a id="languages"></a>
<a id="compatibility"></a>

## 🖥️ System and languages

| Environment | Support |
| --- | --- |
| Windows 11 x64 | All five materials, including Mica and Mica Alt |
| Windows 10 1809+ x64 | Supported (community-verified) with Solid, Acrylic, and Liquid Glass |
| ARM64 / Remote Desktop | Not fully validated |

Includes 7 interface languages: 简体中文, 繁體中文, English, 日本語, 한국어, Deutsch, and Русский. Follows your Windows display language by default (falling back to English) and switches immediately under **Settings → General → Language**.

<a id="troubleshooting"></a>

## 💬 FAQ

<details>
<summary>Panels take a long time to appear after sign-in</summary>

LucidDesk waits for the Windows desktop to finish loading and connects automatically, reconnecting if Explorer restarts. Connection warnings are held back for the first 30 seconds after startup or a disconnect. If the app is running without panels, check **Desktop connection** and copy diagnostics in **Settings → About**. If the tray icon is also missing, check Task Manager—Windows may delay startup apps on its own.

</details>

<details>
<summary>Icons take a long time to update after dragging</summary>

Desktop panels only change icon grouping and should update right away, whereas dropping files into a folder panel copies real files and depends on file size and disk speed. If a desktop panel shows an unexpected delay, check **Desktop connection** in **Settings → About** and report the drag direction, panel type, wait time, and diagnostics.

</details>

<details>
<summary>Icons and panels disappeared</summary>

Click the tray icon to show all panels. If **Double-click to hide desktop** is enabled, double-click empty desktop space again to restore them.

</details>

<details>
<summary>Desktop panels cannot connect</summary>

Check **Desktop connection** in **Settings → About** and click **Reconnect**, and make sure no other desktop organizer is running. LucidDesk retries automatically if Explorer restarts; if it stays disconnected, click **Copy diagnostics** to include with your report.

</details>

<details>
<summary>How do I report a problem?</summary>

Open an [issue](https://github.com/Yuch3nE/luciddesk/issues) with steps to reproduce, expected vs. actual behavior, and diagnostics from **Settings → About → Copy diagnostics**. Include a screenshot and display scaling for UI issues, and remove personal paths or sensitive filenames before sharing.

</details>

<a id="documentation"></a>

## 📚 More help

[User manual](docs/usage.en.md) · [CLI quick start](docs/cli.md#english-quick-start) · [Changelog](CHANGELOG.en.md) · [Privacy policy](PRIVACY.en.md) · [Documentation index](docs/README.md) (Chinese)

<a id="build-from-source"></a>
<a id="contributing"></a>

## 🤝 Development and contributions

Bug reports, feature suggestions, translation improvements, and pull requests are welcome. Read the [contribution guide](CONTRIBUTING.en.md) before getting started.

LucidDesk is built with Rust, Win32, and Direct2D. See the [build guide](docs/development/build.md) for compilation and packaging, [development documentation](docs/development/README.md) for architecture and validation, and [website documentation](website/README.md) for site maintenance (technical guides are in Chinese).

Author: **Yuchen95**.

<a id="friends"></a>

## 🔗 Friends

[Linux DO](https://linux.do/)

<a id="license"></a>

## 📄 License

LucidDesk is licensed under the [MIT License](LICENSE). Third-party dependencies retain their respective licenses.
