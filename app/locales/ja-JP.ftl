# LucidDesk interface. Keep message IDs and variable names stable.

# 无法加载应用图标（附错误详情）
ui-could-not-load-app-icon = { "アプリアイコンを読み込めません：" }{ $error }

# 无法注册托盘恢复消息
ui-could-not-register-tray-recovery-message = { "通知領域アイコンの設定を完了できません。\u000A\u000Aエラーの詳細：\u000AWindows タスクバーの再起動通知を受信できません。" }

# LucidDesk · 桌面面板与文件整理
ui-luciddesk-desktop-organization = { "LucidDesk · デスクトップ整理" }

# 无法添加 LucidDesk 托盘图标
ui-could-not-add-luciddesk-tray-icon = { "LucidDesk の通知領域アイコンを追加できません。" }

# 无法初始化托盘交互
ui-could-not-initialize-tray-interaction = { "LucidDesk の通知領域アイコンを有効にできません。\u000A\u000Aエラーの詳細：\u000AWindows が通知領域アイコンの操作設定を受け付けませんでした。" }

# 显示面板
ui-show-panels = { "パネルを表示" }

# 新建面板
ui-new-group = { "新しいパネル" }
# 新面板默认标题（区别于菜单“新建面板”命令）
ui-new-panel-title = 新しいパネル

# 新建文件夹面板…
ui-new-folder-panel = { "新しいフォルダーパネル…" }

# 设置
ui-settings = { "設定" }
# 面板右键菜单与单面板设置窗口标题
ui-panel-settings = { "このパネルの設定" }

ui-panel-background = { "背景を表示" }
# 关闭显示背景后的说明
ui-panel-background-description = { "オフにするとパネルの素材を非表示にし、デスクトップを直接表示します。" }
# 恢复此面板默认设置
ui-reset-panel-settings = { "このパネルをリセット" }
# 恢复此面板默认设置的确认正文
ui-reset-panel-confirm = 「{ $panel }」を既定の設定に戻しますか？ このパネルのレイアウト、表示、外観のカスタム設定が消去されます。
ui-reset-panel-shared = このウィンドウのすべてのタブで、タブのスタイルと配置、ホバーで展開の設定も全体設定に戻ります。

# 退出 LucidDesk
ui-exit-luciddesk = { "LucidDesk を終了" }

# 无法打开所选项目
ui-could-not-schedule-opening-the-item = { "選択した項目を開けませんでした。" }

# 面板已关闭或当前不可用
ui-panel-closed = { "このパネルは現在利用できないため、操作を続行できません。" }

# 非文件夹面板不能更换文件夹
ui-this-is-not-a-folder-panel = { "このパネルはフォルダーパネルではありません。" }

# 文件操作失败（附错误详情）
ui-file-operation-failed = { "ファイル操作に失敗しました：" }{ $error }

# 无法执行此文件操作
ui-could-not-schedule-file-operation = { "このファイル操作を実行できませんでした。" }

rename-context-unavailable = { "名前の変更を続行できません。\u000A\u000Aエラーの詳細：\u000Aこの操作に必要なアプリの状態が利用できなくなりました。" }

# Everything 搜索
ui-everything-search = { "Everything 検索" }

# 找不到此面板
ui-group-not-found = { "このパネルが見つからないため、操作を続行できません。" }

# 无法读取文件夹（附路径与权限提示及错误详情）
ui-cannot-read-folder-check-the-path-and-permissions-n = { "フォルダーを読み込めません。パスと権限を確認してください。\u000A" }{ $error }

# 选择要显示的文件夹
ui-select-a-folder-to-display = { "表示するフォルダーを選択" }

# 无法打开文件夹选择器
ui-could-not-open-folder-picker = { "フォルダー選択ウィンドウを開けません。" }

# 检测到第三方桌面管理软件时的补充指引
desktop-manager-guidance = { $manager } のデスクトップ拡張機能を検出しました。今回の問題との関連は不明です。問題が続く場合は、他のアプリによるデスクトップアイコンの管理を一時停止してください。
# 桌面图标已被其他连接管理或正在恢复
desktop-owner-busy = 既存の接続がデスクトップアイコンを管理中、または復元中です。
desktop-sync-failed = デスクトップアイコンを同期できませんでした。
# 组件准备失败（含 MSIX 部署、路径、签名或文件异常兜底）
desktop-connect-component-failed = デスクトップ接続コンポーネントを準備できませんでした。再試行するか、診断情報をコピーしてください。
# 桌面组件缓存不匹配，正在重建
desktop-connect-cache-mismatch = デスクトップコンポーネントのキャッシュ検証に失敗したため、再準備しています。
# 桌面组件部署正忙
desktop-connect-component-busy = デスクトップコンポーネントの配置中です。後で自動的に再試行します。
# Explorer 中旧版组件尚未释放
desktop-connect-old-component = エクスプローラー内の古いデスクトップコンポーネントがまだ解放されていません。解放後に再接続します。
# 桌面连接响应超时
desktop-connect-timeout = デスクトップ接続がタイムアウトしたため、自動で再接続しています。
# 桌面过滤连接握手失败
desktop-connect-handshake-failed = デスクトップフィルターのハンドシェイクに失敗したため、再接続しています。
# 桌面同步尚未完成
desktop-connect-sync-busy = デスクトップアイコンの同期がまだ完了していません。しばらくしてから再試行してください。
# 桌面过滤请求正忙
desktop-connect-request-busy = 別のデスクトップアイコン要求を処理中です。しばらくしてから再試行してください。
# 桌面过滤/同步请求执行失败
desktop-connect-request-failed = デスクトップアイコンの同期要求に失敗したため、復旧を試みています。
# Explorer 拒绝桌面过滤请求
desktop-connect-rejected = エクスプローラーがデスクトップアイコン要求を拒否しました。復旧を試みています。
# 桌面过滤数据/请求无效
desktop-connect-invalid = デスクトップアイコンのデータ検証に失敗したため、この同期をスキップしました。
# 未识别的桌面连接失败原因兜底文案
desktop-connect-cause-generic = デスクトップアイコンサービスに一時的に接続できません。自動で再接続しています。

# Explorer 视图过滤连接已断开
ui-explorer-view-filter-disconnected = { "エクスプローラーの表示フィルターとの接続が切断されました。" }

# 桌面过滤连接尚未就绪
ui-desktop-filter-is-not-ready = { "デスクトップフィルターの準備がまだ完了していません。" }

# 桌面面板正在同步
ui-desktop-groups-are-syncing-try-again-shortly = { "デスクトップパネルを同期中です。しばらくしてから再試行してください。" }

# 请先结束当前预览或重命名操作
ui-finish-preview-or-rename = { "先にプレビューまたは名前の変更を終了してください。" }

# 在资源管理器中打开
ui-open-in-file-explorer = { "エクスプローラーで開く" }

# 刷新
ui-refresh = { "更新" }

# 更换文件夹…
ui-change-folder = { "フォルダーを変更…" }

# 视图
ui-view = { "表示" }

# 图标
ui-icons = { "アイコン" }

# 列表
ui-list = { "一覧" }

# 显示列
ui-columns = { "列" }

# 锁定面板
ui-lock-panel = { "パネルを固定" }

# 自动收起
ui-auto-collapse = { "自動で折りたたむ" }
# 收起后悬停展开
ui-hover-restore = { "ホバーで展開" }
ui-hover-restore-description = { "折りたたんだパネルにポインターを重ねると展開し、離れると再び折りたたみます。" }

# 始终置顶
ui-always-on-top = { "常に手前に表示" }
ui-panel-layer-failed = このパネルの最前面表示を変更できませんでした。もう一度お試しください。

# 新建桌面面板（菜单项）
ui-new-group-panel = { "新しいデスクトップパネル" }

# 标签页
ui-tabs = { "タブ" }

# 关闭面板
ui-close-panel = { "パネルを閉じる" }

# 新建标签页
ui-new-group-tab = { "新しいパネルタブ" }

# 上一个标签页
ui-previous-tab = { "前のタブ" }

# 下一个标签页
ui-next-tab = { "次のタブ" }

# 重命名标签页
ui-rename-tab = { "タブ名を変更" }

# 向左移动
ui-move-left = { "左へ移動" }

# 向右移动
ui-move-right = { "右へ移動" }

# 分离为独立面板
ui-detach-as-panel = { "独立したパネルに分離" }

# 关闭标签页
ui-close-tab = { "タブを閉じる" }

# 展开面板
ui-expand-panel = { "パネルを展開" }

# 收起面板
ui-collapse-panel = { "パネルを折りたたむ" }

# 类型
ui-type = { "種類" }

# 文件夹类型
ui-folder-type = { "フォルダー" }

# 修改时间
ui-modified = { "更新日時" }

# 大小
ui-size = { "サイズ" }

# 面板菜单
ui-group-menu = { "パネルメニュー" }
# 右键菜单统称（菜单打开失败提示用）
ui-context-menu = 右クリックメニュー

# 找不到面板或标签页
panel-or-tab-unavailable = { "パネルまたはタブが見つかりません。" }

