# LucidDesk interface. Keep message IDs and variable names stable.

# 无法加载应用图标（附错误详情）
ui-could-not-load-app-icon = { "App-Symbol konnte nicht geladen werden: " }{ $error }

# 无法注册托盘恢复消息
ui-could-not-register-tray-recovery-message = { "Das Symbol im Infobereich konnte nicht vollständig eingerichtet werden.\u000A\u000AFehlerdetails:\u000ABenachrichtigungen über die Neuerstellung der Windows-Taskleiste können nicht empfangen werden." }

# LucidDesk · 桌面面板与文件整理
ui-luciddesk-desktop-organization = { "LucidDesk · Desktop organisieren" }

# 无法添加 LucidDesk 托盘图标
ui-could-not-add-luciddesk-tray-icon = { "LucidDesk-Symbol konnte dem Infobereich nicht hinzugefügt werden." }

# 无法初始化托盘交互
ui-could-not-initialize-tray-interaction = { "Das LucidDesk-Symbol im Infobereich konnte nicht aktiviert werden.\u000A\u000AFehlerdetails:\u000AWindows hat die Interaktionseinstellungen für das Symbol nicht akzeptiert." }

# 显示面板
ui-show-panels = { "Panels anzeigen" }

# 新建面板
ui-new-group = { "Neues Panel" }
# 新面板默认标题（区别于菜单“新建面板”命令）
ui-new-panel-title = Neues Panel

# 新建文件夹面板…
ui-new-folder-panel = { "Neues Ordnerpanel…" }

# 设置
ui-settings = { "Einstellungen" }
# 面板右键菜单与单面板设置窗口标题
ui-panel-settings = { "Einstellungen für dieses Panel" }

ui-panel-background = { "Hintergrund anzeigen" }
# 关闭显示背景后的说明
ui-panel-background-description = { "Deaktivieren blendet das Panelmaterial aus und zeigt direkt den Desktop." }
# 恢复此面板默认设置
ui-reset-panel-settings = { "Dieses Panel zurücksetzen" }
# 恢复此面板默认设置的确认正文
ui-reset-panel-confirm = „{ $panel }“ auf die Standardwerte zurücksetzen? Die benutzerdefinierten Einstellungen für Layout, Ansicht und Darstellung dieses Panels werden gelöscht.
ui-reset-panel-shared = Für alle Tabs in diesem Fenster gelten dann auch wieder die globalen Einstellungen für Tab-Stil, Tab-Ausrichtung und Aufklappen beim Zeigen.

# 退出 LucidDesk
ui-exit-luciddesk = { "LucidDesk beenden" }

# 无法打开所选项目
ui-could-not-schedule-opening-the-item = { "Das ausgewählte Element konnte nicht geöffnet werden." }

# 面板已关闭或当前不可用
ui-panel-closed = { "Dieses Panel ist derzeit nicht verfügbar. Der Vorgang kann nicht fortgesetzt werden." }

# 非文件夹面板不能更换文件夹
ui-this-is-not-a-folder-panel = { "Dies ist kein Ordnerpanel" }

# 文件操作失败（附错误详情）
ui-file-operation-failed = { "Dateioperation fehlgeschlagen: " }{ $error }

# 无法执行此文件操作
ui-could-not-schedule-file-operation = { "Die Dateioperation konnte nicht ausgeführt werden." }

rename-context-unavailable = { "Das Umbenennen konnte nicht fortgesetzt werden.\u000A\u000AFehlerdetails:\u000ADer für diesen Vorgang erforderliche Anwendungszustand ist nicht mehr verfügbar." }

# Everything 搜索
ui-everything-search = { "Everything-Suche" }

# 找不到此面板
ui-group-not-found = { "Dieses Panel wurde nicht gefunden. Der Vorgang kann nicht fortgesetzt werden." }

# 无法读取文件夹（附路径与权限提示及错误详情）
ui-cannot-read-folder-check-the-path-and-permissions-n = { "Ordner konnte nicht gelesen werden. Pfad und Berechtigungen prüfen.\u000A" }{ $error }

# 选择要显示的文件夹
ui-select-a-folder-to-display = { "Anzuzeigenden Ordner auswählen" }

# 无法打开文件夹选择器
ui-could-not-open-folder-picker = { "Die Ordnerauswahl konnte nicht geöffnet werden." }

# 检测到第三方桌面管理软件时的补充指引
desktop-manager-guidance = Die Desktoperweiterung { $manager } wurde erkannt. Ob sie mit dem Fehler zusammenhängt, ist unklar. Falls das Problem weiterhin besteht, pausieren Sie die Verwaltung der Desktopsymbole in anderen Apps.
# 桌面图标已被其他连接管理或正在恢复
desktop-owner-busy = Eine bestehende Verbindung verwaltet die Desktopsymbole noch oder stellt sie wieder her.
desktop-sync-failed = Die Desktopsymbole konnten nicht synchronisiert werden.
# 组件准备失败（含 MSIX 部署、路径、签名或文件异常兜底）
desktop-connect-component-failed = Die Desktop-Verbindungskomponente konnte nicht vorbereitet werden. Erneut versuchen oder Diagnose kopieren.
# 桌面组件缓存不匹配，正在重建
desktop-connect-cache-mismatch = Der Cache der Desktop-Komponente ist ungültig und wird neu vorbereitet.
# 桌面组件部署正忙
desktop-connect-component-busy = Die Desktop-Komponente wird derzeit bereitgestellt. Automatischer erneuter Versuch folgt.
# Explorer 中旧版组件尚未释放
desktop-connect-old-component = Eine ältere Desktop-Komponente im Explorer wurde noch nicht freigegeben. Verbindung wird erneut versucht.
# 桌面连接响应超时
desktop-connect-timeout = Zeitüberschreitung bei der Desktop-Verbindung. Automatische Neuverbindung läuft.
# 桌面过滤连接握手失败
desktop-connect-handshake-failed = Der Handshake der Desktop-Filterverbindung ist fehlgeschlagen. Neuverbindung läuft.
# 桌面同步尚未完成
desktop-connect-sync-busy = Die Desktop-Symbol-Synchronisierung ist noch nicht abgeschlossen. Bitte kurz warten und erneut versuchen.
# 桌面过滤请求正忙
desktop-connect-request-busy = Eine andere Desktop-Anfrage wird gerade verarbeitet. Bitte kurz warten und erneut versuchen.
# 桌面过滤/同步请求执行失败
desktop-connect-request-failed = Eine Synchronisierungsanfrage für Desktop-Symbole ist fehlgeschlagen. Wiederherstellung läuft.
# Explorer 拒绝桌面过滤请求
desktop-connect-rejected = Der Explorer hat die Desktop-Symbol-Anfrage abgelehnt. Wiederherstellung wird versucht.
# 桌面过滤数据/请求无效
desktop-connect-invalid = Die Desktop-Symboldaten haben die Prüfung nicht bestanden. Diese Synchronisierung wurde übersprungen.
# 未识别的桌面连接失败原因兜底文案
desktop-connect-cause-generic = Der Desktop-Symbol-Dienst ist vorübergehend nicht erreichbar und verbindet sich erneut.

# Explorer 视图过滤连接已断开
ui-explorer-view-filter-disconnected = { "Explorer-Ansichtsfilter getrennt" }

# 桌面过滤连接尚未就绪
ui-desktop-filter-is-not-ready = { "Desktopfilter noch nicht bereit" }

# 桌面面板正在同步
ui-desktop-groups-are-syncing-try-again-shortly = { "Desktoppanels werden synchronisiert. Bitte in Kürze erneut versuchen." }

# 请先结束当前预览或重命名操作
ui-finish-preview-or-rename = { "Beenden Sie zuerst die Vorschau oder das Umbenennen." }

# 在资源管理器中打开
ui-open-in-file-explorer = { "Im Explorer öffnen" }

# 刷新
ui-refresh = { "Aktualisieren" }

# 更换文件夹…
ui-change-folder = { "Ordner ändern…" }

# 视图
ui-view = { "Ansicht" }

# 图标
ui-icons = { "Symbole" }

# 列表
ui-list = { "Liste" }

# 显示列
ui-columns = { "Spalten" }

# 锁定面板
ui-lock-panel = { "Panel sperren" }

# 自动收起
ui-auto-collapse = { "Automatisch einklappen" }
# 收起后悬停展开
ui-hover-restore = { "Beim Zeigen aufklappen" }
ui-hover-restore-description = Beim Zeigen aufklappen, beim Verlassen wieder einklappen.

# 始终置顶
ui-always-on-top = { "Immer im Vordergrund" }
ui-panel-layer-failed = Die Einstellung „Immer im Vordergrund“ konnte für dieses Panel nicht geändert werden. Bitte erneut versuchen.

# 新建桌面面板（菜单项）
ui-new-group-panel = { "Neues Desktoppanel" }

# 标签页
ui-tabs = { "Tabs" }

# 关闭面板
ui-close-panel = { "Panel schließen" }

# 新建标签页
ui-new-group-tab = { "Neuer Panel-Tab" }

# 上一个标签页
ui-previous-tab = { "Vorheriger Tab" }

# 下一个标签页
ui-next-tab = { "Nächster Tab" }

# 重命名标签页
ui-rename-tab = { "Tab umbenennen" }

# 向左移动
ui-move-left = { "Nach links" }

# 向右移动
ui-move-right = { "Nach rechts" }

# 分离为独立面板
ui-detach-as-panel = { "Als Panel abtrennen" }

# 关闭标签页
ui-close-tab = { "Tab schließen" }

# 展开面板
ui-expand-panel = { "Panel ausklappen" }

# 收起面板
ui-collapse-panel = { "Panel einklappen" }

# 类型
ui-type = { "Typ" }

# 文件夹类型
ui-folder-type = { "Ordner" }

# 修改时间
ui-modified = { "Geändert" }

# 大小
ui-size = { "Größe" }

# 面板菜单
ui-group-menu = { "Panelmenü" }
# 右键菜单统称（菜单打开失败提示用）
ui-context-menu = Kontextmenü

# 找不到面板或标签页
panel-or-tab-unavailable = { "Das Panel oder der Tab wurde nicht gefunden." }

