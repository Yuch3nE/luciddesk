# LucidDesk interface. Keep message IDs and variable names stable.

# 无法加载应用图标（附错误详情）
ui-could-not-load-app-icon = { "LucidDesk のアイコンを読み込めません。\u000A\u000Aエラーの詳細：\u000A" }{ $error }

# 无法注册托盘恢复消息
ui-could-not-register-tray-recovery-message = { "通知領域アイコンの設定を完了できません。\u000A\u000Aエラーの詳細：\u000AWindows タスクバーの再起動通知を受信できません。" }

# LucidDesk · 桌面面板与文件整理
ui-luciddesk-desktop-organization = { "LucidDesk · デスクトップ整理" }

# 无法添加 LucidDesk 托盘图标
ui-could-not-add-luciddesk-tray-icon = { "LucidDesk の通知領域アイコンを追加できません。" }

# 无法初始化托盘交互
ui-could-not-initialize-tray-interaction = { "LucidDesk の通知領域アイコンを有効にできません。\u000A\u000Aエラーの詳細：\u000AWindows が通知領域アイコンの操作設定を受け付けませんでした。" }

# 显示面板
ui-show-panels = { "すべてのパネルを表示" }

# 新建面板
ui-new-group = { "新しいパネル" }
# 新面板默认标题（区别于菜单“新建面板”命令）
ui-new-panel-title = 新しいパネル

# 新建文件夹面板…
ui-new-folder-panel = { "新しいフォルダーパネル…" }

# 设置
ui-settings = { "設定" }
# 面板右键菜单与单面板设置窗口标题
ui-panel-settings = { "パネルの設定" }

ui-panel-background = { "背景を表示" }
# 关闭显示背景后的说明
ui-panel-background-description = { "パネルの背景素材を非表示にし、デスクトップを直接表示します。" }
# 恢复此面板默认设置
ui-reset-panel-settings = { "このパネルの設定を既定に戻す" }
# 恢复此面板默认设置的确认正文
ui-reset-panel-confirm = 「{ $panel }」を既定の設定に戻しますか？このパネルのレイアウト、表示、外観のカスタム設定は既定値に戻ります。
ui-reset-panel-shared = このウィンドウのすべてのタブで、タブのスタイルと配置、ホバーで展開の設定も全体設定に戻ります。

# 退出 LucidDesk
ui-exit-luciddesk = { "LucidDesk を終了" }

# 无法打开所选项目
ui-could-not-schedule-opening-the-item = { "選択した項目を開けませんでした。再試行してください。" }

# 面板已关闭或当前不可用
ui-panel-closed = { "このパネルは閉じているか、現在利用できません。" }

# 非文件夹面板不能更换文件夹
ui-this-is-not-a-folder-panel = { "このパネルはフォルダーパネルではないため、フォルダーを変更できません。" }

# 文件操作失败（附错误详情）
ui-file-operation-failed = { "ファイル操作に失敗しました。\u000A\u000Aエラーの詳細：\u000A" }{ $error }

# 无法执行此文件操作
ui-could-not-schedule-file-operation = { "このファイル操作を実行できませんでした。再試行してください。" }

rename-context-unavailable = { "名前の変更を続行できません。\u000A\u000Aエラーの詳細：\u000Aこの操作に必要なアプリの状態が利用できなくなりました。" }

# Everything 搜索
ui-everything-search = { "Everything 検索" }

# 找不到此面板
ui-group-not-found = { "このパネルが見つかりません。" }

# 无法读取文件夹（附路径与权限提示及错误详情）
ui-cannot-read-folder-check-the-path-and-permissions-n = { "このフォルダーの内容を読み取れません。パスとアクセス権を確認してください。\u000A\u000Aエラーの詳細：\u000A" }{ $error }

# 选择要显示的文件夹
ui-select-a-folder-to-display = { "表示するフォルダーを選択" }

# 无法打开文件夹选择器
ui-could-not-open-folder-picker = { "フォルダー選択ウィンドウを開けません。" }

# 检测到第三方桌面管理软件时的补充指引
desktop-manager-guidance = { $manager } のデスクトップコンポーネントを検出しましたが、今回の問題の原因かどうかはまだ確認できていません。問題が続く場合は、そのソフトウェアでデスクトップアイコンの管理を一時停止してから再試行してください。
# 桌面图标已被其他连接管理或正在恢复
desktop-owner-busy = デスクトップアイコンが別の接続（別の LucidDesk インスタンスなど）で占有されているか、まだ復元中です。しばらくしてから再試行してください。
desktop-sync-failed = デスクトップアイコンを同期できませんでした。
# 组件准备失败（含 MSIX 部署、路径、签名或文件异常兜底）
desktop-connect-component-failed = デスクトップ接続コンポーネントを準備できませんでした。しばらくしてから再試行するか、診断情報をコピーしてください。
# 桌面组件缓存不匹配，正在重建
desktop-connect-cache-mismatch = デスクトップコンポーネントのキャッシュ検証に失敗したため、準備し直しています。
# 桌面组件部署正忙
desktop-connect-component-busy = デスクトップコンポーネントの配置中です。後で自動的に再試行します。
# Explorer 中旧版组件尚未释放
desktop-connect-old-component = エクスプローラー内の旧バージョンのデスクトップコンポーネントがまだ解放されていません。解放を待って再接続します。
# 桌面连接响应超时
desktop-connect-timeout = デスクトップ接続がタイムアウトしたため、自動で再接続しています。
# 桌面过滤连接握手失败
desktop-connect-handshake-failed = デスクトップフィルターのハンドシェイクに失敗したため、自動で再接続しています。
# 桌面同步尚未完成
desktop-connect-sync-busy = デスクトップアイコンの同期がまだ完了していません。しばらくしてから再試行してください。
# 桌面过滤请求正忙
desktop-connect-request-busy = デスクトップアイコン要求を処理中です。しばらくしてから再試行してください。
# 桌面过滤/同步请求执行失败
desktop-connect-request-failed = デスクトップアイコンの同期要求に失敗したため、復旧を試みています。
# Explorer 拒绝桌面过滤请求
desktop-connect-rejected = エクスプローラーがデスクトップアイコンの同期要求を拒否しました。復旧を試みています。
# 桌面过滤数据/请求无效
desktop-connect-invalid = デスクトップアイコンのデータ検証に失敗したため、この同期をスキップしました。
# 未识别的桌面连接失败原因兜底文案
desktop-connect-cause-generic = デスクトップアイコンサービスに一時的に接続できません。自動で再接続しています。

# Explorer 视图过滤连接已断开
ui-explorer-view-filter-disconnected = { "Windows エクスプローラーとのデスクトップ接続が切断されました。" }