# 无法保存面板设置和布局（附错误详情）
ui-could-not-save-group = { "パネルの設定とレイアウトを保存できません。\u000A\u000Aエラーの詳細：\u000A" }{ $error }

# 拖拽目标面板不可用
ui-target-panel-unavailable = { "対象のパネルが見つかりません。" }

# 所选项目已变化需重新拖动
ui-selection-changed-drag-again = { "選択内容が変わりました。再度ドラッグしてください。" }

# 无法检查 Peek 进程
ui-could-not-inspect-peek-process = { "PowerToys Peek が実行中かどうか確認できません。" }

# 无法使用 PowerToys Peek 预览此项目（附错误详情）
ui-could-not-open-powertoys-peek = { "PowerToys Peek を開けません：" }{ $error }
ui-peek-service-not-running = PowerToys を起動し、Peek を有効にしてください。
ui-peek-handoff-failed = 選択した項目を PowerToys Peek に送信できませんでした。
ui-peek-did-not-load-selection = PowerToys Peek が選択した項目を読み込めませんでした。

# 项目没有本地文件路径无法预览
ui-this-item-has-no-file-path = { "この項目はローカルファイルではないため、プレビューできません。" }

ui-quicklook-service-not-running = ファイルをプレビューするには、QuickLook を起動してください。
ui-quicklook-preview-service-unavailable = QuickLook は実行中ですが、プレビューサービスを利用できません。QuickLook を終了してから開き直してください。
ui-quicklook-preview-service-busy = QuickLook は処理中です。しばらくしてから再試行してください。
ui-quicklook-preview-write-timed-out = QuickLook が時間内にプレビュー要求を読み取れませんでした。もう一度お試しください。

# 预览已取消
ui-preview-canceled = { "プレビューをキャンセルしました" }

configuration-directory-path-unavailable = { "設定ファイルの保存先を確認できません。" }

# 自动
ui-automatic = { "自動" }

# 恢复前自动保存的备份类型标签
ui-before-restore = { "復元前" }

# 手动
ui-manual = { "手動" }

# 旧备份删除失败的补充片段（括号形式，可直接拼在完整句后）
ui-old-backups-not-removed = { "（古いバックアップ " }{ $failed }{ " 件の削除に失敗）" }

backup-runtime-state-missing = { "現在、バックアップを管理できません。\u000A\u000Aエラーの詳細：\u000Aバックアップ機能に必要なアプリの状態を取得できません。" }

# 备份任务正在进行，请稍候。
ui-a-backup-task-is-running-please-wait = { "バックアップ処理中です。お待ちください。" }

# 备份任务意外结束，请重试。
ui-backup-task-ended-unexpectedly-try-again = { "バックアップが予期せず終了しました。再試行してください。" }

# 配置未变化无需重复备份
ui-configuration-unchanged-no-new-backup-needed = { "設定に変更がないため、新しいバックアップは不要です。" }

# 备份相关操作失败（附错误详情）
backup-task-failed = { "バックアップ操作に失敗しました。\u000A\u000Aエラーの詳細：\u000A" }{ $error }

# 无法读取备份策略（附错误详情）
backup-policy-unavailable = バックアップポリシーを読み取れませんでした。 { $error }
backup-history-unavailable = バックアップ履歴を読み取れませんでした。
backup-config-missing = バックアップに config.toml がありません。グローバル設定を復元できません。
backup-cli-completed = CLI のバックアップ操作が完了しました。

backup-request-not-scheduled = 設定またはバックアップ処理を開始できませんでした。もう一度お試しください。
# 导出目标与源备份路径相同
backup-export-source-is-destination = エクスポート先が元のバックアップを指しています。別のファイルを選択してください。

# 读取备份记录…
ui-loading-backup-history = { "バックアップ履歴を読み込み中…" }

# 暂无备份记录
ui-no-backup-history = { "バックアップ履歴はありません" }

# 上次备份：{}
ui-last-backup = { "前回のバックアップ：" }{ $date }

# 自动备份失败（附错误详情）
ui-automatic-backup-failed = { "自動バックアップに失敗しました：" }{ $error }

# 正在创建备份…
ui-creating-backup = { "バックアップを作成中…" }

# 备份成功（自动或手动前缀与旧备份删除提示片段）
ui-backup-completed = { $kind }{ "バックアップ完了" }{ $warning }

# 导出 LucidDesk 配置
ui-export-luciddesk-configuration = { "LucidDesk の設定をエクスポート" }

# 恢复 LucidDesk 配置
ui-restore-luciddesk-configuration = { "LucidDesk の設定を復元" }

# LucidDesk 配置 (*.db)
ui-luciddesk-configuration-db = { "LucidDesk 設定 (*.db)" }

# 恢复确认中不可访问文件夹的补充段（自带首尾换行，仅非空时嵌入）
ui-nthese-folders-are-currently-unavailable-their-mappings-will-be-kept = { "\u000A次のフォルダーは現在利用できませんが、パネルとの関連付けは保持されます：\u000A" }{ $paths }{ "\u000A" }

# 恢复备份确认正文（面板数、版本、备份路径与可选不可访问文件夹列表）
ui-integrity-and-compatibility-checks-passed-npanels-app-version-n-nres = { "整合性と互換性の検証が完了しました。\u000Aパネル数：" }{ $panel_count }{ " · バージョン：" }{ $version }{ "\u000A\u000A復元すると現在の設定、レイアウト、フォルダーの関連付けが置き換わります。実際のファイルは変更されません。\u000A復元前に現在の状態が自動バックアップされるため、あとから元に戻せます。\u000A\u000A" }{ $backup_path }{ "\u000A\u000A" }{ $missing }{ "\u000Aこのバックアップを復元しますか？" }

# 恢复备份
ui-restore-backup = { "バックアップを復元" }

# 已取消恢复
ui-restore-canceled = { "復元をキャンセルしました" }

# 正在保存恢复前备份…
ui-backing-up-current-state = { "現在の状態をバックアップ中…" }

# 恢复未执行（附错误详情）
ui-restore-not-performed = { "復元は実行されませんでした：" }{ $error }

# 恢复成功可撤销本次恢复
ui-restored-you-can-undo-this-restore = { "復元しました。元に戻せます。" }

# 恢复失败，已还原为恢复前的配置（附错误详情）
ui-restore-failed-rolled-back = { "復元に失敗し、元に戻しました：" }{ $error }

# 恢复失败且回滚也失败（附恢复错误、还原错误与恢复前备份路径）
ui-restore-failed-rollback-failed-previous-backup = { "復元に失敗し、復元前の設定にも戻せませんでした。以下のバックアップファイルを保管してください。\u000A\u000A復元のエラー：\u000A" }{ $error }{ "\u000A\u000A元に戻す際のエラー：\u000A" }{ $rollback_error }{ "\u000A\u000A復元前のバックアップ：\u000A" }{ $backup_path }

# 设置或备份操作失败（附错误详情）
configuration-operation-failed = { "設定またはバックアップの操作に失敗しました。\u000A\u000Aエラーの詳細：\u000A" }{ $error }

# 正在校验备份…
ui-validating-backup = { "バックアップを検証中…" }

# 旧版备份
ui-legacy-backup = { "旧形式のバックアップ" }

# 仅允许删除备份文件夹中的备份文件
ui-only-records-in-the-backup-folder-can-be-deleted = { "バックアップフォルダー内の履歴のみ削除できます。" }

# 删除这份备份？此操作不会更改当前配置。
ui-delete-this-backup-your-current-configuration-will-not-change = { "このバックアップを削除しますか？\u000A削除するとこのバックアップからは復元できなくなりますが、現在の設定には影響しません。" }

# 删除备份
ui-delete-backup = { "バックアップを削除" }

# 正在删除…
ui-deleting = { "削除中…" }

# 备份已删除
ui-backup-deleted = { "バックアップを削除しました" }

backup-export-path-reserved = { "この場所またはファイル名では保存できません。別の場所または名前を選択してください。\u000A\u000Aエクスポートの制限：\u000A現在のデータベースは上書きできません。また、ファイル名に workspace.db または config.toml は使用できません。" }

backup-workspace-save-pending = ワークスペースの変更を保存中です。しばらくしてから再試行してください。
backup-source-path-invalid = 絶対パスでバックアップファイルを指定してください。制御文字や代替データストリームは使用できません。
# 恢复来源不能是当前活动的数据库或配置文件
backup-source-path-reserved = 単独のバックアップファイルを選択してください。現在のデータベースや設定ファイルは使用できません。
# 备份文件不是稳定完整的独立副本
backup-source-not-standalone = WAL ファイル（-wal）が付属していない、単独のバックアップファイルを選択してください。
# 备份磁盘空间不足
backup-insufficient-space = ディスクの空き容量が不足しています。必要な容量は { $required } バイト、空き容量は { $available } バイトです。
configuration-reloaded = 設定を再読み込みして適用しました。

# 正在导出…
ui-exporting = { "エクスポート中…" }

# 已导出：{}
ui-exported = { "エクスポート先：" }{ $path }

# 重命名输入框打开失败（读取桌面字体失败）
ui-could-not-read-desktop-font = { "名前変更の入力欄を開けません。\u000A\u000Aエラーの詳細：\u000AWindows デスクトップのフォント設定を読み取れません。" }

