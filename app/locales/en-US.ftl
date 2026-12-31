# LucidDesk interface. Keep message IDs and variable names stable.

# 无法加载应用图标（附错误详情）
ui-could-not-load-app-icon = { "Could not load the LucidDesk icon.\u000A\u000AError details:\u000A" }{ $error }

# 无法注册托盘恢复消息
ui-could-not-register-tray-recovery-message = { "Could not finish setting up the tray icon.\u000A\u000AError details:\u000ACould not receive notifications when Windows recreates the taskbar." }

# LucidDesk · 桌面面板与文件整理
ui-luciddesk-desktop-organization = { "LucidDesk · Desktop panels and file organization" }

# 无法添加 LucidDesk 托盘图标
ui-could-not-add-luciddesk-tray-icon = { "Could not add LucidDesk tray icon" }

# 无法初始化托盘交互
ui-could-not-initialize-tray-interaction = { "Could not enable the LucidDesk tray icon.\u000A\u000AError details:\u000AWindows did not accept the interaction settings for the tray icon." }

# 显示面板
ui-show-panels = { "Show all panels" }

# 新建面板
ui-new-group = { "New panel" }
# 新面板默认标题（区别于菜单“新建面板”命令）
ui-new-panel-title = New panel

# 新建文件夹面板…
ui-new-folder-panel = { "New folder panel…" }

# 设置
ui-settings = { "Settings" }
# 面板右键菜单与单面板设置窗口标题
ui-panel-settings = { "Panel settings" }

ui-panel-background = { "Show background" }
# 关闭显示背景后的说明
ui-panel-background-description = { "Hides the panel background material and shows the desktop directly." }
# 恢复此面板默认设置
ui-reset-panel-settings = { "Restore default panel settings" }
# 恢复此面板默认设置的确认正文
ui-reset-panel-confirm = Reset “{ $panel }” to default settings? Its custom layout, view, and appearance settings will be restored to their defaults.
ui-reset-panel-shared = All tabs in this window will also use the global settings for tab style, tab alignment, and expand on hover.

# 退出 LucidDesk
ui-exit-luciddesk = { "Exit LucidDesk" }

# 无法打开所选项目
ui-could-not-schedule-opening-the-item = { "Could not open the selected item. Please try again." }

# 面板已关闭或当前不可用
ui-panel-closed = { "This panel is closed or currently unavailable." }

# 非文件夹面板不能更换文件夹
ui-this-is-not-a-folder-panel = { "This is not a folder panel, so its folder cannot be changed." }

# 文件操作失败（附错误详情）
ui-file-operation-failed = { "Could not complete the file operation.\u000A\u000AError details:\u000A" }{ $error }

# 无法执行此文件操作
ui-could-not-schedule-file-operation = { "Could not perform this file operation. Please try again." }

rename-context-unavailable = { "Could not continue renaming.\u000A\u000AError details:\u000AThe application state needed for this operation is no longer available." }

# Everything 搜索
ui-everything-search = { "Everything search" }

# 找不到此面板
ui-group-not-found = { "This panel could not be found." }

# 无法读取文件夹（附路径与权限提示及错误详情）
ui-cannot-read-folder-check-the-path-and-permissions-n = { "Cannot read the contents of this folder. Check the path and access permissions.\u000A\u000AError details:\u000A" }{ $error }

# 选择要显示的文件夹
ui-select-a-folder-to-display = { "Select a folder to display" }

# 无法打开文件夹选择器
ui-could-not-open-folder-picker = { "Could not open the folder picker." }

# 检测到第三方桌面管理软件时的补充指引
desktop-manager-guidance = Detected a { $manager } desktop component, but it is not yet clear whether it caused this issue. If the problem persists, pause desktop icon management in that app and try again.
# 桌面图标已被其他连接管理或正在恢复
desktop-owner-busy = Desktop icons are in use by another connection (for example, another LucidDesk instance) or are still being restored. Try again shortly.
desktop-sync-failed = Desktop icons could not be synced.
# 组件准备失败（含 MSIX 部署、路径、签名或文件异常兜底）
desktop-connect-component-failed = The desktop connection component could not be prepared. Try again later or copy diagnostics for troubleshooting.
# 桌面组件缓存不匹配，正在重建
desktop-connect-cache-mismatch = The desktop component cache failed verification. Preparing the component again.
# 桌面组件部署正忙
desktop-connect-component-busy = Desktop component deployment is in progress and will be retried automatically.
# Explorer 中旧版组件尚未释放
desktop-connect-old-component = An older desktop component in Explorer has not been released yet; waiting for release before reconnecting.
# 桌面连接响应超时
desktop-connect-timeout = The desktop connection timed out and is reconnecting.
# 桌面过滤连接握手失败
desktop-connect-handshake-failed = The desktop filter handshake failed and is reconnecting automatically.
# 桌面同步尚未完成
desktop-connect-sync-busy = Desktop icon synchronization is not complete yet. Try again shortly.
# 桌面过滤请求正忙
desktop-connect-request-busy = Another desktop icon request is in progress. Try again shortly.
# 桌面过滤/同步请求执行失败
desktop-connect-request-failed = A desktop icon sync request failed; attempting recovery.
# Explorer 拒绝桌面过滤请求
desktop-connect-rejected = Explorer rejected the desktop icon sync request. Attempting to recover.
# 桌面过滤数据/请求无效
desktop-connect-invalid = Desktop icon data failed validation and this sync was skipped.
# 未识别的桌面连接失败原因兜底文案
desktop-connect-cause-generic = Cannot connect to the desktop icon service right now; retrying automatically.

# Explorer 视图过滤连接已断开
ui-explorer-view-filter-disconnected = { "The desktop connection to Windows Explorer has been disconnected." }

# 桌面过滤连接尚未就绪
ui-desktop-filter-is-not-ready = { "The desktop connection is not ready, so this action cannot be performed." }

# 桌面面板正在同步
ui-desktop-groups-are-syncing-try-again-shortly = { "Desktop panels are syncing. Try again shortly." }

# 请先结束当前预览或重命名操作
ui-finish-preview-or-rename = { "Finish the current preview or rename operation first." }

# 在资源管理器中打开
ui-open-in-file-explorer = { "Open in File Explorer" }

# 刷新
ui-refresh = { "Refresh" }

# 更换文件夹…
ui-change-folder = { "Change folder…" }

# 视图
ui-view = { "View" }

# 图标
ui-icons = { "Icons" }

# 列表
ui-list = { "List" }

# 显示列
ui-columns = { "Columns" }

# 锁定面板
ui-lock-panel = { "Lock panel" }

# 自动收起
ui-auto-collapse = { "Auto-collapse" }
# 收起后悬停展开
ui-hover-restore = { "Expand on hover" }
ui-hover-restore-description = Expand on hover and collapse when the pointer leaves.

# 始终置顶
ui-always-on-top = { "Always on top" }
ui-panel-layer-failed = Could not change the Always on top setting for this panel. Try again.

# 新建桌面面板（菜单项）
ui-new-group-panel = { "New desktop panel" }

# 标签页
ui-tabs = { "Tabs" }

# 关闭面板
ui-close-panel = { "Close panel" }

# 新建标签页
ui-new-group-tab = { "New tab" }

# 上一个标签页
ui-previous-tab = { "Previous tab" }

# 下一个标签页
ui-next-tab = { "Next tab" }

# 重命名标签页
ui-rename-tab = { "Rename tab" }

# 向左移动
ui-move-left = { "Move left" }

# 向右移动
ui-move-right = { "Move right" }

# 分离为独立面板
ui-detach-as-panel = { "Detach as panel" }

# 关闭标签页
ui-close-tab = { "Close tab" }

# 展开面板
ui-expand-panel = { "Expand panel" }

# 收起面板
ui-collapse-panel = { "Collapse panel" }

# 类型
ui-type = { "Type" }

# 文件夹类型
ui-folder-type = { "Folder" }

# 修改时间
ui-modified = { "Modified" }

# 大小
ui-size = { "Size" }

# 面板菜单
ui-group-menu = { "Panel menu" }
# 右键菜单统称（菜单打开失败提示用）
ui-context-menu = Context menu

# 找不到面板或标签页
panel-or-tab-unavailable = { "The panel or tab could not be found." }

# 无法保存面板设置和布局（附错误详情）
ui-could-not-save-group = { "Could not save panel settings and layout.\u000A\u000AError details:\u000A" }{ $error }