# 无法保存面板设置和布局（附错误详情）
ui-could-not-save-group = { "Panel-Einstellungen und Layout konnten nicht gespeichert werden.\u000A\u000AFehlerdetails:\u000A" }{ $error }

# 拖拽目标面板不可用
ui-target-panel-unavailable = { "Das Zielpanel wurde nicht gefunden." }

# 所选项目已变化需重新拖动
ui-selection-changed-drag-again = { "Die Auswahl hat sich geändert. Bitte erneut ziehen." }

# 无法检查 Peek 进程
ui-could-not-inspect-peek-process = { "Es konnte nicht ermittelt werden, ob PowerToys Peek ausgeführt wird." }

# 无法使用 PowerToys Peek 预览此项目（附错误详情）
ui-could-not-open-powertoys-peek = { "PowerToys Peek konnte nicht geöffnet werden: " }{ $error }
ui-peek-service-not-running = Bitte PowerToys starten und Peek aktivieren.
ui-peek-handoff-failed = Das ausgewählte Element konnte nicht an PowerToys Peek übergeben werden.
ui-peek-did-not-load-selection = PowerToys Peek konnte das ausgewählte Element nicht laden.

# 项目没有本地文件路径无法预览
ui-this-item-has-no-file-path = { "Dieses Element ist keine lokale Datei und kann nicht in der Vorschau angezeigt werden." }

ui-quicklook-service-not-running = Starten Sie QuickLook, um die Dateivorschau zu verwenden.
ui-quicklook-preview-service-unavailable = QuickLook wird ausgeführt, aber der Vorschaudienst ist nicht verfügbar. Beenden und öffnen Sie QuickLook erneut.
ui-quicklook-preview-service-busy = QuickLook ist ausgelastet. Versuchen Sie es in Kürze erneut.
ui-quicklook-preview-write-timed-out = QuickLook hat die Vorschauanforderung nicht rechtzeitig gelesen. Versuchen Sie es erneut.

# 预览已取消
ui-preview-canceled = { "Vorschau abgebrochen" }

configuration-directory-path-unavailable = { "Der Speicherort der Konfigurationsdateien konnte nicht ermittelt werden." }

# 自动
ui-automatic = { "Automatisch" }

# 恢复前自动保存的备份类型标签
ui-before-restore = { "Vor Wiederherstellung" }

# 手动
ui-manual = { "Manuell" }

# 旧备份删除失败的补充片段（括号形式，可直接拼在完整句后）
ui-old-backups-not-removed = { "; nicht entfernte alte Sicherungen: " }{ $failed }

backup-runtime-state-missing = { "Die Sicherungsverwaltung ist vorübergehend nicht verfügbar.\u000A\u000AFehlerdetails:\u000ADer dafür erforderliche Anwendungszustand ist nicht verfügbar." }

# 备份任务正在进行，请稍候。
ui-a-backup-task-is-running-please-wait = { "Eine Sicherung wird bereits ausgeführt. Bitte warten." }

# 备份任务意外结束，请重试。
ui-backup-task-ended-unexpectedly-try-again = { "Die Sicherung wurde unerwartet beendet. Bitte erneut versuchen." }

# 配置未变化无需重复备份
ui-configuration-unchanged-no-new-backup-needed = { "Keine Änderungen an der Konfiguration – keine neue Sicherung erforderlich." }

# 备份相关操作失败（附错误详情）
backup-task-failed = { "Fehlgeschlagen: Der Sicherungsvorgang konnte nicht abgeschlossen werden.\u000A\u000AFehlerdetails:\u000A" }{ $error }

# 无法读取备份策略（附错误详情）
backup-policy-unavailable = Die Sicherungsrichtlinie konnte nicht gelesen werden. { $error }
backup-history-unavailable = Der Sicherungsverlauf konnte nicht gelesen werden.
backup-config-missing = In der Sicherung fehlt config.toml. Die globalen Einstellungen können nicht wiederhergestellt werden.
backup-cli-completed = Der CLI-Sicherungsvorgang wurde abgeschlossen.

backup-request-not-scheduled = Der Konfigurations- oder Sicherungsvorgang konnte nicht eingeplant werden. Bitte erneut versuchen.
# 导出目标与源备份路径相同
backup-export-source-is-destination = Das Exportziel verweist auf die ursprüngliche Sicherung. Bitte eine andere Datei auswählen.

# 读取备份记录…
ui-loading-backup-history = { "Sicherungsverlauf wird geladen…" }

# 暂无备份记录
ui-no-backup-history = { "Noch keine Sicherungen vorhanden" }

# 上次备份：{}
ui-last-backup = { "Letzte Sicherung: " }{ $date }

# 自动备份失败（附错误详情）
ui-automatic-backup-failed = { "Automatische Sicherung fehlgeschlagen: " }{ $error }

# 正在创建备份…
ui-creating-backup = { "Sicherung wird erstellt…" }

# 备份成功（自动或手动前缀与旧备份删除提示片段）
ui-backup-completed = { "Sicherung abgeschlossen (" }{ $kind }{ ")" }{ $warning }

# 导出 LucidDesk 配置
ui-export-luciddesk-configuration = { "LucidDesk-Konfiguration exportieren" }

# 恢复 LucidDesk 配置
ui-restore-luciddesk-configuration = { "LucidDesk-Konfiguration wiederherstellen" }

# LucidDesk 配置 (*.db)
ui-luciddesk-configuration-db = { "LucidDesk-Konfiguration (*.db)" }

# 恢复确认中不可访问文件夹的补充段（自带首尾换行，仅非空时嵌入）
ui-nthese-folders-are-currently-unavailable-their-mappings-will-be-kept = { "\u000AFolgende Ordner sind derzeit nicht erreichbar. Ihre Panelzuordnungen bleiben erhalten:\u000A" }{ $paths }{ "\u000A" }

# 恢复备份确认正文（面板数、版本、备份路径与可选不可访问文件夹列表）
ui-integrity-and-compatibility-checks-passed-npanels-app-version-n-nres = { "Integrität und Kompatibilität erfolgreich geprüft.\u000APanels: " }{ $panel_count }{ " · Version: " }{ $version }{ "\u000A\u000ADie Wiederherstellung ersetzt aktuelle Einstellungen, Layouts und Ordnerzuordnungen. Tatsächliche Dateien bleiben unverändert.\u000ADer aktuelle Zustand wird vorab automatisch gesichert und kann jederzeit rückgängig gemacht werden.\u000A\u000A" }{ $backup_path }{ "\u000A\u000A" }{ $missing }{ "\u000ADiese Sicherung jetzt wiederherstellen?" }

# 恢复备份
ui-restore-backup = { "Sicherung wiederherstellen" }

# 已取消恢复
ui-restore-canceled = { "Wiederherstellung abgebrochen" }

# 正在保存恢复前备份…
ui-backing-up-current-state = { "Aktueller Zustand wird gesichert…" }

# 恢复未执行（附错误详情）
ui-restore-not-performed = { "Wiederherstellung nicht ausgeführt: " }{ $error }

# 恢复成功可撤销本次恢复
ui-restored-you-can-undo-this-restore = { "Erfolgreich wiederhergestellt. Die Wiederherstellung kann rückgängig gemacht werden." }

# 恢复失败，已还原为恢复前的配置（附错误详情）
ui-restore-failed-rolled-back = { "Wiederherstellung fehlgeschlagen; vorheriger Zustand wurde wiederhergestellt: " }{ $error }

# 恢复失败且回滚也失败（附恢复错误、还原错误与恢复前备份路径）
ui-restore-failed-rollback-failed-previous-backup = { "Fehlgeschlagen: Weder die Sicherung noch die vorherige Konfiguration konnten wiederhergestellt werden. Bitte die unten angegebene Sicherungsdatei aufbewahren.\u000A\u000AFehler beim Wiederherstellen:\u000A" }{ $error }{ "\u000A\u000AFehler beim Zurücksetzen:\u000A" }{ $rollback_error }{ "\u000A\u000ASicherung vor dem Wiederherstellungsversuch:\u000A" }{ $backup_path }

# 设置或备份操作失败（附错误详情）
configuration-operation-failed = { "Fehlgeschlagen: Der Vorgang für Einstellungen oder Sicherungen konnte nicht abgeschlossen werden.\u000A\u000AFehlerdetails:\u000A" }{ $error }

# 正在校验备份…
ui-validating-backup = { "Sicherung wird geprüft…" }

# 旧版备份
ui-legacy-backup = { "Ältere Sicherung" }

# 仅允许删除备份文件夹中的备份文件
ui-only-records-in-the-backup-folder-can-be-deleted = { "Nur Einträge im Sicherungsordner können gelöscht werden." }

# 删除这份备份？此操作不会更改当前配置。
ui-delete-this-backup-your-current-configuration-will-not-change = { "Diese Sicherung wirklich löschen? Die aktuelle Konfiguration bleibt unverändert." }

# 删除备份
ui-delete-backup = { "Sicherung löschen" }

# 正在删除…
ui-deleting = { "Wird gelöscht…" }

# 备份已删除
ui-backup-deleted = { "Sicherung gelöscht" }

backup-export-path-reserved = { "Dieser Speicherort oder Dateiname kann nicht verwendet werden. Bitte einen anderen Ort oder Namen wählen.\u000A\u000AExportbeschränkungen:\u000ADie aktuelle Datenbank darf nicht überschrieben werden. Die Dateinamen workspace.db und config.toml sind nicht zulässig." }

backup-workspace-save-pending = Änderungen am Arbeitsbereich müssen noch gespeichert werden. Bitte gleich erneut versuchen.
backup-source-path-invalid = Bitte eine Sicherungsdatei mit absolutem Pfad auswählen. Steuerzeichen und alternative Datenströme werden nicht unterstützt.
# 恢复来源不能是当前活动的数据库或配置文件
backup-source-path-reserved = Bitte eine eigenständige Sicherungsdatei auswählen. Die aktuelle Datenbank und Konfigurationsdatei sind reserviert.
# 备份文件不是稳定完整的独立副本
backup-source-not-standalone = Bitte eine eigenständige Sicherungsdatei ohne zugehörige WAL-Datei (-wal) auswählen.
# 备份磁盘空间不足
backup-insufficient-space = Nicht genügend Speicherplatz. { $required } Byte erforderlich, { $available } Byte verfügbar.
configuration-reloaded = Die Konfiguration wurde neu geladen und angewendet.

