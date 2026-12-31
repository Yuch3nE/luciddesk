# LucidDesk interface. Keep message IDs and variable names stable.

# 无法加载应用图标（附错误详情）
ui-could-not-load-app-icon = { "無法載入 LucidDesk 圖示。\u000A\u000A錯誤詳細資料：\u000A" }{ $error }

# 无法注册托盘恢复消息
ui-could-not-register-tray-recovery-message = { "無法完成系統匣圖示設定。\u000A\u000A錯誤詳細資料：\u000A無法接收 Windows 工作列重建通知。" }

# LucidDesk · 桌面面板与文件整理
ui-luciddesk-desktop-organization = { "LucidDesk · 桌面面板與檔案整理" }

# 无法添加 LucidDesk 托盘图标
ui-could-not-add-luciddesk-tray-icon = { "無法將 LucidDesk 系統匣圖示新增至 Windows 工作列。" }

# 无法初始化托盘交互
ui-could-not-initialize-tray-interaction = { "無法啟用 LucidDesk 系統匣圖示。\u000A\u000A錯誤詳細資料：\u000AWindows 未接受系統匣圖示的互動設定。" }

# 显示面板
ui-show-panels = { "顯示所有面板" }

# 新建面板
ui-new-group = { "新增面板" }
# 新面板默认标题（区别于菜单“新建面板”命令）
ui-new-panel-title = 新面板

# 新建文件夹面板…
ui-new-folder-panel = { "新增資料夾面板…" }

# 设置
ui-settings = { "設定" }
# 面板右键菜单与单面板设置窗口标题
ui-panel-settings = { "面板設定" }

ui-panel-background = { "顯示背景" }
# 关闭显示背景后的说明
ui-panel-background-description = { "隱藏面板背景材質，直接顯示桌面。" }
# 恢复此面板默认设置
ui-reset-panel-settings = { "恢復此面板的預設設定" }
# 恢复此面板默认设置的确认正文
ui-reset-panel-confirm = 要將「{ $panel }」恢復為預設設定嗎？此面板的自訂版面配置、檢視和外觀設定將恢復為預設值。
ui-reset-panel-shared = 此視窗中所有分頁的分頁樣式、分頁列對齊方式和滑鼠移入時展開也將恢復為全域設定。

# 退出 LucidDesk
ui-exit-luciddesk = { "結束 LucidDesk" }

# 无法打开所选项目
ui-could-not-schedule-opening-the-item = { "無法開啟所選項目，請重試。" }

# 面板已关闭或当前不可用
ui-panel-closed = { "此面板已關閉或目前無法使用。" }

# 非文件夹面板不能更换文件夹
ui-this-is-not-a-folder-panel = { "此面板不是資料夾面板，無法更換資料夾。" }

# 文件操作失败（附错误详情）
ui-file-operation-failed = { "未能完成檔案操作。\u000A\u000A錯誤詳細資料：\u000A" }{ $error }

# 无法执行此文件操作
ui-could-not-schedule-file-operation = { "無法執行此檔案操作，請重試。" }

rename-context-unavailable = { "無法繼續重新命名。\u000A\u000A錯誤詳細資料：\u000A此次操作所需的應用程式狀態已無法使用。" }

# Everything 搜索
ui-everything-search = { "Everything 搜尋" }

# 找不到此面板
ui-group-not-found = { "找不到此面板。" }

# 无法读取文件夹（附路径与权限提示及错误详情）
ui-cannot-read-folder-check-the-path-and-permissions-n = { "無法讀取此資料夾的內容，請檢查路徑和存取權限。\u000A\u000A錯誤詳細資料：\u000A" }{ $error }

# 选择要显示的文件夹
ui-select-a-folder-to-display = { "選擇要顯示的資料夾" }

# 无法打开文件夹选择器
ui-could-not-open-folder-picker = { "無法開啟資料夾選擇視窗。" }

# 检测到第三方桌面管理软件时的补充指引
desktop-manager-guidance = 偵測到 { $manager } 桌面元件，但尚無法確定是否由它導致這次問題。如果問題持續，請在該軟體中暫停桌面圖示管理後重試。
# 桌面图标已被其他连接管理或正在恢复
desktop-owner-busy = { "桌面圖示正被其他連線佔用（例如另一個 LucidDesk 執行個體），或仍在復原中，請稍後重試。" }
desktop-sync-failed = 無法同步桌面圖示。
# 组件准备失败（含 MSIX 部署、路径、签名或文件异常兜底）
desktop-connect-component-failed = 桌面連線元件準備失敗，請稍後重試或複製診斷資訊排查。
# 桌面组件缓存不匹配，正在重建
desktop-connect-cache-mismatch = 桌面元件快取驗證未通過，正在重新準備。
# 桌面组件部署正忙
desktop-connect-component-busy = 桌面元件部署正在進行中，稍後自動重試。
# Explorer 中旧版组件尚未释放
desktop-connect-old-component = 檔案總管中的舊版桌面元件尚未釋放，正在等待釋放後重新連線。
# 桌面连接响应超时
desktop-connect-timeout = 桌面連線回應逾時，正在自動重新連線。
# 桌面过滤连接握手失败
desktop-connect-handshake-failed = 桌面篩選連線交握失敗，正在自動重新連線。
# 桌面同步尚未完成
desktop-connect-sync-busy = 桌面圖示同步尚未完成，請稍後重試。
# 桌面过滤请求正忙
desktop-connect-request-busy = 桌面圖示要求正在處理中，請稍後重試。
# 桌面过滤/同步请求执行失败
desktop-connect-request-failed = 桌面圖示同步要求失敗，正在嘗試復原。
# Explorer 拒绝桌面过滤请求
desktop-connect-rejected = 檔案總管拒絕了桌面圖示同步要求，正在嘗試復原。
# 桌面过滤数据/请求无效
desktop-connect-invalid = 桌面圖示資料驗證未通過，本次同步已略過。
# 未识别的桌面连接失败原因兜底文案
desktop-connect-cause-generic = 暫時無法連線到桌面圖示服務，正在自動重試。

# Explorer 视图过滤连接已断开
ui-explorer-view-filter-disconnected = { "與 Windows 檔案總管的桌面連線已中斷。" }

# 桌面过滤连接尚未就绪
ui-desktop-filter-is-not-ready = { "桌面連線尚未建立，無法執行此操作。" }

# 桌面面板正在同步
ui-desktop-groups-are-syncing-try-again-shortly = { "桌面面板正在同步，請稍後重試。" }

# 请先结束当前预览或重命名操作
ui-finish-preview-or-rename = { "請先結束目前的預覽或重新命名操作。" }

# 在资源管理器中打开
ui-open-in-file-explorer = { "在檔案總管中開啟" }

# 刷新
ui-refresh = { "重新整理" }

# 更换文件夹…
ui-change-folder = { "變更資料夾…" }

# 视图
ui-view = { "檢視" }

# 图标
ui-icons = { "圖示" }

# 列表
ui-list = { "清單" }

# 显示列
ui-columns = { "顯示欄位" }

# 锁定面板
ui-lock-panel = { "鎖定面板" }

# 自动收起
ui-auto-collapse = { "自動收合" }
# 收起后悬停展开
ui-hover-restore = { "滑鼠移入時展開" }
ui-hover-restore-description = { "指標停留在已收合的面板上時展開，離開後再次收合。" }

# 始终置顶
ui-always-on-top = { "一律置頂" }
ui-panel-layer-failed = 無法變更此面板的置頂狀態，請再試一次。

# 新建桌面面板（菜单项）
ui-new-group-panel = { "新增桌面面板" }

# 标签页
ui-tabs = { "分頁" }

# 关闭面板
ui-close-panel = { "關閉面板" }

# 新建标签页
ui-new-group-tab = { "新增分頁" }

# 上一个标签页
ui-previous-tab = { "上一個分頁" }

# 下一个标签页
ui-next-tab = { "下一個分頁" }

# 重命名标签页
ui-rename-tab = { "重新命名分頁" }

# 向左移动
ui-move-left = { "向左移動" }

# 向右移动
ui-move-right = { "向右移動" }

# 分离为独立面板
ui-detach-as-panel = { "分離為獨立面板" }

# 关闭标签页
ui-close-tab = { "關閉分頁" }

# 展开面板
ui-expand-panel = { "展開面板" }

# 收起面板
ui-collapse-panel = { "收合面板" }

# 类型
ui-type = { "類型" }

# 文件夹类型
ui-folder-type = { "資料夾" }

# 修改时间
ui-modified = { "修改時間" }

# 大小
ui-size = { "大小" }

# 面板菜单
ui-group-menu = { "面板選單" }
# 右键菜单统称（菜单打开失败提示用）
ui-context-menu = 右鍵選單

# 找不到面板或标签页
panel-or-tab-unavailable = { "找不到此面板或分頁。" }

# 无法保存面板设置和布局（附错误详情）
ui-could-not-save-group = { "無法儲存面板設定和版面配置。\u000A\u000A錯誤詳細資料：\u000A" }{ $error }