# 重命名输入框打开失败（创建字体失败）
ui-could-not-create-rename-font = { "名前変更の入力欄を開けません。\u000A\u000Aエラーの詳細：\u000A入力欄に必要なフォントを作成できません。" }

# 重命名输入框打开失败（创建或设置外观失败）
ui-could-not-create-icon-name-editor = { "アイコン名の編集欄を作成できません。" }

# 重命名输入框打开失败（编辑状态设置失败）
ui-could-not-attach-name-editor = { "名前変更の入力欄を有効にできません。\u000A\u000Aエラーの詳細：\u000A入力欄の編集状態を設定できません。" }

# 重命名输入框打开失败（关联面板窗口失败）
ui-could-not-attach-group-editing-state = { "このパネルで名前の変更を開始できません。\u000A\u000Aエラーの詳細：\u000A入力欄をパネルウィンドウに関連付けられません。" }

# 重命名失败
ui-rename-failed = { "名前の変更に失敗しました" }
# 重命名名称无效（空名称或含路径分隔符）
ui-rename-invalid-item-name = 有効な名前を入力してください。パス区切り文字（/ や \）は使用できません。
ui-rename-no-shell-result = Windows から名前変更の結果が返されませんでした。

# 重命名失败（附错误详情）
ui-rename-failed-9e1f = { "名前の変更に失敗しました：" }{ $error }

# 文件名
ui-name = { "名前" }

# 正在读取文件夹…
ui-loading-folder = { "フォルダーを読み込み中…" }

# 此文件夹为空
ui-this-folder-is-empty = { "このフォルダーは空です" }

# 正在读取桌面项目…
ui-loading-desktop-items = { "デスクトップ項目を読み込み中…" }

# 将图标拖入此面板
ui-drag-icons-into-this-group = { "ここにアイコンをドラッグ" }

# 桌面面板已连接
ui-desktop-groups-connected = { "デスクトップパネルに接続済み" }

# 桌面面板不可用提示（代码换行拼接错误详情，值内勿加换行）
desktop-groups-unavailable = { "デスクトップパネルは現在利用できません。フォルダーパネルと検索は引き続き利用できます。" }

# Explorer 连接已断开，正在等待恢复
ui-explorer-disconnected-waiting-to-reconnect = { "Windows エクスプローラーとの接続が切断されました。" }

# LucidDesk 设置
ui-luciddesk-settings = { "LucidDesk 設定" }

# 最小化
ui-minimize = { "最小化" }

# 还原
ui-restore = { "元のサイズに戻す" }

# 最大化
ui-maximize = { "最大化" }

# 关闭
ui-close = { "閉じる" }

# 十六进制色值校验失败提示
ui-invalid-hex-color = 6 桁の 16 進数で色を入力してください（例：#1A2B3C）。先頭の # は省略できます。

# 按下快捷键…
ui-press-a-shortcut = { "ショートカットを入力…" }

# 此快捷键与现有操作冲突或不受支持，请使用字母、数字、功能键或空格，可搭配 Ctrl、Shift、Alt。
ui-shortcut-conflicts-or-is-unsupported-use-letters-digits-function-key = { "競合または非対応のキーです。英数字、F キー、スペースと Ctrl、Shift、Alt を使用してください。" }
# 全局快捷键与预览快捷键冲突时的错误提示
ui-shortcut-conflict-with-preview = プレビューのショートカットと競合します。別のキーの組み合わせを指定してください。

# 5 分钟
ui-5-minutes = { "5 分" }

# 15 分钟
ui-15-minutes = { "15 分" }

# 30 分钟
ui-30-minutes = { "30 分" }

# 60 分钟
ui-60-minutes = { "60 分" }

# 最近 10 份
ui-last-10 = { "最新 10 件" }

# 最近 20 份
ui-last-20 = { "最新 20 件" }

# 最近 50 份
ui-last-50 = { "最新 50 件" }

# 恢复…
ui-restore-06f9 = { "復元…" }

# 导出…
ui-export = { "エクスポート…" }

# 删除…
ui-delete = { "削除…" }

# 无法初始化设置窗口边框
ui-could-not-initialize-settings-window-frame = { "設定ウィンドウの準備を完了できません。\u000A\u000Aエラーの詳細：\u000Aウィンドウ枠の処理を設定できません。" }

# 切换标签页时找不到所属分组或成员
tab-group-unavailable = { "タブグループが見つかりません。" }

# 目标标签页不属于当前窗口
ui-target-tab-does-not-belong-to-this-panel = { "対象のタブはこのパネルに属していません。" }

# 仅桌面面板支持标签页
ui-only-group-panels-support-tabs = { "タブはデスクトップパネルでのみ利用できます。" }

# 请先解锁面板再移动或分离标签页
ui-unlock-the-panel-first = { "先にパネルの固定を解除してください。" }

# 新建标签页时内部编号耗尽
tab-id-overflow = { "新しいタブを追加できません。\u000A\u000Aエラーの詳細：\u000A新しいタブの識別番号を割り当てられません。番号が使用可能な範囲を超えています。" }

# 合并标签页的来源与目标面板条件不满足
ui-select-an-unlocked-group-panel = { "固定されていないデスクトップパネルを選択してください。" }

# 合并面板时窗口视图已不可用
ui-panel-closed-or-active-tab-changed = { "パネルの結合を続行できません。選択したパネルが閉じられたか、別のタブに切り替わった可能性があります。" }

# 面板合并任务派发失败
panel-merge-dispatch-failed = { "選択したパネルを結合できませんでした。" }

# + {remaining} 个标签页（汇总预览标签）
ui-tabs-a81a = { "+ " }{ $remaining }{ " タブ" }

# 面板窗口子类回调注册失败（生命周期与 DPI 监听）
ui-could-not-register-panel-notifications = { "アプリの準備を完了できません。\u000A\u000Aエラーの詳細：\u000Aバックグラウンドタスクの完了通知を受信できません。" }

# 无法初始化无边框面板窗口
ui-could-not-initialize-borderless-group-window = { "パネルウィンドウの準備を完了できません。\u000A\u000Aエラーの詳細：\u000A枠なしウィンドウを設定できません。" }

# 桌面状态检查中断自动恢复提示
ui-desktop-audit-thread-stopped-restarting = { "デスクトップ監視スレッドが終了したため、再起動します。" }

# 桌面图标变动期间延后同步
ui-desktop-is-changing-group-refresh-deferred = { "デスクトップが変更中のため、パネルの更新を延期します。" }
# 无法读取桌面视图状态
ui-desktop-read-failed = Windows デスクトップを読み取れませんでした。

# 桌面图标标识重复时跳过本次同步
ui-duplicate-desktop-identities-group-refresh-deferred = { "デスクトップ項目の識別子が重複しているため、パネルの更新を延期します。" }

# 搜索本机文件…
ui-search-local-files = { "ローカルファイルを検索…" }

# 搜索暂不可用
ui-search-unavailable = { "検索を利用できません" }

# 正在搜索…
ui-searching = { "検索中…" }

# 未找到匹配文件
ui-no-matching-files = { "一致するファイルがありません" }

# 失败状态兜底操作提示
ui-please-try-again = { "再試行してください" }

# 正在查询本机文件索引
ui-searching-the-local-file-index = { "ローカルファイルのインデックスを検索中…" }

# 搜索无结果时的关键词建议
ui-try-shorter-keywords-or-check-your-filters = { "短いキーワードにするか、検索条件を確認してください。" }

# 重试 · F5
ui-retry-f5 = { "再試行 · F5" }

# Everything 返回数据超出大小上限
ui-data-overflow = { "Everything の検索結果を読み取れません。データが処理可能な範囲を超えています。" }

# Everything 返回结果数据不完整
ui-incomplete-data-from-everything = { "Everything から返されたデータが不完全です。" }

# Everything 返回结果格式不受支持
ui-unsupported-everything-result-format = { "Everything の検索結果を読み取れません。形式または件数の情報に誤りがあります。" }

# Everything 返回字符串偏移无效
ui-invalid-offset-from-everything = { "Everything の検索結果を読み取れません。ファイルパスのデータに誤りがあります。" }

# Everything 返回路径过长
ui-path-from-everything-is-too-long = { "Everything から返されたパスが長すぎます。" }

# Everything 返回路径数据不完整
ui-incomplete-path-from-everything = { "Everything から返されたパスが不完全です。" }

# Everything 返回路径格式无效
ui-invalid-path-from-everything = { "Everything の検索結果を読み取れません。ファイルパスの形式に誤りがあります。" }

# Everything 返回相对路径
ui-everything-returned-a-relative-path = { "この検索結果は使用できません。Everything が完全なファイルパスを返しませんでした。" }

# 搜索内容过长或无效
ui-search-query-is-too-long-or-invalid = { "検索語が長すぎるか無効です。" }

# 未连接 Everything（启动并启用 IPC 后重试）
ui-start-everything-enable-ipc-then-refresh = { "Everything を起動して IPC を有効にし、更新してください。" }