# 正在导出…
ui-exporting = { "Wird exportiert…" }

# 已导出：{}
ui-exported = { "Exportiert: " }{ $path }

# 重命名输入框打开失败（读取桌面字体失败）
ui-could-not-read-desktop-font = { "Das Eingabefeld zum Umbenennen konnte nicht geöffnet werden.\u000A\u000AFehlerdetails:\u000ADie Schriftarteinstellungen des Windows-Desktops konnten nicht gelesen werden." }

# 重命名输入框打开失败（创建字体失败）
ui-could-not-create-rename-font = { "Das Eingabefeld zum Umbenennen konnte nicht geöffnet werden.\u000A\u000AFehlerdetails:\u000ADie für das Eingabefeld benötigte Schriftart konnte nicht erstellt werden." }

# 重命名输入框打开失败（创建或设置外观失败）
ui-could-not-create-icon-name-editor = { "Symbolnamen-Editor konnte nicht erstellt werden" }

# 重命名输入框打开失败（编辑状态设置失败）
ui-could-not-attach-name-editor = { "Das Eingabefeld zum Umbenennen konnte nicht aktiviert werden.\u000A\u000AFehlerdetails:\u000ADer Bearbeitungszustand des Eingabefelds konnte nicht eingerichtet werden." }

# 重命名输入框打开失败（关联面板窗口失败）
ui-could-not-attach-group-editing-state = { "Das Umbenennen in diesem Panel konnte nicht gestartet werden.\u000A\u000AFehlerdetails:\u000ADas Eingabefeld konnte dem Panelfenster nicht zugeordnet werden." }

# 重命名失败
ui-rename-failed = { "Umbenennen fehlgeschlagen" }
# 重命名名称无效（空名称或含路径分隔符）
ui-rename-invalid-item-name = Bitte einen gültigen Namen ohne Pfadtrennzeichen (/ oder \) eingeben.
ui-rename-no-shell-result = Windows hat das Ergebnis der Umbenennung nicht gemeldet.

# 重命名失败（附错误详情）
ui-rename-failed-9e1f = { "Umbenennen fehlgeschlagen: " }{ $error }

# 文件名
ui-name = { "Name" }

# 正在读取文件夹…
ui-loading-folder = { "Ordner wird geladen…" }

# 此文件夹为空
ui-this-folder-is-empty = { "Dieser Ordner ist leer" }

# 正在读取桌面项目…
ui-loading-desktop-items = { "Desktopelemente werden geladen…" }

# 将图标拖入此面板
ui-drag-icons-into-this-group = { "Symbole in dieses Panel ziehen" }

# 桌面面板已连接
ui-desktop-groups-connected = { "Desktoppanels verbunden" }

# 桌面面板不可用提示（代码换行拼接错误详情，值内勿加换行）
desktop-groups-unavailable = { "Desktoppanels sind derzeit nicht verfügbar. Ordnerpanels und Suche funktionieren weiterhin." }

# Explorer 连接已断开，正在等待恢复
ui-explorer-disconnected-waiting-to-reconnect = { "Die Verbindung zum Windows-Explorer wurde getrennt." }

# LucidDesk 设置
ui-luciddesk-settings = { "LucidDesk-Einstellungen" }

# 最小化
ui-minimize = { "Minimieren" }

# 还原
ui-restore = { "Wiederherstellen" }

# 最大化
ui-maximize = { "Maximieren" }

# 关闭
ui-close = { "Schließen" }

# 十六进制色值校验失败提示
ui-invalid-hex-color = Geben Sie einen sechsstelligen Hex-Farbwert ein, z. B. #1A2B3C. Das # ist optional.

# 按下快捷键…
ui-press-a-shortcut = { "Tastenkürzel drücken…" }

# 此快捷键与现有操作冲突或不受支持，请使用字母、数字、功能键或空格，可搭配 Ctrl、Shift、Alt。
ui-shortcut-conflicts-or-is-unsupported-use-letters-digits-function-key = { "Tastenkürzel ungültig oder bereits belegt. Buchstaben, Ziffern, F-Tasten oder Leertaste (optional mit Strg, Umschalt, Alt) verwenden." }
# 全局快捷键与预览快捷键冲突时的错误提示
ui-shortcut-conflict-with-preview = Konflikt mit dem Vorschau-Kürzel. Bitte eine andere Tastenkombination wählen.

# 5 分钟
ui-5-minutes = { "5 Minuten" }

# 15 分钟
ui-15-minutes = { "15 Minuten" }

# 30 分钟
ui-30-minutes = { "30 Minuten" }

# 60 分钟
ui-60-minutes = { "60 Minuten" }

# 最近 10 份
ui-last-10 = { "Letzte 10" }

# 最近 20 份
ui-last-20 = { "Letzte 20" }

# 最近 50 份
ui-last-50 = { "Letzte 50" }

# 恢复…
ui-restore-06f9 = { "Wiederherstellen…" }

# 导出…
ui-export = { "Exportieren…" }

# 删除…
ui-delete = { "Löschen…" }

# 无法初始化设置窗口边框
ui-could-not-initialize-settings-window-frame = { "Das Einstellungsfenster konnte nicht vollständig vorbereitet werden.\u000A\u000AFehlerdetails:\u000ADie Verarbeitung des Fensterrahmens konnte nicht eingerichtet werden." }

# 切换标签页时找不到所属分组或成员
tab-group-unavailable = { "Die Tab-Gruppe wurde nicht gefunden." }

# 目标标签页不属于当前窗口
ui-target-tab-does-not-belong-to-this-panel = { "Der ausgewählte Tab gehört nicht zu diesem Panel." }

# 仅桌面面板支持标签页
ui-only-group-panels-support-tabs = { "Nur Desktoppanels unterstützen Tabs." }

# 请先解锁面板再移动或分离标签页
ui-unlock-the-panel-first = { "Bitte zuerst das Panel entsperren." }

# 新建标签页时内部编号耗尽
tab-id-overflow = { "Ein neuer Tab konnte nicht hinzugefügt werden.\u000A\u000AFehlerdetails:\u000AEs konnte keine neue Tab-ID vergeben werden, da der zulässige Zahlenbereich überschritten wurde." }

# 合并标签页的来源与目标面板条件不满足
ui-select-an-unlocked-group-panel = { "Bitte ein entsperrtes Desktoppanel auswählen." }

# 合并面板时窗口视图已不可用
ui-panel-closed-or-active-tab-changed = { "Das Zusammenführen der Panels kann nicht fortgesetzt werden. Ein ausgewähltes Panel wurde möglicherweise geschlossen oder zu einem anderen Tab gewechselt." }

# 面板合并任务派发失败
panel-merge-dispatch-failed = { "Die ausgewählten Panels konnten nicht zusammengeführt werden." }

# + {remaining} 个标签页（汇总预览标签）
ui-tabs-a81a = { "+ " }{ $remaining }{ " Tabs" }

# 面板窗口子类回调注册失败（生命周期与 DPI 监听）
ui-could-not-register-panel-notifications = { "Die Anwendung konnte nicht vollständig vorbereitet werden.\u000A\u000AFehlerdetails:\u000ABenachrichtigungen über abgeschlossene Hintergrundaufgaben können nicht empfangen werden." }

# 无法初始化无边框面板窗口
ui-could-not-initialize-borderless-group-window = { "Das Panelfenster konnte nicht vollständig vorbereitet werden.\u000A\u000AFehlerdetails:\u000ADas rahmenlose Fenster konnte nicht eingerichtet werden." }

# 桌面状态检查中断自动恢复提示
ui-desktop-audit-thread-stopped-restarting = { "Desktop-Prüfthread beendet; Neustart" }

# 桌面图标变动期间延后同步
ui-desktop-is-changing-group-refresh-deferred = { "Desktop ändert sich; Panelaktualisierung verschoben" }
# 无法读取桌面视图状态
ui-desktop-read-failed = Der Windows-Desktop konnte nicht gelesen werden.

# 桌面图标标识重复时跳过本次同步
ui-duplicate-desktop-identities-group-refresh-deferred = { "Doppelte Desktop-Identitäten; Aktualisierung verschoben" }

# 搜索本机文件…
ui-search-local-files = { "Lokale Dateien suchen…" }

# 搜索暂不可用
ui-search-unavailable = { "Suche nicht verfügbar" }

# 正在搜索…
ui-searching = { "Suche läuft…" }

# 未找到匹配文件
ui-no-matching-files = { "Keine passenden Dateien" }

# 失败状态兜底操作提示
ui-please-try-again = { "Bitte erneut versuchen" }

# 正在查询本机文件索引
ui-searching-the-local-file-index = { "Lokaler Dateiindex wird durchsucht…" }

# 搜索无结果时的关键词建议
ui-try-shorter-keywords-or-check-your-filters = { "Kürzere Suchbegriffe verwenden oder Filter prüfen." }

# 重试 · F5
ui-retry-f5 = { "Erneut versuchen · F5" }

# Everything 返回数据超出大小上限
ui-data-overflow = { "Die Suchergebnisse von Everything können nicht gelesen werden: Die Daten überschreiten den unterstützten Bereich." }

# Everything 返回结果数据不完整
ui-incomplete-data-from-everything = { "Unvollständige Daten von Everything" }

# Everything 返回结果格式不受支持
ui-unsupported-everything-result-format = { "Die Suchergebnisse von Everything können nicht gelesen werden: Format oder Anzahl der Ergebnisse sind ungültig." }

# Everything 返回字符串偏移无效
ui-invalid-offset-from-everything = { "Die Suchergebnisse von Everything können nicht gelesen werden: Die Dateipfaddaten sind ungültig." }

# Everything 返回路径过长
ui-path-from-everything-is-too-long = { "Pfad von Everything zu lang" }