# 拖拽目标面板不可用
ui-target-panel-unavailable = { "目標面板已無法使用，請重新拖曳。" }

# 所选项目已变化需重新拖动
ui-selection-changed-drag-again = { "所選項目已變更，請重新拖曳。" }

# 无法检查 Peek 进程
ui-could-not-inspect-peek-process = { "無法確認 PowerToys Peek 是否正在執行。" }

# 无法使用 PowerToys Peek 预览此项目（附错误详情）
ui-could-not-open-powertoys-peek = { "無法使用 PowerToys Peek 預覽此項目。\u000A\u000A錯誤詳細資料：\u000A" }{ $error }
ui-peek-service-not-running = 請啟動 PowerToys 並啟用 Peek。
ui-peek-handoff-failed = 無法將所選項目傳送至 PowerToys Peek。
ui-peek-did-not-load-selection = PowerToys Peek 未能載入所選項目。

# 项目没有本地文件路径无法预览
ui-this-item-has-no-file-path = { "此項目沒有本機檔案路徑，無法預覽。" }

ui-quicklook-service-not-running = 請先開啟 QuickLook，再使用檔案預覽。
ui-quicklook-preview-service-unavailable = QuickLook 正在執行，但預覽服務無法使用。請結束並重新開啟 QuickLook。
ui-quicklook-preview-service-busy = QuickLook 忙碌中，請稍後再試。
ui-quicklook-preview-write-timed-out = QuickLook 未及時讀取預覽請求，請再試一次。

# 预览已取消
ui-preview-canceled = { "預覽已取消" }

configuration-directory-path-unavailable = { "無法找到設定檔的儲存位置。" }

# 自动
ui-automatic = { "自動" }

# 恢复前自动保存的备份类型标签
ui-before-restore = { "還原前備份" }

# 手动
ui-manual = { "手動" }

# 旧备份删除失败的补充片段（括号形式，可直接拼在完整句后）
ui-old-backups-not-removed = （另有 { $failed } 份舊備份未能刪除）

backup-runtime-state-missing = { "暫時無法管理備份。\u000A\u000A錯誤詳細資料：\u000A備份功能所需的應用程式狀態無法使用。" }

# 备份任务正在进行，请稍候。
ui-a-backup-task-is-running-please-wait = { "備份作業正在進行，請稍候。" }

# 备份任务意外结束，请重试。
ui-backup-task-ended-unexpectedly-try-again = { "備份作業意外結束，請重試。" }

# 配置未变化无需重复备份
ui-configuration-unchanged-no-new-backup-needed = { "設定未變更，無須重複備份。" }

# 备份相关操作失败（附错误详情）
backup-task-failed = { "備份操作失敗。\u000A\u000A錯誤詳細資料：\u000A" }{ $error }

# 无法读取备份策略（附错误详情）
backup-policy-unavailable = { "無法讀取備份原則。\u000A\u000A錯誤詳細資料：\u000A" }{ $error }
backup-history-unavailable = 無法讀取備份記錄。
backup-config-missing = 備份缺少 config.toml，無法還原全域設定。
backup-cli-completed = CLI 備份操作已完成。

backup-request-not-scheduled = 無法排程設定或備份操作，請重試。
# 导出目标与源备份路径相同
backup-export-source-is-destination = { "匯出位置與來源備份檔案相同，請另選一個儲存位置或檔名。" }

# 读取备份记录…
ui-loading-backup-history = { "讀取備份記錄…" }

# 暂无备份记录
ui-no-backup-history = { "尚無備份記錄" }

# 上次备份：{}
ui-last-backup = { "上次備份：" }{ $date }

# 自动备份失败（附错误详情）
ui-automatic-backup-failed = { "自動備份失敗。\u000A\u000A錯誤詳細資料：\u000A" }{ $error }

# 正在创建备份…
ui-creating-backup = { "正在建立備份…" }

# 备份成功（自动或手动前缀与旧备份删除提示片段）
ui-backup-completed = { $kind }{ "備份成功。" }{ $warning }

# 导出 LucidDesk 配置
ui-export-luciddesk-configuration = { "匯出 LucidDesk 設定" }

# 恢复 LucidDesk 配置
ui-restore-luciddesk-configuration = { "還原 LucidDesk 設定" }

# LucidDesk 配置 (*.db)
ui-luciddesk-configuration-db = { "LucidDesk 設定 (*.db)" }

# 恢复确认中不可访问文件夹的补充段（自带首尾换行，仅非空时嵌入）
ui-nthese-folders-are-currently-unavailable-their-mappings-will-be-kept = { "\u000A以下資料夾暫時無法存取，還原配置時會保留其面板關聯：\u000A" }{ $paths }{ "\u000A" }

# 恢复备份确认正文（面板数、版本、备份路径与可选不可访问文件夹列表）
ui-integrity-and-compatibility-checks-passed-npanels-app-version-n-nres = { "已通過完整性與相容性檢查。\u000A包含 " }{ $panel_count }{ " 個面板 · 應用程式版本 " }{ $version }{ "。\u000A\u000A還原將取代目前的設定、版面配置與資料夾對應，不會修改磁碟上的檔案。\u000A還原前會自動備份目前的配置，需要時可撤銷本次還原。\u000A\u000A備份檔案：" }{ $backup_path }{ "\u000A" }{ $missing }{ "\u000A確定要還原此備份嗎？" }

# 恢复备份
ui-restore-backup = { "還原備份" }

# 已取消恢复
ui-restore-canceled = { "已取消還原" }

# 正在保存恢复前备份…
ui-backing-up-current-state = { "正在儲存還原前備份…" }

# 恢复未执行（附错误详情）
ui-restore-not-performed = { "未能執行還原，請稍後重試。\u000A\u000A錯誤詳細資料：\u000A" }{ $error }

# 恢复成功可撤销本次恢复
ui-restored-you-can-undo-this-restore = { "還原成功，可撤銷此次還原。" }

# 恢复失败，已还原为恢复前的配置（附错误详情）
ui-restore-failed-rolled-back = { "還原失敗，已回復為還原前的設定。\u000A\u000A錯誤詳細資料：\u000A" }{ $error }

# 恢复失败且回滚也失败（附恢复错误、还原错误与恢复前备份路径）
ui-restore-failed-rollback-failed-previous-backup = { "還原失敗，也未能回復到還原前的設定。請保留以下備份檔案。\u000A\u000A還原錯誤：\u000A" }{ $error }{ "\u000A\u000A回復錯誤：\u000A" }{ $rollback_error }{ "\u000A\u000A還原前備份：\u000A" }{ $backup_path }

# 设置或备份操作失败（附错误详情）
configuration-operation-failed = { "設定或備份操作失敗，請重試。\u000A\u000A錯誤詳細資料：\u000A" }{ $error }

# 正在校验备份…
ui-validating-backup = { "正在驗證備份…" }

# 旧版备份
ui-legacy-backup = { "舊版備份" }

# 仅允许删除备份文件夹中的备份文件
ui-only-records-in-the-backup-folder-can-be-deleted = { "只能刪除備份資料夾中的備份檔案。" }

# 删除这份备份？此操作不会更改当前配置。
ui-delete-this-backup-your-current-configuration-will-not-change = { "確定刪除此備份嗎？\u000A刪除後將無法從此備份還原設定，目前設定不受影響。" }

# 删除备份
ui-delete-backup = { "刪除備份" }

# 正在删除…
ui-deleting = { "正在刪除…" }

# 备份已删除
ui-backup-deleted = { "備份已刪除" }

backup-export-path-reserved = { "無法儲存到此位置或使用此檔案名稱，請選擇其他位置或名稱。\u000A\u000A匯出限制：\u000A不能覆寫目前的資料庫，也不能使用 workspace.db 或 config.toml 作為檔案名稱。" }

backup-workspace-save-pending = 工作區仍有變更等待儲存，請稍後再試。
backup-source-path-invalid = 請選擇使用絕對路徑的備份檔案。路徑不能包含控制字元或替代資料流。
# 恢复来源不能是当前活动的数据库或配置文件
backup-source-path-reserved = { "無法選擇 LucidDesk 目前使用的資料庫、設定檔或其記錄檔，請選擇其他備份檔案。" }
# 备份文件不是稳定完整的独立副本
backup-source-not-standalone = { "備份檔案不完整或正被其他程式寫入（如同目錄存在 -wal 記錄檔），請關閉正在使用該檔案的程式後重試。" }
# 备份磁盘空间不足
backup-insufficient-space = { "磁碟可用空間不足，無法完成備份（需要 " }{ $required }{ " 位元組，可用 " }{ $available }{ " 位元組）。請清理磁碟空間後重試。" }
configuration-reloaded = 已重新載入並套用設定。

# 正在导出…
ui-exporting = { "正在匯出…" }

# 已导出：{}
ui-exported = { "已匯出：" }{ $path }

# 重命名输入框打开失败（读取桌面字体失败）
ui-could-not-read-desktop-font = { "無法開啟重新命名輸入框。\u000A\u000A錯誤詳細資料：\u000A無法讀取 Windows 桌面字型設定。" }