# Everything 未响应搜索请求（检查 IPC 与版本）
ui-everything-did-not-respond-enable-ipc-in-everything-1-4-or-newer = { "Everything が応答しません。Everything 1.4 以降で IPC を有効にしてください。" }

# Everything 搜索超时
ui-everything-search-timed-out-refresh-shortly = { "Everything の検索がタイムアウトしました。しばらくしてから更新してください。" }

# 全局快捷键不符合规则时的提示
ui-use-ctrl-or-alt-with-a-letter-digit-space-or-function-key-avoid-exis = { "Ctrl または Alt と英数字、スペース、F キーを組み合わせ、既存のショートカットを避けてください。" }

# 全局生效；Esc 取消录入
# 全局快捷键注册成功状态说明
ui-global-shortcut-active = グローバルショートカットが有効です。

# {} 已被占用或无法注册，请更换快捷键
ui-is-unavailable-choose-another-shortcut = { $shortcut }{ " は使用できません。別のショートカットを選択してください。" }

# 搜索后台通信中断需重开面板
ui-search-thread-stopped-reopen-the-panel = { "検索が停止しました。検索パネルを開き直してください。" }

# 正在加载更多…
ui-loading-more = { "さらに読み込み中…" }

# 加载失败 · 点击重试
ui-loading-failed-click-to-retry = { "読み込み失敗 · クリックして再試行" }

# {} 个结果
ui-results = { "検索結果：" }{ $count }{ " 件" }

# {} 个结果 · 已选 {} 项
ui-results-selected = { "結果：" }{ $total }{ " 件 · 選択：" }{ $selected }{ " 件" }

# 无法创建搜索输入框
ui-could-not-create-search-box = { "検索ボックスを作成できません。" }

# 打开
ui-open = { "開く" }
# 搜索底栏快捷键提示（仅打开）
search-footer-open = { $open_key } で開く
# 搜索底栏快捷键提示（打开与预览）
search-footer-open-preview = { $open_key } で開く · { $preview_key } でプレビュー

# 打开文件位置
ui-open-file-location = { "ファイルの場所を開く" }

# 复制
ui-copy = { "コピー" }

# 剪切
ui-cut = { "切り取り" }

# 删除
ui-delete-8907 = { "削除" }

# 关闭搜索面板
ui-close-search-panel = { "検索パネルを閉じる" }

# 搜索结果缺少路径无法打开文件位置
ui-search-result-has-no-file-path = { "この検索結果にはファイルパスがありません。" }

# 恢复默认按钮
ui-reset = { "既定に戻す" }

# 分页
ui-pages = { "ページ" }

# 上一页
ui-previous = { "前へ" }

# 下一页
ui-next = { "次へ" }

# 预设颜色
ui-color-presets = { "プリセットカラー" }

# Mica 材质预览描述
ui-soft-wallpaper-tones-keep-content-clear = { "壁紙の柔らかな色調で内容を見やすくします。" }

# Mica Alt 材质预览描述
ui-stronger-wallpaper-tones-with-a-deeper-base = { "壁紙の色調を際立たせ、落ち着いた奥行きを加えます。" }

# 纯色材质预览描述
ui-choose-a-color-and-opacity = { "色と不透明度を指定します。" }

# 亚克力与液态玻璃共用的材质预览描述
ui-frosted-glass-reveals-depth-in-the-background = { "すりガラスのようなぼかし効果で背景を透かします。" }
# 液态玻璃材质预览描述
ui-liquid-glass-preview-description = 壁紙の光と奥行きを屈折させ、縁に透明感のある表情をつくります。

# 材质预览尾注
ui-illustration-actual-appearance-depends-on-your-wallpaper = { "表示例 · 実際の効果は壁紙によって異なります" }

# 文件夹浏览分区
ui-folder-navigation = 閲覧方法
folder-title-icon-color = フォルダーアイコンのカラー表示
# 彩色文件夹图标开关说明
folder-title-icon-color-description = フォルダーパネルのタイトル横にカラーアイコン 📁 を表示します。変更はすぐに反映されます。

pane-title-bold = タイトルを太字にする
# 标题加粗开关说明（仅桌面面板显示）
pane-title-bold-description = 通常のパネルのタイトルを太字で表示します。

# 子文件夹打开方式
ui-open-subfolders-in = { "サブフォルダーの開き方" }

# 子文件夹默认打开方式说明
folder-entry-mode-hint = ダブルクリックまたは Enter キーでサブフォルダーを開くときの既定の動作です。

# 在面板内打开（子文件夹打开方式选项）
ui-this-panel = { "このパネル" }

# 在资源管理器中打开（子文件夹打开方式选项）
ui-file-explorer = { "エクスプローラー" }

# 视图与显示列分区
folder-view-section = 表示と列

# 默认视图
ui-default-view = { "既定の表示" }

# 文件夹默认视图说明（仅全局默认设置页）
folder-default-view-description = 個別に表示方法を設定していないフォルダーパネルに反映されます。

# 恢复文件夹默认视图与显示列
ui-reset-view-defaults = { "表示の既定値を復元" }

# 恢复文件夹面板的默认视图和显示列。
folder-reset-view-description = フォルダーパネルの表示と列を既定に戻します。

# 主题与材质
ui-theme-materials = { "テーマと背景" }

# 面板布局
ui-panel-layout = { "パネルの配置" }

# 字体
ui-fonts = { "フォント" }

# 文件夹面板
ui-folder-panels = { "フォルダーパネル" }

# 文件预览
ui-file-preview = { "ファイルプレビュー" }

# 备份与恢复页面
ui-backup-restore = { "バックアップと復元" }

# 关于
ui-about = { "このアプリについて" }

# 管理备份
ui-manage-backups = { "バックアップを管理" }

# 纯色背景颜色编辑页标题
ui-colors = { "配色" }

# 返回
ui-back = { "戻る" }

# 面板预览标题（含不透明度百分比）
ui-panel-preview = { "パネルプレビュー · " }{ $opacity }{ "%" }

# 自定义颜色
ui-custom-color = { "カスタムカラー" }

# 红 R
ui-red-r = { "赤 R" }

# 绿 G
ui-green-g = { "緑 G" }

# 蓝 B
ui-blue-b = { "青 B" }

# 十六进制色值
ui-hex-color = { "HEX カラー" }

# 输入六位十六进制颜色，按 Enter 确认。
ui-enter-a-six-digit-hex-color-and-press-enter = { "6 桁の HEX カラーを入力し、Enter で確定します。" }

# 恢复默认颜色与不透明度
ui-reset-solid-color = { "単色設定をリセット" }

# 恢复默认颜色说明
ui-restore-the-default-color-and-opacity = { "色と不透明度を既定に戻します。" }

# 外观
ui-appearance = { "外観" }

# 应用主题
ui-app-theme = { "アプリのテーマ" }
ui-follow-global = { "全体設定" }
panel-general = 一般
panel-name = パネル名
panel-window-behavior = ウィンドウの動作
panel-title-text = タイトルと文字
panel-tab-name = タブ名
panel-window-shared = このウィンドウの全タブで共有
panel-auto-collapse-hint = マウスが離れると折りたたみ、タイトルバーに戻すと展開します。
panel-manual-hover-hint = 手動で折りたたんだパネルを一時的に展開します。
panel-current-folder = 現在のフォルダー
panel-folder-root = 割り当てたフォルダー
panel-arrangement = 配置方法
panel-sort-direction = 並べ替えの方向
panel-sort-ascending = 昇順
panel-sort-descending = 降順

# 跟随系统
ui-system-default = { "システムに従う" }

# 浅色
ui-light = { "ライト" }

# 深色
ui-dark = { "ダーク" }

# 应用主题下拉说明
ui-app-theme-description = { "設定画面と通常の右クリックメニューに適用します。" }
ui-panel-theme = { "パネルのテーマ" }
ui-follow-app = { "アプリに合わせる" }
ui-theme = { "テーマ" }
ui-theme-custom = { "カスタム" }
ui-wallpaper-scope = { "壁紙の適用範囲" }
ui-wallpaper-scope-panels = { "パネルのみ" }
ui-wallpaper-scope-app = { "アプリ全体" }
ui-wallpaper-scope-panels-description = { "パネルは壁紙に、アプリはシステムに合わせます。" }
# 壁纸作用范围为整个应用时的说明
ui-wallpaper-scope-app-description = { "パネル、設定、メニューを壁紙に合わせます。" }
# 跟随壁纸
ui-theme-wallpaper = { "壁紙に合わせる" }

# 窗口材质
ui-window-material = { "ウィンドウの背景" }

# 亚克力
ui-glass-live = { "動く壁紙の屈折" }
ui-glass-live-description = { "Wallpaper Engine や Lively などの動く壁紙をリアルタイム屈折します（GPU 負荷がわずかに増加）。" }
ui-glass-refraction = { "静止壁紙の屈折" }
ui-glass-refraction-description = { "動く壁紙の屈折がオフまたは利用できないときに、静止壁紙を屈折させます。" }
ui-liquid-glass = { "Liquid Glass" }
ui-acrylic = { "アクリル" }

# 纯色
ui-solid-color = { "単色" }