# Everything 返回路径数据不完整
ui-incomplete-path-from-everything = { "Unvollständiger Pfad von Everything" }

# Everything 返回路径格式无效
ui-invalid-path-from-everything = { "Die Suchergebnisse von Everything können nicht gelesen werden: Das Dateipfadformat ist ungültig." }

# Everything 返回相对路径
ui-everything-returned-a-relative-path = { "Dieses Suchergebnis kann nicht verwendet werden: Everything hat keinen vollständigen Dateipfad geliefert." }

# 搜索内容过长或无效
ui-search-query-is-too-long-or-invalid = { "Suchanfrage zu lang oder ungültig" }

# 未连接 Everything（启动并启用 IPC 后重试）
ui-start-everything-enable-ipc-then-refresh = { "Bitte Everything starten, IPC aktivieren und anschließend aktualisieren." }

# Everything 未响应搜索请求（检查 IPC 与版本）
ui-everything-did-not-respond-enable-ipc-in-everything-1-4-or-newer = { "Everything antwortet nicht. Bitte IPC aktivieren (Everything 1.4 oder neuer erforderlich)." }

# Everything 搜索超时
ui-everything-search-timed-out-refresh-shortly = { "Zeitüberschreitung bei der Everything-Suche. Bitte in Kürze aktualisieren." }

# 全局快捷键不符合规则时的提示
ui-use-ctrl-or-alt-with-a-letter-digit-space-or-function-key-avoid-exis = { "Strg oder Alt mit Buchstaben, Ziffern, Leertaste oder F-Tasten kombinieren. System- und Dateikürzel vermeiden." }

# 全局生效；Esc 取消录入
# 全局快捷键注册成功状态说明
ui-global-shortcut-active = Die globale Tastenkombination ist aktiv.

# {} 已被占用或无法注册，请更换快捷键
ui-is-unavailable-choose-another-shortcut = { $shortcut }{ " ist bereits belegt oder nicht verfügbar. Bitte ein anderes Tastenkürzel wählen." }

# 搜索后台通信中断需重开面板
ui-search-thread-stopped-reopen-the-panel = { "Die Suche wurde beendet. Bitte das Suchpanel erneut öffnen." }

# 正在加载更多…
ui-loading-more = { "Weitere werden geladen…" }

# 加载失败 · 点击重试
ui-loading-failed-click-to-retry = { "Laden fehlgeschlagen · Zum Wiederholen klicken" }

# {} 个结果
ui-results = { "Ergebnisse: " }{ $count }

# {} 个结果 · 已选 {} 项
ui-results-selected = { "Ergebnisse: " }{ $total }{ " · Ausgewählt: " }{ $selected }

# 无法创建搜索输入框
ui-could-not-create-search-box = { "Suchfeld konnte nicht erstellt werden" }

# 打开
ui-open = { "Öffnen" }
# 搜索底栏快捷键提示（仅打开）
search-footer-open = { $open_key }: Öffnen
# 搜索底栏快捷键提示（打开与预览）
search-footer-open-preview = { $open_key }: Öffnen · { $preview_key }: Vorschau

# 打开文件位置
ui-open-file-location = { "Dateispeicherort öffnen" }

# 复制
ui-copy = { "Kopieren" }

# 剪切
ui-cut = { "Ausschneiden" }

# 删除
ui-delete-8907 = { "Löschen" }

# 关闭搜索面板
ui-close-search-panel = { "Suchpanel schließen" }

# 搜索结果缺少路径无法打开文件位置
ui-search-result-has-no-file-path = { "Dieses Suchergebnis verweist auf keine lokale Datei." }

# 恢复默认按钮
ui-reset = { "Zurücksetzen" }

# 分页
ui-pages = { "Seiten" }

# 上一页
ui-previous = { "Zurück" }

# 下一页
ui-next = { "Weiter" }

# 预设颜色
ui-color-presets = { "Farbvorlagen" }

# Mica 材质预览描述
ui-soft-wallpaper-tones-keep-content-clear = { "Sanfte Farbtöne des Hintergrundbilds für klare Lesbarkeit." }

# Mica Alt 材质预览描述
ui-stronger-wallpaper-tones-with-a-deeper-base = { "Kräftigere Farbtöne des Hintergrundbilds mit tieferem Grundton." }

# 纯色材质预览描述
ui-choose-a-color-and-opacity = { "Eigene Hintergrundfarbe und Deckkraft wählen." }

# 亚克力与液态玻璃共用的材质预览描述
ui-frosted-glass-reveals-depth-in-the-background = { "Milchglaseffekt mit sanft durchscheinendem Hintergrund." }
# 液态玻璃材质预览描述
ui-liquid-glass-preview-description = Bricht das Hintergrundbild und lässt die Ränder tief und lichtdurchlässig wirken.

# 材质预览尾注
ui-illustration-actual-appearance-depends-on-your-wallpaper = { "Vorschau · Tatsächliche Optik hängt vom Hintergrundbild ab" }

# 文件夹浏览分区
ui-folder-navigation = Navigation
folder-title-icon-color = Farbiges Ordnersymbol
# 彩色文件夹图标开关说明
folder-title-icon-color-description = Zeigt ein farbiges 📁-Symbol neben Ordnerpanel-Titeln. Änderungen gelten sofort.

pane-title-bold = Fette Titel
# 标题加粗开关说明（仅桌面面板显示）
pane-title-bold-description = Titel normaler Panels fett anzeigen.

# 子文件夹打开方式
ui-open-subfolders-in = { "Unterordner öffnen in" }

# 子文件夹默认打开方式说明
folder-entry-mode-hint = Standardaktion beim Doppelklick auf einen Unterordner oder bei der Eingabetaste.

# 在面板内打开（子文件夹打开方式选项）
ui-this-panel = { "Diesem Panel" }

# 在资源管理器中打开（子文件夹打开方式选项）
ui-file-explorer = { "Explorer" }

# 视图与显示列分区
folder-view-section = Ansicht und Spalten

# 默认视图
ui-default-view = { "Standardansicht" }

# 文件夹默认视图说明（仅全局默认设置页）
folder-default-view-description = Ordnerpanels ohne eigene Ansicht übernehmen Änderungen automatisch.

# 恢复文件夹默认视图与显示列
ui-reset-view-defaults = { "Ansicht zurücksetzen" }

# 恢复文件夹面板的默认视图和显示列。
folder-reset-view-description = Standardansicht und sichtbare Spalten für Ordnerpanels zurücksetzen.

# 主题与材质
ui-theme-materials = { "Design & Materialien" }

# 面板布局
ui-panel-layout = { "Panel-Layout" }

# 字体
ui-fonts = { "Schriftarten" }

# 文件夹面板
ui-folder-panels = { "Ordnerpanels" }

# 文件预览
ui-file-preview = { "Dateivorschau" }

# 备份与恢复页面
ui-backup-restore = { "Sichern & Wiederherstellen" }

# 关于
ui-about = { "Info" }

# 管理备份
ui-manage-backups = { "Sicherungen verwalten" }

# 纯色背景颜色编辑页标题
ui-colors = { "Farben" }

# 返回
ui-back = { "Zurück" }

# 面板预览标题（含不透明度百分比）
ui-panel-preview = { "Panelvorschau · " }{ $opacity }{ " %" }

# 自定义颜色
ui-custom-color = { "Eigene Farbe" }

# 红 R
ui-red-r = { "Rot R" }

# 绿 G
ui-green-g = { "Grün G" }

# 蓝 B
ui-blue-b = { "Blau B" }

# 十六进制色值
ui-hex-color = { "HEX-Farbe" }

# 输入六位十六进制颜色，按 Enter 确认。
ui-enter-a-six-digit-hex-color-and-press-enter = { "Sechsstelligen HEX-Farbwert eingeben und Enter drücken." }

# 恢复默认颜色与不透明度
ui-reset-solid-color = { "Volltonfarbe zurücksetzen" }

# 恢复默认颜色说明
ui-restore-the-default-color-and-opacity = { "Standardfarbe und Deckkraft wiederherstellen." }

# 外观
ui-appearance = { "Darstellung" }

# 应用主题
ui-app-theme = { "App-Design" }
ui-follow-global = { "Global" }
panel-general = Allgemein
panel-name = Panelname
panel-window-behavior = Fensterverhalten
panel-title-text = Titel und Text
panel-tab-name = Tabname
panel-window-shared = Für alle Tabs dieses Fensters
panel-auto-collapse-hint = Beim Verlassen einklappen, über der Titelleiste ausklappen.
panel-manual-hover-hint = Manuell eingeklappte Panels kurz öffnen.
panel-current-folder = Aktueller Ordner
panel-folder-root = Zugeordneter Ordner
panel-arrangement = Anordnung
panel-sort-direction = Sortierrichtung
panel-sort-ascending = Aufsteigend
panel-sort-descending = Absteigend

# 跟随系统
ui-system-default = { "Systemeinstellung" }

# 浅色
ui-light = { "Hell" }

# 深色
ui-dark = { "Dunkel" }

# 应用主题下拉说明
ui-app-theme-description = { "Gilt für die Einstellungen und normale Kontextmenüs." }
ui-panel-theme = { "Paneldesign" }
ui-follow-app = { "Wie App" }
ui-theme = { "Design" }
ui-theme-custom = { "Benutzerdefiniert" }
ui-wallpaper-scope = { "Hintergrundbild verwenden für" }
ui-wallpaper-scope-panels = { "Nur Panels" }
ui-wallpaper-scope-app = { "Gesamte App" }
ui-wallpaper-scope-panels-description = { "Die App behält das Windows-Design." }
# 壁纸作用范围为整个应用时的说明
ui-wallpaper-scope-app-description = { "Auch die App folgt dem Hintergrundbild." }
# 跟随壁纸
ui-theme-wallpaper = { "Nach Hintergrundbild" }

# 窗口材质
ui-window-material = { "Fenstermaterial" }