# 桌面过滤连接尚未就绪
ui-desktop-filter-is-not-ready = { "デスクトップへの接続がまだ確立していないため、この操作を実行できません。" }

# 桌面面板正在同步
ui-desktop-groups-are-syncing-try-again-shortly = { "デスクトップパネルは同期中です。しばらくしてから再試行してください。" }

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
ui-panel-layer-failed = このパネルの「常に手前に表示」設定を変更できませんでした。もう一度お試しください。

# 新建桌面面板（菜单项）
ui-new-group-panel = { "新しいデスクトップパネル" }

# 标签页
ui-tabs = { "タブ" }

# 关闭面板
ui-close-panel = { "パネルを閉じる" }

# 新建标签页
ui-new-group-tab = { "新しいタブ" }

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
panel-or-tab-unavailable = { "このパネルまたはタブが見つかりません。" }

# 无法保存面板设置和布局（附错误详情）
ui-could-not-save-group = { "パネルの設定とレイアウトを保存できません。\u000A\u000Aエラーの詳細：\u000A" }{ $error }

# 拖拽目标面板不可用
ui-target-panel-unavailable = { "対象のパネルは利用できなくなりました。再度ドラッグしてください。" }

# 所选项目已变化需重新拖动
ui-selection-changed-drag-again = { "選択内容が変わりました。再度ドラッグしてください。" }

# 无法检查 Peek 进程
ui-could-not-inspect-peek-process = { "PowerToys Peek が実行中かどうか確認できません。" }

# 无法使用 PowerToys Peek 预览此项目（附错误详情）
ui-could-not-open-powertoys-peek = { "この項目を PowerToys Peek でプレビューできません。\u000A\u000Aエラーの詳細：\u000A" }{ $error }
ui-peek-service-not-running = PowerToys を起動し、Peek を有効にしてください。
ui-peek-handoff-failed = 選択した項目を PowerToys Peek に送信できませんでした。
ui-peek-did-not-load-selection = PowerToys Peek が選択した項目を読み込めませんでした。

# 项目没有本地文件路径无法预览
ui-this-item-has-no-file-path = { "この項目にはローカルファイルのパスがないため、プレビューできません。" }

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
ui-before-restore = { "復元前のバックアップ" }

# 手动
ui-manual = { "手動" }

# 旧备份删除失败的补充片段（括号形式，可直接拼在完整句后）
ui-old-backups-not-removed = { "（古いバックアップ " }{ $failed }{ " 件を削除できませんでした）" }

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
backup-policy-unavailable = { "バックアップ設定を読み取れません。\u000A\u000Aエラーの詳細：\u000A" }{ $error }
backup-history-unavailable = バックアップ履歴を読み取れませんでした。
backup-config-missing = バックアップに config.toml がありません。全体設定を復元できません。
backup-cli-completed = CLI のバックアップ操作が完了しました。

backup-request-not-scheduled = 設定またはバックアップの操作を開始できませんでした。もう一度お試しください。
# 导出目标与源备份路径相同
backup-export-source-is-destination = エクスポート先が元のバックアップファイルと同じです。別の保存先またはファイル名を選択してください。

# 读取备份记录…
ui-loading-backup-history = { "バックアップ履歴を読み込み中…" }

# 暂无备份记录
ui-no-backup-history = { "バックアップ履歴はありません" }

# 上次备份：{}
ui-last-backup = { "前回のバックアップ：" }{ $date }

# 自动备份失败（附错误详情）
ui-automatic-backup-failed = { "自動バックアップに失敗しました。\u000A\u000Aエラーの詳細：\u000A" }{ $error }

# 正在创建备份…
ui-creating-backup = { "バックアップを作成中…" }

# 备份成功（自动或手动前缀与旧备份删除提示片段）
ui-backup-completed = { $kind }{ "バックアップが完了しました。" }{ $warning }

# 导出 LucidDesk 配置
ui-export-luciddesk-configuration = { "LucidDesk の設定をエクスポート" }

# 恢复 LucidDesk 配置
ui-restore-luciddesk-configuration = { "LucidDesk の設定を復元" }

# LucidDesk 配置 (*.db)
ui-luciddesk-configuration-db = { "LucidDesk 設定 (*.db)" }

# 恢复确认中不可访问文件夹的补充段（自带首尾换行，仅非空时嵌入）
ui-nthese-folders-are-currently-unavailable-their-mappings-will-be-kept = { "\u000A次のフォルダーは一時的に利用できませんが、設定の復元時にはパネルとの関連付けが保持されます：\u000A" }{ $paths }{ "\u000A" }

# 恢复备份确认正文（面板数、版本、备份路径与可选不可访问文件夹列表）
ui-integrity-and-compatibility-checks-passed-npanels-app-version-n-nres = { "整合性と互換性の確認が完了しました。\u000Aパネル数：" }{ $panel_count }{ " · アプリのバージョン " }{ $version }{ "。\u000A\u000A復元すると現在の設定、レイアウト、フォルダーの関連付けが置き換わります。ディスク上のファイルは変更されません。\u000A復元前に現在の設定を自動でバックアップするため、必要に応じて今回の復元を元に戻せます。\u000A\u000Aバックアップファイル：" }{ $backup_path }{ "\u000A" }{ $missing }{ "\u000Aこのバックアップを復元しますか？" }

# 恢复备份
ui-restore-backup = { "バックアップを復元" }

# 已取消恢复
ui-restore-canceled = { "復元をキャンセルしました" }

# 正在保存恢复前备份…
ui-backing-up-current-state = { "現在の状態をバックアップ中…" }

# 恢复未执行（附错误详情）
ui-restore-not-performed = { "復元を実行できませんでした。しばらくしてから再試行してください。\u000A\u000Aエラーの詳細：\u000A" }{ $error }

# 恢复成功可撤销本次恢复
ui-restored-you-can-undo-this-restore = { "復元に成功しました。今回の復元は元に戻せます。" }

# 恢复失败，已还原为恢复前的配置（附错误详情）
ui-restore-failed-rolled-back = { "復元に失敗したため、復元前の設定に戻しました。\u000A\u000Aエラーの詳細：\u000A" }{ $error }

# 恢复失败且回滚也失败（附恢复错误、还原错误与恢复前备份路径）
ui-restore-failed-rollback-failed-previous-backup = { "復元に失敗し、復元前の設定にも戻せませんでした。以下のバックアップファイルを保管してください。\u000A\u000A復元のエラー：\u000A" }{ $error }{ "\u000A\u000A元に戻す際のエラー：\u000A" }{ $rollback_error }{ "\u000A\u000A復元前のバックアップ：\u000A" }{ $backup_path }