# 效果与预览
ui-effects-preview = { "効果とプレビュー" }

# Mica · 柔和底色
ui-mica-soft-tones = { "Mica · 柔らかな色調" }

# Mica Alt · 鲜明层次
ui-mica-alt-vivid-depth = { "Mica Alt · 鮮やかな奥行き" }

# 纯色面板
ui-solid-color-panel = { "単色パネル" }

# 亚克力 · 磨砂玻璃
ui-acrylic-frosted-glass = { "アクリル · すりガラス" }

# 纯色背景颜色行标题
ui-background-color = { "背景色" }

# 编辑单色按钮（背景色与主题色共用）
ui-edit-colors = { "配色を編集" }

# 面板不透明度
ui-panel-opacity = { "パネルの不透明度" }

# 效果强度
ui-effect-strength = { "効果の強さ" }

# 从通透到厚实，居中为默认。
ui-from-transparent-to-dense-the-center-is-the-default = { "透明感から濃い質感まで調整できます。中央が既定です。" }

# 默认
ui-default = { "既定" }

# 恢复默认效果强度
ui-reset-material = { "背景効果をリセット" }

# 面板外形
ui-panel-shape = { "パネルの形状" }

# 圆角大小
ui-corner-radius = { "角の丸み" }

# 显示边框
ui-show-border = { "枠線を表示" }

# 边缘吸附
ui-edge-snapping = { "端にスナップ" }

# 边缘吸附开关说明
ui-snap-to-nearby-panels-and-screen-edges-when-moving = { "移動時に近くのパネルや画面端に合わせます。" }

# 标签样式
ui-tab-style = { "タブのスタイル" }
ui-tab-style-tab = { "タブ" }
ui-tab-style-button = { "ボタン" }
ui-tab-underline-accent = { "下線にアクセントカラーを使う" }
ui-tab-underline-accent-description = タブ形式にのみ適用。オフにするとタイトルと同じ色を使います。
ui-tab-alignment = { "タブの配置" }
ui-tab-alignment-fill = { "均等に配置" }
ui-tab-alignment-left = { "左揃え" }
# 标题分隔线
ui-header-divider = { "タイトルの区切り線" }

# 面板文字
ui-panel-text = { "パネルの文字" }
# 面板文字自动模式说明
ui-panel-text-description = { "「全体」は文字色を統一し、「部分」は壁紙の明暗に応じて場所ごとに変えます。" }
# 开启增强文字对比度时隐藏自动选色的提示
ui-panel-text-protected-description = { "「文字の背景補助」をオフにすると、壁紙に合わせて文字色を自動調整できます。" }

ui-panel-text-adaptive-panel = { "自動 · 全体" }
ui-panel-text-adaptive-local = { "自動 · 部分" }
ui-follow-theme = { "テーマに従う" }

# 浅色文字
ui-light-text = { "明るい文字" }

# 深色文字
ui-dark-text = { "暗い文字" }

# 增强文字对比度
ui-text-contrast-backing = { "文字の背景補助" }

# 右键菜单外观
ui-menu-appearance = { "右クリックメニューの外観" }
ui-menu-standard = { "標準" }
ui-menu-immersive = { "没入型" }
# 标准菜单外观说明
ui-menu-standard-description = { "アプリのテーマとメニューの既定の強度を使います。" }
# 沉浸式菜单外观说明
ui-menu-immersive-description = { "パネルのテーマ、素材の強度、文字色を使います。文字が読みにくくなる場合があります。" }
ui-text-readability = { "文字の読みやすさ" }
# 增强文字对比度开关说明
ui-improve-text-readability-disable-to-preserve-full-transparency = { "パネル全体に明るい色または暗い色を重ねます。オンにすると壁紙連動の文字色は無効になります。" }
ui-text-shadow = { "文字の影" }
# 文字阴影自动模式说明
ui-text-shadow-description = { "「自動」では、必要なときに明るい文字だけに影を付けます。" }
ui-text-shadow-on = { "オン" }
ui-text-shadow-off = { "オフ" }
ui-text-shadow-style = { "影のスタイル" }
# 阴影风格选项说明
ui-text-shadow-style-description = { "Windows はデスクトップ標準のドロップシャドウに合わせ、ソフトは柔らかな光彩を添えます。" }
ui-text-shadow-style-windows = { "Windows" }
ui-text-shadow-style-soft = { "ソフト" }
ui-accent-color = { "アクセントカラー" }
ui-accent-custom = { "カスタム" }
ui-accent-custom-color = { "カスタムアクセントカラー" }
# 恢复默认主题色行标题
ui-reset-accent-color = { "システム設定に戻す" }

# 图标缩放（同步调整图标大小与间距）
ui-icon-grid-scale = アイコン倍率

# 图标缩放说明（显示文件名时同时调整大小和间距）
ui-adjust-icon-size-and-spacing-together = 名前付きアイコンのサイズと間隔。

# 重置布局与外观行标题
ui-reset-panel-layout = { "レイアウトをリセット" }

# 预览服务
ui-preview-service = { "プレビューサービス" }

# 启用文件预览
ui-enable-file-preview = { "ファイルプレビューを有効にする" }

# 预览程序
ui-preview-app = { "プレビューアプリ" }

# 快捷键
ui-keyboard-shortcut = { "ショートカット" }

# 预览快捷键
ui-preview-shortcut = { "プレビューのショートカット" }
# 空格键名称（快捷键按钮与底栏提示）
key-space = Space

# 预览快捷键仅在面板内选中文件后生效
ui-works-only-within-panels = { "パネル内でファイルを選択しているときのみ有効です。" }

# 搜索服务
ui-search-service = { "検索サービス" }

# 启用搜索面板
ui-enable-search-panel = { "検索パネルを有効にする" }

# 全局快捷键
ui-global-shortcut = { "グローバルショートカット" }

# GitHub 代码仓库链接按钮
ui-project-website = { "プロジェクトサイト" }

# 运行状态
ui-status = { "状態" }

# 操作系统版本信息行标签
ui-operating-system = { "システム環境" }
# 系统版本号获取失败时的界面文本
system-version-unavailable = Windows のバージョンを取得できません
# 系统修订号未确认时的界面文本（不带前导分隔符）
system-revision-unconfirmed = リビジョン未確認

# 桌面连接
ui-desktop-connection = { "デスクトップ接続" }
desktop-status-connected = 接続済み
desktop-status-unavailable = 未接続
desktop-status-reconnecting = 再接続中
desktop-status-connected-description = LucidDesk が Windows のデスクトップアイコンを管理しています。
desktop-status-reconnecting-description = Windows デスクトップに再接続しています…
# 桌面连接未连接状态说明
desktop-status-unavailable-description = Windows デスクトップに未接続のため、デスクトップアイコンの管理を一時停止しています。

# 重新连接
ui-reconnect = { "再接続" }

# 已复制
ui-copied = { "コピーしました" }

# 复制诊断
ui-copy-diagnostics = { "診断情報をコピー" }

# 备份内容范围说明
ui-backups-contain-settings-and-layouts-not-your-actual-files = { "設定とパネルレイアウトのみを保存します。実際のファイルやプラグイン個別の設定は含まれません。" }

# 配置维护
ui-configuration-maintenance = { "設定の管理" }

# 配置目录
ui-configuration-folder = { "設定フォルダー" }

# 打开目录
ui-open-folder = { "フォルダーを開く" }

# 重新加载配置
ui-reload-configuration = { "設定を再読み込み" }

# 重新加载配置说明
ui-read-configuration-from-disk-and-apply-it-to-this-workspace = { "ディスクの設定を読み込み、現在のワークスペースに適用します。" }

# 重新加载
ui-reload = { "再読み込み" }

# 备份状态读取中
backup-status-pending = バックアップ状態はまだ取得されていません。
backup-protection-title = { "設定の保護" }
backup-status-protected = { "自動バックアップ有効" }
backup-status-manual-only = { "手動のみ" }
# 备份任务忙碌状态胶囊
backup-status-busy = { "処理中" }
backup-status-failed = { "失敗" }
# 最近备份摘要（日期、类型与总数）
backup-latest-summary = { "最新：" }{ $date }{ "（" }{ $kind }{ "）· 計 " }{ $count }{ " 件" }
# 概览卡无备份时的引导
backup-empty-summary = { "バックアップはまだありません。最初のバックアップを作成して設定とレイアウトを保存できます。" }
backup-export-short = { "エクスポート" }
backup-recent-title = { "最近のバックアップ" }
backup-count-badge = { "計 " }{ $count }{ " 件" }
backup-view-all = { "すべて表示" }
backup-empty-history-hint = { "手動または自動で作成したバックアップがここに表示されます。" }
backup-policy-section = { "自動バックアップ設定" }
backup-maintenance-summary = { "設定フォルダー・再読み込み" }
backup-config-folder-description = { "エクスプローラーでローカル設定フォルダーを開きます。" }

# 备份失败行的标题
ui-backup-status = { "バックアップの状態" }

# 查看详情
ui-view-details = { "詳細を表示" }

# 自动备份
ui-automatic-backups = { "自動バックアップ" }

