# LucidDesk interface. Keep message IDs and variable names stable.

# 无法加载应用图标（附错误详情）
ui-could-not-load-app-icon = { "Не удалось загрузить значок LucidDesk.\u000A\u000AСведения об ошибке:\u000A" }{ $error }

# 无法注册托盘恢复消息
ui-could-not-register-tray-recovery-message = { "Не удалось завершить настройку значка в области уведомлений.\u000A\u000AСведения об ошибке:\u000AНе удалось настроить получение уведомлений о повторном создании панели задач Windows." }

# LucidDesk · 桌面面板与文件整理
ui-luciddesk-desktop-organization = { "LucidDesk · Организация рабочего стола" }

# 无法添加 LucidDesk 托盘图标
ui-could-not-add-luciddesk-tray-icon = { "Не удалось добавить значок LucidDesk в область уведомлений." }

# 无法初始化托盘交互
ui-could-not-initialize-tray-interaction = { "Не удалось включить значок LucidDesk в области уведомлений.\u000A\u000AСведения об ошибке:\u000AWindows не приняла настройки взаимодействия со значком." }

# 显示面板
ui-show-panels = { "Показать все панели" }

# 新建面板
ui-new-group = { "Новая панель" }
# 新面板默认标题（区别于菜单“新建面板”命令）
ui-new-panel-title = Новая панель

# 新建文件夹面板…
ui-new-folder-panel = { "Новая панель папки…" }

# 设置
ui-settings = { "Настройки" }
# 面板右键菜单与单面板设置窗口标题
ui-panel-settings = { "Настройки панели" }

ui-panel-background = { "Показывать фон" }
# 关闭显示背景后的说明
ui-panel-background-description = { "Скрывает материал фона панели, чтобы был виден рабочий стол." }
# 恢复此面板默认设置
ui-reset-panel-settings = { "Сбросить настройки" }
# 恢复此面板默认设置的确认正文
ui-reset-panel-confirm = Вернуть панель «{ $panel }» к настройкам по умолчанию? Пользовательские настройки разметки, вида и внешнего вида этой панели будут сброшены до значений по умолчанию.
ui-reset-panel-shared = Для всех вкладок этого окна также будут восстановлены общие настройки стиля и выравнивания вкладок и разворачивания при наведении.

# 退出 LucidDesk
ui-exit-luciddesk = { "Выйти из LucidDesk" }

# 无法打开所选项目
ui-could-not-schedule-opening-the-item = { "Не удалось открыть выбранный элемент. Повторите попытку." }

# 面板已关闭或当前不可用
ui-panel-closed = { "Эта панель закрыта или сейчас недоступна." }

# 非文件夹面板不能更换文件夹
ui-this-is-not-a-folder-panel = { "Это не панель папки, поэтому изменить папку нельзя." }

# 文件操作失败（附错误详情）
ui-file-operation-failed = { "Не удалось завершить операцию с файлами.\u000A\u000AСведения об ошибке:\u000A" }{ $error }

# 无法执行此文件操作
ui-could-not-schedule-file-operation = { "Не удалось выполнить операцию с файлами. Повторите попытку." }

rename-context-unavailable = { "Не удалось продолжить переименование.\u000A\u000AСведения об ошибке:\u000AСостояние приложения, необходимое для этой операции, больше недоступно." }

# Everything 搜索
ui-everything-search = { "Поиск Everything" }

# 找不到此面板
ui-group-not-found = { "Эта панель не найдена." }

# 无法读取文件夹（附路径与权限提示及错误详情）
ui-cannot-read-folder-check-the-path-and-permissions-n = { "Не удалось прочитать содержимое этой папки. Проверьте путь и права доступа.\u000A\u000AСведения об ошибке:\u000A" }{ $error }

# 选择要显示的文件夹
ui-select-a-folder-to-display = { "Выберите папку для отображения" }

# 无法打开文件夹选择器
ui-could-not-open-folder-picker = { "Не удалось открыть окно выбора папки." }

# 检测到第三方桌面管理软件时的补充指引
desktop-manager-guidance = Обнаружен компонент рабочего стола { $manager }, но пока неясно, вызывает ли он эту проблему. Если проблема сохраняется, приостановите управление значками рабочего стола в этом приложении и повторите попытку.
# 桌面图标已被其他连接管理或正在恢复
desktop-owner-busy = Значками рабочего стола управляет другое подключение (например, другой экземпляр LucidDesk), либо они всё ещё восстанавливаются. Повторите попытку чуть позже.
desktop-sync-failed = Не удалось синхронизировать значки рабочего стола.
# 组件准备失败（含 MSIX 部署、路径、签名或文件异常兜底）
desktop-connect-component-failed = Не удалось подготовить компонент подключения к рабочему столу. Повторите попытку позже или скопируйте диагностическую информацию.
# 桌面组件缓存不匹配，正在重建
desktop-connect-cache-mismatch = Кэш компонента рабочего стола не прошёл проверку. Компонент подготавливается повторно.
# 桌面组件部署正忙
desktop-connect-component-busy = Компонент рабочего стола устанавливается. Повторная попытка будет выполнена автоматически.
# Explorer 中旧版组件尚未释放
desktop-connect-old-component = Предыдущий компонент рабочего стола в Проводнике ещё не освобождён. Переподключение повторится после освобождения.
# 桌面连接响应超时
desktop-connect-timeout = Время ожидания ответа рабочего стола истекло. Выполняется переподключение.
# 桌面过滤连接握手失败
desktop-connect-handshake-failed = Рукопожатие подключения фильтра рабочего стола не удалось. Выполняется переподключение.
# 桌面同步尚未完成
desktop-connect-sync-busy = Синхронизация значков рабочего стола ещё не завершена. Повторите попытку чуть позже.
# 桌面过滤请求正忙
desktop-connect-request-busy = Выполняется другой запрос значков рабочего стола. Повторите попытку чуть позже.
# 桌面过滤/同步请求执行失败
desktop-connect-request-failed = Запрос синхронизации значков рабочего стола не выполнен. Выполняется попытка восстановления.
# Explorer 拒绝桌面过滤请求
desktop-connect-rejected = Проводник отклонил запрос синхронизации значков рабочего стола. Выполняется попытка восстановления.
# 桌面过滤数据/请求无效
desktop-connect-invalid = Данные значков рабочего стола не прошли проверку, синхронизация пропущена.
# 未识别的桌面连接失败原因兜底文案
desktop-connect-cause-generic = Служба значков рабочего стола временно недоступна. Выполняется автоматическое переподключение.

# Explorer 视图过滤连接已断开
ui-explorer-view-filter-disconnected = { "Фильтр представления Проводника отключён" }

# 桌面过滤连接尚未就绪
ui-desktop-filter-is-not-ready = { "Фильтр рабочего стола ещё не готов" }

# 桌面面板正在同步
ui-desktop-groups-are-syncing-try-again-shortly = { "Панели рабочего стола синхронизируются. Повторите попытку чуть позже." }

# 请先结束当前预览或重命名操作
ui-finish-preview-or-rename = { "Сначала завершите предварительный просмотр или переименование." }

# 在资源管理器中打开
ui-open-in-file-explorer = { "Открыть в Проводнике" }

# 刷新
ui-refresh = { "Обновить" }

# 更换文件夹…
ui-change-folder = { "Изменить папку…" }

# 视图
ui-view = { "Вид" }

# 图标
ui-icons = { "Значки" }

# 列表
ui-list = { "Список" }

# 显示列
ui-columns = { "Столбцы" }

# 锁定面板
ui-lock-panel = { "Закрепить панель" }

# 自动收起
ui-auto-collapse = { "Автосворачивание" }
# 收起后悬停展开
ui-hover-restore = { "Показ при наведении" }
ui-hover-restore-description = Развернуть при наведении и свернуть при уходе указателя.

# 始终置顶
ui-always-on-top = { "Поверх всех окон" }
ui-panel-layer-failed = Не удалось изменить настройку «Поверх всех окон» для этой панели. Повторите попытку.

# 新建桌面面板（菜单项）
ui-new-group-panel = { "Новая панель рабочего стола" }

# 标签页
ui-tabs = { "Вкладки" }

# 关闭面板
ui-close-panel = { "Закрыть панель" }

# 新建标签页
ui-new-group-tab = { "Новая вкладка" }

# 上一个标签页
ui-previous-tab = { "Предыдущая вкладка" }

# 下一个标签页
ui-next-tab = { "Следующая вкладка" }

# 重命名标签页
ui-rename-tab = { "Переименовать вкладку" }

# 向左移动
ui-move-left = { "Переместить влево" }

# 向右移动
ui-move-right = { "Переместить вправо" }

# 分离为独立面板
ui-detach-as-panel = { "Отделить в отдельную панель" }

# 关闭标签页
ui-close-tab = { "Закрыть вкладку" }

# 展开面板
ui-expand-panel = { "Развернуть панель" }

# 收起面板
ui-collapse-panel = { "Свернуть панель" }

# 类型
ui-type = { "Тип" }

# 文件夹类型
ui-folder-type = { "Папка" }

# 修改时间
ui-modified = { "Дата изменения" }

# 大小
ui-size = { "Размер" }

# 面板菜单
ui-group-menu = { "Меню панели" }
# 右键菜单统称（菜单打开失败提示用）
ui-context-menu = Контекстное меню

# 找不到面板或标签页
panel-or-tab-unavailable = { "Панель или вкладка не найдена." }

# 无法保存面板设置和布局（附错误详情）
ui-could-not-save-group = { "Не удалось сохранить настройки и расположение панели.\u000A\u000AСведения об ошибке:\u000A" }{ $error }

