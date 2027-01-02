<!-- manual-version: 0.36.1 -->

# LucidDesk User Manual

[简体中文](usage.md) · English

Start with your first panel, then look up any task you need below.

## Start in five minutes

For LucidDesk 0.36.1. Requires **Windows 10 1809 (build 17763), x64, or later**. Mica and Mica Alt require Windows 11.

1. Install or fully extract LucidDesk and launch it. Find its tray icon near the Windows clock (expand hidden icons if needed).
2. Right-click the tray icon and choose **New desktop panel**.
3. Drag desktop icons into the panel to organize them by task, study, or project.
4. Drag the header to move a panel and its edges to resize it. Drag icons back to the desktop to remove them.

Closing Settings does not exit the app. Use **Exit LucidDesk** in the tray menu to quit. Need to install it first? See [installation and updates](installer.md).

With **Auto arrange icons** turned off on the Windows desktop, LucidDesk remembers where each icon was before it entered a panel. LucidDesk saves positions separately for each display layout. After a restart or when you reconnect a monitor, quitting the app or returning an icon from the menu restores it to its original spot if the layout, scaling, icon size and spacing match and the spot is free. If another icon occupies that spot, it stays put. Dragging an icon back to the desktop uses the drop location. With auto arrange on, Windows controls the order.

Earlier versions did not save desktop coordinates. After an upgrade, LucidDesk starts with the desktop positions it sees when it first collects those icons.

## Desktop panels

Click **…** in the panel header or right-click empty panel space to open the panel menu:

| Task | Action |
| --- | --- |
| Switch icon or list view | Open **View** and choose **Icons and names**, **Icons only**, or **List** |
| Sort by name, modified date, type, or size | Open **Sort by**; select the same field again to toggle ascending / descending |
| Pack icons without gaps | Enable **Auto arrange icons** in **View**; disable it to leave gaps |
| Position icons freely | Disable **Align to grid** in **View** (also disables auto arrange) |
| Temporarily hide panel contents | Choose **Collapse panel** (or enable **Auto-collapse**) |
| Fix the panel’s position, size, and name | Enable **Lock panel** (you can still organize icons, sort, or switch tabs) |
| Keep a panel above other windows | Enable **Always on top** |

### Per-panel settings, collapsing, and drag-and-drop

Open **… → Panel settings** to customize the current panel. A value you choose stays fixed even if it matches the current global value.

- For **dropdowns and segmented buttons**, select **Use global**. The current global value appears next to the setting name.
- For **switches, sliders, and checkbox groups**, a gray **Use global** label means the setting follows the global value. After you make a change, click the **Use global** button with the reset icon to restore that setting.

If a description or the reset button label is cut off, hover over the text or press `Tab` to focus the control. The text scrolls horizontally. With system animations off, hover to see the full text or use `←` and `→` to read it in sections. `Home` and `End` jump to the beginning and end. On sliders, these keys still adjust the value.

Choose **Restore default panel settings** and confirm to reset the panel’s layout and appearance. In a tab group, tab style, tab alignment, and expand on hover also go back to following the global settings.

To reset global layout settings, go to the bottom of **Settings → Panel layout** and select **Reset** next to **Layout and appearance settings**. This resets panel text styles and the settings on that page, including tabs, expand on hover, and the context menu switch. Windows 10 returns to the classic menu and Windows 11 to the new menu. Your **Static wallpaper refraction** and **Live wallpaper refraction** settings stay unchanged.

| Group | Page | Options |
| --- | --- | --- |
| Panel | **General** | Rename the panel or tab. Folder panels can open the current folder or change the mapped folder. Lock, always on top, auto-collapse, and hover behavior apply to the whole window. Auto-collapse always enables hover expansion and hides the separate choice. |
| Panel | **Panel layout** | Choose a view, arrangement, icon size, and shortcut arrows. In **Icons and names**, drag **Icon scale** to change size and spacing together. Folder panels also offer subfolder behavior, sorting, and list columns. |
| Appearance | **Theme & materials** | Set the theme, border, and background. Turning off **Show background** hides the material controls and preview while preserving your choices. |
| Appearance | **Title & text** | Choose bold titles, a header divider, text color, shadows, and contrast backing. A tab group has a tab bar and hides the standalone title weight option. |

Search panels put **Show shortcut arrows** under **General** and text settings under **Text readability**. Arrows are off by default. Change the default under **Settings → Panel layout → Icon display and arrangement**. Corner radius and edge snapping apply globally.