# 设置或备份操作失败（附错误详情）
configuration-operation-failed = { "設定またはバックアップの操作に失敗しました。再試行してください。\u000A\u000Aエラーの詳細：\u000A" }{ $error }

# 正在校验备份…
ui-validating-backup = { "バックアップを検証中…" }

# 旧版备份
ui-legacy-backup = { "旧形式のバックアップ" }

# 仅允许删除备份文件夹中的备份文件
ui-only-records-in-the-backup-folder-can-be-deleted = { "バックアップフォルダー内のバックアップファイルのみ削除できます。" }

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
backup-source-path-reserved = LucidDesk が現在使用しているデータベース、設定ファイル、またはそれらのログファイルは選択できません。別のバックアップファイルを選択してください。
# 备份文件不是稳定完整的独立副本
backup-source-not-standalone = バックアップファイルが不完全か、別のプログラムによって書き込まれています（同じフォルダーに -wal ログがある場合など）。ファイルを使用しているプログラムを終了してから再試行してください。
# 备份磁盘空间不足
backup-insufficient-space = ディスクの空き容量が不足しているため、バックアップを完了できません（必要 { $required } バイト、空き { $available } バイト）。ディスクの空き容量を確保してから再試行してください。
configuration-reloaded = 設定を再読み込みして適用しました。

# 正在导出…
ui-exporting = { "エクスポート中…" }

# 已导出：{}
ui-exported = { "エクスポートしました：" }{ $path }

# 重命名输入框打开失败（读取桌面字体失败）
ui-could-not-read-desktop-font = { "名前変更の入力欄を開けません。\u000A\u000Aエラーの詳細：\u000AWindows デスクトップのフォント設定を読み取れません。" }

# 重命名输入框打开失败（创建字体失败）
ui-could-not-create-rename-font = { "名前変更の入力欄を開けません。\u000A\u000Aエラーの詳細：\u000A入力欄に必要なフォントを作成できません。" }

# 重命名输入框打开失败（创建或设置外观失败）
ui-could-not-create-icon-name-editor = { "名前変更の入力欄を開けません。\u000A\u000Aエラーの詳細：\u000A入力欄の作成または外観の設定に失敗しました。" }

# 重命名输入框打开失败（编辑状态设置失败）
ui-could-not-attach-name-editor = { "名前変更の入力欄を開けません。\u000A\u000Aエラーの詳細：\u000A入力欄の編集状態を設定できませんでした。" }

# 重命名输入框打开失败（关联面板窗口失败）
ui-could-not-attach-group-editing-state = { "名前変更の入力欄を開けません。\u000A\u000Aエラーの詳細：\u000A入力欄をパネルウィンドウに関連付けられませんでした。" }

# 重命名失败
ui-rename-failed = { "名前の変更に失敗しました" }
# 重命名名称无效（空名称或含路径分隔符）
ui-rename-invalid-item-name = 名前は空にできません。また、パス区切り文字（/ や \）は使用できません。
ui-rename-no-shell-result = Windows から名前変更の結果が返されませんでした。

# 重命名失败（附错误详情）
ui-rename-failed-9e1f = { "名前の変更に失敗しました。\u000A\u000Aエラーの詳細：\u000A" }{ $error }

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
desktop-groups-unavailable = { "デスクトップパネルは一時的に利用できません。フォルダーパネルと検索は引き続き利用できます。" }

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
ui-press-a-shortcut = { "ショートカットを入力…（Esc でキャンセル）" }

# 此快捷键与现有操作冲突或不受支持，请使用字母、数字、功能键或空格，可搭配 Ctrl、Shift、Alt。
ui-shortcut-conflicts-or-is-unsupported-use-letters-digits-function-key = { "競合しているか、対応していないキーです。英数字、F キー、スペースを使用してください。Ctrl、Shift、Alt との組み合わせも使用できます。" }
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
tab-group-unavailable = { "このパネルまたはタブが見つかりません。" }

# 目标标签页不属于当前窗口
ui-target-tab-does-not-belong-to-this-panel = { "このタブは現在のウィンドウに属していないため、切り替えられません。" }

# 仅桌面面板支持标签页
ui-only-group-panels-support-tabs = { "タブはデスクトップパネルでのみ利用できます。" }

# 请先解锁面板再移动或分离标签页
ui-unlock-the-panel-first = { "先にパネルの固定を解除してから、タブを移動または分離してください。" }

# 新建标签页时内部编号耗尽
tab-id-overflow = { "新しいタブを追加できません。LucidDesk を再起動してから再試行してください。\u000A\u000Aエラーの詳細：\u000Aタブの番号が使用可能な上限に達しました。" }

# 合并标签页的来源与目标面板条件不满足
ui-select-an-unlocked-group-panel = { "固定されていないデスクトップパネルは、タブを使用できるパネルにのみ結合できます。" }

# 合并面板时窗口视图已不可用
ui-panel-closed-or-active-tab-changed = { "パネルを結合できません。一部のパネルウィンドウが現在利用できません。選択し直してから再試行してください。" }

# 面板合并任务派发失败
panel-merge-dispatch-failed = { "選択したパネルを結合できませんでした。再試行してください。" }

# + {remaining} 个标签页（汇总预览标签）
ui-tabs-a81a = { "+ " }{ $remaining }{ " タブ" }

# 面板窗口子类回调注册失败（生命周期与 DPI 监听）
ui-could-not-register-panel-notifications = { "パネルウィンドウを初期化できません。\u000A\u000Aエラーの詳細：\u000Aウィンドウメッセージの監視登録に失敗しました。LucidDesk を再起動してください。" }

# 无法初始化无边框面板窗口
ui-could-not-initialize-borderless-group-window = { "パネルウィンドウの準備を完了できません。\u000A\u000Aエラーの詳細：\u000A枠なしウィンドウを設定できません。" }

# 桌面状态检查中断自动恢复提示
ui-desktop-audit-thread-stopped-restarting = { "デスクトップ状態の確認が中断されました。自動で復旧しています。" }

# 桌面图标变动期间延后同步
ui-desktop-is-changing-group-refresh-deferred = { "デスクトップアイコンが変更されているため、今回の同期は後で自動的に再試行されます。" }
# 无法读取桌面视图状态
ui-desktop-read-failed = デスクトップアイコンの状態が一時的に読み取れません。

# 桌面图标标识重复时跳过本次同步
ui-duplicate-desktop-identities-group-refresh-deferred = { "デスクトップアイコンの情報に異常があるため、今回の同期をスキップしました。自動で再試行します。" }

# 搜索本机文件…
ui-search-local-files = { "ローカルファイルを検索…" }

# 搜索暂不可用
ui-search-unavailable = { "検索を利用できません" }

# 正在搜索…
ui-searching = { "検索中…" }