# 拖拽目标面板不可用
ui-target-panel-unavailable = { "The target panel is no longer available. Drag again." }

# 所选项目已变化需重新拖动
ui-selection-changed-drag-again = { "The selection has changed. Drag again." }

# 无法检查 Peek 进程
ui-could-not-inspect-peek-process = { "Could not determine whether PowerToys Peek is running." }

# 无法使用 PowerToys Peek 预览此项目（附错误详情）
ui-could-not-open-powertoys-peek = { "Could not preview this item with PowerToys Peek.\u000A\u000AError details:\u000A" }{ $error }
ui-peek-service-not-running = Start PowerToys and enable Peek.
ui-peek-handoff-failed = Could not send the selected item to PowerToys Peek.
ui-peek-did-not-load-selection = PowerToys Peek did not load the selected item.

# 项目没有本地文件路径无法预览
ui-this-item-has-no-file-path = { "This item has no local file path and cannot be previewed." }

ui-quicklook-service-not-running = Start QuickLook to use file preview.
ui-quicklook-preview-service-unavailable = QuickLook is running, but its preview service is unavailable. Quit and reopen QuickLook.
ui-quicklook-preview-service-busy = QuickLook is busy. Try again shortly.
ui-quicklook-preview-write-timed-out = QuickLook did not read the preview request in time. Try again.

# 预览已取消
ui-preview-canceled = { "Preview canceled" }

configuration-directory-path-unavailable = { "Could not determine where configuration files are stored." }

# 自动
ui-automatic = { "Automatic" }

# 恢复前自动保存的备份类型标签
ui-before-restore = Pre-restore

# 手动
ui-manual = { "Manual" }

# 旧备份删除失败的补充片段（括号形式，可直接拼在完整句后）
ui-old-backups-not-removed = { " (Old backups not deleted: " }{ $failed }{ ")" }

backup-runtime-state-missing = { "Backup management is temporarily unavailable.\u000A\u000AError details:\u000AThe application state needed to manage backups is unavailable." }

# 备份任务正在进行，请稍候。
ui-a-backup-task-is-running-please-wait = { "A backup task is running. Please wait." }

# 备份任务意外结束，请重试。
ui-backup-task-ended-unexpectedly-try-again = { "Backup task ended unexpectedly. Try again." }

# 配置未变化无需重复备份
ui-configuration-unchanged-no-new-backup-needed = { "The configuration is unchanged, so another backup is not needed." }

# 备份相关操作失败（附错误详情）
backup-task-failed = { "Failed to complete the backup operation.\u000A\u000AError details:\u000A" }{ $error }

# 无法读取备份策略（附错误详情）
backup-policy-unavailable = { "Could not read the backup policy.\u000A\u000AError details:\u000A" }{ $error }
backup-history-unavailable = Unable to read backup history.
backup-config-missing = The backup is missing config.toml. Global settings cannot be restored.
backup-cli-completed = The CLI backup operation completed.

backup-request-not-scheduled = Unable to schedule the configuration or backup operation. Try again.
# 导出目标与源备份路径相同
backup-export-source-is-destination = The export location is the same as the source backup file. Choose a different save location or file name.

# 读取备份记录…
ui-loading-backup-history = { "Loading backup history…" }

# 暂无备份记录
ui-no-backup-history = { "No backup history" }

# 上次备份：{}
ui-last-backup = { "Last backup: " }{ $date }

# 自动备份失败（附错误详情）
ui-automatic-backup-failed = { "Automatic backup failed.\u000A\u000AError details:\u000A" }{ $error }

# 正在创建备份…
ui-creating-backup = { "Creating backup…" }

# 备份成功（自动或手动前缀与旧备份删除提示片段）
ui-backup-completed = { $kind }{ " backup completed." }{ $warning }

# 导出 LucidDesk 配置
ui-export-luciddesk-configuration = { "Export LucidDesk configuration" }

# 恢复 LucidDesk 配置
ui-restore-luciddesk-configuration = { "Restore LucidDesk configuration" }

# LucidDesk 配置 (*.db)
ui-luciddesk-configuration-db = { "LucidDesk configuration (*.db)" }

# 恢复确认中不可访问文件夹的补充段（自带首尾换行，仅非空时嵌入）
ui-nthese-folders-are-currently-unavailable-their-mappings-will-be-kept = { "\u000AThe following folders are currently unavailable; their panel associations will be kept when restoring the configuration:\u000A" }{ $paths }{ "\u000A" }

# 恢复备份确认正文（面板数、版本、备份路径与可选不可访问文件夹列表）
ui-integrity-and-compatibility-checks-passed-npanels-app-version-n-nres = { "Integrity and compatibility checks passed.\u000AContains " }{ $panel_count }{ " panels · App version " }{ $version }{ ".\u000A\u000ARestoring replaces the current settings, layouts, and folder mappings without modifying files on disk.\u000AYour current configuration is backed up automatically before restoring, and you can undo this restore if needed.\u000A\u000ABackup file: " }{ $backup_path }{ "\u000A" }{ $missing }{ "\u000ARestore this backup?" }

# 恢复备份
ui-restore-backup = { "Restore backup" }

# 已取消恢复
ui-restore-canceled = { "Restore canceled" }

# 正在保存恢复前备份…
ui-backing-up-current-state = { "Backing up current state…" }

# 恢复未执行（附错误详情）
ui-restore-not-performed = { "Could not perform the restore. Try again shortly.\u000A\u000AError details:\u000A" }{ $error }

# 恢复成功可撤销本次恢复
ui-restored-you-can-undo-this-restore = { "Restore completed. You can undo this restore if needed." }

# 恢复失败，已还原为恢复前的配置（附错误详情）
ui-restore-failed-rolled-back = { "Restore failed. Rolled back to the configuration from before the restore.\u000A\u000AError details:\u000A" }{ $error }

# 恢复失败且回滚也失败（附恢复错误、还原错误与恢复前备份路径）
ui-restore-failed-rollback-failed-previous-backup = { "Failed to restore the backup. Returning to the previous configuration also failed. Keep the backup file listed below.\u000A\u000ARestore error:\u000A" }{ $error }{ "\u000A\u000ARollback error:\u000A" }{ $rollback_error }{ "\u000A\u000ABackup from before the restore attempt:\u000A" }{ $backup_path }

# 设置或备份操作失败（附错误详情）
configuration-operation-failed = { "Failed to complete the settings or backup operation. Try again.\u000A\u000AError details:\u000A" }{ $error }

# 正在校验备份…
ui-validating-backup = { "Validating backup…" }

# 旧版备份
ui-legacy-backup = { "Legacy backup" }

# 仅允许删除备份文件夹中的备份文件
ui-only-records-in-the-backup-folder-can-be-deleted = { "Only backup files in the backup folder can be deleted." }

# 删除这份备份？此操作不会更改当前配置。
ui-delete-this-backup-your-current-configuration-will-not-change = { "Delete this backup?\u000AYou will no longer be able to restore from it. Your current configuration will not change." }

# 删除备份
ui-delete-backup = { "Delete backup" }

# 正在删除…
ui-deleting = { "Deleting…" }

# 备份已删除
ui-backup-deleted = { "Backup deleted" }

backup-export-path-reserved = { "Cannot save to this location or use this file name. Choose another location or name.\u000A\u000AExport restrictions:\u000AThe current database cannot be overwritten, and the file name cannot be workspace.db or config.toml." }

backup-workspace-save-pending = Workspace changes are waiting to be saved. Please try again shortly.
backup-source-path-invalid = Choose a backup file with an absolute path. Control characters and alternate data streams are unsupported.
# 恢复来源不能是当前活动的数据库或配置文件
backup-source-path-reserved = You cannot choose the database, configuration file, or log files currently in use by LucidDesk. Choose a different backup file.
# 备份文件不是稳定完整的独立副本
backup-source-not-standalone = The backup file is incomplete or is being written to by another program (for example, a -wal log exists in the same folder). Close any programs using this file and try again.
# 备份磁盘空间不足
backup-insufficient-space = Not enough disk space to complete the backup (need { $required } bytes, { $available } bytes available). Free up disk space and try again.
configuration-reloaded = Configuration reloaded and applied.

# 正在导出…
ui-exporting = { "Exporting…" }