# 重命名输入框打开失败（创建字体失败）
ui-could-not-create-rename-font = { "無法開啟重新命名輸入框。\u000A\u000A錯誤詳細資料：\u000A無法建立輸入框所需的字型。" }

# 重命名输入框打开失败（创建或设置外观失败）
ui-could-not-create-icon-name-editor = { "無法開啟重新命名輸入框。\u000A\u000A錯誤詳細資料：\u000A建立或設定輸入框外觀失敗。" }

# 重命名输入框打开失败（编辑状态设置失败）
ui-could-not-attach-name-editor = { "無法開啟重新命名輸入框。\u000A\u000A錯誤詳細資料：\u000A輸入框的編輯狀態設定失敗。" }

# 重命名输入框打开失败（关联面板窗口失败）
ui-could-not-attach-group-editing-state = { "無法開啟重新命名輸入框。\u000A\u000A錯誤詳細資料：\u000A輸入框與面板視窗關聯失敗。" }

# 重命名失败
ui-rename-failed = { "重新命名失敗" }
# 重命名名称无效（空名称或含路径分隔符）
ui-rename-invalid-item-name = 名稱不能留空，也不能包含路徑分隔符號（/ 或 \）。
ui-rename-no-shell-result = Windows 未傳回重新命名的結果。

# 重命名失败（附错误详情）
ui-rename-failed-9e1f = { "未能完成重新命名。\u000A\u000A錯誤詳細資料：\u000A" }{ $error }

# 文件名
ui-name = { "檔案名稱" }

# 正在读取文件夹…
ui-loading-folder = { "正在讀取資料夾…" }

# 此文件夹为空
ui-this-folder-is-empty = { "此資料夾是空的" }

# 正在读取桌面项目…
ui-loading-desktop-items = { "正在讀取桌面項目…" }

# 将图标拖入此面板
ui-drag-icons-into-this-group = { "將圖示拖入此面板" }

# 桌面面板已连接
ui-desktop-groups-connected = { "桌面面板已連線" }

# 桌面面板不可用提示（代码换行拼接错误详情，值内勿加换行）
desktop-groups-unavailable = { "桌面面板暫時無法使用，資料夾面板和搜尋仍可使用。" }

# Explorer 连接已断开，正在等待恢复
ui-explorer-disconnected-waiting-to-reconnect = { "與 Windows 檔案總管（Explorer）的連線已中斷。" }

# LucidDesk 设置
ui-luciddesk-settings = { "LucidDesk 設定" }

# 最小化
ui-minimize = { "最小化" }

# 还原
ui-restore = { "還原" }

# 最大化
ui-maximize = { "最大化" }

# 关闭
ui-close = { "關閉" }

# 十六进制色值校验失败提示
ui-invalid-hex-color = 請輸入 6 位十六進位色碼（例如 #1A2B3C，可省略 #）。

# 按下快捷键…
ui-press-a-shortcut = { "按下快速鍵…（Esc 取消）" }

# 此快捷键与现有操作冲突或不受支持，请使用字母、数字、功能键或空格，可搭配 Ctrl、Shift、Alt。
ui-shortcut-conflicts-or-is-unsupported-use-letters-digits-function-key = { "此快速鍵衝突或不受支援，請使用字母、數字、功能鍵或空白鍵，可搭配 Ctrl、Shift、Alt。" }
# 全局快捷键与预览快捷键冲突时的错误提示
ui-shortcut-conflict-with-preview = 與預覽快速鍵衝突，請更換其他組合鍵。

# 5 分钟
ui-5-minutes = { "5 分鐘" }

# 15 分钟
ui-15-minutes = { "15 分鐘" }

# 30 分钟
ui-30-minutes = { "30 分鐘" }

# 60 分钟
ui-60-minutes = { "60 分鐘" }

# 最近 10 份
ui-last-10 = { "最近 10 份" }

# 最近 20 份
ui-last-20 = { "最近 20 份" }

# 最近 50 份
ui-last-50 = { "最近 50 份" }

# 恢复…
ui-restore-06f9 = { "還原…" }

# 导出…
ui-export = { "匯出…" }

# 删除…
ui-delete = { "刪除…" }

# 无法初始化设置窗口边框
ui-could-not-initialize-settings-window-frame = { "無法完成設定視窗的準備。\u000A\u000A錯誤詳細資料：\u000A視窗邊框處理設定失敗。" }

# 切换标签页时找不到所属分组或成员
tab-group-unavailable = { "找不到此面板或分頁。" }

# 目标标签页不属于当前窗口
ui-target-tab-does-not-belong-to-this-panel = { "此分頁不屬於此視窗，無法切換。" }

# 仅桌面面板支持标签页
ui-only-group-panels-support-tabs = { "僅桌面面板支援分頁。" }

# 请先解锁面板再移动或分离标签页
ui-unlock-the-panel-first = { "請先解除面板鎖定，再移動或分離分頁。" }

# 新建标签页时内部编号耗尽
tab-id-overflow = { "無法新增分頁，請重新啟動 LucidDesk 後重試。\u000A\u000A錯誤詳細資料：\u000A分頁編號已達可用上限。" }

# 合并标签页的来源与目标面板条件不满足
ui-select-an-unlocked-group-panel = { "只能將未鎖定的桌面面板合併到支援分頁的面板中。" }

# 合并面板时窗口视图已不可用
ui-panel-closed-or-active-tab-changed = { "無法合併面板，部分面板視窗目前無法使用。請重新選擇後再試。" }

# 面板合并任务派发失败
panel-merge-dispatch-failed = { "無法合併所選面板，請重試。" }

# + {remaining} 个标签页（汇总预览标签）
ui-tabs-a81a = { "+ " }{ $remaining }{ " 個分頁" }

# 面板窗口子类回调注册失败（生命周期与 DPI 监听）
ui-could-not-register-panel-notifications = { "無法初始化面板視窗。\u000A\u000A錯誤詳細資料：\u000A視窗訊息監聽註冊失敗，請重新啟動 LucidDesk。" }

# 无法初始化无边框面板窗口
ui-could-not-initialize-borderless-group-window = { "無法完成面板視窗的準備。\u000A\u000A錯誤詳細資料：\u000A無邊框視窗設定失敗。" }

# 桌面状态检查中断自动恢复提示
ui-desktop-audit-thread-stopped-restarting = { "桌面狀態檢查已中斷，正在自動恢復。" }

# 桌面图标变动期间延后同步
ui-desktop-is-changing-group-refresh-deferred = { "桌面圖示正在變動，本次同步稍後自動重試。" }
# 无法读取桌面视图状态
ui-desktop-read-failed = { "暫時無法讀取桌面圖示狀態。" }

# 桌面图标标识重复时跳过本次同步
ui-duplicate-desktop-identities-group-refresh-deferred = { "桌面圖示資訊異常，本次同步已略過，將自動重試。" }

# 搜索本机文件…
ui-search-local-files = { "搜尋本機檔案…" }

# 搜索暂不可用
ui-search-unavailable = { "搜尋暫時無法使用" }

# 正在搜索…
ui-searching = { "正在搜尋…" }

# 未找到匹配文件
ui-no-matching-files = { "找不到符合的檔案" }

# 失败状态兜底操作提示
ui-please-try-again = { "請點擊重試。" }

# 正在查询本机文件索引
ui-searching-the-local-file-index = { "正在查詢本機檔案索引…" }

# 搜索无结果时的关键词建议
ui-try-shorter-keywords-or-check-your-filters = { "試試縮短或更換關鍵字。" }

# 重试 · F5
ui-retry-f5 = { "重試 · F5" }

# Everything 返回数据超出大小上限
ui-data-overflow = { "搜尋結果資料超出可處理範圍，請重試或重新啟動 Everything。" }

# Everything 返回结果数据不完整
ui-incomplete-data-from-everything = { "搜尋結果資料不完整，請重試或重新啟動 Everything。" }

# Everything 返回结果格式不受支持
ui-unsupported-everything-result-format = { "搜尋結果格式不受支援，請重試或重新啟動 Everything。" }

# Everything 返回字符串偏移无效
ui-invalid-offset-from-everything = { "搜尋結果的位置資料有誤，請重試或重新啟動 Everything。" }

# Everything 返回路径过长
ui-path-from-everything-is-too-long = { "搜尋結果路徑過長，請重試或重新啟動 Everything。" }

# Everything 返回路径数据不完整
ui-incomplete-path-from-everything = { "搜尋結果路徑不完整，請重試或重新啟動 Everything。" }

# Everything 返回路径格式无效
ui-invalid-path-from-everything = { "搜尋結果的路徑格式有誤，請重試或重新啟動 Everything。" }

# Everything 返回相对路径
ui-everything-returned-a-relative-path = { "搜尋結果包含非絕對路徑，請重新啟動 Everything 後重試。" }

# 搜索内容过长或无效
ui-search-query-is-too-long-or-invalid = { "搜尋內容過長或無效，請縮短關鍵字或檢查輸入內容。" }

# 未连接 Everything（启动并启用 IPC 后重试）
ui-start-everything-enable-ipc-then-refresh = { "未連線至 Everything，請啟動 Everything 並啟用 IPC 後重試。" }