# 拖拽目标面板不可用
ui-target-panel-unavailable = { "Целевая панель сейчас недоступна. Повторите перетаскивание." }

# 所选项目已变化需重新拖动
ui-selection-changed-drag-again = { "Выделение изменилось. Перетащите элементы ещё раз." }

# 无法检查 Peek 进程
ui-could-not-inspect-peek-process = { "Не удалось определить, запущен ли PowerToys Peek." }

# 无法使用 PowerToys Peek 预览此项目（附错误详情）
ui-could-not-open-powertoys-peek = { "Не удалось выполнить предпросмотр этого элемента в PowerToys Peek.\u000A\u000AСведения об ошибке:\u000A" }{ $error }
ui-peek-service-not-running = Запустите PowerToys и включите Peek.
ui-peek-handoff-failed = Не удалось передать выбранный элемент в PowerToys Peek.
ui-peek-did-not-load-selection = PowerToys Peek не удалось загрузить выбранный элемент.

# 项目没有本地文件路径无法预览
ui-this-item-has-no-file-path = { "У этого элемента нет пути к локальному файлу — предпросмотр недоступен." }

ui-quicklook-service-not-running = Запустите QuickLook для предпросмотра файлов.
ui-quicklook-preview-service-unavailable = QuickLook запущен, но служба предпросмотра недоступна. Закройте и снова запустите QuickLook.
ui-quicklook-preview-service-busy = QuickLook занят. Повторите попытку позже.
ui-quicklook-preview-write-timed-out = QuickLook не успел прочитать запрос на предпросмотр. Повторите попытку.

# 预览已取消
ui-preview-canceled = { "Предпросмотр отменён" }

configuration-directory-path-unavailable = { "Не удалось определить расположение файлов настроек." }

# 自动
ui-automatic = { "Автоматически" }

# 恢复前自动保存的备份类型标签
ui-before-restore = { "Перед восстановлением" }

# 手动
ui-manual = { "Вручную" }

# 旧备份删除失败的补充片段（括号形式，可直接拼在完整句后）
ui-old-backups-not-removed = { " (не удалось удалить старые копии: " }{ $failed }{ ")" }

backup-runtime-state-missing = { "Управление резервными копиями временно недоступно.\u000A\u000AСведения об ошибке:\u000AСостояние приложения, необходимое для работы с резервными копиями, недоступно." }

# 备份任务正在进行，请稍候。
ui-a-backup-task-is-running-please-wait = { "Выполняется резервное копирование. Подождите." }

# 备份任务意外结束，请重试。
ui-backup-task-ended-unexpectedly-try-again = { "Резервное копирование неожиданно завершилось. Повторите попытку." }

# 配置未变化无需重复备份
ui-configuration-unchanged-no-new-backup-needed = { "Настройки не изменились — новая резервная копия не требуется." }

# 备份相关操作失败（附错误详情）
backup-task-failed = { "Ошибка при выполнении операции с резервной копией.\u000A\u000AСведения об ошибке:\u000A" }{ $error }

# 无法读取备份策略（附错误详情）
backup-policy-unavailable = { "Не удалось прочитать параметры резервного копирования.\u000A\u000AСведения об ошибке:\u000A" }{ $error }
backup-history-unavailable = Не удалось прочитать историю резервных копий.
backup-config-missing = В резервной копии отсутствует config.toml. Восстановить общие настройки невозможно.
backup-cli-completed = Операция резервного копирования через CLI завершена.

backup-request-not-scheduled = Не удалось запланировать операцию с настройками или резервной копией. Повторите попытку.
# 导出目标与源备份路径相同
backup-export-source-is-destination = Место экспорта совпадает с исходным файлом резервной копии. Выберите другую папку или другое имя файла.

# 读取备份记录…
ui-loading-backup-history = { "Загрузка истории резервных копий…" }

# 暂无备份记录
ui-no-backup-history = { "Резервных копий пока нет" }

# 上次备份：{}
ui-last-backup = { "Последняя копия: " }{ $date }

# 自动备份失败（附错误详情）
ui-automatic-backup-failed = { "Автоматическое резервное копирование не выполнено.\u000A\u000AСведения об ошибке:\u000A" }{ $error }

# 正在创建备份…
ui-creating-backup = { "Создание резервной копии…" }

# 备份成功（自动或手动前缀与旧备份删除提示片段）
ui-backup-completed = { $kind }{ ": резервная копия создана." }{ $warning }

# 导出 LucidDesk 配置
ui-export-luciddesk-configuration = { "Экспорт настроек LucidDesk" }

# 恢复 LucidDesk 配置
ui-restore-luciddesk-configuration = { "Восстановление настроек LucidDesk" }

# LucidDesk 配置 (*.db)
ui-luciddesk-configuration-db = { "Настройки LucidDesk (*.db)" }

# 恢复确认中不可访问文件夹的补充段（自带首尾换行，仅非空时嵌入）
ui-nthese-folders-are-currently-unavailable-their-mappings-will-be-kept = { "\u000AСледующие папки сейчас недоступны. При восстановлении конфигурации их привязки к панелям будут сохранены:\u000A" }{ $paths }{ "\u000A" }

# 恢复备份确认正文（面板数、版本、备份路径与可选不可访问文件夹列表）
ui-integrity-and-compatibility-checks-passed-npanels-app-version-n-nres = { "Проверка целостности и совместимости пройдена.\u000AПанелей: " }{ $panel_count }{ " · Версия приложения: " }{ $version }{ ".\u000A\u000AВосстановление заменит текущие настройки, расположение и привязки папок, но не изменит файлы на диске.\u000AПеред восстановлением текущая конфигурация будет автоматически сохранена, поэтому при необходимости восстановление можно будет отменить.\u000A\u000AФайл резервной копии: " }{ $backup_path }{ "\u000A" }{ $missing }{ "\u000AВосстановить конфигурацию из этой резервной копии?" }

# 恢复备份
ui-restore-backup = { "Восстановить из копии" }

# 已取消恢复
ui-restore-canceled = { "Восстановление отменено" }

# 正在保存恢复前备份…
ui-backing-up-current-state = { "Сохранение текущего состояния…" }

# 恢复未执行（附错误详情）
ui-restore-not-performed = { "Восстановление не выполнено. Повторите попытку позже.\u000A\u000AСведения об ошибке:\u000A" }{ $error }

# 恢复成功可撤销本次恢复
ui-restored-you-can-undo-this-restore = { "Настройки восстановлены. Восстановление можно отменить." }

# 恢复失败，已还原为恢复前的配置（附错误详情）
ui-restore-failed-rolled-back = { "Восстановление завершилось ошибкой. Конфигурация уже возвращена к состоянию, которое было до восстановления.\u000A\u000AСведения об ошибке:\u000A" }{ $error }

# 恢复失败且回滚也失败（附恢复错误、还原错误与恢复前备份路径）
ui-restore-failed-rollback-failed-previous-backup = { "Восстановление завершилось ошибкой, и вернуть конфигурацию, которая была до восстановления, тоже не удалось. Сохраните приведённый ниже файл резервной копии.\u000A\u000AОшибка восстановления:\u000A" }{ $error }{ "\u000A\u000AОшибка отката:\u000A" }{ $rollback_error }{ "\u000A\u000AРезервная копия до восстановления:\u000A" }{ $backup_path }

# 设置或备份操作失败（附错误详情）
configuration-operation-failed = { "Операция с настройками или резервной копией не выполнена. Повторите попытку.\u000A\u000AСведения об ошибке:\u000A" }{ $error }

# 正在校验备份…
ui-validating-backup = { "Проверка резервной копии…" }

# 旧版备份
ui-legacy-backup = { "Копия старого формата" }

# 仅允许删除备份文件夹中的备份文件
ui-only-records-in-the-backup-folder-can-be-deleted = { "Можно удалять только файлы в папке резервных копий." }

# 删除这份备份？此操作不会更改当前配置。
ui-delete-this-backup-your-current-configuration-will-not-change = { "Удалить эту резервную копию?\u000AВосстановить конфигурацию из этой копии после удаления будет нельзя. Текущие настройки не изменятся." }

# 删除备份
ui-delete-backup = { "Удалить копию" }

# 正在删除…
ui-deleting = { "Удаление…" }

# 备份已删除
ui-backup-deleted = { "Резервная копия удалена" }

backup-export-path-reserved = { "Нельзя сохранить файл в этом расположении или использовать это имя. Выберите другое расположение или имя.\u000A\u000AОграничения экспорта:\u000AНельзя перезаписывать текущую базу данных или использовать имена файлов workspace.db и config.toml." }

backup-workspace-save-pending = Ожидается сохранение изменений в рабочей области. Повторите попытку чуть позже.
backup-source-path-invalid = Укажите абсолютный путь к файлу резервной копии. Управляющие символы и альтернативные потоки данных не поддерживаются.
# 恢复来源不能是当前活动的数据库或配置文件
backup-source-path-reserved = Нельзя выбрать базу данных, файл конфигурации или их журналы, которые сейчас используются LucidDesk. Выберите другой файл резервной копии.
# 备份文件不是稳定完整的独立副本
backup-source-not-standalone = Файл резервной копии неполный или сейчас записывается другой программой (например, в той же папке есть журнал -wal). Закройте программы, использующие этот файл, и повторите попытку.
# 备份磁盘空间不足
backup-insufficient-space = Недостаточно свободного места на диске для создания резервной копии (требуется байт: { $required }, доступно байт: { $available }). Освободите место на диске и повторите попытку.
configuration-reloaded = Конфигурация повторно загружена и применена.