# 已导出：{}
ui-exported = { "Exported: " }{ $path }

# 重命名输入框打开失败（读取桌面字体失败）
ui-could-not-read-desktop-font = { "Could not open the rename field.\u000A\u000AError details:\u000ACould not read the Windows desktop font settings." }

# 重命名输入框打开失败（创建字体失败）
ui-could-not-create-rename-font = { "Could not open the rename field.\u000A\u000AError details:\u000ACould not create the font needed for the field." }

# 重命名输入框打开失败（创建或设置外观失败）
ui-could-not-create-icon-name-editor = { "Could not open the rename input box.\u000A\u000AError details:\u000ACould not create the input box or set its appearance." }

# 重命名输入框打开失败（编辑状态设置失败）
ui-could-not-attach-name-editor = { "Could not open the rename input box.\u000A\u000AError details:\u000ACould not set up the editing state for the input field." }

# 重命名输入框打开失败（关联面板窗口失败）
ui-could-not-attach-group-editing-state = { "Could not open the rename input box.\u000A\u000AError details:\u000ACould not attach the input field to the panel window." }

# 重命名失败
ui-rename-failed = { "Rename failed" }
# 重命名名称无效（空名称或含路径分隔符）
ui-rename-invalid-item-name = The name cannot be empty or contain path separators (/ or \).
ui-rename-no-shell-result = Windows did not report the rename result.

# 重命名失败（附错误详情）
ui-rename-failed-9e1f = { "Rename failed.\u000A\u000AError details:\u000A" }{ $error }

# 文件名
ui-name = { "Name" }

# 正在读取文件夹…
ui-loading-folder = { "Loading folder…" }

# 此文件夹为空
ui-this-folder-is-empty = { "This folder is empty" }

# 正在读取桌面项目…
ui-loading-desktop-items = { "Loading desktop items…" }

# 将图标拖入此面板
ui-drag-icons-into-this-group = { "Drag icons into this panel" }

# 桌面面板已连接
ui-desktop-groups-connected = { "Desktop panels connected" }

# 桌面面板不可用提示（代码换行拼接错误详情，值内勿加换行）
desktop-groups-unavailable = { "Desktop panels are unavailable. Folder panels and search are still available." }

# Explorer 连接已断开，正在等待恢复
ui-explorer-disconnected-waiting-to-reconnect = { "The connection to Windows Explorer has been lost." }

# LucidDesk 设置
ui-luciddesk-settings = { "LucidDesk Settings" }

# 最小化
ui-minimize = { "Minimize" }

# 还原
ui-restore = { "Restore" }

# 最大化
ui-maximize = { "Maximize" }

# 关闭
ui-close = { "Close" }

# 十六进制色值校验失败提示
ui-invalid-hex-color = Enter a six-digit hexadecimal color, such as #1A2B3C. The # is optional.

# 按下快捷键…
ui-press-a-shortcut = { "Press a shortcut… (Esc to cancel)" }

# 此快捷键与现有操作冲突或不受支持，请使用字母、数字、功能键或空格，可搭配 Ctrl、Shift、Alt。
ui-shortcut-conflicts-or-is-unsupported-use-letters-digits-function-key = { "This shortcut conflicts with an existing action or is unsupported. Use letters, digits, function keys, or Space, optionally with Ctrl, Shift, or Alt." }
# 全局快捷键与预览快捷键冲突时的错误提示
ui-shortcut-conflict-with-preview = This shortcut conflicts with the preview shortcut. Choose a different combination.

# 5 分钟
ui-5-minutes = { "5 minutes" }

# 15 分钟
ui-15-minutes = { "15 minutes" }

# 30 分钟
ui-30-minutes = { "30 minutes" }

# 60 分钟
ui-60-minutes = { "60 minutes" }

# 最近 10 份
ui-last-10 = { "Last 10" }

# 最近 20 份
ui-last-20 = { "Last 20" }

# 最近 50 份
ui-last-50 = { "Last 50" }

# 恢复…
ui-restore-06f9 = { "Restore…" }

# 导出…
ui-export = { "Export…" }

# 删除…
ui-delete = { "Delete…" }

# 无法初始化设置窗口边框
ui-could-not-initialize-settings-window-frame = { "Could not finish preparing the settings window.\u000A\u000AError details:\u000ACould not set up window frame handling." }

# 切换标签页时找不到所属分组或成员
tab-group-unavailable = { "The panel or tab could not be found." }

# 目标标签页不属于当前窗口
ui-target-tab-does-not-belong-to-this-panel = { "Cannot switch to this tab because it does not belong to the current window." }

# 仅桌面面板支持标签页
ui-only-group-panels-support-tabs = { "Only desktop panels support tabs." }

# 请先解锁面板再移动或分离标签页
ui-unlock-the-panel-first = { "Unlock the panel first to move or detach tabs." }

# 新建标签页时内部编号耗尽
tab-id-overflow = { "Could not add a new tab. Restart LucidDesk and try again.\u000A\u000AError details:\u000AThe tab ID limit has been reached." }

# 合并标签页的来源与目标面板条件不满足
ui-select-an-unlocked-group-panel = { "Only unlocked desktop panels can be merged into panels that support tabs." }

# 合并面板时窗口视图已不可用
ui-panel-closed-or-active-tab-changed = { "Could not merge panels because some panel windows are currently unavailable. Select them again and try again." }

# 面板合并任务派发失败
panel-merge-dispatch-failed = { "Could not merge the selected panels. Try again." }

# + {remaining} 个标签页（汇总预览标签）
ui-tabs-a81a = { "+ " }{ $remaining }{ " tabs" }

# 面板窗口子类回调注册失败（生命周期与 DPI 监听）
ui-could-not-register-panel-notifications = { "Could not initialize the panel window.\u000A\u000AError details:\u000AFailed to register window message monitoring. Restart LucidDesk." }

# 无法初始化无边框面板窗口
ui-could-not-initialize-borderless-group-window = { "Could not finish preparing the panel window.\u000A\u000AError details:\u000ACould not set up the borderless window." }

# 桌面状态检查中断自动恢复提示
ui-desktop-audit-thread-stopped-restarting = { "Desktop status checks were interrupted; recovering automatically." }

# 桌面图标变动期间延后同步
ui-desktop-is-changing-group-refresh-deferred = { "Desktop icons are changing; this sync will be retried automatically shortly." }
# 无法读取桌面视图状态
ui-desktop-read-failed = Could not read the desktop icon status right now.

# 桌面图标标识重复时跳过本次同步
ui-duplicate-desktop-identities-group-refresh-deferred = { "Desktop icon data is invalid; this sync was skipped and will be retried automatically." }

# 搜索本机文件…
ui-search-local-files = { "Search local files…" }

# 搜索暂不可用
ui-search-unavailable = { "Search unavailable" }

# 正在搜索…
ui-searching = { "Searching…" }

# 未找到匹配文件
ui-no-matching-files = { "No matching files" }

# 失败状态兜底操作提示
ui-please-try-again = { "Click “Retry” to try again." }

# 正在查询本机文件索引
ui-searching-the-local-file-index = { "Searching the local file index…" }

# 搜索无结果时的关键词建议
ui-try-shorter-keywords-or-check-your-filters = { "Try shorter or different keywords." }

# 重试 · F5
ui-retry-f5 = { "Retry · F5" }

# Everything 返回数据超出大小上限
ui-data-overflow = { "Search result data exceeds the supported range. Try again or restart Everything." }

# Everything 返回结果数据不完整
ui-incomplete-data-from-everything = { "Search result data from Everything is incomplete. Try again or restart Everything." }

# Everything 返回结果格式不受支持
ui-unsupported-everything-result-format = { "The search result format from Everything is not supported. Try again or restart Everything." }

# Everything 返回字符串偏移无效
ui-invalid-offset-from-everything = { "The position data in the search results is invalid. Try again or restart Everything." }

# Everything 返回路径过长
ui-path-from-everything-is-too-long = { "A search result path from Everything is too long. Try again or restart Everything." }

# Everything 返回路径数据不完整
ui-incomplete-path-from-everything = { "A search result path from Everything is incomplete. Try again or restart Everything." }

# Everything 返回路径格式无效
ui-invalid-path-from-everything = { "A search result path has an invalid format. Try again or restart Everything." }

# Everything 返回相对路径
ui-everything-returned-a-relative-path = { "A search result path is not an absolute path. Restart Everything and try again." }

