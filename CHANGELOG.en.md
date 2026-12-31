# Changelog

[简体中文](CHANGELOG.md) · English

Current version is **0.34.0**. Features, improvements, and fixes are grouped by release.

Exit the app before upgrading a portable installation and keep its `data` folder. See the [portable guide](docs/portable.md) (Chinese).

## 0.34.0 · 2026-12-31

### Desktop icons and Win + D

- With Windows auto arrange off, LucidDesk remembers where icons were before you grouped them, even after you restart the app. When you return icons to the desktop from the menu or quit the app, they go back to their original spots if those spots are free. When you connect or disconnect a monitor, LucidDesk uses the positions saved for that display layout.
- When you drag icons back to the desktop, LucidDesk tries to place them where you drop them. If you drag several at once, it tries to preserve their spacing and avoid icons already on the desktop. With auto arrange on, Windows controls the order.
- Fixed an issue where deleting files just after returning them could leave stale desktop icons. A file that is already gone no longer holds up the rest of a batch once its deletion is confirmed.
- Fixed a crash when `Win + D` minimizes Settings, and an issue on Windows 10 and 11 where panels could cover restored apps after pressing `Win + D` twice in quick succession.
- Fixed search panel flicker and missing menu icons on Windows 10.

### New Windows 11 file context menus

- Desktop panels, folder panels, and search results now share a redesigned Windows 11 menu. Icons, keyboard shortcuts, and submenu layouts follow File Explorer more closely.
- **Cut, Copy, Rename, Share, and Delete** sit in one row. Near the bottom of the screen, the menu opens upward and moves that row to the bottom, keeping common actions close to the pointer.
- Depending on the selection, the menu offers commands such as **Open with**, **Compress to**, and **Extract All**. Supported apps can add commands directly to the compact menu. In a synced OneDrive folder, for example, open the OneDrive submenu for cloud actions.
- Choose **Show more options** or hold `Shift` and right-click a file to open the classic menu. Selected files stay highlighted while you switch menus.
- When the classic menu can identify duplicate commands, it keeps the traditional entry. Extensions that only provide modern commands can also appear in the classic menu.
- Added **Standard** and **Immersive** context menu styles. Keep **Standard** for a readable menu even on a very transparent panel, or choose **Immersive** to match the panel’s background, opacity, and text colors. Classic menus still follow the app theme.

### Settings for individual panels

- Open **… → Panel settings** to adjust its layout, view, theme, and material independently. For example, give a folder panel a solid background while keeping it in sync with the global light or dark theme. You can also right-click a tab to configure its panel.
- View, icon size, arrangement, and visible columns can each follow global settings individually. For example, increasing icon size in one panel still lets its view and arrangement follow global settings.
- Turn off **Show background** under **Panel settings → Theme & materials** to see the desktop directly behind your icons. To follow global settings again, select **Use global** for one setting, or select **Restore default panel settings** and confirm to restore all of them.
- Added **Show shortcut arrows** to identify Windows shortcuts in panels and search results. Arrows are off by default. Enable them globally or for individual panels.
- In free placement mode, new icons fill gaps without disturbing overlapping icons. Dragging a group into a panel keeps the icons near the drop point and preserves their spacing where possible.
- Added **Expand on hover**. Move the pointer over a manually collapsed panel to peek inside. It collapses again when you move the pointer away.

### Drag tabs to rearrange, group or separate panels

- Drag a tab right away to move the whole panel. To move just one tab, press and hold it for about 0.3 seconds until it lifts, then drag it. Adjacent tabs slide aside to make room without changing width.
- Drag a tab out of the title bar to preview its contents. Drop it on another desktop panel’s title bar to join that group, or on the desktop to create a separate panel. Press `Esc` before releasing to cancel.
- Choose **Tab** or **Button** styling and fill the bar or align tabs to the left. The selection indicator adapts to the background. You can also use the accent color for tab underlines. Switching tabs and scrolling through files now feel smoother.

### Wallpaper themes and custom accent colors

- New workspaces follow the Windows theme and accent color and use Acrylic. You can now pick a custom accent color for switches and selection indicators.
- **Follow wallpaper** switches between light and dark based on the wallpaper on your primary display. Choose **Panels only** to keep Settings and standard menus in sync with Windows, or **Entire app** to switch them together.
- **Custom** lets you set the app and panel themes independently. For example, keep Settings and standard menus dark while panels adapt to your wallpaper.

### New Liquid Glass material

- Select **Liquid Glass** under **Theme & materials**. As you drag a panel, wallpaper bends and separates into colors along the glass edges. This works with static Windows wallpapers, Wallpaper Engine live wallpapers, and some Lively live wallpapers.
- Static and live wallpaper refraction have separate controls. Both are on by default. LucidDesk tries a supported live wallpaper first and falls back to the Windows wallpaper if capture cannot start. Turn off **Live wallpaper refraction** to use only the still image.
- Changing the Windows wallpaper updates the glass background and text colors. Settings and dialogs use fixed material strength, and reopening Settings no longer briefly shows the previous background.

### Text that adapts to the wallpaper

- **Auto · Panel** keeps a single text color across the panel. If one side of your wallpaper is bright and the other dark, try **Auto · Local**. A single filename can appear black over a bright area and white over a dark one.
- For busy wallpapers, turn on **Text contrast backing** to keep a single text color and lighten or darken the background as needed. You can also follow the theme or choose light or dark text yourself.
- **Text shadow** offers **Windows** and **Soft** styles. Automatic mode adds shadows only when light text needs them. Dark text has no white shadow or individual light background.
- Descriptions and selections are easier to see in light mode. File name shadows are more consistent at 125% scaling.

### Background search updates and backups for larger workspaces

- **Everything search** monitors results in the background while the list stays usable. The list refreshes only when file entries change; when only the total changes, just the bottom count updates. This requires Everything 1.5 with change notifications. With Everything 1.4.1 or versions without notifications, press `F5` to refresh.
- The redesigned **Backup and restore** page makes it easier to browse backup history and select a copy to restore.
- Backups no longer have a fixed file size limit. A restore stops if LucidDesk cannot save a snapshot first. A failed export preserves the existing copy.

### Software updates and downloads

- Added **CNB** and **GitHub** as update sources. The default **Auto** mode checks stable releases on both, prefers the newer version, and picks the faster-responding source on a tie. Downloads that fail or stay slow automatically retry on the other source, and you can also choose a source manually.
- Added **SHA-256** display and copy for website packages. In Auto mode, LucidDesk checks the filename, size, and checksum against the website’s listing for the same version and stops updating if they disagree.
- **Settings → About** now shows your edition. Standalone builds also show the last check time and a dot beside **About** when an update is available.
- Under **Software updates**, select **View release notes** to read the current version’s release notes offline. Select **View update** to read the new version’s notes before downloading. The updater uses its own blue-purple double-arrow icon.
- The update dialog groups changes and upgrade tips by topic.
- Fixed flicker when expanding the progress bar and a blinking text cursor when reading release notes.

### GPU selection and everyday improvements

- **GPU acceleration is on by default**, and Windows chooses the GPU automatically. If you have multiple GPUs, go to **Settings → General → Graphics** to select one and see which device is in use. Turning acceleration off switches to CPU rendering and preserves your GPU choice for next time.
- Icons, list rows and search results now use consistent selection highlights. It’s easier to tell selected items from items under the pointer in light mode.
- In narrow Settings windows, long descriptions end in an ellipsis so buttons and switches stay on the same row. Hover over the description to read it in full.
- Icons align more consistently in menus, dialogs and lists. Thumbnails and drag previews stay centered and keep their original proportions.
- Fixed double-clicks opening the wrong file after scrolling. Folder panels refresh faster and remember the scroll position when you return from a subfolder.
- Fixed misplaced settings windows, dialogs, and menus on monitors with different scaling settings.