# 正在导出…
ui-exporting = { "Экспорт…" }

# 已导出：{}
ui-exported = { "Экспортировано: " }{ $path }

# 重命名输入框打开失败（读取桌面字体失败）
ui-could-not-read-desktop-font = { "Не удалось открыть поле переименования.\u000A\u000AСведения об ошибке:\u000AНе удалось прочитать настройки шрифта рабочего стола Windows." }

# 重命名输入框打开失败（创建字体失败）
ui-could-not-create-rename-font = { "Не удалось открыть поле переименования.\u000A\u000AСведения об ошибке:\u000AНе удалось создать шрифт для поля ввода." }

# 重命名输入框打开失败（创建或设置外观失败）
ui-could-not-create-icon-name-editor = { "Не удалось открыть поле переименования.\u000A\u000AСведения об ошибке:\u000AНе удалось создать поле ввода или настроить его внешний вид." }

# 重命名输入框打开失败（编辑状态设置失败）
ui-could-not-attach-name-editor = { "Не удалось открыть поле переименования.\u000A\u000AСведения об ошибке:\u000AНе удалось настроить состояние редактирования поля." }

# 重命名输入框打开失败（关联面板窗口失败）
ui-could-not-attach-group-editing-state = { "Не удалось открыть поле переименования.\u000A\u000AСведения об ошибке:\u000AНе удалось связать поле ввода с окном панели." }

# 重命名失败
ui-rename-failed = { "Не удалось переименовать" }
# 重命名名称无效（空名称或含路径分隔符）
ui-rename-invalid-item-name = Имя не должно быть пустым и не должно содержать разделители путей (/ или \).
ui-rename-no-shell-result = Windows не сообщила результат переименования.

# 重命名失败（附错误详情）
ui-rename-failed-9e1f = { "Не удалось выполнить переименование.\u000A\u000AСведения об ошибке:\u000A" }{ $error }

# 文件名
ui-name = { "Имя" }

# 正在读取文件夹…
ui-loading-folder = { "Загрузка папки…" }

# 此文件夹为空
ui-this-folder-is-empty = { "Эта папка пуста" }

# 正在读取桌面项目…
ui-loading-desktop-items = { "Загрузка элементов рабочего стола…" }

# 将图标拖入此面板
ui-drag-icons-into-this-group = { "Перетащите значки в эту панель" }

# 桌面面板已连接
ui-desktop-groups-connected = { "Панели рабочего стола подключены" }

# 桌面面板不可用提示（代码换行拼接错误详情，值内勿加换行）
desktop-groups-unavailable = { "Панели рабочего стола временно недоступны. Панели папок и поиск продолжают работать." }

# Explorer 连接已断开，正在等待恢复
ui-explorer-disconnected-waiting-to-reconnect = { "Соединение с Проводником Windows потеряно." }

# LucidDesk 设置
ui-luciddesk-settings = { "Настройки LucidDesk" }

# 最小化
ui-minimize = { "Свернуть" }

# 还原
ui-restore = { "Восстановить" }

# 最大化
ui-maximize = { "Развернуть" }

# 关闭
ui-close = { "Закрыть" }

# 十六进制色值校验失败提示
ui-invalid-hex-color = Введите шестизначный шестнадцатеричный код цвета, например #1A2B3C. Знак # можно опустить.

# 按下快捷键…
ui-press-a-shortcut = { "Нажмите сочетание клавиш… (Esc — отмена)" }

# 此快捷键与现有操作冲突或不受支持，请使用字母、数字、功能键或空格，可搭配 Ctrl、Shift、Alt。
ui-shortcut-conflicts-or-is-unsupported-use-letters-digits-function-key = { "Сочетание занято или не поддерживается. Используйте буквы, цифры, F-клавиши или пробел (с Ctrl, Shift, Alt)." }
# 全局快捷键与预览快捷键冲突时的错误提示
ui-shortcut-conflict-with-preview = Конфликт с сочетанием клавиш предпросмотра. Выберите другое сочетание.

# 5 分钟
ui-5-minutes = { "5 минут" }

# 15 分钟
ui-15-minutes = { "15 минут" }

# 30 分钟
ui-30-minutes = { "30 минут" }

# 60 分钟
ui-60-minutes = { "60 минут" }

# 最近 10 份
ui-last-10 = { "Последние 10" }

# 最近 20 份
ui-last-20 = { "Последние 20" }

# 最近 50 份
ui-last-50 = { "Последние 50" }

# 恢复…
ui-restore-06f9 = { "Восстановить…" }

# 导出…
ui-export = { "Экспорт…" }

# 删除…
ui-delete = { "Удалить…" }

# 无法初始化设置窗口边框
ui-could-not-initialize-settings-window-frame = { "Не удалось завершить подготовку окна настроек.\u000A\u000AСведения об ошибке:\u000AНе удалось настроить обработку рамки окна." }

# 切换标签页时找不到所属分组或成员
tab-group-unavailable = { "Панель или вкладка не найдена." }

# 目标标签页不属于当前窗口
ui-target-tab-does-not-belong-to-this-panel = { "Эта вкладка не принадлежит текущему окну. Переключиться на неё невозможно." }

# 仅桌面面板支持标签页
ui-only-group-panels-support-tabs = { "Вкладки поддерживаются только в панелях рабочего стола." }

# 请先解锁面板再移动或分离标签页
ui-unlock-the-panel-first = { "Сначала открепите панель, а затем перемещайте или отделяйте вкладки." }

# 新建标签页时内部编号耗尽
tab-id-overflow = { "Не удалось добавить новую вкладку. Перезапустите LucidDesk и повторите попытку.\u000A\u000AСведения об ошибке:\u000AНомер вкладки достиг допустимого предела." }

# 合并标签页的来源与目标面板条件不满足
ui-select-an-unlocked-group-panel = { "Можно объединять только незакреплённую панель рабочего стола с панелью, которая поддерживает вкладки." }

# 合并面板时窗口视图已不可用
ui-panel-closed-or-active-tab-changed = { "Не удалось объединить панели: некоторые окна панелей сейчас недоступны. Выберите панели заново и повторите попытку." }

# 面板合并任务派发失败
panel-merge-dispatch-failed = { "Не удалось объединить выбранные панели. Повторите попытку." }

# + {remaining} 个标签页（汇总预览标签）
ui-tabs-a81a = { "+ вкладок: " }{ $remaining }

# 面板窗口子类回调注册失败（生命周期与 DPI 监听）
ui-could-not-register-panel-notifications = { "Не удалось инициализировать окно панели.\u000A\u000AСведения об ошибке:\u000AНе удалось зарегистрировать обработку сообщений окна. Перезапустите LucidDesk." }

# 无法初始化无边框面板窗口
ui-could-not-initialize-borderless-group-window = { "Не удалось завершить подготовку окна панели.\u000A\u000AСведения об ошибке:\u000AНе удалось настроить окно без рамки." }

# 桌面状态检查中断自动恢复提示
ui-desktop-audit-thread-stopped-restarting = { "Проверка состояния рабочего стола прервана. Выполняется автоматическое восстановление." }

# 桌面图标变动期间延后同步
ui-desktop-is-changing-group-refresh-deferred = { "Значки рабочего стола сейчас изменяются. Синхронизация будет автоматически повторена позже." }
# 无法读取桌面视图状态
ui-desktop-read-failed = Состояние значков рабочего стола временно невозможно прочитать.

# 桌面图标标识重复时跳过本次同步
ui-duplicate-desktop-identities-group-refresh-deferred = { "Данные значков рабочего стола некорректны. Эта синхронизация пропущена, повторная попытка выполнится автоматически." }

# 搜索本机文件…
ui-search-local-files = { "Поиск локальных файлов…" }

# 搜索暂不可用
ui-search-unavailable = { "Поиск недоступен" }

# 正在搜索…
ui-searching = { "Поиск…" }

# 未找到匹配文件
ui-no-matching-files = { "Совпадений нет" }

# 失败状态兜底操作提示
ui-please-try-again = { "Нажмите, чтобы повторить попытку." }

# 正在查询本机文件索引
ui-searching-the-local-file-index = { "Поиск по локальному индексу файлов…" }

# 搜索无结果时的关键词建议
ui-try-shorter-keywords-or-check-your-filters = { "Попробуйте сократить запрос или изменить ключевые слова." }

# 重试 · F5
ui-retry-f5 = { "Повторить · F5" }

# Everything 返回数据超出大小上限
ui-data-overflow = { "Данные результатов поиска превышают допустимый объём. Повторите попытку или перезапустите Everything." }

# Everything 返回结果数据不完整
ui-incomplete-data-from-everything = { "Данные результатов поиска неполные. Повторите попытку или перезапустите Everything." }

# Everything 返回结果格式不受支持
ui-unsupported-everything-result-format = { "Формат результатов поиска не поддерживается. Повторите попытку или перезапустите Everything." }

# Everything 返回字符串偏移无效
ui-invalid-offset-from-everything = { "Ошибка в данных позиции результатов поиска. Повторите попытку или перезапустите Everything." }

# Everything 返回路径过长
ui-path-from-everything-is-too-long = { "Путь в результатах поиска слишком длинный. Повторите попытку или перезапустите Everything." }

# Everything 返回路径数据不完整
ui-incomplete-path-from-everything = { "Путь в результатах поиска неполный. Повторите попытку или перезапустите Everything." }

# Everything 返回路径格式无效
ui-invalid-path-from-everything = { "Неверный формат пути в результатах поиска. Повторите попытку или перезапустите Everything." }

