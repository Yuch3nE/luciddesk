# LucidDesk interface. Keep message IDs and variable names stable.

# 无法加载应用图标（附错误详情）
ui-could-not-load-app-icon = { "无法加载 LucidDesk 图标。\u000A\u000A错误详情：\u000A" }{ $error }

# 无法注册托盘恢复消息
ui-could-not-register-tray-recovery-message = { "无法完成托盘图标设置。\u000A\u000A错误详情：\u000A无法接收 Windows 任务栏重建通知。" }

# LucidDesk · 桌面面板与文件整理
ui-luciddesk-desktop-organization = { "LucidDesk · 桌面面板与文件整理" }

# 无法添加 LucidDesk 托盘图标
ui-could-not-add-luciddesk-tray-icon = { "无法向 Windows 任务栏添加 LucidDesk 托盘图标。" }

# 无法初始化托盘交互
ui-could-not-initialize-tray-interaction = { "无法启用 LucidDesk 托盘图标。\u000A\u000A错误详情：\u000AWindows 未接受托盘图标的交互设置。" }

# 显示面板
ui-show-panels = { "显示所有面板" }

# 新建面板
ui-new-group = { "新建面板" }
# 新面板默认标题（区别于菜单“新建面板”命令）
ui-new-panel-title = 新面板

# 新建文件夹面板…
ui-new-folder-panel = { "新建文件夹面板…" }

# 设置
ui-settings = { "设置" }
# 面板右键菜单与单面板设置窗口标题
ui-panel-settings = 面板设置

ui-panel-background = { "显示背景" }
# 关闭显示背景后的说明
ui-panel-background-description = 隐藏面板背景材质，直接显示桌面。
# 恢复此面板默认设置
ui-reset-panel-settings = 恢复此面板默认设置
# 恢复此面板默认设置的确认正文
ui-reset-panel-confirm = 将“{ $panel }”恢复为默认设置吗？此面板的自定义布局、视图和外观设置将恢复为默认值。
ui-reset-panel-shared = 此窗口中所有标签页的标签样式、标签栏对齐和悬停展开也将恢复为全局设置。

# 退出 LucidDesk
ui-exit-luciddesk = { "退出 LucidDesk" }

# 无法打开所选项目
ui-could-not-schedule-opening-the-item = 无法打开所选项目，请重试。

# 面板已关闭或当前不可用
ui-panel-closed = 此面板已关闭或当前不可用。

# 非文件夹面板不能更换文件夹
ui-this-is-not-a-folder-panel = 此面板不是文件夹面板，无法更换文件夹。

# 文件操作失败（附错误详情）
ui-file-operation-failed = { "未能完成文件操作。\u000A\u000A错误详情：\u000A" }{ $error }

# 无法执行此文件操作
ui-could-not-schedule-file-operation = 无法执行此文件操作，请重试。

rename-context-unavailable = { "无法继续重命名。\u000A\u000A错误详情：\u000A此次操作所需的应用状态已不可用。" }

# Everything 搜索
ui-everything-search = { "Everything 搜索" }

# 找不到此面板
ui-group-not-found = 找不到此面板。

# 无法读取文件夹（附路径与权限提示及错误详情）
ui-cannot-read-folder-check-the-path-and-permissions-n = { "无法读取此文件夹的内容，请检查路径和访问权限。\u000A\u000A错误详情：\u000A" }{ $error }

# 选择要显示的文件夹
ui-select-a-folder-to-display = { "选择要显示的文件夹" }

# 无法打开文件夹选择器
ui-could-not-open-folder-picker = { "无法打开文件夹选择窗口。" }

# 检测到第三方桌面管理软件时的补充指引
desktop-manager-guidance = 检测到 { $manager } 桌面组件，但尚不能确定它是否导致本次问题。如果问题持续，请在该软件中暂停桌面图标管理后重试。
# 桌面图标已被其他连接管理或正在恢复
desktop-owner-busy = 桌面图标正被其他连接占用（例如另一个 LucidDesk 实例），或仍在恢复中，请稍后重试。
desktop-sync-failed = 桌面图标未能同步。
# 组件准备失败（含 MSIX 部署、路径、签名或文件异常兜底）
desktop-connect-component-failed = 桌面连接组件准备失败，请稍后重试或复制诊断信息排查。
# 桌面组件缓存不匹配，正在重建
desktop-connect-cache-mismatch = 桌面组件缓存校验未通过，正在重新准备。
# 桌面组件部署正忙
desktop-connect-component-busy = 桌面组件部署正在进行中，稍后自动重试。
# Explorer 中旧版组件尚未释放
desktop-connect-old-component = 资源管理器中的旧版桌面组件尚未释放，正在等待释放后重连。
# 桌面连接响应超时
desktop-connect-timeout = 桌面连接响应超时，正在自动重连。
# 桌面过滤连接握手失败
desktop-connect-handshake-failed = 桌面过滤连接握手失败，正在自动重连。
# 桌面同步尚未完成
desktop-connect-sync-busy = 桌面图标同步尚未完成，请稍后重试。
# 桌面过滤请求正忙
desktop-connect-request-busy = 桌面图标请求正在处理中，请稍后重试。
# 桌面过滤/同步请求执行失败
desktop-connect-request-failed = 桌面图标同步请求失败，正在尝试恢复。
# Explorer 拒绝桌面过滤请求
desktop-connect-rejected = 资源管理器拒绝了桌面图标同步请求，正在尝试恢复。
# 桌面过滤数据/请求无效
desktop-connect-invalid = 桌面图标数据校验未通过，本次同步已跳过。
# 未识别的桌面连接失败原因兜底文案
desktop-connect-cause-generic = 暂时无法连接桌面图标服务，正在自动重试。

# Explorer 视图过滤连接已断开
ui-explorer-view-filter-disconnected = { "与 Windows 资源管理器的桌面连接已断开。" }

# 桌面过滤连接尚未就绪
ui-desktop-filter-is-not-ready = { "桌面连接尚未建立，无法执行此操作。" }

# 桌面面板正在同步
ui-desktop-groups-are-syncing-try-again-shortly = 桌面面板正在同步，请稍后重试。

# 请先结束当前预览或重命名操作
ui-finish-preview-or-rename = { "请先结束当前预览或重命名操作。" }

# 在资源管理器中打开
ui-open-in-file-explorer = { "在资源管理器中打开" }

# 刷新
ui-refresh = { "刷新" }

# 更换文件夹…
ui-change-folder = { "更换文件夹…" }

# 视图
ui-view = { "视图" }

# 图标
ui-icons = { "图标" }

# 列表
ui-list = { "列表" }

# 显示列
ui-columns = { "显示列" }

# 锁定面板
ui-lock-panel = { "锁定面板" }

# 自动收起
ui-auto-collapse = { "自动收起" }
# 收起后悬停展开
ui-hover-restore = { "悬停展开" }
ui-hover-restore-description = { "鼠标悬停在已收起的面板上时自动展开，移开后重新收起。" }

# 始终置顶
ui-always-on-top = { "始终置顶" }
ui-panel-layer-failed = 无法更改此面板的置顶状态，请重试。

# 新建桌面面板（菜单项）
ui-new-group-panel = 新建桌面面板

# 标签页
ui-tabs = { "标签页" }

# 关闭面板
ui-close-panel = { "关闭面板" }

# 新建标签页
ui-new-group-tab = { "新建标签页" }

# 上一个标签页
ui-previous-tab = { "上一个标签页" }

# 下一个标签页
ui-next-tab = { "下一个标签页" }

# 重命名标签页
ui-rename-tab = { "重命名标签页" }

# 向左移动
ui-move-left = { "向左移动" }

# 向右移动
ui-move-right = { "向右移动" }

# 分离为独立面板
ui-detach-as-panel = { "分离为独立面板" }

# 关闭标签页
ui-close-tab = { "关闭标签页" }

# 展开面板
ui-expand-panel = { "展开面板" }

# 收起面板
ui-collapse-panel = { "收起面板" }

# 类型
ui-type = { "类型" }

# 文件夹类型
ui-folder-type = { "文件夹" }

# 修改时间
ui-modified = { "修改时间" }

# 大小
ui-size = { "大小" }

# 面板菜单
ui-group-menu = { "面板菜单" }
# 右键菜单统称（菜单打开失败提示用）
ui-context-menu = 右键菜单

# 找不到面板或标签页
panel-or-tab-unavailable = 找不到此面板或标签页。

# 无法保存面板设置和布局（附错误详情）
ui-could-not-save-group = { "无法保存面板设置和布局。\u000A\u000A错误详情：\u000A" }{ $error }