### Automatic classification and desktop organization

- Manage rules directly in **Settings → Automatic classification**. **Organize now** opens a separate preview for existing icons. Review proposed changes by group and undo the last batch if needed.
- Select **Test rule** while editing a rule to see how many icons would be grouped, a few examples, and how many icons earlier rules already match. Testing leaves your desktop unchanged.
- Added templates for videos, audio, apps, and installers. Groups with identical names show their IDs, and duplicate extensions you enter are merged automatically.
- New icons match rules sooner after File Explorer refreshes the desktop in batches. Matching and grouping large batches of icons are also faster.

### Performance and compatibility

- Reduced baseline memory usage. Folder thumbnails load on demand and unused images are reclaimed when idle or under memory pressure.
- Windows 11 file context menus open faster after a period of inactivity.
- Fixed an issue that prevented context menus from opening for files in some folders and improved support for long paths.
- Fixed a brief flash of the old background when restoring Settings from being minimized.
- Fixed system resources growing continuously when repeatedly opening Settings with software rendering.
- Reduced memory usage when dragging a large selection of icons at once.
- Fixed a crash that could occur when quitting while a menu is fading out.

### Organizing your desktop with an AI assistant

- You can list panels and icons directly in the terminal. AI assistants can use `--agent` for compact results, preview the full diff before changing the desktop, and submit only after confirming.
- The included command-line tool can now install or update the LucidDesk skill offline. Preview the installation and check the destination before making changes. See the [CLI and skill installation guide](docs/cli.md#cli-控制开关与-skill-安装) (Chinese).

### Upgrading

- Upgrades preserve the columns shown in folder panels. If migration fails, LucidDesk rolls the workspace back to its previous state.
- When loading an older workspace or backup that does not record whether these options follow global settings, LucidDesk compares view, icon size, arrangement, and visible columns with their previous global values. Matching settings keep following global settings; different settings keep their current values. You can select **Use global** at any time to resume syncing.
- The former **Follow panel** menu option maps to **Standard**. Existing **Immersive** selections are preserved.
- Older versions did not save desktop positions. LucidDesk starts recording them when it first collects each icon after the upgrade.

## 0.30.2 · 2026-12-20

### Search and appearance

- Fixed an issue where an open search panel kept its old colors when Windows switched between light and dark modes with **System default** selected.

### Start at sign-in

- Settings and the CLI now report the same startup status. If Windows has disabled the startup entry, the switch shows as off. Open Windows Startup Apps from Settings to re-enable it.
- For EXE and ZIP builds, pointing the startup entry to a new installation preserves its enabled or disabled state in Windows. Both switching installations and uninstalling leave custom commands and unrecognized entries untouched.
- EXE and ZIP builds let you remove a disabled startup entry without clearing your preference in Windows.

### Microsoft Store and MSIX

- MSIX builds no longer check GitHub for updates. Store installations link to LucidDesk in Microsoft Store from Settings → About. Sideloaded builds direct users to the original installation source.
- MSIX builds now include transparent icons for both light and dark taskbars.

## 0.30.1 · 2026-12-19

### Upgrading from 0.29.3 to 0.30.1

- **Exit LucidDesk from the system tray and update manually once.** The 0.29.3 updater may report “LucidDesk could not be closed safely” or fail to find the renamed standard ZIP.
- For an installed copy, run the installer ending in `-setup.exe` over the existing installation. No uninstall is needed. Choose `-standard.zip` for standard ZIP copies or `-portable.zip` for portable copies. Extract the matching ZIP and replace the program files in the existing folder, keeping `data` and your own files.

### Panel stacking and interaction

- Fixed menu commands occasionally affecting a different panel. Turning off **Always on top** for one panel preserves the setting on the others.
- Fixed desktop panels briefly covering applications when exiting the screenshot overlay after taking a screenshot with `Win + Shift + S`. Panels brought forward with **Show panels** return to the desktop layer together when you switch apps.
- Panels retain their expanded size across manual and automatic collapse. Renaming an inactive tab updates the tab bar immediately.
- Fixed flicker in rename and font search fields when moving the pointer. Icon and list views repaint only the affected hover areas. Top and bottom panel borders now have more consistent brightness.

### Search, preview, and folders

- File preview and Everything search settings check service status when you open the page and show version details as they arrive. With preview enabled, switching to an unavailable app keeps your previous selection. Shortcut checks cover **Show panels**, file, and search commands.
- LucidDesk prefers IPC3 when multiple Everything instances are running. Everything 1.5 instances that support change notifications can refresh results automatically. Loading more results checks for gaps between pages and preserves your scroll position.
- Sorting or navigating a folder refreshes only that panel. LucidDesk releases idle thumbnails over time and clears the cache when you close the last folder panel. Diagnostics copied from **About** include cache usage and hits.
- The CLI can read search status alone with `search get --id ID --limit 0 --json` or page through loaded results. See the [CLI guide](docs/cli.md) (Chinese).

### Updates and recovery

- The updater now recognizes both current and legacy tray windows so it can close LucidDesk before updating. GitHub Releases now explain each download in Chinese and English. Standard ZIP filenames end in `-standard.zip`, and the updater still accepts the previous naming format.
- Fixed long delays when installing portable updates on Windows 10. The updater starts in the background and you can cancel during preparation.
- Standard and portable ZIP updates recheck free space before closing LucidDesk, use the installed file list to protect user files, and skip identical nonbinary files. If startup cannot be confirmed, the updater keeps the recovery folder. See [installation and updates](docs/installer.md) (Chinese).

## 0.29.3 · 2026-12-12

This release brings together the changes since **0.28.9**. Icons return to the desktop where you drop them, and folder panels follow File Explorer’s display settings. It also fixes Windows 11 context menu stalls, improves Everything search compatibility, and reduces repeated reads and writes during startup and large desktop updates.

### Desktop drag and drop, sorting, and automatic classification

- With Windows **Auto arrange icons** off, icons return to the desktop where you drop them. LucidDesk keeps groups together where space allows and avoids existing icons and screen edges. When you preview the desktop or exit, icons you moved stay in place. Icons still in panels return to their original positions when those spots are free.
- Fixed File Explorer’s same-filename error when dragging icons back to the desktop and occasional flicker when dragging them into panels.
- Sorting by name puts folders first. Sorting by **Modified** or **Size** initially lists the newest or largest files first. Resizing, collapsing, locking, or renaming a panel does not interrupt sorting.
- Moving groups of icons, switching layouts, and sorting require fewer lookups. Automatic classification tracks renames separately for each new file, and layout saves skip unchanged records.
- LucidDesk matches icons to their previous positions more efficiently when the desktop refreshes. If an app update briefly removes a shortcut and recreates it at the same path, the shortcut can return to its original panel and position.

### Folder panels

- Folder panels follow File Explorer’s settings for hidden items, protected system files, and known file extensions in real time. Hidden items appear dimmed, and renaming a file keeps its extension when Explorer hides it.
- Directory scanning, sorting, and file type loading run in the background to reduce delays when opening and scrolling through large folders.
- Fixed the CLI returning the middle two columns in reverse order; the interface and CLI now share the same column order: **Name / Type / Modified / Size**.
- Reduced the left margin beside list icons and the empty space at the bottom of lists.

### Windows 11 context menus and Everything search

- Fixed a bug where renaming one item could be applied to the next item you right-clicked. If **Show more options** stalls, right-click again to open a fresh menu; the classic menu remains a fallback.
- Reduced delays when opening menus and submenus. Fixed white borders and brief white flashes in dark classic menus.
- Everything 1.4 uses window messages. Version 1.5 prefers named pipes and falls back to the earlier interface when needed. Typing a new query cancels the previous one so older results cannot overwrite newer ones. Requests also time out if the service stops responding.
- Matched the visual size of the **Close search** icon to **Settings**.

### Tray, menus, and Settings

- The tray menu shows **Desktop disconnected · Reconnect**, **Show hidden panels**, and **Update available** only when relevant. It displays the current shortcut beside **Show panels** and opens in a better position near the taskbar and tray overflow area.
- Menus for panels, tabs, and search results change direction near screen edges. A short hover delay helps prevent accidental submenu openings. Press `Esc` or `←` to go back. Fixed menu width shifts and duplicate **Open file location** entries.
- Opening Settings from a panel takes you directly to **Panel layout**, **Folder panels**, or **Everything search**. The navigation group is now **Files & organize**. The double-click-to-hide option and the global shortcut settings for showing panels are grouped under **General → Desktop actions**, and **Panel layout** has a separate **New panel defaults** section.
- The automatic classification card shows the number of enabled rules and a master switch. Backup options use consistent dropdown controls. Switching windows no longer loses pending settings changes.
- Active tabs now use a background highlight without the sliding bar underneath.

### Startup, appearance, and animations

- Desktop icons load in the background at startup with fewer repeated reads and writes. LucidDesk reuses valid desktop inventories when panel membership stays the same.
- Panel fades and search window animations follow the Windows desktop compositor’s frame timing. They fall back to a timer if frame signals are unavailable.
- Improved how rounded corners and borders appear when panels, menus, Settings, Organize now, and dialogs first open. Fixed exposed dialog corners, jagged edges, and brief stretching during resizing.
- Fixed an issue where the update dialog could show a Chinese font name at the start of the release notes and use the wrong font for the text. The download progress bar no longer leaves a stray line across the buttons when it appears.
- Restored fades on Windows 10 for menus, Settings, Organize now, and dialogs. Using the portable edition across Windows 10 and Windows 11 preserves appearance settings saved on Windows 11.

### Installation, startup at sign-in, backups, and automation

- The installer recognizes running copies of older LucidDesk and LucidPane versions and asks them to exit normally before upgrading. If an old version cannot exit on its own, you are prompted to close it and retry. Fixed an error when MSI installation paths contained forward slashes.
- When **Start at sign-in** would take over from another installation, a confirmation dialog compares both paths. This applies across the installer, standard ZIP, portable, and MSIX editions.
- Backup checks before preview, export, and restore reject empty or damaged files with localized messages. Restoring a backup no longer immediately reclassifies icons already on the desktop.
- Sort-only CLI plans finish as soon as the panel updates, without waiting for File Explorer to sync. Consecutive sort previews spend less time in the queue and avoid repeated reads.

## 0.28.9 · 2026-12-02

This release combines all changes since **0.25.3**, including in-app updates, desktop organization, panel refinements, search and previews, System Monitor, CLI automation, and diagnostics.

### In-app updates

- Choose **View update** in **Settings → About** to read release notes organized into headings and lists. The same dialog shows download, verification, and ZIP extraction progress while preserving the notes’ wrapping and scroll position. You can cancel during any of these stages. LucidDesk downloads the matching package from the official GitHub release and checks it against the published SHA-256 file. After verification, choose **Install and restart**.
- Updates for the EXE installer, standard ZIP, and portable ZIP run in place and reopen the new LucidDesk version automatically. The updater waits for LucidDesk and System Monitor to exit. Setup keeps the original installation scope, while ZIP updates preserve user data (including the portable `data` folder) and remove bundled files dropped in the new release. Failed installs can be retried, and ZIP updates roll back on failure and provide recovery instructions if interrupted.
- Automatic checks start shortly after startup and run hourly. Turning them back on schedules a check immediately. If the release files needed for an update cannot be fetched or verified, About still shows the new version, with a retry and a link to the release page. Checks retry sooner when temporarily offline, and downloads support more proxy formats and show a dedicated timeout message.
- The About page reorganizes version information, update status, desktop connection, and system details and groups the website, project page, changelog, and issue tracker in a resources section.

### Desktop organization and drag and drop

- Added **Automatic classification** and a dedicated **Organize now** preview window that match ungrouped desktop icons by extension, keyword, regex, or icon type, with built-in rule templates.
- Reorder rules by dragging or keyboard and toggle individual rules. Previews group items by target and collapse skipped items by default, with in-window retry when a preview fails.
- Deleting icons requires confirmation, consecutive deletions can be undone in batches, and you can undo the last organization with one click.
- **Organize now** re-checks the desktop inventory before applying and prompts you to refresh the preview if renames, deletions, or temporary-file writes changed the result.
- Fixed newly dragged icons being regrouped immediately after returning them to the desktop, wrong icon order after undoing organization in name-sorted panels, and panel creation failing because of invalid rule targets.
- Desktop panels can now drag files directly into Windows Terminal and other external apps—thanks to @tohsakarat ([PR #7](https://github.com/Yuch3nE/luciddesk/pull/7)). Icons dragged over an external window and back into a panel keep their drop positions.
- Improved panel stacking when `Win + D` shows or restores the desktop, fixing cases where panels disappear and a first-use flash on Windows 10. Locking a panel fixes its position, size, and name while keeping icon grouping, sorting, and tab switching active.

### Everything search and file previews

- Simplified external integrations to connect directly to running Everything (including Everything 1.5a named instances), PowerToys Peek, and QuickLook services—manual executable path setup is no longer needed. When a service is offline, LucidDesk shows clear recovery guidance while preserving your saved toggles. Upgrading keeps existing search/preview toggles, provider choice, and shortcuts, and safely ignores legacy path settings.
- Fixed hangs when QuickLook is running but its preview pipe stops responding: status checks no longer connect to the pipe, and preview requests now enforce a write timeout. Improved how recent versions of PowerToys Peek handle desktop and file preview requests.
- Reduced background overhead in Settings: status checks pause automatically while the window is hidden or minimized, refresh immediately upon restore, and poll less frequently with lower overhead when Everything is not running.

### Error reporting and diagnostics

- LucidDesk records operation failures in a unified format. Error dialogs show a short message, and clicking **Copy** includes the diagnostic ID, original error, source location, system error code when available, and log write status.
- At the default `ERROR` level, **Settings → About → Copy diagnostics** lists recent dialog errors first and lets you find the matching record by diagnostic ID. Error details remain available to copy for the current session even if the log file cannot be written. Non-error log entries such as `INFO` kept in memory are not written to the `ERROR`-level log file.
- The standalone updater uses the same diagnostic format and can log failures after LucidDesk exits. Its logs are included when you copy diagnostics.

### Interface, interaction, and motion

- Refined visual polish across panels, search, Settings, Organize now, and dialogs: unified top-lit 1px gradient borders, corner radii, and dividers; smoother rounded corners for panel frames and tabs; refreshed empty-state icon badges, themed rounded marquee selection, softer overlay scrollbars, and tabular numerals; and cleaner search result rows, status banners, Settings cards, and font preview typography.
- Unified standard popups, confirmation prompts, update dialogs, and standalone updater dialogs with shared backdrop depth, 1px rims, rounded note cards, and smooth fade-and-slide open/close animations, fixing skipped animation frames on the update dialog.
- Added independent **Bold titles** toggles for desktop and folder panels, plus a toggle for colored folder icons in folder panel titles. Also aligned **Back** and **Home** header navigation icons within their button bounds across DPI scales, improved inline rename input styling and interaction, and removed the redundant outline around selected icons.
- Polished context menus, dropdowns, and tooltips with cohesive Fluent 2 styling, cleaner submenu spacing, and theme-aware rounded tooltips. Fixed rapid right-click switching on icon menus and made classic fallback menus follow the Windows light/dark theme.
- Opening a context menu in another panel clears the previous panel’s selection.
- Unified ease-out animation curves across panels, menus, dialogs, and Settings controls, add a sliding tab indicator with smooth rapid-switch handling, keep Windows animation preference syncing active even when only the tray icon remains, and eliminate background timer spin while Settings is minimized.
- Polished UI copy across all 7 interface languages for clearer, more consistent terminology, fill in missing translations, and refine the bilingual [user manual](docs/usage.en.md).

### Performance and rendering

- Improved Mica and Mica Alt materials on Windows 11: smoother 200 ms ease-out transitions when switching materials or themes, real-time preview while dragging effect strength or solid-color sliders, and more consistent light fallback colors and dialog background transparency.
- Prioritized icons and thumbnails near the visible viewport in folder panels and shared caches across panels, improving scrolling, cross-DPI display transitions, and restoration of hidden panels while reducing graphics memory consumption when hidden.
- Reduced redundant preference reads in Settings, rounded-card drawing in dialogs, and text rendering work in panels and search, and lowered temporary memory overhead when parsing large Everything result pages. Panel icons are also uploaded in batches for smoother scrolling.

### Optional system monitor plugin

- Refined CPU, GPU, and memory gauges along with network and disk throughput charts for cleaner value layout, clearer read/write and upload/download distinction, and better handling of sampling gaps.
- Improved retry behavior when Windows performance counters are temporarily unavailable and cut redundant device list updates.

### CLI and Agent

- Added read-only desktop organization previews and paginated folder queries; added structured `data.cli` phase and outcome reporting across previews, submissions, receipts, and read/error responses (with matching lines in plain-text errors); and expanded `data.next_step` recovery actions while preserving the original request and continuation context on timeouts.
- Expanded structured command examples in `help RESOURCE COMMAND --json`, added `skill show --file <path>` for reading individual bundled Skill files offline, and updated the [CLI guide](docs/cli.md) and companion skill instructions.
- Built panel and item responses scoped to the requested query and reduced repeated panel height measurements for faster automation.
- Fixed losing the target window’s position, size, and lock state when a single plan merged tab groups and selected a newly joined tab, results exceeding the size limit when refreshing large folders or returning full lists, mismatches between first-time sort previews and item ID assignment, and lost continuation context when polling pending sort metadata timed out.
- Added a dedicated MSIX app execution alias (`luciddesk-cli.exe` by default, without adding a Start menu shortcut) that can be invoked from any directory and remains stable across updates.
- Reduced Agent context overhead by streamlining hierarchical `help ... --json` output and tightening Agent-facing wording, cutting leaf-command help size by about 40% on average.
- Improved automation feedback and input validation: added async discovery status and retry guidance for `font list`, expanded post-action verification targets for panel snapping, detaching, arrangement, tab groups, and receipt queries, kept `--json` error messages clean (with targeted `Help:` hints in plain text), and rejected overflowing numbers in geometry, position, and column-width payloads.
- Updated the bundled `luciddesk-control` skill with MSIX launch, windowless invocation, error-code troubleshooting, and minimal plan and receipt examples. Also standardized the settings path across the app, CLI, docs, and website to **Settings → General → Automation** and the toggle name to **Allow CLI and Agent control**.

### Windows integration and maintenance

- Restore **Open with** in the file context menu, keep single-file cut-and-paste working after LucidDesk exits, and improve the reliability of desktop preview, renaming, and context menus.
- Enable the desktop shortcut option by default in the installer.
- Migrate Win32 bindings to `windows-bindgen 0.100.0`, build with Rust 1.100.1, and update core dependencies for storage, in-app updates, and System Monitor.

### Upgrading

- To upgrade from 0.28.8 or earlier, download the matching package from the release page once. After installing 0.28.9, you can download future updates in the app.

## 0.25.3 · 2026-10-31

All updates since the previous stable release, **0.23.0**. This release improves tabs, desktop drag and drop, startup connections, search, and Agent automation.

### Tabs and appearance

- Added **Left aligned** under **Settings → Panel layout → Tab alignment**; **Fill** remains the default. With **Left aligned**, the collapse and menu buttons stay visible on the right, and tabs shrink automatically when space runs out so no tab is completely hidden.
- Selected tabs now have a borderless background and show full titles on hover, with improved tab spacing, inline renaming, and panel merge previews.
- Refined tab transparency and contrast across materials and light and dark themes. The default solid background in light mode is now a softer pale gray; saved colors remain unchanged.
- The Settings window title bar now includes an app icon, with improved alignment, font sizes, and icon proportions for the title and window buttons.

### Desktop and startup

- Fixed delays of several seconds or even tens of seconds before icons refreshed after being dragged into a panel or back to the desktop.
- Improved icon synchronization between the desktop and panels, including mismatched empty/full Recycle Bin icons after deleting files.
- Improved startup and reconnection: keep the interface responsive while waiting for the Windows desktop, retry connections automatically, and reduced premature error messages during brief disconnections.
- Fixed desktop panels appearing above other application windows and improved panel ordering when multiple instances are running.
- Improved recovery when applying a background material fails, and improved synchronization of desktop icon visibility.

### Search and performance

- Show colorful file icons in search results and improve result rows, action buttons, and loading feedback.
- Reduced memory overhead when loading Everything results and prevented results from accumulating while the interface is busy.
- Improved recovery from search, folder, and icon loading errors, reducing cases where loading appears to continue indefinitely.
- Reduced repeated work when redrawing the desktop and arranging icons, lowering resource overhead during everyday use and scrolling.

### CLI and Agent

- Added change summaries to operation previews for easier review, while keeping full diffs available.
- Make backup previews explain when they are waiting for a save or another backup task, with guidance on what to do next.
- Improved messages for invalid arguments, timeouts, and busy states. Updated the companion skill to help automation tools wait appropriately, check results, and avoid duplicate submissions.
- Reduced communication overhead across consecutive CLI operations to improve automation efficiency.
- Added optional diagnostic logs for troubleshooting automation without affecting JSON output. See the [CLI guide](docs/cli.md) (Chinese) for setup instructions.

### Installation and compatibility

- Require **Windows 10 1809 (build 17763), x64**, or later. The installer checks the system version.
- Improved all seven installer languages.

## 0.23.0 · 2026-10-24

### Panels and appearance

- Choose icon/list view, icon-only mode, and small, medium or large icons independently for desktop and folder panels. Icon-only mode uses a more compact layout, shows full filenames on hover, and adjusts drag visuals accordingly.
- Added system and custom rendering modes, with custom rendering selected by default. System rendering uses system shadows and offers square, small-rounded and rounded corners; custom rendering allows an adjustable corner radius.
- Adjust the gap between panels after snapping. Drag snapping and CLI layouts use the same setting.
- Refined Acrylic, Mica and Mica Alt backgrounds and transitions, and removed noise textures for a smoother appearance.
- Reorganized panel menus to make view options, icon sizes and common panel actions easier to find.

### Settings and everyday use

- Move language selection into General and reorganize font, folder panel, theme and material, panel layout, and backup pages, keeping related options together.
- Clearly label defaults that apply only to new panels. Existing panels have their own icon display and size controls in their menus.
- Improved immediate feedback when changing settings and reduced waiting, and adjusted overall scaling and icon size controls so they do not duplicate or confuse each other.
- Improved material previews, color and effect controls, and the contrast of backgrounds, text and controls in light settings pages.
- Retry temporary icon-reading failures sooner to reduce delays when loading and refreshing icons.
- Improved resource release when closing Settings and other windows, reducing memory and handle accumulation after repeated opening and closing.

### Backup and restore

- Cancel a restore if settings or layout change during preparation, protecting changes made in the meantime.
- Improved handling of invalid backups and failed configuration writes, avoiding unnecessary rollback and protecting existing data.
- Prevent backup exports from overwriting active configuration or database files, including filenames that differ only in letter case.
- Bring manual backup, restore from file, backup history and advanced actions together. Hide interval and retention controls when automatic backup is off.

### CLI and Agent

- Added commands to list, create, export and restore backups. Exports do not overwrite existing files. Restores use the backup contents confirmed during preview, save the current state first, refuse to proceed if the current configuration changes, and attempt rollback on failure.
- Control view mode, icon-only mode and icon size independently for desktop and folder panels, with updated command help and the companion Skill.
- Fixed stale previews still being applied when folder contents changed without changing the file count, and stopped retrying sort previews after they timed out.

### User documentation

- Update Chinese and English manuals, installation/upgrade and CLI guides, clarify backup scope and external-agent data handling, and include both manuals in ZIP packages.

## 0.22.2 · 2026-10-22

Changes from the previous stable release, **0.21.2**, to **0.22.2**. Existing settings, desktop layouts, and backups remain compatible; no reconfiguration is required.

### New features

- Added **Settings → General → Double-click to hide desktop**, off by default. Once enabled, double-click an empty desktop area to hide all icons and panels. Double-click again or click the tray icon to restore them without changing your layout.
- Added **Automatically check for updates** to About, enabled by default. Checks run quietly at startup and every 24 hours without update prompts. About shows the latest version and a download action. You can turn automatic checks off or check manually at any time.
- Show color emoji when renaming panels and tabs, including selected text, following the **Title color emoji** setting.

### Desktop transitions

- Fixed old desktop double-clicks queued during heavy desktop load running late and unexpectedly hiding items.
- Fade panels in and out when hiding or restoring the desktop, with reversal during an unfinished transition. Switch immediately when system animations are disabled.
- Coordinate desktop icon and panel restoration to reduce late icons and delayed backdrop changes.

### Settings and search

- Move Fonts into the basic settings group and Folder Panels into the panel appearance group.
- Kept Settings in the taskbar and `Alt + Tab` so it is easier to find, minimize, and restore.
- Fixed closing the search panel from its context menu sending focus to another app and obscuring Settings. Background closes do not steal focus or restore minimized Settings.
- Removed the global search shortcut and its settings entry. You can still use the desktop search panel or the tray Search command, and the separate shortcut for showing panels remains available. Old search shortcut settings are ignored.
- Give selected and hovered dropdown items equal left and right margins, with the scrollbar in the outer margin.

### Everyday use

- Group Settings navigation by purpose and make Language easier to find. Dropdowns support keyboard navigation, wheel scrolling, and prefix search; canceling keeps the original value.
- Make the desktop connection status and buttons clearer in About. Add a build identifier to help identify your version when reporting a problem.
- Improved prompts across all seven interface languages and refined Simplified Chinese UI wording: messages state the outcome before error details, use a consistent error dialog style, and reduced duplicate popups.

### Reliability and troubleshooting

- Improved connection stability when returning to the desktop or switching panels, reducing freezes, false connection timeouts, and repeated error dialogs.
- Improved reliability when file previews and context menus overlap, and fixed failures that could occur while displaying some error dialogs.
- Make hiding and restoring the desktop smoother, reducing panel flicker and lingering busy cursors. Restore the previous icon visibility when the app exits.
- Include more complete error details and recent logs in **Copy diagnostics**. Logs use your computer’s local date and time, and recent errors remain available after recovery.
- Report early startup failures, stop treating canceled file operations as errors, and make backup information clearer.

### Optional system monitor plugin

- Manage plugins and their options together in Settings, with easier metric ordering and dropdown selection.
- Improved metrics, rates and trend charts in compact layouts, and reduced drawing overhead in Settings and monitor panels.
- Fixed duplicate GPU entries and incorrect utilization readings on some systems, and unexpected sampling or history-chart interruptions during extended use.
- Prevent the monitor background controller from taking focus or appearing on the taskbar. Default installers and ZIPs still exclude plugins.

### Maintenance

- Update underlying components and build tools.

## 0.21.2 · 2026-10-19

Changes since stable version **0.20.4**. Users of stable releases can upgrade with their existing data. Unmanaged icons remain on the native Explorer desktop.

### Fixes

- Improved desktop icon recovery so a failed item does not block others, and reduced unnecessary desktop refreshes.
- Stopped rejecting a desktop connection solely because **Show desktop icons** is turned off, and improved connection failure diagnostics.
- Reduced desktop disconnections caused by Recycle Bin notification and data-saving errors, allowing independent retries.
- Restore the group and position of managed shortcuts recreated at the same path within five minutes during software updates. Recovery is limited to the current desktop session and does not persist across restarts.
- Pause automatic backup cleanup when retention settings cannot be read, avoiding deletion under unintended default rules.
- Preserve existing folder contents when refresh fails, and improve detection of file type, hidden state, size, and timestamps.

### Performance

- Reduced memory usage during repeated CLI layout commits and workspace queries.
- Reduced memory used by the Settings app icon.

### Interface

- Streamlined About with consolidated version, author, and license information, and reorganize updates, desktop connection actions, and project links.
- Simplified diagnostic logging controls and removed redundant headings and explanations.

## 0.20.4 · 2026-10-10

### New features

- Added **Align to grid** for desktop panels: turning it off allows free placement and overlapping icons. Group dragging preserves relative positions, and icon positions are restored after restarting.
- With **Auto arrange icons** turned off, panels keep empty cells and let you swap icons by dragging without moving other icons when items are added, removed, or refreshed.
- Added **Align to grid** and **Auto arrange icons** defaults that apply only to new desktop panels. Auto arrange requires grid alignment, and turning off grid alignment also turns off auto arrange.
- Desktop panels support one-time sorting by name, type, modified date, or size, reversing direction when you select the same field again. Also added horizontal scrolling for manually positioned icons.
- Extend the CLI and Skill with layout modes, sorting fields, and icon positioning workflows, preserving empty cells and free coordinates during layout preview, fitting, and application.

### Fixes

- Restore the panel context menu when right-clicking the title bar.
- Fixed panel resizing and icon wrapping in manual layouts, and improved positioning and content fitting at different display scaling levels.

### Performance

- Reduced computation and memory overhead when scrolling, resizing, and sorting panels.
- Reduced the size of the distributed application binaries.

## 0.20.3 · 2026-10-09

### Fixes

- Statically link the VC++ runtime in Windows x64 builds so the installer preflight executable does not require preinstalled VCRUNTIME DLLs or block silent installation with a missing-DLL dialog.
- Check GUI, CLI, and desktop DLL runtime imports before packaging to prevent external VC++ runtime dependencies from reappearing in EXE, MSI, MSIX, or ZIP payloads.

## 0.20.2 · 2026-10-05

### Fixes

- Share sizing calculations between CLI content fitting and manual resizing, using rendered icon order and the last row’s label height. Tab groups fit all members and retain whole icon columns.
- Preserve fitted small panel sizes through window updates, database saves, and reloads instead of expanding them to the initial default minimum.
- Share edge positioning between CLI and drag snapping, using live window bounds and target-monitor DPI with a fixed 5-physical-pixel gap. Reject stale layout plans when window bounds or collapse state change after preview.

### Documentation

- Refined progressive Skill workflows: group and sort first, fit anchors, snap dependent panels, then verify. Also clarified the default folder list view, asynchronous loading, and conflict recovery.
- Document shared layout calculations, size persistence, WinGet manifest maintenance, and the scope of installation checks.

### Build

- Included the submitted 0.20.1 WinGet manifests and silent installation verification records.

## 0.20.1 · 2026-10-04

### Fixes

- Unified default solid backgrounds to `#202020` for dark themes and `#F3F3F3` for light themes at 85% opacity. Initial selection, material previews, and reset share the same defaults; existing custom colors remain unchanged.
- Point Skill installation prompts directly to the complete packaged directory for the Agent to copy and verify, avoiding PowerShell encoding conversion and truncated JSON output during installation.

### Documentation

- Added progressively disclosed workflows for grouping icons, fitting and snapping panels, sorting, tabs, folders, search, settings, and startup, including discovery, preview, apply, and verification steps.

### Build

- Validate versions, complete Skill files, and hashes in standalone EXE/MSI packaging; add checks for missing references, MSI installation paths, and release assets.
- Keep CI output limited to EXE, standard ZIP, portable ZIP, and their SHA256 files. MSI remains available through local packaging, with manifest checks that do not install anything.

## 0.20.0 · 2026-10-04

### New features

- Split the Skill into a compact entrypoint and task-specific references; export the complete multi-file bundle offline and include references in installation prompts and release packages.
- Added structured next-step hints for Agents: apply arguments after preview, receipt queries for pending or uncertain submissions, and state inspection for conflicts or unknown results. JSON help now describes the output contract.
- Improved help for users and Agents with command descriptions, relevant preview examples, value ranges, and required fields, plus structured behavior flags, field metadata, and example argument arrays.
- Added a CLI control switch in Settings, enabled by default. When turned off, queries and change requests to the running app are rejected, while offline help, schema discovery, and skill export remain available.
- Added a copyable Skill installation prompt with the CLI path matching the running app and installation steps for an Agent.

### Fixes

- Reject missing CLI option values before they consume `--dry-run` or other options and inadvertently apply a change.
- Unified recovery output for direct and shortcut plan submissions, retaining generated request IDs and complete replay arguments including the data directory.
- Released invalid graphics resources after draw failures in desktop panels, folder panels, search panels, and Settings, with up to three automatic retries instead of exiting the entire app or repeatedly reusing broken resources.
- Fixed search submitting an old frame after rendering was deferred, which could cancel a pending redraw.

### Performance

- Reuse base brushes in desktop and folder panels, search, and Settings; update colors and rebuild resources when the graphics context changes. Cache the Settings app icon texture and release it when leaving the relevant page.
- Skip selection measurements for items that are neither selected nor hovered; avoid resizing unchanged title layouts and skip emoji analysis for plain text.
- Reduced repeated sorting, temporary allocations, and monitor lookups in panel sorting and layout queries while preserving no-op write avoidance.

### Changes

- Unified log formats across the app, lower-level modules, and explicitly enabled render traces. ERROR remains the default log level, and normal interactions do not add continuous log writes.
- Group panel module entry points by responsibility, separate folder and rendering tests, and expand CLI/Skill discovery, installation, capability lookup, and error recovery guidance.

## 0.19.1 · 2026-10-04

### Changes

- Use an explicit EXE installer payload, omitting general guides, changelogs, and maintenance scripts while retaining runtime components, CLI/Agent files, the license, and build metadata.

### Documentation

- Update the Chinese and English feature illustrations with AI Agent integration, CLI + Skill, and the inspect, plan, preview, and apply workflow.

### Build and CI

- Validate the EXE installer file list and installation paths; reject wildcard inclusion, extra documentation, and missing CLI/Agent files.

## 0.19.0 · 2026-10-04

### New features

- Added offline CLI help for the overview, resource groups, and individual commands, with `-h`, `--help`, and JSON output. Generated mutation field descriptions from the protocol and added actionable error hints.
- Added `luciddesk-cli` and an Agent skill to query the running app, preview organization plans, and apply them. Supported JSON output, offline schema and skill discovery, request receipts, and timeout recovery. Packaging includes the CLI, schema, and skill files.
- Added content fitting, right-side column arrangement, and relative snapping commands. Choose icon columns, a target panel, side, and alignment; snapping retains the fixed 5-physical-pixel gap.
- Added folder panel fitting and explicit refresh. List view preserves its width, supports a visible-row limit, and checks folder snapshot readiness.
- Added ascending and descending name sorting for desktop panels through the CLI and unlocked panel context menus. Reapplying the same order does not write to the database.

### Fixes

- Fixed an application exit when sorting from a desktop panel menu.
- Fixed crashes when saving search settings, showing settings error prompts, or closing the font editor.

### Changes

- Reorganized the code structure for Settings windows, panel events, native menus, input handling, and task scheduling.
- Unified layout measurement, sizing, snapping, and arrangement calculations around a read-only layout context while keeping persistence and rollback behavior unchanged.
- Expanded CLI and Agent usage guides, module responsibility notes, and native window test isolation notes.

### Build and CI

- Added CLI command and control protocol tests, with layout plan and task scheduling reentry tests isolated in separate processes. Checked GUI and CLI version and lockfile consistency ahead of builds.

## 0.18.1 · 2026-10-03

### Changes

- Improved 16–64 px icons for File Explorer and property dialogs by aligning the outlines and gaps of the three color blocks to whole pixels. Larger icon sizes remain unchanged.
- Raised the minimum Rust version to 1.99 with stronger compile-time pointer checks for native interfaces, and simplified native interface arguments and string conversion in diagnostic tools.
- Separate material runtime, brush fallback, and window visual-tree code while preserving palettes, strength settings, system policy, and fallback behavior.
- Extract shared native menu themes and frames into `luciddesk-menu`, replacing implicit cross-crate source references in production code with explicit dependencies. Separate monitor-layout storage from backup recovery and clarify Shell entry and tunable-material type names.
- Renamed `desktop-hook` to `luciddesk-explorer` and its DLL to `luciddesk_explorer.dll`, with loading and packaging updated accordingly. Upgrade checks still detect when the old DLL is loaded.

### Performance

- Declare Windows API features per crate to reduce modules included in individual builds. Reuse unchanged application resources instead of recompiling icons and version resources after documentation edits.
- Generate only line-table debug information for CI builds and tests to reduce build artifact size. Include build-configuration environment variables in cache keys.

### Upgrading

- Replace the complete app package when upgrading to keep the EXE and DLL from the same build.

## 0.18.0 · 2026-10-03

### New features

- Added support for both EXE and MSI installers. Releases include EXE, standard ZIP, and portable ZIP by default; MSI can be built from source when needed.

### Changes

- Adjusted the spacing and proportions of the color blocks in the app icon to form a square overall silhouette while keeping the original gradient colors.
- Upgrade build tools to Rust 1.99.0 and Inno Setup 7.1.0 x64, and update CI components.

### Performance

- Use fast compression for EXE installers by default, with higher compression levels available. Reuse MSI installation-check components and compression caches to reduce repeated builds.
- Build the app once for standard ZIP, portable ZIP, and installers. Cache build dependencies and the Inno compiler in CI, and run language-resource and release-note checks in parallel.

### Upgrading

- Before switching package formats, uninstall the previous installer edition while keeping your settings.

## 0.17.0 · 2026-10-03

### New features

- Desktop panels support dragging a selection rectangle from empty space to select multiple icons. Hold `Ctrl` while dragging to toggle selection, hold `Shift` to add to the selection, and press `Esc` to cancel the current selection.
- Support color emoji in panel and tab titles, aligning emoji and text by their visible glyph centers.
- Added a Color icon rendering switch under Text & icons in Settings, enabled by default. Turning it off renders title emoji in monochrome. Changes apply immediately and persist.

### Fixes

- Use PNG frames at every app icon size to avoid gray edges from small DIB transparency differences and extra alpha premultiplication. Notify Shell to refresh icons after installation.
- Fixed a settings-window crash when reentrant painting reads shortcut or language preferences during desktop synchronization.
- Fixed files in desktop panels failing to drag into an open File Explorer folder window.
- Preserve panel icon sizes, file names, and multi-selection layouts when dragging files into File Explorer instead of switching to the default large drag preview.

### Testing

- Simplified duplicate tests and shared fixtures while retaining key regression scenarios. Updated settings layout and slider interaction tests, and added coverage for reentrant settings-window painting.

### Build and CI

- Added selection rules, drag image alpha conversion, WARP color emoji and Canvas offscreen rendering, and workspace documentation example tests.

## 0.16.2 · 2026-10-01

### Fixes

- Fixed icons dragged into a panel remaining as placeholders with their desktop originals still visible during background refresh. Resumed pending icon loads when the refresh finishes, even if its pixels have not changed.

### Performance

- Clear previous loading failures after a successful icon refresh to prevent repeated retry wakeups.
- Suspend ineffective retry timers while a load or refresh is running, resume processing on completion, and respect the icon scan interval when scheduling retries.

## 0.16.1 · 2026-10-01

### Fixes

- Fixed collected icons briefly reappearing on the native desktop after login startup: check membership before painting even without change notifications, and observe parent list notifications.
- Unified redraw protection across filtering entry points to block Shell-reentrant painting while preserving Peek and rename transaction boundaries.

### Changes

- Standardize resource names, internal communication identifiers, and environment variables on LucidDesk. The default data directory is `%LOCALAPPDATA%\LucidDesk`, with `LUCIDDESK_DATA_DIR` as the only override.

### Upgrading

- Removed compatibility with legacy-brand data folders, environment variables, and shortcut names, and old settings are not migrated automatically. Exit the old app before upgrading; if you used the legacy data folder, export a backup first and restore it in the new version.

## 0.16.0 · 2026-10-01

### New features

- Added a startup toggle in Settings → General and detect when Windows disables startup.
- Added MSIX packaging and desktop component caching; MSIX startup uses StartupTask and preserves its state across updates.

### Fixes

- Cleaned up this installation’s startup entry when uninstalling non-MSIX builds, and let the installer manage Start menu shortcuts.
- Improved slider and scrollbar colors and contrast in light settings.

### Documentation

- Added bilingual contribution guidelines, privacy policies, and usage, installation, and development documentation.

## 0.15.1 · 2026-09-30

### Fixes

- Used a consistent Windows application identity for the app and its Start menu and desktop shortcuts, independent of version and installation path.
- Cleaned up renamed, copied, and legacy-name shortcuts targeting this installation during uninstall, preserving links to other installations and applications.
- Notified Windows to refresh shortcuts and the application list after uninstall.

## 0.15.0 · 2026-09-30

### New features

- Added an installer with per-user installation or all-users installation in Program Files.
- Added Check for updates and Open update page in About; release packages are downloaded manually.
- Offer graceful app exit during installation and uninstall; keep user settings by default with a checkbox in the uninstall confirmation.

### Fixes

- Release the desktop DLL on exit so upgrades and uninstall can proceed.
- Checked for old components in Explorer before installing or launching LucidDesk to prevent crashes from mixed DLL versions.
- Correct uninstall messages and wait for the app and desktop component to exit before continuing.

### Documentation

- Simplified both READMEs and organize screenshots, package choices, upgrades, and build instructions.

### Build and CI

- Publish the installer, standard ZIP, portable ZIP, and SHA256 checksums from tag builds.

## 0.14.0 · 2026-09-30

### New features

- Use the current folder’s classic Explorer background menu, including native commands and extensions.

### Fixes

- Follow the app language for folder type labels.
- Avoid reloading panels when dismissing file menus.

### Documentation

- Complete screenshots in both READMEs and show the illustration expanded and centered.

### Build and CI

- Build and publish only on tag pushes; the `v` prefix is optional for version tags.

## 0.13.0 · 2026-09-30

- Added file search, refresh-all-panels, and open-configuration-folder entries to the tray menu, with clearer grouping of common actions.
- Added a Windows 11 context-menu toggle for desktop panels, enabled by default, and applied system light/dark styling and DPI-aware spacing to fallback classic menus.
- Reorganized refresh, rename, view, and creation commands in panel menus so each shows Collapse or Expand according to the current state.
- Skip automatic backups when content is unchanged, prioritize manual actions and backup history, and unify back buttons on settings subpages.
- Updated the green three-panel icon, 15 ICO sizes, and About icon, with embedded resource checks during packaging and real interface screenshots added to both READMEs.
- Simplified startup by loading `luciddesk_desktop.dll` directly from the same folder instead of copying the DLL at startup.
- Adopt the MIT License with attribution to Yuchen95, and synchronize license information in About and release packages.
- Fixed language changes incorrectly closing panels, and require an explicit close request before starting the close animation.
- Refresh language-dependent text and fonts in place, preserving panel items, selection, scroll positions, and font search text without canceling active renames.
- Fixed the font-loading timer not being cleaned up promptly when canceling a previous language’s task, and fixed settings renderer refresh retries and stale interaction state from the old layout after a language change.
- Fixed Explorer crashes caused by a null host object when enumerating Open with commands.

### Upgrading

- Extract the complete new package when upgrading to avoid mixing old and new DLLs.

## 0.12.0 · 2026-09-30

- Added font-name search with multiple keywords, full-width Latin letters and digits, and common separators. Replaced candidate previews with a continuously scrolling list that marks the current and default fonts.
- Enumerate fonts and check language coverage in the background on the first visit to the font page, keeping settings interactive. Reuse the list within the open settings window, release it on close, and cancel unfinished loading without a process-wide candidate cache.
- Improved light and dark colors, placeholder contrast, focus feedback, and text cursor in the font search box, and added a clear button and `Esc` shortcut to clear input. The current font and search box stay fixed while the list scrolls independently.
- Align settings control spacing and selection states, reduce temporary font enumeration resources, and validate only the selected family when saving instead of rescanning every candidate.
- Fixed font handle cleanup when closing settings and release the text measurement cache, including its allocated capacity, with the settings renderer.

## 0.11.2 · 2026-09-30

- Simplified the **Change folder…** menu wording and saved the updated panel title when switching folders; reselecting the root directory now returns you to the root.
- Refined folder column sorting: modification time defaults to newest first and size to largest first, with name ordering for ties and unknown values last within their group.
- Reduced path allocations, unnecessary type sorting, and temporary memory overhead during folder icon updates, improving matching when refreshing large selections.
- Reload previously loaded search pages before replacing results, restoring selection, focus and the range-selection anchor by path; prevent false double-clicks when results change.

## 0.11.1 · 2026-09-30

- Improved pending icons in desktop and folder panels with scalable file and folder outlines, aligned with loaded icons and adapted to light and dark themes.
- Keep placeholders independent of icon fonts and free of continuous animations; retain recognizable outlines if icon extraction fails.

## 0.11.0 · 2026-09-30

- Added an optional **Show panels** global shortcut, disabled by default with `Ctrl + Shift + D` as the preset. It uses the same behavior as the tray action and supports custom key combinations and conflict reporting.
- Switch interface languages immediately and follow changes to the effective Windows display language in system mode.
- Preview fonts in the current language, show the default fallback font, and refresh candidates when the language changes. Unify translucent accent states across settings materials and light/dark themes.
- Update About to use the public project website and add links to downloads, the changelog and issue reporting.
- Use “panel” consistently throughout the interface and both READMEs, preserving user-defined names.

## 0.10.6 · 2026-09-30

- Added Simplified Chinese, Traditional Chinese, English, Japanese, Korean, German and Russian interfaces. Follow the system language or choose one manually; changes take effect after restarting.
- Adapt default fonts to the selected language and improve the settings sidebar, descriptions and option layouts for longer text.
- Added an English README, bilingual feature illustrations and privacy policy, and bilingual changelogs.
- Fixed compilation of the icon diagnostic example. CI now produces portable and standard ZIPs with SHA256 checksums and generates Release notes from the matching Chinese and English changelog sections.

## 0.10.5 · 2026-09-29

- Fixed delays, failed drops and temporarily missing icons when moving batches of items into or out of desktop groups; reduce latency while waiting for desktop synchronization.
- Fixed other panels unexpectedly covering the current panel when opening or closing menus, and reduced unnecessary stacking changes and flicker on clicks.
- Keep the search input at the same stacking level and topmost state as its panel. Clicking raises it only among desktop panels, and the search shortcut preserves desktop stacking.
- Improved background fallback when Windows disables Acrylic, Mica or Mica Alt, and improved sidebar selection and hover contrast in light and dark themes across all four materials.
- Improved panel and menu corners, icon font fallback and icon alignment on Windows 10; hide unsupported Mica and Mica Alt options.
- Fixed a DXGI crash while releasing graphics caches during shutdown, and improved rendering logs and crash dump collection in optional diagnostic packages.
- Windows 11 x64 is the primary maintenance platform, and Windows 10 has been verified on real hardware.

## 0.10.4 · 2026-09-29

- Update the underlying configuration reading and writing components.
- Reorganized the README and changelog to make startup, upgrades, backups and features easier to find.

## 0.10.3 · 2026-09-28

- Reduced duplicate memory usage when multiple desktop groups and folder panels display the same icons.
- Improved icon cache memory management while preserving icon updates and refresh behavior.
- Actual memory savings depend on the number of duplicate icons.

## 0.10.2 · 2026-09-28

- Rename the tray entry to “Show panels” to make panels hidden behind other windows easier to find.
- Simplified the About page, bringing together the product version, developer, system information and desktop connection status.
- Improved executable file properties and portable package documentation.

## 0.10.1 · 2026-09-28

- Rename the product to **LucidDesk**, retaining compatibility with the previous data directory.
- Added portable mode to keep configuration and layouts beside the application.
- Raise all panels with a tray click without changing their topmost settings.
- Default the first group to 3 columns × 4 rows in the upper-right corner of the primary work area; existing layouts are unchanged.
- Use “New group” consistently for new groups and group tabs.

## 0.10.0 · 2026-09-28

- Added desktop group tabs with switching, reordering, renaming, closing and keyboard shortcuts.
- Support detaching tabs into separate panels and dragging panels together to merge tabs; folder and search panels remain independent.
- Added global font and title separator settings, and unify text, borders and menus across materials.
- Improved search input and results with clearing, full-path hints, result counts and error retries.
- Let folder panels open subfolders inside the panel or in File Explorer.
- Disable search and preview by default until enabled in Settings, while preserving existing explicit choices.
- Improved stacking, dragging and recovery after desktop disconnection; fix brief window flashes.
- Reduced repeated background checks and icon loading to improve idle resource use.
- Fall back from unavailable Mica effects to Acrylic or solid backgrounds while preserving the material selection.

## 0.9.1 · 2026-09-14

- Improved backup management, default folder columns and settings interactions.
- Scale icons, text, rename boxes and drag previews together; adjust grid scaling to 50%–200%.
- Reduced repeated memory allocations during folder browsing, search and drawing.
- Improved folder refresh, desktop dragging and layout saving.

## 0.9.0 · 2026-09-14

- Added a list view for desktop groups and adjustable icon grid sizes.
- Added a size column to folder lists with resizable, automatically saved column widths.
- Improved sorting by name, type and size, with natural ordering for numbers in file names.
- Added **Back** and **Home** buttons, and fixed missing folder contents in some cases.
- Prioritize thumbnails for visible files and reduce repeated waits when returning to visited folders.
- Adapt file menus to the system light or dark theme and add “Open file location”.

## 0.8.1 · 2026-09-13

- Fixed empty desktop groups remaining on “Reading desktop items…”.
- Expand documentation for the three panel types, shortcuts, appearance and backups.

## 0.8.0 · 2026-09-13

- Store global settings separately from panel layouts; back up and restore both.
- The About page now includes the app icon, with simplified version information.

### Upgrading

- Starting with this version, the old experimental `hook-desktop.db` database is no longer read and is not migrated automatically.

## 0.7.1 · 2026-09-13

- Reduced repeated idle checks and folder refreshes to lower background resource use.
- Make panel borders respond to background opacity and material strength.
- Adjust the About page layout and fix clipped settings content.

## 0.7.0 · 2026-09-13

- Adapt panel text to the background automatically, with manual light or dark text options.
- Added an independent text backdrop protection option, disabled by default.
- Support fractional corner radii and fine adjustments with arrow keys.
- Adjust dark borders and settings page spacing.

## 0.6.1 · 2026-09-13

- Unified application, window and tray icons across display scaling levels.
- Tray menus now support rounded corners, icons, and app themes.
- Fixed a possible crash when clicking the tray repeatedly.

## 0.6.0 · 2026-09-13

- Show the system version and allow copying diagnostic information on the About page.
- Restrict enabling search or preview when the required program is not detected.
- Improved panel collapsing, settings toggles and menu animations; fix occasional settings window flashes.
- Improved folder sorting and settings saving.

## 0.5.0 · 2026-09-13

- Allow choosing PowerToys Peek or QuickLook for file preview, with separate paths and shortcuts.
- Support QuickLook previews for files, folders and system items such as the Recycle Bin.
- Search panels now support width adjustment, saved dimensions, and edge snapping.
- Improved search result text, icons and context menu layouts.
- Simplified settings pages and allowed resetting panel layout defaults.

## 0.4.2 · 2026-09-13

- Reorganized settings categories to make appearance, search, preview and backup options easier to find.
- Trimmed repeated explanations and highlighted shortcut scope and error-state messages.

## 0.4.1 · 2026-09-13

- Fixed multi-selection drag previews showing only the item under the pointer; previews now show all selected items.
- Preserve relative positions of selected items and improve drag visuals across display scaling levels.

## 0.4.0 · 2026-09-13

- Added a color page with presets, RGB adjustments and live previews.
- Allow adjusting Acrylic and Mica strength and remember their settings independently.
- Use a fixed Mica Alt effect without a separate strength control.
- Configure panel color and opacity independently while retaining the default theme background in Settings.

## 0.3.0 · 2026-09-12

- Added solid backgrounds with custom colors, HEX input and 0–100% opacity.
- Keep text and icons clear while adjusting background opacity.
- Sliders now support live previews, keyboard fine-tuning, and percentage input, and remember the last color when switching materials.

## 0.2.2 · 2026-09-12

- Restore the settings window fade-in animation and respect the Windows animation setting.
- Reduced flashes when opening windows.

## 0.2.1 · 2026-09-12

- Fixed settings content and its background appearing out of sync.
- Improved rendering during material changes and window resizing.
- Improved the About page version details, feature introduction and project homepage link.

## 0.2.0 · Feature baseline, not released separately

- Desktop groups, tray menus, file renaming and keyboard multi-selection.
- Folder panels, directory navigation, list sorting and Everything search.
- File preview, configuration backups, monitor layout persistence and desktop connection recovery.
- Panel moving, resizing and edge snapping.