# Everything 返回相对路径
ui-everything-returned-a-relative-path = { "Путь в результатах поиска не является абсолютным. Перезапустите Everything и повторите попытку." }

# 搜索内容过长或无效
ui-search-query-is-too-long-or-invalid = { "Поисковый запрос слишком длинный или неверный. Сократите ключевые слова или проверьте введённый текст." }

# 未连接 Everything（启动并启用 IPC 后重试）
ui-start-everything-enable-ipc-then-refresh = { "Everything не подключён. Запустите Everything, включите IPC и повторите попытку." }

# Everything 未响应搜索请求（检查 IPC 与版本）
ui-everything-did-not-respond-enable-ipc-in-everything-1-4-or-newer = { "Everything не отвечает. Убедитесь, что включён IPC (требуется версия 1.4 или новее), и повторите попытку." }

# Everything 搜索超时
ui-everything-search-timed-out-refresh-shortly = { "Превышено время ожидания поиска Everything. Повторите попытку чуть позже." }

# 全局快捷键不符合规则时的提示
ui-use-ctrl-or-alt-with-a-letter-digit-space-or-function-key-avoid-exis = { "Используйте Ctrl или Alt с буквой, цифрой, пробелом или функциональной клавишей. Избегайте F12, Alt+F4, Alt+Пробел и уже занятых командных сочетаний." }

# 全局生效；Esc 取消录入
# 全局快捷键注册成功状态说明
ui-global-shortcut-active = Глобальное сочетание клавиш активно.

# {} 已被占用或无法注册，请更换快捷键
ui-is-unavailable-choose-another-shortcut = { "Сочетание " }{ $shortcut }{ " занято или не может быть зарегистрировано. Выберите другое." }

# 搜索后台通信中断需重开面板
ui-search-thread-stopped-reopen-the-panel = { "Соединение поиска прервано. Закройте панель поиска и откройте её снова." }

# 正在加载更多…
ui-loading-more = { "Загрузка дополнительных результатов…" }

# 加载失败 · 点击重试
ui-loading-failed-click-to-retry = { "Ошибка загрузки · Нажмите для повтора" }

# {} 个结果
ui-results = { "Результатов: " }{ $count }

# {} 个结果 · 已选 {} 项
ui-results-selected = { "Результатов: " }{ $total }{ " · Выбрано: " }{ $selected }

# 无法创建搜索输入框
ui-could-not-create-search-box = { "Не удалось создать поле поиска. Откройте панель поиска заново или перезапустите LucidDesk." }

# 打开
ui-open = { "Открыть" }
# 搜索底栏快捷键提示（仅打开）
search-footer-open = { $open_key } — открыть
# 搜索底栏快捷键提示（打开与预览）
search-footer-open-preview = { $open_key } — открыть · { $preview_key } — предпросмотр

# 打开文件位置
ui-open-file-location = { "Открыть расположение файла" }

# 复制
ui-copy = { "Копировать" }

# 剪切
ui-cut = { "Вырезать" }

# 删除
ui-delete-8907 = { "Удалить" }

# 关闭搜索面板
ui-close-search-panel = { "Закрыть панель поиска" }

# 搜索结果缺少路径无法打开文件位置
ui-search-result-has-no-file-path = { "У этого результата нет локального пути к файлу, поэтому расположение файла открыть нельзя." }

# 恢复默认按钮
ui-reset = { "Сбросить" }

# 分页
ui-pages = { "Страницы" }

# 上一页
ui-previous = { "Назад" }

# 下一页
ui-next = { "Далее" }

# 预设颜色
ui-color-presets = { "Готовые цвета" }

# Mica 材质预览描述
ui-soft-wallpaper-tones-keep-content-clear = { "Мягкие тона обоев сохраняют чёткость содержимого." }

# Mica Alt 材质预览描述
ui-stronger-wallpaper-tones-with-a-deeper-base = { "Более выраженные тона обоев и более глубокий оттенок фона." }

# 纯色材质预览描述
ui-choose-a-color-and-opacity = { "Однотонный фон с возможностью настроить цвет и непрозрачность." }

# 亚克力与液态玻璃共用的材质预览描述
ui-frosted-glass-reveals-depth-in-the-background = { "Полупрозрачная текстура стекла, передающая глубину и цвета обоев." }
# 液态玻璃材质预览描述
ui-liquid-glass-preview-description = Передаёт преломление света и глубину оттенков обоев, а края выглядят прозрачными, как кристалл.

# 材质预览尾注
ui-illustration-actual-appearance-depends-on-your-wallpaper = { "Предпросмотр · Итоговый вид зависит от обоев" }

# 文件夹浏览分区
ui-folder-navigation = Навигация по папкам
folder-title-icon-color = Цветной значок папки
# 彩色文件夹图标开关说明
folder-title-icon-color-description = В заголовке панели отображается цветной значок папки. Если выключено — одноцветный.

pane-title-bold = Полужирные заголовки
# 标题加粗开关说明（仅桌面面板显示）
pane-title-bold-description = Выделять заголовки панелей рабочего стола полужирным.

# 子文件夹打开方式
ui-open-subfolders-in = { "Открывать подпапки в" }

# 子文件夹默认打开方式说明
folder-entry-mode-hint = Способ открытия по умолчанию при двойном щелчке по подпапке или нажатии Enter.

# 在面板内打开（子文件夹打开方式选项）
ui-this-panel = { "В этой панели" }

# 在资源管理器中打开（子文件夹打开方式选项）
ui-file-explorer = { "В Проводнике" }

# 视图与显示列分区
folder-view-section = Вид и столбцы

# 默认视图
ui-default-view = { "Вид по умолчанию" }

# 文件夹默认视图说明（仅全局默认设置页）
folder-default-view-description = Панели папок без индивидуальных настроек вида используют этот вид по умолчанию.

# 恢复文件夹默认视图与显示列
ui-reset-view-defaults = { "Сбросить вид и столбцы" }

# 恢复文件夹面板的默认视图和显示列。
folder-reset-view-description = Восстановить вид и набор столбцов панелей папок по умолчанию.

# 主题与材质
ui-theme-materials = { "Тема и материалы" }

# 面板布局
ui-panel-layout = { "Макет панелей" }

# 字体
ui-fonts = { "Шрифты" }

# 文件夹面板
ui-folder-panels = { "Панели папок" }

# 文件预览
ui-file-preview = { "Предпросмотр файлов" }

# 备份与恢复页面
ui-backup-restore = { "Резервное копирование" }

# 关于
ui-about = { "О программе" }

# 管理备份
ui-manage-backups = { "Управление копиями" }

# 纯色背景颜色编辑页标题
ui-colors = { "Цвет фона" }

# 返回
ui-back = { "Назад" }

# 面板预览标题（含不透明度百分比）
ui-panel-preview = { "Предпросмотр панели · Непрозрачность " }{ $opacity }{ "%" }

# 自定义颜色
ui-custom-color = { "Свой цвет" }

# 红 R
ui-red-r = { "Красный R" }

# 绿 G
ui-green-g = { "Зелёный G" }

# 蓝 B
ui-blue-b = { "Синий B" }

# 十六进制色值
ui-hex-color = { "HEX-цвет" }

# 输入六位十六进制颜色，按 Enter 确认。
ui-enter-a-six-digit-hex-color-and-press-enter = { "Введите 6-значный шестнадцатеричный код цвета (можно с #) и нажмите Enter." }

# 恢复默认颜色与不透明度
ui-reset-solid-color = { "Восстановить цвет по умолчанию" }

# 恢复默认颜色说明
ui-restore-the-default-color-and-opacity = { "Восстановить цвет фона и непрозрачность по умолчанию." }

# 外观
ui-appearance = { "Внешний вид" }

# 应用主题
ui-app-theme = { "Тема приложения" }
ui-follow-global = { "Общие" }
panel-general = Общие
panel-name = Имя панели
panel-window-behavior = Поведение окна
panel-title-text = Заголовок и текст
panel-tab-name = Имя вкладки
panel-window-shared = Для всех вкладок окна
panel-auto-collapse-hint = Уведите курсор для сворачивания, наведите на заголовок для показа.
panel-manual-hover-hint = Свернутые вручную панели можно временно развернуть, наведя курсор на заголовок.
panel-current-folder = Текущая папка
panel-folder-root = Подключённая папка
panel-arrangement = Расположение
panel-sort-direction = Порядок сортировки
panel-sort-ascending = По возрастанию
panel-sort-descending = По убыванию

# 跟随系统
ui-system-default = { "Как в системе" }

# 浅色
ui-light = { "Светлая" }

# 深色
ui-dark = { "Тёмная" }

# 应用主题下拉说明
ui-app-theme-description = { "Тема для окна настроек и стандартных меню." }
ui-panel-theme = { "Тема панелей" }
ui-follow-app = { "Как в приложении" }
ui-theme = { "Тема" }
ui-theme-custom = { "Своя" }
ui-wallpaper-scope = { "Учитывать обои" }
ui-wallpaper-scope-panels = { "Только панели" }
ui-wallpaper-scope-app = { "Всё приложение" }
ui-wallpaper-scope-panels-description = { "Панели подстраиваются под обои, а тема приложения следует системной теме." }
# 壁纸作用范围为整个应用时的说明
ui-wallpaper-scope-app-description = { "Панели и тема приложения подстраиваются под обои." }
# 跟随壁纸
ui-theme-wallpaper = { "По обоям" }

# 窗口材质
ui-window-material = { "Материал окна" }