# 拖拽目标面板不可用
ui-target-panel-unavailable = 目标面板已不可用，请重新拖动。

# 所选项目已变化需重新拖动
ui-selection-changed-drag-again = 所选项目已变化，请重新拖动。

# 无法检查 Peek 进程
ui-could-not-inspect-peek-process = { "无法确认 PowerToys Peek 是否正在运行。" }

# 无法使用 PowerToys Peek 预览此项目（附错误详情）
ui-could-not-open-powertoys-peek = { "无法使用 PowerToys Peek 预览此项目。\u000A\u000A错误详情：\u000A" }{ $error }
ui-peek-service-not-running = 请启动 PowerToys 并启用 Peek（速览）。
ui-peek-handoff-failed = 无法将所选项目发送至 PowerToys Peek。
ui-peek-did-not-load-selection = PowerToys Peek 未能加载所选项目。

# 项目没有本地文件路径无法预览
ui-this-item-has-no-file-path = 此项目没有本地文件路径，无法预览。

ui-quicklook-service-not-running = 请先打开 QuickLook，再使用文件预览。
ui-quicklook-preview-service-unavailable = QuickLook 正在运行，但预览服务不可用。请退出并重新打开 QuickLook。
ui-quicklook-preview-service-busy = QuickLook 正忙，请稍后重试。
ui-quicklook-preview-write-timed-out = QuickLook 未及时读取预览请求，请重试。

# 预览已取消
ui-preview-canceled = { "预览已取消" }

configuration-directory-path-unavailable = { "无法找到配置文件的保存位置。" }

# 自动
ui-automatic = { "自动" }

# 恢复前自动保存的备份类型标签
ui-before-restore = 恢复前备份

# 手动
ui-manual = { "手动" }

# 旧备份删除失败的补充片段（括号形式，可直接拼在完整句后）
ui-old-backups-not-removed = （另有 { $failed } 份旧备份未能删除）

backup-runtime-state-missing = { "暂时无法管理备份。\u000A\u000A错误详情：\u000A备份功能所需的应用状态不可用。" }

# 备份任务正在进行，请稍候。
ui-a-backup-task-is-running-please-wait = { "备份任务正在进行，请稍候。" }

# 备份任务意外结束，请重试。
ui-backup-task-ended-unexpectedly-try-again = { "备份任务意外结束，请重试。" }

# 配置未变化无需重复备份
ui-configuration-unchanged-no-new-backup-needed = 配置未变化，无需重复备份。

# 备份相关操作失败（附错误详情）
backup-task-failed = { "备份操作失败。\u000A\u000A错误详情：\u000A" }{ $error }

# 无法读取备份策略（附错误详情）
backup-policy-unavailable = { "无法读取备份策略。\u000A\u000A错误详情：\u000A" }{ $error }
backup-history-unavailable = 无法读取备份记录。
backup-config-missing = 备份缺少 config.toml，无法恢复全局设置。
backup-cli-completed = CLI 备份操作已完成。

backup-request-not-scheduled = 无法安排配置或备份操作，请重试。
# 导出目标与源备份路径相同
backup-export-source-is-destination = 导出位置与源备份文件相同，请另选一个保存位置或文件名。

# 读取备份记录…
ui-loading-backup-history = { "正在读取备份记录…" }

# 暂无备份记录
ui-no-backup-history = { "暂无备份记录" }

# 上次备份：{}
ui-last-backup = { "上次备份：" }{ $date }

# 自动备份失败（附错误详情）
ui-automatic-backup-failed = { "自动备份失败。\u000A\u000A错误详情：\u000A" }{ $error }

# 正在创建备份…
ui-creating-backup = { "正在创建备份…" }

# 备份成功（自动或手动前缀与旧备份删除提示片段）
ui-backup-completed = { $kind }备份成功。{ $warning }

# 导出 LucidDesk 配置
ui-export-luciddesk-configuration = { "导出 LucidDesk 配置" }

# 恢复 LucidDesk 配置
ui-restore-luciddesk-configuration = { "恢复 LucidDesk 配置" }

# LucidDesk 配置 (*.db)
ui-luciddesk-configuration-db = { "LucidDesk 配置 (*.db)" }

# 恢复确认中不可访问文件夹的补充段（自带首尾换行，仅非空时嵌入）
ui-nthese-folders-are-currently-unavailable-their-mappings-will-be-kept = { "\u000A以下文件夹暂时无法访问，恢复配置时会保留对应的面板关联：\u000A" }{ $paths }{ "\u000A" }

# 恢复备份确认正文（面板数、版本、备份路径与可选不可访问文件夹列表）
ui-integrity-and-compatibility-checks-passed-npanels-app-version-n-nres = { "已通过完整性与兼容性检查。\u000A包含 " }{ $panel_count }{ " 个面板 · 应用版本 " }{ $version }{ "。\u000A\u000A恢复将替换当前设置、布局与文件夹映射，不会修改磁盘上的文件。\u000A恢复前会自动备份当前配置，需要时可撤销本次恢复。\u000A\u000A备份文件：" }{ $backup_path }{ "\u000A" }{ $missing }{ "\u000A确定恢复此备份吗？" }

# 恢复备份
ui-restore-backup = { "恢复备份" }

# 已取消恢复
ui-restore-canceled = { "已取消恢复" }

# 正在保存恢复前备份…
ui-backing-up-current-state = { "正在保存恢复前备份…" }

# 恢复未执行（附错误详情）
ui-restore-not-performed = { "未能执行恢复，请稍后重试。\u000A\u000A错误详情：\u000A" }{ $error }

# 恢复成功可撤销本次恢复
ui-restored-you-can-undo-this-restore = 恢复成功，可撤销本次恢复。

# 恢复失败，已还原为恢复前的配置（附错误详情）
ui-restore-failed-rolled-back = { "恢复失败，已还原为恢复前的配置。\u000A\u000A错误详情：\u000A" }{ $error }

# 恢复失败且回滚也失败（附恢复错误、还原错误与恢复前备份路径）
ui-restore-failed-rollback-failed-previous-backup = { "恢复失败，也未能还原到恢复前的配置。请保留以下备份文件。\u000A\u000A恢复错误：\u000A" }{ $error }{ "\u000A\u000A还原错误：\u000A" }{ $rollback_error }{ "\u000A\u000A恢复前备份：\u000A" }{ $backup_path }

# 设置或备份操作失败（附错误详情）
configuration-operation-failed = { "设置或备份操作失败，请重试。\u000A\u000A错误详情：\u000A" }{ $error }

# 正在校验备份…
ui-validating-backup = { "正在校验备份…" }

# 旧版备份
ui-legacy-backup = { "旧版备份" }

# 仅允许删除备份文件夹中的备份文件
ui-only-records-in-the-backup-folder-can-be-deleted = 只能删除备份文件夹中的备份文件。

# 删除这份备份？此操作不会更改当前配置。
ui-delete-this-backup-your-current-configuration-will-not-change = { "确定删除此备份吗？\u000A删除后将无法从此备份恢复配置，当前配置不受影响。" }

# 删除备份
ui-delete-backup = { "删除备份" }

# 正在删除…
ui-deleting = { "正在删除…" }

# 备份已删除
ui-backup-deleted = { "备份已删除" }

backup-export-path-reserved = { "无法保存到此位置或使用此文件名，请选择其他位置或名称。\u000A\u000A导出限制：\u000A不能覆盖当前数据库，也不能使用 workspace.db 或 config.toml 作为文件名。" }

backup-workspace-save-pending = 工作区仍有变更等待保存，请稍后重试。
backup-source-path-invalid = 请选择使用绝对路径的备份文件。路径不能包含控制字符或备用数据流。
# 恢复来源不能是当前活动的数据库或配置文件
backup-source-path-reserved = 不能选择 LucidDesk 当前使用的数据库、配置文件或其日志文件，请选择其他备份文件。
# 备份文件不是稳定完整的独立副本
backup-source-not-standalone = 备份文件不完整或正被其他程序写入（如同目录存在 -wal 日志），请关闭正在使用该文件的程序后重试。
# 备份磁盘空间不足
backup-insufficient-space = 磁盘可用空间不足，无法完成备份（需要 { $required } 字节，可用 { $available } 字节）。请清理磁盘空间后重试。
configuration-reloaded = 已重新加载并应用配置。

# 正在导出…
ui-exporting = { "正在导出…" }

# 已导出：{}
ui-exported = { "已导出：" }{ $path }

# 重命名输入框打开失败（读取桌面字体失败）
ui-could-not-read-desktop-font = { "无法打开重命名输入框。\u000A\u000A错误详情：\u000A无法读取 Windows 桌面字体设置。" }