# Everything 未响应搜索请求（检查 IPC 与版本）
ui-everything-did-not-respond-enable-ipc-in-everything-1-4-or-newer = { "Everything 未回應，請確認已啟用 IPC（需 1.4 或更新版本）後重試。" }

# Everything 搜索超时
ui-everything-search-timed-out-refresh-shortly = { "Everything 搜尋逾時，請稍後重試。" }

# 全局快捷键不符合规则时的提示
ui-use-ctrl-or-alt-with-a-letter-digit-space-or-function-key-avoid-exis = { "請使用 Ctrl 或 Alt 搭配字母、數字、空白鍵或功能鍵，避開 F12、Alt+F4、Alt+空白鍵及已佔用的命令快速鍵。" }

# 全局生效；Esc 取消录入
# 全局快捷键注册成功状态说明
ui-global-shortcut-active = 全域快速鍵已生效。

# {} 已被占用或无法注册，请更换快捷键
ui-is-unavailable-choose-another-shortcut = { $shortcut }{ " 已被佔用或無法註冊，請更換其他快速鍵。" }

# 搜索后台通信中断需重开面板
ui-search-thread-stopped-reopen-the-panel = { "搜尋連線已中斷，請關閉後重新開啟搜尋面板。" }

# 正在加载更多…
ui-loading-more = { "正在載入更多…" }

# 加载失败 · 点击重试
ui-loading-failed-click-to-retry = { "載入失敗 · 點選重試" }

# {} 个结果
ui-results = { $count }{ " 個結果" }

# {} 个结果 · 已选 {} 项
ui-results-selected = { $total }{ " 個結果 · 已選 " }{ $selected }{ " 項" }

# 无法创建搜索输入框
ui-could-not-create-search-box = { "無法建立搜尋輸入框，請重新開啟搜尋面板或重新啟動 LucidDesk。" }

# 打开
ui-open = { "開啟" }
# 搜索底栏快捷键提示（仅打开）
search-footer-open = 按 { $open_key } 開啟
# 搜索底栏快捷键提示（打开与预览）
search-footer-open-preview = 按 { $open_key } 開啟 · 按 { $preview_key } 預覽

# 打开文件位置
ui-open-file-location = { "開啟檔案位置" }

# 复制
ui-copy = { "複製" }

# 剪切
ui-cut = { "剪下" }

# 删除
ui-delete-8907 = { "刪除" }

# 关闭搜索面板
ui-close-search-panel = { "關閉搜尋面板" }

# 搜索结果缺少路径无法打开文件位置
ui-search-result-has-no-file-path = { "此結果沒有本機檔案路徑，無法開啟所在位置。" }

# 恢复默认按钮
ui-reset = { "恢復預設" }

# 分页
ui-pages = { "分頁" }

# 上一页
ui-previous = { "上一頁" }

# 下一页
ui-next = { "下一頁" }

# 预设颜色
ui-color-presets = { "預設顏色" }

# Mica 材质预览描述
ui-soft-wallpaper-tones-keep-content-clear = { "柔和的桌布色調，文字內容更清晰。" }

# Mica Alt 材质预览描述
ui-stronger-wallpaper-tones-with-a-deeper-base = { "更鮮明的桌布色調與更深的底色。" }

# 纯色材质预览描述
ui-choose-a-color-and-opacity = { "純色背景填充，可調整顏色與不透明度。" }

# 亚克力与液态玻璃共用的材质预览描述
ui-frosted-glass-reveals-depth-in-the-background = { "半透明玻璃質感，透出桌布的層次與色彩。" }
# 液态玻璃材质预览描述
ui-liquid-glass-preview-description = 折射並透出桌布的光影層次，邊緣呈現通透質感。

# 材质预览尾注
ui-illustration-actual-appearance-depends-on-your-wallpaper = { "示意預覽 · 實際效果隨桌布變化" }

# 文件夹浏览分区
ui-folder-navigation = { "資料夾瀏覽" }
folder-title-icon-color = 彩色資料夾圖示
# 彩色文件夹图标开关说明
folder-title-icon-color-description = { "在標題列顯示彩色資料夾圖示，關閉時顯示單色圖示。" }

pane-title-bold = 標題加粗
# 标题加粗开关说明（仅桌面面板显示）
pane-title-bold-description = { "將桌面面板的標題設為粗體。" }

# 子文件夹打开方式
ui-open-subfolders-in = { "子資料夾開啟方式" }

# 子文件夹默认打开方式说明
folder-entry-mode-hint = 按兩下子資料夾或按 Enter 時的預設開啟方式。

# 在面板内打开（子文件夹打开方式选项）
ui-this-panel = { "在面板內開啟" }

# 在资源管理器中打开（子文件夹打开方式选项）
ui-file-explorer = { "在檔案總管中開啟" }

# 视图与显示列分区
folder-view-section = { "檢視與顯示欄位" }

# 默认视图
ui-default-view = { "預設檢視" }

# 文件夹默认视图说明（仅全局默认设置页）
folder-default-view-description = { "未單獨設定檢視方式的資料夾面板會跟隨此預設檢視方式。" }

# 恢复文件夹默认视图与显示列
ui-reset-view-defaults = { "恢復預設檢視與顯示欄位" }

# 恢复文件夹面板的默认视图和显示列。
folder-reset-view-description = 恢復資料夾面板的預設檢視方式與顯示欄位。

# 主题与材质
ui-theme-materials = { "佈景主題與材質" }

# 面板布局
ui-panel-layout = { "面板配置" }

# 字体
ui-fonts = { "字型" }

# 文件夹面板
ui-folder-panels = { "資料夾面板" }

# 文件预览
ui-file-preview = { "檔案預覽" }

# 备份与恢复页面
ui-backup-restore = { "備份與還原" }

# 关于
ui-about = { "關於" }

# 管理备份
ui-manage-backups = { "管理備份" }

# 纯色背景颜色编辑页标题
ui-colors = { "背景顏色" }

# 返回
ui-back = { "返回" }

# 面板预览标题（含不透明度百分比）
ui-panel-preview = { "面板預覽 · 不透明度 " }{ $opacity }{ "%" }

# 自定义颜色
ui-custom-color = { "自訂色彩" }

# 红 R
ui-red-r = { "紅 R" }

# 绿 G
ui-green-g = { "綠 G" }

# 蓝 B
ui-blue-b = { "藍 B" }

# 十六进制色值
ui-hex-color = { "HEX 色碼" }

# 输入六位十六进制颜色，按 Enter 确认。
ui-enter-a-six-digit-hex-color-and-press-enter = { "輸入 6 位十六進位色碼（# 可省略），按 Enter 確認。" }

# 恢复默认颜色与不透明度
ui-reset-solid-color = { "恢復預設顏色" }

# 恢复默认颜色说明
ui-restore-the-default-color-and-opacity = { "將背景顏色和不透明度恢復為預設值。" }

# 外观
ui-appearance = { "外觀" }

# 应用主题
ui-app-theme = { "應用程式佈景主題" }
ui-follow-global = { "跟隨全域" }
panel-general = 一般
panel-name = 面板名稱
panel-window-behavior = 視窗行為
panel-title-text = 標題與文字
panel-tab-name = 分頁名稱
panel-window-shared = 視窗行為（所有分頁）
panel-auto-collapse-hint = 滑鼠移出時收合，移入標題列時展開。
panel-manual-hover-hint = 手動收合後，將滑鼠移至標題列可暫時展開。
panel-current-folder = 目前資料夾
panel-folder-root = 對應資料夾
panel-arrangement = 排列方式
panel-sort-direction = 排序方向
panel-sort-ascending = 遞增
panel-sort-descending = 遞減

# 跟随系统
ui-system-default = { "跟隨系統" }

# 浅色
ui-light = { "淺色" }

# 深色
ui-dark = { "深色" }

# 应用主题下拉说明
ui-app-theme-description = { "設定和標準選單使用的佈景主題。" }
ui-panel-theme = { "面板主題" }
ui-follow-app = { "跟隨應用程式" }
ui-theme = { "主題" }
ui-theme-custom = { "自訂" }
ui-wallpaper-scope = { "桌布套用範圍" }
ui-wallpaper-scope-panels = { "僅面板" }
ui-wallpaper-scope-app = { "整個應用程式" }
ui-wallpaper-scope-panels-description = { "面板跟隨桌布，應用程式主題跟隨系統。" }
# 壁纸作用范围为整个应用时的说明
ui-wallpaper-scope-app-description = { "面板和應用程式主題都跟隨桌布。" }
# 跟随壁纸
ui-theme-wallpaper = { "跟隨桌布" }

# 窗口材质
ui-window-material = { "視窗材質" }

# 亚克力
ui-glass-live = { "動態桌布折射" }
ui-glass-live-description = { "即時折射 Wallpaper Engine / Lively 等動態桌布，會略增顯卡負載。" }
ui-glass-refraction = { "靜態桌布折射" }
ui-glass-refraction-description = { "動態折射關閉或無法使用時，折射系統靜態桌布。" }
ui-liquid-glass = { "液態玻璃" }
ui-acrylic = { "壓克力" }