# 自动备份触发条件与最短间隔说明
ui-save-settings-and-layouts-at-the-chosen-interval = { "設定やレイアウトの変更時に自動保存します。内容が変わっていない場合は重複作成しません。" }

# 最短备份间隔
ui-backup-interval = { "最短バックアップ間隔" }

# 自动备份保留数量
ui-keep-automatic-backups = { "自動バックアップの保持数" }

# 自动备份超出保留数量时的删除规则
ui-older-automatic-backups-beyond-this-limit-are-removed = { "上限を超えた古い自動バックアップを自動削除します。手動バックアップは削除されません。" }

# 立即备份
ui-back-up-now = { "今すぐバックアップ" }

# 从文件恢复…
ui-restore-from-file = { "ファイルから復元…" }

# 撤销本次恢复
ui-undo-this-restore = { "この復元を元に戻す" }

# 撤销本次恢复说明
ui-return-to-the-configuration-before-this-restore = { "今回の復元前の設定とレイアウトに戻します。" }

# 撤销本次恢复按钮（弹出确认框）
ui-undo-restore = { "復元を元に戻す…" }

# 备份列表排序与保留规则
ui-newest-first-manual-backups-are-not-automatically-removed = { "新しい順に表示します。手動バックアップは自動削除されません。" }

# 备份文件夹
ui-backup-folder = { "バックアップフォルダー" }

# 备份记录
ui-backup-history = { "バックアップ履歴" }

# 管理…
ui-manage = { "管理…" }

# 暂无备份
ui-no-backups = { "バックアップなし" }

# {} / {} · 共 {} 份
ui-total = { $page }{ " / " }{ $pages }{ " · 合計 " }{ $count }{ " 件" }

# 当前字体
ui-current-font = { "現在のフォント" }

# 可用字体
ui-available-fonts = { "利用可能なフォント" }

# 字体搜索无结果时的标题
ui-no-fonts-available = { "利用可能なフォントがありません" }

# 恢复默认字体
ui-reset-font = { "フォントをリセット" }

# 桌面面板
ui-desktop-panel = { "デスクトップパネル" }

language-title = 言語

language-system = システムに従う

graphics-section = グラフィックス

graphics-mode = GPU アクセラレーション

graphics-auto = 自動

# CPU 软件渲染状态名称（代入状态句）
graphics-software = ソフトウェア（WARP）

# GPU 加速开关说明
graphics-mode-hint = オンの場合は GPU を優先し、オフの場合は CPU で描画します。

# 当前渲染设备状态
graphics-active = { $device } を使用中です。

# 首选 GPU 不可用已回退状态
graphics-fallback = 優先デバイスを使用できないため、{ $device } に切り替えました。

# 环境变量强制 WARP 状态说明
graphics-forced = 環境変数 LUCIDDESK_RENDERER により WARP が強制されています。

# 渲染用 GPU 下拉标签
graphics-adapter = 描画用 GPU

graphics-adapter-hint = 「自動」では Windows が GPU を選択します。変更はすぐに反映されます。

# 未检测到可用 GPU 时下拉说明
graphics-no-adapters = 使用可能なハードウェア GPU がありません。

# 所选 GPU 不在列表时的占位文本
graphics-missing = 選択した GPU は使用不可

# 字体不可用错误提示
font-unavailable = このフォントは未インストールか、現在の言語の文字に対応していません。

ui-project-resources = { "プロジェクト情報" }

# 更新日志链接（CHANGELOG 历史页）
ui-release-history = { "更新履歴" }

ui-report-an-issue = { "問題を報告" }

ui-changelog-url = { "https://github.com/Yuch3nE/luciddesk/blob/main/CHANGELOG.en.md" }

font-fallback = 代替フォント：{ $font }
font-preview = デスクトップ · ファイル  Aa 0123

show-panels-enable = グローバルショートカットを有効にする

show-panels-description = 各パネルの最前面設定を維持したまま、すべてのパネルを手前に表示します。

# 显示所有面板全局快捷键未开启时的说明
show-panels-disabled = 既定ではオフです。オンにするとグローバルショートカットですべてのパネルを表示できます。

font-search = フォント名を検索
# 字体搜索无结果时的说明
font-search-empty = 一致するフォントが見つかりません。検索語を変更するかクリアしてください。

font-loading = フォントを読み込み中…
font-load-failed = フォントを読み込めませんでした。このページを開き直してください。

tray-search = ファイルを検索
tray-refresh-all = すべてのパネルを更新
tray-desktop-disconnected = デスクトップ未接続 · 再接続
tray-show-hidden-panels = 非表示のパネルを表示
# 托盘菜单有可用更新项
tray-update-available = 利用可能な更新 (v{ $version })

# 重命名面板或标签页
ui-rename-panel = { "名前を変更" }

# Windows 11 风格右键菜单开关
compact-menu-title = Windows 11 スタイルのメニューを使用
# Windows 11 风格右键菜单说明
compact-menu-description = オフにすると次の右クリックから従来のメニューを表示します。
# 手動更新
update-title = ソフトウェアの更新
update-store-managed = このバージョンの更新は Microsoft Store が管理します。
update-open-store = Microsoft Store で表示
update-package-managed = インストール元からこのバージョンを更新してください。
update-check = 更新を確認
update-open-page = ダウンロードページへ
# 重新检查更新按钮
update-retry-check = 再確認
update-checking = 新しいバージョンを確認中…
update-current = 最新バージョンです。
update-available = バージョン { $version } が利用可能です
# 手动检查更新失败状态（原始错误写入日志）
update-failed = 確認に失敗しました。再試行してください。
# 更新弹窗/取消等辅助动作失败原因
update-operation-failed = 更新操作を完了できませんでした。しばらくしてから再試行してください。
# 更新下载来源标签（CNB / GitHub）
update-route = 更新元
update-route-auto = 自動
update-auto-check = 更新を自動的に確認

# 登录启动
startup-general = 全般
startup-section = 起動
startup-title = サインイン時に起動
startup-status = 起動状態
startup-approval-unknown = 現在のバージョンが登録されていますが、Windows が起動を許可しているか確認できません。
startup-remove-entry = スタートアップ項目を削除
startup-not-applied = スタートアップ設定が反映されませんでした。
startup-off = 無効です。
startup-enabled = サインイン時の自動起動が有効です。
startup-windows-disabled = Windows のスタートアップ アプリで無効になっています。Windows 設定で有効にしてください。
startup-unknown = Windows の起動状態を確認できません。
startup-other-location = 別の場所にある LucidDesk が登録されているため、自動上書きしませんでした。
startup-custom-command = カスタム起動コマンドが登録されています。Windows のスタートアップ アプリで管理してください。
startup-msix-desktop-enabled = デスクトップ版がサインイン時に起動する設定です。重複起動を防ぐため、Windows のスタートアップ アプリでオフにしてください。
startup-msix-desktop-unconfirmed = デスクトップ版の起動状態を確認できません。Windows のスタートアップ アプリで確認してください。
startup-transfer-toggle = 別の場所にある LucidDesk が登録されています。スイッチをオンにすると、現在のバージョンへ切り替えられます。
startup-transfer-title = 起動バージョンを切り替え
startup-transfer-intro = サインイン時に起動する LucidDesk を現在のバージョンに切り替えます。
startup-transfer-from = 現在の起動パス
startup-transfer-to = 新しい起動パス
startup-transfer-note = Windows のスタートアップ アプリ側の有効・無効設定はそのまま保持されます。
startup-transfer-action = このバージョンに切り替え
startup-transfer-unavailable = LucidDesk が作成したスタートアップ項目のみ切り替えられます。
startup-transfer-changed = スタートアップ項目が変更されました。状態を確認してから再試行してください。
startup-manage = Windows のスタートアップを管理
startup-invalid-path = アプリのパスが無効か、起動コマンドが 260 文字を超えています。
# 启动项状态在操作前被外部改变
startup-state-changed = スタートアップ項目の状態が変更されました。更新して再試行してください。
# 启动项后台 worker 断开
startup-worker-disconnected = スタートアップ状態の更新が中断されました。再試行してください。
# 启动项系统接口访问失败的用户原因
startup-os-failed = Windows のスタートアップ設定にアクセスできません。アクセス許可を確認して再試行してください。
startup-user-disabled = Windows のスタートアップ アプリで無効になっています。Windows 設定で再度有効にしてください。
startup-policy-disabled = システムポリシーにより無効になっています。
startup-policy-enabled = システムポリシーにより有効になっています。
startup-working = 起動状態を更新中…
startup-package-invalid = アプリのパッケージ ID または MSIX マーカーを確認できないため、サインイン時の起動設定を読み取りまたは変更できません。

title-emoji-rendering = カラー絵文字表示
title-emoji-rendering-description = パネルとタブのタイトル内の絵文字をカラーで表示します。変更はすぐに反映されます。

ui-desktop-connection-warning = { "デスクトップパネルは一時的に利用できません。フォルダーパネルと検索は引き続き利用できます。\u000ALucidDesk は自動的に再接続を試みます。\u000A\u000A接続の詳細：\u000A" }{ $error }{ "\u000A\u000A" }{ $log }
desktop-diagnostic-id = 診断 ID { $id }
ui-desktop-log-failed = { "診断ログを書き込めませんでした。調査のため、このメッセージをコピーしてください。\u000A\u000Aログの書き込みエラー：\u000A" }{ $error }