# 重命名输入框打开失败（创建字体失败）
ui-could-not-create-rename-font = { "无法打开重命名输入框。\u000A\u000A错误详情：\u000A无法创建输入框所需的字体。" }

# 重命名输入框打开失败（创建或设置外观失败）
ui-could-not-create-icon-name-editor = { "无法打开重命名输入框。\u000A\u000A错误详情：\u000A创建或设置输入框外观失败。" }

# 重命名输入框打开失败（编辑状态设置失败）
ui-could-not-attach-name-editor = { "无法打开重命名输入框。\u000A\u000A错误详情：\u000A输入框的编辑状态设置失败。" }

# 重命名输入框打开失败（关联面板窗口失败）
ui-could-not-attach-group-editing-state = { "无法打开重命名输入框。\u000A\u000A错误详情：\u000A输入框与面板窗口关联失败。" }

# 重命名失败
ui-rename-failed = { "重命名失败" }
# 重命名名称无效（空名称或含路径分隔符）
ui-rename-invalid-item-name = 名称不能为空，也不能包含路径分隔符（/ 或 \）。
ui-rename-no-shell-result = Windows 未返回重命名结果。

# 重命名失败（附错误详情）
ui-rename-failed-9e1f = { "未能完成重命名。\u000A\u000A错误详情：\u000A" }{ $error }

# 文件名
ui-name = { "文件名" }

# 正在读取文件夹…
ui-loading-folder = { "正在读取文件夹…" }

# 此文件夹为空
ui-this-folder-is-empty = { "此文件夹为空" }

# 正在读取桌面项目…
ui-loading-desktop-items = { "正在读取桌面项目…" }

# 将图标拖入此面板
ui-drag-icons-into-this-group = { "将图标拖入此面板" }

# 桌面面板已连接
ui-desktop-groups-connected = { "桌面面板已连接" }

# 桌面面板不可用提示（代码换行拼接错误详情，值内勿加换行）
desktop-groups-unavailable = 桌面面板暂不可用，文件夹面板和搜索仍可使用。

# Explorer 连接已断开，正在等待恢复
ui-explorer-disconnected-waiting-to-reconnect = { "与 Windows 资源管理器（Explorer）的连接已断开。" }

# LucidDesk 设置
ui-luciddesk-settings = { "LucidDesk 设置" }

# 最小化
ui-minimize = { "最小化" }

# 还原
ui-restore = { "还原" }

# 最大化
ui-maximize = { "最大化" }

# 关闭
ui-close = { "关闭" }

# 十六进制色值校验失败提示
ui-invalid-hex-color = 请输入 6 位十六进制色值（如 #1A2B3C，# 可省略）。

# 快捷键录入中按钮标签
ui-press-a-shortcut = 按下快捷键…（Esc 取消）

# 此快捷键与现有操作冲突或不受支持，请使用字母、数字、功能键或空格，可搭配 Ctrl、Shift、Alt。
ui-shortcut-conflicts-or-is-unsupported-use-letters-digits-function-key = { "此快捷键与现有操作冲突或不受支持，请使用字母、数字、功能键或空格，可搭配 Ctrl、Shift、Alt。" }
# 全局快捷键与预览快捷键冲突时的错误提示
ui-shortcut-conflict-with-preview = 与预览快捷键冲突，请更换其他组合键。

# 5 分钟
ui-5-minutes = { "5 分钟" }

# 15 分钟
ui-15-minutes = { "15 分钟" }

# 30 分钟
ui-30-minutes = { "30 分钟" }

# 60 分钟
ui-60-minutes = { "60 分钟" }

# 最近 10 份
ui-last-10 = { "最近 10 份" }

# 最近 20 份
ui-last-20 = { "最近 20 份" }

# 最近 50 份
ui-last-50 = { "最近 50 份" }

# 恢复…
ui-restore-06f9 = { "恢复…" }

# 导出…
ui-export = { "导出…" }

# 删除…
ui-delete = { "删除…" }

# 无法初始化设置窗口边框
ui-could-not-initialize-settings-window-frame = { "无法初始化设置窗口。\u000A\u000A错误详情：\u000A窗口边框设置失败。" }

# 切换标签页时找不到所属分组或成员
tab-group-unavailable = 找不到此面板或标签页。

# 目标标签页不属于当前窗口
ui-target-tab-does-not-belong-to-this-panel = 该标签页不属于当前窗口，无法切换。

# 仅桌面面板支持标签页
ui-only-group-panels-support-tabs = 仅桌面面板支持标签页。

# 请先解锁面板再移动或分离标签页
ui-unlock-the-panel-first = 请先解锁面板，再移动或分离标签页。

# 新建标签页时内部编号耗尽
tab-id-overflow = { "无法添加新标签页，请重启 LucidDesk 后重试。\u000A\u000A错误详情：\u000A标签页编号已达可用上限。" }

# 合并标签页的来源与目标面板条件不满足
ui-select-an-unlocked-group-panel = 只能将未锁定的桌面面板合并到支持标签页的面板中。

# 合并面板时窗口视图已不可用
ui-panel-closed-or-active-tab-changed = 无法合并面板，部分面板窗口当前不可用。请重新选择后再试。

# 面板合并任务派发失败
panel-merge-dispatch-failed = 无法合并所选面板，请重试。

# + {remaining} 个标签页（汇总预览标签）
ui-tabs-a81a = { "+ " }{ $remaining }{ " 个标签页" }

# 面板窗口子类回调注册失败（生命周期与 DPI 监听）
ui-could-not-register-panel-notifications = { "无法初始化面板窗口。\u000A\u000A错误详情：\u000A窗口消息监听注册失败，请重启 LucidDesk。" }

# 无法初始化无边框面板窗口
ui-could-not-initialize-borderless-group-window = { "无法初始化面板窗口。\u000A\u000A错误详情：\u000A无边框窗口设置失败。" }

# 桌面状态检查中断自动恢复提示
ui-desktop-audit-thread-stopped-restarting = 桌面状态检查已中断，正在自动恢复。

# 桌面图标变动期间延后同步
ui-desktop-is-changing-group-refresh-deferred = 桌面图标正在变动，本次同步稍后自动重试。
# 无法读取桌面视图状态
ui-desktop-read-failed = 暂时无法读取桌面图标状态。

# 桌面图标标识重复时跳过本次同步
ui-duplicate-desktop-identities-group-refresh-deferred = 桌面图标信息异常，本次同步已跳过，将自动重试。

# 搜索本机文件…
ui-search-local-files = { "搜索本地文件…" }

# 搜索暂不可用
ui-search-unavailable = { "搜索暂不可用" }

# 正在搜索…
ui-searching = { "正在搜索…" }

# 未找到匹配文件
ui-no-matching-files = { "未找到匹配文件" }

# 失败状态兜底操作提示
ui-please-try-again = 请点击重试。

# 正在查询本机文件索引
ui-searching-the-local-file-index = { "正在查询本地文件索引…" }

# 搜索无结果时的关键词建议
ui-try-shorter-keywords-or-check-your-filters = 试试缩短或更换关键词。

# 重试 · F5
ui-retry-f5 = { "重试 · F5" }

# Everything 返回数据超出大小上限
ui-data-overflow = 搜索结果数据超出可处理范围，请重试或重启 Everything。

# Everything 返回结果数据不完整
ui-incomplete-data-from-everything = 搜索结果数据不完整，请重试或重启 Everything。

# Everything 返回结果格式不受支持
ui-unsupported-everything-result-format = 搜索结果格式不受支持，请重试或重启 Everything。

# Everything 返回字符串偏移无效
ui-invalid-offset-from-everything = 搜索结果位置数据有误，请重试或重启 Everything。

# Everything 返回路径过长
ui-path-from-everything-is-too-long = 搜索结果路径过长，请重试或重启 Everything。

# Everything 返回路径数据不完整
ui-incomplete-path-from-everything = 搜索结果路径不完整，请重试或重启 Everything。

# Everything 返回路径格式无效
ui-invalid-path-from-everything = 搜索结果路径格式有误，请重试或重启 Everything。

# Everything 返回相对路径
ui-everything-returned-a-relative-path = 搜索结果包含非绝对路径，请重启 Everything 后重试。

# 搜索内容过长或无效
ui-search-query-is-too-long-or-invalid = 搜索内容过长或无效，请缩短关键词或检查输入内容。

# 未连接 Everything（启动并启用 IPC 后重试）
ui-start-everything-enable-ipc-then-refresh = 未连接 Everything，请启动 Everything 并启用 IPC 后重试。

