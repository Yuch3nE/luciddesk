import { releasesUrl, storeUrl } from '../lib/downloads';
import { manualEn } from './manual';
import type { HelpPage } from './help';
export const helpPagesEn: HelpPage[] = [
  {
    "slug": "installation",
    "label": "Installation & updates",
    "title": "Set up your desktop.",
    "description": "Choose a package, install LucidDesk, and keep your layout when you update or move to another computer.",
    "sections": [
      {
        "id": "choose",
        "title": "Choose a package",
        "html": `<p><strong>We recommend <a href="${storeUrl}">installing LucidDesk from Microsoft Store</a>.</strong> The Store handles installation and future updates automatically.</p><p>Requires Windows 10 1809 (build 17763), x64, or later; Windows 11 x64 is the primary tested and maintained platform. Mica materials require Windows 11, and Everything or preview tools have their own system requirements.</p><p>For standalone packages, choose CNB or GitHub in the <a href="/#download">homepage download section</a> or visit <a href="${releasesUrl}">GitHub Releases</a>:</p><ul><li><strong>Installer (<code>setup.exe</code>):</strong> choose an install folder, add Start menu and uninstall entries, and keep settings when updating (installing for all users requires administrator permission).</li><li><strong>Portable (<code>portable.zip</code>):</strong> extract to a writable folder and run—settings stay in a local <code>data</code> folder beside the app.</li><li><strong>Standard ZIP (<code>-standard.zip</code>):</strong> runs without installation while storing settings in your local Windows app data folder rather than beside the executable.</li></ul>`
      },
      {
        "id": "start",
        "title": "Start for the first time",
        "html": "<ol><li><strong>Store / Installer:</strong> open LucidDesk from the Start menu, or launch it after completing the setup wizard.</li><li><strong>ZIP editions:</strong> extract the entire archive first and keep <code>luciddesk.exe</code> and <code>luciddesk_explorer.dll</code> from the same release in the same folder. Portable copies also require the extensionless <code>portable</code> marker file.</li><li>If an older instance is running, exit it from the system tray first.</li><li>Right-click the LucidDesk tray icon, choose <strong>New desktop panel</strong>, and drag desktop icons into it.</li></ol><p>Closing Settings does not quit the app—use <strong>Exit LucidDesk</strong> in the tray menu. Next: <a href=\"/guide/\">learn about panels, auto-classification, search, and previews</a>.</p>"
      },
      {
        "id": "updates",
        "title": "Update without losing your layout",
        "html": "<p><strong>Microsoft Store editions</strong> update through the Store. Open <strong>Settings → About → View in Microsoft Store</strong> to open the listing.</p><p><strong>The following applies to standalone releases (Installer / Portable / Standard ZIP):</strong></p><blockquote><strong>Upgrading from 0.29.3? Follow the manual steps below once.</strong> The old updater may report “LucidDesk could not be closed safely” or miss the renamed standard ZIP. Exit from the system tray first, keep the existing installation, and keep your <code>data</code> folder for portable copies.</blockquote><p>Check your version or look for updates in <strong>Settings → About</strong>. Automatic checks run shortly after startup and every six hours thereafter by default and can be turned off anytime.</p><p>When an update is available, select <strong>View update</strong> to read the release notes, then choose <strong>Download update</strong>. <strong>Update source</strong> defaults to <strong>Auto</strong>, which compares CNB and GitHub response times and prefers the faster source for the same version. It switches sources if the download fails or stays slow. Auto also uses the website’s <code>release.json</code> to check the package name, size, and SHA-256 for the same release: when the website responds and its version matches, a mismatch stops the update; when the website is unavailable or lists a different version, the source checksum file still verifies the download. Choose CNB or GitHub to use only that source. After local SHA-256 verification succeeds, choose <strong>Install and restart</strong> to upgrade in place. Builds on the earlier update mechanism need one manual upgrade with the matching package format.</p><p><strong>Manual update steps:</strong></p><ol><li>Export a backup in <strong>Settings → Backup &amp; restore</strong>.</li><li>Choose <strong>Exit LucidDesk</strong> from the tray and wait for the app and desktop component to close.</li><li><strong>Installer:</strong> run the new setup package using the same installation scope and folder.</li><li><strong>Portable:</strong> replace program files from the new portable ZIP while keeping your <code>data</code> folder and <code>portable</code> marker (EXE and DLL must come from the same release).</li><li>Relaunch and verify the version, panels, and active data directory.</li></ol><p>EXE and MSI installations cannot overwrite each other. To switch formats, uninstall the existing copy while keeping user settings, then install the other format.</p>"
      },
      {
        "id": "move",
        "title": "Move to a new folder or computer",
        "html": "<p>Exit LucidDesk before copying your portable folder. If <strong>Start at sign-in</strong> is enabled, turn it off before moving and re-enable it from the new location. In Settings → Backup &amp; restore, expand Configuration maintenance at the bottom and click <strong>Open folder</strong> to verify where your data lives, as custom directories may sit elsewhere.</p><p>To switch package formats, export a backup from the old instance, exit, launch the new copy, and restore from Settings. Restoring replaces settings and layouts rather than merging two workspaces.</p><p><strong>Backups and portable folders do not include the original files referenced by your panels.</strong> Transfer those separately and verify folder mappings plus Everything and preview tool paths if drive letters or paths change.</p>"
      },
      {
        "id": "uninstall",
        "title": "Uninstall",
        "html": "<p>Use Windows Settings → Apps for installed copies. The EXE uninstaller keeps settings by default; clearing the keep-settings option removes the current account’s default data directory. MSI uninstall keeps user settings.</p><p>For portable copies, disable launch at login and exit before deleting the folder. Deleting its <code>data</code> folder also removes your settings and layout. See <a href=\"/privacy/#delete\">data retention and deletion</a>.</p>"
      }
    ]
  },
  manualEn,
  {
    "slug": "agent",
    "label": "Agent integration",
    "title": "Describe your workspace. Let your agent help.",
    "description": "Connect an external agent to inspect your desktop, preview a plan, and apply the changes you approve.",
    "sections": [
      {
        "id": "overview",
        "title": "What your agent can do",
        "html": "<p>The included CLI lets an agent inspect your workspace and help change panel positions, sizes, item assignments, and arrangement. Ask for work files on the left and everyday tools on the right, then review the proposed changes.</p><p>This requires an external agent. LucidDesk does not include an AI chat service, and enabling CLI control does not automatically reorganize your desktop.</p>"
      },
      {
        "id": "connect",
        "title": "Connect your agent",
        "html": "<ol><li>Install or update LucidDesk and start the main app. Use the CLI and skill included in the same release.</li><li>Open Settings → General → Automation and confirm that <strong>Allow CLI and Agent control</strong> is on (enabled by default).</li><li>Under <strong>Set up Agent skills</strong>, click <strong>Copy prompt</strong> and paste it into your agent. It contains the location of the bundled skill on your computer.</li><li>Ask the agent to install the complete <code>luciddesk-control</code> skill directory and check the connection.</li></ol><p>The copy button only copies a prompt. It does not install the skill or change your workspace. The installer does not configure external agents for you.</p>"
      },
      {
        "id": "request",
        "title": "Make your request specific",
        "html": "<blockquote>Inspect my desktop first. Put work files in a panel on the left and everyday tools on the right. Do not delete or move the original files. Preview the plan and wait for my approval before applying it.</blockquote><p>Say which panels and positions should stay, and whether the agent may create or merge panels. Review affected items, panels, and positions before approval, then check the actual desktop afterward.</p>"
      },
      {
        "id": "control",
        "title": "Keep changes reviewable",
        "html": "<ul><li><strong>Read first:</strong> build plans from the current workspace, not old panel identifiers.</li><li><strong>Preview first:</strong> a preview is not an applied change. Review it before proceeding.</li><li><strong>Refresh after conflicts:</strong> manual changes can invalidate a plan. Read the workspace and preview again.</li><li><strong>Verify uncertain results:</strong> after a timeout or disconnection, check status and receipts before retrying.</li></ul><p>Disabling CLI control rejects new online queries, previews, and submissions. It does not undo submitted operations. Re-enable it in app settings to reconnect.</p>"
      },
      {
        "id": "backup-cli",
        "title": "Backup, export and restore",
        "html": "<p>The bundled CLI lets your agent list, create, export, and restore configuration backups, along with concise preview change summaries and optional diagnostic logs. Use the CLI shipped with the app and check the running app’s capabilities first.</p><p>Exports do not overwrite files. Restore replaces current settings and layout and saves a pre-restore copy first. Backups do not include your original files. Review the selected backup, and check the original operation after a timeout instead of submitting it again.</p><p>You can also use Settings → Backup &amp; restore without an agent. See the <a href=\"https://github.com/Yuch3nE/luciddesk/blob/main/docs/cli.md#english-quick-start\">CLI quick start</a>.</p>"
      },
      {
        "id": "verify",
        "title": "Check the connection yourself",
        "html": "<p>For MSIX, use the registered execution alias from any directory. The default is <code>luciddesk-cli.exe</code>. If your package uses a custom alias, use that name. For regular or portable installations, run <code>.\\luciddesk-cli.exe</code> from the installation directory or use its full path.</p><p>The examples use the default MSIX alias. The first two commands read the connection and workspace state:</p><pre><code>luciddesk-cli.exe status --json\nluciddesk-cli.exe workspace get --json\nluciddesk-cli.exe help\nluciddesk-cli.exe help pane</code></pre><p>The CLI connects to the running app. If it cannot connect, check that LucidDesk is running, that the CLI version matches, and that Allow CLI and Agent control is on. Use the bundled skill from the same release after upgrading.</p>"
      },
      {
        "id": "privacy",
        "title": "Your external agent and your data",
        "html": "<p>Reading a workspace can expose panel names, filenames, and paths to your agent. Whether that information leaves your computer depends on the agent and its settings. Review its data handling before use.</p><p>See the <a href=\"/privacy/\">privacy guide</a> for LucidDesk’s local storage, update checks, and third-party tools.</p>"
      }
    ]
  },
  {
    "slug": "privacy",
    "label": "Privacy",
    "title": "Understand how your desktop data is used.",
    "description": "A reader-friendly summary of the app privacy policy dated November 30, 2026. Maintainer: Yuchen95.",
    "sections": [
      {
        "id": "scope",
        "title": "Scope",
        "html": "<p>This guide covers the official LucidDesk Microsoft Store, official EXE installer, standard ZIP, and portable releases (as well as MSI / MSIX packages built from the official source). Modified third-party versions may handle data differently. No account is required. The app currently has no built-in advertising, usage analytics, or automatic crash-report uploads.</p><p>Desktop organization, folder browsing, and layout storage primarily happen on your computer. This guide explains the application policy; it does not change how the app handles data.</p>"
      },
      {
        "id": "local",
        "title": "What is stored locally",
        "html": "<ul><li><strong>Preferences:</strong> language, appearance, shortcuts, and tool paths.</li><li><strong>Workspace:</strong> panel names, positions, layouts, folder paths, and desktop item references.</li><li><strong>File information:</strong> names, attributes, icons, and content needed for browsing, search, or preview.</li><li><strong>Diagnostics:</strong> Windows, app, and desktop connection status to help troubleshoot; you choose whether to share it.</li><li><strong>Backups:</strong> settings and layout snapshots, not the original files.</li></ul><p>The default directory is <code>%LOCALAPPDATA%\\LucidDesk</code>; portable copies use a nearby <code>data</code> folder. An environment variable can override the data directory. In Settings → Backup &amp; restore, expand Configuration maintenance at the bottom and click <strong>Open folder</strong> to check the actual location. These files can contain personal paths and are not automatically uploaded to the maintainer.</p><p>Organizing desktop references does not move originals. Explicit file commands such as delete, rename, cut, and paste affect real files.</p>"
      },
      {
        "id": "startup",
        "title": "Launch at login",
        "html": "<p>When enabled, standard and portable copies record the app path and launch arguments in the current user’s Windows registry Run key. Disabling the feature removes the entry belonging to the current app. LucidDesk reads Windows’ startup-disabled state without modifying those system records. This information stays local.</p><p>The uninstaller cleans up the current installation’s startup entry for the current user. Disable startup before moving or deleting a portable copy. MSIX packages use Windows StartupTask instead of the standard Run entry; Windows manages their startup and uninstall cleanup.</p>"
      },
      {
        "id": "network",
        "title": "When the app connects to the internet",
        "html": "<p><strong>Microsoft Store editions</strong> receive updates through the Store and do not query CNB or GitHub for updates. Sideloaded MSIX installations (not installed from the Store) likewise do not query CNB or GitHub for updates; update them from the original installation source.</p><p><strong>Standalone editions (Installer / Portable / Standard ZIP)</strong> check for updates shortly after startup and every six hours thereafter by default; you can also check manually or disable automatic checks in <strong>Settings → About</strong>. Auto requests <code>version.json</code> from CNB and GitHub in parallel. It uses the selected source for release information, notes, packages and SHA-256 checksums and can switch sources if needed. For a new version, while checking for the update package, Auto requests <code>https://luciddesk.bbkingdom365.com/release.json</code> in parallel with the source package metadata and checksum file. Once the source metadata and checksum are available, LucidDesk waits up to 2 more seconds for the website to respond. It checks the package filename, size, and SHA-256 only if the website responds and its version matches; if the website is unavailable or lists a different version, that check is skipped, and it is not requested again during download or installation. A manual selection restricts requests to the chosen source.</p><p>These requests include only a User-Agent containing the app name and version—no workspace data, settings, search terms, or personal file contents are sent. Version comparison and SHA-256 verification happen locally, and installation waits for your confirmation. CNB, GitHub, Cloudflare (the website host), and network providers may process standard request metadata such as IP address and request timestamp under their respective policies.</p><p><strong>External links &amp; manual downloads:</strong> opening links or downloading packages in your browser follows those services’ and your browser’s privacy practices. See the <a href=\"https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement\">GitHub privacy statement</a>.</p>"
      },
      {
        "id": "tools",
        "title": "Search, previews, and external services",
        "html": "<p>Everything, PowerToys Peek, and QuickLook receive queries or file paths locally when you enable them. Their handling follows their own settings. Windows Shell, context-menu extensions, network folders, and cloud-synced files may also involve Windows or other services.</p><p>Review your external agent’s settings separately; see <a href=\"/agent/#privacy\">agent data access</a>. Microsoft Store installation and updates follow the <a href=\"https://privacy.microsoft.com/privacystatement\">Microsoft privacy statement</a>. This guide does not replace third-party policies.</p>"
      },
      {
        "id": "diagnostics",
        "title": "Logs and information you share",
        "html": "<p>The app may write local error logs and keep a limited set of recent diagnostics during a session. Higher log levels or tracing record more detail. Logs may include error locations, stack traces, and personal file paths. They are not sent automatically.</p><p>Issues, screenshots, settings, and logs that you submit may be public. Remove usernames, personal paths, sensitive filenames, and anything else you do not want to share.</p>"
      },
      {
        "id": "agents",
        "title": "Information shared with external agents",
        "html": "<p>The CLI connects to LucidDesk locally. Your external agent may receive file names, paths, layouts and settings and process them through its provider according to its own configuration. LucidDesk does not include an AI chat service. Installing the Skill does not automatically connect to a service or authorize changes.</p><p>Disabling command-line control blocks subsequent access; it cannot retrieve already shared information. Backups and exports may also contain private paths. Review them before sharing or uploading.</p>"
      },
      {
        "id": "delete",
        "title": "Retention, backups, and deletion",
        "html": "<p>You control local data. Automatic backups keep the latest 10 snapshots by default, configurable in settings. You manage manual backups and exported copies. Exit the app before deleting data directories and save anything you want to keep first.</p><ul><li><strong>EXE installer:</strong> uninstall keeps settings by default. Clear the keep-settings option to remove the current account’s default data directory.</li><li><strong>MSI installer:</strong> uninstall retains user settings; remove the default data directory yourself for full cleanup.</li><li><strong>Portable or custom locations:</strong> clean up portable data, custom directories, other users’ data, and exported backups separately.</li></ul><p>The uninstaller does not remove all Windows history, caches, system backups, or data held by third-party services.</p>"
      },
      {
        "id": "website",
        "title": "Website preferences",
        "html": "<p>This website stores your light, dark, or system theme preference in your browser’s local storage as <code>luciddesk-theme</code>. Your language choice is stored as <code>luciddesk-language</code> and switches in place without reloading the page. Clear this site’s data to remove these preferences. The website is hosted on Cloudflare; loading pages and downloading releases sends requests to the relevant hosting services.</p>"
      },
      {
        "id": "contact",
        "title": "Questions and policy updates",
        "html": "<p>Contact the maintainer through <a href=\"https://github.com/Yuch3nE/luciddesk/issues\">GitHub issues</a> with questions. Do not include sensitive personal data in public discussions. This guide will be updated as the app’s behavior changes.</p>"
      }
    ]
  }
];