# 搜索内容过长或无效
ui-search-query-is-too-long-or-invalid = { "The search query is too long or invalid. Shorten the keywords or check your input." }

# 未连接 Everything（启动并启用 IPC 后重试）
ui-start-everything-enable-ipc-then-refresh = { "Not connected to Everything. Start Everything, enable IPC, then try again." }

# Everything 未响应搜索请求（检查 IPC 与版本）
ui-everything-did-not-respond-enable-ipc-in-everything-1-4-or-newer = { "Everything did not respond. Make sure IPC is enabled in Everything 1.4 or newer, then try again." }

# Everything 搜索超时
ui-everything-search-timed-out-refresh-shortly = { "Everything search timed out. Try again shortly." }

# 全局快捷键不符合规则时的提示
ui-use-ctrl-or-alt-with-a-letter-digit-space-or-function-key-avoid-exis = { "Use Ctrl or Alt with a letter, digit, Space, or function key. Avoid F12, Alt + F4, Alt + Space, and shortcuts already assigned to commands." }

# 全局生效；Esc 取消录入
# 全局快捷键注册成功状态说明
ui-global-shortcut-active = The global shortcut is active.

# {} 已被占用或无法注册，请更换快捷键
ui-is-unavailable-choose-another-shortcut = { $shortcut }{ " is already in use or unavailable. Choose another shortcut." }

# 搜索后台通信中断需重开面板
ui-search-thread-stopped-reopen-the-panel = { "The search connection was interrupted. Close and reopen the search panel." }

# 正在加载更多…
ui-loading-more = { "Loading more…" }

# 加载失败 · 点击重试
ui-loading-failed-click-to-retry = { "Loading failed · Click to retry" }

# {} 个结果
ui-results = Results: { $count }

# {} 个结果 · 已选 {} 项
ui-results-selected = { "Results: " }{ $total }{ " · Selected: " }{ $selected }

# 无法创建搜索输入框
ui-could-not-create-search-box = { "Could not create the search box. Reopen the search panel or restart LucidDesk." }

# 打开
ui-open = { "Open" }
# 搜索底栏快捷键提示（仅打开）
search-footer-open = { $open_key } to open
# 搜索底栏快捷键提示（打开与预览）
search-footer-open-preview = { $open_key } to open · { $preview_key } to preview

# 打开文件位置
ui-open-file-location = { "Open file location" }

# 复制
ui-copy = { "Copy" }

# 剪切
ui-cut = { "Cut" }

# 删除
ui-delete-8907 = { "Delete" }

# 关闭搜索面板
ui-close-search-panel = { "Close search panel" }

# 搜索结果缺少路径无法打开文件位置
ui-search-result-has-no-file-path = { "This result has no local file path, so its folder location cannot be opened." }

# 恢复默认按钮
ui-reset = { "Reset" }

# 分页
ui-pages = { "Pages" }

# 上一页
ui-previous = { "Previous" }

# 下一页
ui-next = { "Next" }

# 预设颜色
ui-color-presets = { "Color presets" }

# Mica 材质预览描述
ui-soft-wallpaper-tones-keep-content-clear = { "Soft wallpaper tones keep text easy to read." }

# Mica Alt 材质预览描述
ui-stronger-wallpaper-tones-with-a-deeper-base = { "Stronger wallpaper tones with a deeper base." }

# 纯色材质预览描述
ui-choose-a-color-and-opacity = { "Solid background fill with adjustable color and opacity." }

# 亚克力与液态玻璃共用的材质预览描述
ui-frosted-glass-reveals-depth-in-the-background = { "Frosted glass reveals the depth and colors of your wallpaper." }
# 液态玻璃材质预览描述
ui-liquid-glass-preview-description = Refracts and reveals wallpaper tones with luminous, layered edges.

# 材质预览尾注
ui-illustration-actual-appearance-depends-on-your-wallpaper = { "Illustration · Actual appearance depends on your wallpaper" }

# 文件夹浏览分区
ui-folder-navigation = Folder navigation
folder-title-icon-color = Colored folder icon
# 彩色文件夹图标开关说明
folder-title-icon-color-description = Show a colored folder icon in the title bar when on, or a monochrome icon when off.

pane-title-bold = Bold titles
# 标题加粗开关说明（仅桌面面板显示）
pane-title-bold-description = Bold the titles of desktop panels.

# 子文件夹打开方式
ui-open-subfolders-in = { "Open subfolders in" }

# 子文件夹默认打开方式说明
folder-entry-mode-hint = Default way to open a subfolder when you double-click it or press Enter.

# 在面板内打开（子文件夹打开方式选项）
ui-this-panel = { "This panel" }

# 在资源管理器中打开（子文件夹打开方式选项）
ui-file-explorer = { "File Explorer" }

# 视图与显示列分区
folder-view-section = View and visible columns

# 默认视图
ui-default-view = { "Default view" }

# 文件夹默认视图说明（仅全局默认设置页）
folder-default-view-description = Folder panels that do not have their own view setting follow this default view.

# 恢复文件夹默认视图与显示列
ui-reset-view-defaults = { "Restore default view and visible columns" }

# 恢复文件夹面板的默认视图和显示列。
folder-reset-view-description = Restore the default folder view and visible columns.

# 主题与材质
ui-theme-materials = { "Theme & materials" }

# 面板布局
ui-panel-layout = { "Panel layout" }

# 字体
ui-fonts = { "Fonts" }

# 文件夹面板
ui-folder-panels = { "Folder panels" }

# 文件预览
ui-file-preview = { "File preview" }

# 备份与恢复页面
ui-backup-restore = { "Backup & restore" }

# 关于
ui-about = { "About" }

# 管理备份
ui-manage-backups = { "Manage backups" }

# 纯色背景颜色编辑页标题
ui-colors = { "Background color" }

# 返回
ui-back = { "Back" }

# 面板预览标题（含不透明度百分比）
ui-panel-preview = { "Panel preview · Opacity " }{ $opacity }{ "%" }

# 自定义颜色
ui-custom-color = { "Custom color" }

# 红 R
ui-red-r = { "Red R" }

# 绿 G
ui-green-g = { "Green G" }

# 蓝 B
ui-blue-b = { "Blue B" }

# 十六进制色值
ui-hex-color = { "Hex color" }

# 输入六位十六进制颜色，按 Enter 确认。
ui-enter-a-six-digit-hex-color-and-press-enter = { "Enter a six-digit hex color (# optional) and press Enter." }

# 恢复默认颜色与不透明度
ui-reset-solid-color = { "Restore default color" }

# 恢复默认颜色说明
ui-restore-the-default-color-and-opacity = { "Restore the background color and opacity to their defaults." }

# 外观
ui-appearance = { "Appearance" }

# 应用主题
ui-app-theme = { "App theme" }
ui-follow-global = { "Use global" }
panel-general = General
panel-name = Panel name
panel-window-behavior = Window behavior
panel-title-text = Title & text
panel-tab-name = Tab name
panel-window-shared = Window behavior (all tabs)
panel-auto-collapse-hint = Move the pointer away to collapse. Hover over the title bar to expand.
panel-manual-hover-hint = After manually collapsing a panel, hover over its title bar to expand it temporarily.
panel-current-folder = Current folder
panel-folder-root = Mapped folder
panel-arrangement = Arrangement
panel-sort-direction = Sort direction
panel-sort-ascending = Ascending
panel-sort-descending = Descending

# 跟随系统
ui-system-default = { "System default" }

# 浅色
ui-light = { "Light" }

# 深色
ui-dark = { "Dark" }

# 应用主题下拉说明
ui-app-theme-description = { "Applies to Settings and standard menus." }
ui-panel-theme = { "Panel theme" }
ui-follow-app = { "Use app theme" }
ui-theme = { "Theme" }
ui-theme-custom = { "Custom" }
ui-wallpaper-scope = { "Wallpaper scope" }
ui-wallpaper-scope-panels = { "Panels only" }
ui-wallpaper-scope-app = { "Entire app" }
ui-wallpaper-scope-panels-description = { "Panels follow the wallpaper; the app theme (Settings and standard menus) follows the system." }
# 壁纸作用范围为整个应用时的说明
ui-wallpaper-scope-app-description = { "Panels and the app theme (Settings and standard menus) follow the wallpaper." }
# 跟随壁纸
ui-theme-wallpaper = { "Follow wallpaper" }