# Everything 未响应搜索请求（检查 IPC 与版本）
ui-everything-did-not-respond-enable-ipc-in-everything-1-4-or-newer = Everything 未响应，请确认已启用 IPC（需 1.4 或更新版本）后重试。

# Everything 搜索超时
ui-everything-search-timed-out-refresh-shortly = Everything 搜索超时，请稍后重试。

# 全局快捷键不符合规则时的提示
ui-use-ctrl-or-alt-with-a-letter-digit-space-or-function-key-avoid-exis = 请使用 Ctrl 或 Alt 搭配字母、数字、空格或功能键，避开 F12、Alt+F4、Alt+空格及已占用的命令快捷键。

# 全局生效；Esc 取消录入
# 全局快捷键注册成功状态说明
ui-global-shortcut-active = 全局快捷键已生效。

# {} 已被占用或无法注册，请更换快捷键
ui-is-unavailable-choose-another-shortcut = { $shortcut }{ " 已被占用或无法注册，请更换其他快捷键。" }

# 搜索后台通信中断需重开面板
ui-search-thread-stopped-reopen-the-panel = 搜索连接已中断，请关闭后重新打开搜索面板。

# 正在加载更多…
ui-loading-more = { "正在加载更多…" }

# 加载失败 · 点击重试
ui-loading-failed-click-to-retry = { "加载失败 · 点击重试" }

# {} 个结果
ui-results = { $count }{ " 个结果" }

# {} 个结果 · 已选 {} 项
ui-results-selected = { $total }{ " 个结果 · 已选 " }{ $selected }{ " 项" }

# 无法创建搜索输入框
ui-could-not-create-search-box = 无法创建搜索输入框，请重新打开搜索面板或重启 LucidDesk。

# 打开
ui-open = { "打开" }
# 搜索底栏快捷键提示（仅打开）
search-footer-open = 按 { $open_key } 打开
# 搜索底栏快捷键提示（打开与预览）
search-footer-open-preview = 按 { $open_key } 打开 · 按 { $preview_key } 预览

# 打开文件位置
ui-open-file-location = { "打开文件位置" }

# 复制
ui-copy = { "复制" }

# 剪切
ui-cut = { "剪切" }

# 删除
ui-delete-8907 = { "删除" }

# 关闭搜索面板
ui-close-search-panel = { "关闭搜索面板" }

# 搜索结果缺少路径无法打开文件位置
ui-search-result-has-no-file-path = 该结果没有本地文件路径，无法打开所在位置。

# 恢复默认按钮
ui-reset = 恢复默认

# 分页
ui-pages = { "分页" }

# 上一页
ui-previous = { "上一页" }

# 下一页
ui-next = { "下一页" }

# 预设颜色
ui-color-presets = 预设颜色

# Mica 材质预览描述
ui-soft-wallpaper-tones-keep-content-clear = 柔和的壁纸色调，文字内容更清晰。

# Mica Alt 材质预览描述
ui-stronger-wallpaper-tones-with-a-deeper-base = 更鲜明的壁纸色调与更深底色。

# 纯色材质预览描述
ui-choose-a-color-and-opacity = 纯色背景填充，可调整颜色与不透明度。

# 亚克力与液态玻璃共用的材质预览描述
ui-frosted-glass-reveals-depth-in-the-background = 半透明玻璃质感，透出壁纸的层次与色彩。
# 液态玻璃材质预览描述
ui-liquid-glass-preview-description = 折射并透出壁纸的光影层次，边缘呈现通透质感。

# 材质预览尾注
ui-illustration-actual-appearance-depends-on-your-wallpaper = 示意预览 · 实际效果随壁纸变化

# 文件夹浏览分区
ui-folder-navigation = 文件夹浏览
folder-title-icon-color = 彩色文件夹图标
# 彩色文件夹图标开关说明
folder-title-icon-color-description = 在标题栏显示彩色文件夹图标，关闭时显示单色图标。

pane-title-bold = 标题加粗
# 标题加粗开关说明（仅桌面面板显示）
pane-title-bold-description = 加粗桌面面板的标题。

# 子文件夹打开方式
ui-open-subfolders-in = { "子文件夹打开方式" }

# 子文件夹默认打开方式说明
folder-entry-mode-hint = 双击子文件夹或按 Enter 时的默认打开方式。

# 在面板内打开（子文件夹打开方式选项）
ui-this-panel = { "在面板内打开" }

# 在资源管理器中打开（子文件夹打开方式选项）
ui-file-explorer = 在资源管理器中打开

# 视图与显示列分区
folder-view-section = 视图与显示列

# 默认视图
ui-default-view = { "默认视图" }

# 文件夹默认视图说明（仅全局默认设置页）
folder-default-view-description = 未单独设置视图的文件夹面板会跟随此默认视图。

# 恢复文件夹默认视图与显示列
ui-reset-view-defaults = 恢复默认视图和显示列

# 恢复文件夹面板的默认视图和显示列。
folder-reset-view-description = 恢复文件夹面板的默认视图和显示列。

# 主题与材质
ui-theme-materials = { "主题与材质" }

# 面板布局
ui-panel-layout = { "面板布局" }

# 字体
ui-fonts = { "字体" }

# 文件夹面板
ui-folder-panels = { "文件夹面板" }

# 文件预览
ui-file-preview = { "文件预览" }

# 备份与恢复页面
ui-backup-restore = { "备份与恢复" }

# 关于
ui-about = { "关于" }

# 管理备份
ui-manage-backups = { "管理备份" }

# 纯色背景颜色编辑页标题
ui-colors = 背景颜色

# 返回
ui-back = { "返回" }

# 面板预览标题（含不透明度百分比）
ui-panel-preview = { "面板预览 · 不透明度 " }{ $opacity }{ "%" }

# 自定义颜色
ui-custom-color = { "自定义颜色" }

# 红 R
ui-red-r = { "红 R" }

# 绿 G
ui-green-g = { "绿 G" }

# 蓝 B
ui-blue-b = { "蓝 B" }

# 十六进制色值
ui-hex-color = { "十六进制色值" }

# 十六进制色值输入框的静态说明（仅静态说明使用）
ui-enter-a-six-digit-hex-color-and-press-enter = 输入 6 位十六进制色值（可带 #），按 Enter 确认。

# 恢复默认颜色与不透明度
ui-reset-solid-color = 恢复默认颜色

# 恢复默认颜色说明
ui-restore-the-default-color-and-opacity = 将背景颜色和不透明度恢复为默认值。

# 外观
ui-appearance = { "外观" }

# 应用主题
ui-app-theme = { "应用主题" }
ui-follow-global = { "跟随全局" }
panel-general = 常规
panel-name = 面板名称
panel-window-behavior = 窗口行为
panel-title-text = 标题与文字
panel-tab-name = 标签页名称
panel-window-shared = 窗口行为（所有标签页）
panel-auto-collapse-hint = 鼠标移出时收起，移入标题栏时展开。
panel-manual-hover-hint = 手动收起后，悬停在标题栏上可临时展开。
panel-current-folder = 当前文件夹
panel-folder-root = 映射文件夹
panel-arrangement = 排列方式
panel-sort-direction = 排序方向
panel-sort-ascending = 升序
panel-sort-descending = 降序

# 跟随系统
ui-system-default = { "跟随系统" }

# 浅色
ui-light = { "浅色" }

# 深色
ui-dark = { "深色" }

# 应用主题下拉说明
ui-app-theme-description = 设置和标准菜单使用的主题。
ui-panel-theme = { "面板主题" }
ui-follow-app = { "跟随应用" }
ui-theme = { "主题" }
ui-theme-custom = { "自定义" }
ui-wallpaper-scope = { "壁纸作用范围" }
ui-wallpaper-scope-panels = { "仅面板" }
ui-wallpaper-scope-app = { "整个应用" }
ui-wallpaper-scope-panels-description = { "面板跟随壁纸，应用主题跟随系统。" }
# 壁纸作用范围为整个应用时的说明
ui-wallpaper-scope-app-description = 面板和应用主题都跟随壁纸。
# 跟随壁纸
ui-theme-wallpaper = { "跟随壁纸" }

# 窗口材质
ui-window-material = { "窗口材质" }

# 亚克力
ui-glass-live = { "动态壁纸折射" }
ui-glass-live-description = { "实时折射 Wallpaper Engine / Lively 等动态壁纸，会略增显卡占用。" }
ui-glass-refraction = { "静态壁纸折射" }
ui-glass-refraction-description = { "动态折射关闭或不可用时，折射系统静态壁纸。" }
ui-liquid-glass = { "液态玻璃" }
ui-acrylic = { "亚克力" }

