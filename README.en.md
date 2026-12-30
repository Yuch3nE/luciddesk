<div align="center">

<img src="docs/images/app-icon.png" width="96" height="96" alt="LucidDesk" />

# LucidDesk

**A clear desktop. A clearer mind.** — Free, open-source native desktop organizer for Windows, solo or with an AI agent.

[简体中文](README.md) · English

[![License: MIT](https://img.shields.io/badge/License-MIT-2EA44F?style=flat-square&labelColor=1F2937)](LICENSE)
[![CI status](https://img.shields.io/github/actions/workflow/status/Yuch3nE/luciddesk/build.yml?style=flat-square&label=CI&labelColor=1F2937)](https://github.com/Yuch3nE/luciddesk/actions/workflows/build.yml)
[![Version: 0.33.0](https://img.shields.io/badge/Version-0.33.0-2563EB?style=flat-square&labelColor=1F2937)](CHANGELOG.en.md)
[![Windows: 10 / 11](https://img.shields.io/badge/Windows-10%20%2F%2011-0078D4?style=flat-square&labelColor=1F2937)](#compatibility)
[![Arch: x64](https://img.shields.io/badge/Arch-x64-64748B?style=flat-square&labelColor=1F2937)](docs/portable.md)

<p>
  <a href="https://apps.microsoft.com/detail/9p8kdkpvhg9j?referrer=appbadge&amp;mode=full" target="_blank" rel="noopener noreferrer">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://get.microsoft.com/images/en-us%20light.svg" />
      <img src="https://get.microsoft.com/images/en-us%20dark.svg" width="188" alt="Get LucidDesk from Microsoft Store" />
    </picture>
  </a>
</p>

<p>
  <a href="https://luciddesk.bbkingdom365.com/#download"><strong>Direct download</strong></a> ·
  <a href="https://github.com/Yuch3nE/luciddesk/releases/latest">GitHub Releases</a> ·
  <a href="https://luciddesk.bbkingdom365.com/">Website</a> ·
  <a href="https://luciddesk.bbkingdom365.com/features/">Features</a> ·
  <a href="https://luciddesk.bbkingdom365.com/gallery/">Gallery</a> ·
  <a href="https://luciddesk.bbkingdom365.com/guide/">Guide</a> ·
  <a href="CHANGELOG.en.md">Changelog</a>
</p>

<br />

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="screenshot/en/liquid-glass.webp" />
  <img src="screenshot/en/liquid-glass-light.webp" width="100%" alt="LucidDesk Liquid Glass desktop preview" />
</picture>

<sub>Liquid Glass live preview (adapts to your GitHub theme) · <a href="screenshot/en/liquid-glass-light.webp">Light</a> · <a href="screenshot/en/liquid-glass.webp">Dark</a> · <a href="https://luciddesk.bbkingdom365.com/gallery/">Compare all 5 materials in the Gallery →</a></sub>

</div>

<br />

**LucidDesk** is built natively with **Rust, Win32, and Direct2D**—no account, no ads, and no telemetry. Group scattered desktop icons into Liquid Glass, Acrylic, or Mica panels, keep favorite folders, Everything search, and Spacebar previews within reach, or connect an external AI agent to inspect and preview layout changes before applying them safely.

> [!NOTE]
> **Original files stay untouched on disk.** Desktop panels and automatic classification only store icon references—drag icons back to the desktop anytime, and closing a panel never deletes files. Only explicit file-menu actions (Delete, Rename, Cut) or dropping/pasting into a folder panel act on real files.

<a id="whats-new-in-0330"></a>

## What’s new in 0.33.0

- **Choose an update source.** Standalone builds check CNB and GitHub in parallel by default, preferring the newer stable release and then the faster response. You can also pick a source manually or copy each package’s SHA-256 from the website.
- **Redesigned About page.** See your edition and desktop connection status in one place. Standalone builds also show when LucidDesk last checked for updates. Select **View release notes** to read the installed version’s notes offline.
- **Liquid Glass material:** Refracts static or live wallpapers along panel edges with subtle glass highlights; with local text colors enabled, even a single filename adapts between black and white across bright and dark patches.
- **Browser-style tab dragging:** Press and hold a tab until it lifts to reorder it, merge it into another panel, or detach it onto the desktop—with live preview and `Esc` to cancel anytime.
- **New Windows 11 file context menus:** Keeps Cut, Copy, and everyday actions right beside the pointer across desktop panels, folder panels, and search results, shifting the action bar to the bottom when opening upward and supporting app submenus like OneDrive.
- **Per-panel settings & expand on hover:** Override material, theme, view, or scale per panel while keeping other options synced with global defaults; enable **Expand on hover** to peek inside collapsed panels.
- **Follow wallpaper & custom accent color:** Adapt panels alone to your wallpaper’s brightness (while Settings and standard menus follow Windows), or switch the entire app together with your own accent color.
- **Performance and compatibility.** LucidDesk uses less memory and opens file menus faster after idle periods. Restoring Settings no longer flashes the old background, and panels stay visible when you show the desktop on Windows 10.

Full release notes: [0.33.0 Changelog](CHANGELOG.en.md#0330--2026-12-30)

<a id="getting-started"></a>

## Get started

We recommend **[installing LucidDesk from Microsoft Store](https://apps.microsoft.com/detail/9P8KDKPVHG9J)** for automatic installation and updates.

To pick an install folder, run without installing, or carry settings with you, download a standalone build from our **[website (CNB or GitHub)](https://luciddesk.bbkingdom365.com/#download)** or **[GitHub Releases](https://github.com/Yuch3nE/luciddesk/releases/latest)**:

| Package | Best for | Settings location |
| :--- | :--- | :--- |
| **Installer** (`*-setup.exe`) | Guided setup with Start menu shortcuts and an uninstall entry | `%LOCALAPPDATA%\LucidDesk` |
| **Portable ZIP** (`*-portable.zip`) | Extract and run with settings carried alongside the app | `data` folder beside the app |
| **Standard ZIP** (`*-standard.zip`) | No installation, keeping settings separate from program files | `%LOCALAPPDATA%\LucidDesk` |

1. **Launch:** Open the Store edition from the Start menu, or run the installer / extract the entire ZIP and launch `luciddesk.exe`.
2. **Create a panel:** Right-click the LucidDesk tray icon near the clock, choose **New panel** (or **New folder panel…**), and drag desktop icons in.
3. **Customize:** Drag the header to move and edges to resize; click **…** in the header (or right-click empty space) for view, sorting, and per-panel appearance.

> Closing Settings does not quit LucidDesk—use **Exit LucidDesk** in the tray menu. See the [user manual](docs/usage.en.md) and [online installation guide](https://luciddesk.bbkingdom365.com/installation/).

<details>
<summary>Upgrading from 0.29.3? Expand for the one-time manual update note</summary>

The older updater may fail to close the app cleanly or miss the renamed standard ZIP. Choose **Exit LucidDesk** from the system tray first, then manually update once with the matching package format (no uninstall needed; keep `data` and the extensionless `portable` marker for portable copies).

</details>

<a id="features"></a>

## Features

### Desktop panels & auto-classification
- **Panels & tabs:** Group icons by project, merge or detach tabs freely, and choose **Tab** or **Button** styles with **Fill** or **Left aligned** placement.
- **Automatic classification** groups new icons by extension, keyword, regex or icon type. Start with one of seven templates and select **Test rule** to see examples before saving. Use **Organize now** to preview proposed changes for existing icons and undo the last batch.
- **Flexible views & sorting:** Switch between **Icons and names**, **Icons only** (Small / Medium / Large), and **List** views with auto-arrange, grid snap, free placement, and sorting.

### Folders, search & quick preview
- **Folder panels:** Pin favorite directories onto the desktop to browse subfolders, syncing File Explorer’s hidden-item and extension settings with optional colored folder headers and auto-refresh.
- **Everything search:** Connect to local Everything 1.5 / 1.4 with incremental background refresh, full query syntax, `Ctrl + Enter` folder jump, and path copy.
- **Spacebar quick preview:** Press Space on any selected file to preview with **QuickLook** or **PowerToys Peek**.

### Native materials & focus
- **Five window materials:** Liquid Glass (static/live wallpaper refraction), Acrylic, Mica, Mica Alt, and custom Solid colors—overridable per panel.
- **Adaptive text** uses wallpaper brightness to choose text colors with **Auto · Panel** or **Auto · Local**. You can also enable **Text contrast backing**. Context menus support **Standard** and **Immersive** styles.
- **Focus & Windows integration:** Double-click to hide desktop, panel lock, always-on-top, auto-collapse, expand on hover, Windows 11 menus, GPU acceleration, and startup management.

### Backups & lightweight design
- **Automatic & manual backups:** Snapshot settings and layouts on change, export copies, restore from history, and **Undo this restore** anytime.
- **Native & private:** Built with Rust, Win32, and Direct2D, with 7 UI languages and zero accounts, ads, or telemetry.

<details>
<summary>View feature overview diagram &amp; setup notes for search and preview</summary>

<br />

![LucidDesk feature illustration: panel tabs, folder browsing, search and Agent integration](docs/images/overview.en.svg)

Everything search and Spacebar preview are off by default and rely on separately installed tools with their own OS requirements (for example, current [PowerToys](https://learn.microsoft.com/windows/powertoys/install) requires Windows 10 2004+):

| Feature | Setup |
| :--- | :--- |
| **Everything search** | Install and run Everything (1.4+ with IPC enabled), then enable under **Settings → Everything search** |
| **Spacebar preview** | Start QuickLook or enable PowerToys Peek, then choose your app under **Settings → File preview** |

</details>

<a id="agents-and-the-command-line"></a>

## Agents and the command line

No built-in LLM or API keys required—connect your external AI agent to inspect, preview, and organize your desktop safely:

1. Open **Settings → General → Automation** and confirm **Allow CLI and Agent control** is enabled (on by default).
2. Click **Copy prompt** under **Set up Agent skills** and send it to your agent to install or update the `luciddesk-control` skill (files are verified before copying; copying changes nothing on your desktop).

Use the terminal to list panels or preview a change.

```powershell
.\luciddesk-cli.exe status
.\luciddesk-cli.exe pane list
.\luciddesk-cli.exe pane create --title "Work" --agent
```

- **Find commands.** Run `pane` to browse commands or `pane update --help` for arguments and examples.
- **Preview changes.** `--agent` returns JSON with compact lists and stops at preview for shortcuts. Review the diff and follow the [CLI guide](docs/cli.md#english-quick-start) to submit. Scripts can still use `--json` for full output. Include `--dry-run` with `--json` to preview a shortcut without submitting it.
- **Updating & manual setup** — Use **Copy prompt** again after upgrading, or preview the update offline with `skill install --dest <skills-parent> --agent`. Compare and back up copies with local edits or no manifest first. See the [installation guide](skills/luciddesk-control/references/installation.md).
- **Docs & privacy:** See the [CLI quick start](docs/cli.md#english-quick-start) and [bundled skill](skills/luciddesk-control/SKILL.md). External agents may send queried filenames and paths to their provider; see the [privacy policy](PRIVACY.en.md).

<a id="screenshots"></a>

## Gallery

All screenshots automatically adapt to your GitHub light/dark theme. Click **Light** or **Dark** for full **1920 × 1080** resolution, or open the **[online Gallery](https://luciddesk.bbkingdom365.com/gallery/)** to compare all 5 materials across 5 scenes live.

<table>
  <tr>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/en/pane.webp" />
        <img src="screenshot/en/pane-light.webp" width="100%" alt="Desktop overview with Acrylic material" />
      </picture><br />
      <strong>Desktop overview (Acrylic)</strong> · <a href="screenshot/en/pane-light.webp">Light</a> · <a href="screenshot/en/pane.webp">Dark</a>
    </td>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/en/folder.webp" />
        <img src="screenshot/en/folder-light.webp" width="100%" alt="Folder panels in icon and list views" />
      </picture><br />
      <strong>Folder panels</strong> · <a href="screenshot/en/folder-light.webp">Light</a> · <a href="screenshot/en/folder.webp">Dark</a>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/en/search.webp" />
        <img src="screenshot/en/search-light.webp" width="100%" alt="Everything search panel" />
      </picture><br />
      <strong>Everything search</strong> · <a href="screenshot/en/search-light.webp">Light</a> · <a href="screenshot/en/search.webp">Dark</a>
    </td>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/en/setting.webp" />
        <img src="screenshot/en/setting-light.webp" width="100%" alt="Theme and materials settings" />
      </picture><br />
      <strong>Theme &amp; materials</strong> · <a href="screenshot/en/setting-light.webp">Light</a> · <a href="screenshot/en/setting.webp">Dark</a>
    </td>
  </tr>
</table>

<details>
<summary>More materials &amp; settings screenshots (Mica · Mica Alt · Solid · Folder settings)</summary>

<br />

<table>
  <tr>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/en/mica.webp" />
        <img src="screenshot/en/mica-light.webp" width="100%" alt="Mica panel material" />
      </picture><br />
      <strong>Mica</strong> · <a href="screenshot/en/mica-light.webp">Light</a> · <a href="screenshot/en/mica.webp">Dark</a>
    </td>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/en/mica-alt.webp" />
        <img src="screenshot/en/mica-alt-light.webp" width="100%" alt="Mica Alt panel material" />
      </picture><br />
      <strong>Mica Alt</strong> · <a href="screenshot/en/mica-alt-light.webp">Light</a> · <a href="screenshot/en/mica-alt.webp">Dark</a>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/en/solid.webp" />
        <img src="screenshot/en/solid-light.webp" width="100%" alt="Solid panel material" />
      </picture><br />
      <strong>Solid</strong> · <a href="screenshot/en/solid-light.webp">Light</a> · <a href="screenshot/en/solid.webp">Dark</a>
    </td>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/en/folder-settings.webp" />
        <img src="screenshot/en/folder-settings-light.webp" width="100%" alt="Folder panel settings" />
      </picture><br />
      <strong>Folder panel settings</strong> · <a href="screenshot/en/folder-settings-light.webp">Light</a> · <a href="screenshot/en/folder-settings.webp">Dark</a>
    </td>
  </tr>
</table>

<sub>Mica and Mica Alt require Windows 11; actual appearance varies with your wallpaper and system settings.</sub>

</details>

<a id="upgrading-and-backups"></a>

## Upgrading and backups

> [!TIP]
> Save or export a backup in **Settings → Backup & restore** before upgrading. Backups include settings and layouts only—**never your original files**. Transfer referenced files separately when moving PCs; see [backup and restore](docs/usage.en.md#backup-and-restore).

- **Microsoft Store edition:** Managed automatically by the Store. Open **Settings → About → View in Microsoft Store** to open the listing.
- **Standalone editions** can check for updates under **Settings → About → Software updates**. Select **View update → Download update**, wait for SHA-256 verification, then select **Install and restart**. [Learn how to choose a source and verify a download](docs/usage.en.md#update-luciddesk).
- **Manual upgrades:** Exit the app first, then update using the matching format—run the new installer for installed copies, replace program files for standard ZIP (settings stay intact), or replace program files while keeping `data` and the extensionless `portable` marker for portable copies.

<a id="languages"></a>
<a id="compatibility"></a>

## System requirements and languages

| Environment | Support |
| :--- | :--- |
| **Windows 11 x64** | Full support (all five materials: Liquid Glass, Acrylic, Mica, Mica Alt, Solid) |
| **Windows 10 1809+ x64** | Supported (community-verified) with Liquid Glass, Acrylic, and Solid |
| **ARM64 / Remote Desktop** | Not fully validated |

Includes **7 built-in UI languages** (简体中文, 繁體中文, English, 日本語, 한국어, Deutsch, Русский), following your Windows display language by default and switching live in **Settings → General → Language**.

<a id="troubleshooting"></a>

## FAQ

<details>
<summary>Panels take a long time to appear after sign-in</summary>

LucidDesk waits for the Windows desktop to finish loading and connects automatically (reconnecting if Explorer restarts), deferring warnings for the first 30 seconds. If the app is running without panels, check **Desktop connection** and copy diagnostics in **Settings → About**. If the tray icon is also missing, check Task Manager—Windows may delay startup apps on its own.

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

Check **Desktop connection** in **Settings → About** and click **Reconnect**, and make sure no other desktop organizer is running. If it stays disconnected, click **Copy diagnostics** to include with your report.

</details>

<details>
<summary>How do I report a problem?</summary>

Open an [issue](https://github.com/Yuch3nE/luciddesk/issues) with steps to reproduce, expected vs. actual behavior, and diagnostics from **Settings → About → Copy diagnostics** (include a screenshot and display scaling for UI issues, and remove personal paths or sensitive filenames before sharing).

</details>

<a id="documentation"></a>
<a id="build-from-source"></a>
<a id="contributing"></a>

## Documentation and contributing

- **User docs:** [User manual](docs/usage.en.md) · [CLI quick start](docs/cli.md#english-quick-start) · [Changelog](CHANGELOG.en.md) · [Privacy policy](PRIVACY.en.md) · [Installation guide](https://luciddesk.bbkingdom365.com/installation/) · [Docs index](docs/README.md) (zh)
- **Development:** [Contribution guide](CONTRIBUTING.en.md) · [Build guide](docs/development/build.md) (zh) · [Architecture & dev docs](docs/development/README.md) (zh) · [Website maintenance](website/README.md) (zh)

Issues, feature suggestions, translation improvements, and pull requests are welcome. Author: **Yuchen95**.

<a id="friends"></a>
<a id="license"></a>

---

<div align="center">

Friends: [Linux DO](https://linux.do/) · Licensed under the [MIT License](LICENSE)

</div>