# 窗口材质
ui-window-material = { "Window material" }

# 亚克力
ui-glass-live = { "Live wallpaper refraction" }
ui-glass-live-description = { "Refract live wallpapers (Wallpaper Engine, Lively) in real time; uses slightly more GPU." }
ui-glass-refraction = { "Static wallpaper refraction" }
ui-glass-refraction-description = { "Refract the static wallpaper when live refraction is off or unavailable." }
ui-liquid-glass = { "Liquid Glass" }
ui-acrylic = { "Acrylic" }

# 纯色
ui-solid-color = { "Solid color" }

# 效果与预览
ui-effects-preview = { "Effects & preview" }

# Mica · 柔和底色
ui-mica-soft-tones = { "Mica · Soft tones" }

# Mica Alt · 鲜明层次
ui-mica-alt-vivid-depth = { "Mica Alt · Vivid depth" }

# 纯色面板
ui-solid-color-panel = { "Solid-color panel" }

# 亚克力 · 磨砂玻璃
ui-acrylic-frosted-glass = { "Acrylic · Frosted glass" }

# 纯色背景颜色行标题
ui-background-color = { "Background color" }

# 编辑单色按钮（背景色与主题色共用）
ui-edit-colors = Edit color

# 面板不透明度
ui-panel-opacity = { "Panel opacity" }

# 效果强度
ui-effect-strength = { "Effect strength" }

# 从通透到厚实，居中为默认。
ui-from-transparent-to-dense-the-center-is-the-default = { "From light and translucent to dense; the center position is the default strength." }

# 默认
ui-default = { "Default" }

# 恢复默认效果强度
ui-reset-material = { "Restore default effect strength" }

# 面板外形
ui-panel-shape = { "Panel shape" }

# 圆角大小
ui-corner-radius = { "Corner radius" }

# 显示边框
ui-show-border = { "Show border" }

# 边缘吸附
ui-edge-snapping = { "Edge snapping" }

# 边缘吸附开关说明
ui-snap-to-nearby-panels-and-screen-edges-when-moving = { "Automatically snap to nearby panels and screen edges when moving a panel." }

# 标签样式
ui-tab-style = { "Tab style" }
ui-tab-style-tab = { "Tab" }
ui-tab-style-button = { "Button" }
ui-tab-underline-accent = { "Use accent color for tab underlines" }
ui-tab-underline-accent-description = For tabs only. Turn off to use the title color.
ui-tab-alignment = { "Tab alignment" }
ui-tab-alignment-fill = { "Fill" }
ui-tab-alignment-left = { "Left aligned" }
# 标题分隔线
ui-header-divider = { "Header divider" }

# 面板文字
ui-panel-text = { "Panel text" }
# 面板文字自动模式说明
ui-panel-text-description = { "“Panel” uses one text color based on overall wallpaper brightness; “Local” adapts text color to each area’s brightness." }
# 开启增强文字对比度时隐藏自动选色的提示
ui-panel-text-protected-description = { "Turn off “Text contrast backing” to adjust text color automatically based on wallpaper brightness." }

ui-panel-text-adaptive-panel = { "Auto · Panel" }
ui-panel-text-adaptive-local = { "Auto · Local" }
ui-follow-theme = { "Follow theme" }

# 浅色文字
ui-light-text = { "Light text" }

# 深色文字
ui-dark-text = { "Dark text" }

# 增强文字对比度
ui-text-contrast-backing = { "Text contrast backing" }

# 右键菜单外观
ui-menu-appearance = { "Context menu style" }
ui-menu-standard = { "Standard" }
ui-menu-immersive = { "Immersive" }
# 标准菜单外观说明
ui-menu-standard-description = { "Use the app theme and default effect strength." }
# 沉浸式菜单外观说明
ui-menu-immersive-description = { "Use the panel theme, effect strength, and text color. Readability may be affected." }
ui-text-readability = { "Text readability" }
# 增强文字对比度开关说明
ui-improve-text-readability-disable-to-preserve-full-transparency = { "Adds a soft frosted backing for readability. Pauses wallpaper-based text coloring while on; turning it off restores it." }
ui-text-shadow = { "Text shadow" }
# 文字阴影自动模式说明
ui-text-shadow-description = { "“Automatic” adds shadows to light text only when needed." }
ui-text-shadow-on = { "On" }
ui-text-shadow-off = { "Off" }
ui-text-shadow-style = { "Shadow style" }
# 阴影风格选项说明
ui-text-shadow-style-description = { "“Windows” matches the system desktop icon shadow; “Soft” adds a gentle halo." }
ui-text-shadow-style-windows = { "Windows" }
ui-text-shadow-style-soft = { "Soft" }
ui-accent-color = { "Accent color" }
ui-accent-custom = { "Custom" }
ui-accent-custom-color = { "Custom accent color" }
# 恢复默认主题色行标题
ui-reset-accent-color = { "Follow system accent" }

# 图标缩放（同步调整图标大小与间距）
ui-icon-grid-scale = Icon scale

# 图标缩放说明（显示文件名时同时调整大小和间距）
ui-adjust-icon-size-and-spacing-together = Adjust icon size and spacing together when file names are shown.

# 重置布局与外观行标题
ui-reset-panel-layout = Layout and appearance settings

# 预览服务
ui-preview-service = { "Preview service" }

# 启用文件预览
ui-enable-file-preview = { "Enable file preview" }

# 预览程序
ui-preview-app = { "Preview app" }

# 快捷键
ui-keyboard-shortcut = { "Keyboard shortcut" }

# 预览快捷键
ui-preview-shortcut = { "Preview shortcut" }
# 空格键名称（快捷键按钮与底栏提示）
key-space = Space

# 预览快捷键仅在面板内选中文件后生效
ui-works-only-within-panels = { "Works only after selecting a file in a panel." }

# 搜索服务
ui-search-service = { "Search service" }

# 启用搜索面板
ui-enable-search-panel = { "Enable search panel" }

# 全局快捷键
ui-global-shortcut = { "Global shortcut" }

# GitHub 代码仓库链接按钮
ui-project-website = { "GitHub repository" }

# 运行状态
ui-status = { "Status" }

# 操作系统版本信息行标签
ui-operating-system = { "Operating system" }
# 系统版本号获取失败时的界面文本
system-version-unavailable = Windows version unavailable
# 系统修订号未确认时的界面文本（不带前导分隔符）
system-revision-unconfirmed = Revision not confirmed

# 桌面连接
ui-desktop-connection = { "Desktop connection" }
desktop-status-connected = Connected
desktop-status-unavailable = Disconnected
desktop-status-reconnecting = Reconnecting
desktop-status-connected-description = LucidDesk is managing Windows desktop icons.
desktop-status-reconnecting-description = Reconnecting to the Windows desktop…
# 桌面连接未连接状态说明
desktop-status-unavailable-description = Desktop icon management is paused. Click “Reconnect” to try again.

# 重新连接
ui-reconnect = { "Reconnect" }

# 已复制
ui-copied = { "Copied" }

# 复制诊断
ui-copy-diagnostics = { "Copy diagnostics" }

# 备份内容范围说明
ui-backups-contain-settings-and-layouts-not-your-actual-files = { "Backups include only settings and panel layouts, not your files or plugins’ own settings." }

# 配置维护
ui-configuration-maintenance = { "Configuration maintenance" }

# 配置目录
ui-configuration-folder = { "Configuration folder" }

# 打开目录
ui-open-folder = { "Open folder" }

# 重新加载配置
ui-reload-configuration = { "Reload configuration" }

# 重新加载配置说明
ui-read-configuration-from-disk-and-apply-it-to-this-workspace = { "Read the saved configuration from disk and overwrite the current workspace’s settings." }

# 重新加载
ui-reload = { "Reload" }

# 备份状态读取中
backup-status-pending = Loading backup status…
backup-protection-title = { "Configuration protection" }
backup-status-protected = { "Auto backup on" }
backup-status-manual-only = { "Manual only" }
# 备份任务忙碌状态胶囊
backup-status-busy = In progress
backup-status-failed = { "Failed" }
# 最近备份摘要（日期、类型与总数）
backup-latest-summary = { "Latest backup: " }{ $date }{ " (" }{ $kind }{ ") · " }{ $count }{ " total" }
# 概览卡无备份时的引导
backup-empty-summary = No backups yet. Click “Back up now” to save your current settings and panel layouts.
backup-export-short = { "Export" }
backup-recent-title = { "Recent backups" }
backup-count-badge = { $count }{ " total" }
backup-view-all = { "View all" }
backup-empty-history-hint = { "Manual and automatic backups will appear here." }
backup-policy-section = { "Automatic backup policy" }
backup-maintenance-summary = { "Config folder, reload from disk" }
backup-config-folder-description = { "Open the local configuration folder in File Explorer." }