# 亚克力
ui-glass-live = { "Lichtbrechung bei animiertem Hintergrund" }
ui-glass-live-description = { "Bricht animierte Hintergründe (Wallpaper Engine, Lively) in Echtzeit; etwas mehr GPU-Last." }
ui-glass-refraction = { "Lichtbrechung bei statischem Hintergrund" }
ui-glass-refraction-description = { "Greift, wenn die Lichtbrechung für animierte Hintergründe aus oder nicht verfügbar ist." }
ui-liquid-glass = { "Liquid Glass" }
ui-acrylic = { "Acryl" }

# 纯色
ui-solid-color = { "Volltonfarbe" }

# 效果与预览
ui-effects-preview = { "Effekte & Vorschau" }

# Mica · 柔和底色
ui-mica-soft-tones = { "Mica · Sanfte Farbtöne" }

# Mica Alt · 鲜明层次
ui-mica-alt-vivid-depth = { "Mica Alt · Kräftige Farbtöne" }

# 纯色面板
ui-solid-color-panel = { "Einfarbiges Panel" }

# 亚克力 · 磨砂玻璃
ui-acrylic-frosted-glass = { "Acryl · Milchglas" }

# 纯色背景颜色行标题
ui-background-color = { "Hintergrundfarbe" }

# 编辑单色按钮（背景色与主题色共用）
ui-edit-colors = { "Farben bearbeiten" }

# 面板不透明度
ui-panel-opacity = { "Panel-Deckkraft" }

# 效果强度
ui-effect-strength = { "Effektstärke" }

# 从通透到厚实，居中为默认。
ui-from-transparent-to-dense-the-center-is-the-default = { "Von transparent bis deckend; die Mitte ist Standard." }

# 默认
ui-default = { "Standard" }

# 恢复默认效果强度
ui-reset-material = { "Material zurücksetzen" }

# 面板外形
ui-panel-shape = { "Panelform" }

# 圆角大小
ui-corner-radius = { "Eckenradius" }

# 显示边框
ui-show-border = { "Rahmen anzeigen" }

# 边缘吸附
ui-edge-snapping = { "An Kanten ausrichten" }

# 边缘吸附开关说明
ui-snap-to-nearby-panels-and-screen-edges-when-moving = { "Beim Verschieben an Panels und Bildschirmkanten ausrichten." }

# 标签样式
ui-tab-style = { "Tab-Stil" }
ui-tab-style-tab = { "Tab" }
ui-tab-style-button = { "Schaltfläche" }
ui-tab-underline-accent = { "Tab-Unterstreichung in Akzentfarbe" }
ui-tab-underline-accent-description = Nur bei Tabs. Ausgeschaltet wird die Titelfarbe verwendet.
ui-tab-alignment = { "Tab-Ausrichtung" }
ui-tab-alignment-fill = { "Ausfüllen" }
ui-tab-alignment-left = { "Linksbündig" }
# 标题分隔线
ui-header-divider = { "Titeltrennlinie" }

# 面板文字
ui-panel-text = { "Paneltext" }
# 面板文字自动模式说明
ui-panel-text-description = { "„Panel“ nutzt eine Textfarbe. „Lokal“ passt sie je nach Helligkeit des Hintergrunds an." }
# 开启增强文字对比度时隐藏自动选色的提示
ui-panel-text-protected-description = { "Deaktivieren Sie „Kontrasthintergrund“, um die Textfarbe ans Hintergrundbild anzupassen." }

ui-panel-text-adaptive-panel = { "Auto · Panel" }
ui-panel-text-adaptive-local = { "Auto · Lokal" }
ui-follow-theme = { "Wie Design" }

# 浅色文字
ui-light-text = { "Heller Text" }

# 深色文字
ui-dark-text = { "Dunkler Text" }

# 增强文字对比度
ui-text-contrast-backing = { "Kontrasthintergrund" }

# 右键菜单外观
ui-menu-appearance = { "Kontextmenüstil" }
ui-menu-standard = { "Standard" }
ui-menu-immersive = { "Immersiv" }
# 标准菜单外观说明
ui-menu-standard-description = { "App-Design und Standardstärke für Menüs verwenden." }
# 沉浸式菜单外观说明
ui-menu-immersive-description = { "Design, Materialstärke und Textfarbe des Panels übernehmen. Die Lesbarkeit kann leiden." }
ui-text-readability = { "Lesbarkeit" }
# 增强文字对比度开关说明
ui-improve-text-readability-disable-to-preserve-full-transparency = { "Hinterlegt das gesamte Panel hell oder dunkel und deaktiviert die dynamische Textfarbe." }
ui-text-shadow = { "Textschatten" }
# 文字阴影自动模式说明
ui-text-shadow-description = { "„Automatisch“ schattiert nur helle Schrift und nur bei Bedarf." }
ui-text-shadow-on = { "Ein" }
ui-text-shadow-off = { "Aus" }
ui-text-shadow-style = { "Schattenstil" }
# 阴影风格选项说明
ui-text-shadow-style-description = { "Windows entspricht dem Desktop-Schlagschatten; Weich erzeugt einen sanften Schein." }
ui-text-shadow-style-windows = { "Windows" }
ui-text-shadow-style-soft = { "Weich" }
ui-accent-color = { "Akzentfarbe" }
ui-accent-custom = { "Benutzerdefiniert" }
ui-accent-custom-color = { "Eigene Akzentfarbe" }
# 恢复默认主题色行标题
ui-reset-accent-color = { "Systemfarbe verwenden" }

# 图标缩放（同步调整图标大小与间距）
ui-icon-grid-scale = Symbolgröße

# 图标缩放说明（显示文件名时同时调整大小和间距）
ui-adjust-icon-size-and-spacing-together = Größe und Abstand bei Symboltext.

# 重置布局与外观行标题
ui-reset-panel-layout = { "Layout zurücksetzen" }

# 预览服务
ui-preview-service = { "Vorschaudienst" }

# 启用文件预览
ui-enable-file-preview = { "Dateivorschau aktivieren" }

# 预览程序
ui-preview-app = { "Vorschau-App" }

# 快捷键
ui-keyboard-shortcut = { "Tastenkürzel" }

# 预览快捷键
ui-preview-shortcut = { "Vorschau-Tastenkürzel" }
# 空格键名称（快捷键按钮与底栏提示）
key-space = Leertaste

# 预览快捷键仅在面板内选中文件后生效
ui-works-only-within-panels = { "Gilt nur für ausgewählte Dateien innerhalb von Panels." }

# 搜索服务
ui-search-service = { "Suchdienst" }

# 启用搜索面板
ui-enable-search-panel = { "Suchpanel aktivieren" }

# 全局快捷键
ui-global-shortcut = { "Globales Tastenkürzel" }

# GitHub 代码仓库链接按钮
ui-project-website = { "Projektseite" }

# 运行状态
ui-status = { "Status" }

# 操作系统版本信息行标签
ui-operating-system = { "System" }
# 系统版本号获取失败时的界面文本
system-version-unavailable = Windows-Version nicht verfügbar
# 系统修订号未确认时的界面文本（不带前导分隔符）
system-revision-unconfirmed = Revision nicht bestätigt

# 桌面连接
ui-desktop-connection = { "Desktopverbindung" }
desktop-status-connected = Verbunden
desktop-status-unavailable = Getrennt
desktop-status-reconnecting = Verbindungsaufbau
desktop-status-connected-description = LucidDesk verwaltet die Symbole auf dem Windows-Desktop.
desktop-status-reconnecting-description = Verbindung zum Windows-Desktop wird wiederhergestellt…
# 桌面连接未连接状态说明
desktop-status-unavailable-description = Nicht mit dem Windows-Desktop verbunden. Die Verwaltung der Desktopsymbole ist pausiert.

# 重新连接
ui-reconnect = { "Neu verbinden" }

# 已复制
ui-copied = { "Kopiert" }

# 复制诊断
ui-copy-diagnostics = { "Diagnose kopieren" }

# 备份内容范围说明
ui-backups-contain-settings-and-layouts-not-your-actual-files = { "Sicherungen enthalten nur Einstellungen und Panel-Layouts – keine Dateien oder Plugin-Konfigurationen." }

# 配置维护
ui-configuration-maintenance = { "Konfiguration verwalten" }

# 配置目录
ui-configuration-folder = { "Konfigurationsordner" }

# 打开目录
ui-open-folder = { "Ordner öffnen" }

# 重新加载配置
ui-reload-configuration = { "Konfiguration neu laden" }

# 重新加载配置说明
ui-read-configuration-from-disk-and-apply-it-to-this-workspace = { "Konfiguration vom Datenträger laden und anwenden." }

# 重新加载
ui-reload = { "Neu laden" }

# 备份状态读取中
backup-status-pending = Der Sicherungsstatus wurde noch nicht geladen.
backup-protection-title = { "Konfigurationsschutz" }
backup-status-protected = { "Auto-Sicherung aktiv" }
backup-status-manual-only = { "Nur manuell" }
# 备份任务忙碌状态胶囊
backup-status-busy = { "Wird ausgeführt" }
backup-status-failed = { "Fehlgeschlagen" }
# 最近备份摘要（日期、类型与总数）
backup-latest-summary = { "Letzte Sicherung: " }{ $date }{ " (" }{ $kind }{ ") · " }{ $count }{ " gesamt" }
# 概览卡无备份时的引导
backup-empty-summary = { "Noch keine Sicherungen vorhanden. Erstellen Sie jetzt Ihre erste Sicherung." }
backup-export-short = { "Exportieren" }
backup-recent-title = { "Letzte Sicherungen" }
backup-count-badge = { $count }{ " gesamt" }
backup-view-all = { "Alle anzeigen" }
backup-empty-history-hint = { "Manuelle und automatische Sicherungen erscheinen hier." }
backup-policy-section = { "Automatische Sicherung" }
backup-maintenance-summary = { "Konfigurationsordner, neu laden" }
backup-config-folder-description = { "Öffnet den lokalen Konfigurationsordner im Explorer." }

# 备份失败行的标题
ui-backup-status = { "Sicherungsstatus" }

# 查看详情
ui-view-details = { "Details anzeigen" }

# 自动备份
ui-automatic-backups = { "Automatische Sicherung" }

# 自动备份触发条件与最短间隔说明
ui-save-settings-and-layouts-at-the-chosen-interval = { "Einstellungen und Layouts bei Änderungen automatisch sichern. Unveränderte Stände werden nicht doppelt gesichert." }