- **Expand on hover & auto-collapse:** Enable **Expand on hover** in **Settings → Panel layout** to peek inside a manually collapsed panel and collapse it again when the pointer leaves. With **Auto-collapse** enabled, the panel collapses ~600 ms after the pointer leaves and expands ~120 ms after hovering the title bar (if manually collapsed while hovering the title bar, move away and back once to trigger). Turning off auto-collapse restores your last manual choice.
- **Free placement:** Icons dragged in from the desktop land where you release them. When dragging several icons in at once, the panel keeps their relative spacing if Windows provides positions and otherwise places them in sequence from the drop point. Icons may overlap, the icon you just dragged appears on top, and this stacking order is preserved after a restart.
- **Drag preview for large or spread-out selections:** When selected icons are far apart or numerous, the drag preview shows only the grabbed icon and the selected count. Releasing the mouse still moves all selected items.
- **Drag to external apps:** Drag files directly from a desktop panel into Windows Terminal and other apps (for example, to insert paths). Dragging an icon across another window and back onto a panel places it where you release it.

> **Safety note:** Collecting icons, removing them from a panel, or closing a panel does not delete files. Context-menu commands such as delete, rename, and cut affect real files, even when the panel is locked.

### Icons only

Choose **Icons only** under **View** in the panel menu to hide filenames and view full names on hover. When **Icons only** is active, an **Icon size** menu appears (**Small**, **Medium**, or **Large**). Switch back to **Icons and names** to show filenames again.

### Automatic classification & desktop organization

Manage classification rules directly under **Settings → Automatic classification**, and launch the dedicated **Organize now** preview window anytime to group existing icons—**original files always stay in place on disk**.

1. **Manage rules:** First create the desktop panels you want as destinations, then open **Settings → Automatic classification**:
   - The overview shows whether automatic organization is on, how many rules are enabled, and whether any targets are missing. Use **Automatically organize new icons** to change the setting or **Organize now** to preview existing icons.
   - When the list is empty, choose a template under **Quick-start templates** to prefill a rule for documents, images, videos, audio, archives, apps and installers, or shortcuts. You can also use **Rule templates** or **Add rule** above the list.
   - Choose a **Target group** and an **Icon type**. You can filter by **Extensions**, a **Keyword**, or a regular expression. Press `Ctrl + A` to select all text in a field.
   - Before saving, select **Preview**. **Match preview** shows how many ungrouped icons would move to the target group and up to three examples. Icons that match an earlier rule are counted separately. Previewing does not save the rule or move any icons.
   - Each row shows the target group and conditions. You can enable, disable, edit, or delete the rule there. The first available matching rule wins. Drag the left handle or focus a row and press `Alt + ↑` or `Alt + ↓` to change its priority.
   - Deleting a rule requires confirmation. Click **Undo deletion** below the list to restore one rule or a batch of consecutive deletions.
2. **Organize existing icons:** Click **Organize now** in **Settings → Automatic classification** or choose **Organize now** from the tray menu to open the dedicated preview window and scan unassigned desktop icons:
   - **Icons to organize** are grouped by destination with the matched rule number. **Skipped icons** start collapsed—click to expand and check why items were skipped (temporary download or program lock files, .tmp files idle for less than 60 seconds, virtual system icons, or no matching rule). Use **Manage rules** in the footer to jump back to Settings.
   - If you edit rules while a preview is open, a banner prompts you to click **Refresh preview**. If desktop items change before applying, LucidDesk refreshes the preview with a diff and asks you to confirm.
   - Use **Undo last organization** once to undo the latest successful batch before reloading the workspace or quitting LucidDesk. Icons that have since been moved, replaced, or deleted are skipped.
3. **Automatically organize new icons:** Turn on **Automatically organize new icons** to classify newly added desktop icons automatically; existing icons remain managed via **Organize now**.

### Find or hide panels

- Click the tray icon or right-click and choose **Show all panels** to bring the panels to the front. Under **Settings → General → Desktop actions**, turn on **Enable global shortcut** to use `Ctrl + Shift + D` by default.
  This brings panels forward temporarily. When you switch apps, ordinary panels return to the desktop. To keep a panel above other windows, toggle **Always on top** in that panel’s **…** menu. Tabs in the same window share this setting. Turning it off leaves other windows unchanged. Exiting the Windows snipping overlay (`Win + Shift + S`) also leaves the setting intact.
- **Double-click to hide icons and panels:** Enable under **Settings → General → Desktop actions**. Double-click empty desktop space to hide desktop icons and panels. Double-click again, click the tray icon, or choose **Show hidden panels** from the tray menu to restore them.

## Tabs