# 纯色
ui-solid-color = { "纯色" }

# 效果与预览
ui-effects-preview = { "效果与预览" }

# Mica · 柔和底色
ui-mica-soft-tones = { "Mica · 柔和底色" }

# Mica Alt · 鲜明层次
ui-mica-alt-vivid-depth = { "Mica Alt · 鲜明层次" }

# 纯色面板
ui-solid-color-panel = { "纯色面板" }

# 亚克力 · 磨砂玻璃
ui-acrylic-frosted-glass = { "亚克力 · 磨砂玻璃" }

# 纯色背景颜色行标题
ui-background-color = 背景颜色

# 编辑单色按钮（背景色与主题色共用）
ui-edit-colors = 编辑颜色

# 面板不透明度
ui-panel-opacity = { "面板不透明度" }

# 效果强度
ui-effect-strength = { "效果强度" }

# 从通透到厚实，居中为默认。
ui-from-transparent-to-dense-the-center-is-the-default = { "从轻盈通透到厚实稳重，居中为默认强度。" }

# 默认
ui-default = { "默认" }

# 恢复默认效果强度
ui-reset-material = { "恢复默认强度" }

# 面板外形
ui-panel-shape = { "面板外形" }

# 圆角大小
ui-corner-radius = { "圆角大小" }

# 显示边框
ui-show-border = { "显示边框" }

# 边缘吸附
ui-edge-snapping = { "边缘吸附" }

# 边缘吸附开关说明
ui-snap-to-nearby-panels-and-screen-edges-when-moving = 移动面板时自动吸附到邻近面板和屏幕边缘。

# 标签样式
ui-tab-style = { "标签样式" }
ui-tab-style-tab = { "标签页" }
ui-tab-style-button = { "按钮" }
ui-tab-underline-accent = { "下划线跟随主题色" }
ui-tab-underline-accent-description = 仅用于标签页样式，关闭后与标题同色。
ui-tab-alignment = { "标签栏对齐" }
ui-tab-alignment-fill = { "铺满" }
ui-tab-alignment-left = { "左对齐" }
# 标题分隔线
ui-header-divider = { "标题分隔线" }

# 面板文字
ui-panel-text = { "面板文字" }
# 面板文字自动模式说明
ui-panel-text-description = “整体”按整体壁纸明暗统一文字颜色，“局部”按各处壁纸明暗分别调整。
# 开启增强文字对比度时隐藏自动选色的提示
ui-panel-text-protected-description = 关闭“增强文字对比度”后，可按壁纸明暗自动调整文字颜色。

ui-panel-text-adaptive-panel = { "自动 · 整体" }
ui-panel-text-adaptive-local = { "自动 · 局部" }
ui-follow-theme = { "跟随主题" }

# 浅色文字
ui-light-text = { "浅色文字" }

# 深色文字
ui-dark-text = { "深色文字" }

# 增强文字对比度
ui-text-contrast-backing = { "增强文字对比度" }

# 右键菜单外观
ui-menu-appearance = { "右键菜单外观" }
ui-menu-standard = { "标准" }
ui-menu-immersive = { "沉浸式" }
# 标准菜单外观说明
ui-menu-standard-description = 跟随应用主题，使用默认效果强度。
# 沉浸式菜单外观说明
ui-menu-immersive-description = 沿用面板主题、效果强度和文字颜色，可能影响可读性。
ui-text-readability = { "文字可读性" }
# 增强文字对比度开关说明
ui-improve-text-readability-disable-to-preserve-full-transparency = 叠加柔和磨砂衬底提升可读性；开启时暂停按壁纸自动选色，关闭后恢复。
ui-text-shadow = { "文字阴影" }
# 文字阴影自动模式说明
ui-text-shadow-description = “自动”仅在需要时为浅色文字添加阴影。
ui-text-shadow-on = { "开启" }
ui-text-shadow-off = { "关闭" }
ui-text-shadow-style = { "阴影风格" }
# 阴影风格选项说明
ui-text-shadow-style-description = “Windows”与系统桌面图标阴影一致，“柔和”为轻柔的晕影效果。
ui-text-shadow-style-windows = { "Windows" }
ui-text-shadow-style-soft = { "柔和" }
ui-accent-color = { "主题色" }
ui-accent-custom = { "自定义" }
ui-accent-custom-color = { "自定义主题色" }
# 恢复默认主题色行标题
ui-reset-accent-color = 主题色跟随系统

# 图标缩放（同步调整图标大小与间距）
ui-icon-grid-scale = 图标缩放

# 图标缩放说明（显示文件名时同时调整大小和间距）
ui-adjust-icon-size-and-spacing-together = 显示文件名时，同步调整图标大小和间距。

# 重置布局与外观行标题
ui-reset-panel-layout = 布局与外观设置

# 预览服务
ui-preview-service = { "预览服务" }

# 启用文件预览
ui-enable-file-preview = { "启用文件预览" }

# 预览程序
ui-preview-app = { "预览程序" }

# 快捷键
ui-keyboard-shortcut = { "快捷键" }

# 预览快捷键
ui-preview-shortcut = { "预览快捷键" }
# 空格键名称（快捷键按钮与底栏提示）
key-space = 空格

# 预览快捷键仅在面板内选中文件后生效
ui-works-only-within-panels = { "仅在面板内选中文件后生效。" }

# 搜索服务
ui-search-service = { "搜索服务" }

# 启用搜索面板
ui-enable-search-panel = { "启用搜索面板" }

# 全局快捷键
ui-global-shortcut = { "全局快捷键" }

# GitHub 代码仓库链接按钮
ui-project-website = GitHub 仓库

# 运行状态
ui-status = { "运行状态" }

# 操作系统版本信息行标签
ui-operating-system = 操作系统
# 系统版本号获取失败时的界面文本
system-version-unavailable = Windows 版本未获取
# 系统修订号未确认时的界面文本（不带前导分隔符）
system-revision-unconfirmed = 修订号未确认

# 桌面连接
ui-desktop-connection = { "桌面连接" }
desktop-status-connected = 已连接
desktop-status-unavailable = 未连接
desktop-status-reconnecting = 正在重连
desktop-status-connected-description = LucidDesk 正在管理 Windows 桌面图标。
desktop-status-reconnecting-description = 正在重新连接 Windows 桌面…
# 桌面连接未连接状态说明
desktop-status-unavailable-description = 桌面图标管理已暂停，可点击“重新连接”重试。

# 重新连接
ui-reconnect = { "重新连接" }

# 已复制
ui-copied = { "已复制" }

# 复制诊断
ui-copy-diagnostics = { "复制诊断信息" }

# 备份内容范围说明
ui-backups-contain-settings-and-layouts-not-your-actual-files = 仅保存设置与面板布局，不包含文件本身或各插件的独立设置。

# 配置维护
ui-configuration-maintenance = { "配置维护" }

# 配置目录
ui-configuration-folder = { "配置文件夹" }

# 打开目录
ui-open-folder = { "打开文件夹" }

# 重新加载配置
ui-reload-configuration = { "重新加载配置" }

# 重新加载配置说明
ui-read-configuration-from-disk-and-apply-it-to-this-workspace = 从磁盘读取已保存的配置，覆盖当前工作区的设置。

# 重新加载
ui-reload = { "重新加载" }

# 备份状态读取中
backup-status-pending = 正在读取备份状态…
backup-protection-title = { "配置保护" }
backup-status-protected = { "自动备份已开启" }
backup-status-manual-only = { "仅手动备份" }
# 备份任务忙碌状态胶囊
backup-status-busy = 正在处理
backup-status-failed = { "操作失败" }
# 最近备份摘要（日期、类型与总数）
backup-latest-summary = { "最近备份：" }{ $date }{ "（" }{ $kind }{ "），共 " }{ $count }{ " 份" }
# 概览卡无备份时的引导
backup-empty-summary = 暂无备份。点击“立即备份”可保存当前设置和面板布局。
backup-export-short = { "导出配置" }
backup-recent-title = { "最近备份" }
backup-count-badge = { "共 " }{ $count }{ " 份" }
backup-view-all = { "查看全部" }
backup-empty-history-hint = { "手动备份或开启自动备份后，记录会显示在这里。" }
backup-policy-section = { "自动备份策略" }
backup-maintenance-summary = { "配置文件夹、重新加载配置" }
backup-config-folder-description = { "在资源管理器中查看本地配置文件。" }

# 备份失败行的标题
ui-backup-status = 备份操作失败

# 查看详情
ui-view-details = { "查看详情" }

# 自动备份
ui-automatic-backups = { "自动备份" }