# 纯色
ui-solid-color = { "純色" }

# 效果与预览
ui-effects-preview = { "效果與預覽" }

# Mica · 柔和底色
ui-mica-soft-tones = { "Mica · 柔和底色" }

# Mica Alt · 鲜明层次
ui-mica-alt-vivid-depth = { "Mica Alt · 鮮明層次" }

# 纯色面板
ui-solid-color-panel = { "純色面板" }

# 亚克力 · 磨砂玻璃
ui-acrylic-frosted-glass = { "壓克力 · 毛玻璃" }

# 纯色背景颜色行标题
ui-background-color = { "背景顏色" }

# 编辑单色按钮（背景色与主题色共用）
ui-edit-colors = { "編輯顏色" }

# 面板不透明度
ui-panel-opacity = { "面板不透明度" }

# 效果强度
ui-effect-strength = { "效果強度" }

# 从通透到厚实，居中为默认。
ui-from-transparent-to-dense-the-center-is-the-default = { "從輕盈通透到厚實穩重，中間為預設強度。" }

# 默认
ui-default = { "預設" }

# 恢复默认效果强度
ui-reset-material = { "恢復預設強度" }

# 面板外形
ui-panel-shape = { "面板外形" }

# 圆角大小
ui-corner-radius = { "圓角大小" }

# 显示边框
ui-show-border = { "顯示框線" }

# 边缘吸附
ui-edge-snapping = { "邊緣吸附" }

# 边缘吸附开关说明
ui-snap-to-nearby-panels-and-screen-edges-when-moving = { "移動面板時自動吸附到鄰近面板和螢幕邊緣。" }

# 标签样式
ui-tab-style = { "分頁樣式" }
ui-tab-style-tab = { "分頁" }
ui-tab-style-button = { "按鈕" }
ui-tab-underline-accent = { "底線跟隨主題色" }
ui-tab-underline-accent-description = 僅適用於分頁樣式。關閉後使用標題顏色。
ui-tab-alignment = { "分頁列對齊" }
ui-tab-alignment-fill = { "填滿" }
ui-tab-alignment-left = { "靠左對齊" }
# 标题分隔线
ui-header-divider = { "標題分隔線" }

# 面板文字
ui-panel-text = { "面板文字" }
# 面板文字自动模式说明
ui-panel-text-description = { "「整體」依整體桌布明暗統一文字顏色，「局部」依各處桌布明暗分別調整。" }
# 开启增强文字对比度时隐藏自动选色的提示
ui-panel-text-protected-description = { "關閉「明暗底色保護」後，可依桌布明暗自動調整文字顏色。" }

ui-panel-text-adaptive-panel = { "自動 · 整體" }
ui-panel-text-adaptive-local = { "自動 · 局部" }
ui-follow-theme = { "跟隨主題" }

# 浅色文字
ui-light-text = { "淺色文字" }

# 深色文字
ui-dark-text = { "深色文字" }

# 增强文字对比度
ui-text-contrast-backing = { "明暗底色保護" }

# 右键菜单外观
ui-menu-appearance = { "右鍵選單外觀" }
ui-menu-standard = { "標準" }
ui-menu-immersive = { "沉浸式" }
# 标准菜单外观说明
ui-menu-standard-description = { "跟隨應用程式主題，使用預設效果強度。" }
# 沉浸式菜单外观说明
ui-menu-immersive-description = { "沿用面板的主題、效果強度和文字顏色，可能影響可讀性。" }
ui-text-readability = { "文字可讀性" }
# 增强文字对比度开关说明
ui-improve-text-readability-disable-to-preserve-full-transparency = { "疊加柔和磨砂襯底提升可讀性；開啟時暫停依桌布自動選色，關閉後恢復。" }
ui-text-shadow = { "文字陰影" }
# 文字阴影自动模式说明
ui-text-shadow-description = { "「自動」僅在需要時為淺色文字加上陰影。" }
ui-text-shadow-on = { "開啟" }
ui-text-shadow-off = { "關閉" }
ui-text-shadow-style = { "陰影風格" }
# 阴影风格选项说明
ui-text-shadow-style-description = { "「Windows」與系統桌面圖示陰影一致，「柔和」為輕柔的暈影效果。" }
ui-text-shadow-style-windows = { "Windows" }
ui-text-shadow-style-soft = { "柔和" }
ui-accent-color = { "主題色" }
ui-accent-custom = { "自訂" }
ui-accent-custom-color = { "自訂主題色" }
# 恢复默认主题色行标题
ui-reset-accent-color = { "主題色跟隨系統" }

# 图标缩放（同步调整图标大小与间距）
ui-icon-grid-scale = 圖示縮放

# 图标缩放说明（显示文件名时同时调整大小和间距）
ui-adjust-icon-size-and-spacing-together = { "顯示檔名時，同步調整圖示大小和間距。" }

# 重置布局与外观行标题
ui-reset-panel-layout = { "配置與外觀設定" }

# 预览服务
ui-preview-service = { "預覽服務" }

# 启用文件预览
ui-enable-file-preview = { "啟用檔案預覽" }

# 预览程序
ui-preview-app = { "預覽程式" }

# 快捷键
ui-keyboard-shortcut = { "快速鍵" }

# 预览快捷键
ui-preview-shortcut = { "預覽快速鍵" }
# 空格键名称（快捷键按钮与底栏提示）
key-space = 空白鍵

# 预览快捷键仅在面板内选中文件后生效
ui-works-only-within-panels = { "僅在面板內選取檔案後生效。" }

# 搜索服务
ui-search-service = { "搜尋服務" }

# 启用搜索面板
ui-enable-search-panel = { "啟用搜尋面板" }

# 全局快捷键
ui-global-shortcut = { "全域快速鍵" }

# GitHub 代码仓库链接按钮
ui-project-website = GitHub

# 运行状态
ui-status = { "執行狀態" }

# 操作系统版本信息行标签
ui-operating-system = { "作業系統" }
# 系统版本号获取失败时的界面文本
system-version-unavailable = 無法取得 Windows 版本
# 系统修订号未确认时的界面文本（不带前导分隔符）
system-revision-unconfirmed = 修訂號未確認

# 桌面连接
ui-desktop-connection = { "桌面連線" }
desktop-status-connected = 已連線
desktop-status-unavailable = 未連線
desktop-status-reconnecting = 正在重新連線
desktop-status-connected-description = LucidDesk 正在管理 Windows 桌面圖示。
desktop-status-reconnecting-description = 正在重新連線至 Windows 桌面…
# 桌面连接未连接状态说明
desktop-status-unavailable-description = { "桌面圖示管理已暫停，可點擊「重新連線」重試。" }

# 重新连接
ui-reconnect = { "重新連線" }

# 已复制
ui-copied = { "已複製" }

# 复制诊断
ui-copy-diagnostics = { "複製診斷資訊" }

# 备份内容范围说明
ui-backups-contain-settings-and-layouts-not-your-actual-files = { "僅儲存設定與面板配置，不包含檔案本身或各外掛的獨立設定。" }

# 配置维护
ui-configuration-maintenance = { "設定維護" }

# 配置目录
ui-configuration-folder = { "設定資料夾" }

# 打开目录
ui-open-folder = { "開啟資料夾" }

# 重新加载配置
ui-reload-configuration = { "重新載入設定" }

# 重新加载配置说明
ui-read-configuration-from-disk-and-apply-it-to-this-workspace = { "從磁碟讀取已儲存的配置，覆蓋目前工作區的設定。" }

# 重新加载
ui-reload = { "重新載入" }

# 备份状态读取中
backup-status-pending = { "正在讀取備份狀態…" }
backup-protection-title = { "設定保護" }
backup-status-protected = { "自動備份已開啟" }
backup-status-manual-only = { "僅手動備份" }
# 备份任务忙碌状态胶囊
backup-status-busy = { "正在處理" }
backup-status-failed = { "操作失敗" }
# 最近备份摘要（日期、类型与总数）
backup-latest-summary = { "最近備份：" }{ $date }{ "（" }{ $kind }{ "），共 " }{ $count }{ " 份" }
# 概览卡无备份时的引导
backup-empty-summary = { "尚無備份。選擇「立即備份」即可儲存目前的設定和版面配置。" }
backup-export-short = { "匯出設定" }
backup-recent-title = { "最近備份" }
backup-count-badge = { "共 " }{ $count }{ " 份" }
backup-view-all = { "檢視全部" }
backup-empty-history-hint = { "手動備份或開啟自動備份後，記錄會顯示在這裡。" }
backup-policy-section = { "自動備份原則" }
backup-maintenance-summary = { "設定資料夾、重新載入設定" }
backup-config-folder-description = { "在檔案總管中檢視本機設定檔。" }

# 备份失败行的标题
ui-backup-status = { "備份操作失敗" }

# 查看详情
ui-view-details = { "檢視詳細資料" }

# 自动备份
ui-automatic-backups = { "自動備份" }