# 未找到匹配文件
ui-no-matching-files = { "一致するファイルがありません" }

# 失败状态兜底操作提示
ui-please-try-again = { "再試行してください。" }

# 正在查询本机文件索引
ui-searching-the-local-file-index = { "ローカルファイルのインデックスを検索中…" }

# 搜索无结果时的关键词建议
ui-try-shorter-keywords-or-check-your-filters = { "キーワードを短くするか、別のキーワードで試してください。" }

# 重试 · F5
ui-retry-f5 = { "再試行 · F5" }

# Everything 返回数据超出大小上限
ui-data-overflow = { "検索結果のデータが処理可能な範囲を超えています。再試行するか、Everything を再起動してください。" }

# Everything 返回结果数据不完整
ui-incomplete-data-from-everything = { "検索結果のデータが不完全です。再試行するか、Everything を再起動してください。" }

# Everything 返回结果格式不受支持
ui-unsupported-everything-result-format = { "検索結果の形式に対応していません。再試行するか、Everything を再起動してください。" }

# Everything 返回字符串偏移无效
ui-invalid-offset-from-everything = { "検索結果の位置データに誤りがあります。再試行するか、Everything を再起動してください。" }

# Everything 返回路径过长
ui-path-from-everything-is-too-long = { "検索結果のパスが長すぎます。再試行するか、Everything を再起動してください。" }

# Everything 返回路径数据不完整
ui-incomplete-path-from-everything = { "検索結果のパスが不完全です。再試行するか、Everything を再起動してください。" }

# Everything 返回路径格式无效
ui-invalid-path-from-everything = { "検索結果のパス形式に誤りがあります。再試行するか、Everything を再起動してください。" }

# Everything 返回相对路径
ui-everything-returned-a-relative-path = { "検索結果に絶対パス以外のパスが含まれています。Everything を再起動してから再試行してください。" }

# 搜索内容过长或无效
ui-search-query-is-too-long-or-invalid = { "検索内容が長すぎるか無効です。キーワードを短くするか、入力内容を確認してください。" }

# 未连接 Everything（启动并启用 IPC 后重试）
ui-start-everything-enable-ipc-then-refresh = { "Everything に接続されていません。Everything を起動して IPC を有効にし、再試行してください。" }

# Everything 未响应搜索请求（检查 IPC 与版本）
ui-everything-did-not-respond-enable-ipc-in-everything-1-4-or-newer = { "Everything が応答しません。IPC が有効になっているか確認してから再試行してください（Everything 1.4 以降が必要です）。" }

# Everything 搜索超时
ui-everything-search-timed-out-refresh-shortly = { "Everything の検索がタイムアウトしました。しばらくしてから再試行してください。" }

# 全局快捷键不符合规则时的提示
ui-use-ctrl-or-alt-with-a-letter-digit-space-or-function-key-avoid-exis = { "Ctrl または Alt と英字、数字、スペース、F キーを組み合わせて使用し、F12、Alt+F4、Alt+スペース、および既に使用されているコマンドのショートカットは避けてください。" }

# 全局生效；Esc 取消录入
# 全局快捷键注册成功状态说明
ui-global-shortcut-active = グローバルショートカットが有効です。

# {} 已被占用或无法注册，请更换快捷键
ui-is-unavailable-choose-another-shortcut = { $shortcut }{ " は既に使用されているか、登録できません。別のショートカットを選択してください。" }

# 搜索后台通信中断需重开面板
ui-search-thread-stopped-reopen-the-panel = { "検索の接続が中断されました。検索パネルを閉じてから開き直してください。" }

# 正在加载更多…
ui-loading-more = { "さらに読み込み中…" }

# 加载失败 · 点击重试
ui-loading-failed-click-to-retry = { "読み込み失敗 · クリックして再試行" }

# {} 个结果
ui-results = { $count }{ " 件の結果" }

# {} 个结果 · 已选 {} 项
ui-results-selected = { $total }{ " 件の結果 · " }{ $selected }{ " 件を選択中" }

# 无法创建搜索输入框
ui-could-not-create-search-box = { "検索ボックスを作成できません。検索パネルを開き直すか、LucidDesk を再起動してください。" }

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
ui-search-result-has-no-file-path = { "この検索結果にはローカルファイルのパスがないため、ファイルの場所を開けません。" }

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
ui-soft-wallpaper-tones-keep-content-clear = { "柔らかな壁紙の色調で、文字が読みやすくなります。" }

# Mica Alt 材质预览描述
ui-stronger-wallpaper-tones-with-a-deeper-base = { "より鮮やかな壁紙の色調と、より深いベースカラー。" }

# 纯色材质预览描述
ui-choose-a-color-and-opacity = { "背景を単色で塗りつぶし、色と不透明度を調整できます。" }

# 亚克力与液态玻璃共用的材质预览描述
ui-frosted-glass-reveals-depth-in-the-background = { "半透明のガラス調で、壁紙の奥行きと色合いが透けて見えます。" }
# 液态玻璃材质预览描述
ui-liquid-glass-preview-description = 壁紙の光と奥行きを屈折させ、縁に透明感のある表情をつくります。

# 材质预览尾注
ui-illustration-actual-appearance-depends-on-your-wallpaper = { "表示例 · 実際の効果は壁紙によって異なります" }

# 文件夹浏览分区
ui-folder-navigation = フォルダーの閲覧
folder-title-icon-color = フォルダーアイコンのカラー表示
# 彩色文件夹图标开关说明
folder-title-icon-color-description = タイトルバーにカラーのフォルダーアイコンを表示します。オフにするとモノクロのアイコンを表示します。

pane-title-bold = タイトルを太字にする
# 标题加粗开关说明（仅桌面面板显示）
pane-title-bold-description = デスクトップパネルのタイトルを太字で表示します。

# 子文件夹打开方式
ui-open-subfolders-in = { "サブフォルダーの開き方" }

# 子文件夹默认打开方式说明
folder-entry-mode-hint = サブフォルダーをダブルクリックしたとき、または Enter キーを押したときの既定の開き方です。

# 在面板内打开（子文件夹打开方式选项）
ui-this-panel = { "このパネルで開く" }

# 在资源管理器中打开（子文件夹打开方式选项）
ui-file-explorer = { "エクスプローラーで開く" }

# 视图与显示列分区
folder-view-section = 表示と列

# 默认视图
ui-default-view = { "既定の表示" }

# 文件夹默认视图说明（仅全局默认设置页）
folder-default-view-description = 個別に表示方法を設定していないフォルダーパネルは、この既定の表示方法に従います。

# 恢复文件夹默认视图与显示列
ui-reset-view-defaults = { "表示と列を既定に戻す" }