# 亚克力
ui-glass-live = { "Преломление живых обоев" }
ui-glass-live-description = { "Преломление живых обоев (Wallpaper Engine, Lively) в реальном времени; немного повышает нагрузку на GPU." }
ui-glass-refraction = { "Преломление статичных обоев" }
ui-glass-refraction-description = { "Используется, если преломление живых обоев отключено или недоступно." }
ui-liquid-glass = { "Liquid Glass" }
ui-acrylic = { "Акрил" }

# 纯色
ui-solid-color = { "Сплошной цвет" }

# 效果与预览
ui-effects-preview = { "Эффекты и предпросмотр" }

# Mica · 柔和底色
ui-mica-soft-tones = { "Mica · Мягкие тона" }

# Mica Alt · 鲜明层次
ui-mica-alt-vivid-depth = { "Mica Alt · Насыщенные тона" }

# 纯色面板
ui-solid-color-panel = { "Одноцветная панель" }

# 亚克力 · 磨砂玻璃
ui-acrylic-frosted-glass = { "Акрил · Матовое стекло" }

# 纯色背景颜色行标题
ui-background-color = { "Цвет фона" }

# 编辑单色按钮（背景色与主题色共用）
ui-edit-colors = { "Изменить цвет" }

# 面板不透明度
ui-panel-opacity = { "Непрозрачность панели" }

# 效果强度
ui-effect-strength = { "Сила эффекта" }

# 从通透到厚实，居中为默认。
ui-from-transparent-to-dense-the-center-is-the-default = { "От прозрачного до плотного; по умолчанию — середина." }

# 默认
ui-default = { "По умолчанию" }

# 恢复默认效果强度
ui-reset-material = { "Сбросить силу эффекта" }

# 面板外形
ui-panel-shape = { "Форма панели" }

# 圆角大小
ui-corner-radius = { "Радиус углов" }

# 显示边框
ui-show-border = { "Показывать рамку" }

# 边缘吸附
ui-edge-snapping = { "Привязка к краям" }

# 边缘吸附开关说明
ui-snap-to-nearby-panels-and-screen-edges-when-moving = { "Автоматическая привязка к соседним панелям и краям экрана при перемещении панели." }

# 标签样式
ui-tab-style = { "Стиль вкладок" }
ui-tab-style-tab = { "Вкладка" }
ui-tab-style-button = { "Кнопка" }
ui-tab-underline-accent = { "Акцентный цвет подчёркивания" }
ui-tab-underline-accent-description = Только для вкладок. Если выключено, используется цвет заголовка.
ui-tab-alignment = Позиция вкладок
ui-tab-alignment-fill = { "По ширине" }
ui-tab-alignment-left = { "По левому краю" }
# 标题分隔线
ui-header-divider = { "Разделитель заголовка" }

# 面板文字
ui-panel-text = { "Текст панели" }
# 面板文字自动模式说明
ui-panel-text-description = { "«Панель» задаёт единый цвет текста по общей яркости обоев, «Локально» — по яркости каждого участка обоев." }
# 开启增强文字对比度时隐藏自动选色的提示
ui-panel-text-protected-description = { "Отключите «Подложка для текста», чтобы цвет текста автоматически подбирался по яркости обоев." }

ui-panel-text-adaptive-panel = { "Авто · Панель" }
ui-panel-text-adaptive-local = { "Авто · Локально" }
ui-follow-theme = { "По теме" }

# 浅色文字
ui-light-text = { "Светлый текст" }

# 深色文字
ui-dark-text = { "Тёмный текст" }

# 增强文字对比度
ui-text-contrast-backing = { "Подложка для текста" }

# 右键菜单外观
ui-menu-appearance = { "Стиль контекстного меню" }
ui-menu-standard = { "Стандартный" }
ui-menu-immersive = { "Иммерсивный" }
# 标准菜单外观说明
ui-menu-standard-description = { "Следует теме приложения и использует силу эффекта по умолчанию." }
# 沉浸式菜单外观说明
ui-menu-immersive-description = { "Тема, сила эффекта и цвет текста как у панели. Читаемость текста может снизиться." }
ui-text-readability = { "Читаемость текста" }
# 增强文字对比度开关说明
ui-improve-text-readability-disable-to-preserve-full-transparency = { "Добавляет мягкую матовую подложку для удобства чтения: пока включено, автоматический подбор цвета по обоям приостановлен, после выключения возобновляется." }
ui-text-shadow = { "Тень текста" }
# 文字阴影自动模式说明
ui-text-shadow-description = { "В автоматическом режиме тень для светлого текста добавляется только при необходимости." }
ui-text-shadow-on = { "Вкл." }
ui-text-shadow-off = { "Выкл." }
ui-text-shadow-style = { "Стиль тени" }
# 阴影风格选项说明
ui-text-shadow-style-description = { "«Windows» повторяет тень значков рабочего стола, а «Мягкий» добавляет лёгкий ореол." }
ui-text-shadow-style-windows = { "Windows" }
ui-text-shadow-style-soft = { "Мягкий" }
ui-accent-color = { "Акцентный цвет" }
ui-accent-custom = { "Свой" }
ui-accent-custom-color = { "Свой акцентный цвет" }
# 恢复默认主题色行标题
ui-reset-accent-color = { "Акцентный цвет как в системе" }

# 图标缩放（同步调整图标大小与间距）
ui-icon-grid-scale = Масштаб

# 图标缩放说明（显示文件名时同时调整大小和间距）
ui-adjust-icon-size-and-spacing-together = { "При отображении имён файлов синхронно изменяются размер значков и интервалы между ними." }

# 重置布局与外观行标题
ui-reset-panel-layout = { "Настройки расположения и оформления" }

# 预览服务
ui-preview-service = { "Служба предпросмотра" }

# 启用文件预览
ui-enable-file-preview = { "Включить предпросмотр" }

# 预览程序
ui-preview-app = { "Программа предпросмотра" }

# 快捷键
ui-keyboard-shortcut = { "Сочетание клавиш" }

# 预览快捷键
ui-preview-shortcut = { "Сочетание клавиш предпросмотра" }
# 空格键名称（快捷键按钮与底栏提示）
key-space = Пробел

# 预览快捷键仅在面板内选中文件后生效
ui-works-only-within-panels = { "Действует только для выбранных файлов внутри панелей." }

# 搜索服务
ui-search-service = { "Служба поиска" }

# 启用搜索面板
ui-enable-search-panel = { "Включить панель поиска" }

# 全局快捷键
ui-global-shortcut = { "Глобальное сочетание клавиш" }

# GitHub 代码仓库链接按钮
ui-project-website = { "Репозиторий GitHub" }

# 运行状态
ui-status = { "Состояние" }

# 操作系统版本信息行标签
ui-operating-system = { "Операционная система" }
# 系统版本号获取失败时的界面文本
system-version-unavailable = Версия Windows недоступна
# 系统修订号未确认时的界面文本（不带前导分隔符）
system-revision-unconfirmed = ревизия не подтверждена

# 桌面连接
ui-desktop-connection = { "Подключение к рабочему столу" }
desktop-status-connected = Подключено
desktop-status-unavailable = Отключено
desktop-status-reconnecting = Подключение
desktop-status-connected-description = LucidDesk управляет значками на рабочем столе Windows.
desktop-status-reconnecting-description = Повторное подключение к рабочему столу Windows…
# 桌面连接未连接状态说明
desktop-status-unavailable-description = Управление значками рабочего стола приостановлено. Нажмите «Переподключить», чтобы повторить попытку.

# 重新连接
ui-reconnect = { "Переподключить" }

# 已复制
ui-copied = { "Скопировано" }

# 复制诊断
ui-copy-diagnostics = { "Копировать диагностику" }

# 备份内容范围说明
ui-backups-contain-settings-and-layouts-not-your-actual-files = { "Сохраняются только настройки и расположение панелей — без ваших файлов и настроек плагинов." }

# 配置维护
ui-configuration-maintenance = { "Обслуживание настроек" }

# 配置目录
ui-configuration-folder = { "Папка настроек" }

# 打开目录
ui-open-folder = { "Открыть папку" }

# 重新加载配置
ui-reload-configuration = { "Перезагрузить настройки" }

# 重新加载配置说明
ui-read-configuration-from-disk-and-apply-it-to-this-workspace = { "Загружает сохранённую на диске конфигурацию и заменяет настройки текущего рабочего пространства." }

# 重新加载
ui-reload = { "Перезагрузить" }

# 备份状态读取中
backup-status-pending = { "Чтение состояния резервного копирования…" }
backup-protection-title = { "Защита настроек" }
backup-status-protected = { "Автокопии включены" }
backup-status-manual-only = { "Только вручную" }
# 备份任务忙碌状态胶囊
backup-status-busy = { "Выполняется" }
backup-status-failed = { "Ошибка" }
# 最近备份摘要（日期、类型与总数）
backup-latest-summary = { "Последняя копия: " }{ $date }{ " (" }{ $kind }{ "), всего: " }{ $count }
# 概览卡无备份时的引导
backup-empty-summary = { "Копий пока нет. Нажмите «Создать копию», чтобы сохранить текущие настройки и расположение панелей." }
backup-export-short = { "Экспорт" }
backup-recent-title = { "Недавние копии" }
backup-count-badge = { "Всего " }{ $count }
backup-view-all = { "Показать все" }
backup-empty-history-hint = { "Ручные и автоматические копии появятся здесь." }
backup-policy-section = { "Параметры автокопий" }
backup-maintenance-summary = { "Папка настроек, перезагрузка" }
backup-config-folder-description = { "Открыть локальную папку конфигурации в Проводнике." }

# 备份失败行的标题
ui-backup-status = { "Ошибка операции с резервной копией" }