# 自动备份触发条件与最短间隔说明
ui-save-settings-and-layouts-at-the-chosen-interval = 设置或布局变更后自动备份，两次备份至少间隔所选时间；无变化时不重复创建。

# 最短备份间隔
ui-backup-interval = { "最短备份间隔" }

# 自动备份保留数量
ui-keep-automatic-backups = { "自动备份保留数量" }

# 自动备份超出保留数量时的删除规则
ui-older-automatic-backups-beyond-this-limit-are-removed = 超出上限时自动删除较早的自动备份，手动备份不受影响。

# 立即备份
ui-back-up-now = { "立即备份" }

# 从文件恢复…
ui-restore-from-file = { "从文件恢复…" }

# 撤销本次恢复
ui-undo-this-restore = { "撤销本次恢复" }

# 撤销本次恢复说明
ui-return-to-the-configuration-before-this-restore = 将设置、布局与文件夹映射恢复到本次恢复前的状态。

# 撤销本次恢复按钮（弹出确认框）
ui-undo-restore = 撤销本次恢复…

# 备份列表排序与保留规则
ui-newest-first-manual-backups-are-not-automatically-removed = 按时间从新到旧排列，手动备份不会被自动删除。

# 备份文件夹
ui-backup-folder = { "备份文件夹" }

# 备份记录
ui-backup-history = { "备份记录" }

# 管理…
ui-manage = { "管理…" }

# 暂无备份
ui-no-backups = { "暂无备份" }

# {} / {} · 共 {} 份
ui-total = { "第 " }{ $page }{ " / " }{ $pages }{ " 页，共 " }{ $count }{ " 份" }

# 当前字体
ui-current-font = { "当前字体" }

# 可用字体
ui-available-fonts = { "可用字体" }

# 字体搜索无结果时的标题
ui-no-fonts-available = 未找到匹配字体

# 恢复默认字体
ui-reset-font = { "恢复默认字体" }

# 桌面面板
ui-desktop-panel = { "桌面面板" }

language-title = 语言

language-system = 跟随系统

graphics-section = 图形

graphics-mode = GPU 加速

graphics-auto = 自动

# CPU 软件渲染状态名称（代入状态句）
graphics-software = CPU 软件渲染

# GPU 加速开关说明
graphics-mode-hint = 开启后优先使用 GPU，关闭后使用 CPU 渲染。

# 当前渲染设备状态
graphics-active = 当前使用：{ $device }

# 首选 GPU 不可用已回退状态
graphics-fallback = 首选 GPU 不可用，已切换到 { $device }。

# 环境变量强制 WARP 状态说明
graphics-forced = 环境变量 LUCIDDESK_RENDERER 已强制启用 CPU 软件渲染（WARP）。

# 渲染用 GPU 下拉标签
graphics-adapter = 首选 GPU

graphics-adapter-hint = 默认由 Windows 选择，也可手动指定。

# 未检测到可用 GPU 时下拉说明
graphics-no-adapters = 未检测到可用的 GPU。

# 所选 GPU 不在列表时的占位文本
graphics-missing = 所选 GPU 不可用

# 字体不可用错误提示
font-unavailable = 该字体未安装，或不支持当前界面所需的字符，请选择其他字体。

ui-project-resources = { "项目资源" }

# 更新日志链接（CHANGELOG 历史页）
ui-release-history = 更新日志

ui-report-an-issue = { "问题反馈" }

ui-changelog-url = { "https://github.com/Yuch3nE/luciddesk/blob/main/CHANGELOG.md" }

font-fallback = 备用字体：{ $font }
font-preview = 桌面面板 · 文件预览  Aa 0123

show-panels-enable = 启用全局快捷键

show-panels-description = { "将所有面板唤出到屏幕前方，不改变各面板原有的置顶设置。" }

# 显示所有面板全局快捷键未开启时的说明
show-panels-disabled = 默认关闭。开启后可通过全局快捷键将所有面板唤出到前方。

font-search = 搜索字体名称
# 字体搜索无结果时的说明
font-search-empty = 请尝试其他关键词或清空搜索。

font-loading = 正在加载字体…
font-load-failed = 字体加载失败，请重新进入此页面重试。

tray-search = 搜索文件
tray-refresh-all = 刷新所有面板
tray-desktop-disconnected = 桌面未连接 · 重新连接
tray-show-hidden-panels = 恢复显示所有面板
# 托盘菜单有可用更新项
tray-update-available = 有可用更新（v{ $version }）

# 重命名面板或标签页
ui-rename-panel = { "重命名" }

# Windows 11 风格右键菜单开关
compact-menu-title = Windows 11 风格右键菜单
# Windows 11 风格右键菜单说明
compact-menu-description = 开启后右键显示 Windows 11 风格菜单，关闭后显示经典菜单。
# 手动更新
update-title = 软件更新
update-store-managed = 此版本由 Microsoft Store 管理更新。
update-open-store = 在 Microsoft Store 中查看
update-package-managed = 请通过原安装来源更新此版本。
update-check = 检查更新
update-open-page = 前往下载
# 重新检查更新按钮
update-retry-check = 重新检查
update-checking = 正在检查新版本…
update-current = 当前已是最新版本。
update-available = 发现新版本 v{ $version }
# 手动检查更新失败状态（原始错误写入日志）
update-failed = 检查更新失败
# 更新弹窗/取消等辅助动作失败原因
update-operation-failed = 更新操作未完成，请稍后重试。
# 更新下载来源标签（CNB / GitHub）
update-route = 更新来源
update-route-auto = 自动
update-auto-check = 自动检查更新

# 登录启动
startup-general = 通用
startup-section = 启动
startup-title = 登录时启动
startup-status = 启动状态
startup-approval-unknown = 启动项已指向当前版本，但无法确认 Windows 是否允许登录时启动。
startup-remove-entry = 移除启动项
startup-not-applied = 登录启动设置未生效。
startup-off = { "未启用。" }
startup-enabled = { "已启用登录时启动。" }
startup-windows-disabled = 已在 Windows 启动应用中禁用，请前往系统设置启用。
startup-unknown = 无法获取登录启动状态。
startup-other-location = 当前启动项指向其他位置的 LucidDesk，未自动覆盖。
startup-custom-command = 当前启动项为自定义命令，请在 Windows 启动应用中管理。
startup-msix-desktop-enabled = 普通版已启用登录时启动，请先在 Windows 启动应用中关闭，避免重复启动。
startup-msix-desktop-unconfirmed = 无法确认普通版的启动状态，请在 Windows 启动应用中检查。
startup-transfer-toggle = 启动项指向其他位置的 LucidDesk。打开开关并确认，即可切换到当前版本。
startup-transfer-title = 切换登录启动版本
startup-transfer-intro = 将登录时自动启动的 LucidDesk 切换为当前版本。
startup-transfer-from = 当前启动路径
startup-transfer-to = 新启动路径
startup-transfer-note = Windows 启动应用中的启用或禁用状态将保持不变。
startup-transfer-action = 切换到当前版本
startup-transfer-unavailable = 仅支持切换由 LucidDesk 创建的启动项。
startup-transfer-changed = 启动项已变更，请确认后重试。
startup-manage = 管理 Windows 启动应用
startup-invalid-path = 程序路径无效，或启动命令超过 260 个字符。
# 启动项状态在操作前被外部改变
startup-state-changed = 启动项状态已被其他程序更改，请刷新后重试。
# 启动项后台 worker 断开
startup-worker-disconnected = 启动项状态更新中断，请重试。
# 启动项系统接口访问失败的用户原因
startup-os-failed = 无法访问 Windows 启动设置，请检查系统权限后重试。
startup-user-disabled = 已在 Windows 启动应用中禁用，请前往系统设置重新启用。
startup-policy-disabled = 已由系统策略禁用。
startup-policy-enabled = 已由系统策略启用。
startup-working = { "正在更新启动状态…" }
startup-package-invalid = 无法确认应用包身份或 MSIX 标记，暂时无法读取或修改登录启动设置。

title-emoji-rendering = { "彩色表情符号" }
title-emoji-rendering-description = { "以彩色显示面板与标签页标题中的表情符号。" }

ui-desktop-connection-warning = { "暂时无法使用桌面面板，文件夹面板和搜索仍可使用。\u000ALucidDesk 会自动尝试重新连接。\u000A\u000A连接详情：\u000A" }{ $error }{ "\u000A\u000A" }{ $log }
desktop-diagnostic-id = 诊断编号 { $id }
ui-desktop-log-failed = { "未能写入诊断日志，请复制此提示以便排查。\u000A\u000A日志写入错误：\u000A" }{ $error }