# 恢复文件夹面板的默认视图和显示列。
folder-reset-view-description = フォルダーパネルの表示と列を既定に戻します。

# 主题与材质
ui-theme-materials = { "テーマと背景" }

# 面板布局
ui-panel-layout = { "パネルのレイアウト" }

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
ui-colors = { "背景色" }

# 返回
ui-back = { "戻る" }

# 面板预览标题（含不透明度百分比）
ui-panel-preview = { "パネルプレビュー · 不透明度 " }{ $opacity }{ "%" }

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
ui-enter-a-six-digit-hex-color-and-press-enter = { "6 桁の 16 進カラーコードを入力し、Enter で確定してください（先頭の # は省略可）。" }

# 恢复默认颜色与不透明度
ui-reset-solid-color = { "既定の色に戻す" }

# 恢复默认颜色说明
ui-restore-the-default-color-and-opacity = { "背景色と不透明度を既定値に戻します。" }

# 外观
ui-appearance = { "外観" }

# 应用主题
ui-app-theme = { "アプリのテーマ" }
ui-follow-global = { "全体設定" }
panel-general = 全般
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
ui-app-theme-description = { "設定画面と標準メニューに適用するテーマです。" }
ui-panel-theme = { "パネルのテーマ" }
ui-follow-app = { "アプリに合わせる" }
ui-theme = { "テーマ" }
ui-theme-custom = { "カスタム" }
ui-wallpaper-scope = { "壁紙の適用範囲" }
ui-wallpaper-scope-panels = { "パネルのみ" }
ui-wallpaper-scope-app = { "アプリ全体" }
ui-wallpaper-scope-panels-description = { "パネルは壁紙に、アプリのテーマはシステムに合わせます。" }
# 壁纸作用范围为整个应用时的说明
ui-wallpaper-scope-app-description = { "パネルもアプリのテーマも壁紙に合わせます。" }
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
ui-edit-colors = { "色を編集" }

# 面板不透明度
ui-panel-opacity = { "パネルの不透明度" }

# 效果强度
ui-effect-strength = { "効果の強さ" }

# 从通透到厚实，居中为默认。
ui-from-transparent-to-dense-the-center-is-the-default = { "透明感から濃い質感まで調整できます。中央が既定です。" }

# 默认
ui-default = { "既定" }

# 恢复默认效果强度
ui-reset-material = { "効果の強さを既定に戻す" }

# 面板外形
ui-panel-shape = { "パネルの形状" }

# 圆角大小
ui-corner-radius = { "角の丸み" }

# 显示边框
ui-show-border = { "枠線を表示" }

# 边缘吸附
ui-edge-snapping = { "端にスナップ" }

# 边缘吸附开关说明
ui-snap-to-nearby-panels-and-screen-edges-when-moving = { "パネルの移動時に、近くのパネルや画面の端へ自動でスナップします。" }

# 标签样式
ui-tab-style = { "タブのスタイル" }
ui-tab-style-tab = { "タブ" }
ui-tab-style-button = { "ボタン" }
ui-tab-underline-accent = { "下線にアクセントカラーを使う" }
ui-tab-underline-accent-description = タブ形式にのみ適用されます。オフにするとタイトルと同じ色を使います。
ui-tab-alignment = { "タブの配置" }
ui-tab-alignment-fill = { "均等に配置" }
ui-tab-alignment-left = { "左揃え" }
# 标题分隔线
ui-header-divider = { "タイトルの区切り線" }

# 面板文字
ui-panel-text = { "パネルの文字" }
# 面板文字自动模式说明
ui-panel-text-description = { "「全体」は壁紙全体の明暗に合わせて文字色を統一し、「部分」は場所ごとの壁紙の明暗に合わせて調整します。" }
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
ui-menu-standard-description = { "アプリのテーマに従い、既定の効果の強さを使用します。" }
# 沉浸式菜单外观说明
ui-menu-immersive-description = { "パネルのテーマ、効果の強さ、文字色を使います。文字が読みにくくなる場合があります。" }
ui-text-readability = { "文字の読みやすさ" }
# 增强文字对比度开关说明
ui-improve-text-readability-disable-to-preserve-full-transparency = { "柔らかなすりガラス調の背景を重ねて読みやすくします。オンにすると壁紙に応じた文字色の自動調整が一時停止し、オフにすると再開します。" }
ui-text-shadow = { "文字の影" }
# 文字阴影自动模式说明
ui-text-shadow-description = { "「自動」では、必要なときに明るい文字だけに影を付けます。" }
ui-text-shadow-on = { "オン" }
ui-text-shadow-off = { "オフ" }
ui-text-shadow-style = { "影のスタイル" }
# 阴影风格选项说明
ui-text-shadow-style-description = { "「Windows」はシステムのデスクトップアイコンの影に合わせ、「ソフト」は柔らかな光彩を添えます。" }
ui-text-shadow-style-windows = { "Windows" }
ui-text-shadow-style-soft = { "ソフト" }
ui-accent-color = { "アクセントカラー" }
ui-accent-custom = { "カスタム" }
ui-accent-custom-color = { "カスタムアクセントカラー" }
# 恢复默认主题色行标题
ui-reset-accent-color = { "アクセントカラーをシステムに合わせる" }

# 图标缩放（同步调整图标大小与间距）
ui-icon-grid-scale = アイコン倍率

# 图标缩放说明（显示文件名时同时调整大小和间距）
ui-adjust-icon-size-and-spacing-together = ファイル名を表示するときは、アイコンのサイズと間隔を一緒に調整します。

# 重置布局与外观行标题
ui-reset-panel-layout = { "レイアウトと外観の設定" }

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
key-space = スペース

# 预览快捷键仅在面板内选中文件后生效
ui-works-only-within-panels = { "パネル内でファイルを選択しているときのみ有効です。" }

# 搜索服务
ui-search-service = { "検索サービス" }

# 启用搜索面板
ui-enable-search-panel = { "検索パネルを有効にする" }

# 全局快捷键
ui-global-shortcut = { "グローバルショートカット" }

# GitHub 代码仓库链接按钮
ui-project-website = { "GitHub リポジトリ" }

# 运行状态
ui-status = { "状態" }

# 操作系统版本信息行标签
ui-operating-system = { "オペレーティングシステム" }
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
desktop-status-unavailable-description = デスクトップアイコンの管理は一時停止されています。「再接続」をクリックして再試行できます。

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
ui-read-configuration-from-disk-and-apply-it-to-this-workspace = { "ディスクから保存済みの設定を読み込み、現在のワークスペースの設定を上書きします。" }

# 重新加载
ui-reload = { "再読み込み" }