# 查看详情
ui-view-details = { "Подробнее" }

# 自动备份
ui-automatic-backups = { "Автоматические копии" }

# 自动备份触发条件与最短间隔说明
ui-save-settings-and-layouts-at-the-chosen-interval = { "Автоматически создаёт резервную копию после изменения настроек или расположения. Между двумя копиями проходит не менее выбранного интервала; при отсутствии изменений повторная копия не создаётся." }

# 最短备份间隔
ui-backup-interval = { "Минимальный интервал" }

# 自动备份保留数量
ui-keep-automatic-backups = { "Хранить автоматические копии" }

# 自动备份超出保留数量时的删除规则
ui-older-automatic-backups-beyond-this-limit-are-removed = { "Старые автокопии сверх лимита удаляются автоматически. Ручные копии не затрагиваются." }

# 立即备份
ui-back-up-now = { "Создать копию" }

# 从文件恢复…
ui-restore-from-file = { "Восстановить из файла…" }

# 撤销本次恢复
ui-undo-this-restore = { "Отменить восстановление" }

# 撤销本次恢复说明
ui-return-to-the-configuration-before-this-restore = { "Вернуть настройки, расположение панелей и привязки папок к состоянию до этого восстановления." }

# 撤销本次恢复按钮（弹出确认框）
ui-undo-restore = { "Отменить восстановление…" }

# 备份列表排序与保留规则
ui-newest-first-manual-backups-are-not-automatically-removed = { "Сначала новые. Ручные копии не удаляются автоматически." }

# 备份文件夹
ui-backup-folder = { "Папка копий" }

# 备份记录
ui-backup-history = { "История копий" }

# 管理…
ui-manage = { "Управление…" }

# 暂无备份
ui-no-backups = { "Нет копий" }

# {} / {} · 共 {} 份
ui-total = { $page }{ " / " }{ $pages }{ " · Всего: " }{ $count }

# 当前字体
ui-current-font = { "Текущий шрифт" }

# 可用字体
ui-available-fonts = { "Доступные шрифты" }

# 字体搜索无结果时的标题
ui-no-fonts-available = { "Подходящие шрифты не найдены" }

# 恢复默认字体
ui-reset-font = { "Сбросить шрифт" }

# 桌面面板
ui-desktop-panel = { "Панель рабочего стола" }

language-title = Язык

language-system = Как в системе

graphics-section = Графика

graphics-mode = Ускорение на GPU

graphics-auto = Автоматически

# CPU 软件渲染状态名称（代入状态句）
graphics-software = Программная отрисовка на ЦП

# GPU 加速开关说明
graphics-mode-hint = При включении предпочтительно используется GPU, при выключении выполняется отрисовка на ЦП.

# 当前渲染设备状态
graphics-active = Сейчас используется: { $device }

# 首选 GPU 不可用已回退状态
graphics-fallback = Предпочитаемый GPU недоступен. Сейчас используется { $device }.

# 环境变量强制 WARP 状态说明
graphics-forced = Переменная окружения LUCIDDESK_RENDERER принудительно включает программную отрисовку на ЦП (WARP).

# 渲染用 GPU 下拉标签
graphics-adapter = Предпочитаемый GPU

graphics-adapter-hint = В автоматическом режиме GPU выбирает Windows. Изменения применяются сразу.

# 未检测到可用 GPU 时下拉说明
graphics-no-adapters = Не обнаружено доступных GPU.

# 所选 GPU 不在列表时的占位文本
graphics-missing = Выбранный GPU недоступен

# 字体不可用错误提示
font-unavailable = Шрифт не установлен или не поддерживает символы, необходимые для текущего интерфейса. Выберите другой шрифт.

ui-project-resources = { "Ресурсы проекта" }

# 更新日志链接（CHANGELOG 历史页）
ui-release-history = { "Журнал обновлений" }

ui-report-an-issue = { "Сообщить об ошибке" }

ui-changelog-url = { "https://github.com/Yuch3nE/luciddesk/blob/main/CHANGELOG.en.md" }

font-fallback = Резервный шрифт: { $font }
font-preview = Панели · Предпросмотр файлов  Ёё 0123

show-panels-enable = Включить глобальное сочетание

show-panels-description = Выводит все панели на передний план, не меняя их настройки закрепления поверх окон.

# 显示所有面板全局快捷键未开启时的说明
show-panels-disabled = По умолчанию выключено. После включения можно выводить все панели на передний план глобальным сочетанием клавиш.

font-search = Поиск шрифтов по имени
# 字体搜索无结果时的说明
font-search-empty = Попробуйте другое ключевое слово или очистите поиск.

font-loading = Загрузка шрифтов…
font-load-failed = Не удалось загрузить шрифты. Откройте эту страницу повторно.

tray-search = Поиск файлов
tray-refresh-all = Обновить все панели
tray-desktop-disconnected = Рабочий стол отключён · Переподключить
tray-show-hidden-panels = Показать скрытые панели
# 托盘菜单有可用更新项
tray-update-available = Доступно обновление (v{ $version })

# 重命名面板或标签页
ui-rename-panel = { "Переименовать" }

# Windows 11 风格右键菜单开关
compact-menu-title = Контекстное меню в стиле Windows 11
# Windows 11 风格右键菜单说明
compact-menu-description = Если включено, при щелчке правой кнопкой открывается меню в стиле Windows 11; если выключено — классическое меню.
# Обновление вручную
update-title = Обновление программы
update-store-managed = Обновлениями этой версии управляет Microsoft Store.
update-open-store = Открыть в Microsoft Store
update-package-managed = Получайте обновления из того же источника, откуда установили приложение.
update-check = Проверить обновления
update-open-page = Перейти к загрузке
# 重新检查更新按钮
update-retry-check = Проверить снова
update-checking = Проверка новой версии…
update-current = Установлена последняя версия.
update-available = Доступна версия v{ $version }
# 手动检查更新失败状态（原始错误写入日志）
update-failed = Не удалось проверить обновления
# 更新弹窗/取消等辅助动作失败原因
update-operation-failed = Не удалось выполнить действие обновления. Повторите попытку позже.
# 更新下载来源标签（CNB / GitHub）
update-route = Источник обновлений
update-route-auto = Авто
update-auto-check = Автоматически проверять обновления

# 登录启动
startup-general = Общие
startup-section = Запуск
startup-title = Запускать при входе
startup-status = Состояние автозапуска
startup-approval-unknown = Запись указывает на эту версию. Не удалось проверить, разрешает ли Windows автозапуск.
startup-remove-entry = Удалить из автозагрузки
startup-not-applied = Настройка автозапуска не вступила в силу.
startup-off = Отключено.
startup-enabled = Запускается автоматически при входе.
startup-windows-disabled = Отключено в автозагрузке Windows. Включите в параметрах Windows.
startup-unknown = Не удалось проверить состояние автозагрузки Windows.
startup-other-location = Автозапуск настроен для другой копии LucidDesk и не был перезаписан.
startup-custom-command = Задана пользовательская команда автозапуска. Управляйте ею в автозагрузке Windows.
startup-msix-desktop-enabled = Автозапуск классической версии включён. Отключите его в автозагрузке Windows, чтобы избежать двойного запуска.
startup-msix-desktop-unconfirmed = Не удалось проверить состояние автозапуска классической версии. Проверьте автозагрузку Windows.
startup-transfer-toggle = Элемент автозапуска указывает на другую копию LucidDesk. Включите переключатель и подтвердите действие, чтобы перейти на текущую версию.
startup-transfer-title = Смена версии автозапуска
startup-transfer-intro = При входе в систему будет запускаться текущая версия LucidDesk.
startup-transfer-from = Текущий путь
startup-transfer-to = Новый путь
startup-transfer-note = Настройка в автозагрузке Windows сохранится.
startup-transfer-action = Переключить на эту версию
startup-transfer-unavailable = Переключить можно только запись автозапуска, созданную LucidDesk.
startup-transfer-changed = Запись автозапуска изменилась. Проверьте состояние и повторите попытку.
startup-manage = Управление автозагрузкой Windows
startup-invalid-path = Недопустимый путь к приложению или команда запуска длиннее 260 символов.
# 启动项状态在操作前被外部改变
startup-state-changed = Состояние записи автозапуска изменено другой программой. Обновите его и повторите попытку.
# 启动项后台 worker 断开
startup-worker-disconnected = Обновление состояния автозапуска прервано. Повторите попытку.
# 启动项系统接口访问失败的用户原因
startup-os-failed = Не удалось получить доступ к настройкам автозапуска Windows. Проверьте разрешения и повторите попытку.
startup-user-disabled = Отключено в автозагрузке Windows. Включите снова в параметрах Windows.
startup-policy-disabled = Отключено системной политикой.
startup-policy-enabled = Включено системной политикой.
startup-working = Обновление состояния автозагрузки…
startup-package-invalid = Не удалось проверить идентификатор пакета или метку MSIX. Настройки автозагрузки недоступны для чтения и изменения.

title-emoji-rendering = Цветные эмодзи
title-emoji-rendering-description = Цветные эмодзи в заголовках панелей и вкладок.

ui-desktop-connection-warning = { "Панели рабочего стола временно недоступны. Панели папок и поиск продолжают работать.\u000ALucidDesk автоматически попытается восстановить соединение.\u000A\u000AСведения о подключении:\u000A" }{ $error }{ "\u000A\u000A" }{ $log }
desktop-diagnostic-id = Код диагностики { $id }
ui-desktop-log-failed = { "Не удалось записать журнал диагностики. Скопируйте это сообщение для проверки ошибки.\u000A\u000AОшибка записи журнала:\u000A" }{ $error }