diagnostics-section = 診断ログ
# 诊断日志级别标签
diagnostics-level = ログレベル

# Agent 集成
agent-section = 自動化
agent-cli-title = CLI と Agent の制御を許可
agent-cli-description = ローカルの CLI と Agent に状態の確認、設定の変更、パネルの管理を許可します。
agent-skill-title = Agent スキルを設定
agent-skill-description = インストール用プロンプトをコピーし、Agent に送信して設定します。
# Agent 技能安装提示词（复制给 Agent 执行）
agent-install-prompt = この Agent に LucidDesk スキルをインストールまたは更新してください。JSON 形式の { $path } はソースディレクトリのパスとして扱います。references/installation.md を読み、SKILL.md と references/manifest.md を検証してください。同梱のオフライン CLI で { $preview } を実行してプレビューしてください。インストール先とバージョンを確認し、--agent を --json に置き換えてインストールしてください。手動の場合は luciddesk-control 全体を一時保存し、検証してから置き換えてください。ローカルの変更、マニフェストのない旧版、他のスキルを保持し、場所が不明または競合する場合は確認してください。ダウングレード、代替版のダウンロード、LucidDesk の起動、デスクトップの変更は行わず、場所、バージョン、ファイル数、結果のみ報告してください。
# 配套技能目录校验失败（附路径与英文原因）
agent-install-invalid = 同梱スキルを検証できません。{ $path }。{ $reason }

ui-auto-arrange-icons = アイコンの自動整列

ui-align-icons-to-grid = グリッドに合わせる

ui-sort-by = 並べ替え

panel-layout-compact = 自動整列
panel-layout-grid = グリッド
panel-layout-free = 自由配置
panel-layout-compact-description = 空きを自動で詰めます。
panel-layout-grid-description = マス目に合わせ、空きを残せます。
panel-layout-free-description = 好きな位置に配置できます。
monitor-title = システムモニター

monitor-settings = システムモニター設定

plugins-title = プラグイン
# 插件页顶部说明
plugins-description = インストール済みプラグインを管理します。変更はすぐに反映され、設定は保持されます。DLL を追加・更新した後はアプリを再起動してください。
# 无插件空态说明
plugins-empty = プラグインはありません。アプリと同じ場所の plugins フォルダーに DLL を置き、再起動してください。

plugins-manage = プラグイン管理
# 启用或调用不存在的插件
plugin-error-not-installed = プラグインがインストールされていないか削除されています。plugins フォルダーを確認して再起動してください。
# 插件配置目录或 TOML 配置读写失败
plugin-error-config = プラグイン設定を読み書きできません。plugins フォルダーの権限と設定ファイル形式を確認してください。
# 插件或插件设置页当前不可用
plugin-error-unavailable = プラグインを現在利用できません。有効になっているか確認して再試行してください。
# 插件调用或设置动作失败
plugin-error-action-failed = プラグインの操作を完了できませんでした。再試行または再起動するか、診断情報をコピーして詳細を確認してください。
# 监控子进程启动或跟踪失败
plugin-error-monitor-start = システムモニターコンポーネントの起動に失敗しました。再試行するか診断ログを確認してください。

# 共享错误展示
error-open-action = 「{ $action }」を開けませんでした。しばらくしてから再試行してください。
copy-retry = コピーを再試行
error-copy-clipboard = クリップボードにコピーできませんでした。使用中のアプリを閉じてから再試行してください。
# 设置保存失败提示
error-save-setting = 設定を保存できませんでした。データフォルダーに書き込めることを確認して、再試行してください。
# 数据库读写失败的用户原因
error-store-database = データベースの読み書きに失敗しました。再試行するか、問題が続く場合はディスク容量を確認して診断情報をコピーしてください。
# 配置或工作区数据校验无效的用户原因
error-store-invalid-data = 設定またはワークスペースデータが無効なため操作できませんでした。バックアップを復元するか診断情報をコピーしてください。
# config.toml 被外部修改导致拒绝保存
error-config-modified = 設定ファイルが別のプログラムによって変更されました。保存する前に設定を再読み込みしてください。
# 数据库版本或结构不兼容
error-db-incompatible = データファイルのバージョンまたは構造が現在のバージョンでサポートされていません。対応するバージョンの LucidDesk を使用してください。
# 备份数据库缺少工作区表
error-backup-missing-tables = バックアップデータベースにワークスペーステーブルがないため復元できません。
error-open-link = リンクを開けませんでした。既定のブラウザーの設定を確認して、再試行してください。
input-check-title = 入力内容を確認してください
error-operation-title = 操作を完了できませんでした
# 启动失败弹窗标题
error-startup-title = 起動できません
error-connection-title = { "デスクトップ接続を利用できません" }
error-unknown = { "エラーの詳細は提供されていません。" }

error-open-item = { "選択した項目を開けません。\u000A\u000A項目：\u000A" }{ $path }{ "\u000A\u000Aエラーの詳細：\u000A" }{ $error }

settings-nav-panel = パネル
settings-nav-basics = 基本設定
settings-nav-appearance = パネルと外観
settings-nav-files = ファイルと整理
settings-nav-maintenance = メンテナンスとサポート

desktop-gesture-section = デスクトップ操作
# 双击桌面空白处隐藏图标与面板开关
desktop-gesture-title = ダブルクリックでデスクトップを非表示
desktop-gesture-description = デスクトップの空白をダブルクリックするとすべてのアイコンとパネルを非表示にし、再度ダブルクリックすると元に戻します。

update-view = 新バージョンを表示
# 当前版本更新说明窗口标题
update-current-notes = 更新内容
# 查看当前版本更新说明按钮
update-view-current-notes = このバージョンの変更点
update-dialog-version = 現在のバージョンは { $version } です。
update-dialog-version-restart = { "現在のバージョンは " }{ $version }{ " です。" }{ "" }{ "インストール中は LucidDesk が終了し、完了すると自動で再起動します。" }
update-notes-loading = リリースノートを読み込み中…
update-notes-unavailable = リリースノートを読み込めませんでした。
# 更新说明摘要主题与更新条数
update-notes-summary = { $topics } トピック · { $updates } 件の更新
# 新增角标
update-note-tone-feature = 追加
# 改进角标
update-note-tone-improvement = 改善
# 修复角标
update-note-tone-fix = 修正
# 性能角标
update-note-tone-performance = 性能
# 文档角标
update-note-tone-docs = 文書
# 发布/包角标
update-note-tone-packaging = 公開
# 移除角标
update-note-tone-removed = 削除
# 提示角标
update-note-tone-warning = 注意
# 中性更新角标
update-note-tone-neutral = 更新
# 更新说明无子标题时的兜底分组标题
update-notes-default-section = 変更内容
update-download-package = 更新をダウンロード
update-retry-download = ダウンロードを再試行
update-ready = 更新の検証が完了しました。インストールできます。
update-install-restart = インストールして再起動
update-later = 後で
update-preparing = 更新を準備中…
# 更新失败标题与状态
update-install-failed = 更新に失敗しました。
update-downloading = 更新をダウンロード中… { $percent }%
update-verifying = 更新を検証中…
update-extracting = 更新を展開中…
update-awaiting-confirmation = 更新の確認を待っています…
update-applying = 更新をインストール中…
update-canceling = 更新をキャンセル中…
# 发现新版本但更新包验证失败的状态（完整原因写日志）
update-available-unverified = 新しいバージョン { $version } がありますが、アプリ内検証に失敗しました
# ZIP 版上次更新中断后的恢复指引
update-recovery-required = 前回の更新が完了しませんでした。完全なインストールパッケージでプログラムファイルを上書き復元し（ユーザーデータは保持されます）、復旧フォルダー { $folder } をアプリ外へ移動してから再起動してください。
update-restart = 新バージョン { $version } の検証が完了しました。今すぐ LucidDesk を再起動して更新を適用しますか？

ui-snap-gap = スナップ間隔
ui-snap-gap-description = 0 にすると隙間を空けずに配置します。

ui-rendering-mode = 描画モード
ui-system-rendering = システム描画
ui-custom-rendering = カスタム描画
# 渲染模式说明（自定义渲染无窗口阴影）
ui-rendering-mode-description = システム描画は Windows 標準の角丸と影を使用します。カスタム描画は角丸を自由に調整できます（影なし）。

ui-corner-style = 角丸のスタイル
ui-corners-standard = 標準の角丸
ui-corners-small = 小さい角丸
ui-system-corner-style-description = システムの角丸スタイルを選択します。ウィンドウの影は輪郭に合わせて自動で変化します。
ui-corners-square = 角丸なし

ui-homepage = 公式サイト
ui-user-guide = 使い方ガイド
ui-privacy-policy = プライバシーポリシー
edition-installed = インストール版
edition-portable = ポータブル版
edition-standard = 通常 ZIP 版
edition-managed = 管理対象版
edition-development = 開発版
update-last-checked = 前回の確認 { $time }