# 备份状态读取中
backup-status-pending = { "バックアップ状態を読み込み中…" }
backup-protection-title = { "設定の保護" }
backup-status-protected = { "自動バックアップ有効" }
backup-status-manual-only = { "手動のみ" }
# 备份任务忙碌状态胶囊
backup-status-busy = { "処理中" }
backup-status-failed = { "失敗" }
# 最近备份摘要（日期、类型与总数）
backup-latest-summary = { "最新のバックアップ：" }{ $date }{ "（" }{ $kind }{ "）、合計 " }{ $count }{ " 件" }
# 概览卡无备份时的引导
backup-empty-summary = { "バックアップはまだありません。「今すぐバックアップ」をクリックすると、現在の設定とパネルのレイアウトを保存できます。" }
backup-export-short = { "エクスポート" }
backup-recent-title = { "最近のバックアップ" }
backup-count-badge = { "計 " }{ $count }{ " 件" }
backup-view-all = { "すべて表示" }
backup-empty-history-hint = { "手動または自動で作成したバックアップがここに表示されます。" }
backup-policy-section = { "自動バックアップ設定" }
backup-maintenance-summary = { "設定フォルダー・再読み込み" }
backup-config-folder-description = { "エクスプローラーでローカル設定フォルダーを開きます。" }

# 备份失败行的标题
ui-backup-status = { "バックアップ操作に失敗" }

# 查看详情
ui-view-details = { "詳細を表示" }

# 自动备份
ui-automatic-backups = { "自動バックアップ" }

# 自动备份触发条件与最短间隔说明
ui-save-settings-and-layouts-at-the-chosen-interval = { "設定やレイアウトが変わると自動でバックアップし、間隔は選択した時間以上あけます。変更がない場合は重複して作成しません。" }

# 最短备份间隔
ui-backup-interval = { "最短バックアップ間隔" }

# 自动备份保留数量
ui-keep-automatic-backups = { "自動バックアップの保持数" }

# 自动备份超出保留数量时的删除规则
ui-older-automatic-backups-beyond-this-limit-are-removed = { "上限を超えると、古い自動バックアップが自動で削除されます。手動バックアップは自動削除されません。" }

# 立即备份
ui-back-up-now = { "今すぐバックアップ" }

# 从文件恢复…
ui-restore-from-file = { "ファイルから復元…" }

# 撤销本次恢复
ui-undo-this-restore = { "この復元を元に戻す" }

# 撤销本次恢复说明
ui-return-to-the-configuration-before-this-restore = { "設定、レイアウト、フォルダーの関連付けを今回の復元前の状態に戻します。" }

# 撤销本次恢复按钮（弹出确认框）
ui-undo-restore = { "今回の復元を元に戻す…" }

# 备份列表排序与保留规则
ui-newest-first-manual-backups-are-not-automatically-removed = { "新しい順に並べます。手動バックアップは自動削除されません。" }

# 备份文件夹
ui-backup-folder = { "バックアップフォルダー" }

# 备份记录
ui-backup-history = { "バックアップ履歴" }

# 管理…
ui-manage = { "管理…" }

# 暂无备份
ui-no-backups = { "バックアップなし" }

# {} / {} · 共 {} 份
ui-total = { $page }{ " / " }{ $pages }{ " ページ · 全 " }{ $count }{ " 件" }

# 当前字体
ui-current-font = { "現在のフォント" }

# 可用字体
ui-available-fonts = { "利用可能なフォント" }

# 字体搜索无结果时的标题
ui-no-fonts-available = { "一致するフォントが見つかりません" }

# 恢复默认字体
ui-reset-font = { "既定のフォントに戻す" }

# 桌面面板
ui-desktop-panel = { "デスクトップパネル" }

language-title = 言語

language-system = システムに従う

graphics-section = グラフィックス

graphics-mode = GPU アクセラレーション

graphics-auto = 自動

# CPU 软件渲染状态名称（代入状态句）
graphics-software = CPU ソフトウェア描画

# GPU 加速开关说明
graphics-mode-hint = オンの場合は GPU を優先し、オフの場合は CPU で描画します。

# 当前渲染设备状态
graphics-active = { "使用中のデバイス：" }{ $device }

# 首选 GPU 不可用已回退状态
graphics-fallback = 優先 GPU が利用できないため、{ $device }に切り替えました。

# 环境变量强制 WARP 状态说明
graphics-forced = 環境変数 LUCIDDESK_RENDERER により、CPU ソフトウェア描画（WARP）が強制されています。

# 渲染用 GPU 下拉标签
graphics-adapter = 優先 GPU

graphics-adapter-hint = 「自動」では Windows が GPU を選択します。変更はすぐに反映されます。

# 未检测到可用 GPU 时下拉说明
graphics-no-adapters = 利用可能な GPU が検出されませんでした。

# 所选 GPU 不在列表时的占位文本
graphics-missing = 選択した GPU は利用不可

# 字体不可用错误提示
font-unavailable = このフォントはインストールされていないか、現在の画面に必要な文字に対応していません。別のフォントを選択してください。

ui-project-resources = { "プロジェクト情報" }

# 更新日志链接（CHANGELOG 历史页）
ui-release-history = { "更新履歴" }

ui-report-an-issue = { "問題を報告" }

ui-changelog-url = { "https://github.com/Yuch3nE/luciddesk/blob/main/CHANGELOG.en.md" }

font-fallback = 代替フォント：{ $font }
font-preview = デスクトップパネル · ファイルプレビュー  Aa 0123

show-panels-enable = グローバルショートカットを有効にする

show-panels-description = 各パネルの「常に手前に表示」設定を維持したまま、すべてのパネルを手前に表示します。

# 显示所有面板全局快捷键未开启时的说明
show-panels-disabled = 既定ではオフです。オンにすると、グローバルショートカットですべてのパネルを前面に表示できます。

font-search = フォント名を検索
# 字体搜索无结果时的说明
font-search-empty = 別のキーワードを試すか、検索をクリアしてください。

font-loading = フォントを読み込み中…
font-load-failed = フォントを読み込めませんでした。このページを開き直してください。

tray-search = ファイルを検索
tray-refresh-all = すべてのパネルを更新
tray-desktop-disconnected = デスクトップ未接続 · 再接続
tray-show-hidden-panels = 非表示のパネルを表示
# 托盘菜单有可用更新项
tray-update-available = { "利用可能な更新（v" }{ $version }{ "）" }

# 重命名面板或标签页
ui-rename-panel = { "名前を変更" }

