<div align="center">

<img src="docs/images/app-icon.png" width="96" height="96" alt="LucidDesk" />

# LucidDesk

**A clear desktop. A clearer mind.** — Free, open-source native desktop organizer for Windows, solo or with an AI agent.

[简体中文](README.md) · English

[![License: MIT](https://img.shields.io/badge/License-MIT-2EA44F?style=flat-square&labelColor=1F2937)](LICENSE)
[![CI status](https://img.shields.io/github/actions/workflow/status/Yuch3nE/luciddesk/build.yml?style=flat-square&label=CI&labelColor=1F2937)](https://github.com/Yuch3nE/luciddesk/actions/workflows/build.yml)
[![Version: 0.36.1](https://img.shields.io/badge/Version-0.36.1-2563EB?style=flat-square&labelColor=1F2937)](CHANGELOG.en.md)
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

**LucidDesk** is built natively with **Rust · Win32 · Direct2D**—no account, no ads, and no telemetry. Group scattered desktop icons into Liquid Glass, Acrylic, or Mica panels, keep favorite folders, Everything search, and Spacebar previews within reach, or connect an external AI agent to preview layout changes before applying them.

> [!NOTE]
> **Grouping desktop icons leaves your files in place.** Desktop panels and automatic classification store references to icons. Closing a panel never deletes files. Dropping files into a [folder panel](docs/usage.en.md#folder-panels) copies them to the current folder. Delete, Rename, Cut, and Paste act on real files.

## What’s new in 0.36.1

- **Organize desktop icons:** Group icons by extension, keyword, regex, or icon type with rules managed in Settings. Select **Preview** to see the match count and up to three examples before saving. Use **Organize now** to preview where existing icons will go. You can undo the last organization. New icons match rules sooner after bulk Explorer refreshes.
- **Return icons to their original spots:** With Windows auto arrange off, positions are recorded per display layout. Returning icons after a restart or layout change restores them to free original spots; dragging out of a panel prefers the drop position without disturbing existing icons.
- **Customize each panel:** Override icon size, shortcut arrows, theme, and material per panel while other settings follow global defaults. **Expand on hover** lets you peek inside a collapsed panel. Background sorting no longer saves intermediate values while you adjust global appearance sliders.
- **Rearrange tabs:** Drag a tab immediately to move the whole panel. Hold it for about 0.3 seconds until it lifts, then reorder it, move it to another panel, or drop it on the desktop to create a separate panel.
- **Windows 11 file context menus:** Common actions stay near the pointer. Windows 10 defaults to the classic menu and Windows 11 to the new menu. Switch between them in **Settings → Panel layout → Window behavior** or hold `Shift` while right-clicking to open the classic menu.
- **Liquid Glass and wallpaper themes:** Panel edges refract your wallpaper in real time. A filename spanning light and dark areas can change color partway through. LucidDesk has detection rules for [22 wallpaper apps](docs/usage.en.md#live-wallpaper-refraction), including Wallpaper Engine, Lively, and ROG Aura Wallpaper.
- **Show desktop is more reliable:** Fixed a crash when `Win + D` minimized Settings and an issue where panels could cover restored apps after rapid toggles. The font search box now hides when you minimize Settings.
- **Standalone auto source selection:** By default, LucidDesk checks for updates after startup and every six hours after that. Auto checks GitHub and CNB in parallel and picks the newer stable release. If both offer the same version, the faster source wins. You can also choose a source manually.

[Read the full 0.36.1 changelog](CHANGELOG.en.md#0361--2027-01-02)

<a id="getting-started"></a>

## Get started

We recommend **[installing LucidDesk from Microsoft Store](https://apps.microsoft.com/detail/9P8KDKPVHG9J)** for automatic installation and updates.

To choose an install folder, run without installing, or keep settings alongside the app, download a standalone release from our **[website (CNB or GitHub)](https://luciddesk.bbkingdom365.com/#download)** or **[GitHub Releases](https://github.com/Yuch3nE/luciddesk/releases/latest)**:

| Package | Best for | Settings location |
| :--- | :--- | :--- |
| **Installer** (`*-setup.exe`) | Guided setup with Start menu shortcuts and an uninstall entry | `%LOCALAPPDATA%\LucidDesk` |
| **Portable ZIP** (`*-portable.zip`) | Extract and run with settings carried alongside the app | `data` folder beside the app |
| **Standard ZIP** (`*-standard.zip`) | No installation, keeping settings separate from program files | `%LOCALAPPDATA%\LucidDesk` |

1. **Launch:** Open the Store edition from the Start menu, or run the installer / extract the entire ZIP and launch `luciddesk.exe`.
2. **Create a panel:** Right-click the LucidDesk tray icon, choose **New desktop panel**, and drag desktop icons into it. To browse an existing folder, choose **New folder panel…** and select the folder.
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
- **Automatic classification:** Group new icons by extension, keyword, regex, or icon type. Start from seven templates and select **Preview** to see the match count and examples before saving. Preview existing icons with **Organize now** and undo the last organization.
- **Flexible views & sorting:** Switch between **Icons and names**, **Icons only** (Small / Medium / Large), and **List** views with auto-arrange, grid snap, free placement, and sorting.

### Folders, search & quick preview
- **Folder panels:** Browse folders directly on the desktop with subfolder navigation, File Explorer hidden-item and extension settings sync, colored header folder icons, and auto-refresh.
- **Everything search:** Use Everything query syntax, press `Ctrl + Enter` to open a file’s location, or press `Ctrl + Shift + C` to copy its path. Results refresh automatically with Everything 1.5 instances that support change notifications. With 1.4.1 or an instance without notifications, press `F5` to refresh.
- **Spacebar quick preview:** Press Space on a selected file to preview with **QuickLook** or **PowerToys Peek**.

### Native materials & focus
- **Five window materials:** Choose Liquid Glass, Acrylic, Mica, Mica Alt, or a custom solid color for each panel. By default, Liquid Glass uses live wallpaper when available and falls back to the static Windows wallpaper.
- **Live wallpaper compatibility:** Wallpaper Engine is the only app we’ve tested for window detection on a Windows PC. If your app is missing from the [list](docs/usage.en.md#live-wallpaper-refraction) or refraction doesn’t work, [open a GitHub issue](https://github.com/Yuch3nE/luciddesk/issues/new) to request support.
- **Adaptive text:** Use wallpaper brightness to choose text colors with **Auto · Panel** or **Auto · Local**. You can also enable **Text contrast backing**. Context menus support **Standard** and **Immersive** styles.
- **Focus & Windows integration:** Double-click to hide icons and panels, panel lock, always-on-top, auto-collapse, expand on hover, Windows 11-style context menus, GPU acceleration, and startup management.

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

No built-in LLM or API keys required—connect an external AI agent, describe what you want in natural language, and review a preview before applying:

1. Open **Settings → General → Automation** and confirm **Allow CLI and Agent control** is enabled (on by default).
2. Click **Copy prompt** under **Set up Agent skills** and send it to your agent to install or update the `luciddesk-control` skill (files are verified before copying; copying changes nothing on your desktop).

Use the terminal to list panels or preview a change.

```powershell
.\luciddesk-cli.exe status
.\luciddesk-cli.exe pane list
.\luciddesk-cli.exe pane create --title "Work" --agent
```

- **Find commands:** Type `pane` to list subcommands, or `pane update --help` for options and examples.
- **Preview changes:** `--agent` returns compact JSON and keeps shortcut changes at preview. Review the full diff and follow the [CLI guide](docs/cli.md#english-quick-start) to apply. Scripts can use `--json` for full output and `--dry-run` to keep shortcut changes at preview.
- **Updating & manual setup:** Copy the prompt again after upgrading, or preview offline with `skill install --dest <skills-parent> --agent`. Compare and back up older copies without a manifest or with local edits first. See the [installation guide](docs/cli.md#cli-控制开关与-skill-安装).
- **Docs & privacy:** Full commands in the [CLI guide](docs/cli.md) (Chinese) and skill details in [luciddesk-control](skills/luciddesk-control/SKILL.md). External agents may send queried filenames and paths to their provider; see the [privacy policy](PRIVACY.en.md).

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
> Save or export a backup in **Settings → Backup & restore** before upgrading. Backups include settings and panel layouts only—**never your original files**. Transfer referenced files separately when moving PCs; see [backup and restore](docs/usage.en.md#backup-and-restore).

- **Microsoft Store edition:** Managed automatically by the Store. Open **Settings → About → View in Microsoft Store** to open the listing.
- **Standalone editions** can check for updates under **Settings → About → Software updates**. Select **View update → Download update**, wait for SHA-256 verification, then select **Install and restart**. [Learn how to choose a source and verify a download](docs/usage.en.md#update-luciddesk).
- **Manual upgrades:** Exit the app first, then update using the matching format—run the new installer for installed copies, replace program files for standard ZIP (settings stay intact), or replace program files while keeping `data` and the extensionless `portable` marker for portable copies.

<a id="languages"></a>
<a id="compatibility"></a>

## System requirements and languages

| Environment | Support |
| :--- | :--- |
| **Windows 11 x64** | Full support (all five materials: Liquid Glass, Acrylic, Mica, Mica Alt, Solid) |
| **Windows 10 1809+ x64** | Supported (verified on real hardware) with Liquid Glass, Acrylic, and Solid |
| **ARM64 / Remote Desktop** | Not fully validated |

Includes **7 built-in UI languages** (简体中文, 繁體中文, English, 日本語, 한국어, Deutsch, Русский), following your Windows display language by default and switching live in **Settings → General → Language**.

<a id="troubleshooting"></a>

## FAQ

<details>
<summary>Panels take a long time to appear after sign-in</summary>

LucidDesk waits for the Windows desktop to finish loading and connects automatically (reconnecting if Explorer restarts), deferring error prompts for the first 30 seconds after startup or a disconnect. If the app is running without panels, check **Desktop connection** and copy diagnostics in **Settings → About**. If the tray icon is also missing, check Task Manager for Windows-delayed startup.

</details>

<details>
<summary>Icons take a long time to update after dragging</summary>

Desktop panels only update icon grouping and refresh immediately, whereas dropping files into a folder panel copies real files and depends on size and disk speed. For noticeable desktop panel delays, check **Desktop connection** in **Settings → About** and report with diagnostics, drag direction, panel type, and wait time.

</details>

<details>
<summary>Icons and panels disappeared</summary>

Click the tray icon to show all panels. If **Double-click to hide icons and panels** is enabled, double-click empty desktop space again to restore them.

</details>

<details>
<summary>Desktop panels cannot connect</summary>

Check **Desktop connection** in **Settings → About** and click **Reconnect**, avoiding concurrent desktop organizers. If it stays disconnected, click **Copy diagnostics** and include the copied details with your report.

</details>

<details>
<summary>How do I report a problem?</summary>

Open an [issue](https://github.com/Yuch3nE/luciddesk/issues) with steps to reproduce, expected and actual behavior, and diagnostics from **Settings → About → Copy diagnostics** (include a screenshot and display scaling for UI issues, and remove personal paths or sensitive filenames before sharing).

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