# 备份失败行的标题
ui-backup-status = { "Backup operation failed" }

# 查看详情
ui-view-details = { "View details" }

# 自动备份
ui-automatic-backups = { "Automatic backups" }

# 自动备份触发条件与最短间隔说明
ui-save-settings-and-layouts-at-the-chosen-interval = { "Automatically backs up when settings or layouts change, with at least the selected interval between backups. Unchanged configurations are skipped." }

# 最短备份间隔
ui-backup-interval = { "Minimum backup interval" }

# 自动备份保留数量
ui-keep-automatic-backups = { "Automatic backups to keep" }

# 自动备份超出保留数量时的删除规则
ui-older-automatic-backups-beyond-this-limit-are-removed = { "Older automatic backups beyond this limit are deleted automatically. Manual backups are not affected." }

# 立即备份
ui-back-up-now = { "Back up now" }

# 从文件恢复…
ui-restore-from-file = { "Restore from file…" }

# 撤销本次恢复
ui-undo-this-restore = { "Undo this restore" }

# 撤销本次恢复说明
ui-return-to-the-configuration-before-this-restore = { "Restore the settings, layouts, and folder mappings to their state before this restore." }

# 撤销本次恢复按钮（弹出确认框）
ui-undo-restore = { "Undo this restore…" }

# 备份列表排序与保留规则
ui-newest-first-manual-backups-are-not-automatically-removed = { "Newest first. Manual backups are not deleted automatically." }

# 备份文件夹
ui-backup-folder = { "Backup folder" }

# 备份记录
ui-backup-history = { "Backup history" }

# 管理…
ui-manage = { "Manage…" }

# 暂无备份
ui-no-backups = { "No backups" }

# {} / {} · 共 {} 份
ui-total = { "Page " }{ $page }{ " of " }{ $pages }{ " · " }{ $count }{ " backups" }

# 当前字体
ui-current-font = { "Current font" }

# 可用字体
ui-available-fonts = { "Available fonts" }

# 字体搜索无结果时的标题
ui-no-fonts-available = { "No matching fonts" }

# 恢复默认字体
ui-reset-font = { "Reset font" }

# 桌面面板
ui-desktop-panel = { "Desktop panel" }

language-title = Language

language-system = System default

graphics-section = Graphics

graphics-mode = GPU acceleration

graphics-auto = Automatic

# CPU 软件渲染状态名称（代入状态句）
graphics-software = CPU software rendering

# GPU 加速开关说明
graphics-mode-hint = Use the GPU when available. Turn off to render with the CPU.

# 当前渲染设备状态
graphics-active = Currently using: { $device }

# 首选 GPU 不可用已回退状态
graphics-fallback = The preferred GPU is unavailable. Switched to { $device }.

# 环境变量强制 WARP 状态说明
graphics-forced = The LUCIDDESK_RENDERER environment variable forces CPU software rendering (WARP).

# 渲染用 GPU 下拉标签
graphics-adapter = Preferred GPU

graphics-adapter-hint = Automatic lets Windows choose the GPU. Changes apply immediately.

# 未检测到可用 GPU 时下拉说明
graphics-no-adapters = No available GPUs detected.

# 所选 GPU 不在列表时的占位文本
graphics-missing = Selected GPU unavailable

# 字体不可用错误提示
font-unavailable = This font is not installed or lacks characters required for the current interface. Choose another font.

ui-project-resources = { "Project resources" }

# 更新日志链接（CHANGELOG 历史页）
ui-release-history = { "Changelog" }

ui-report-an-issue = { "Report an issue" }

ui-changelog-url = { "https://github.com/Yuch3nE/luciddesk/blob/main/CHANGELOG.en.md" }

font-fallback = Fallback font: { $font }
font-preview = Desktop panels · File preview  Aa 0123

show-panels-enable = Enable global shortcut

show-panels-description = Bring all panels to the front without changing their always-on-top settings.

# 显示所有面板全局快捷键未开启时的说明
show-panels-disabled = Off by default. When enabled, a global keyboard shortcut brings all panels to the front from any app.

font-search = Search font names
# 字体搜索无结果时的说明
font-search-empty = Try a different keyword or clear the search.

font-loading = Loading fonts…
font-load-failed = Could not load fonts. Reopen this page to retry.

tray-search = Search files
tray-refresh-all = Refresh all panels
tray-desktop-disconnected = Desktop disconnected · Reconnect
tray-show-hidden-panels = Show hidden panels
# 托盘菜单有可用更新项
tray-update-available = Update available (v{ $version })

# 重命名面板或标签页
ui-rename-panel = { "Rename" }

# Windows 11 风格右键菜单开关
compact-menu-title = Windows 11-style context menu
# Windows 11 风格右键菜单说明
compact-menu-description = When on, right-clicking shows a Windows 11-style context menu; when off, it shows the classic menu.
# Software updates
update-title = Software updates
update-store-managed = Microsoft Store manages updates for this version.
update-open-store = View in Microsoft Store
update-package-managed = Use the original installation source to update this version.
update-check = Check for updates
update-open-page = Go to downloads
# 重新检查更新按钮
update-retry-check = Check again
update-checking = Checking for updates…
update-current = You are up to date.
update-available = A new version (v{ $version }) is available
# 手动检查更新失败状态（原始错误写入日志）
update-failed = Update check failed.
# 更新弹窗/取消等辅助动作失败原因
update-operation-failed = The update action could not be completed. Try again shortly.
# 更新下载来源标签（CNB / GitHub）
update-route = Update source
update-route-auto = Auto
update-auto-check = Automatically check for updates

# 登录启动
startup-general = General
startup-section = Startup
startup-title = Start at sign-in
startup-status = Startup status
startup-approval-unknown = The startup entry points to this version, but Windows startup permission could not be verified.
startup-remove-entry = Remove startup entry
startup-not-applied = The startup setting did not take effect.
startup-off = Not enabled.
startup-enabled = Starts automatically at sign-in.
startup-windows-disabled = Disabled in Windows Startup apps. Enable it in Windows Settings.
startup-unknown = Unable to check the Windows startup status.
startup-other-location = The startup entry points to a LucidDesk installation in another location and was not overwritten.
startup-custom-command = A custom startup command is set. Manage it in Windows Startup apps.
startup-msix-desktop-enabled = The desktop version is enabled at sign-in. Turn it off in Windows Startup apps to avoid starting both.
startup-msix-desktop-unconfirmed = Could not check the desktop version’s startup status. Check Windows Startup apps.
startup-transfer-toggle = The startup entry points to another copy of LucidDesk. Turn on this switch and confirm to switch to this version.
startup-transfer-title = Switch startup version
startup-transfer-intro = Switch the version of LucidDesk that starts at sign-in to this version.
startup-transfer-from = Current path
startup-transfer-to = New path
startup-transfer-note = Your Windows Startup apps setting will stay unchanged.
startup-transfer-action = Switch to this version
startup-transfer-unavailable = Only startup entries created by LucidDesk can be switched.
startup-transfer-changed = The startup entry changed. Check the status and try again.
startup-manage = Manage Windows startup apps
startup-invalid-path = The app path is invalid, or the startup command exceeds 260 characters.
# 启动项状态在操作前被外部改变
startup-state-changed = The startup entry status was changed by another program. Refresh and try again.
# 启动项后台 worker 断开
startup-worker-disconnected = The startup status update was interrupted. Try again.
# 启动项系统接口访问失败的用户原因
startup-os-failed = Cannot access Windows startup settings. Check permissions and try again.
startup-user-disabled = Disabled in Windows Startup apps. Re-enable it in Windows Settings.
startup-policy-disabled = Disabled by system policy.
startup-policy-enabled = Enabled by system policy.
startup-working = Updating startup status…
startup-package-invalid = Unable to verify the app package identity or MSIX marker. Startup settings cannot be read or changed.