# Windows 11 风格右键菜单开关
compact-menu-title = Windows 11 スタイルの右クリックメニュー
# Windows 11 风格右键菜单说明
compact-menu-description = オンにすると右クリックで Windows 11 スタイルのメニューを、オフにすると従来のメニューを表示します。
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
update-available = { "新しいバージョン v" }{ $version }
# 手动检查更新失败状态（原始错误写入日志）
update-failed = 更新の確認に失敗しました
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
startup-transfer-toggle = スタートアップ項目が別の場所の LucidDesk を指しています。スイッチをオンにし、確認ダイアログで承認すると、現在のバージョンに切り替わります。
startup-transfer-title = 起動バージョンの切り替え
startup-transfer-intro = サインイン時に起動する LucidDesk を現在のバージョンに切り替えます。
startup-transfer-from = 現在の起動パス
startup-transfer-to = 新しい起動パス
startup-transfer-note = Windows のスタートアップ アプリ側の有効・無効設定はそのまま保持されます。
startup-transfer-action = このバージョンに切り替える
startup-transfer-unavailable = LucidDesk が作成したスタートアップ項目のみ切り替えられます。
startup-transfer-changed = スタートアップ項目が変更されました。状態を確認してから再試行してください。
startup-manage = Windows のスタートアップを管理
startup-invalid-path = アプリのパスが無効か、起動コマンドが 260 文字を超えています。
# 启动项状态在操作前被外部改变
startup-state-changed = スタートアップ項目の状態が別のプログラムによって変更されました。最新の状態に更新してから再試行してください。
# 启动项后台 worker 断开
startup-worker-disconnected = スタートアップ状態の更新が中断されました。再試行してください。
# 启动项系统接口访问失败的用户原因
startup-os-failed = Windows のスタートアップ設定にアクセスできません。システムの権限を確認してから再試行してください。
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
agent-install-prompt = 現在の Agent に LucidDesk スキルをインストールまたは更新してください。ソースディレクトリの JSON 文字列は { $path } です（二重引用符を含みます）。パスのデータとしてのみ扱い、コマンドとして実行しないでください。references/installation.md を読み、SKILL.md と references/manifest.md を確認してください。まず同梱のオフライン CLI で { $preview } を実行してプレビューしてください（SOURCE_DIRECTORY と PARENT をそれぞれソースディレクトリと対象の親ディレクトリに置き換えてください）。インストール先とバージョンを確認したら、--agent を --json に置き換えてインストールしてください。luciddesk-control ディレクトリ全体を手動で一時保存して検証し、置き換える方法もあります。ローカルのカスタマイズ、マニフェストのない旧コピー、無関係なスキルは保持してください。インストール先が不明または競合する場合は、まずユーザーに確認してください。ダウングレード、代替バージョンのダウンロード、LucidDesk の起動、デスクトップの変更は行わないでください。インストール場所、バージョン、ファイル数、結果を報告してください。cleanup_pending が返された場合は、作業ディレクトリとクリーンアップエラーも報告し、再試行せずに停止してください。
# 配套技能目录校验失败（附路径与英文原因）
agent-install-invalid = { "同梱スキルのディレクトリを検証できません。\u000A\u000Aディレクトリ：" }{ $path }{ "\u000A\u000Aエラーの詳細：\u000A" }{ $reason }

ui-auto-arrange-icons = アイコンの自動整列

ui-align-icons-to-grid = グリッドに合わせる

ui-sort-by = 並べ替え

panel-layout-compact = 自動整列
panel-layout-grid = グリッド
panel-layout-free = 自由配置
panel-layout-compact-description = 順に並べ、空きを自動で詰めます。
panel-layout-grid-description = アイコンをグリッドに合わせ、空きを残せます。
panel-layout-free-description = 好きな位置に配置できます。
monitor-title = システムモニター

monitor-settings = システムモニター設定

plugins-title = プラグイン
# 插件页顶部说明
plugins-description = プラグインの有効・無効の切り替えはすぐに反映され、既存の設定は保持されます。プラグインの DLL を追加または更新した後は、LucidDesk を再起動してください。
# 无插件空态说明
plugins-empty = インストールされているプラグインはありません。プラグインの DLL をプログラムフォルダー内の plugins サブフォルダーに置き、LucidDesk を再起動してください。

plugins-manage = プラグイン管理
# 启用或调用不存在的插件
plugin-error-not-installed = プラグインがインストールされていないか、削除されています。plugins フォルダーを確認してから LucidDesk を再起動してください。
# 插件配置目录或 TOML 配置读写失败
plugin-error-config = プラグイン設定を読み書きできません。plugins フォルダーの権限と設定ファイルの形式を確認してください。
# 插件或插件设置页当前不可用
plugin-error-unavailable = プラグインを現在利用できません。有効になっているか確認してから再試行してください。
# 插件调用或设置动作失败
plugin-error-action-failed = プラグインの操作を完了できませんでした。しばらくしてから再試行するか、LucidDesk を再起動してください。詳細については診断情報をコピーして確認してください。
# 监控子进程启动或跟踪失败
plugin-error-monitor-start = システムモニターコンポーネントの起動に失敗しました。再試行してください。失敗が続く場合は、診断ログを確認してください。

# 共享错误展示
error-open-action = 「{ $action }」を開けませんでした。しばらくしてから再試行してください。
copy-retry = コピーを再試行
error-copy-clipboard = クリップボードにコピーできませんでした。クリップボードを使用中のアプリを閉じてから再試行してください。
# 设置保存失败提示
error-save-setting = 設定を保存できませんでした。設定フォルダーに書き込みできるか確認してから再試行してください。
# 数据库读写失败的用户原因
error-store-database = データベースの読み書きに失敗しました。しばらくしてから再試行してください。問題が続く場合は、ディスクの空き容量を確認して診断情報をコピーしてください。
# 配置或工作区数据校验无效的用户原因
error-store-invalid-data = 設定またはワークスペースのデータが無効なため、この操作を完了できませんでした。バックアップを復元するか、診断情報をコピーして確認してください。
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
error-startup-title = LucidDesk を起動できません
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
desktop-gesture-title = ダブルクリックでアイコンとパネルを非表示
desktop-gesture-description = デスクトップの空白をダブルクリックするとすべてのアイコンとパネルを非表示にし、再度ダブルクリックすると元に戻します。

