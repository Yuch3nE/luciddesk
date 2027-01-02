# Changelog

[简体中文](CHANGELOG.md) · English

Current version is **0.36.1**. Features, improvements, and fixes are grouped by release.

Exit the app before upgrading a portable installation and keep its `data` folder. See the [portable guide](docs/portable.md) (Chinese).

## 0.36.1 · 2027-01-02

### Upgrading

- Upgrading changes the legacy **Follow panel** context menu style to **Standard**. If you selected **Immersive**, that choice is preserved.
- Older versions never recorded original desktop positions, so position tracking begins the first time icons are grouped after upgrading.

### New features

- Added **Match preview** for classification rules. Select **Preview** to see how many icons would go into the target group and up to three examples. Icons that match earlier rules are counted separately. Previewing does not save the rule or move any icons.
- Added three rule templates: **Videos**, **Audio**, and **Apps and installers**. Groups with duplicate names now show their IDs, and repeated extensions you type are merged automatically.
- Added desktop position memory: with Windows auto arrange off, LucidDesk remembers where icons were before grouping and restores free original spots first when you return them from the menu or quit. External monitors use their own saved positions per layout when plugged in or unplugged.
- Added per-panel settings: open **Panel settings** from the panel’s **…** menu to adjust layout, view, theme, and material independently. A folder panel can use a solid background while still following the global light/dark theme, and right-clicking a tab opens settings for that panel too.
- Added **Show shortcut arrows** to tell Windows shortcuts apart in panels and search results. It is off by default and can be enabled globally or per panel.
- Added **Expand on hover**: move the pointer over a manually collapsed panel to peek inside temporarily, and move away to collapse it again.
- Added distinct tab drag gestures: drag a tab immediately to move the **entire panel**, or hold it for about 0.3 seconds until it lifts and drag to move **only that tab**. Neighboring tabs slide aside during reordering without changing width.
- Added tab tear-off and group merging: drag a tab out of the title bar to preview its contents, drop it on another desktop panel’s title bar to join that group, or drop it on the desktop as a standalone panel. Press `Esc` before releasing to cancel.
- Desktop panels, folder panels, and search results now support a Windows 11-style context menu with icons, shortcut hints, and submenu layouts closer to File Explorer. Windows 10 defaults to the classic menu and Windows 11 to the new menu. Switch between them in **Settings → Panel layout → Window behavior**.
- Added **Standard** and **Immersive** context menu styles. Keep the default **Standard** for readable text on very transparent panels, or pick **Immersive** to match the panel’s background, opacity, and text colors. Classic menus still follow the app theme.
- Added **Liquid Glass** under **Settings → Theme & materials**. As you drag a panel, the wallpaper bends and colors separate along the glass edges.
- **Live wallpaper refraction** now has detection rules for [22 apps](docs/usage.en.md#live-wallpaper-refraction), including Wallpaper Engine, Lively, Yuanqi Desktop, ROG Aura Wallpaper, and Razer Axon. The player window must cover the entire panel. We’ve verified window detection on a Windows PC with Wallpaper Engine only. If your app is missing from the list or goes undetected, [open a GitHub issue](https://github.com/Yuch3nE/luciddesk/issues/new) to request support.
- **Live wallpaper refraction** and **Static wallpaper refraction** have separate switches, both on by default. With both on, LucidDesk uses the live wallpaper when available and falls back to the static Windows wallpaper when it finds no suitable player window.
- Added the **Follow wallpaper** theme mode, switching between light and dark based on the brightness of the static Windows wallpaper on the primary display. Under **Settings → Theme & materials**, choose **Panels only** to switch only panels while Settings and standard menus follow Windows, or **Entire app** to switch everything together.
- Added the **Custom** theme mode so app and panel themes can differ, for example keeping Settings and standard menus dark while panels follow the wallpaper.
- Added custom accent colors for switches and selection indicators. New workspaces now default to following the Windows light/dark theme and accent color, with Acrylic as the material.
- Added **Auto · Panel** and **Auto · Local** text color modes: **Auto · Panel** uses one text color per panel, while **Auto · Local** renders a single filename in black over bright wallpaper areas and white over dark ones.
- **GPU acceleration** is now on by default with Windows choosing the GPU. On multi-GPU systems, pick a card in **Settings → General → Graphics** and see which device is actually in use; turning acceleration off switches to CPU rendering and restores your GPU choice when re-enabled.
- Added **CNB** and **GitHub** update sources. Default **Auto** checks stable releases on both concurrently, prefers the newer release and then the faster response, and retries on the other source if downloads fail or stay slow. You can also pin one source manually.
- The website download section now displays and copies **SHA-256** checksums for packages. In Auto mode, LucidDesk also cross-checks the filename, size, and checksum of the same version against the website and stops updating on mismatch.
- Added offline installation and updates of the bundled LucidDesk skill via the included CLI, with preview and destination confirmation first. See the [CLI and skill installation guide](docs/cli.md#cli-控制开关与-skill-安装) (Chinese).

### Improvements

- Rules are managed in one place under **Settings → Automatic classification**. **Organize now** previews existing icons grouped by destination in its own window, and you can undo the last organization after **Apply**.
- Icons dragged back to the desktop land near the drop point, batch moves try to keep spacing and avoid existing icons, and Windows decides the order when auto arrange is enabled.
- In free placement, new icons prefer empty cells and overlapping icons keep their stacking order. Dragging multiple icons into a panel keeps them close to the drop point with their spacing where possible.
- View, icon size, arrangement, and visible columns can each follow global settings independently. Increasing icon size in one panel, for example, still lets its view and arrangement follow global changes.
- Turning off **Show background** under **Panel settings → Theme & materials** reveals the desktop behind the panel. To follow global settings again, reset a single option or select **Restore default panel settings** and confirm.
- When loading an older workspace or backup without saved follow-state, view, icon size, arrangement, and visible columns are compared with the previous global values. Matching options keep following global settings, customized ones keep their values, and **Use global** restores syncing anytime.
- Upgrading older workspaces keeps folder panel columns and rolls the workspace back automatically if migration fails.
- **Cut, Copy, Rename, Share, and Delete** are grouped into a single row. Near the bottom of the screen the menu opens upward with the action bar at the bottom so common buttons stay close to the pointer.
- Menus show contextual commands such as **Open with**, **Compress to**, and **Extract All**, and app extensions can appear directly in the compact menu. In a OneDrive folder, open the OneDrive submenu for available cloud actions.
- Choose **Show more options** or hold `Shift` and right-click to open the classic menu. Selected files stay highlighted when switching menus.
- Classic menus keep traditional entries first when duplicate commands are detected, and extensions offering only modern commands can also appear.
- **Everything search** now watches for result changes in the background without blocking the list. It refreshes the list only when entries change and updates just the bottom count when only the total changes. Requires Everything 1.5 change notifications; on Everything 1.4.1 or versions without notifications, press `F5` to refresh.
- Changing the Windows static wallpaper updates the glass background and text colors together. Settings and dialogs use fixed effect strength and no longer flash the old background when reopened.
- For busy wallpapers, **Text contrast backing** uses a single text color with a darker or lighter backing as needed, and you can still follow the theme or pin light or dark text.
- **Text shadow** offers **Windows** and **Soft** styles. Auto mode adds shadows to light text only when needed, and dark text no longer gets white halos or separate light backing blocks.
- Descriptions and selected options are easier to see in light mode.
- Selection highlights are consistent across icons, lists, and search results, making hover and selected states easier to tell apart on light panels.
- The tab bar supports **Tab** or **Button** styles with fill or left alignment, selection indicators that adapt to background brightness, and optional accent-colored underlines. Tab switches and list scrolling animate smoothly.
- In narrow Settings windows, the descriptions for **Rendering mode** and **Layout and appearance settings** wrap onto another line. Other long single-line descriptions end in an ellipsis. Hover to read them in full.
- Icons align more cleanly in menus, dialogs, and lists, and thumbnails and drag previews stay centered at their original aspect ratio.
- **Backup and restore** is redesigned to make browsing backup history and choosing what to restore easier.
- Backup files no longer have a fixed size cap. A restore stops if LucidDesk cannot save a pre-restore snapshot first, and a failed export leaves existing backup copies intact.
- **Settings → About** shows the installation type. Standalone editions also show when updates were last checked and display a dot next to **About** when a new version is available.
- Standalone editions still check for updates after startup by default. Subsequent checks now run every six hours instead of every hour. You can also check manually in **Settings → About**.
- In **Software updates**, select **View release notes** to read the current notes offline or **View update** to read new notes before downloading. The updater also gets its own blue-purple double-arrow icon.
- The update dialog puts upgrade instructions first, then summarizes new features, improvements, performance, and fixes in the same order in Chinese and English.
- Panels and icons can be listed straight from the terminal. AI assistants use `--agent` for compact results and preview full diffs before executing confirmed changes.

### Performance

- Lower baseline memory footprint: folder thumbnails load on demand and idle images are reclaimed when unused or under memory pressure.
- Lower memory usage when dragging a large selection of icons at once.
- LucidDesk checks for live wallpaper players when desktop windows change, without polling on a timer.
- Reordering large groups of icons within a desktop panel or moving them between panels is faster.
- Rule matching after bulk Explorer desktop refreshes is faster, and matching and grouping large batches of icons are faster too.
- The **Snap gap** slider updates its readout as you drag and saves once when the drag ends. Returning to the original value skips the save.
- Reopening the Windows 11 file context menu after an idle period responds sooner with less waiting.

### Fixes

- Background sorting no longer saves intermediate values while you drag the global **Icon scale**, **Corner radius**, or **Effect strength** slider. Dragging back to the original value before releasing now preserves it across restarts.
- Fixed **Reset** in **Settings → Panel layout** turning **Static wallpaper refraction** back on after you had disabled it.
- Fixed stale window titles in Windows after renaming a panel, changing its folder, or switching tabs.
- Fixed oversized shortcut arrows in panels and drag previews at higher display scaling settings.
- Fixed occasional background flicker and text briefly turning black when switching between **Liquid Glass** and other materials.
- If a desktop or folder panel fails to open during creation, it no longer leaves an extra panel in the workspace.
- Fixed a crash that could occur when `Win + D` (the Windows Show desktop shortcut) minimized Settings, and panels covering restored apps after rapidly toggling Show desktop and restoring windows on Windows 10 and 11.
- Fixed the font search box sometimes staying on the desktop after minimizing Settings.
- Fixed selection highlights that appeared off-center in Settings at some display scales.
- Fixed inconsistent filename shadow positions at 125% scaling.
- Fixed misplaced Settings windows, dialogs, and menus on multi-monitor setups with mixed DPI scaling.
- Fixed search panel flicker and missing menu icons on Windows 10.
- Fixed a possible crash when quitting while a menu is fading out.
- Fixed continuous system resource growth from repeatedly opening Settings with software rendering.
- Fixed leftover icons when files were deleted immediately after being returned to the desktop. In batch returns, confirmed deletions no longer slow down other icons.
- Fixed double-clicks opening the wrong file after scrolling. Folder panels also refresh faster and keep the previous scroll position when coming back from a subfolder.
- Fixed context menus failing to open for files in some folders, and improved long-path access compatibility.
- Fixed a brief flash of the old background when restoring Settings from minimized.
- Fixed window flicker when expanding the progress bar and a stray text cursor appearing while reading release notes.

## 0.30.2 · 2026-12-20

### Improvements

- Settings and the CLI report the same startup status. If Windows disabled the startup entry, the switch shows off and Settings can open Windows Startup Apps to re-enable it.
- Switching locations or uninstalling non-MSIX builds preserves the enabled or disabled state in Windows and leaves custom commands and unrecognized entries untouched.
- Non-MSIX builds can remove an entry that Windows has disabled while keeping Windows’ disabled record intact.
- MSIX builds no longer check GitHub for updates. Store editions open the listing via **Settings → About**, and sideloaded builds prompt to update from the original source.
- MSIX builds ship transparent taskbar icons suited to both light and dark taskbars.

### Fixes

- Fixed an open search panel keeping its old colors when Windows switches light/dark mode with **System default** selected.

## 0.30.1 · 2026-12-19

### Upgrading

- **Exit LucidDesk from the system tray and upgrade manually once.** The 0.29.3 updater may report “LucidDesk could not be closed safely” or fail to find the renamed standard ZIP.
- For installed copies, run the `-setup.exe` package over the existing install without uninstalling. Use `-standard.zip` for standard ZIP and `-portable.zip` for portable copies, extract over the program folder, and keep `data` and your own files.

### Improvements

- Manual and automatic collapse now behave consistently and restore the original size on expand. Renaming an inactive tab updates the tab bar right away.
- File preview and Everything settings pages check service status on open and fill in version details as they arrive. Switching preview apps keeps your previous choice if the new app is unavailable, and shortcut settings check conflicts against show-panel, file, and search commands.
- LucidDesk prefers IPC3 when multiple Everything instances are running and auto-refreshes from Everything 1.5 instances that support change notifications. Paging down checks that pages line up and keeps your scroll position.
- Folder sorting and navigation refresh only the current panel. Idle thumbnails are reclaimed gradually, cache is cleared when the last folder panel closes, and **About** diagnostics include cache usage and hit rates.
- The CLI can query search status alone with `search get --id ID --limit 0 --json` or page through loaded results. See the [CLI guide](docs/cli.md) (Chinese).
- The updater recognizes both current and legacy tray windows instead of failing to close the app. GitHub Releases adds bilingual file descriptions, standard ZIPs use `-standard.zip` names, and the new updater still accepts old package names.
- ZIP updates recheck disk space before closing the app, protect user files against the installed manifest, and skip identical non-binary files. The recovery folder is kept until the new version confirms startup. See [installation and updates](docs/installer.md) (Chinese).

### Fixes

- Fixed menu commands occasionally acting on another panel when multiple panels were open. Turning off **Always on top** on one panel no longer affects other panels.
- Fixed desktop panels briefly covering apps when leaving the `Win + Shift + S` screenshot overlay. Panels temporarily brought forward with **Show panels** return to the desktop layer together when switching apps.
- Fixed flicker in rename and font-search fields on mouse movement. Icon and list rows repaint only hover-changed areas, and top and bottom panel borders have more consistent brightness.
- Fixed Windows 10 portable updates stalling for long periods. The updater runs in the background and can be cancelled during preparation.

## 0.29.3 · 2026-12-12

Changes since **0.28.9**: icons land where you drop them when dragged back to the desktop, folder panels follow File Explorer display settings, and this release fixes Windows 11 context menu stalls, improves Everything compatibility, and cuts repeated disk reads and writes during startup and bulk organization.

### New features

- Added drop placement and position keeping when returning icons to the desktop. With Windows auto arrange off, dragged-back icons land where dropped, batch returns try to keep formation and avoid existing icons and screen edges, and icons you just placed stay put when peeking at the desktop or quitting while icons still in panels return to free original spots first.
- Folder panels follow File Explorer’s display settings in real time, including hidden items, protected system files, and known file extensions. Hidden items appear semi-transparent, and renaming keeps extensions that Explorer hides.

### Improvements

- Name sorting puts folders before files, the first sort by **Modified** or **Size** starts with the newest or largest files, and resizing, collapsing, locking, or renaming a panel does not interrupt sorting.
- Icons match back to their original positions faster after a desktop refresh, and shortcuts that briefly vanish during an app update and reappear at the same path return to their original panel and position.
- Tightened the margin to the left of list icons and reduced blank space at the bottom of scrolled lists.
- Everything 1.4 uses window messages and 1.5 prefers named pipes with fallback to the older interface. Typing a new query cancels the previous one so stale results cannot overwrite new ones, and service replies now time out.
- Matched the visual size of **Close search** to **Settings** icons in the search panel.
- The tray menu shows **Desktop disconnected · Reconnect**, **Show hidden panels**, and **Update available** only when relevant, displays the current shortcut next to **Show panels**, and opens in a better position around the taskbar and overflow tray.
- Menus on panels, tabs, and search results flip direction near screen edges, submenus wait briefly before expanding on hover, and `Esc` or `←` goes back one level. Also fixed menu width jitter and duplicate **Open file location** entries.
- Opening Settings from a panel jumps straight to **Panel layout**, **Folder panels**, or **Everything search**. The navigation group is renamed **Files & organize**, double-click-to-hide and show-panel shortcuts move under **General → Desktop actions**, and **New panel defaults** gets its own section in **Panel layout**.
- The automatic classification card shows enabled rule count and master switch, backup policies use consistent dropdowns, and switching windows no longer loses pending settings changes.
- Active tabs now use a background fill highlight without the bottom sliding indicator.
- Panel fades and search window animations follow the Windows desktop compositor cadence and fall back to a timer when frame signals are unavailable.
- Refined first-frame corners and borders on panels, menus, Settings, Organize now, and dialogs, fixing exposed dialog corners, jagged edges, and brief stretching while resizing.
- Restored fade-in and fade-out on Windows 10 for menus, Settings, Organize now, and dialogs. Portable copies moving between Windows 10 and Windows 11 keep appearance settings saved on Windows 11.
- The installer detects running older LucidDesk and LucidPane copies and asks them to exit before upgrading, prompting a manual close if they cannot. Also fixed an error with forward slashes in MSI install paths.
- When switching **Start at sign-in** among installer, standard ZIP, portable, and MSIX editions requires taking over another installation’s entry, the confirmation dialog lists both current and target paths.
- Backup files are validated before preview, export, and restore, blocking empty or damaged files with localized messages. Restoring a backup no longer triggers immediate auto-classification of icons already on the desktop.

### Performance

- Desktop icons load in the background at startup with fewer repeated disk reads and writes, reusing valid inventories when membership is unchanged.
- Large folders scan, sort, and load file types off the UI thread to cut waits when opening and scrolling big directories.
- Reduced repeated lookups during batch dragging, layout switches, and sorting. Auto classification tracks renames per file and layout saves skip unchanged records.
- Sort-only CLI plans complete as soon as panels refresh without waiting for Explorer sync, with less queuing and repeated reading across consecutive previews.

### Fixes

- Fixed rapid right-clicks on different items applying a rename to the next item. If **Show more options** stalls, right-click again for a fresh menu or fall back to the classic menu.
- Fixed long delays opening menus and submenus, plus white borders and brief white flashes on dark classic menus.
- Fixed Explorer’s “source and destination file names are the same” error when dragging icons back to the desktop and occasional icon flicker when dragging into panels.
- Fixed reversed middle columns in CLI list output so the UI and CLI both use **Name / Type / Modified / Size**.
- Fixed Chinese fonts causing a font name to appear at the start of release notes with broken body text, and a leftover bottom border of the old window in the button area once the download progress bar appears.

## 0.28.9 · 2026-12-02

All changes since **0.25.3**, covering in-app updates, desktop organization, panel UI, search and previews, System Monitor, CLI automation, and error diagnostics.

### Upgrading

- Upgrading from 0.28.8 or earlier for the first time requires downloading the matching package from the release page once. After 0.28.9 is installed, later updates can be downloaded inside the app.

### New features

- Added **Automatic classification** and a standalone **Organize now** window that matches ungrouped desktop icons by extension, keyword, regex, or icon type, with built-in templates.
- **Settings → About** adds **View update** with notes organized into sections and lists plus download, SHA-256 verification, and ZIP extraction progress in one dialog. Expanding the progress area keeps note wrapping and scroll position, and each stage can be cancelled. Packages come from official GitHub Releases with SHA-256 checksum verification, followed by **Install and restart**.
- Installer, standard ZIP, and portable ZIP editions update in place and relaunch the new version, waiting for LucidDesk and System Monitor to exit. The installer runs Setup with the original scope; ZIP updates keep user data (including portable `data`) and remove bundled files dropped in the new release. Failed installs retry, ZIP failures roll back, and interruptions show recovery steps.
- Files can now be dragged straight from desktop panels into external apps like Windows Terminal—thanks to @tohsakarat ([PR #7](https://github.com/Yuch3nE/luciddesk/pull/7)). Icons dragged over an external window and back into a panel still keep their drop positions.
- Added separate **Bold titles** toggles for desktop and folder panels and a colored folder title icon toggle, plus centered **Back** and **Home** header buttons across DPI scales, better inline rename input, and removal of the extra selection outline.
- Added read-only desktop organization previews and paginated folder queries, structured `data.cli` phase and outcome feedback for previews, submissions, receipts, and reads (mirrored in plain-text errors), and expanded `data.next_step` recovery guidance while keeping original requests and continuation context on preview or sort timeouts.
- Added `skill show --file` to read a single bundled skill file offline by path, expanded structured examples in `help RESOURCE COMMAND --json`, and updated the [CLI guide](docs/cli.md) and bundled skill.
- MSIX gains a dedicated app execution alias (`luciddesk-cli.exe` by default, with no Start menu shortcut) that runs from any directory and stays stable across updates.

### Improvements

- Reorder rules by dragging or keyboard, toggle individual rules, view previews grouped by target with skipped items collapsed by default, and retry failed previews in the same window.
- Deleting icons now asks for confirmation, consecutive deletions can be undone as a batch, and the last organization can be undone in one click.
- **Organize now** rechecks the desktop inventory before applying and prompts a preview refresh if renames, deletions, or temporary-file writes changed the result meanwhile.
- `Win + D` (the Windows Show desktop shortcut) is more stable for showing and restoring the desktop, with fewer disappearing panels and first-use flicker on Windows 10. Locking a panel pins only position, size, and title while grouping, sorting, and tab switching still work.
- Opening a context menu on another panel clears the previous panel’s selection.
- Context menus, dropdowns, and tooltips adopt Fluent 2 styling with tighter submenu spacing and light/dark rounded tooltips, fixing glitches during rapid right-click switching and letting classic menus follow system light/dark mode.
- Harmonized visual hierarchy across panels, search, Settings, Organize now, and dialogs with top-lit 1px gradient borders, consistent radii and dividers, separately tuned outer-panel and inner-tab rounding, refreshed empty-state badges, themed rounded marquee, overlay scrollbars, and tabular numerals, plus cleaner search rows, status banners, Settings cards, and font previews.
- Standard popups, confirmations, update dialogs, and updater dialogs share backdrop depth, 1px rims, rounded cards, and fade-and-slide transitions without skipped frames on open or close.
- Unified ease-out curves across panels, menus, dialogs, and Settings controls with a sliding tab indicator that avoids width jumps during fast switching. Windows animation settings sync live even when only the tray icon remains, and minimized Settings no longer spins background timers.
- Mica and Mica Alt on Windows 11 transition with a smooth 200 ms ease-out, preview live while dragging effect strength and solid color sliders, and align light fallback colors and native dialog background transparency.
- Automatic update checks run shortly after startup and then hourly, scheduling immediately when re-enabled. If release files fail to download or verify, the detected version still shows with retry and release-page links; offline periods retry sooner with better proxy compatibility and clearer download timeouts.
- The **About** page reorganizes version info, update status, desktop connection, and system details, grouping website, project page, changelog, and issue tracker links into a resources section.
- The installer now selects **Create desktop shortcut** by default.
- Everything (including 1.5a named instances), PowerToys Peek, and QuickLook connect directly to running background services instead of manual executable paths, with clear setup/recovery guidance when a service is down and toggles preserved. Upgrades keep search/preview switches, preview app choice, and shortcuts while ignoring legacy path settings.
- System Monitor CPU, GPU, and memory gauges and network/disk throughput charts have cleaner layout, clearer read/write and upload/download curves, and smoother lines across sampling gaps.
- Retry behavior improves when Windows performance counters are temporarily unavailable, with less redundant device list syncing.
- Expanded CLI validation and feedback with async font discovery status and retry guidance for `font list`, broader post-action verification targets for snapping, detaching, arrangement, tab groups, and receipts, unified `--json` error formatting with plain-text `Help:` hints, and rejection of overflowing geometry, position, and width values.
- Updated `luciddesk-control` skill docs with MSIX launch, windowless invocation, error-code troubleshooting, and minimal plan/receipt examples, and standardized **Settings → General → Automation** and **Allow CLI and Agent control** across the app, CLI, docs, and website.
- Polished wording, terminology, and punctuation across all 7 languages, filled missing translations, and updated the bilingual [user manual](docs/usage.md).
- Updated the build toolchain with `windows-bindgen 0.100.0` for Win32 bindings and pinned Rust 1.100.1, and upgraded core dependencies for storage, in-app updates, and System Monitor.
- Operation failures are recorded consistently: dialogs show a short summary while **Copy** includes the diagnostic ID, original error, location, system error code when available, and log write status.
- At the default `ERROR` level, **Settings → About → Copy diagnostics** lists recent dialog errors first with lookup by diagnostic ID, keeps current-session details copyable if file writing fails, and excludes in-memory `INFO` entries from the `ERROR` log file.
- The standalone updater uses the same diagnostic format, logs update failures after the main app exits, and includes its logs when you copy diagnostics.

### Performance

- Folder panels prioritize nearby icons and share thumbnail caches across panels for smoother fast scrolling, DPI transitions, and restoring hidden panels, while lowering graphics memory use when hidden.
- Cut redundant preference reads, dialog rounded-card drawing, panel and search text rendering, and temporary memory allocations in bulk Everything path parsing, and batch icon uploads to reduce scroll stutter.
- Status checks pause while Settings is hidden or minimized and refresh on restore, with lower regular polling frequency and less polling when Everything is not running.
- Automation queries return fields scoped to the requested range and skip redundant panel height measurements for lower response latency.
- Slimmed hierarchical `help ... --json` output and Agent-facing text by about 40% on average for leaf commands, reducing Agent context overhead.

### Fixes

- Fixed new icons being re-collected right after dragging them into a panel and back out, wrong icon order after undoing organization in name-sorted panels, and group creation failing on invalid rule targets.
- Restored **Open with** in file menus, fixed being unable to paste a previously cut single file after LucidDesk exits, and improved reliability of desktop preview, renaming, and file menus.
- Fixed hangs when QuickLook was running but its preview pipe stopped responding. Status checks no longer touch the pipe, preview requests enforce write timeouts, and recent PowerToys Peek compatibility is improved.
- Fixed several automation and sorting bugs: losing target window position, size, or lock state when merging tab groups and switching tabs in one plan; oversized responses on large folder refreshes or full-list returns; mismatches between first sort previews and item ID allocation; and losing continuation context when polling sort metadata times out.

## 0.25.3 · 2026-10-31

All updates since stable release **0.23.0**, focusing on tab bars, desktop drag and drop, and startup connections, plus search and Agent automation improvements.

### Upgrading

- The minimum system requirement is now **Windows 10 1809 (build 17763), x64** or later, and the installer checks the OS version during setup.

### New features

- Added **Left aligned** tab bar mode under **Settings → Panel layout → Tab alignment** (**Fill** remains the default). Collapse and menu buttons stay visible on the right, and tabs shrink when space runs out so no tab disappears completely.
- Operation previews now show a change summary for quick review, with full diffs still available.
- Added optional diagnostic logs for troubleshooting automation that leave JSON output unchanged. See the [CLI guide](docs/cli.md) (Chinese) for setup.

### Improvements

- Selected tabs use a borderless background highlight and show full titles on hover, with cleaner tab spacing, inline rename input, and merge previews.
- Tab transparency and contrast are better balanced across materials and light/dark themes. The default light-mode solid background shifts to a softer pale gray while custom colors stay untouched.
- The Settings title bar gains an app icon with better title/button alignment, font sizing, and icon proportions.
- Icon synchronization between desktop and panels is steadier so Recycle Bin full/empty icons stay consistent after deletions.
- Recovery after background material failures is more reliable, and desktop icon visibility syncs more accurately.
- Startup and reconnections keep the UI responsive and retry automatically while waiting for the Windows desktop, cutting premature error prompts during brief drops.
- Search results show colored file icons with cleaner result rows, action buttons, and loading feedback.
- Recovery from search, folder, and icon loading errors is sturdier and less likely to leave loading stuck indefinitely.
- Backup previews clearly state when they are waiting on a save or another backup task and offer next-step guidance.
- Messages for invalid arguments, timeouts, and busy states are clearer, and the bundled skill is updated to help agents wait, verify results, and avoid duplicate submissions.
- Installer copy is polished across all seven languages.

### Performance

- Cut repeated desktop redraws and icon layout work during everyday display and scrolling to reduce resource use.
- Lower memory consumption while loading Everything results and stop queueing results behind a busy UI.
- Lower communication overhead between consecutive CLI calls for faster automation workflows.

### Fixes

- Fixed icons taking several seconds or even tens of seconds to refresh after being dragged into a panel or back to the desktop.
- Fixed desktop panels overlapping other apps’ windows and improved stacking stability across multiple instances.

## 0.23.0 · 2026-10-24

### New features

- Added icon-only mode with independent icon/list view, icon-only mode, and small/medium/large icon options per desktop or folder panel. Icon-only mode is more compact, shows full filenames on hover, and updates drag visuals.
- The CLI now adjusts view mode, icon-only mode, and icon size independently for desktop and folder panels, with updated command help and skill.
- Added system and custom rendering modes, with custom rendering as the default. System rendering uses system shadows with square, small-rounded, and rounded corners, while custom rendering adjusts corner radius freely.
- Added CLI commands to list, create, export, and restore backups. Exports never overwrite existing files. Restores use the contents confirmed at preview, save current state first, abort if settings changed meanwhile, and try to roll back on failure.

### Improvements

- Acrylic, Mica, and Mica Alt backgrounds and transitions are smoother, with noise textures removed for a cleaner look.
- Material previews, color and effect controls, and light-mode background layering, text, and control contrast are improved.
- Panel menus reorganize view, icon size, and panel actions so common options are easier to find.
- Snapped panels support an adjustable gap, shared between drag snapping and CLI layouts.
- Language settings moved into General, and font, folder panel, theme & material, panel layout, and backup pages are regrouped so related options sit together.
- Defaults that apply only to new panels are clearly labeled, and existing panels adjust icon display and size in their own menus.
- Settings changes feel more immediate with less waiting, and overall scaling and icon size controls are adjusted so they do not overlap or confuse.
- A restore cancels automatically if settings or layouts change during preparation, avoiding overwriting fresh edits.
- Invalid backup and failed configuration write handling avoids unnecessary rollbacks and protects existing data.
- Backup exports refuse to overwrite active config or database files, catching filenames that differ only by case.
- **Backup and restore** groups manual backup, restore from file, history, and advanced actions together and hides interval and retention options when automatic backup is off.
- Updated Chinese and English manuals, install/upgrade and CLI guides with backup scope and external Agent data details, and bundled both manuals in ZIP releases.

### Performance

- Shorter retry waits after transient icon read failures reduce icon load and refresh delays.
- Better resource cleanup when closing Settings and other windows cuts memory and handle buildup over repeated open/close cycles.

### Fixes

- Fixed stale previews applying when folder contents changed without changing file count, and stopped sort previews from retrying after timeout.

## 0.22.2 · 2026-10-22

Changes since stable release **0.21.2**. Existing settings, desktop layouts, and backups continue to work without reconfiguration.

### New features

- Added **Double-click to hide desktop** under **Settings → General**, off by default. Double-click empty desktop space to hide icons and panels, then double-click again or click the tray icon to bring them back unchanged.
- Added **Automatically check for updates** on About, on by default. It checks quietly at startup and every 24 hours without popups, showing the latest version and download on About. Turn it off or check manually anytime.
- Rename boxes for panels and tabs support color emoji, keeping color on selected text and respecting **Title color emoji**.

### Improvements

- Hiding and restoring the desktop uses fade transitions that reverse on another double-click mid-animation and switch instantly when Windows animations are off.
- Desktop hide/restore rendering is smoother with less panel flicker and fewer stuck busy cursors, and icon visibility restores when the app exits.
- Settings categories move Fonts into Basics and Folder panels into Panels & appearance.
- Settings navigation groups by purpose to make Language easier to find, and dropdowns support keyboard, wheel, and prefix search while keeping the original value on cancel.
- Selected and hovered dropdown items now share left/right margins, with the scrollbar in the outer margin.
- Settings appears in the taskbar and `Alt + Tab` for easier finding, minimizing, and restoring.
- Removed the global search shortcut and its settings entry. The search panel and tray **Search** command still work, the separate show-panels shortcut stays, and old search shortcut settings are ignored.
- Plugins and their options are managed centrally in Settings with easier metric ordering and dropdowns.
- Monitor background windows no longer steal focus or appear on the taskbar, and default installers and ZIPs still omit plugins.
- Connection stability when returning to the desktop or switching panels improves, cutting freezes, false timeouts, and repeated popups.
- File previews and context menus running together are more reliable, avoiding exceptions from some error prompts.
- Early startup failures now report properly, cancelled file operations are not treated as errors, and backup info displays more clearly.
- About shows desktop connection status more clearly with tidier buttons and a build identifier for bug reports.
- **Copy diagnostics** includes fuller error causes and recent logs in local PC date/time, still visible after errors recover.
- Prompts across seven languages and Simplified Chinese UI text are clearer, stating results before error details with consistent dialog styling and fewer duplicate popups.
- Updated underlying components and build tools.

### Performance

- Icon and panel restore drawing is coordinated to cut late-appearing icons and delayed background fill-in.
- Lower drawing resource use in Settings and monitor panels alongside clearer compact metrics, rate, and trend charts.

### Fixes

- Fixed queued desktop double-clicks firing late after heavy desktop load and unexpectedly hiding items.
- Fixed closing a search panel via its context menu shifting focus to another app and covering Settings. Background closes do not steal focus or un-minimize Settings.
- Fixed duplicate GPU entries and bad utilization readings on some systems, plus sampling and history chart interruptions over long sessions.

## 0.21.2 · 2026-10-19

Changes since stable release 0.20.4. Stable users can upgrade keeping existing data, and ungrouped icons stay managed by the native Explorer desktop.

### Improvements

- The About page is more compact, grouping version, author, and license details while tidying update checks, desktop connection actions, and project links.
- Diagnostic logging settings drop redundant headings and descriptions.

### Performance

- Lower memory use during repeated CLI layout commits and workspace queries.
- Lower memory use by the app icon in the Settings window.

### Fixes

- Fixed desktop connections rejected solely because **Show desktop icons** is turned off, and improved connection diagnostics.
- Cut desktop disconnects from Recycle Bin notifications and data-save errors, with independent retry on failure.
- Icon recovery failures on individual items no longer block other icons, with fewer unnecessary desktop refreshes.
- Managed shortcuts recreated at the same path within 5 minutes during updates regain their previous group and position, valid only for the current desktop session and not across reboots.
- Folder refreshes keep existing content on failure, with better detection of type, hidden state, size, and timestamps.
- Automatic deletion of old backups pauses when retention settings cannot be read, preventing accidental deletion under default rules.

## 0.20.4 · 2026-10-10

### New features

- Added **Align to grid** for desktop panels: turn it off to place and overlap icons freely, keep relative positions on multi-drag, and restore positions after restart.
- Turning off **Auto arrange icons** now keeps empty cells and supports drag-to-swap without moving other icons on add, remove, or refresh.
- Added default **Align to grid** and **Auto arrange icons** options for new desktop panels only. Auto arrange requires grid alignment, and turning off grid alignment turns off auto arrange.
- Added one-time desktop panel sorting by name, type, modified time, or size with reverse direction on repeat click, plus horizontal scrolling for manually placed icons.
- CLI and Skill support layout modes, sort fields, and icon positioning workflows, keeping empty cells and free coordinates through layout preview, fitting, and apply.

### Performance

- Lower computation and memory overhead when scrolling, resizing, and sorting panels.
- Slimmer application binaries and distribution packages.

### Fixes

- Fixed right-clicking the panel title bar failing to open its menu.
- Fixed panel resizing and icon wrapping issues in manual layouts, with better positioning and fitting across display scales.

## 0.20.3 · 2026-10-09

### Fixes

- Fixed the Windows x64 installer preflight depending on preinstalled VC++ runtimes by statically linking the runtime, removing VCRUNTIME DLL dependencies so missing-DLL popups cannot block silent installs.
- Fixed dynamic runtime dependencies slipping back into release packages by checking GUI, CLI, and desktop DLL imports before packaging and blocking noncompliant EXE, MSI, MSIX, or ZIP artifacts.

## 0.20.2 · 2026-10-05

### Improvements

- Refined progressive Skill workflows so agents group and sort first, fit anchor panels and snap remaining panels next, then verify results, with added guidance on folder default list view, async loading, and conflict recovery.
- Expanded developer docs covering shared layout algorithms, size persistence, WinGet manifest upkeep, and installation verification scope.
- Release maintenance records now include the submitted 0.20.1 WinGet manifests and silent-install verification notes.

### Fixes

- Fixed window size mismatches between CLI content fitting and manual resize by sharing a sizing algorithm based on real icon rows and last-line label height. Tab groups fit all members while keeping full icon column widths.
- Fixed small panels being stretched back to the default minimum size, preserving fitted dimensions across window moves, database saves, and reloads.
- Unified edge positioning for CLI and drag snapping using real window bounds and target-monitor DPI with a fixed 5-physical-pixel gap, and rejected stale layout plans if window position or collapse state changes after preview.

## 0.20.1 · 2026-10-04

### Improvements

- Reorganized Skill docs progressively around icon grouping, panel fitting and snapping, sorting, tabs, folders, search, settings, and startup, spelling out discovery, preview, apply, and verification steps.
- Standalone EXE and MSI packaging now verify version, complete Skill files, and hashes, with added checks for missing reference files, MSI paths, and release assets.
- CI continues to build only EXE, standard ZIP, and portable ZIP plus SHA256 files without producing MSI, while local MSI packaging and non-installing manifest checks remain available.

### Fixes

- Fixed inconsistent default solid backgrounds by aligning dark and light defaults to `#202020` and `#F3F3F3` at 85% opacity across first selection, previews, and reset. Existing custom colors are untouched.
- Fixed Skill installation failing from PowerShell encoding conversion and truncated JSON output. Prompts now point directly to the complete bundled Skill folder for the agent to copy and verify.

## 0.20.0 · 2026-10-04

### New features

- Added offline export of the complete multi-file Skill directory via the CLI. The Skill now uses a compact entrypoint plus task-specific references included in install prompts and release packages.
- Added structured next-step guidance for agents: previews include apply arguments, pending or uncertain submissions point to receipt lookup, and conflicts or unknown results prompt state checks. JSON help documents the output contract.
- Expanded user- and agent-facing hierarchical help with command purposes, targeted preview examples, parameter ranges, and required fields, plus structured behavior flags, field metadata, and sample argument arrays.
- Added a CLI control switch in Settings, on by default. Turning it off rejects queries and modification requests sent to the running app while offline help, schema lookup, and Skill export stay available.
- Added a one-click Skill installation prompt in Settings containing the bundled CLI path and setup steps, ready to paste into an agent.

### Improvements

- Unified log formatting across the main app, lower-level modules, and explicitly enabled render traces, keeping `ERROR` as the default so normal use does not write logs continuously.
- Grouped panel module entry points by responsibility, separated folder and rendering tests, and expanded CLI and Skill docs for discovery, installation, capability lookup, and recovery.

### Performance

- Desktop panels, folder panels, search, and Settings reuse base brushes that update on color changes and rebuild on graphics context changes, while the Settings app icon reuses a GPU texture released when leaving the page.
- Skip selection measurement for icons that are neither selected nor hovered, skip layout when title size is unchanged, and skip emoji analysis on plain text before drawing.
- Streamlined panel sorting and layout queries to avoid repeated sorting, temporary memory allocations, and monitor lookups, keeping the rule of not writing unchanged data.

### Fixes

- Fixed missing CLI option values consuming flags like `--dry-run` and applying changes by rejecting missing values outright.
- Unified recovery details for direct and shortcut plan submissions, keeping generated request IDs and full receipt-query and retry arguments including the data directory.
- Fixed draw failures in panels, search, or Settings exiting the whole app or repeatedly reusing broken graphics resources. Invalid resources are now released with up to 3 automatic retries.
- Fixed search panels submitting stale frames when drawing was deferred and cancelling pending redraw requests.

## 0.19.1 · 2026-10-04

### Improvements

- The EXE installer uses an explicit file manifest and omits general guides, changelogs, and maintenance scripts while keeping runtime files, CLI/Agent files, license, and build info.
- Tightened installer manifest and target-path checks to reject wildcards, extra documentation, and missing CLI/Agent files.
- Updated Chinese and English feature illustrations with AI Agent integration, CLI + Skill, and the read, plan, preview, and apply flow.

## 0.19.0 · 2026-10-04

### New features

- Added `luciddesk-cli` and a companion agent skill that query the running app, preview organization plans, and apply them, with JSON output, offline schema/skill lookup, receipts, and timeout recovery. Releases bundle the CLI, schema, and skill files.
- Added offline tiered CLI help via `help` for overview, command groups, and specific commands, with `-h`, `--help`, and JSON output. Mutation field descriptions come from the protocol and common errors include hints.
- Added panel fitting, right-side column arrangement, and relative snapping commands with icons-per-row, target panel, snap side, and alignment options, keeping a fixed 5-physical-pixel snap gap.
- Folder panels support content fitting and manual refresh, with list view keeping width, optional visible-row limits, and snapshot readiness checks.
- Added ascending and descending name sort for desktop panels from the CLI and unlocked panel context menus, skipping database writes when the order is unchanged.

### Improvements

- Reorganized code for Settings windows, panel events, native menus, input handling, and task scheduling for easier maintenance.
- Content measurement, fitting, snapping, and layout algorithms share a read-only layout model while keeping save and rollback logic unchanged.
- Expanded CLI and agent docs with module responsibilities and native-window test isolation notes.
- Expanded automated testing with CLI and control protocol coverage, layout-plan and scheduling reentry tests isolated in separate processes, and upfront checks on app/CLI version and lockfile consistency.

### Fixes

- Fixed an app exit when sorting from a desktop panel menu.
- Fixed crashes when saving search settings fails, when settings error prompts appear, or when closing the font editor.

## 0.18.1 · 2026-10-03

### Upgrading

- Replace the full program folder when upgrading so the EXE and DLLs come from the same build.

### Improvements

- Refined 16–64 px icons used in Explorer and property dialogs by aligning the three color blocks’ outlines and gaps to whole pixels for sharper small sizes. Large icons are unchanged.
- Raised minimum Rust to 1.99 with stricter compile-time pointer checks for native interfaces, and simplified native arguments and string conversions in diagnostics tools.
- Split material runtime, brush fallback, and visual-tree code into cleaner modules while keeping palettes, strengths, system policies, and fallbacks unchanged.
- Extracted shared native menu themes and borders into `luciddesk-menu` instead of cross-crate source references, separated monitor layout storage from backup recovery, and clarified Shell item type naming.
- Renamed `desktop-hook` to `luciddesk-explorer` and its DLL to `luciddesk_explorer.dll`, updating loading and packaging while upgrade checks still recognize the old DLL.
- Declared Windows API features per module to pull fewer modules into partial builds and reused unchanged app resources so doc edits do not rebuild icon and version resources.
- CI builds and tests emit only line-table debug info for backtraces to shrink artifacts and cache build settings via environment keys.

## 0.18.0 · 2026-10-03

### Upgrading

- Before switching package format, uninstall the previous installer edition while keeping your settings.

### New features

- Added both EXE and MSI installers. Releases ship EXE, standard ZIP, and portable ZIP by default, with MSI buildable from source.

### Improvements

- Adjusted the spacing and proportions of the three icon color blocks to form a square silhouette with the original gradients.
- Updated build tools to Rust 1.99.0 and Inno Setup 7.1.0 x64 along with CI components.
- EXE installers default to fast compression with optional higher levels, and MSI reuses install-check components and compression caches.
- Standard ZIP, portable ZIP, and installers share one compilation output, with CI caching build dependencies and Inno and running language and release-note checks in parallel.

## 0.17.0 · 2026-10-03

### New features

- Drag a rubber-band selection from empty panel space to select multiple icons: hold `Ctrl` to toggle items, `Shift` to add to selection, and `Esc` to cancel the current drag selection.
- Panel and tab titles support color emoji aligned with text by visible glyph centers.
- Added a **Color icon rendering** toggle under **Text & icons** in Settings, on by default. Turning it off renders title emoji in monochrome immediately and saves the choice.

### Improvements

- Trimmed duplicate test scaffolding while keeping key regressions, updated Settings layout and slider tests, and added reentrant Settings paint cases.
- Broadened automated test coverage for rubber-band rules, drag image alpha, WARP color emoji, Canvas offscreen rendering, and doc examples.

### Fixes

- Standardized full-size app icons on PNG frames to remove gray edges from small DIB alpha differences and double premultiplication, and setup now tells Shell to refresh icons.
- Fixed a crash when reentrant Settings painting read shortcut or language settings during desktop sync.
- Fixed files in desktop panels failing to drag into an open File Explorer folder window.
- Fixed drag visuals when moving files from a panel into Explorer so icon sizes, names, and multi-select layout stay as shown in the panel instead of switching to a default large preview.

## 0.16.2 · 2026-10-01

### Performance

- Clear old icon load-failure records after a successful refresh so retry timers stop waking up repeatedly.
- Pause useless retry timers while icon loads or refreshes are busy and resume once they finish, keeping retry timing aligned with the icon scan interval.

### Fixes

- Fixed icons dropped into a panel staying on placeholders with their desktop originals still visible during background refresh. Pending icon loads now resume when refresh ends, even if image pixels did not change.

## 0.16.1 · 2026-10-01

### Upgrading

- Compatibility with legacy-brand data folders, environment variables, and shortcut names is removed and old settings are not migrated automatically. Exit the old app before upgrading. If you used the old data folder, export a backup first and restore it in the new version.

### Improvements

- Resource names, internal IPC identifiers, and environment variables are unified under LucidDesk. The default data folder is `%LOCALAPPDATA%\LucidDesk`, overridable only via `LUCIDDESK_DATA_DIR`.

### Fixes

- Fixed grouped icons briefly reappearing on the native desktop after sign-in startup by checking membership before paint without relying only on change notifications and listening to parent list notifications.
- Fixed Shell reentrant paints briefly revealing grouped icons by unifying redraw guards across filter paths while preserving Peek and rename transaction boundaries.

## 0.16.0 · 2026-10-01

### New features

- Added a startup toggle under **Settings → General** that also detects when startup is disabled by Windows.
- Added MSIX packaging and desktop component cache deployment, with MSIX startup using StartupTask and keeping its state across updates.

### Improvements

- Slider and scrollbar colors and contrast on light settings pages are easier to read.
- Expanded project documentation with bilingual contribution guides, privacy policies, and usage, installation, and development guides.

### Fixes

- Fixed non-MSIX uninstall cleanup so this installation’s startup entry is removed and Start menu shortcuts are left to the installer.

## 0.15.1 · 2026-09-30

### Fixes

- Unified the Windows app identity for the executable and Start menu/desktop shortcuts so it no longer changes with version or install path.
- Uninstall now removes renamed, copied, and legacy-named shortcuts pointing to this installation while keeping other installations’ and other apps’ links intact.
- Windows is notified to refresh shortcuts and the app list after uninstall finishes, avoiding stale entries.

## 0.15.0 · 2026-09-30

### New features

- Added an installer supporting per-user setup or all-users installation into Program Files.
- Install and uninstall can close the running app automatically, and the uninstall confirmation offers a “Keep user settings” checkbox that is selected by default.
- About now includes Check for updates and Open update page links, with users downloading release packages themselves.

### Improvements

- Tidied both READMEs with clearer sections for screenshots, package choice, upgrades, and packaging.
- Tag builds now publish the installer, standard ZIP, portable ZIP, and SHA256 checksum files together.

### Fixes

- Fixed the desktop DLL staying loaded after exit and blocking upgrades or uninstalls by releasing it properly on shutdown.
- Fixed Explorer crashes from mixing old and new component DLLs by checking Explorer for leftover old components before install or launch.
- Corrected uninstall messages and made setup wait for the app and desktop component to exit before continuing.

## 0.14.0 · 2026-09-30

### New features

- Right-clicking empty space inside a folder now opens the current folder’s classic Explorer menu with system commands and extensions.

### Improvements

- Completed screenshots in both Chinese and English READMEs and made the overview illustration display expanded and centered.
- Release builds now run and publish only on tag pushes, with `v` as an optional version tag prefix.

### Fixes

- Fixed folder type labels not switching with the app language.
- Fixed closing a file menu causing the panel to reload.

## 0.13.0 · 2026-09-30

### Upgrading

- Extract the complete new package when upgrading so old and new DLLs are not mixed.

### New features

- Added file search, refresh all panels, and open configuration folder entries to the tray menu with clearer grouping of common actions.
- Added a desktop panel Windows 11-style menu toggle that is on by default, with fallback classic menus following system light/dark mode and DPI margins.

### Improvements

- Tidied refresh, rename, view, and create entries in panel menus so the menu shows Collapse or Expand according to current state.
- Language switches refresh text and fonts in place while keeping panel items, selection, scroll positions, and font search text, without interrupting active renames.
- Automatic backups skip unchanged content, the backup page prioritizes manual actions and history management, and settings subpage back buttons are consistent.
- Updated the green three-panel icon, 15 ICO sizes, and About icon, added embedded-resource checks at packaging, and included real UI screenshots in both READMEs.
- Startup loads `luciddesk_desktop.dll` directly from the program folder instead of copying the DLL first.
- The project is licensed under MIT with attribution to Yuchen95, with license info shown in About and shipped in release packages.

### Fixes

- Fixed switching language accidentally triggering panel close animations by requiring an explicit close request.
- Fixed stale timers when cancelling an old language’s font load, plus language-refresh retry errors in the settings renderer and leftover interaction state from the previous layout.
- Fixed Explorer crashes caused by a null host object when enumerating Open with menu items.

## 0.12.0 · 2026-09-30

### New features

- Added font name search with multiple keywords, full-width letters and digits, and common separators. Replaced per-candidate preview rows with a continuous scrolling list that marks the current and default fonts.

### Improvements

- The font page enumerates fonts and checks language glyph coverage in the background on first visit while Settings stays usable. The list is reused while the window stays open and released on close, cancelling unfinished loads without keeping a global candidate cache.
- Improved font search box light/dark colors, placeholder contrast, focus feedback, and text cursor, with a clear button and `Esc` to clear. Current font and search box stay pinned while the list scrolls.
- Unified settings control spacing and selected-state styling and cut temporary memory allocations during font enumeration. Saving a font validates only the chosen family instead of rescanning every candidate.

### Fixes

- Fixed a font handle release hazard when closing Settings, releasing text measurement caches and their allocated capacity together with the settings renderer.

## 0.11.2 · 2026-09-30

### Improvements

- Shortened the “Change folder…” menu label, saved panel titles when switching folders, and made reselecting the root directory correctly return to the root.
- Folder lists sorted by modified time default to newest first and by size to largest first, with name breaks for ties and unknown values last in each group.
- Search refresh loads any previously loaded pages before replacing results as a whole, restoring selection, focus, and range anchor by path and avoiding false double-clicks when results change.

### Performance

- Lower path allocations, unnecessary type re-sorting, and temporary sort memory during folder icon updates, cutting matching overhead when refreshing large selections.

## 0.11.1 · 2026-09-30

### Improvements

- Pending icons in desktop and folder panels now show scalable file/folder outlines that align with real icons and adapt to light and dark themes.
- Placeholders do not rely on icon fonts or continuous animations and keep a recognizable outline even if icon extraction fails.

## 0.11.0 · 2026-09-30

### New features

- Added a **Show all panels** global shortcut, off by default with `Ctrl + Shift + D` preset, reusing tray show logic and supporting custom combinations and conflict prompts.

### Improvements

- Interface language changes apply immediately and, when following the system, respond to effective Windows display language changes.
- The font picker previews in the current language, offers a default fallback font, and refreshes candidates on language changes. Translucent accent colors are unified across materials and light/dark modes.
- About links now use the public project site with added download, changelog, and issue-reporting links.
- Standardized terminology on “panel” in the interface and both Chinese and English READMEs while keeping user-defined names unchanged.

## 0.10.6 · 2026-09-30

### New features

- Added Simplified Chinese, Traditional Chinese, English, Japanese, Korean, German, and Russian interfaces, following system language or manual choice and applying after a restart.

### Improvements

- Default fonts adapt per language, and the settings sidebar, descriptions, and option layouts handle longer text better.
- Expanded project documentation with an English README, bilingual feature illustrations and privacy policy, plus bilingual changelogs.

### Fixes

- Fixed the icon diagnostic example failing to compile. CI now also produces portable and standard ZIPs with SHA256 checksums and generates Release notes from the matching Chinese and English changelog sections.

## 0.10.5 · 2026-09-29

### Improvements

- Background fallback when Windows disables Acrylic, Mica, or Mica Alt is smoother, with better light/dark contrast on sidebar selection and hover across all four materials.
- Improved panel and menu corners, icon font fallback, and icon alignment on Windows 10 while hiding unsupported Mica and Mica Alt options.
- Search input boxes keep the same level and topmost state as their panel: clicking raises them only among desktop panels and the search shortcut stays at desktop layer.
- Windows 11 x64 is the primary maintained platform, with Windows 10 verified on real hardware.

### Fixes

- Fixed lag, failed drags, and temporarily missing icons when batch-dragging items into or out of desktop groups, cutting interface stalls while waiting on desktop sync.
- Fixed other panels covering the current panel when opening or closing menus, cutting unnecessary z-order churn and flicker on clicks.
- Fixed a DXGI crash from releasing graphics caches during shutdown, and improved render logs and crash dump collection in optional diagnostic bundles.

## 0.10.4 · 2026-09-29

### Improvements

- Updated the underlying components used to read and write configuration.
- Reorganized the homepage README and changelog so startup, upgrade, backup, and feature guides are easier to find.

## 0.10.3 · 2026-09-28

### Performance

- Reduced duplicate memory use when multiple desktop groups and folder panels show the same icons.
- Improved icon cache memory management while keeping icon updates and refresh behavior consistent.
- Actual memory savings depend on the number of duplicate icons.

## 0.10.2 · 2026-09-28

### Improvements

- Unified the tray entry name to “Show panels” so panels hidden behind other windows are easier to bring back.
- Streamlined the About page to show product version, developer, system info, and desktop connection status together.
- Improved executable file properties and portable package documentation.

## 0.10.1 · 2026-09-28

### New features

- Added portable mode, carrying settings and layouts alongside the program folder.

### Improvements

- Renamed the product to **LucidDesk** while keeping compatibility with the old data folder.
- Clicking the tray icon now brings all panels to the front together without changing their topmost settings.
- First-run groups default to 3 columns × 4 rows of icons in the upper-right of the primary work area, leaving existing layouts unchanged.
- Unified default names for new groups and group tabs to “New group”.

## 0.10.0 · 2026-09-28

### New features

- Added desktop group tabs with switching, reordering, renaming, closing, and keyboard shortcuts.
- Tabs can detach into standalone panels or merge by dragging panels together, while folder and search panels stay separate.
- Added global font and title divider settings to unify text, border, and menu styling across materials.

### Improvements

- Search input and results support clearing, full path hints, result counts, and error retries.
- Folder panels can open subfolders inside the panel or in File Explorer.
- Search and file preview are off by default until enabled in Settings, while explicit existing choices stay in place.
- When Mica cannot be displayed, LucidDesk falls back to Acrylic or a solid background and keeps your chosen material setting.

### Performance

- Cut repeated background checks and icon loads to lower resource use when idle.

### Fixes

- Fixed brief window flashes and improved stacking, dragging, and recovery after desktop disconnects.

## 0.9.1 · 2026-09-14

### Improvements

- Backup management, default folder columns, and settings interactions are improved.
- Icons, text, rename boxes, and drag previews scale together, with grid scaling adjusted to 50%–200%.
- Folder refresh, desktop dragging, and layout saving feel smoother.

### Performance

- Fewer repeated memory allocations while browsing folders, searching, and drawing.

## 0.9.0 · 2026-09-14

### New features

- Added a list view for desktop groups with adjustable icon grid size.
- Added a size column to folder lists with draggable column widths saved automatically.
- Added **Back** and **Home** buttons and fixed missing folder contents in some cases.
- Added “Open file location” to file menus and matched file menus to system light/dark mode.

### Improvements

- Name, type, and size sorting is more accurate, comparing numbers inside filenames in natural order.

### Performance

- Thumbnails prioritize visible files first to cut repeated waits when returning to folders you just visited.

## 0.8.1 · 2026-09-13

### Improvements

- Expanded documentation for the three panel types, shortcuts, appearance, and backups.

### Fixes

- Fixed empty desktop groups staying stuck on “Reading desktop items…”.

## 0.8.0 · 2026-09-13

### Upgrading

- Starting with this version, the old experimental database `hook-desktop.db` is no longer read and is not migrated automatically.

### Improvements

- Global settings and panel layouts are saved separately, with backups and restores covering both.
- About now includes an app icon with simplified version details.

## 0.7.1 · 2026-09-13

### Improvements

- Panel borders now respond to background opacity and effect strength.

### Performance

- Reduced repeated idle-time checks and folder refreshes to lower background resource use.

### Fixes

- Fixed clipped settings content in some cases and adjusted the About page layout.

## 0.7.0 · 2026-09-13

### New features

- Panel text can adapt automatically to background brightness or be set manually to light or dark.
- Added an independent text backdrop protection toggle, off by default.

### Improvements

- Corner radius supports fractional values and fine arrow-key adjustments.
- Adjusted dark borders and settings page spacing.

## 0.6.1 · 2026-09-13

### Improvements

- Unified app, window, and tray icons for different display scales.
- Tray menus support rounded corners, icons, and app theme colors.

### Fixes

- Fixed an occasional crash from clicking the tray icon repeatedly.

## 0.6.0 · 2026-09-13

### Improvements

- About can show system version and copy diagnostics.
- Settings restricts turning on search or preview when the required helper app is missing.
- Improved folder sorting and settings saving.

### Fixes

- Fixed occasional Settings window flashes and smoothed panel collapse, toggle, and menu animations.

## 0.5.0 · 2026-09-13

### New features

- Choose between PowerToys Peek and QuickLook for file preview, saving each tool’s path and shortcut separately.
- QuickLook can preview files, folders, and system items like the Recycle Bin.
- Search panels support width adjustment, saved sizes, and edge snapping.

### Improvements

- Search result text, icon, and context menu layout are better balanced.
- Simplified settings options with one-click reset of panel layouts to defaults.

## 0.4.2 · 2026-09-13

### Improvements

- Reordered settings categories so appearance, search, preview, and backup options are easier to find.
- Trimmed repeated explanations and highlighted shortcut scope and error states.

## 0.4.1 · 2026-09-13

### Improvements

- Multi-selection drags preserve relative positions between items and render better across display scales.

### Fixes

- Fixed multi-select drag previews showing only the item under the pointer instead of all selected items.

## 0.4.0 · 2026-09-13

### New features

- Added a color settings page with preset colors, RGB input, and live preview.

### Improvements

- Acrylic and Mica support separate effect strength sliders that each remember their last value.
- Mica Alt uses a fixed effect strength without a separate slider.
- Panel color and opacity are configured independently while the Settings window itself keeps the default theme background.

## 0.3.0 · 2026-09-12

### New features

- Added solid color backgrounds with custom colors, HEX input, and 0–100% opacity.

### Improvements

- Text and icons stay clear while adjusting background opacity.
- Sliders support live preview, keyboard fine-tuning, and percentage input and remember the last color per material.

## 0.2.2 · 2026-09-12

### Improvements

- Restored Settings window fade-in animations while honoring the Windows animation setting.
- Reduced brief flashes when opening windows.

## 0.2.1 · 2026-09-12

### Improvements

- Smoother display during material changes and window resizing.
- Expanded the About page with version details, feature notes, and a project homepage link.

### Fixes

- Fixed Settings content and background rendering out of sync.

## 0.2.0 · Feature baseline, not released separately

### New features

- Added desktop groups, tray menus, file renaming, and keyboard multi-selection.
- Added folder panels, directory navigation, list sorting, and Everything search.
- Added file preview, configuration backups, monitor layout saving, and desktop connection recovery.
- Added panel moving, resizing, and edge snapping.