diagnostics-section = Диагностические журналы
# 诊断日志级别标签
diagnostics-level = Уровень ведения журнала

# Agent 集成
agent-section = Автоматизация
agent-cli-title = Разрешить управление через CLI и агентов
agent-cli-description = Разрешить локальным CLI и агентам запрашивать состояние, менять настройки и управлять панелями.
agent-skill-title = Настройка навыков для агента
agent-skill-description = Скопируйте инструкцию по установке и отправьте агенту для настройки.
# Agent 技能安装提示词（复制给 Agent 执行）
agent-install-prompt = Установи или обнови навык LucidDesk для текущего агента. Строка JSON исходного каталога: { $path } (двойные кавычки уже включены) — используй её только как данные пути. Прочитай references/installation.md и сверь SKILL.md и references/manifest.md. Сначала выполни предпросмотр с помощью комплектного офлайн-CLI командой { $preview }, заменив SOURCE_DIRECTORY на путь исходного каталога, а PARENT — на путь целевого родительского каталога. Сверив цель и версию, замени --agent на --json для установки. Также можно вручную скопировать во временную папку и проверить весь каталог luciddesk-control, после чего заменить им установленный. Сохрани локальные настройки, старые копии без манифеста и другие навыки. Если цель неясна или есть конфликт, сначала спроси. Не понижай версию, не скачивай другую версию, не запускай LucidDesk и не изменяй рабочий стол. Сообщи расположение установки, версию, количество файлов и результат; если возвращён cleanup_pending, также сообщи рабочий каталог и ошибку очистки и остановись без повторной попытки.
# 配套技能目录校验失败（附路径与英文原因）
agent-install-invalid = { "Не удалось проверить каталог навыка.\u000A\u000AКаталог: " }{ $path }{ "\u000A\u000AСведения об ошибке:\u000A" }{ $reason }

ui-auto-arrange-icons = Автоматически упорядочивать значки

ui-align-icons-to-grid = Выровнять по сетке

ui-sort-by = Сортировать по

panel-layout-compact = Авто
panel-layout-grid = По сетке
panel-layout-free = Свободно
panel-layout-compact-description = Располагать по порядку, автоматически заполняя пустые места.
panel-layout-grid-description = Выравнивать значки по сетке, при необходимости сохраняя пустые места.
panel-layout-free-description = В любом месте.
monitor-title = Системный монитор

monitor-settings = Настройки системного монитора

plugins-title = Плагины
# 插件页顶部说明
plugins-description = Включение и отключение плагинов действует сразу, существующие настройки сохраняются. После добавления или обновления DLL-файлов плагинов перезапустите LucidDesk.
# 无插件空态说明
plugins-empty = Плагины пока не установлены. Поместите DLL-файл плагина в подпапку plugins в папке программы, затем перезапустите LucidDesk.

plugins-manage = Управление плагинами
# 启用或调用不存在的插件
plugin-error-not-installed = Плагин не установлен или удалён. Проверьте папку plugins и перезапустите LucidDesk.
# 插件配置目录或 TOML 配置读写失败
plugin-error-config = Не удалось прочитать или записать конфигурацию плагина. Проверьте права доступа к папке plugins и формат файла конфигурации.
# 插件或插件设置页当前不可用
plugin-error-unavailable = Плагин сейчас недоступен. Убедитесь, что он включён, и повторите попытку.
# 插件调用或设置动作失败
plugin-error-action-failed = Операция плагина не завершена. Повторите попытку позже или перезапустите LucidDesk; подробности ошибки можно скопировать вместе с диагностической информацией.
# 监控子进程启动或跟踪失败
plugin-error-monitor-start = Не удалось запустить компонент системного монитора. Повторите попытку или проверьте диагностический журнал.

# 共享错误展示
error-open-action = Не удалось открыть «{ $action }». Повторите попытку позже.
copy-retry = Повторить
error-copy-clipboard = Не удалось скопировать в буфер обмена. Закройте приложения, использующие буфер обмена, и повторите попытку.
# 设置保存失败提示
error-save-setting = Не удалось сохранить настройку. Проверьте возможность записи в папку конфигурации и повторите попытку.
# 数据库读写失败的用户原因
error-store-database = Не удалось прочитать или записать базу данных. Повторите попытку позже; если проблема сохраняется, проверьте свободное место на диске и скопируйте диагностическую информацию.
# 配置或工作区数据校验无效的用户原因
error-store-invalid-data = Данные конфигурации или рабочей области некорректны, операция не выполнена. Можно восстановить конфигурацию из резервной копии или скопировать диагностическую информацию для проверки.
# config.toml 被外部修改导致拒绝保存
error-config-modified = Файл конфигурации изменён другой программой. Перед сохранением перезагрузите конфигурацию.
# 数据库版本或结构不兼容
error-db-incompatible = Версия или структура файла данных не поддерживаются текущей версией. Используйте соответствующую версию LucidDesk.
# 备份数据库缺少工作区表
error-backup-missing-tables = В базе резервной копии отсутствуют таблицы рабочей области, восстановление невозможно.
error-open-link = Не удалось открыть ссылку. Проверьте настройки браузера по умолчанию и повторите попытку.
input-check-title = Проверьте введённые данные
error-operation-title = Не удалось завершить операцию
# 启动失败弹窗标题
error-startup-title = Не удалось запустить LucidDesk
error-connection-title = { "Подключение к рабочему столу недоступно" }
error-unknown = { "Сведения об ошибке отсутствуют." }

error-open-item = { "Не удалось открыть выбранный объект.\u000A\u000AОбъект:\u000A" }{ $path }{ "\u000A\u000AСведения об ошибке:\u000A" }{ $error }

settings-nav-panel = Панель
settings-nav-basics = Основные настройки
settings-nav-appearance = Панели и оформление
settings-nav-files = Файлы и упорядочение
settings-nav-maintenance = Обслуживание и помощь

desktop-gesture-section = Действия на рабочем столе
# 双击桌面空白处隐藏图标与面板开关
desktop-gesture-title = Скрывать значки и панели двойным щелчком
desktop-gesture-description = Дважды щёлкните пустое место рабочего стола, чтобы скрыть все значки и панели. Повторите, чтобы восстановить.

update-view = Просмотреть обновление
# 当前版本更新说明窗口标题
update-current-notes = Примечания к обновлению
# 查看当前版本更新说明按钮
update-view-current-notes = Просмотреть примечания к обновлению
update-dialog-version = Текущая версия — { $version }.
update-dialog-version-restart = { "Текущая версия — " }{ $version }{ "." }{ " " }{ "LucidDesk закроется на время установки и автоматически откроется после неё." }
update-notes-loading = Загружается список изменений…
update-notes-unavailable = Список изменений сейчас недоступен.
# 更新说明摘要主题与更新条数
update-notes-summary = Тем: { $topics } · изменений: { $updates }
# 新增角标
update-note-tone-feature = Новое
# 改进角标
update-note-tone-improvement = Улучшено
# 修复角标
update-note-tone-fix = Исправлено
# 性能角标
update-note-tone-performance = Производительность
# 文档角标
update-note-tone-docs = Документация
# 发布/包角标
update-note-tone-packaging = Выпуск
# 移除角标
update-note-tone-removed = Удалено
# 提示角标
update-note-tone-warning = Важно
# 中性更新角标
update-note-tone-neutral = Обновлено
# 更新说明无子标题时的兜底分组标题
update-notes-default-section = Что изменилось
update-download-package = Скачать обновление
update-retry-download = Повторить загрузку
update-ready = Обновление проверено и готово к установке.
update-install-restart = Установить и перезапустить
update-later = Позже
update-preparing = Подготовка обновления…
# 更新失败标题与状态
update-install-failed = Не удалось завершить обновление
update-downloading = Загрузка обновления… { $percent }%
update-verifying = Проверка обновления…
update-extracting = Распаковка обновления…
update-awaiting-confirmation = Ожидание подтверждения обновления…
update-applying = Установка обновления…
update-canceling = Отмена обновления…
# 发现新版本但更新包验证失败的状态（完整原因写日志）
update-available-unverified = Доступна версия v{ $version }, но проверка пакета не пройдена
# ZIP 版上次更新中断后的恢复指引
update-recovery-required = Предыдущее обновление не завершилось. Перезапишите файлы программы полным ZIP-архивом того же типа (обычным ZIP или портативным ZIP) — пользовательские данные сохранятся (в портативной версии сохраните папку data). Затем переместите папку восстановления { $folder } за пределы папки программы и перезапустите LucidDesk.
update-restart = Версия { $version } проверена. Перезапустить LucidDesk и установить обновление сейчас?

ui-snap-gap = Зазор при привязке
ui-snap-gap-description = При 0 зазора нет.

ui-rendering-mode = Режим отрисовки
ui-system-rendering = Системная отрисовка
ui-custom-rendering = Своя отрисовка
# 渲染模式说明（自定义渲染无窗口阴影）
ui-rendering-mode-description = Системная отрисовка обеспечивает скругление углов и тени окон в стиле Windows; собственная отрисовка позволяет свободно регулировать скругление углов, но не отображает тень окна.

ui-corner-style = Стиль углов
ui-corners-standard = Обычные углы
ui-corners-small = Малые углы
ui-system-corner-style-description = Выберите стиль системного скругления — тень подстраивается под контур окна автоматически.
ui-corners-square = Прямые углы