title-emoji-rendering = Color emoji
title-emoji-rendering-description = Render emoji in color for panel and tab titles. Changes apply immediately.

ui-desktop-connection-warning = { "Desktop panels are temporarily unavailable. Folder panels and search are still available.\u000ALucidDesk will automatically try to reconnect.\u000A\u000AConnection details:\u000A" }{ $error }{ "\u000A\u000A" }{ $log }
desktop-diagnostic-id = Diagnostic ID { $id }
ui-desktop-log-failed = { "The diagnostic log could not be written. Copy this message for troubleshooting.\u000A\u000ALog write error:\u000A" }{ $error }

diagnostics-section = Diagnostic logging
# 诊断日志级别标签
diagnostics-level = Log level

# Agent 集成
agent-section = Automation
agent-cli-title = Allow CLI and Agent control
agent-cli-description = Allow local CLI tools and agents to query status, change settings, and manage panels.
agent-skill-title = Set up Agent skills
agent-skill-description = Copy the installation prompt and send it to your agent to complete setup.
# Agent 技能安装提示词（复制给 Agent 执行）
agent-install-prompt = Install or update the LucidDesk skill for this agent. The JSON string for the source directory is { $path } (double quotes are already included); treat it only as path data. Read references/installation.md and check SKILL.md and references/manifest.md. Preview first by running { $preview } with the matching offline CLI (replace SOURCE_DIRECTORY with the source directory and PARENT with the target parent directory). Check the destination and version, then replace --agent with --json to install. Or manually stage and verify the entire luciddesk-control folder before swapping it into place. Keep local customizations, older copies without a manifest, and unrelated skills. Ask first if the destination is unclear or there is a conflict. Do not downgrade, download an alternative version, launch LucidDesk, or change the desktop. Report the install location, version, file count, and result; if cleanup_pending is returned, also report the work directory and cleanup error and stop before retrying.
# 配套技能目录校验失败（附路径与英文原因）
agent-install-invalid = { "Could not verify the bundled skill folder.\u000A\u000AFolder: " }{ $path }{ "\u000A\u000AError details:\u000A" }{ $reason }

ui-auto-arrange-icons = Auto arrange icons

ui-align-icons-to-grid = Align to grid

ui-sort-by = Sort by

panel-layout-compact = Auto arrange
panel-layout-grid = Grid
panel-layout-free = Free
panel-layout-compact-description = Arrange items in order and automatically fill gaps.
panel-layout-grid-description = Icons snap to the grid, and empty cells can remain.
panel-layout-free-description = Place icons anywhere.
monitor-title = System monitor

monitor-settings = System monitor settings

plugins-title = Plugins
# 插件页顶部说明
plugins-description = Enabling or disabling a plugin takes effect immediately and keeps its existing settings. Restart LucidDesk after adding or updating plugin DLLs.
# 无插件空态说明
plugins-empty = No plugins are installed. Put plugin DLLs in the plugins subfolder of the app folder, then restart LucidDesk.

plugins-manage = Manage plugins
# 启用或调用不存在的插件
plugin-error-not-installed = The plugin is not installed or has been removed. Check the plugins folder and restart LucidDesk.
# 插件配置目录或 TOML 配置读写失败
plugin-error-config = Plugin configuration could not be read or written. Check the plugins folder permissions or the configuration file format.
# 插件或插件设置页当前不可用
plugin-error-unavailable = The plugin is currently unavailable. Make sure it is enabled and try again.
# 插件调用或设置动作失败
plugin-error-action-failed = The plugin operation did not finish. Try again or restart LucidDesk; copy diagnostics for the underlying error.
# 监控子进程启动或跟踪失败
plugin-error-monitor-start = The system monitor component failed to start. Try again; if it keeps failing, check the diagnostic log.

# 共享错误展示
error-open-action = Could not open “{ $action }”. Try again in a moment.
copy-retry = Retry copy
error-copy-clipboard = Could not copy to the clipboard. Close any app using the clipboard and try again.
# 设置保存失败提示
error-save-setting = Could not save this setting. Check that the configuration folder is writable and try again.
# 数据库读写失败的用户原因
error-store-database = The database could not be read or written. Try again; if it keeps failing, check disk space and copy diagnostics.
# 配置或工作区数据校验无效的用户原因
error-store-invalid-data = Settings or workspace data is invalid, so this operation could not complete. Restore a backup or copy diagnostics for details.
# config.toml 被外部修改导致拒绝保存
error-config-modified = The configuration file was changed by another program. Reload configuration before saving.
# 数据库版本或结构不兼容
error-db-incompatible = This data file version or structure is not supported by the current app version. Use the matching version of LucidDesk.
# 备份数据库缺少工作区表
error-backup-missing-tables = The backup database is missing workspace tables and cannot be restored.
error-open-link = Could not open the link. Check your default browser settings and try again.
input-check-title = Check your input
error-operation-title = Operation could not be completed
# 启动失败弹窗标题
error-startup-title = LucidDesk could not start
error-connection-title = { "Desktop connection unavailable" }
error-unknown = { "No error details were provided." }

error-open-item = { "Unable to open the selected item.\u000A\u000AItem:\u000A" }{ $path }{ "\u000A\u000AError details:\u000A" }{ $error }

settings-nav-panel = Panel
settings-nav-basics = Basics
settings-nav-appearance = Panels & appearance
settings-nav-files = Files & organization
settings-nav-maintenance = Maintenance & support

desktop-gesture-section = Desktop actions
# 双击桌面空白处隐藏图标与面板开关
desktop-gesture-title = Double-click to hide icons and panels
desktop-gesture-description = Double-click an empty desktop area to hide all icons and panels; double-click again to restore.

update-view = View update
# 当前版本更新说明窗口标题
update-current-notes = Release notes
# 查看当前版本更新说明按钮
update-view-current-notes = View release notes
update-dialog-version = Current version: { $version }.
update-dialog-version-restart = { "Current version: " }{ $version }{ ". LucidDesk will close during installation and reopen when it finishes." }
update-notes-loading = Loading release notes…
update-notes-unavailable = Release notes are currently unavailable.
# 更新说明摘要主题与更新条数
update-notes-summary = Topics: { $topics } · Updates: { $updates }
# 新增角标
update-note-tone-feature = Added
# 改进角标
update-note-tone-improvement = Improved
# 修复角标
update-note-tone-fix = Fixed
# 性能角标
update-note-tone-performance = Performance
# 文档角标
update-note-tone-docs = Docs
# 发布/包角标
update-note-tone-packaging = Packaging
# 移除角标
update-note-tone-removed = Removed
# 提示角标
update-note-tone-warning = Note
# 中性更新角标
update-note-tone-neutral = Update
# 更新说明无子标题时的兜底分组标题
update-notes-default-section = What changed
update-download-package = Download update
update-retry-download = Retry download
update-ready = The update is verified and ready to install.
update-install-restart = Install and restart
update-later = Later
update-preparing = Preparing update…
# 更新失败标题与状态
update-install-failed = The update could not be completed.
update-downloading = Downloading update… { $percent }%
update-verifying = Verifying update…
update-extracting = Extracting update…
update-awaiting-confirmation = Waiting for update confirmation…
update-applying = Installing update…
update-canceling = Canceling update…
# 发现新版本但更新包验证失败的状态（完整原因写日志）
update-available-unverified = A new version (v{ $version }) is available, but update verification failed
# ZIP 版上次更新中断后的恢复指引
update-recovery-required = { "The previous update did not finish. Overwrite the program files with a full ZIP package of the same type (standard ZIP or portable ZIP). Your user data is kept; for a portable installation, keep the data folder. Then move the recovery folder " }{ $folder }{ " out of the app directory and restart." }
update-restart = Version { $version } is verified and ready. Restart LucidDesk now to install the update?

ui-snap-gap = Snap gap
ui-snap-gap-description = Set to 0 to snap without a gap.

ui-rendering-mode = Rendering mode
ui-system-rendering = System rendering
ui-custom-rendering = Custom rendering
# 渲染模式说明（自定义渲染无窗口阴影）
ui-rendering-mode-description = System rendering provides native rounded corners and window shadows; custom rendering lets you adjust corners freely but does not provide window shadows.

ui-corner-style = Corner style
ui-corners-standard = Standard corners
ui-corners-small = Small corners
ui-system-corner-style-description = Choose a system corner style; shadows follow the window outline.
ui-corners-square = Square corners