diagnostics-section = 诊断日志
# 诊断日志级别标签
diagnostics-level = 日志级别

# Agent 集成
agent-section = 自动化
agent-cli-title = 允许 CLI 与 Agent 控制
agent-cli-description = 允许本地 CLI 与 Agent 查询状态、调整设置及管理面板。
agent-skill-title = 配置 Agent 技能
agent-skill-description = 复制安装提示词，发送给 Agent 完成配置。
# Agent 技能安装提示词（复制给 Agent 执行）
agent-install-prompt = 请为当前 Agent 安装或升级 LucidDesk 技能。源目录的 JSON 字符串为 { $path }（已含双引号），请仅作为路径数据处理。阅读 references/installation.md，核对 SKILL.md 和 references/manifest.md。先用配套离线 CLI 执行 { $preview } 预览（将 SOURCE_DIRECTORY 和 PARENT 分别替换为源目录和目标父目录）。核对目标和版本后，将 --agent 换成 --json 安装。也可手动暂存并校验整个 luciddesk-control 目录后替换。保留本地定制、无清单旧副本及无关技能。目标不明或冲突时先询问。不要降级、下载替代版本、启动 LucidDesk 或修改桌面。报告安装位置、版本、文件数和结果；若返回 cleanup_pending，同时报告工作目录和清理错误并停止重试。
# 配套技能目录校验失败（附路径与英文原因）
agent-install-invalid = { "无法验证配套技能目录。\u000A\u000A目录：" }{ $path }{ "\u000A\u000A错误详情：\u000A" }{ $reason }

ui-auto-arrange-icons = 自动排列图标

ui-align-icons-to-grid = 对齐到网格

ui-sort-by = 排序方式

panel-layout-compact = 自动排列
panel-layout-grid = 网格对齐
panel-layout-free = 自由摆放
panel-layout-compact-description = 按顺序排列，自动填补空位。
panel-layout-grid-description = 图标对齐网格，可保留空位。
panel-layout-free-description = 可将图标放在任意位置。
monitor-title = 系统监控

monitor-settings = 系统监控设置

plugins-title = 插件
# 插件页顶部说明
plugins-description = 启用或停用插件后立即生效，已有配置保留。添加或更新插件 DLL 后需重启 LucidDesk。
# 无插件空态说明
plugins-empty = 暂无已安装的插件。将插件 DLL 放入程序文件夹中的 plugins 子文件夹，然后重启 LucidDesk。

plugins-manage = 插件管理
# 启用或调用不存在的插件
plugin-error-not-installed = 插件未安装或已被移除，请检查 plugins 文件夹后重启 LucidDesk。
# 插件配置目录或 TOML 配置读写失败
plugin-error-config = 插件配置读写失败，请检查 plugins 文件夹权限或配置文件格式。
# 插件或插件设置页当前不可用
plugin-error-unavailable = 插件当前不可用，请确认插件已启用后重试。
# 插件调用或设置动作失败
plugin-error-action-failed = 插件操作未完成，请稍后重试或重启 LucidDesk；详细错误可复制诊断信息。
# 监控子进程启动或跟踪失败
plugin-error-monitor-start = 系统监控组件启动失败，请重试；若持续失败请查看诊断日志。

# 共享错误展示
error-open-action = 无法打开“{ $action }”。请稍后重试。
copy-retry = 重试复制
error-copy-clipboard = 无法复制到剪贴板。请关闭占用剪贴板的程序后重试。
# 设置保存失败提示
error-save-setting = 无法保存此设置。请检查配置文件夹是否可写后重试。
# 数据库读写失败的用户原因
error-store-database = 数据库读写失败，请稍后重试；若持续失败请检查磁盘空间并复制诊断信息。
# 配置或工作区数据校验无效的用户原因
error-store-invalid-data = 配置或工作区数据无效，未能完成此操作。可恢复备份或复制诊断信息排查。
# config.toml 被外部修改导致拒绝保存
error-config-modified = 配置文件已被其他程序修改，请先重新加载配置后再保存。
# 数据库版本或结构不兼容
error-db-incompatible = 数据文件的版本或结构不受当前版本支持，请使用对应版本的 LucidDesk。
# 备份数据库缺少工作区表
error-backup-missing-tables = 备份数据库缺少工作区表，无法从此备份恢复。
error-open-link = 无法打开链接。请检查默认浏览器设置后重试。
input-check-title = 请检查输入
error-operation-title = 操作未完成
# 启动失败弹窗标题
error-startup-title = LucidDesk 无法启动
error-connection-title = { "桌面连接不可用" }
error-unknown = { "未提供错误详情。" }

error-open-item = { "无法打开所选项目。\u000A\u000A项目：\u000A" }{ $path }{ "\u000A\u000A错误详情：\u000A" }{ $error }

settings-nav-panel = 面板
settings-nav-basics = 基础设置
settings-nav-appearance = 面板与外观
settings-nav-files = 文件与整理
settings-nav-maintenance = 维护与支持

desktop-gesture-section = 桌面操作
# 双击桌面空白处隐藏图标与面板开关
desktop-gesture-title = 双击隐藏图标与面板
desktop-gesture-description = 双击桌面空白处隐藏所有图标和面板，再次双击恢复。

update-view = 查看新版本
# 当前版本更新说明窗口标题
update-current-notes = 更新说明
# 查看当前版本更新说明按钮
update-view-current-notes = 查看更新说明
update-dialog-version = 当前版本 { $version }。
update-dialog-version-restart = { "当前版本 " }{ $version }{ "。" }{ "" }{ "安装时会退出 LucidDesk，完成后自动重新打开。" }
update-notes-loading = 正在加载更新说明…
update-notes-unavailable = 暂时无法加载更新说明。
# 更新说明摘要主题与更新条数
update-notes-summary = { $topics } 个主题 · { $updates } 项更新
# 新增角标
update-note-tone-feature = 新增
# 改进角标
update-note-tone-improvement = 优化
# 修复角标
update-note-tone-fix = 修复
# 性能角标
update-note-tone-performance = 性能
# 文档角标
update-note-tone-docs = 文档
# 发布/包角标
update-note-tone-packaging = 发布
# 移除角标
update-note-tone-removed = 移除
# 提示角标
update-note-tone-warning = 提示
# 中性更新角标
update-note-tone-neutral = 更新
# 更新说明无子标题时的兜底分组标题
update-notes-default-section = 本次更新
update-download-package = 下载更新
update-retry-download = 重试下载
update-ready = 更新已通过校验，可以安装。
update-install-restart = 安装并重启
update-later = 稍后
update-preparing = 正在准备更新…
# 更新失败标题与状态
update-install-failed = 更新未能完成
update-downloading = 正在下载更新… { $percent }%
update-verifying = 正在校验更新…
update-extracting = 正在解压更新…
update-awaiting-confirmation = 等待确认安装更新…
update-applying = 正在安装更新…
update-canceling = 正在取消更新…
# 发现新版本但更新包验证失败的状态（完整原因写日志）
update-available-unverified = 发现新版本 v{ $version }，应用内更新验证未通过
# ZIP 版上次更新中断后的恢复指引
update-recovery-required = { "上次更新未能完成。请使用相同类型的完整 ZIP 包（普通 ZIP 或便携 ZIP）覆盖程序文件（用户数据会保留，便携版请保留 data 文件夹），再将恢复目录 " }{ $folder }{ " 移出程序目录并重启。" }
update-restart = 新版本 { $version } 已校验完成。是否立即重启 LucidDesk 并完成安装？

ui-snap-gap = 吸附间距
ui-snap-gap-description = 设为 0 时紧贴面板或屏幕边缘。

ui-rendering-mode = 渲染模式
ui-system-rendering = 系统渲染
ui-custom-rendering = 自定义渲染
# 渲染模式说明（自定义渲染无窗口阴影）
ui-rendering-mode-description = 系统渲染提供原生圆角与窗口阴影；自定义渲染可自由调节圆角，但不显示窗口阴影。

ui-corner-style = 圆角样式
ui-corners-standard = 常规圆角
ui-corners-small = 小圆角
ui-system-corner-style-description = 选择系统圆角样式，窗口阴影会随轮廓自动适配。
ui-corners-square = 直角

ui-homepage = 官网首页
ui-user-guide = 使用文档
ui-privacy-policy = 隐私政策
edition-installed = 安装版
edition-portable = 便携版
edition-standard = 普通 ZIP
edition-managed = 托管版
edition-development = 开发版
update-last-checked = 上次检查 { $time }