# 仅图标模式开关
icon-only-title = アイコンのみ
icon-only-description = ファイル名を非表示にし、ホバーで表示します。

icon-size-title = アイコンのサイズ
icon-size-small = 小
icon-size-medium = 中
icon-size-large = 大

panel-view-sorting-section = 表示と並べ替え
shortcut-arrows-title = ショートカットの矢印を表示

panel-snapping-section = { "移動とスナップ" }

# 重置布局与外观设置的后果说明
panel-reset-description = パネルの形状、文字、アイコン、配置、スナップをリセットします。

menu-icons-with-names = アイコンと名前
menu-icons-only = アイコンのみ

folder-columns-title = 一覧の表示列
folder-columns-description = 一覧表示に表示する追加の列を選択します（名前は常に表示されます）。

startup-toggle-description = Windows へのサインイン後に LucidDesk を自動起動します。

agent-copy-prompt = プロンプトをコピー

log-level-error = エラー（ERROR）

log-level-warn = 警告（WARN）

log-level-info = 情報（INFO）

log-level-debug = デバッグ（DEBUG）

log-level-trace = トレース（TRACE）

font-clear-search = 検索をクリア

font-list-hint = 現在の表示言語に対応するフォントのみ表示します。

backup-restore-state-changed = 復元の準備中に設定が変更されたため、復元を中止しました。バックアップを再度選択してください。現在の設定は変更されていません。

ui-search-more-actions = その他の操作

# 桌面自动分类
classification-title = 自動分類
organizer-rules = ルール管理
organizer-preview-description = 保存済みのルールに基づき、未分類のデスクトップアイコンの整理内容をプレビューします。
# 自动分类概览说明（强调不移动磁盘原文件）
classification-description = 未分類のデスクトップアイコンをルールに従ってグループへ振り分けます。ディスク上のファイルは移動しません。
classification-auto = 新しいアイコンを自動整理
# 自动整理新图标说明
classification-auto-description = 今後新しく追加されるデスクトップアイコンのみ自動で整理します。既存のアイコンは「今すぐ整理」でプレビューして整理できます。
classification-preview-title = 整理プレビュー
classification-preview-empty = 未分類のデスクトップアイコンはありません。
classification-preview-differences = プレビューの変更
classification-preview-moves = 整理するアイコン
classification-preview-skipped = スキップするアイコン
classification-preview-destination = { $target } · ルール { $rule }
organizer-group-count = { $count } 個のアイコン
organizer-matched-rule = ルール { $rule }
# 正在应用整理进度标题
classification-apply-in-progress = 整理を適用しています
# 正在撤销上次整理进度标题
classification-undo-in-progress = 整理を元に戻しています
# 待整理图标计数标签
organizer-to-group = 整理対象
organizer-skipped = スキップ
# 撤销结果中未恢复的图标数量标签
organizer-undo-not-restored = 未復元
organizer-review-changes = デスクトップまたはルールが変更されました。最新のプレビューを確認してから確定してください。
# 规则变更后预览过期的提示
organizer-preview-stale = ルールが変更されました。「プレビューを更新」をクリックして最新の結果を確認してください。
classification-preview-changed = プレビューを更新しました
classification-preview-confirm = 整理を確定
classification-diff-added = 追加
classification-diff-removed = 除外
classification-diff-changed = 変更
classification-diff-transition = { $before } → { $after }
# 跳过原因：下载临时文件扩展名或 ~$ 锁文件前缀
classification-skip-download = ダウンロード中、または他のアプリで使用中のファイル
# 跳过原因：.tmp 文件未到 60 秒静置窗口
classification-skip-temporary = 一時ファイルがまだ書き込み中です
classification-skip-unknown-time = ファイルの時刻情報を取得できません
classification-skip-virtual = システムの仮想アイコン
classification-skip-target = 一致したルールの移動先グループが利用できません
classification-skip-no-match = 一致する有効なルールがありません
classification-undo-organize = 前回の整理を元に戻す
organizer-undo-heading = 元に戻しました
organizer-undo-summary = 取り消し結果
organizer-restored = 復元済み
classification-desktop-unavailable = デスクトップ連携が処理中か、接続されていません。
classification-rules = 分類ルール
classification-priority = 上から順に照合され、最初に一致した有効なルールが適用されます。ドラッグして順序を変更できます。
classification-add = ルールを追加
organizer-rule-templates = ルールテンプレート
organizer-refresh-preview = プレビューを更新
organizer-generate-preview = プレビューを作成
organizer-return-to-preview = プレビューに戻る
classification-template-documents = 文書
classification-template-images = 画像
classification-template-archives = 圧縮ファイル
classification-template-shortcuts = ショートカット
classification-template-videos = 動画
classification-template-audio = 音声
classification-template-installers = アプリとインストーラー
classification-test = ルールをテスト
classification-test-count = 有効にすると未分類のアイコン { $count } 件に一致します
# 试匹配中被前序规则优先命中的补充计数
classification-test-prior = 先行ルールに一致したものがほかに { $count } 件あります
classification-choose-target = グループを選択
classification-run = 今すぐ整理
classification-preview-apply = 適用
classification-empty = 分類ルールがありません
# 无规则时的添加引导
classification-add-hint = 「ルールを追加」をクリックするか、ルールテンプレートから作成してください。
classification-missing = 移動先グループがありません
classification-item-type = アイコンの種類
classification-item-type-any = 指定なし
classification-item-type-file = ファイル
classification-item-type-folder = フォルダー
classification-item-type-shortcut = ショートカット
classification-extensions = 拡張子
# 关键词输入框标签
classification-keyword = キーワード
classification-regex = 正規表現を使用
classification-pattern = 正規表現
classification-enabled = 有効
classification-edit = ルールを編集
classification-delete = 削除
classification-up = 上へ移動
classification-down = 下へ移動
organizer-applied-heading = 整理が完了しました
# 整理完成已整理计数标签
organizer-organized = 整理済み
# 已整理的图标统计标签
organizer-organized-icons = 整理したアイコン
classification-no-target = 先にデスクトップグループを作成または選択してください。
classification-conflict = 他の操作でルールが更新されました。閉じてから編集し直してください。
classification-reorder = ドラッグまたは Alt+↑/↓ で優先順位を変更
classification-target = 移動先グループ
classification-conditions = 一致条件
# 普通文本关键词模式的扩展名与条件提示
classification-extensions-hint = 複数の拡張子はカンマ区切り（例：pdf, docx）で入力します。キーワードはアイコン名と照合します。アイコンの種類か一致条件を 1 つ以上指定してください。
# 正则模式条件输入提示
classification-regex-hint = 正規表現の例：^(報告|契約)[0-9]+$。複数の拡張子はカンマ区切りで入力します。アイコンの種類か一致条件を 1 つ以上指定してください。
classification-regex-invalid = 正規表現が無効です。構文と長さを確認してください。
# 缺少匹配条件校验错误
classification-condition-required = アイコンの種類を選択するか、一致条件を 1 つ以上入力してください。
# 普通文本与正则表达式关键词冲突
classification-keyword-conflict = 1 つのルールに指定できるキーワード条件は、通常のテキストまたは正規表現のどちらか一方です。
# 关键词输入为空
classification-keyword-blank = キーワードまたは正規表現を入力してください。
classification-extension-invalid = pdf または .pdf の形式で入力してください。空白、ワイルドカード、ファイル名に使えない文字は指定できません。
classification-rule-limit = 分類ルールは最大 256 件まで保存できます。
classification-save = 保存
classification-cancel = キャンセル

dialog-confirm = 確認
dialog-cancel = キャンセル

classification-actions = 操作

classification-delete-confirm-title = ルールを削除
# 删除规则确认正文（序号与目标分组名）
classification-delete-confirm-body = ルール { $position }（移動先グループ「{ $group }」）を削除しますか？
classification-deleted = ルールを削除しました
classification-deleted-count = { $count } 件のルールを削除しました
classification-undo = 削除を元に戻す
ui-everything-running = Everything は実行中です
ui-peek-running = PowerToys Peek は実行中です
ui-quicklook-running = QuickLook は実行中です
ui-checking-program-status = アプリの実行状態を確認しています…
panel-view-defaults-section = アイコンの表示と配置
classification-overview-title = デスクトップ自動分類
# 自动整理状态胶囊（已启用）
classification-status-enabled = 自動整理オン
classification-status-manual = 手動のみ
# 目标分组失效的规则条数胶囊
classification-status-missing = { $count } 件の整理先が無効
# 概览页空规则说明
classification-empty-overview = ルールはまだありません。下のテンプレートからすぐに始められます（元のファイルは変更しません）。
# 概览页规则摘要（目标分组与不移动磁盘原文件）
classification-overview-summary = { $total } 件中 { $enabled } 件のルールが有効 · 未分類アイコンのみパネルへ整理し、元ファイルは変更しません。
classification-enabled-badge = { $enabled } / { $total } 有効
classification-templates-heading = テンプレートから始める
classification-templates-hint = テンプレートを選んで整理先パネルを指定するだけで保存できます。
ui-show-more-options = その他のオプションを表示
ui-share = 共有
ui-copy-as-path = パスのコピー