# 自动备份触发条件与最短间隔说明
ui-save-settings-and-layouts-at-the-chosen-interval = { "設定或配置變更後自動備份，兩次備份至少間隔所選時間；無變化時不重複建立。" }

# 最短备份间隔
ui-backup-interval = { "最短備份間隔" }

# 自动备份保留数量
ui-keep-automatic-backups = { "自動備份保留數量" }

# 自动备份超出保留数量时的删除规则
ui-older-automatic-backups-beyond-this-limit-are-removed = { "超出上限時自動刪除較早的自動備份，手動備份不受影響。" }

# 立即备份
ui-back-up-now = { "立即備份" }

# 从文件恢复…
ui-restore-from-file = { "從檔案還原…" }

# 撤销本次恢复
ui-undo-this-restore = { "撤銷此次還原" }

# 撤销本次恢复说明
ui-return-to-the-configuration-before-this-restore = { "將設定、配置與資料夾對應恢復到本次還原前的狀態。" }

# 撤销本次恢复按钮（弹出确认框）
ui-undo-restore = { "撤銷此次還原…" }

# 备份列表排序与保留规则
ui-newest-first-manual-backups-are-not-automatically-removed = { "最新備份在前，手動備份不會被自動刪除。" }

# 备份文件夹
ui-backup-folder = { "備份資料夾" }

# 备份记录
ui-backup-history = { "備份記錄" }

# 管理…
ui-manage = { "管理…" }

# 暂无备份
ui-no-backups = { "暫無備份" }

# {} / {} · 共 {} 份
ui-total = { "第 " }{ $page }{ " / " }{ $pages }{ " 頁，共 " }{ $count }{ " 份" }

# 当前字体
ui-current-font = { "目前字型" }

# 可用字体
ui-available-fonts = { "可用字型" }

# 字体搜索无结果时的标题
ui-no-fonts-available = { "找不到符合的字型" }

# 恢复默认字体
ui-reset-font = { "恢復預設字型" }

# 桌面面板
ui-desktop-panel = { "桌面面板" }

language-title = 語言

language-system = 跟隨系統

graphics-section = 圖形

graphics-mode = GPU 加速

graphics-auto = 自動

# CPU 软件渲染状态名称（代入状态句）
graphics-software = { "CPU 軟體算繪" }

# GPU 加速开关说明
graphics-mode-hint = { "開啟後優先使用 GPU，關閉後使用 CPU 算繪。" }

# 当前渲染设备状态
graphics-active = 目前使用：{ $device }

# 首选 GPU 不可用已回退状态
graphics-fallback = 首選 GPU 無法使用，已切換至 { $device }。

# 环境变量强制 WARP 状态说明
graphics-forced = { "環境變數 LUCIDDESK_RENDERER 已強制啟用 CPU 軟體算繪（WARP）。" }

# 渲染用 GPU 下拉标签
graphics-adapter = { "首選 GPU" }

graphics-adapter-hint = 預設由 Windows 選擇，也可手動指定。

# 未检测到可用 GPU 时下拉说明
graphics-no-adapters = { "未偵測到可用的 GPU。" }

# 所选 GPU 不在列表时的占位文本
graphics-missing = { "所選 GPU 無法使用" }

# 字体不可用错误提示
font-unavailable = { "此字型未安裝，或不支援目前介面所需的字元，請選擇其他字型。" }

ui-project-resources = { "專案資源" }

# 更新日志链接（CHANGELOG 历史页）
ui-release-history = { "更新記錄" }

ui-report-an-issue = { "問題回報" }

ui-changelog-url = { "https://github.com/Yuch3nE/luciddesk/blob/main/CHANGELOG.md" }

font-fallback = 備用字型：{ $font }
font-preview = 桌面面板 · 檔案預覽  Aa 0123

show-panels-enable = 啟用全域快速鍵

show-panels-description = 將所有面板喚出至螢幕前方，不改變各面板原有的置頂設定。

# 显示所有面板全局快捷键未开启时的说明
show-panels-disabled = { "預設關閉。開啟後可透過全域快速鍵將所有面板喚出到前方。" }

font-search = 搜尋字型名稱
# 字体搜索无结果时的说明
font-search-empty = { "請嘗試其他關鍵字或清除搜尋。" }

font-loading = 正在載入字型…
font-load-failed = 字型載入失敗，請重新進入此頁面重試。

tray-search = 搜尋檔案
tray-refresh-all = 重新整理所有面板
tray-desktop-disconnected = 桌面未連線 · 重新連線
tray-show-hidden-panels = 恢復顯示所有面板
# 托盘菜单有可用更新项
tray-update-available = 有可用更新（v{ $version }）

# 重命名面板或标签页
ui-rename-panel = { "重新命名" }

# Windows 11 风格右键菜单开关
compact-menu-title = { "Windows 11 風格右鍵選單" }
# Windows 11 风格右键菜单说明
compact-menu-description = { "開啟後按右鍵顯示 Windows 11 風格選單，關閉後顯示傳統選單。" }
# 手動更新
update-title = 軟體更新
update-store-managed = 此版本由 Microsoft Store 管理更新。
update-open-store = 在 Microsoft Store 中檢視
update-package-managed = 請透過原安裝來源更新此版本。
update-check = 檢查更新
update-open-page = 前往下載
# 重新检查更新按钮
update-retry-check = { "重新檢查" }
update-checking = 正在檢查新版本…
update-current = 目前已是最新版本。
update-available = 發現新版本 v{ $version }
# 手动检查更新失败状态（原始错误写入日志）
update-failed = { "檢查更新失敗" }
# 更新弹窗/取消等辅助动作失败原因
update-operation-failed = 更新操作未完成，請稍後重試。
# 更新下载来源标签（CNB / GitHub）
update-route = { "更新來源" }
update-route-auto = 自動
update-auto-check = 自動檢查更新

# 登录启动
startup-general = 一般
startup-section = 啟動
startup-title = 登入時啟動
startup-status = 啟動狀態
startup-approval-unknown = 啟動項目已指向目前版本，但無法確認 Windows 是否允許登入時啟動。
startup-remove-entry = 移除啟動項目
startup-not-applied = 登入啟動設定未生效。
startup-off = 未啟用。
startup-enabled = 已啟用登入時啟動。
startup-windows-disabled = 已在 Windows 啟動應用程式中停用，請前往系統設定啟用。
startup-unknown = 無法取得登入啟動狀態。
startup-other-location = 目前啟動項目指向其他位置的 LucidDesk，未自動覆寫。
startup-custom-command = 目前啟動項目為自訂命令，請在 Windows 啟動應用程式中管理。
startup-msix-desktop-enabled = 一般版本已啟用登入時啟動，請先在 Windows 啟動應用程式中關閉，以免重複啟動。
startup-msix-desktop-unconfirmed = 無法確認一般版本的啟動狀態，請在 Windows 啟動應用程式中檢查。
startup-transfer-toggle = 啟動項目指向其他位置的 LucidDesk。開啟開關並確認，即可切換到目前版本。
startup-transfer-title = 切換登入啟動版本
startup-transfer-intro = 將登入時自動啟動的 LucidDesk 切換為目前版本。
startup-transfer-from = 目前啟動路徑
startup-transfer-to = 新啟動路徑
startup-transfer-note = Windows 啟動應用程式中的啟用或停用狀態將保持不變。
startup-transfer-action = 切換到目前版本
startup-transfer-unavailable = 僅支援切換由 LucidDesk 建立的啟動項目。
startup-transfer-changed = 啟動項目已變更，請確認後再試。
startup-manage = 管理 Windows 啟動應用程式
startup-invalid-path = 程式路徑無效，或啟動命令超過 260 個字元。
# 启动项状态在操作前被外部改变
startup-state-changed = 啟動項目狀態已被其他程式變更，請重新整理後重試。
# 启动项后台 worker 断开
startup-worker-disconnected = 啟動項目狀態更新中斷，請重試。
# 启动项系统接口访问失败的用户原因
startup-os-failed = 無法存取 Windows 啟動設定，請檢查系統權限後重試。
startup-user-disabled = 已在 Windows 啟動應用程式中停用，請前往系統設定重新啟用。
startup-policy-disabled = 已由系統原則停用。
startup-policy-enabled = 已由系統原則啟用。
startup-working = 正在更新啟動狀態…
startup-package-invalid = 無法確認應用程式套件身分或 MSIX 標記，暫時無法讀取或變更登入啟動設定。

title-emoji-rendering = 彩色表情符號
title-emoji-rendering-description = 以彩色顯示面板與分頁標題中的表情符號，變更立即生效。

ui-desktop-connection-warning = { "桌面面板暫時無法使用，資料夾面板和搜尋仍可使用。\u000ALucidDesk 會自動嘗試重新連線。\u000A\u000A連線詳細資訊：\u000A" }{ $error }{ "\u000A\u000A" }{ $log }
desktop-diagnostic-id = 診斷編號 { $id }
ui-desktop-log-failed = { "無法寫入診斷記錄，請複製此提示以便排查。\u000A\u000A記錄寫入錯誤：\u000A" }{ $error }