Combine related desktop panels into one window and switch between them using tabs.

- Choose **New tab** from the panel menu or press `Ctrl + T` to create a tab.
- **Move the whole panel** by dragging its header or a tab immediately. To merge the entire group, drag it onto another desktop panel’s header and release when the merge preview appears.
- **Move one tab** by holding the left mouse button on it for 0.3 seconds. When the tab lifts, drag sideways and release as soon as the neighboring tab starts sliding aside. Drag outside the header to see a temporary panel showing that tab’s contents. Drag back to keep reordering, release over another desktop panel’s header to move the tab there, or release on the desktop to detach it. Press `Esc` to cancel. Locked panels allow reordering within the same panel.
- You can also right-click a tab and choose **Detach as panel**.
- **Switch or close:** `Ctrl + Tab` moves to the next tab, `Ctrl + Shift + Tab` moves to the previous tab, and `Ctrl + W` closes the current tab.

Under **Settings → Panel layout → Tab style**, choose **Tab** for a short underline that matches the current title color by default. Turn on **Use accent color for tab underlines** to use the Windows or custom accent color on every panel with the **Tab** style. The **Button** style keeps its neutral, translucent rounded background. Both styles support the same alignment options.

Under **Settings → Panel layout → Tab alignment**, choose **Fill** (default) or **Left aligned**:
- **Left aligned** sizes each tab to fit its title and keeps the collapse and menu buttons visible. Wider tabs shrink first when space is tight. Hover over a shortened title to see the full name.
- **Fill:** Keeps the active tab visible on overflow; switch other tabs via the context menu or keyboard shortcuts.

Under **Panel settings → Panel layout → Tabs**, you can set either option independently. For example, choose **Button** and leave alignment on **Use global**.

> Only desktop panels support tabs; folder and search panels cannot merge. Closing a tab does not delete files, and closing the window closes all tabs inside it.

On translucent panels, tab highlights and drop indicators adapt to the panel text color. Mica Alt uses the theme, and more opaque solid panels use the fill color. Solid colors default to `#E9EDF2` in light mode and `#202020` in dark mode at `85%` opacity. Upgrades preserve custom colors.

## Folder panels

1. Choose **New folder panel…** from the tray menu and select a folder.
2. Double-click (or press `Enter`) to open a subfolder; press `Alt + ←` to go back. The panel restores your previous scroll position and reselects the subfolder you just left (if it was moved or deleted, it keeps the scroll position and selects nothing else).
3. Under **View** in the panel menu, switch between **Icons and names**, **Icons only** (Small / Medium / Large), and **List** view. In list view, click column headers to sort or use **Columns** to customize additional columns.

Contents refresh automatically when files change. Press `F5` to refresh manually. When folder contents have not changed, the panel keeps its loaded icons and current hover state. Set the default for **Open subfolders in** under **Settings → Folder panels**. To open subfolders in File Explorer for Downloads alone, choose **File Explorer** under **Panel settings → Panel layout → Open subfolders in**. While browsing a subfolder, **General** shows both the current path and the mapped folder. **Bold titles** and **Colored folder icon** under **Title & text** inherit the folder panel defaults.

> **File operation notice:** Dropping files in copies them to the current directory. Delete, cut, rename, and paste modify real files. Closing a folder panel does not delete the directory.

Folder panels share a 32 MiB thumbnail cache. Collapsing a panel keeps frequently used thumbnails available. Closing the last folder panel clears the cache. When Windows reports low memory, LucidDesk releases thumbnails outside the current views first.

Copy diagnostics from **Settings → About** and look for `Folder thumbnail cache`. The `bytes` field counts each image size against the budget, `unique_bytes` counts shared pixel buffers once, and `cold_bytes` counts bytes awaiting eviction. `Folder thumbnail totals` tracks hits, loads and evictions by reason for the current session.

## Everything search

1. Install and run Everything separately (version 1.4 or newer with IPC enabled).
2. Open **Settings → Everything search**. When the status shows that Everything is running, turn on **Enable search panel**. Select **Refresh** to check again after starting Everything.
3. Type a filename or query and double-click (or press `Enter`) to open a result. Press `Ctrl + Enter` to open the file location, or `Ctrl + Shift + C` to copy the full path.

Settings checks the service as soon as you open the page. The version, protocol, and instance name may appear a moment later. With multiple instances running, LucidDesk prefers IPC3 and then the default instance within the same protocol.

- With Everything 1.5 and IPC3 change notifications, the pane checks results in the background. You can keep using the list while it checks. The list updates only when its entries change. With Everything 1.4.1 over IPC2 or an instance without notifications, press `F5` to refresh.
- Scroll down to load more results without losing your place. If a refresh shortens the list, the scroll position stays within the loaded results.