# 最短备份间隔
ui-backup-interval = { "Mindestintervall" }

# 自动备份保留数量
ui-keep-automatic-backups = { "Automatische Kopien behalten" }

# 自动备份超出保留数量时的删除规则
ui-older-automatic-backups-beyond-this-limit-are-removed = { "Ältere automatische Sicherungen oberhalb dieses Limits werden gelöscht. Manuelle Sicherungen bleiben erhalten." }

# 立即备份
ui-back-up-now = { "Jetzt sichern" }

# 从文件恢复…
ui-restore-from-file = { "Aus Datei wiederherstellen…" }

# 撤销本次恢复
ui-undo-this-restore = { "Wiederherstellung rückgängig" }

# 撤销本次恢复说明
ui-return-to-the-configuration-before-this-restore = { "Zu den Einstellungen und Layouts vor dieser Wiederherstellung zurückkehren." }

# 撤销本次恢复按钮（弹出确认框）
ui-undo-restore = { "Wiederherstellung rückgängig…" }

# 备份列表排序与保留规则
ui-newest-first-manual-backups-are-not-automatically-removed = { "Neueste zuerst. Manuelle Sicherungen werden nicht automatisch gelöscht." }

# 备份文件夹
ui-backup-folder = { "Sicherungsordner" }

# 备份记录
ui-backup-history = { "Sicherungsverlauf" }

# 管理…
ui-manage = { "Verwalten…" }

# 暂无备份
ui-no-backups = { "Keine Sicherungen" }

# {} / {} · 共 {} 份
ui-total = { $page }{ " / " }{ $pages }{ " · Gesamt: " }{ $count }

# 当前字体
ui-current-font = { "Aktuelle Schrift" }

# 可用字体
ui-available-fonts = { "Verfügbare Schriften" }

# 字体搜索无结果时的标题
ui-no-fonts-available = { "Keine Schriften verfügbar" }

# 恢复默认字体
ui-reset-font = { "Schrift zurücksetzen" }

# 桌面面板
ui-desktop-panel = { "Desktoppanel" }

language-title = Sprache

language-system = Systemeinstellung

graphics-section = Grafik

graphics-mode = GPU-Beschleunigung

graphics-auto = Automatisch

# CPU 软件渲染状态名称（代入状态句）
graphics-software = Software (WARP)

# GPU 加速开关说明
graphics-mode-hint = Verwendet nach Möglichkeit die GPU. Bei ausgeschalteter Option rendert die CPU.

# 当前渲染设备状态
graphics-active = Aktiv ist { $device }.

# 首选 GPU 不可用已回退状态
graphics-fallback = Das bevorzugte Gerät ist nicht verfügbar. Verwendet wird { $device }.

# 环境变量强制 WARP 状态说明
graphics-forced = Die Umgebungsvariable LUCIDDESK_RENDERER erzwingt WARP.

# 渲染用 GPU 下拉标签
graphics-adapter = GPU für das Rendering

graphics-adapter-hint = Bei „Automatisch“ wählt Windows die GPU. Änderungen gelten sofort.

# 未检测到可用 GPU 时下拉说明
graphics-no-adapters = Keine Hardware-GPU erkannt.

# 所选 GPU 不在列表时的占位文本
graphics-missing = Gewählte GPU nicht verfügbar

# 字体不可用错误提示
font-unavailable = Schriftart nicht installiert oder unterstützt die aktuelle Sprache nicht.

ui-project-resources = { "Projektressourcen" }

# 更新日志链接（CHANGELOG 历史页）
ui-release-history = { "Änderungsprotokoll" }

ui-report-an-issue = { "Problem melden" }

ui-changelog-url = { "https://github.com/Yuch3nE/luciddesk/blob/main/CHANGELOG.en.md" }

font-fallback = Ersatzschriftart: { $font }
font-preview = Desktoppanels · Dateivorschau  ÄÖÜ 0123

show-panels-enable = Globales Tastenkürzel aktivieren

show-panels-description = Holt alle Panels in den Vordergrund, ohne ihre jeweiligen Vordergrund-Einstellungen zu ändern.

# 显示所有面板全局快捷键未开启时的说明
show-panels-disabled = Standardmäßig deaktiviert. Aktivieren, um alle Panels per Tastenkürzel in den Vordergrund zu holen.

font-search = Schriftnamen suchen
# 字体搜索无结果时的说明
font-search-empty = Keine passenden Schriftarten gefunden. Suchbegriff ändern oder Suche leeren.

font-loading = Schriftarten werden geladen…
font-load-failed = Schriftarten konnten nicht geladen werden. Seite erneut öffnen.

tray-search = Dateien suchen
tray-refresh-all = Alle Panels aktualisieren
tray-desktop-disconnected = Desktop getrennt · Neu verbinden
tray-show-hidden-panels = Ausgeblendete Panels anzeigen
# 托盘菜单有可用更新项
tray-update-available = Update verfügbar (v{ $version })

# 重命名面板或标签页
ui-rename-panel = { "Umbenennen" }

# Windows 11 风格右键菜单开关
compact-menu-title = Windows-11-Kontextmenüs verwenden
# Windows 11 风格右键菜单说明
compact-menu-description = Ausschalten, um beim nächsten Rechtsklick das klassische Menü zu öffnen.
# Manuelle Updates
update-title = Softwareupdates
update-store-managed = Der Microsoft Store verwaltet Updates für diese Version.
update-open-store = Im Microsoft Store anzeigen
update-package-managed = Verwenden Sie für Updates die ursprüngliche Installationsquelle.
update-check = Updates suchen
update-open-page = Zur Download-Seite
# 重新检查更新按钮
update-retry-check = Erneut prüfen
update-checking = Suche nach Updates…
update-current = LucidDesk ist auf dem neuesten Stand.
update-available = Version { $version } ist verfügbar
# 手动检查更新失败状态（原始错误写入日志）
update-failed = Suche fehlgeschlagen. Bitte erneut versuchen.
# 更新弹窗/取消等辅助动作失败原因
update-operation-failed = Die Update-Aktion konnte nicht abgeschlossen werden. Bitte später erneut versuchen.
# 更新下载来源标签（CNB / GitHub）
update-route = Updatequelle
update-route-auto = Auto
update-auto-check = Automatisch nach Updates suchen

# 登录启动
startup-general = Allgemein
startup-section = Start
startup-title = Bei Anmeldung starten
startup-status = Autostartstatus
startup-approval-unknown = Der Autostarteintrag verweist auf diese Version. Ob Windows den Start erlaubt, ist unklar.
startup-remove-entry = Autostarteintrag entfernen
startup-not-applied = Die Autostarteinstellung wurde nicht übernommen.
startup-off = Deaktiviert.
startup-enabled = Startet automatisch bei der Anmeldung.
startup-windows-disabled = In den Windows-Autostart-Apps deaktiviert. Aktivieren Sie es in den Windows-Einstellungen.
startup-unknown = Windows-Autostartstatus konnte nicht geprüft werden.
startup-other-location = Der Autostart verweist auf eine andere LucidDesk-Installation und wurde nicht überschrieben.
startup-custom-command = Ein benutzerdefinierter Startbefehl ist eingerichtet. Verwalten Sie ihn in den Windows-Autostart-Apps.
startup-msix-desktop-enabled = Die Desktopversion ist beim Start aktiviert. Deaktivieren Sie sie in den Windows-Autostart-Apps, damit nicht beide starten.
startup-msix-desktop-unconfirmed = Der Autostartstatus der Desktopversion konnte nicht geprüft werden. Prüfen Sie die Windows-Autostart-Apps.
startup-transfer-toggle = Der Autostart verweist auf eine andere LucidDesk-Installation. Schalten Sie den Autostart hier ein, um den Pfad zu wechseln.
startup-transfer-title = Autostart-Version wechseln
startup-transfer-intro = Beim Anmelden wird künftig diese Version von LucidDesk gestartet.
startup-transfer-from = Aktueller Pfad
startup-transfer-to = Neuer Pfad
startup-transfer-note = Die Einstellung in den Windows-Autostart-Apps bleibt unverändert.
startup-transfer-action = Zu dieser Version wechseln
startup-transfer-unavailable = Nur von LucidDesk erstellte Autostarteinträge können umgestellt werden.
startup-transfer-changed = Der Autostarteintrag wurde geändert. Prüfen Sie den Status und versuchen Sie es erneut.
startup-manage = Windows-Autostart verwalten
startup-invalid-path = Ungültiger App-Pfad oder Startbefehl mit mehr als 260 Zeichen.
# 启动项状态在操作前被外部改变
startup-state-changed = Der Autostart-Eintrag wurde geändert. Aktualisieren und erneut versuchen.
# 启动项后台 worker 断开
startup-worker-disconnected = Die Aktualisierung des Autostart-Status wurde unterbrochen. Erneut versuchen.
# 启动项系统接口访问失败的用户原因
startup-os-failed = Zugriff auf Windows-Autostart-Einstellungen nicht möglich. Berechtigungen prüfen und erneut versuchen.
startup-user-disabled = In den Windows-Autostart-Apps deaktiviert. Aktivieren Sie es dort erneut.
startup-policy-disabled = Durch Systemrichtlinie deaktiviert.
startup-policy-enabled = Durch Systemrichtlinie aktiviert.
startup-working = Autostartstatus wird aktualisiert…
startup-package-invalid = Die App-Paketidentität oder die MSIX-Markierung konnte nicht bestätigt werden. Die Autostarteinstellungen lassen sich derzeit weder lesen noch ändern.

title-emoji-rendering = Farbige Emojis
title-emoji-rendering-description = Emojis in Panel- und Tab-Titeln farbig anzeigen. Änderungen gelten sofort.

ui-desktop-connection-warning = { "Desktoppanels sind vorübergehend nicht verfügbar. Ordnerpanels und Suche bleiben nutzbar.\u000ALucidDesk versucht automatisch, die Verbindung wiederherzustellen.\u000A\u000AVerbindungsdetails:\u000A" }{ $error }{ "\u000A\u000A" }{ $log }
desktop-diagnostic-id = Diagnose-ID { $id }
ui-desktop-log-failed = { "Das Diagnoseprotokoll konnte nicht geschrieben werden. Bitte diese Meldung zur Fehleranalyse kopieren.\u000A\u000AFehler beim Schreiben des Protokolls:\u000A" }{ $error }