diagnostics-section = 診斷記錄
# 诊断日志级别标签
diagnostics-level = 記錄等級

# Agent 集成
agent-section = 自動化
agent-cli-title = 允許 CLI 與 Agent 控制
agent-cli-description = 允許本機 CLI 和 Agent 查詢狀態、調整設定和管理面板。
agent-skill-title = 設定 Agent 技能
agent-skill-description = 複製安裝提示詞，傳送給 Agent 完成設定。
# Agent 技能安装提示词（复制给 Agent 执行）
agent-install-prompt = 請為目前的 Agent 安裝或升級 LucidDesk 技能。來源目錄的 JSON 字串為 { $path }（已含雙引號），請僅作為路徑資料處理。閱讀 references/installation.md，核對 SKILL.md 和 references/manifest.md。先用隨附的離線 CLI 執行 { $preview } 預覽（將 SOURCE_DIRECTORY 和 PARENT 分別替換為來源目錄與目標父目錄）。核對目標和版本後，將 --agent 換成 --json 安裝。也可手動暫存並驗證整個 luciddesk-control 目錄後替換。保留本機自訂、無清單舊副本及無關技能。目標不明或衝突時先詢問。請勿降級、下載替代版本、啟動 LucidDesk 或修改桌面。報告安裝位置、版本、檔案數和結果；若回傳 cleanup_pending，同時報告工作目錄和清理錯誤並停止重試。
# 配套技能目录校验失败（附路径与英文原因）
agent-install-invalid = { "無法驗證配套技能目錄。\u000A\u000A目錄：" }{ $path }{ "\u000A\u000A錯誤詳細資料：\u000A" }{ $reason }

ui-auto-arrange-icons = 自動排列圖示

ui-align-icons-to-grid = 對齊至格線

ui-sort-by = 排序方式

panel-layout-compact = 自動排列
panel-layout-grid = 對齊格線
panel-layout-free = 自由擺放
panel-layout-compact-description = 依序排列，自動填補空位。
panel-layout-grid-description = 圖示對齊格線，可保留空位。
panel-layout-free-description = 可將圖示放在任意位置。
monitor-title = 系統監控

monitor-settings = 系統監控設定

plugins-title = 外掛程式
# 插件页顶部说明
plugins-description = { "啟用或停用外掛程式後立即生效，原有設定會保留。新增或更新外掛 DLL 後需重新啟動 LucidDesk。" }
# 无插件空态说明
plugins-empty = 尚未安裝任何外掛程式。將外掛 DLL 放入程式資料夾下的 plugins 資料夾，然後重新啟動 LucidDesk。

plugins-manage = 外掛程式管理
# 启用或调用不存在的插件
plugin-error-not-installed = 外掛未安裝或已被移除，請檢查 plugins 資料夾後重新啟動 LucidDesk。
# 插件配置目录或 TOML 配置读写失败
plugin-error-config = 外掛設定讀寫失敗，請檢查 plugins 資料夾權限或設定檔格式。
# 插件或插件设置页当前不可用
plugin-error-unavailable = 外掛目前不可用，請確認外掛已啟用後重試。
# 插件调用或设置动作失败
plugin-error-action-failed = { "外掛操作未完成，請稍後重試或重新啟動 LucidDesk；詳細錯誤可複製診斷資訊查看。" }
# 监控子进程启动或跟踪失败
plugin-error-monitor-start = 系統監控元件啟動失敗，請重試；若持續失敗請查看診斷記錄檔。

# 共享错误展示
error-open-action = 無法開啟「{ $action }」。請稍後重試。
copy-retry = 重試複製
error-copy-clipboard = 無法複製到剪貼簿。請關閉佔用剪貼簿的程式後重試。
# 设置保存失败提示
error-save-setting = { "無法儲存這項設定。請確認設定資料夾可寫入後重試。" }
# 数据库读写失败的用户原因
error-store-database = 資料庫讀寫失敗，請稍後重試；若持續失敗請檢查磁碟空間並複製診斷資訊。
# 配置或工作区数据校验无效的用户原因
error-store-invalid-data = 設定或工作區資料無效，未能完成此操作。可還原備份或複製診斷資訊排查。
# config.toml 被外部修改导致拒绝保存
error-config-modified = 設定檔已被其他程式修改，請先重新載入設定後再儲存。
# 数据库版本或结构不兼容
error-db-incompatible = 資料檔的版本或結構不受目前版本支援，請使用對應版本的 LucidDesk。
# 备份数据库缺少工作区表
error-backup-missing-tables = 備份資料庫缺少工作區資料表，無法從此備份還原。
error-open-link = 無法開啟連結。請檢查預設瀏覽器設定後再試。
input-check-title = 請檢查輸入內容
error-operation-title = 操作未完成
# 启动失败弹窗标题
error-startup-title = { "LucidDesk 無法啟動" }
error-connection-title = { "桌面連線無法使用" }
error-unknown = { "未提供錯誤詳細資料。" }

error-open-item = { "無法開啟所選項目。\u000A\u000A項目：\u000A" }{ $path }{ "\u000A\u000A錯誤詳細資料：\u000A" }{ $error }

settings-nav-panel = 面板
settings-nav-basics = 基本設定
settings-nav-appearance = 面板與外觀
settings-nav-files = 檔案與整理
settings-nav-maintenance = 維護與支援

desktop-gesture-section = 桌面操作
# 双击桌面空白处隐藏图标与面板开关
desktop-gesture-title = { "按兩下隱藏圖示與面板" }
desktop-gesture-description = 按兩下桌面空白處隱藏所有圖示與面板，再次按兩下恢復。

update-view = 查看新版本
# 当前版本更新说明窗口标题
update-current-notes = { "更新說明" }
# 查看当前版本更新说明按钮
update-view-current-notes = { "查看更新說明" }
update-dialog-version = 目前版本 { $version }。
update-dialog-version-restart = { "目前版本 " }{ $version }{ "。" }{ "" }{ "安裝時會關閉 LucidDesk，完成後會自動重新開啟。" }
update-notes-loading = 正在載入更新說明…
update-notes-unavailable = 目前無法載入更新說明。
# 更新说明摘要主题与更新条数
update-notes-summary = { $topics } 個主題 · { $updates } 項更新
# 新增角标
update-note-tone-feature = 新增
# 改进角标
update-note-tone-improvement = 優化
# 修复角标
update-note-tone-fix = 修復
# 性能角标
update-note-tone-performance = 效能
# 文档角标
update-note-tone-docs = 文件
# 发布/包角标
update-note-tone-packaging = 發佈
# 移除角标
update-note-tone-removed = 移除
# 提示角标
update-note-tone-warning = 提示
# 中性更新角标
update-note-tone-neutral = 更新
# 更新说明无子标题时的兜底分组标题
update-notes-default-section = 本次更新
update-download-package = 下載更新
update-retry-download = 重試下載
update-ready = 更新已通過驗證，可以安裝。
update-install-restart = 安裝並重新啟動
update-later = 稍後
update-preparing = 正在準備更新…
# 更新失败标题与状态
update-install-failed = { "更新未能完成" }
update-downloading = 正在下載更新… { $percent }%
update-verifying = 正在驗證更新…
update-extracting = 正在解壓縮更新…
update-awaiting-confirmation = 等待確認安裝更新…
update-applying = 正在安裝更新…
update-canceling = 正在取消更新…
# 发现新版本但更新包验证失败的状态（完整原因写日志）
update-available-unverified = 發現新版本 v{ $version }，應用程式內更新驗證未通過
# ZIP 版上次更新中断后的恢复指引
update-recovery-required = 上次更新未能完成。請使用相同類型的完整 ZIP 壓縮檔（一般 ZIP 或可攜 ZIP）覆寫程式檔案（使用者資料會保留，可攜版請保留 data 資料夾），再將復原目錄 { $folder } 移出程式目錄並重新啟動。
update-restart = 新版本 { $version } 已驗證完成。是否立即重新啟動 LucidDesk 並完成安裝？

ui-snap-gap = 吸附間距
ui-snap-gap-description = 設為 0 時緊貼面板或螢幕邊緣。

ui-rendering-mode = 算繪模式
ui-system-rendering = 系統算繪
ui-custom-rendering = 自訂算繪
# 渲染模式说明（自定义渲染无窗口阴影）
ui-rendering-mode-description = { "系統算繪提供原生圓角與視窗陰影；自訂算繪可自由調整圓角，但不顯示視窗陰影。" }

ui-corner-style = 圓角樣式
ui-corners-standard = 一般圓角
ui-corners-small = 小圓角
ui-system-corner-style-description = 選擇系統圓角樣式，視窗陰影會隨輪廓自動調整。
ui-corners-square = 直角

ui-homepage = 官網首頁
ui-user-guide = 使用說明
ui-privacy-policy = 隱私權政策
edition-installed = 安裝版
edition-portable = 可攜版
edition-standard = 一般 ZIP
edition-managed = 受管理版本
edition-development = 開發版
update-last-checked = 上次檢查 { $time }