Try `ext:pdf` for PDFs or `folder:` for folders. If no results appear, confirm Everything is running with IPC enabled and press `F5` to retry.

## File preview

1. Start QuickLook, or start PowerToys and enable Peek.
2. Open **Settings → File preview**, select your preview app, and turn on **Enable file preview** (defaults to `Space`, customizable).
3. Select a file in a panel and press `Space` to preview it.

If you just started the preview app, select **Refresh**. You can use it as soon as the status says it is running. Version details may appear later. With preview enabled, LucidDesk keeps your current selection if the new app is unavailable.

Choose a shortcut that does not conflict with **Show all panels**, file commands, or search commands. If a saved shortcut conflicts, LucidDesk uses `Space` for the session and leaves the configuration file unchanged at startup.

> Everything and preview tools are not bundled with LucidDesk and are off by default. Check each tool’s own OS requirements (such as [PowerToys](https://learn.microsoft.com/windows/powertoys/install)), as LucidDesk’s Windows 10 1809 minimum does not guarantee third-party compatibility.

## Theme, materials and appearance

Choose the theme, window material, context menu style, and text readability in **Settings → Theme & materials**. Adjust corner radius, borders, tabs, **Color emoji**, and snapping in **Settings → Panel layout**. Mica and Mica Alt require Windows 11.

Panels that follow the global **Icon scale**, **Corner radius**, or **Effect strength** setting show a live preview as you drag its slider. Release to save the final value, or drag back to the original position before releasing to keep the previous setting.

New workspaces follow Windows for both **Theme** and **Accent color**, using **Acrylic** as the default material. Choose **Custom** under **Accent color** to tint switches and selection indicators; turn on **Use accent color for tab underlines** in **Panel layout** to apply it to tab underlines as well.

### Theme modes & wallpaper adaptation

- **System default / Light / Dark:** Uses one shared theme for panels, Settings, dialogs, and standard menus.
- **Follow wallpaper:** Reveals **Wallpaper scope**—choose **Panels only** (panels adapt to the wallpaper while Settings, dialogs, and standard menus follow Windows) or **Entire app** (everything adapts together).
- **Custom:** Set **App theme** and **Panel theme** independently (for example, keep the app dark while panels follow the wallpaper). Upgrades preserve existing combinations; an individual panel’s theme always takes priority, and selecting **Use global** restores syncing.

With **Follow wallpaper** active, LucidDesk measures the visible primary-display wallpaper (light theme for bright wallpapers, dark for dim ones), dampens isolated highlights or shadows, and keeps the current theme on near-balanced scenes to avoid flicker during slideshows. It re-evaluates whenever the wallpaper changes, falls back to the system theme if unreadable, and uses the underlying Windows static wallpaper when third-party animated wallpapers are running.

### Materials, rendering mode & snapping

- **Solid color:** Pick a preset or fine-tune RGB / HEX values and panel opacity; click **Restore default color** to restore the default color and opacity.
- **Liquid Glass:** Adjust refraction and edge highlights with **Effect strength**. See [Live wallpaper refraction](#live-wallpaper-refraction) for the app list and settings.
- **Acrylic & Mica:** Adjust **Effect strength** (centered is default); Mica Alt uses a fixed effect. Effect strength applies to panels, the search box, and the material preview, while Settings and dialogs keep their own default strength (or the theme background in solid mode).
- **Custom rendering** is the default. It lets you adjust the corner radius and has no system shadows. On Windows 11, you can switch all panels to **System rendering** under **Settings → Theme & materials → Rendering mode** for native shadows. Then choose **Square corners**, **Small corners**, or **Standard corners** under **Panel layout → Corner style**. **Show border** is available in both modes.
- With **Edge snapping** enabled, adjust **Snap gap** under **Moving and snapping** to set the gap in pixels between panels or between a panel and the screen edge. Set it to `0` for flush alignment. The readout updates as you drag, and the new gap takes effect on release. Each arrow key adjustment takes effect immediately.

### Live wallpaper refraction

Choose **Liquid Glass** in **Settings → Theme & materials**, then apply a live wallpaper to your desktop in the wallpaper app. **Live wallpaper refraction** and **Static wallpaper refraction** are both on by default. LucidDesk prefers the live image and falls back to the static Windows wallpaper when it finds no suitable player window.

LucidDesk has window detection rules for the **22 apps** below. We verified that LucidDesk detects the **Wallpaper Engine** player window on a Windows PC. **For the other 21 apps, we’ve tested only the detection rules** using sample filenames and paths. Detection can vary with the app version, installation folder, and playback method.

| Wallpaper source | Apps or components |
| --- | --- |
| Desktop wallpaper apps | Yuanqi Desktop (元气桌面), Bird Wallpaper (小鸟壁纸), UPUPOO, Feihuo Live Wallpaper (飞火动态壁纸), Huoying Video Desktop (火萤视频桌面), 360 Huabao (360 画报), N0va Desktop, MirrorStar Wallpaper |
| Hardware vendors’ wallpaper tools | Aura Wallpaper in ROG Armoury Crate, Razer Axon |
| Music players | QQ Music desktop wallpapers. Turning on desktop lyrics alone does not start live capture. |
| Wallpaper engines and players | Wallpaper Engine (including web wallpapers), Lively Wallpaper, ScreenPlay, Sucrose, Wallpaper Alive, Wallpaper Play |
| Desktop customization tools | AutoWall, AwesomeWallpaper, DeskScapes, MLWapp, RainWallpaper |

**If the wallpaper looks still**, check that you applied it to the display containing the panel. The player window must cover the entire panel. If the panel spans displays, try moving it onto one display. Some players need their original folder structure. Running mpv or VLC on its own does not start live capture.

For a still image only, turn off **Live wallpaper refraction** and leave **Static wallpaper refraction** on. If both are off or no image is available, the translucent tint and edge highlights remain. Live refraction uses slightly more GPU power. Desktop icons may appear in the captured image, and Windows may show a capture border.

**Request support or report a problem**

If your wallpaper app is missing from the list or live refraction still doesn’t work with a listed app, [open a GitHub issue](https://github.com/Yuch3nE/luciddesk/issues/new).

- Include the wallpaper app’s name and version, your Windows and LucidDesk versions, the wallpaper type (such as video, web, or scene), and what you see.
- If available, share the app’s official download link and the player filename shown under **Details** in Task Manager (for example, `wallpaper64.exe`). Omit the full file path.

### Context menu style

**Context menu style** controls Windows 11 file menus, panel backgrounds, tabs, the search box, and their submenus (classic file menus, **Show more options**, and native folder background menus always follow the app theme):

- **Standard** (default): Uses the app theme and the panel’s material type at default menu strength (or the app theme background in solid mode).
- **Immersive:** Inherits the panel’s theme, material strength, custom solid color, opacity, text color, shadow, and contrast backing (readability may vary over high-contrast backgrounds). Text color is determined when the menu opens (using the click area for local adaptive text), and Liquid Glass blurs content behind the menu.

When upgrading or restoring a backup, the legacy Follow panel option resets to **Standard**, while an explicit **Immersive** choice is preserved.

### Panel text and shadows

Set **Panel text** defaults in **Settings → Theme & materials**. To adjust a desktop or folder panel individually, open **Panel settings → Title & text**. For a search panel, open **Text readability**.

Both automatic text color options estimate the background using the panel theme, material, strength and wallpaper colors. They target a contrast ratio of 4.5:1 for normal text. If only one text color meets the target, it takes priority. If both do, keeping the current color reduces flicker. File dates, sizes, inactive tabs and search result paths can become more opaque to improve readability.

- **Auto · Panel** chooses one text color for the whole panel. If some areas remain hard to read on a mixed background, try the local option.
- **Auto · Local** chooses colors independently for titles, tabs, file names and buttons. A label crossing a distinct boundary can use black text on the bright side and white text on the dark side. Labels over dense stripes and individual button icons keep a single color.

Choose **Follow theme** to stop switching text colors with the wallpaper, or select a fixed light or dark text color.

With **Text shadow** set to **Automatic**, panels, search and menus add shadows only to light text when needed. Dark text gets no white shadow or individual light background. If some file names are hard to read over dark patches, try **Auto · Local** or enable **Text contrast backing**. Select **On** to give dark text a soft light shadow.

Open **Panel settings → Title & text** to customize **Text shadow**, **Shadow style**, and **Text contrast backing**. Turning shadows off hides the style selector and keeps your choice. Turning on **Text contrast backing** hides both automatic color options. The panel uses one text color based on the theme, solid fill or your manual choice. It darkens or lightens the background only when sampled contrast is low. Set their defaults under **Settings → Theme & materials**.

Liquid Glass and translucent solid colors sample the wallpaper. Acrylic and Mica sample it when the current theme and material strength allow it to affect readability. Still images work with refraction off. Animated wallpapers require **Live wallpaper refraction**. Mica continues to use the Windows wallpaper. When sampling is unavailable, the panel uses the material and theme colors. Fine patterns, moving content and other windows can cause actual contrast to differ from the estimate.

### GPU acceleration

In **Settings → General → Graphics**, **GPU acceleration** is on by default. **Preferred GPU** defaults to **Automatic**, so Windows chooses the GPU. You can also select a specific GPU. Turning acceleration off switches panels to CPU rendering (WARP) immediately. Turning it back on restores the previous GPU selection.

### Global defaults and individual panels

Use **Settings → Panel layout → Icon display and arrangement** to set the default view, icon size, and arrangement. Desktop panels support three arrangements.

| Arrangement | How icons are placed |
| --- | --- |
| **Auto arrange** (default) | Fills gaps in the current order. Use **Sort by** in the panel context menu to change the order. |
| **Grid** | Keeps icons in their assigned cells and preserves gaps. |
| **Free** | Lets you place icons anywhere, including on top of each other. |

The panel context menu still uses **Auto arrange icons** and **Align to grid**. Auto arrange enables grid alignment. Leave only grid alignment on to keep gaps. Turn off grid alignment to place icons freely.

Open **Panel settings → Panel layout** and select **Grid** under **Arrangement** to keep this panel on a grid. Icon size can still follow the global value. Select **Use global** in the same row to sync the arrangement again.

**Settings → Folder panels** controls the default folder view and visible columns. Folder panels also offer **Sort by** and **Sort direction** under **Panel layout**. In list view you can choose which columns to show. Choose **Use global** to resume syncing one setting, or **Restore default panel settings** to restore all inherited settings together.

When you first open an older workspace or backup without inheritance records, LucidDesk compares the view, icon size, arrangement and visible columns with the saved global defaults. Matching settings follow the global values. Other settings keep their values. From then on, choosing a value in the panel settings pins it even if it matches the global value.

**Icons and names** uses **Icon scale** (`50%–200%`). **Icons only** uses **Icon size** (small, medium, or large). Switching views preserves each setting. List view hides icon sizing and arrangement controls.

### Fonts and language

Search and choose a font supporting the active language in **Settings → Fonts**. Switch among 7 interface languages in **Settings → General → Language**. Both changes apply immediately.

### Common switches

LucidDesk connects to the Windows desktop when it starts. If Explorer is still starting, LucidDesk retries silently for the first 30 seconds. If the desktop is busy, the component fails to connect or icon synchronization breaks, a warning appears once. Retries continue after you close the warning. Folder panels and search remain available.

A mention of **Stardock Fences** means Explorer has loaded its desktop component. The cause of the failure is still unknown. If the problem persists, pause desktop icon management in other apps and choose **Settings → About → Status → Reconnect**.

**Copy** in an error dialog copies a diagnostic record in English with its diagnostic ID. For a full report, choose **About → Copy diagnostics**. Reports preserve original filenames, paths and historical logs. Review them for personal information before sharing.

- **Start at sign-in** is under **Settings → General → Startup**. The switch shows whether Windows allows this copy to start at sign-in. If Windows has disabled it, select **Manage Windows startup apps** to re-enable it. In EXE and ZIP builds, **Remove startup entry** removes this copy’s registration while preserving the Windows disabled state.
  - When switching installations, EXE and ZIP builds only take over entries that use the standard startup command. The Windows enabled or disabled state is preserved. Renamed portable copies must have verifiable version information on a local drive. Custom commands and unrecognized entries are left untouched.
  - If LucidDesk can confirm the startup path but cannot read the Windows startup state, the switch is temporarily unavailable. Check Windows Startup Apps, then return to **General**.
- The **Windows 11-style context menu** switch under **Settings → Panel layout → Window behavior** applies to items in desktop panels, folder panels, and search results. The switch is off by default on Windows 10 (classic menu) and on by default on Windows 11. When it’s on, choose **Show more options** to open the classic menu for that selection.
- Classic file menus and their submenus use the app theme even when a panel has its own theme. When LucidDesk follows the system, these menus use the Windows app theme. Windows high contrast takes priority.
- Hold **Shift** and right-click an item to open its classic menu with any available extended commands. For files selected across folders, the menu offers only the Cut, Copy and Delete actions supported by every item.

If an option is missing, verify your version and OS details in **Settings → About**.

## Backup and restore

### Save a backup

Open **Settings → Backup & restore** to check backup status. Click **Back up now** to create a manual snapshot, or choose **Export** or **Backup folder**. **Automatic backups** are on by default. LucidDesk saves changes to settings and layouts and skips unchanged snapshots. Under **Automatic backup policy**, you can adjust the minimum interval (5 minutes by default) and the number of automatic backups to keep (10 by default).

**Recent backups** shows the three newest snapshots. Select **Restore…** to review a snapshot before restoring it. Use the **…** menu to export or delete it. Select **View all** to browse the full history. Before moving to a new PC, export a backup copy and transfer your original files separately.

### Restore a backup

1. In **Recent backups** or **Backup history**, click **Restore…** next to the snapshot you want. For a backup stored elsewhere, click **Restore from file…** and select the file.
2. Review the integrity check and confirm. LucidDesk automatically saves a **Pre-restore** snapshot before applying the backup.
3. Verify your panels and folder paths. To use search or file preview, make sure the corresponding app is running.
4. To revert, click **Undo this restore…** near the top of **Backup & restore**, or restore the corresponding **Pre-restore** snapshot from history.

> **Restoring replaces your current workspace and main configuration without merging them.** Backups exclude your files, external tools, plugin settings, and which plugins are enabled. To move your plugin settings, copy the `plugins` folder from your data directory separately.

Editing settings while a restore is being prepared cancels that restore; stop editing and select the backup again. When exporting, choose a new filename—you cannot overwrite the active database or use `workspace.db` or `config.toml`.

<details>
<summary>Where are backups saved? How do I export one?</summary>

Expand **Configuration maintenance** under **Settings → Backup & restore** and click **Open folder** to open your active configuration directory; backups live in its `backups` subfolder. Installed and standard ZIP builds default to `%LOCALAPPDATA%\LucidDesk`; portable builds default to `data` beside the app.

Use **Export** in the top overview card under **Settings → Backup & restore**, or reload settings from disk in **Configuration maintenance**. You can keep 10, 20, or 50 automatic backups. After a successful restore and reload through the app, LucidDesk keeps the new **Pre-restore** snapshot and up to four earlier ones. Manage manual backups, exported copies, renamed snapshots, and legacy unmanaged backups yourself.

Backup files have no fixed size cap. When creating, exporting, or restoring large backups, keep sufficient free space on the drives holding your system temp folder, backup folder, and workspace. If space runs out or verification fails, LucidDesk reports an error and keeps any existing exported file; if a pre-restore snapshot cannot be created, the restore stops safely.

</details>

### Update LucidDesk

Open **Settings → About** to check your version and edition. Under **Software updates**, all editions can display the installed version’s release notes. Standalone editions can also check for and install updates.

- **View release notes** opens the installed version’s notes offline. To browse older versions online, choose **Changelog** under **Project resources**.
- Standalone editions show **View update** when a newer version is available. A dot also appears beside **About**. Opening the notes does not start a download.
- To report a problem, check the desktop connection and copy diagnostics under **Status**, then open the issue tracker under **Project resources**. Remove personal paths and sensitive filenames before sharing.

For Microsoft Store installations, go to **Settings → About → View in Microsoft Store** to update the app; for sideloaded MSIX packages, get updates from your original source. Neither build checks CNB or GitHub for updates.

**Choose an update source**

For installed, standard ZIP and portable editions, open **Software updates → Update source**.

- **Auto** (default) checks CNB and GitHub in parallel, preferring the newest stable version received. For the same version, the faster response wins. Only one package downloads at a time. If the transfer fails or stays slow, Auto can restart it from the other source.
- Choose **CNB** or **GitHub** to use only that source for version checks, new release notes and downloads. Changing the source clears the previous result and check time. Select **Check for updates** to check immediately or **Check again** after a failure.

Auto also compares the package name, size and SHA-256 with the website’s `release.json` for the same release. A mismatch stops the update. If the website is unavailable or lists another version, the source checksum is still required. For manual downloads, expand **SHA-256** on the website to view or copy the full hash.

**Install an update**

1. Save or export a backup in **Backup & restore**. Return to **About** and select **Check for updates**. **Last checked** shows the local time of the last successful check in this session.
2. Select **View update**, review the changes and upgrade notes, then choose **Download update**. The progress bar shows the current stage. You can cancel before installation or retry after a failure.
3. After verification, select **Install and restart**. The updater has a blue and purple double-arrow icon. After the restart, confirm the version in **About**.

**Automatically check for updates** is on by default. LucidDesk checks shortly after startup and every six hours thereafter. You can still check manually if you turn it off.

Standard and portable ZIP updates recheck free space before closing the app. If space is low, free up space on the installation drive and retry. If the updater reports a file conflict, back up the named file and move it outside the program folder. If startup cannot be confirmed, keep the recovery folder while you check whether the new version starts.

For manual updates, choose **Exit LucidDesk** from the tray first and use the same package format. Keep the `data` folder and extensionless `portable` marker when replacing portable files. See [installation and updates](installer.md) for details.

## Agents and the command line

To let an external agent help organize your workspace:

1. Open **Settings → General → Automation** and confirm **Allow CLI and Agent control** is enabled (on by default).
2. Click **Copy prompt** under **Set up Agent skills** and send it to your agent (copying the prompt does not install anything or alter your desktop).
3. Have the agent inspect your current layout and preview its plan before applying changes.

Good practices:
- **Review diffs:** If a preview summary is truncated or mentions additional changes, ask the agent to inspect the full diff before confirming. The CLI also supports read-only organization previews, search status checks, and paginated reads of folders and search results.
- **Concurrency & timeouts:** If a preview reports waiting for a save or another backup task, wait per the returned guidance and preview again. If a submission times out, check its receipt before retrying to avoid duplicate actions.
- **Backup commands:** The CLI can list, create, export, and restore backups (exports never overwrite existing files; restores save a pre-restore snapshot first). See the [CLI guide](cli.md#english-quick-start), or use **Backup & restore** directly.
- External agents may receive filenames, paths, and layout details in query results. Choose a provider that meets your privacy needs. Turning off **Allow CLI and Agent control** blocks further requests to the running app, including receipt queries. It does not cancel work you already submitted.

## Keyboard and file operations

Click a desktop or folder panel to focus it before using these shortcuts. Search results also support opening, previewing, refreshing, selecting all, copying, cutting, and deleting. The results list does not support renaming with `F2` or pasting files with `Ctrl + V`.

| Shortcut | Action |
| --- | --- |
| `Enter` | Open selected items (enters subfolders in folder panels by default) |
| `Space` | Preview selected file (when enabled; customizable) |
| `F2` | Rename one item |
| `F5` | Refresh the current panel |
| `Ctrl + A` | Select all items in the panel (or all text inside rule editor inputs) |
| `Ctrl + C` / `Ctrl + X` / `Ctrl + V` | Copy / cut / paste |
| `Delete` | Delete real files |

<details>
<summary>More selection, navigation, search, and organization shortcuts</summary>

- `Ctrl + click`: toggle individual items; `Shift + click`: select a contiguous range.
- Arrow keys, `Home / End`, and `PageUp / PageDown`: move selection.
- Hold `Shift` while navigating to extend selection; hold `Ctrl` to move focus only (`Ctrl + Space` toggles selection on the focused item).
- `Shift + F10` or Menu key: open the context menu; `Esc`: cancel dragging or clear selection.
- While renaming: `Enter` confirms and `Esc` cancels.
- Folder panels: `Alt + ←` returns to the parent folder.
- Search panel: `Ctrl + Enter` opens the file location; `Ctrl + Shift + C` copies the full path.
- Automatic classification rules (Settings → Automatic classification): focus a rule row and press `Alt + ↑` / `Alt + ↓` to adjust priority; press `Esc` while editing a rule to cancel editing.

</details>

## Troubleshooting

| Problem | Try this |
| --- | --- |
| Missing panels | Expand hidden tray icons and click the LucidDesk tray icon to show all panels |
| Cannot collect desktop icons | Check **Desktop connection** in **Settings → About** and click **Reconnect**; avoid running multiple desktop organizers |
| Slow updates after dragging | Desktop panels only update icon membership—check connection status in **About**; dropping large files into a folder panel copies real files and depends on disk speed |
| Desktop panels are unavailable | Wait for automatic recovery or select **Reconnect** in **About**. If the issue persists, copy diagnostics and note the diagnostic ID in the warning. |
| Desktop and panel Recycle Bin icons disagree | Report the preceding file action—there is no need to empty the Recycle Bin |
| Search or folder panel reports worker stopped | Reopen the panel as prompted; if it persists, copy diagnostics instead of repeatedly dropping files |
| Search or preview unavailable | Confirm the tool is running and the feature toggle is enabled. Everything also needs IPC enabled. |
| Files do not open after moving computers | Verify that original files were copied and that drive letters or folder paths still match |
| Restore fails | Keep your current data and backup file, read the error details, and do not delete config files directly |

Still stuck? Copy diagnostics from **Settings → About** and [report an issue](https://github.com/Yuch3nE/luciddesk/issues). Remove personal paths and sensitive filenames before sharing.

Want an agent to help organize your desktop? See the [CLI guide](cli.md#english-quick-start).