# 仅图标模式开关
icon-only-title = 仅图标模式
icon-only-description = 隐藏文件名，悬停显示完整名称。

icon-size-title = 图标大小
icon-size-small = 小
icon-size-medium = 中
icon-size-large = 大

panel-view-sorting-section = 视图与排序
shortcut-arrows-title = 显示快捷方式箭头

panel-snapping-section = { "移动与吸附" }

# 重置布局与外观设置的后果说明
panel-reset-description = 将面板外形、文字、图标、排列和吸附设置恢复为默认值，覆盖当前自定义设置。

menu-icons-with-names = 图标与名称
menu-icons-only = 仅图标

folder-columns-title = 列表显示列
folder-columns-description = 选择列表视图中显示的附加列（名称列始终显示）。

startup-toggle-description = 登录 Windows 后自动启动 LucidDesk。

agent-copy-prompt = 复制提示词

log-level-error = 错误（ERROR）

log-level-warn = 警告（WARN）

log-level-info = 信息（INFO）

log-level-debug = 调试（DEBUG）

log-level-trace = 跟踪（TRACE）

font-clear-search = 清空搜索

font-list-hint = 仅显示支持当前界面语言的字体。

backup-restore-state-changed = 恢复准备期间配置已变化，已取消恢复。请重新选择备份，当前配置保持不变。

ui-search-more-actions = 更多操作

# 桌面自动分类
classification-title = 自动分类
organizer-rules = 规则管理
organizer-preview-description = 按已保存的规则，预览当前桌面上未分组图标的整理方案。
# 自动分类概览说明（强调不移动磁盘原文件）
classification-description = 按规则将未分组的桌面图标归入目标分组，不移动磁盘上的原文件。
classification-auto = 自动整理新图标
# 自动整理新图标说明
classification-auto-description = 自动将新增的桌面图标归入目标分组；已有图标可使用“一键整理”。
classification-preview-title = 整理预览
classification-preview-empty = 当前没有未分组的桌面图标。
classification-preview-differences = 预览变更
classification-preview-moves = 待整理的图标
classification-preview-skipped = 跳过的图标
classification-preview-destination = { $target } · 规则 { $rule }
organizer-group-count = { $count } 个图标
organizer-matched-rule = 规则 { $rule }
# 正在应用整理进度标题
classification-apply-in-progress = 正在应用整理…
# 正在撤销上次整理进度标题
classification-undo-in-progress = 正在撤销上次整理…
# 待整理图标计数标签
organizer-to-group = 待整理
organizer-skipped = 已跳过
# 撤销结果中未恢复的图标数量标签
organizer-undo-not-restored = 未恢复
organizer-review-changes = 桌面或规则已变动，请核对最新预览后再确认整理。
# 规则变更后预览过期的提示
organizer-preview-stale = 规则已变更，请点击“刷新预览”获取最新结果。
classification-preview-changed = 预览已更新
classification-preview-confirm = 确认整理
classification-diff-added = 新增
classification-diff-removed = 移除
classification-diff-changed = 变更
classification-diff-transition = { $before } → { $after }
# 跳过原因：下载临时文件扩展名或 ~$ 锁文件前缀
classification-skip-download = 下载临时文件或程序锁文件
# 跳过原因：.tmp 文件未到 60 秒静置窗口
classification-skip-temporary = .tmp 文件静置未满 60 秒，暂缓整理
classification-skip-unknown-time = 无法读取文件时间信息
classification-skip-virtual = 系统虚拟图标
classification-skip-target = 匹配规则的目标分组不可用
classification-skip-no-match = 未匹配到已启用的规则
classification-undo-organize = 撤销上次整理
organizer-undo-heading = 撤销完成
organizer-undo-summary = 撤销结果
organizer-restored = 已恢复
classification-desktop-unavailable = 桌面集成未连接或正在处理其他操作。
classification-rules = 分类规则
classification-priority = 从上到下依次匹配，首条命中的可用规则生效，可拖动调整顺序。
classification-add = 添加规则
organizer-rule-templates = 规则模板
organizer-refresh-preview = 刷新预览
organizer-generate-preview = 生成预览
organizer-return-to-preview = 返回预览
classification-template-documents = 文档
classification-template-images = 图片
classification-template-archives = 压缩包
classification-template-shortcuts = 快捷方式
classification-template-videos = 视频
classification-template-audio = 音频
classification-template-installers = 程序与安装包
classification-test = 预览
classification-test-title = 匹配预览
classification-test-count = 启用后可匹配 { $count } 个未分组图标
# 匹配预览中被前序规则优先命中的补充计数
classification-test-prior = 另有 { $count } 个也符合本规则，但会被前面的规则优先匹配
classification-choose-target = 选择分组
classification-run = 一键整理
classification-preview-apply = 应用整理
classification-empty = 暂无分类规则
# 无规则时的添加引导
classification-add-hint = 点击“添加规则”或从“规则模板”快速创建。
classification-missing = 目标分组不存在
classification-item-type = 图标类型
classification-item-type-any = 不限
classification-item-type-file = 文件
classification-item-type-folder = 文件夹
classification-item-type-shortcut = 快捷方式
classification-extensions = 扩展名
# 关键词输入框标签
classification-keyword = 关键词
classification-regex = 使用正则表达式
classification-pattern = 正则表达式
classification-enabled = 启用
classification-edit = 编辑规则
classification-delete = 删除
classification-up = 上移
classification-down = 下移
organizer-applied-heading = 整理完成
# 整理完成已整理计数标签
organizer-organized = 已整理
# 已整理的图标统计标签
organizer-organized-icons = 已整理的图标
classification-no-target = 请先创建或选择一个桌面分组。
classification-conflict = 规则已被其他操作更新，请关闭后重新编辑。
classification-reorder = 拖动或按 Alt+↑/↓ 调整优先级
classification-target = 目标分组
classification-conditions = 匹配条件
# 普通文本关键词模式的扩展名与条件提示
classification-extensions-hint = 多个扩展名用逗号分隔（如 pdf, docx），关键词按图标名称匹配；图标类型为“不限”时，还需填写扩展名或名称匹配条件。
# 正则模式条件输入提示
classification-regex-hint = 在关键词框输入正则，例如 ^(报告|合同)[0-9]+$；多个扩展名用逗号分隔；图标类型为“不限”时，还需填写扩展名或名称匹配条件。
classification-regex-invalid = 正则表达式无效，请检查语法和长度。
# 缺少匹配条件校验错误
classification-condition-required = 图标类型为“不限”时，请至少填写一项匹配条件（扩展名、关键词或正则表达式）。
# 普通文本与正则表达式关键词冲突
classification-keyword-conflict = 每条规则只能使用一种关键词条件，请在普通文本和正则表达式中二选一。
# 关键词输入为空
classification-keyword-blank = 请输入关键词或正则表达式。
classification-extension-invalid = 请输入如 pdf 或 .pdf 的扩展名，不可包含空格、通配符或非法文件名字符。
classification-rule-limit = 最多可保存 256 条分类规则。
classification-save = 保存
classification-cancel = 取消

dialog-confirm = 确定
dialog-cancel = 取消

classification-actions = 操作

classification-delete-confirm-title = 删除规则
# 删除规则确认正文（序号与目标分组名）
classification-delete-confirm-body = 确定删除第 { $position } 条规则（目标分组：{ $group }）吗？
classification-deleted = 规则已删除
classification-deleted-count = 已删除 { $count } 条规则
classification-undo = 撤销删除
ui-everything-running = Everything 正在运行
ui-peek-running = PowerToys Peek 正在运行
ui-quicklook-running = QuickLook 正在运行
ui-checking-program-status = 正在检查程序是否运行…
panel-view-defaults-section = 图标显示与排列
classification-overview-title = 桌面自动分类
# 自动整理状态胶囊（已启用）
classification-status-enabled = 自动整理已启用
classification-status-manual = 仅手动整理
# 目标分组失效的规则条数胶囊
classification-status-missing = { $count } 条规则目标失效
# 概览页空规则说明
classification-empty-overview = 尚未配置分类规则，可从下方模板快速开始；分类整理不会移动磁盘上的原文件。
# 概览页规则摘要（目标分组与不移动磁盘原文件）
classification-overview-summary = 已启用 { $enabled } / { $total } 条规则 · 仅将未分组图标归入目标分组，不移动磁盘上的原文件。
classification-enabled-badge = { $enabled } / { $total } 已启用
classification-templates-heading = 从常用模板快速开始
classification-templates-hint = 选择分类模板后，指定目标分组即可保存。
ui-show-more-options = 显示更多选项
ui-share = 共享
ui-copy-as-path = 复制文件地址