# 仅图标模式开关
icon-only-title = { "僅圖示模式" }
icon-only-description = 隱藏檔名，滑鼠移入時顯示完整名稱。

icon-size-title = 圖示大小
icon-size-small = 小
icon-size-medium = 中
icon-size-large = 大

panel-view-sorting-section = 檢視與排序
shortcut-arrows-title = 顯示捷徑箭頭

panel-snapping-section = { "移動與吸附" }

# 重置布局与外观设置的后果说明
panel-reset-description = { "將面板外形、文字、圖示、排列與吸附設定恢復為預設值，並覆蓋目前的自訂設定。" }

menu-icons-with-names = 圖示與名稱
menu-icons-only = 僅圖示

folder-columns-title = 清單顯示欄位
folder-columns-description = 選擇清單檢視中顯示的附加欄（名稱欄一律顯示）。

startup-toggle-description = 登入 Windows 後自動啟動 LucidDesk。

agent-copy-prompt = 複製提示詞

log-level-error = 錯誤（ERROR）

log-level-warn = 警告（WARN）

log-level-info = 資訊（INFO）

log-level-debug = 偵錯（DEBUG）

log-level-trace = 追蹤（TRACE）

font-clear-search = 清除搜尋

font-list-hint = 僅顯示支援目前介面語言的字型。

backup-restore-state-changed = 還原準備期間設定已變更，已取消還原。請重新選擇備份，目前設定保持不變。

ui-search-more-actions = 更多操作

# 桌面自动分类
classification-title = 自動分類
organizer-rules = 規則管理
organizer-preview-description = 依已儲存的規則，預覽目前桌面上未分組圖示的整理方案。
# 自动分类概览说明（强调不移动磁盘原文件）
classification-description = { "依規則將未分組的桌面圖示歸入目標群組，不會移動磁碟上的原始檔案。" }
classification-auto = 自動整理新圖示
# 自动整理新图标说明
classification-auto-description = { "自動將新增的桌面圖示歸入目標群組；已有圖示可使用「一鍵整理」。" }
classification-preview-title = 整理預覽
classification-preview-empty = 目前沒有未分組的桌面圖示。
classification-preview-differences = 預覽變更
classification-preview-moves = 待整理的圖示
classification-preview-skipped = 略過的圖示
classification-preview-destination = { $target } · 規則 { $rule }
organizer-group-count = { $count } 個圖示
organizer-matched-rule = 規則 { $rule }
# 正在应用整理进度标题
classification-apply-in-progress = { "正在套用整理…" }
# 正在撤销上次整理进度标题
classification-undo-in-progress = { "正在復原上次整理…" }
# 待整理图标计数标签
organizer-to-group = { "待整理" }
organizer-skipped = 已略過
# 撤销结果中未恢复的图标数量标签
organizer-undo-not-restored = 未復原
organizer-review-changes = 桌面或規則已變動，請核對最新預覽後再確認整理。
# 规则变更后预览过期的提示
organizer-preview-stale = 規則已變更，請點擊「重新整理預覽」取得最新結果。
classification-preview-changed = 預覽已更新
classification-preview-confirm = 確認整理
classification-diff-added = 新增
classification-diff-removed = 移除
classification-diff-changed = 變更
classification-diff-transition = { $before } → { $after }
# 跳过原因：下载临时文件扩展名或 ~$ 锁文件前缀
classification-skip-download = { "下載暫存檔或程式鎖定檔案" }
# 跳过原因：.tmp 文件未到 60 秒静置窗口
classification-skip-temporary = { ".tmp 檔案靜置未滿 60 秒，暫緩整理" }
classification-skip-unknown-time = 無法讀取檔案時間資訊
classification-skip-virtual = 系統虛擬圖示
classification-skip-target = 符合規則的目標群組不可用
classification-skip-no-match = 未符合任何已啟用的規則
classification-undo-organize = 復原上次整理
organizer-undo-heading = 復原完成
organizer-undo-summary = 復原結果
organizer-restored = 已復原
classification-desktop-unavailable = 桌面整合未連線或正在處理其他操作。
classification-rules = 分類規則
classification-priority = 由上而下依序比對，首條符合的可用規則生效，可拖曳調整順序。
classification-add = 新增規則
organizer-rule-templates = 規則範本
organizer-refresh-preview = 重新整理預覽
organizer-generate-preview = 產生預覽
organizer-return-to-preview = 返回預覽
classification-template-documents = 文件
classification-template-images = 圖片
classification-template-archives = 壓縮檔
classification-template-shortcuts = 捷徑
classification-template-videos = 影片
classification-template-audio = 音訊
classification-template-installers = 程式與安裝套件
classification-test = 預覽
classification-test-title = 比對預覽
classification-test-count = 啟用後可比對到 { $count } 個未分組圖示
# 匹配预览中被前序规则优先命中的补充计数
classification-test-prior = 另有 { $count } 個也符合本規則，但會被前面的規則優先比對
classification-choose-target = 選擇群組
classification-run = 一鍵整理
classification-preview-apply = 套用整理
classification-empty = 尚無分類規則
# 无规则时的添加引导
classification-add-hint = 點擊「新增規則」或從「規則範本」快速建立。
classification-missing = 目標群組不存在
classification-item-type = 圖示類型
classification-item-type-any = 不限
classification-item-type-file = 檔案
classification-item-type-folder = 資料夾
classification-item-type-shortcut = 捷徑
classification-extensions = 副檔名
# 关键词输入框标签
classification-keyword = 關鍵字
classification-regex = 使用正規表示式
classification-pattern = 正規表示式
classification-enabled = 啟用
classification-edit = 編輯規則
classification-delete = 刪除
classification-up = 上移
classification-down = 下移
organizer-applied-heading = 整理完成
# 整理完成已整理计数标签
organizer-organized = { "已整理" }
# 已整理的图标统计标签
organizer-organized-icons = { "已整理的圖示" }
classification-no-target = 請先建立或選擇一個桌面群組。
classification-conflict = 規則已被其他操作更新，請關閉後重新編輯。
classification-reorder = 拖曳或按 Alt+↑/↓ 調整優先順序
classification-target = 目標群組
classification-conditions = 比對條件
# 普通文本关键词模式的扩展名与条件提示
classification-extensions-hint = { "多個副檔名以逗號分隔（如 pdf, docx），關鍵字依圖示名稱比對；圖示類型為「不限」時，還需填寫副檔名或名稱比對條件。" }
# 正则模式条件输入提示
classification-regex-hint = { "在「關鍵字」欄位輸入正規表示式，例如 ^(報告|合約)[0-9]+$；多個副檔名以逗號分隔；圖示類型為「不限」時，還需填寫副檔名或名稱比對條件。" }
classification-regex-invalid = 正規表示式無效，請檢查語法與長度。
# 缺少匹配条件校验错误
classification-condition-required = { "圖示類型為「不限」時，請至少填寫一項比對條件（副檔名、關鍵字或正規表示式）。" }
# 普通文本与正则表达式关键词冲突
classification-keyword-conflict = 每條規則只能使用一種關鍵字條件，請在一般文字與正規表示式中二選一。
# 关键词输入为空
classification-keyword-blank = 請輸入關鍵字或正規表示式。
classification-extension-invalid = 請輸入如 pdf 或 .pdf 的副檔名，不得含有空白、萬用字元或無效檔名字元。
classification-rule-limit = 最多可儲存 256 條分類規則。
classification-save = 儲存
classification-cancel = 取消

dialog-confirm = 確定
dialog-cancel = 取消

classification-actions = 操作

classification-delete-confirm-title = 刪除規則
# 删除规则确认正文（序号与目标分组名）
classification-delete-confirm-body = 確定刪除第 { $position } 條規則（目標群組「{ $group }」）嗎？
classification-deleted = 規則已刪除
classification-deleted-count = 已刪除 { $count } 條規則
classification-undo = 復原刪除
ui-everything-running = Everything 正在執行
ui-peek-running = PowerToys Peek 正在執行
ui-quicklook-running = QuickLook 正在執行
ui-checking-program-status = 正在檢查程式是否執行…
panel-view-defaults-section = 圖示顯示與排列
classification-overview-title = 桌面自動分類
# 自动整理状态胶囊（已启用）
classification-status-enabled = 自動整理已開啟
classification-status-manual = 僅手動整理
# 目标分组失效的规则条数胶囊
classification-status-missing = { $count } 條規則的目標群組失效
# 概览页空规则说明
classification-empty-overview = { "尚未設定分類規則，可從下方範本快速開始；分類整理不會移動磁碟上的原始檔案。" }
# 概览页规则摘要（目标分组与不移动磁盘原文件）
classification-overview-summary = 已啟用 { $enabled } / { $total } 條規則 · 僅將未分組圖示歸入目標群組，不會移動磁碟上的原始檔案。
classification-enabled-badge = { $enabled } / { $total } 已啟用
classification-templates-heading = 從常用範本快速開始
classification-templates-hint = 選擇分類範本後，指定目標群組即可儲存。
ui-show-more-options = 顯示其他選項
ui-share = 共用
ui-copy-as-path = 複製為路徑