diagnostics-section = Diagnoseprotokolle
# 诊断日志级别标签
diagnostics-level = Protokollstufe

# Agent 集成
agent-section = Automatisierung
agent-cli-title = CLI- und Agent-Steuerung erlauben
agent-cli-description = Lokalen CLI-Tools und Agents erlauben, Status abzufragen, Einstellungen zu ändern und Panels zu verwalten.
agent-skill-title = Agent-Skills einrichten
agent-skill-description = Installationsanweisung kopieren und zur Einrichtung an den Agent senden.
# Agent 技能安装提示词（复制给 Agent 执行）
agent-install-prompt = Installiere oder aktualisiere den LucidDesk-Skill für diesen Agenten. Der JSON-Wert { $path } ist der Quellpfad. Lies references/installation.md und prüfe SKILL.md sowie references/manifest.md. Erstelle mit der beiliegenden Offline-CLI eine Vorschau über { $preview }. Prüfe Ziel und Version und ersetze zur Installation --agent durch --json. Für die manuelle Installation kopiere den gesamten Ordner luciddesk-control vor dem Austausch in ein temporäres Verzeichnis und prüfe ihn. Erhalte lokale Änderungen, alte Kopien ohne Manifest und andere Skills. Frage bei unklarem Ziel oder Konflikten nach. Kein Downgrade, kein Download, kein Start von LucidDesk und keine Desktopänderungen. Melde nur Ziel, Version, Dateianzahl und Ergebnis.
# 配套技能目录校验失败（附路径与英文原因）
agent-install-invalid = Der mitgelieferte Skill unter { $path } konnte nicht geprüft werden. { $reason }

ui-auto-arrange-icons = Symbole automatisch anordnen

ui-align-icons-to-grid = Am Raster ausrichten

ui-sort-by = Sortieren nach

panel-layout-compact = Automatisch
panel-layout-grid = Raster
panel-layout-free = Frei
panel-layout-compact-description = Lücken schließen.
panel-layout-grid-description = Lücken zulassen.
panel-layout-free-description = Frei positionieren.
monitor-title = Systemmonitor

monitor-settings = Systemmonitor-Einstellungen

plugins-title = Plugins
# 插件页顶部说明
plugins-description = Installierte Plugins verwalten. Änderungen gelten sofort; nach Plugin-Updates neu starten.
# 无插件空态说明
plugins-empty = Keine Plugins installiert. Plugin-DLLs im Ordner „plugins“ neben der App ablegen und neu starten.

plugins-manage = Plugins verwalten
# 启用或调用不存在的插件
plugin-error-not-installed = Das Plugin ist nicht installiert oder wurde entfernt. Prüfen Sie den plugins-Ordner und starten Sie LucidDesk neu.
# 插件配置目录或 TOML 配置读写失败
plugin-error-config = Plugin-Konfiguration konnte nicht gelesen oder geschrieben werden. Berechtigungen des plugins-Ordners und Dateiformat prüfen.
# 插件或插件设置页当前不可用
plugin-error-unavailable = Das Plugin ist derzeit nicht verfügbar. Aktivierung prüfen und erneut versuchen.
# 插件调用或设置动作失败
plugin-error-action-failed = Die Plugin-Aktion konnte nicht abgeschlossen werden. Erneut versuchen oder LucidDesk neu starten; Details über Diagnose kopieren.
# 监控子进程启动或跟踪失败
plugin-error-monitor-start = Die Systemmonitor-Komponente konnte nicht gestartet werden. Erneut versuchen oder Diagnoseprotokoll prüfen.

# 共享错误展示
error-open-action = „{ $action }“ konnte nicht geöffnet werden. Versuchen Sie es später erneut.
copy-retry = Erneut kopieren
error-copy-clipboard = Kopieren in die Zwischenablage fehlgeschlagen. Schließen Sie andere Programme, die darauf zugreifen, und versuchen Sie es erneut.
# 设置保存失败提示
error-save-setting = Die Einstellung konnte nicht gespeichert werden. Prüfen Sie die Schreibrechte für den Datenordner und versuchen Sie es erneut.
# 数据库读写失败的用户原因
error-store-database = Die Datenbank konnte nicht gelesen oder geschrieben werden. Erneut versuchen oder bei anhaltendem Fehler Speicherplatz prüfen und Diagnose kopieren.
# 配置或工作区数据校验无效的用户原因
error-store-invalid-data = Einstellungen oder Arbeitsbereichsdaten sind ungültig. Sicherung wiederherstellen oder Diagnose für Details kopieren.
# config.toml 被外部修改导致拒绝保存
error-config-modified = Die Konfigurationsdatei wurde von einem anderen Programm geändert. Bitte vor dem Speichern neu laden.
# 数据库版本或结构不兼容
error-db-incompatible = Version oder Struktur der Datendatei wird nicht unterstützt. Bitte die passende Version von LucidDesk verwenden.
# 备份数据库缺少工作区表
error-backup-missing-tables = Der Sicherungsdatenbank fehlen Arbeitsbereichstabellen. Wiederherstellung nicht möglich.
error-open-link = Der Link konnte nicht geöffnet werden. Prüfen Sie die Einstellungen des Standardbrowsers und versuchen Sie es erneut.
input-check-title = Eingabe überprüfen
error-operation-title = Vorgang konnte nicht abgeschlossen werden
# 启动失败弹窗标题
error-startup-title = Start nicht möglich
error-connection-title = { "Desktopverbindung nicht verfügbar" }
error-unknown = { "Es wurden keine Fehlerdetails angegeben." }

error-open-item = { "Das ausgewählte Element kann nicht geöffnet werden.\u000A\u000AElement:\u000A" }{ $path }{ "\u000A\u000AFehlerdetails:\u000A" }{ $error }

settings-nav-panel = Panel
settings-nav-basics = Grundeinstellungen
settings-nav-appearance = Panels & Darstellung
settings-nav-files = Dateien & Ordnung
settings-nav-maintenance = Wartung & Support

desktop-gesture-section = Desktop-Aktionen
# 双击桌面空白处隐藏图标与面板开关
desktop-gesture-title = Desktop per Doppelklick ausblenden
desktop-gesture-description = Auf eine freie Desktopfläche doppelklicken, um alle Symbole und Panels auszublenden. Erneut doppelklicken zum Einblenden.

update-view = Update ansehen
# 当前版本更新说明窗口标题
update-current-notes = Neuerungen
# 查看当前版本更新说明按钮
update-view-current-notes = Neuerungen anzeigen
update-dialog-version = Aktuelle Version: { $version }.
update-dialog-version-restart = { "Aktuelle Version: " }{ $version }{ "." }{ " " }{ "LucidDesk wird für die Installation geschlossen und danach automatisch wieder geöffnet." }
update-notes-loading = Versionshinweise werden geladen…
update-notes-unavailable = Die Versionshinweise sind derzeit nicht verfügbar.
# 更新说明摘要主题与更新条数
update-notes-summary = Themen: { $topics } · Änderungen: { $updates }
# 新增角标
update-note-tone-feature = Neu
# 改进角标
update-note-tone-improvement = Optimiert
# 修复角标
update-note-tone-fix = Behoben
# 性能角标
update-note-tone-performance = Leistung
# 文档角标
update-note-tone-docs = Doku
# 发布/包角标
update-note-tone-packaging = Paket
# 移除角标
update-note-tone-removed = Entfernt
# 提示角标
update-note-tone-warning = Hinweis
# 中性更新角标
update-note-tone-neutral = Update
# 更新说明无子标题时的兜底分组标题
update-notes-default-section = Änderungen
update-download-package = Update herunterladen
update-retry-download = Download wiederholen
update-ready = Das Update wurde geprüft und ist zur Installation bereit.
update-install-restart = Installieren und neu starten
update-later = Später
update-preparing = Update wird vorbereitet…
# 更新失败标题与状态
update-install-failed = Das Update ist fehlgeschlagen.
update-downloading = Update wird heruntergeladen… { $percent } %
update-verifying = Update wird überprüft…
update-extracting = Update wird entpackt…
update-awaiting-confirmation = Warten auf die Update-Bestätigung…
update-applying = Update wird installiert…
update-canceling = Update wird abgebrochen…
# 发现新版本但更新包验证失败的状态（完整原因写日志）
update-available-unverified = Version { $version } verfügbar, aber die Paketprüfung ist fehlgeschlagen
# ZIP 版上次更新中断后的恢复指引
update-recovery-required = Das letzte Update wurde nicht abgeschlossen. Programmdateien mit dem vollständigen Installationspaket überschreiben (Benutzerdaten bleiben erhalten), anschließend den Wiederherstellungsordner { $folder } entfernen und LucidDesk neu starten.
update-restart = Version { $version } wurde überprüft. LucidDesk jetzt neu starten und das Update installieren?

ui-snap-gap = Einrastabstand
ui-snap-gap-description = Bei 0 bleibt kein Abstand.

ui-rendering-mode = Darstellungsmodus
ui-system-rendering = Systemdarstellung
ui-custom-rendering = Eigene Darstellung
# 渲染模式说明（自定义渲染无窗口阴影）
ui-rendering-mode-description = Systemdarstellung nutzt Windows-Rundungen und Schatten; eigene Darstellung ermöglicht frei einstellbare Rundungen (ohne Schatten).

ui-corner-style = Eckenstil
ui-corners-standard = Normale Rundung
ui-corners-small = Kleine Rundung
ui-system-corner-style-description = Systemrundung wählen; der Fensterschatten passt sich automatisch an.
ui-corners-square = Eckig

ui-homepage = Website
ui-user-guide = Handbuch
ui-privacy-policy = Datenschutz
edition-installed = Installiert
edition-portable = Portabel
edition-standard = Standard-ZIP
edition-managed = Verwaltet
edition-development = Entwicklerversion
update-last-checked = Zuletzt geprüft { $time }