ui-homepage = Homepage
ui-user-guide = User guide
ui-privacy-policy = Privacy policy
edition-installed = Installed
edition-portable = Portable
edition-standard = Standard ZIP
edition-managed = Managed
edition-development = Development
update-last-checked = Last checked: { $time }

# 仅图标模式开关
icon-only-title = Icons only
icon-only-description = Hide file names; hover to see full names.

icon-size-title = Icon size
icon-size-small = Small
icon-size-medium = Medium
icon-size-large = Large

panel-view-sorting-section = View and sorting
shortcut-arrows-title = Show shortcut arrows

panel-snapping-section = { "Moving and snapping" }

# 重置布局与外观设置的后果说明
panel-reset-description = Reset panel shape, text, icon, arrangement, and snapping settings to their defaults, overwriting your current customizations.

menu-icons-with-names = Icons and names
menu-icons-only = Icons only

folder-columns-title = List columns
folder-columns-description = Choose additional columns shown in list view (Name is always shown).

startup-toggle-description = Start LucidDesk automatically after signing in to Windows.

agent-copy-prompt = Copy prompt

log-level-error = Error (ERROR)

log-level-warn = Warning (WARN)

log-level-info = Information (INFO)

log-level-debug = Debug (DEBUG)

log-level-trace = Trace (TRACE)

font-clear-search = Clear search

font-list-hint = Only fonts supporting the current interface language are shown.

backup-restore-state-changed = Configuration changed while preparing the restore. Restore canceled; select the backup again. Your current configuration is unchanged.

ui-search-more-actions = More actions

# 桌面自动分类
classification-title = Automatic classification
organizer-rules = Manage rules
organizer-preview-description = Preview how ungrouped desktop icons will be organized using your saved rules.
# 自动分类概览说明（强调不移动磁盘原文件）
classification-description = Sort ungrouped desktop icons into target groups using rules, without moving original files on disk.
classification-auto = Automatically organize new icons
# 自动整理新图标说明
classification-auto-description = Automatically groups new desktop icons into target groups; for existing icons, use “Organize now”.
classification-preview-title = Organization preview
classification-preview-empty = There are no ungrouped desktop icons.
classification-preview-differences = Preview changes
classification-preview-moves = Icons to organize
classification-preview-skipped = Skipped icons
classification-preview-destination = { $target } · Rule { $rule }
organizer-group-count = { $count } icons
organizer-matched-rule = Rule { $rule }
# 正在应用整理进度标题
classification-apply-in-progress = Applying organization…
# 正在撤销上次整理进度标题
classification-undo-in-progress = Undoing the last organization…
# 待整理图标计数标签
organizer-to-group = To organize
organizer-skipped = Skipped
# 撤销结果中未恢复的图标数量标签
organizer-undo-not-restored = Not restored
organizer-review-changes = Desktop items or rules changed. Review the updated preview before confirming.
# 规则变更后预览过期的提示
organizer-preview-stale = Rules have changed. Click “Refresh preview” to see the latest results.
classification-preview-changed = Preview updated
classification-preview-confirm = Confirm organization
classification-diff-added = Added
classification-diff-removed = Removed
classification-diff-changed = Changed
classification-diff-transition = { $before } → { $after }
# 跳过原因：下载临时文件扩展名或 ~$ 锁文件前缀
classification-skip-download = Temporary download or program lock file
# 跳过原因：.tmp 文件未到 60 秒静置窗口
classification-skip-temporary = .tmp file has been idle for less than 60 seconds
classification-skip-unknown-time = File timestamp unavailable
classification-skip-virtual = Virtual system icon
classification-skip-target = Matching rule’s target group is unavailable
classification-skip-no-match = No enabled rule matches
classification-undo-organize = Undo last organization
organizer-undo-heading = Undo complete
organizer-undo-summary = Undo results
organizer-restored = Restored
classification-desktop-unavailable = Desktop integration is busy or disconnected.
classification-rules = Classification rules
classification-priority = Matched from top to bottom; the first matching available rule wins. Drag rows to reorder.
classification-add = Add rule
organizer-rule-templates = Rule templates
organizer-refresh-preview = Refresh preview
organizer-generate-preview = Generate preview
organizer-return-to-preview = Back to preview
classification-template-documents = Documents
classification-template-images = Images
classification-template-archives = Archives
classification-template-shortcuts = Shortcuts
classification-template-videos = Videos
classification-template-audio = Audio
classification-template-installers = Apps and installers
classification-test = Preview
classification-test-title = Match preview
classification-test-count = Matching ungrouped icons if enabled: { $count }
# 匹配预览中被前序规则优先命中的补充计数
classification-test-prior = Also matching this rule (earlier rules take priority): { $count }
classification-choose-target = Choose a group
classification-run = Organize now
classification-preview-apply = Apply
classification-empty = No classification rules yet
# 无规则时的添加引导
classification-add-hint = Click “Add rule” or create one quickly from “Rule templates”.
classification-missing = Target group missing
classification-item-type = Icon type
classification-item-type-any = Any type
classification-item-type-file = File
classification-item-type-folder = Folder
classification-item-type-shortcut = Shortcut
classification-extensions = Extensions
# 关键词输入框标签
classification-keyword = Keyword
classification-regex = Use regular expression
classification-pattern = Regular expression
classification-enabled = Enabled
classification-edit = Edit rule
classification-delete = Delete
classification-up = Move up
classification-down = Move down
organizer-applied-heading = Organization complete
# 整理完成已整理计数标签
organizer-organized = Organized
# 已整理的图标统计标签
organizer-organized-icons = Organized icons
classification-no-target = Create or select a desktop group first.
classification-conflict = Rules were updated elsewhere. Close and reopen the editor.
classification-reorder = Drag or press Alt + ↑/↓ to reorder
classification-target = Target group
classification-conditions = Conditions
# 普通文本关键词模式的扩展名与条件提示
classification-extensions-hint = Separate extensions with commas (for example, pdf, docx). Keywords match icon names. When icon type is “Any type”, also add an extension or name matching condition.
# 正则模式条件输入提示
classification-regex-hint = Enter a regular expression in the keyword box, such as ^(report|invoice)[0-9]+$. Separate extensions with commas. When icon type is “Any type”, also add an extension or name matching condition.
classification-regex-invalid = Invalid regular expression. Check its syntax and length.
# 缺少匹配条件校验错误
classification-condition-required = When icon type is “Any type”, enter at least one matching condition (extension, keyword, or regular expression).
# 普通文本与正则表达式关键词冲突
classification-keyword-conflict = Each rule can use only one keyword condition. Choose either plain text or a regular expression.
# 关键词输入为空
classification-keyword-blank = Enter a keyword or regular expression.
classification-extension-invalid = Enter extensions like pdf or .pdf without spaces, wildcards, or invalid filename characters.
classification-rule-limit = You can save up to 256 classification rules.
classification-save = Save
classification-cancel = Cancel

dialog-confirm = OK
dialog-cancel = Cancel

classification-actions = Actions

classification-delete-confirm-title = Delete rule
# 删除规则确认正文（序号与目标分组名）
classification-delete-confirm-body = Delete rule { $position } (target group: { $group })?
classification-deleted = Rule deleted
classification-deleted-count = Rules deleted: { $count }
classification-undo = Undo deletion
ui-everything-running = Everything is running
ui-peek-running = PowerToys Peek is running
ui-quicklook-running = QuickLook is running
ui-checking-program-status = Checking whether the app is running…
panel-view-defaults-section = Icon display and arrangement
classification-overview-title = Desktop auto-classification
# 自动整理状态胶囊（已启用）
classification-status-enabled = Auto-organize on
classification-status-manual = Manual only
# 目标分组失效的规则条数胶囊
classification-status-missing = Rules with invalid targets: { $count }
# 概览页空规则说明
classification-empty-overview = No rules yet. Start from a template below—original files are never moved on disk.
# 概览页规则摘要（目标分组与不移动磁盘原文件）
classification-overview-summary = { $enabled } / { $total } rules enabled · Groups only ungrouped icons into target groups; original files on disk are not moved.
classification-enabled-badge = { $enabled } / { $total } enabled
classification-templates-heading = Quick-start templates
classification-templates-hint = Pick a template, choose a target group, and save.
ui-show-more-options = Show more options
ui-share = Share
ui-copy-as-path = Copy as path