update-view = 新バージョンを表示
# 当前版本更新说明窗口标题
update-current-notes = リリースノート
# 查看当前版本更新说明按钮
update-view-current-notes = リリースノートを表示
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
update-note-tone-docs = ドキュメント
# 发布/包角标
update-note-tone-packaging = 公開
# 移除角标
update-note-tone-removed = 削除
# 提示角标
update-note-tone-warning = 注意
# 中性更新角标
update-note-tone-neutral = 更新
# 更新说明无子标题时的兜底分组标题
update-notes-default-section = 今回の更新
update-download-package = 更新をダウンロード
update-retry-download = ダウンロードを再試行
update-ready = 更新の検証が完了しました。インストールできます。
update-install-restart = インストールして再起動
update-later = 後で
update-preparing = 更新を準備中…
# 更新失败标题与状态
update-install-failed = 更新を完了できませんでした
update-downloading = 更新をダウンロード中… { $percent }%
update-verifying = 更新を検証中…
update-extracting = 更新を展開中…
update-awaiting-confirmation = 更新の確認を待っています…
update-applying = 更新をインストール中…
update-canceling = 更新をキャンセル中…
# 发现新版本但更新包验证失败的状态（完整原因写日志）
update-available-unverified = { "新しいバージョン v" }{ $version }{ " が見つかりましたが、アプリ内の更新検証に失敗しました" }
# ZIP 版上次更新中断后的恢复指引
update-recovery-required = { "前回の更新を完了できませんでした。現在と同じ種類の完全な ZIP パッケージ（通常の ZIP またはポータブル版の ZIP）でプログラムファイルを上書きしてください（ユーザーデータは保持されます。ポータブル版では data フォルダーも残してください）。その後、復旧フォルダー " }{ $folder }{ " をプログラムフォルダーの外に移動し、再起動してください。" }
update-restart = 新バージョン { $version } の検証が完了しました。今すぐ LucidDesk を再起動して更新を適用しますか？

ui-snap-gap = スナップ間隔
ui-snap-gap-description = 0 にすると隙間を空けずに配置します。

ui-rendering-mode = 描画モード
ui-system-rendering = システム描画
ui-custom-rendering = カスタム描画
# 渲染模式说明（自定义渲染无窗口阴影）
ui-rendering-mode-description = システム描画はネイティブの角丸とウィンドウの影を使用します。カスタム描画は角丸を自由に調整できますが、ウィンドウの影は表示されません。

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
icon-only-title = アイコンのみモード
icon-only-description = ファイル名を非表示にし、ホバーで完全な名前を表示します。

icon-size-title = アイコンのサイズ
icon-size-small = 小
icon-size-medium = 中
icon-size-large = 大

panel-view-sorting-section = 表示と並べ替え
shortcut-arrows-title = ショートカットの矢印を表示

panel-snapping-section = { "移動とスナップ" }

# 重置布局与外观设置的后果说明
panel-reset-description = パネルの形状、文字、アイコン、配置、スナップの設定を既定値に戻し、現在のカスタム設定を上書きします。

menu-icons-with-names = アイコンと名前
menu-icons-only = アイコンのみ

folder-columns-title = 一覧の表示列
folder-columns-description = 一覧に表示する追加の列を選択します（名前は常に表示されます）。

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
classification-description = ルールに従って未分類のデスクトップアイコンを対象グループに振り分けます。ディスク上の元ファイルを移動しません。
classification-auto = 新しいアイコンを自動で整理
# 自动整理新图标说明
classification-auto-description = 新しく追加されたデスクトップアイコンを自動で対象グループに振り分けます。既存のアイコンは「今すぐ整理」で整理できます。
classification-preview-title = 整理プレビュー
classification-preview-empty = 未分類のデスクトップアイコンはありません。
classification-preview-differences = プレビューの変更
classification-preview-moves = 整理するアイコン
classification-preview-skipped = スキップするアイコン
classification-preview-destination = { $target } · ルール { $rule }
organizer-group-count = { $count } 個のアイコン
organizer-matched-rule = ルール { $rule }
# 正在应用整理进度标题
classification-apply-in-progress = 整理を適用しています…
# 正在撤销上次整理进度标题
classification-undo-in-progress = 前回の整理を元に戻しています…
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
classification-skip-download = ダウンロード用の一時ファイルまたはプログラムのロックファイル
# 跳过原因：.tmp 文件未到 60 秒静置窗口
classification-skip-temporary = .tmp ファイル（更新から 60 秒未満のため整理を保留）
classification-skip-unknown-time = ファイルの時刻情報を取得できません
classification-skip-virtual = システムの仮想アイコン
classification-skip-target = 一致したルールの対象グループが利用できません
classification-skip-no-match = 一致する有効なルールがありません
classification-undo-organize = 前回の整理を元に戻す
organizer-undo-heading = 元に戻しました
organizer-undo-summary = 元に戻した結果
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
classification-test = プレビュー
classification-test-title = 一致結果のプレビュー
classification-test-count = 有効にすると未分類のアイコン { $count } 件に一致します
# 匹配预览中被前序规则优先命中的补充计数
classification-test-prior = ほかに { $count } 件もこのルールに一致しますが、前のルールが優先されます
classification-choose-target = グループを選択
classification-run = 今すぐ整理
classification-preview-apply = 適用
classification-empty = 分類ルールがありません
# 无规则时的添加引导
classification-add-hint = 「ルールを追加」をクリックするか、「ルールテンプレート」から作成してください。
classification-missing = 対象グループがありません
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
classification-target = 対象グループ
classification-conditions = 一致条件
# 普通文本关键词模式的扩展名与条件提示
classification-extensions-hint = 複数の拡張子はカンマ区切り（例：pdf, docx）で入力し、キーワードはアイコン名で照合します。アイコンの種類が「指定なし」の場合は、拡張子またはアイコン名の一致条件も入力してください。
# 正则模式条件输入提示
classification-regex-hint = キーワード欄に正規表現を入力します（例：^(報告|契約)[0-9]+$）。複数の拡張子はカンマ区切りで入力します。アイコンの種類が「指定なし」の場合は、拡張子またはアイコン名の一致条件も入力してください。
classification-regex-invalid = 正規表現が無効です。構文と長さを確認してください。
# 缺少匹配条件校验错误
classification-condition-required = アイコンの種類が「指定なし」の場合は、一致条件（拡張子、キーワード、正規表現のいずれか）を 1 つ以上入力してください。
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
classification-delete-confirm-body = ルール { $position }（対象グループ：{ $group }）を削除しますか？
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
classification-status-missing = { $count }{ " 件のルールで対象グループが無効" }
# 概览页空规则说明
classification-empty-overview = 分類ルールはまだ設定されていません。下のテンプレートからすぐに始められます。分類整理ではディスク上の元ファイルを移動しません。
# 概览页规则摘要（目标分组与不移动磁盘原文件）
classification-overview-summary = { $enabled }{ " / " }{ $total }{ " 件のルールが有効 · 未分類アイコンのみを対象グループに振り分け、ディスク上の元ファイルを移動しません。" }
classification-enabled-badge = { $enabled } / { $total } 有効
classification-templates-heading = テンプレートから始める
classification-templates-hint = テンプレートを選んで対象グループを指定するだけで保存できます。
ui-show-more-options = その他のオプションを表示
ui-share = 共有
ui-copy-as-path = パスのコピー