# 仅图标模式开关
icon-only-title = Nur Symbole
icon-only-description = Dateinamen ausblenden und beim Darüberfahren anzeigen.

icon-size-title = Symbolgröße
icon-size-small = Klein
icon-size-medium = Mittel
icon-size-large = Groß

panel-view-sorting-section = Ansicht und Sortierung
shortcut-arrows-title = Verknüpfungspfeile

panel-snapping-section = { "Verschieben und Einrasten" }

# 重置布局与外观设置的后果说明
panel-reset-description = Form, Text, Symbole, Anordnung und Einrasten zurücksetzen.

menu-icons-with-names = Symbole und Namen
menu-icons-only = Nur Symbole

folder-columns-title = Listenspalten
folder-columns-description = Zusätzliche Spalten für die Listenansicht wählen (Name bleibt immer sichtbar).

startup-toggle-description = LucidDesk nach der Windows-Anmeldung automatisch starten.

agent-copy-prompt = Anweisung kopieren

log-level-error = Fehler (ERROR)

log-level-warn = Warnung (WARN)

log-level-info = Information (INFO)

log-level-debug = Debug (DEBUG)

log-level-trace = Trace (TRACE)

font-clear-search = Suche leeren

font-list-hint = Nur Schriftarten für die aktuelle Oberflächensprache werden angezeigt.

backup-restore-state-changed = Die Konfiguration wurde während der Vorbereitung geändert. Die Wiederherstellung wurde abgebrochen; bitte die Sicherung erneut auswählen. Die aktuelle Konfiguration bleibt unverändert.

ui-search-more-actions = Weitere Aktionen

# 桌面自动分类
classification-title = Automatische Klassifizierung
organizer-rules = Regeln verwalten
organizer-preview-description = Vorschau für nicht gruppierte Desktopsymbole anhand der gespeicherten Regeln.
# 自动分类概览说明（强调不移动磁盘原文件）
classification-description = Ordnet nicht gruppierte Desktopsymbole anhand von Regeln Gruppen zu, ohne Dateien auf der Festplatte zu verschieben.
classification-auto = Neue Symbole automatisch sortieren
# 自动整理新图标说明
classification-auto-description = Sortiert nur neu hinzugefügte Desktopsymbole automatisch. Für vorhandene Symbole „Jetzt sortieren“ zur Vorschau verwenden.
classification-preview-title = Sortiervorschau
classification-preview-empty = Es gibt keine nicht gruppierten Desktopsymbole.
classification-preview-differences = Änderungen in der Vorschau
classification-preview-moves = Zu sortierende Symbole
classification-preview-skipped = Übersprungene Symbole
classification-preview-destination = { $target } · Regel { $rule }
organizer-group-count = { $count } Symbole
organizer-matched-rule = Regel { $rule }
# 正在应用整理进度标题
classification-apply-in-progress = Sortierung wird angewendet
# 正在撤销上次整理进度标题
classification-undo-in-progress = Sortierung wird rückgängig gemacht
# 待整理图标计数标签
organizer-to-group = Einzuordnen
organizer-skipped = Übersprungen
# 撤销结果中未恢复的图标数量标签
organizer-undo-not-restored = Nicht wiederhergestellt
organizer-review-changes = Desktop oder Regeln wurden geändert. Bitte die aktualisierte Vorschau vor dem Bestätigen prüfen.
# 规则变更后预览过期的提示
organizer-preview-stale = Regeln wurden geändert. Auf „Vorschau aktualisieren“ klicken, um die aktuellen Ergebnisse anzuzeigen.
classification-preview-changed = Vorschau aktualisiert
classification-preview-confirm = Sortierung bestätigen
classification-diff-added = Hinzugefügt
classification-diff-removed = Entfernt
classification-diff-changed = Geändert
classification-diff-transition = { $before } → { $after }
# 跳过原因：下载临时文件扩展名或 ~$ 锁文件前缀
classification-skip-download = Wird heruntergeladen oder von einer anderen App verwendet
# 跳过原因：.tmp 文件未到 60 秒静置窗口
classification-skip-temporary = Temporäre Datei wird noch geschrieben
classification-skip-unknown-time = Zeitinformationen der Datei nicht lesbar
classification-skip-virtual = Virtuelles Systemsymbol
classification-skip-target = Zielgruppe der passenden Regel ist nicht verfügbar
classification-skip-no-match = Keine aktivierte Regel passt
classification-undo-organize = Letzte Sortierung rückgängig
organizer-undo-heading = Rückgängig gemacht
organizer-undo-summary = Ergebnis der Wiederherstellung
organizer-restored = Wiederhergestellt
classification-desktop-unavailable = Die Desktopintegration ist beschäftigt oder getrennt.
classification-rules = Klassifizierungsregeln
classification-priority = Regeln werden von oben nach unten geprüft; die erste passende verfügbare Regel gilt. Zum Neuordnen ziehen.
classification-add = Regel hinzufügen
organizer-rule-templates = Regelvorlagen
organizer-refresh-preview = Vorschau aktualisieren
organizer-generate-preview = Vorschau erstellen
organizer-return-to-preview = Zurück zur Vorschau
classification-template-documents = Dokumente
classification-template-images = Bilder
classification-template-archives = Archive
classification-template-shortcuts = Verknüpfungen
classification-template-videos = Videos
classification-template-audio = Audio
classification-template-installers = Programme und Installer
classification-test = Regel testen
classification-test-count = { $count } ungruppierte Symbole bei Aktivierung
# 试匹配中被前序规则优先命中的补充计数
classification-test-prior = { $count } durch frühere Regeln erfasst
classification-choose-target = Gruppe auswählen
classification-run = Jetzt sortieren
classification-preview-apply = Anwenden
classification-empty = Noch keine Regeln
# 无规则时的添加引导
classification-add-hint = Auf „Regel hinzufügen“ klicken oder eine Regelvorlage auswählen.
classification-missing = Zielgruppe fehlt
classification-item-type = Symboltyp
classification-item-type-any = Beliebiger Typ
classification-item-type-file = Datei
classification-item-type-folder = Ordner
classification-item-type-shortcut = Verknüpfung
classification-extensions = Dateiendungen
# 关键词输入框标签
classification-keyword = Schlüsselwort
classification-regex = Regulären Ausdruck verwenden
classification-pattern = Regulärer Ausdruck
classification-enabled = Aktiv
classification-edit = Regel bearbeiten
classification-delete = Löschen
classification-up = Nach oben
classification-down = Nach unten
organizer-applied-heading = Sortierung abgeschlossen
# 整理完成已整理计数标签
organizer-organized = Sortiert
# 已整理的图标统计标签
organizer-organized-icons = Sortierte Symbole
classification-no-target = Zuerst eine Desktopgruppe erstellen oder auswählen.
classification-conflict = Die Regeln wurden anderweitig geändert. Bitte den Editor schließen und erneut öffnen.
classification-reorder = Ziehen oder Alt+↑/↓ zum Ändern der Priorität
classification-target = Zielgruppe
classification-conditions = Bedingungen
# 普通文本关键词模式的扩展名与条件提示
classification-extensions-hint = Dateiendungen durch Kommas trennen (z. B. pdf, docx); das Schlüsselwort prüft den Symbolnamen. Mindestens einen Typ oder eine Bedingung angeben.
# 正则模式条件输入提示
classification-regex-hint = Regex-Beispiel: ^(Bericht|Rechnung)[0-9]+$; Dateiendungen durch Kommas trennen. Mindestens einen Typ oder eine Bedingung angeben.
classification-regex-invalid = Ungültiger regulärer Ausdruck. Bitte Syntax und Länge prüfen.
# 缺少匹配条件校验错误
classification-condition-required = Bitte einen Symboltyp wählen oder mindestens eine Bedingung angeben.
# 普通文本与正则表达式关键词冲突
classification-keyword-conflict = Pro Regel kann nur einfacher Text oder ein regulärer Ausdruck verwendet werden.
# 关键词输入为空
classification-keyword-blank = Bitte ein Schlüsselwort oder einen regulären Ausdruck eingeben.
classification-extension-invalid = Dateiendungen wie pdf oder .pdf eingeben – ohne Leerzeichen, Platzhalter oder unzulässige Zeichen.
classification-rule-limit = Es können höchstens 256 Klassifizierungsregeln gespeichert werden.
classification-save = Speichern
classification-cancel = Abbrechen

dialog-confirm = OK
dialog-cancel = Abbrechen

classification-actions = Aktionen

classification-delete-confirm-title = Regel löschen
# 删除规则确认正文（序号与目标分组名）
classification-delete-confirm-body = Regel { $position } für die Zielgruppe „{ $group }“ löschen?
classification-deleted = Regel gelöscht
classification-deleted-count = { $count } Regeln gelöscht
classification-undo = Löschen rückgängig
ui-everything-running = Everything wird ausgeführt
ui-peek-running = PowerToys Peek wird ausgeführt
ui-quicklook-running = QuickLook wird ausgeführt
ui-checking-program-status = Es wird geprüft, ob die App ausgeführt wird…
panel-view-defaults-section = Symbolanzeige und Anordnung
classification-overview-title = Automatische Desktop-Sortierung
# 自动整理状态胶囊（已启用）
classification-status-enabled = Auto-Sortierung aktiv
classification-status-manual = Nur manuell
# 目标分组失效的规则条数胶囊
classification-status-missing = { $count } Ziele fehlen
# 概览页空规则说明
classification-empty-overview = Noch keine Regeln vorhanden. Starten Sie mit einer Vorlage unten – Originaldateien bleiben unverändert.
# 概览页规则摘要（目标分组与不移动磁盘原文件）
classification-overview-summary = { $enabled } von { $total } Regeln aktiv · Ordnet ungruppierte Symbole ein, ohne Originaldateien zu verändern.
classification-enabled-badge = { $enabled } / { $total } aktiv
classification-templates-heading = Mit Vorlage starten
classification-templates-hint = Vorlage auswählen, Zielpanel festlegen und speichern.
ui-show-more-options = Weitere Optionen anzeigen
ui-share = Freigeben
ui-copy-as-path = Als Pfad kopieren