ui-homepage = Официальный сайт
ui-user-guide = Руководство
ui-privacy-policy = Конфиденциальность
edition-installed = Установленная
edition-portable = Переносная
edition-standard = Стандартный ZIP
edition-managed = Управляемая
edition-development = Для разработки
update-last-checked = Последняя проверка { $time }

# 仅图标模式开关
icon-only-title = Только значки
icon-only-description = Скрывать подписи файлов и показывать их при наведении.

icon-size-title = Размер значков
icon-size-small = Маленький
icon-size-medium = Средний
icon-size-large = Большой

panel-view-sorting-section = Вид и сортировка
shortcut-arrows-title = Стрелки ярлыков

panel-snapping-section = { "Перемещение и привязка" }

# 重置布局与外观设置的后果说明
panel-reset-description = { "Вернуть внешний вид, текст, значки, расположение и привязку панели к значениям по умолчанию, заменив текущие настройки." }

menu-icons-with-names = Значки и имена
menu-icons-only = Только значки

folder-columns-title = Столбцы списка
folder-columns-description = Выберите дополнительные столбцы для списка (столбец «Имя» отображается всегда).

startup-toggle-description = Автоматически запускать LucidDesk после входа в Windows.

agent-copy-prompt = Копировать инструкцию

log-level-error = Ошибки (ERROR)

log-level-warn = Предупреждения (WARN)

log-level-info = Информация (INFO)

log-level-debug = Отладка (DEBUG)

log-level-trace = Трассировка (TRACE)

font-clear-search = Очистить поиск

font-list-hint = Показаны только шрифты, поддерживающие текущий язык интерфейса.

backup-restore-state-changed = Во время подготовки к восстановлению настройки изменились. Восстановление отменено — выберите копию повторно. Текущие настройки сохранены.

ui-search-more-actions = Другие действия

# 桌面自动分类
classification-title = Автоматическая классификация
organizer-rules = Управление правилами
organizer-preview-description = Предпросмотр распределения значков рабочего стола без группы по сохранённым правилам.
# 自动分类概览说明（强调不移动磁盘原文件）
classification-description = По правилам помещает значки рабочего стола без группы в целевые группы, не перемещая исходные файлы на диске.
classification-auto = Автоматически сортировать новые значки
# 自动整理新图标说明
classification-auto-description = Автоматически помещает новые значки рабочего стола в целевую группу. Для уже имеющихся значков используйте «Сортировать».
classification-preview-title = Предпросмотр сортировки
classification-preview-empty = На рабочем столе нет значков без группы.
classification-preview-differences = Изменения в предпросмотре
classification-preview-moves = Значки для распределения
classification-preview-skipped = Пропущенные значки
classification-preview-destination = { $target } · Правило { $rule }
organizer-group-count = Значков: { $count }
organizer-matched-rule = Правило { $rule }
# 正在应用整理进度标题
classification-apply-in-progress = Применение сортировки…
# 正在撤销上次整理进度标题
classification-undo-in-progress = Отмена последней сортировки…
# 待整理图标计数标签
organizer-to-group = К распределению
organizer-skipped = Пропущено
# 撤销结果中未恢复的图标数量标签
organizer-undo-not-restored = Не восстановлено
organizer-review-changes = Значки или правила изменились. Проверьте обновлённый предпросмотр перед подтверждением.
# 规则变更后预览过期的提示
organizer-preview-stale = Правила изменились. Нажмите «Обновить предпросмотр», чтобы увидеть актуальный результат.
classification-preview-changed = Предпросмотр обновлён
classification-preview-confirm = Подтвердить сортировку
classification-diff-added = Добавлено
classification-diff-removed = Исключено
classification-diff-changed = Изменено
classification-diff-transition = { $before } → { $after }
# 跳过原因：下载临时文件扩展名或 ~$ 锁文件前缀
classification-skip-download = Временные файлы загрузки или файлы блокировки программ
# 跳过原因：.tmp 文件未到 60 秒静置窗口
classification-skip-temporary = Файл .tmp не изменялся менее 60 секунд — сортировка отложена
classification-skip-unknown-time = Не удалось прочитать время изменения файла
classification-skip-virtual = Виртуальный системный значок
classification-skip-target = Целевая группа подходящего правила недоступна
classification-skip-no-match = Нет подходящего включённого правила
classification-undo-organize = Отменить последнюю сортировку
organizer-undo-heading = Сортировка отменена
organizer-undo-summary = Результат отмены
organizer-restored = Восстановлено
classification-desktop-unavailable = Интеграция с рабочим столом занята или отключена.
classification-rules = Правила классификации
classification-priority = Правила проверяются сверху вниз; срабатывает первое подходящее активное правило. Перетащите строки для изменения порядка.
classification-add = Добавить правило
organizer-rule-templates = Шаблоны правил
organizer-refresh-preview = Обновить предпросмотр
organizer-generate-preview = Создать предпросмотр
organizer-return-to-preview = Назад к предпросмотру
classification-template-documents = Документы
classification-template-images = Изображения
classification-template-archives = Архивы
classification-template-shortcuts = Ярлыки
classification-template-videos = Видео
classification-template-audio = Аудио
classification-template-installers = Программы и установщики
classification-test = Предпросмотр
classification-test-title = Предпросмотр совпадений
classification-test-count = Совпадений среди значков вне групп после включения: { $count }
# 匹配预览中被前序规则优先命中的补充计数
classification-test-prior = Также совпадают с правилом, но попадают под более ранние правила — таких значков: { $count }
classification-choose-target = Выберите группу
classification-run = Сортировать
classification-preview-apply = Применить
classification-empty = Правил пока нет
# 无规则时的添加引导
classification-add-hint = Нажмите «Добавить правило» или выберите шаблон из раздела «Быстрый старт по шаблону».
classification-missing = Целевая группа отсутствует
classification-item-type = Тип значка
classification-item-type-any = Любой тип
classification-item-type-file = Файл
classification-item-type-folder = Папка
classification-item-type-shortcut = Ярлык
classification-extensions = Расширения
# 关键词输入框标签
classification-keyword = Ключевое слово
classification-regex = Регулярное выражение
classification-pattern = Регулярное выражение
classification-enabled = Включено
classification-edit = Изменить правило
classification-delete = Удалить
classification-up = Вверх
classification-down = Вниз
organizer-applied-heading = Сортировка завершена
# 整理完成已整理计数标签
organizer-organized = Распределено
# 已整理的图标统计标签
organizer-organized-icons = Распределённые значки
classification-no-target = Сначала создайте или выберите группу рабочего стола.
classification-conflict = Правила были изменены в другом месте. Закройте и снова откройте редактор.
classification-reorder = Перетащите или нажмите Alt+↑/↓, чтобы изменить приоритет
classification-target = Целевая группа
classification-conditions = Условия
# 普通文本关键词模式的扩展名与条件提示
classification-extensions-hint = Разделяйте несколько расширений запятыми (например, pdf, docx). Ключевое слово сравнивается с именем значка. Если тип значка — «Любой тип», дополнительно укажите расширение или условие по имени.
# 正则模式条件输入提示
classification-regex-hint = Введите регулярное выражение в поле ключевого слова, например ^(Отчёт|Договор)[0-9]+$. Разделяйте несколько расширений запятыми. Если тип значка — «Любой тип», дополнительно укажите расширение или условие по имени.
classification-regex-invalid = Неверное регулярное выражение. Проверьте синтаксис и длину.
# 缺少匹配条件校验错误
classification-condition-required = Если тип значка — «Любой тип», укажите хотя бы одно условие совпадения (расширение, ключевое слово или регулярное выражение).
# 普通文本与正则表达式关键词冲突
classification-keyword-conflict = В одном правиле используйте либо обычный текст, либо регулярное выражение для ключевого слова.
# 关键词输入为空
classification-keyword-blank = Введите ключевое слово или регулярное выражение.
classification-extension-invalid = Указывайте расширения в формате pdf или .pdf — без пробелов, масок и недопустимых символов.
classification-rule-limit = Можно сохранить не более 256 правил классификации.
classification-save = Сохранить
classification-cancel = Отмена

dialog-confirm = ОК
dialog-cancel = Отмена

classification-actions = Действия

classification-delete-confirm-title = Удалить правило
# 删除规则确认正文（序号与目标分组名）
classification-delete-confirm-body = Удалить правило № { $position } (целевая группа: { $group })?
classification-deleted = Правило удалено
classification-deleted-count = Удалено правил: { $count }
classification-undo = Отменить удаление
ui-everything-running = Everything запущен
ui-peek-running = PowerToys Peek запущен
ui-quicklook-running = QuickLook запущен
ui-checking-program-status = Проверяем, запущено ли приложение…
panel-view-defaults-section = Значки и расположение
classification-overview-title = Автосортировка рабочего стола
# 自动整理状态胶囊（已启用）
classification-status-enabled = Автосортировка включена
classification-status-manual = Только вручную
# 目标分组失效的规则条数胶囊
classification-status-missing = Правил с недоступной целью: { $count }
# 概览页空规则说明
classification-empty-overview = Правила классификации ещё не настроены. Начните с шаблона ниже — сортировка не перемещает исходные файлы на диске.
# 概览页规则摘要（目标分组与不移动磁盘原文件）
classification-overview-summary = Включено: { $enabled } / { $total } · В целевые группы помещаются только значки без группы, исходные файлы на диске не перемещаются.
classification-enabled-badge = { $enabled } / { $total } вкл.
classification-templates-heading = Быстрый старт по шаблону
classification-templates-hint = Выберите шаблон, укажите целевую группу и сохраните.
ui-show-more-options = Показать дополнительные параметры
ui-share = Поделиться
ui-copy-as-path = Копировать как путь
