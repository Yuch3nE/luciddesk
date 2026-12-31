# LucidDesk interface. Keep message IDs and variable names stable.

# 无法加载应用图标（附错误详情）
ui-could-not-load-app-icon = { "LucidDesk 아이콘을 불러올 수 없습니다.\u000A\u000A오류 세부 정보:\u000A" }{ $error }

# 无法注册托盘恢复消息
ui-could-not-register-tray-recovery-message = { "알림 영역 아이콘 설정을 완료할 수 없습니다.\u000A\u000A오류 세부 정보:\u000AWindows 작업 표시줄 다시 시작 알림을 받을 수 없습니다." }

# LucidDesk · 桌面面板与文件整理
ui-luciddesk-desktop-organization = { "LucidDesk · 바탕 화면 정리" }

# 无法添加 LucidDesk 托盘图标
ui-could-not-add-luciddesk-tray-icon = { "LucidDesk 알림 영역 아이콘을 추가할 수 없습니다." }

# 无法初始化托盘交互
ui-could-not-initialize-tray-interaction = { "LucidDesk 알림 영역 아이콘을 활성화할 수 없습니다.\u000A\u000A오류 세부 정보:\u000AWindows에서 알림 영역 아이콘의 상호 작용 설정을 적용하지 못했습니다." }

# 显示面板
ui-show-panels = { "모든 패널 표시" }

# 新建面板
ui-new-group = { "새 패널" }
# 新面板默认标题（区别于菜单“新建面板”命令）
ui-new-panel-title = 새 패널

# 新建文件夹面板…
ui-new-folder-panel = { "새 폴더 패널…" }

# 设置
ui-settings = { "설정" }
# 面板右键菜单与单面板设置窗口标题
ui-panel-settings = { "패널 설정" }

ui-panel-background = { "배경 표시" }
# 关闭显示背景后的说明
ui-panel-background-description = { "패널 배경 재질을 숨기고 바탕 화면을 바로 표시합니다." }
# 恢复此面板默认设置
ui-reset-panel-settings = { "이 패널 설정을 기본값으로 복원" }
# 恢复此面板默认设置的确认正文
ui-reset-panel-confirm = ‘{ $panel }’ 패널을 기본 설정으로 복원하시겠습니까? 이 패널의 사용자 지정 레이아웃, 보기 및 모양 설정이 기본값으로 복원됩니다.
ui-reset-panel-shared = 이 창의 모든 탭에서 탭 스타일, 탭 정렬, 마우스 오버 시 펼치기도 전역 설정으로 돌아갑니다.

# 退出 LucidDesk
ui-exit-luciddesk = { "LucidDesk 종료" }

# 无法打开所选项目
ui-could-not-schedule-opening-the-item = { "선택한 항목을 열 수 없습니다. 다시 시도하세요." }

# 面板已关闭或当前不可用
ui-panel-closed = { "이 패널이 닫혔거나 현재 사용할 수 없습니다." }

# 非文件夹面板不能更换文件夹
ui-this-is-not-a-folder-panel = { "이 패널은 폴더 패널이 아니므로 폴더를 변경할 수 없습니다." }

# 文件操作失败（附错误详情）
ui-file-operation-failed = { "파일 작업을 완료하지 못했습니다.\u000A\u000A오류 세부 정보:\u000A" }{ $error }

# 无法执行此文件操作
ui-could-not-schedule-file-operation = { "이 파일 작업을 실행할 수 없습니다. 다시 시도하세요." }

rename-context-unavailable = { "이름 바꾸기를 계속할 수 없습니다.\u000A\u000A오류 세부 정보:\u000A이 작업에 필요한 앱 상태를 더 이상 사용할 수 없습니다." }

# Everything 搜索
ui-everything-search = { "Everything 검색" }

# 找不到此面板
ui-group-not-found = { "이 패널을 찾을 수 없습니다." }

# 无法读取文件夹（附路径与权限提示及错误详情）
ui-cannot-read-folder-check-the-path-and-permissions-n = { "이 폴더의 내용을 읽을 수 없습니다. 경로와 접근 권한을 확인하세요.\u000A\u000A오류 세부 정보:\u000A" }{ $error }

# 选择要显示的文件夹
ui-select-a-folder-to-display = { "표시할 폴더 선택" }

# 无法打开文件夹选择器
ui-could-not-open-folder-picker = { "폴더 선택 창을 열 수 없습니다." }

# 检测到第三方桌面管理软件时的补充指引
desktop-manager-guidance = { $manager } 바탕 화면 구성 요소가 감지되었습니다. 이번 문제의 원인인지는 아직 확실하지 않습니다. 문제가 계속되면 해당 소프트웨어에서 바탕 화면 아이콘 관리를 일시 중지한 뒤 다시 시도하세요.
# 桌面图标已被其他连接管理或正在恢复
desktop-owner-busy = 바탕 화면 아이콘이 다른 연결(예: 다른 LucidDesk 인스턴스)에서 사용 중이거나 아직 복구 중입니다. 잠시 후 다시 시도하세요.
desktop-sync-failed = 바탕 화면 아이콘을 동기화할 수 없습니다.
# 组件准备失败（含 MSIX 部署、路径、签名或文件异常兜底）
desktop-connect-component-failed = 바탕 화면 연결 구성 요소를 준비하지 못했습니다. 다시 시도하거나 진단 정보를 복사하세요.
# 桌面组件缓存不匹配，正在重建
desktop-connect-cache-mismatch = 바탕 화면 구성 요소 캐시 검증에 실패해 다시 준비하고 있습니다.
# 桌面组件部署正忙
desktop-connect-component-busy = 바탕 화면 구성 요소를 배포하는 중입니다. 잠시 후 자동으로 다시 시도합니다.
# Explorer 中旧版组件尚未释放
desktop-connect-old-component = 탐색기의 이전 바탕 화면 구성 요소가 아직 해제되지 않았습니다. 해제 후 다시 연결합니다.
# 桌面连接响应超时
desktop-connect-timeout = 바탕 화면 연결 시간이 초과되어 자동으로 다시 연결하고 있습니다.
# 桌面过滤连接握手失败
desktop-connect-handshake-failed = 바탕 화면 필터 핸드셰이크에 실패해 다시 연결하고 있습니다.
# 桌面同步尚未完成
desktop-connect-sync-busy = 바탕 화면 아이콘 동기화가 아직 완료되지 않았습니다. 잠시 후 다시 시도하세요.
# 桌面过滤请求正忙
desktop-connect-request-busy = 다른 바탕 화면 아이콘 요청을 처리 중입니다. 잠시 후 다시 시도하세요.
# 桌面过滤/同步请求执行失败
desktop-connect-request-failed = 바탕 화면 아이콘 동기화 요청에 실패해 복구를 시도하고 있습니다.
# Explorer 拒绝桌面过滤请求
desktop-connect-rejected = 탐색기에서 바탕 화면 아이콘 요청을 거부했습니다. 복구를 시도하고 있습니다.
# 桌面过滤数据/请求无效
desktop-connect-invalid = 바탕 화면 아이콘 데이터 검증에 실패해 이번 동기화를 건너뛰었습니다.
# 未识别的桌面连接失败原因兜底文案
desktop-connect-cause-generic = 바탕 화면 아이콘 서비스에 일시적으로 연결할 수 없어 자동으로 다시 시도하고 있습니다.

# Explorer 视图过滤连接已断开
ui-explorer-view-filter-disconnected = { "파일 탐색기 보기 필터와의 연결이 끊어졌습니다." }

# 桌面过滤连接尚未就绪
ui-desktop-filter-is-not-ready = { "바탕 화면 필터가 아직 준비되지 않았습니다." }

# 桌面面板正在同步
ui-desktop-groups-are-syncing-try-again-shortly = { "바탕 화면 패널을 동기화하는 중입니다. 잠시 후 다시 시도하세요." }

# 请先结束当前预览或重命名操作
ui-finish-preview-or-rename = { "먼저 미리 보기 또는 이름 바꾸기를 완료하세요." }

# 在资源管理器中打开
ui-open-in-file-explorer = { "파일 탐색기에서 열기" }

# 刷新
ui-refresh = { "새로 고침" }

# 更换文件夹…
ui-change-folder = { "폴더 변경…" }

# 视图
ui-view = { "보기" }

# 图标
ui-icons = { "아이콘" }

# 列表
ui-list = { "목록" }

# 显示列
ui-columns = { "열" }

# 锁定面板
ui-lock-panel = { "패널 잠금" }

# 自动收起
ui-auto-collapse = { "자동 접기" }
# 收起后悬停展开
ui-hover-restore = { "마우스 오버 시 펼치기" }
ui-hover-restore-description = { "접힌 패널 위에 포인터를 두면 펼치고, 포인터가 떠나면 다시 접습니다." }

# 始终置顶
ui-always-on-top = { "항상 위에 표시" }
ui-panel-layer-failed = 이 패널의 항상 위에 표시 설정을 변경할 수 없습니다. 다시 시도하세요.

# 新建桌面面板（菜单项）
ui-new-group-panel = { "새 바탕 화면 패널" }

# 标签页
ui-tabs = { "탭" }

# 关闭面板
ui-close-panel = { "패널 닫기" }

# 新建标签页
ui-new-group-tab = { "새 탭" }

# 上一个标签页
ui-previous-tab = { "이전 탭" }

# 下一个标签页
ui-next-tab = { "다음 탭" }

# 重命名标签页
ui-rename-tab = { "탭 이름 바꾸기" }

# 向左移动
ui-move-left = { "왼쪽으로 이동" }

# 向右移动
ui-move-right = { "오른쪽으로 이동" }

# 分离为独立面板
ui-detach-as-panel = { "별도 패널로 분리" }

# 关闭标签页
ui-close-tab = { "탭 닫기" }

# 展开面板
ui-expand-panel = { "패널 펼치기" }

# 收起面板
ui-collapse-panel = { "패널 접기" }

# 类型
ui-type = { "유형" }

# 文件夹类型
ui-folder-type = { "폴더" }

# 修改时间
ui-modified = { "수정한 날짜" }

# 大小
ui-size = { "크기" }

# 面板菜单
ui-group-menu = { "패널 메뉴" }
# 右键菜单统称（菜单打开失败提示用）
ui-context-menu = 우클릭 메뉴

# 找不到面板或标签页
panel-or-tab-unavailable = { "이 패널 또는 탭을 찾을 수 없습니다." }

# 无法保存面板设置和布局（附错误详情）
ui-could-not-save-group = { "패널 설정과 레이아웃을 저장할 수 없습니다.\u000A\u000A오류 세부 정보:\u000A" }{ $error }

# 拖拽目标面板不可用
ui-target-panel-unavailable = { "대상 패널을 더 이상 사용할 수 없습니다. 다시 드래그하세요." }

# 所选项目已变化需重新拖动
ui-selection-changed-drag-again = { "선택한 항목이 변경되었습니다. 다시 드래그하세요." }

# 无法检查 Peek 进程
ui-could-not-inspect-peek-process = { "PowerToys Peek 실행 여부를 확인할 수 없습니다." }

# 无法使用 PowerToys Peek 预览此项目（附错误详情）
ui-could-not-open-powertoys-peek = { "PowerToys Peek으로 이 항목을 미리 볼 수 없습니다.\u000A\u000A오류 세부 정보:\u000A" }{ $error }
ui-peek-service-not-running = PowerToys를 시작하고 Peek를 활성화하세요.
ui-peek-handoff-failed = 선택한 항목을 PowerToys Peek에 전달할 수 없습니다.
ui-peek-did-not-load-selection = PowerToys Peek에서 선택한 항목을 불러오지 못했습니다.

# 项目没有本地文件路径无法预览
ui-this-item-has-no-file-path = { "이 항목에는 로컬 파일 경로가 없어 미리 볼 수 없습니다." }

ui-quicklook-service-not-running = 파일을 미리 보려면 QuickLook을 실행하세요.
ui-quicklook-preview-service-unavailable = QuickLook이 실행 중이지만 미리 보기 서비스를 사용할 수 없습니다. QuickLook을 종료한 후 다시 실행하세요.
ui-quicklook-preview-service-busy = QuickLook이 사용 중입니다. 잠시 후 다시 시도하세요.
ui-quicklook-preview-write-timed-out = QuickLook이 시간 내에 미리 보기 요청을 읽지 못했습니다. 다시 시도하세요.

# 预览已取消
ui-preview-canceled = { "미리 보기 취소됨" }

configuration-directory-path-unavailable = { "설정 파일의 저장 위치를 확인할 수 없습니다." }

# 自动
ui-automatic = { "자동" }

# 恢复前自动保存的备份类型标签
ui-before-restore = { "복원 전 백업" }

# 手动
ui-manual = { "수동" }

# 旧备份删除失败的补充片段（括号形式，可直接拼在完整句后）
ui-old-backups-not-removed = { " (이전 백업 " }{ $failed }{ "개를 삭제하지 못했습니다)" }

backup-runtime-state-missing = { "일시적으로 백업을 관리할 수 없습니다.\u000A\u000A오류 세부 정보:\u000A백업 기능에 필요한 앱 상태를 사용할 수 없습니다." }

# 备份任务正在进行，请稍候。
ui-a-backup-task-is-running-please-wait = { "백업 작업 중입니다. 잠시 기다려 주세요." }

# 备份任务意外结束，请重试。
ui-backup-task-ended-unexpectedly-try-again = { "백업 작업이 예기치 않게 종료되었습니다. 다시 시도하세요." }

# 配置未变化无需重复备份
ui-configuration-unchanged-no-new-backup-needed = { "설정이 변경되지 않아 새 백업이 필요하지 않습니다." }

# 备份相关操作失败（附错误详情）
backup-task-failed = { "백업 작업에 실패했습니다.\u000A\u000A오류 세부 정보:\u000A" }{ $error }

# 无法读取备份策略（附错误详情）
backup-policy-unavailable = { "백업 정책을 읽을 수 없습니다.\u000A\u000A오류 세부 정보:\u000A" }{ $error }
backup-history-unavailable = 백업 기록을 읽을 수 없습니다.
backup-config-missing = 백업에 config.toml이 없어 전역 설정을 복원할 수 없습니다.
backup-cli-completed = CLI 백업 작업이 완료되었습니다.

backup-request-not-scheduled = 설정 또는 백업 작업을 예약할 수 없습니다. 다시 시도하세요.
# 导出目标与源备份路径相同
backup-export-source-is-destination = 내보내기 위치가 원본 백업 파일과 동일합니다. 다른 저장 위치나 파일 이름을 선택하세요.

# 读取备份记录…
ui-loading-backup-history = { "백업 기록 불러오는 중…" }

# 暂无备份记录
ui-no-backup-history = { "백업 기록 없음" }

# 上次备份：{}
ui-last-backup = { "마지막 백업: " }{ $date }

# 自动备份失败（附错误详情）
ui-automatic-backup-failed = { "자동 백업에 실패했습니다.\u000A\u000A오류 세부 정보:\u000A" }{ $error }

# 正在创建备份…
ui-creating-backup = { "백업 만드는 중…" }

# 备份成功（自动或手动前缀与旧备份删除提示片段）
ui-backup-completed = { $kind }{ " 백업 완료." }{ $warning }

# 导出 LucidDesk 配置
ui-export-luciddesk-configuration = { "LucidDesk 설정 내보내기" }

# 恢复 LucidDesk 配置
ui-restore-luciddesk-configuration = { "LucidDesk 설정 복원" }

# LucidDesk 配置 (*.db)
ui-luciddesk-configuration-db = { "LucidDesk 설정 (*.db)" }

# 恢复确认中不可访问文件夹的补充段（自带首尾换行，仅非空时嵌入）
ui-nthese-folders-are-currently-unavailable-their-mappings-will-be-kept = { "\u000A다음 폴더에 일시적으로 접근할 수 없습니다. 구성을 복원해도 해당 패널 연결은 유지됩니다:\u000A" }{ $paths }{ "\u000A" }

# 恢复备份确认正文（面板数、版本、备份路径与可选不可访问文件夹列表）
ui-integrity-and-compatibility-checks-passed-npanels-app-version-n-nres = { "무결성 및 호환성 검사를 통과했습니다.\u000A패널 " }{ $panel_count }{ "개 · 앱 버전 " }{ $version }{ "\u000A\u000A복원하면 현재 설정, 레이아웃 및 폴더 연결이 교체되며 디스크의 파일은 변경되지 않습니다.\u000A복원 전에 현재 구성이 자동으로 백업되므로 필요하면 이번 복원을 실행 취소할 수 있습니다.\u000A\u000A백업 파일: " }{ $backup_path }{ "\u000A" }{ $missing }{ "\u000A이 백업을 복원하시겠습니까?" }

# 恢复备份
ui-restore-backup = { "백업 복원" }

# 已取消恢复
ui-restore-canceled = { "복원이 취소됨" }

# 正在保存恢复前备份…
ui-backing-up-current-state = { "현재 상태 백업 중…" }

# 恢复未执行（附错误详情）
ui-restore-not-performed = { "복원을 실행하지 못했습니다. 잠시 후 다시 시도하세요.\u000A\u000A오류 세부 정보:\u000A" }{ $error }

# 恢复成功可撤销本次恢复
ui-restored-you-can-undo-this-restore = { "복원이 완료되었습니다. 이번 복원을 실행 취소할 수 있습니다." }

# 恢复失败，已还原为恢复前的配置（附错误详情）
ui-restore-failed-rolled-back = { "복원에 실패하여 복원 전 구성으로 되돌렸습니다.\u000A\u000A오류 세부 정보:\u000A" }{ $error }

# 恢复失败且回滚也失败（附恢复错误、还原错误与恢复前备份路径）
ui-restore-failed-rollback-failed-previous-backup = { "복원에 실패했으며, 복원 전 설정으로 되돌리지도 못했습니다. 아래 백업 파일을 보관하세요.\u000A\u000A복원 오류:\u000A" }{ $error }{ "\u000A\u000A되돌리기 오류:\u000A" }{ $rollback_error }{ "\u000A\u000A복원 전 백업:\u000A" }{ $backup_path }

# 设置或备份操作失败（附错误详情）
configuration-operation-failed = { "설정 또는 백업 작업에 실패했습니다. 다시 시도하세요.\u000A\u000A오류 세부 정보:\u000A" }{ $error }

# 正在校验备份…
ui-validating-backup = { "백업 확인 중…" }

# 旧版备份
ui-legacy-backup = { "이전 형식 백업" }

# 仅允许删除备份文件夹中的备份文件
ui-only-records-in-the-backup-folder-can-be-deleted = { "백업 폴더에 있는 백업 파일만 삭제할 수 있습니다." }

# 删除这份备份？此操作不会更改当前配置。
ui-delete-this-backup-your-current-configuration-will-not-change = { "이 백업을 삭제하시겠습니까?\u000A삭제 후에는 이 백업으로 복원할 수 없으며, 현재 설정에는 영향을 주지 않습니다." }

# 删除备份
ui-delete-backup = { "백업 삭제" }

# 正在删除…
ui-deleting = { "삭제 중…" }

# 备份已删除
ui-backup-deleted = { "백업 삭제됨" }

backup-export-path-reserved = { "이 위치에 저장하거나 이 파일 이름을 사용할 수 없습니다. 다른 위치나 이름을 선택하세요.\u000A\u000A내보내기 제한:\u000A현재 데이터베이스를 덮어쓸 수 없으며, 파일 이름으로 workspace.db 또는 config.toml을 사용할 수 없습니다." }

backup-workspace-save-pending = 저장 대기 중인 작업 공간 변경 사항이 있습니다. 잠시 후 다시 시도하세요.
backup-source-path-invalid = 절대 경로로 백업 파일을 선택하세요. 제어 문자나 대체 데이터 스트림은 사용할 수 없습니다.
# 恢复来源不能是当前活动的数据库或配置文件
backup-source-path-reserved = LucidDesk가 현재 사용 중인 데이터베이스, 설정 파일 또는 로그 파일은 선택할 수 없습니다. 다른 백업 파일을 선택하세요.
# 备份文件不是稳定完整的独立副本
backup-source-not-standalone = 백업 파일이 불완전하거나 다른 프로그램에서 쓰는 중입니다(같은 폴더에 -wal 로그가 있는 경우 등). 해당 파일을 사용 중인 프로그램을 닫은 뒤 다시 시도하세요.
# 备份磁盘空间不足
backup-insufficient-space = 디스크 여유 공간이 부족하여 백업을 완료할 수 없습니다(필요: { $required }바이트, 사용 가능: { $available }바이트). 디스크 공간을 정리한 뒤 다시 시도하세요.
configuration-reloaded = 설정을 다시 불러와 적용했습니다.

# 正在导出…
ui-exporting = { "내보내는 중…" }

# 已导出：{}
ui-exported = { "내보내기 완료: " }{ $path }

# 重命名输入框打开失败（读取桌面字体失败）
ui-could-not-read-desktop-font = { "이름 바꾸기 입력란을 열 수 없습니다.\u000A\u000A오류 세부 정보:\u000AWindows 바탕 화면 글꼴 설정을 읽을 수 없습니다." }

# 重命名输入框打开失败（创建字体失败）
ui-could-not-create-rename-font = { "이름 바꾸기 입력란을 열 수 없습니다.\u000A\u000A오류 세부 정보:\u000A입력란에 필요한 글꼴을 만들 수 없습니다." }

# 重命名输入框打开失败（创建或设置外观失败）
ui-could-not-create-icon-name-editor = { "이름 바꾸기 입력란을 열 수 없습니다.\u000A\u000A오류 세부 정보:\u000A입력란을 만들거나 모양을 설정하지 못했습니다." }

# 重命名输入框打开失败（编辑状态设置失败）
ui-could-not-attach-name-editor = { "이름 바꾸기 입력란을 열 수 없습니다.\u000A\u000A오류 세부 정보:\u000A입력란의 편집 상태를 설정하지 못했습니다." }

# 重命名输入框打开失败（关联面板窗口失败）
ui-could-not-attach-group-editing-state = { "이름 바꾸기 입력란을 열 수 없습니다.\u000A\u000A오류 세부 정보:\u000A입력란을 패널 창과 연결하지 못했습니다." }

# 重命名失败
ui-rename-failed = { "이름 바꾸기 실패" }
# 重命名名称无效（空名称或含路径分隔符）
ui-rename-invalid-item-name = 이름을 비워 둘 수 없으며 경로 구분 기호(/ 또는 \)도 포함할 수 없습니다.
ui-rename-no-shell-result = Windows에서 이름 바꾸기 결과를 반환하지 않았습니다.

# 重命名失败（附错误详情）
ui-rename-failed-9e1f = { "이름 바꾸기를 완료하지 못했습니다.\u000A\u000A오류 세부 정보:\u000A" }{ $error }

# 文件名
ui-name = { "이름" }

# 正在读取文件夹…
ui-loading-folder = { "폴더 불러오는 중…" }

# 此文件夹为空
ui-this-folder-is-empty = { "이 폴더는 비어 있습니다" }

# 正在读取桌面项目…
ui-loading-desktop-items = { "바탕 화면 항목 불러오는 중…" }

# 将图标拖入此面板
ui-drag-icons-into-this-group = { "아이콘을 이 패널로 끌어오세요" }

# 桌面面板已连接
ui-desktop-groups-connected = { "바탕 화면 패널 연결됨" }

# 桌面面板不可用提示（代码换行拼接错误详情，值内勿加换行）
desktop-groups-unavailable = { "바탕 화면 패널을 일시적으로 사용할 수 없습니다. 폴더 패널과 검색은 계속 사용할 수 있습니다." }

# Explorer 连接已断开，正在等待恢复
ui-explorer-disconnected-waiting-to-reconnect = { "Windows 파일 탐색기와의 연결이 끊어졌습니다." }

# LucidDesk 设置
ui-luciddesk-settings = { "LucidDesk 설정" }

# 最小化
ui-minimize = { "최소화" }

# 还原
ui-restore = { "이전 크기로" }

# 最大化
ui-maximize = { "최대화" }

# 关闭
ui-close = { "닫기" }

# 十六进制色值校验失败提示
ui-invalid-hex-color = 6자리 16진수 색상 코드를 입력하세요(예: #1A2B3C). 앞의 #은 생략할 수 있습니다.

# 按下快捷键…
ui-press-a-shortcut = { "단축키를 누르세요… (Esc 취소)" }

# 此快捷键与现有操作冲突或不受支持，请使用字母、数字、功能键或空格，可搭配 Ctrl、Shift、Alt。
ui-shortcut-conflicts-or-is-unsupported-use-letters-digits-function-key = { "충돌하거나 지원하지 않는 단축키입니다. 문자, 숫자, 기능 키 또는 Space를 사용하고, 필요에 따라 Ctrl, Shift, Alt를 조합하세요." }
# 全局快捷键与预览快捷键冲突时的错误提示
ui-shortcut-conflict-with-preview = 미리 보기 단축키와 충돌합니다. 다른 키 조합을 선택하세요.

# 5 分钟
ui-5-minutes = { "5분" }

# 15 分钟
ui-15-minutes = { "15분" }

# 30 分钟
ui-30-minutes = { "30분" }

# 60 分钟
ui-60-minutes = { "60분" }

# 最近 10 份
ui-last-10 = { "최근 10개" }

# 最近 20 份
ui-last-20 = { "최근 20개" }

# 最近 50 份
ui-last-50 = { "최근 50개" }

# 恢复…
ui-restore-06f9 = { "복원…" }

# 导出…
ui-export = { "내보내기…" }

# 删除…
ui-delete = { "삭제…" }

# 无法初始化设置窗口边框
ui-could-not-initialize-settings-window-frame = { "설정 창 준비를 완료할 수 없습니다.\u000A\u000A오류 세부 정보:\u000A창 테두리 처리를 설정하지 못했습니다." }

# 切换标签页时找不到所属分组或成员
tab-group-unavailable = { "이 패널 또는 탭을 찾을 수 없습니다." }

# 目标标签页不属于当前窗口
ui-target-tab-does-not-belong-to-this-panel = { "이 탭은 현재 창에 속하지 않아 전환할 수 없습니다." }

# 仅桌面面板支持标签页
ui-only-group-panels-support-tabs = { "바탕 화면 패널만 탭을 지원합니다." }

# 请先解锁面板再移动或分离标签页
ui-unlock-the-panel-first = { "패널을 먼저 잠금 해제한 후 탭을 이동하거나 분리하세요." }

# 新建标签页时内部编号耗尽
tab-id-overflow = { "새 탭을 추가할 수 없습니다. LucidDesk를 다시 시작한 후 다시 시도하세요.\u000A\u000A오류 세부 정보:\u000A탭 번호가 사용 가능한 최대값에 도달했습니다." }

# 合并标签页的来源与目标面板条件不满足
ui-select-an-unlocked-group-panel = { "잠겨 있지 않은 바탕 화면 패널만 탭을 지원하는 패널에 병합할 수 있습니다." }

# 合并面板时窗口视图已不可用
ui-panel-closed-or-active-tab-changed = { "패널을 병합할 수 없습니다. 일부 패널 창이 현재 사용할 수 없는 상태입니다. 패널을 다시 선택한 뒤 시도하세요." }

# 面板合并任务派发失败
panel-merge-dispatch-failed = { "선택한 패널을 병합할 수 없습니다. 다시 시도하세요." }

# + {remaining} 个标签页（汇总预览标签）
ui-tabs-a81a = { "+ 탭 " }{ $remaining }{ "개" }

# 面板窗口子类回调注册失败（生命周期与 DPI 监听）
ui-could-not-register-panel-notifications = { "패널 창을 초기화할 수 없습니다.\u000A\u000A오류 세부 정보:\u000A창 메시지 수신을 등록하지 못했습니다. LucidDesk를 다시 시작하세요." }

# 无法初始化无边框面板窗口
ui-could-not-initialize-borderless-group-window = { "패널 창 준비를 완료할 수 없습니다.\u000A\u000A오류 세부 정보:\u000A테두리 없는 창을 설정하지 못했습니다." }

# 桌面状态检查中断自动恢复提示
ui-desktop-audit-thread-stopped-restarting = { "바탕 화면 상태 검사가 중단되어 자동으로 복구하고 있습니다." }

# 桌面图标变动期间延后同步
ui-desktop-is-changing-group-refresh-deferred = { "바탕 화면 아이콘이 변경되는 중입니다. 이번 동기화는 잠시 후 자동으로 다시 시도합니다." }
# 无法读取桌面视图状态
ui-desktop-read-failed = 바탕 화면 아이콘 상태를 일시적으로 읽을 수 없습니다.

# 桌面图标标识重复时跳过本次同步
ui-duplicate-desktop-identities-group-refresh-deferred = { "바탕 화면 아이콘 정보가 올바르지 않아 이번 동기화를 건너뛰었습니다. 자동으로 다시 시도합니다." }

# 搜索本机文件…
ui-search-local-files = { "로컬 파일 검색…" }

# 搜索暂不可用
ui-search-unavailable = { "검색 사용 불가" }

# 正在搜索…
ui-searching = { "검색 중…" }

# 未找到匹配文件
ui-no-matching-files = { "일치하는 파일 없음" }

# 失败状态兜底操作提示
ui-please-try-again = { "다시 시도를 클릭하세요." }

# 正在查询本机文件索引
ui-searching-the-local-file-index = { "로컬 파일 색인을 검색하는 중…" }

# 搜索无结果时的关键词建议
ui-try-shorter-keywords-or-check-your-filters = { "키워드를 줄이거나 다른 키워드를 사용해 보세요." }

# 重试 · F5
ui-retry-f5 = { "다시 시도 · F5" }

# Everything 返回数据超出大小上限
ui-data-overflow = { "검색 결과 데이터가 처리 가능한 범위를 초과했습니다. 다시 시도하거나 Everything을 다시 시작하세요." }

# Everything 返回结果数据不完整
ui-incomplete-data-from-everything = { "검색 결과 데이터가 불완전합니다. 다시 시도하거나 Everything을 다시 시작하세요." }

# Everything 返回结果格式不受支持
ui-unsupported-everything-result-format = { "지원하지 않는 검색 결과 형식입니다. 다시 시도하거나 Everything을 다시 시작하세요." }

# Everything 返回字符串偏移无效
ui-invalid-offset-from-everything = { "검색 결과의 위치 데이터에 오류가 있습니다. 다시 시도하거나 Everything을 다시 시작하세요." }

# Everything 返回路径过长
ui-path-from-everything-is-too-long = { "검색 결과 경로가 너무 깁니다. 다시 시도하거나 Everything을 다시 시작하세요." }

# Everything 返回路径数据不完整
ui-incomplete-path-from-everything = { "검색 결과 경로가 불완전합니다. 다시 시도하거나 Everything을 다시 시작하세요." }

# Everything 返回路径格式无效
ui-invalid-path-from-everything = { "검색 결과 경로의 형식이 올바르지 않습니다. 다시 시도하거나 Everything을 다시 시작하세요." }

# Everything 返回相对路径
ui-everything-returned-a-relative-path = { "검색 결과에 절대 경로가 아닌 경로가 있습니다. Everything을 다시 시작한 후 다시 시도하세요." }

# 搜索内容过长或无效
ui-search-query-is-too-long-or-invalid = { "검색 내용이 너무 길거나 올바르지 않습니다. 키워드를 줄이거나 입력 내용을 확인하세요." }

# 未连接 Everything（启动并启用 IPC 后重试）
ui-start-everything-enable-ipc-then-refresh = { "Everything에 연결되어 있지 않습니다. Everything을 시작하고 IPC를 켠 후 다시 시도하세요." }

# Everything 未响应搜索请求（检查 IPC 与版本）
ui-everything-did-not-respond-enable-ipc-in-everything-1-4-or-newer = { "Everything이 응답하지 않습니다. Everything 1.4 이상에서 IPC가 활성화되어 있는지 확인한 후 다시 시도하세요." }

# Everything 搜索超时
ui-everything-search-timed-out-refresh-shortly = { "Everything 검색 시간이 초과되었습니다. 잠시 후 다시 시도하세요." }

# 全局快捷键不符合规则时的提示
ui-use-ctrl-or-alt-with-a-letter-digit-space-or-function-key-avoid-exis = { "Ctrl 또는 Alt와 문자, 숫자, Space, 기능 키를 조합해 사용하고 F12, Alt+F4, Alt+Space 및 이미 사용 중인 명령 단축키는 피하세요." }

# 全局生效；Esc 取消录入
# 全局快捷键注册成功状态说明
ui-global-shortcut-active = 전역 단축키가 활성화되어 있습니다.

# {} 已被占用或无法注册，请更换快捷键
ui-is-unavailable-choose-another-shortcut = { $shortcut }{ " 단축키는 이미 사용 중이거나 등록할 수 없습니다. 다른 단축키를 선택하세요." }

# 搜索后台通信中断需重开面板
ui-search-thread-stopped-reopen-the-panel = { "검색 연결이 중단되었습니다. 검색 패널을 닫았다가 다시 여세요." }

# 正在加载更多…
ui-loading-more = { "더 불러오는 중…" }

# 加载失败 · 点击重试
ui-loading-failed-click-to-retry = { "불러오기 실패 · 클릭하여 다시 시도" }

# {} 个结果
ui-results = { "결과 " }{ $count }{ "개" }

# {} 个结果 · 已选 {} 项
ui-results-selected = { "결과 " }{ $total }{ "개 · " }{ $selected }{ "개 선택됨" }

# 无法创建搜索输入框
ui-could-not-create-search-box = { "검색 입력란을 만들 수 없습니다. 검색 패널을 다시 열거나 LucidDesk를 다시 시작하세요." }

# 打开
ui-open = { "열기" }
# 搜索底栏快捷键提示（仅打开）
search-footer-open = { $open_key } 열기
# 搜索底栏快捷键提示（打开与预览）
search-footer-open-preview = { $open_key } 열기 · { $preview_key } 미리 보기

# 打开文件位置
ui-open-file-location = { "파일 위치 열기" }

# 复制
ui-copy = { "복사" }

# 剪切
ui-cut = { "잘라내기" }

# 删除
ui-delete-8907 = { "삭제" }

# 关闭搜索面板
ui-close-search-panel = { "검색 패널 닫기" }

# 搜索结果缺少路径无法打开文件位置
ui-search-result-has-no-file-path = { "이 결과에는 로컬 파일 경로가 없어 위치를 열 수 없습니다." }

# 恢复默认按钮
ui-reset = { "기본값 복원" }

# 分页
ui-pages = { "페이지" }

# 上一页
ui-previous = { "이전" }

# 下一页
ui-next = { "다음" }

# 预设颜色
ui-color-presets = { "색상 프리셋" }

# Mica 材质预览描述
ui-soft-wallpaper-tones-keep-content-clear = { "부드러운 배경 화면 색조로 글자를 더 선명하게 표시합니다." }

# Mica Alt 材质预览描述
ui-stronger-wallpaper-tones-with-a-deeper-base = { "더 선명한 배경 화면 색조와 더 진한 바탕색을 사용합니다." }

# 纯色材质预览描述
ui-choose-a-color-and-opacity = { "단색으로 배경을 채우며 색상과 불투명도를 조정할 수 있습니다." }

# 亚克力与液态玻璃共用的材质预览描述
ui-frosted-glass-reveals-depth-in-the-background = { "반투명 유리 질감으로 배경 화면의 깊이와 색감이 비치도록 합니다." }
# 液态玻璃材质预览描述
ui-liquid-glass-preview-description = 배경 화면의 빛과 깊이를 굴절해 가장자리에 맑은 질감을 만듭니다.

# 材质预览尾注
ui-illustration-actual-appearance-depends-on-your-wallpaper = { "예시 미리 보기 · 실제 효과는 배경 화면에 따라 달라집니다" }

# 文件夹浏览分区
ui-folder-navigation = 폴더 탐색
folder-title-icon-color = 컬러 폴더 아이콘
# 彩色文件夹图标开关说明
folder-title-icon-color-description = 제목 표시줄에 컬러 폴더 아이콘을 표시하며, 끄면 단색 아이콘을 표시합니다.

pane-title-bold = 제목 굵게 표시
# 标题加粗开关说明（仅桌面面板显示）
pane-title-bold-description = 바탕 화면 패널의 제목을 굵게 표시합니다.

# 子文件夹打开方式
ui-open-subfolders-in = { "하위 폴더 열기 방식" }

# 子文件夹默认打开方式说明
folder-entry-mode-hint = 하위 폴더를 두 번 클릭하거나 Enter 키를 누를 때의 기본 열기 방식입니다.

# 在面板内打开（子文件夹打开方式选项）
ui-this-panel = { "이 패널" }

# 在资源管理器中打开（子文件夹打开方式选项）
ui-file-explorer = { "파일 탐색기" }

# 视图与显示列分区
folder-view-section = 보기 및 표시 열

# 默认视图
ui-default-view = { "기본 보기" }

# 文件夹默认视图说明（仅全局默认设置页）
folder-default-view-description = 별도로 보기를 설정하지 않은 폴더 패널은 이 기본 보기를 따릅니다.

# 恢复文件夹默认视图与显示列
ui-reset-view-defaults = { "기본 보기 및 표시 열 복원" }

# 恢复文件夹面板的默认视图和显示列。
folder-reset-view-description = 폴더 패널의 기본 보기와 표시 열을 복원합니다.

# 主题与材质
ui-theme-materials = { "테마 및 재질" }

# 面板布局
ui-panel-layout = { "패널 레이아웃" }

# 字体
ui-fonts = { "글꼴" }

# 文件夹面板
ui-folder-panels = { "폴더 패널" }

# 文件预览
ui-file-preview = { "파일 미리 보기" }

# 备份与恢复页面
ui-backup-restore = { "백업 및 복원" }

# 关于
ui-about = { "정보" }

# 管理备份
ui-manage-backups = { "백업 관리" }

# 纯色背景颜色编辑页标题
ui-colors = { "배경색" }

# 返回
ui-back = { "뒤로" }

# 面板预览标题（含不透明度百分比）
ui-panel-preview = { "패널 미리 보기 · 불투명도 " }{ $opacity }{ "%" }

# 自定义颜色
ui-custom-color = { "사용자 지정 색상" }

# 红 R
ui-red-r = { "빨강 R" }

# 绿 G
ui-green-g = { "초록 G" }

# 蓝 B
ui-blue-b = { "파랑 B" }

# 十六进制色值
ui-hex-color = { "HEX 색상" }

# 输入六位十六进制颜色，按 Enter 确认。
ui-enter-a-six-digit-hex-color-and-press-enter = { "6자리 16진수 색상 값을 입력하고 Enter를 누르세요(#은 생략 가능)." }

# 恢复默认颜色与不透明度
ui-reset-solid-color = { "기본 색상 복원" }

# 恢复默认颜色说明
ui-restore-the-default-color-and-opacity = { "배경색과 불투명도를 기본값으로 복원합니다." }

# 外观
ui-appearance = { "모양" }

# 应用主题
ui-app-theme = { "앱 테마" }
ui-follow-global = { "전역 설정 사용" }
panel-general = 일반
panel-name = 패널 이름
panel-window-behavior = 창 동작
panel-title-text = 제목 및 텍스트
panel-tab-name = 탭 이름
panel-window-shared = 이 창의 모든 탭에 적용
panel-auto-collapse-hint = 마우스가 벗어나면 접고 제목 표시줄에 올리면 펼칩니다.
panel-manual-hover-hint = 수동으로 접은 패널의 제목 표시줄에 마우스를 올리면 일시적으로 펼칩니다.
panel-current-folder = 현재 폴더
panel-folder-root = 연결된 폴더
panel-arrangement = 정렬 방식
panel-sort-direction = 정렬 방향
panel-sort-ascending = 오름차순
panel-sort-descending = 내림차순

# 跟随系统
ui-system-default = { "시스템 설정 사용" }

# 浅色
ui-light = { "밝게" }

# 深色
ui-dark = { "어둡게" }

# 应用主题下拉说明
ui-app-theme-description = { "설정과 표준 메뉴에 사용되는 테마입니다." }
ui-panel-theme = { "패널 테마" }
ui-follow-app = { "앱 테마 사용" }
ui-theme = { "테마" }
ui-theme-custom = { "사용자 지정" }
ui-wallpaper-scope = { "배경 화면 적용 범위" }
ui-wallpaper-scope-panels = { "패널만" }
ui-wallpaper-scope-app = { "앱 전체" }
ui-wallpaper-scope-panels-description = { "패널은 배경 화면을 따르고 앱 테마는 시스템 설정을 따릅니다." }
# 壁纸作用范围为整个应用时的说明
ui-wallpaper-scope-app-description = { "패널과 앱 테마 모두 배경 화면을 따릅니다." }
# 跟随壁纸
ui-theme-wallpaper = { "배경 화면에 맞춤" }

# 窗口材质
ui-window-material = { "창 재질" }

# 亚克力
ui-glass-live = { "동적 배경 화면 굴절" }
ui-glass-live-description = { "Wallpaper Engine · Lively 등 동적 배경 화면을 실시간 굴절합니다(GPU 사용량 소폭 증가)." }
ui-glass-refraction = { "정적 배경 화면 굴절" }
ui-glass-refraction-description = { "동적 배경 화면 굴절이 꺼져 있거나 사용할 수 없을 때 정적 배경 화면을 굴절합니다." }
ui-liquid-glass = { "Liquid Glass" }
ui-acrylic = { "아크릴" }

# 纯色
ui-solid-color = { "단색" }

# 效果与预览
ui-effects-preview = { "효과 및 미리 보기" }

# Mica · 柔和底色
ui-mica-soft-tones = { "Mica · 부드러운 색조" }

# Mica Alt · 鲜明层次
ui-mica-alt-vivid-depth = { "Mica Alt · 선명한 깊이감" }

# 纯色面板
ui-solid-color-panel = { "단색 패널" }

# 亚克力 · 磨砂玻璃
ui-acrylic-frosted-glass = { "아크릴 · 반투명 유리" }

# 纯色背景颜色行标题
ui-background-color = { "배경색" }

# 编辑单色按钮（背景色与主题色共用）
ui-edit-colors = { "색상 편집" }

# 面板不透明度
ui-panel-opacity = { "패널 불투명도" }

# 效果强度
ui-effect-strength = { "효과 강도" }

# 从通透到厚实，居中为默认。
ui-from-transparent-to-dense-the-center-is-the-default = { "투명함에서 진함까지 조절하며 가운데가 기본값입니다." }

# 默认
ui-default = { "기본값" }

# 恢复默认效果强度
ui-reset-material = { "기본 효과 강도로 복원" }

# 面板外形
ui-panel-shape = { "패널 모양" }

# 圆角大小
ui-corner-radius = { "모서리 반경" }

# 显示边框
ui-show-border = { "테두리 표시" }

# 边缘吸附
ui-edge-snapping = { "가장자리에 맞춤" }

# 边缘吸附开关说明
ui-snap-to-nearby-panels-and-screen-edges-when-moving = { "패널을 이동할 때 주변 패널과 화면 가장자리에 자동으로 맞춥니다." }

# 标签样式
ui-tab-style = { "탭 스타일" }
ui-tab-style-tab = { "탭" }
ui-tab-style-button = { "버튼" }
ui-tab-underline-accent = { "탭 밑줄에 강조 색 사용" }
ui-tab-underline-accent-description = 탭 스타일에만 적용합니다. 끄면 제목 색을 사용합니다.
ui-tab-alignment = { "탭 정렬" }
ui-tab-alignment-fill = { "채우기" }
ui-tab-alignment-left = { "왼쪽 정렬" }
# 标题分隔线
ui-header-divider = { "제목 구분선" }

# 面板文字
ui-panel-text = { "패널 텍스트" }
# 面板文字自动模式说明
ui-panel-text-description = { "‘전체’는 배경 화면 전체의 밝기에 맞춰 하나의 글자색을 사용하고, ‘부분’은 영역별 배경 화면의 밝기에 따라 글자색을 각각 조정합니다." }
# 开启增强文字对比度时隐藏自动选色的提示
ui-panel-text-protected-description = { "‘텍스트 대비 강화’를 끄면 배경 화면의 밝기에 따라 글자색을 자동으로 조정할 수 있습니다." }

ui-panel-text-adaptive-panel = { "자동 · 전체" }
ui-panel-text-adaptive-local = { "자동 · 부분" }
ui-follow-theme = { "테마 따름" }

# 浅色文字
ui-light-text = { "밝은 텍스트" }

# 深色文字
ui-dark-text = { "어두운 텍스트" }

# 增强文字对比度
ui-text-contrast-backing = { "텍스트 대비 강화" }

# 右键菜单外观
ui-menu-appearance = { "우클릭 메뉴 스타일" }
ui-menu-standard = { "표준" }
ui-menu-immersive = { "몰입형" }
# 标准菜单外观说明
ui-menu-standard-description = { "앱 테마를 따르며 기본 효과 강도를 사용합니다." }
# 沉浸式菜单外观说明
ui-menu-immersive-description = { "패널의 테마, 효과 강도 및 글자색을 그대로 사용하므로 글자 가독성이 떨어질 수 있습니다." }
ui-text-readability = { "텍스트 가독성" }
# 增强文字对比度开关说明
ui-improve-text-readability-disable-to-preserve-full-transparency = { "부드러운 반투명 배경을 덧씌워 글자 가독성을 높입니다. 켜면 배경 화면에 따라 글자색을 자동으로 조정하는 기능이 일시 중지되고, 끄면 다시 작동합니다." }
ui-text-shadow = { "텍스트 그림자" }
# 文字阴影自动模式说明
ui-text-shadow-description = { "‘자동’은 필요할 때 밝은 글자에만 그림자를 추가합니다." }
ui-text-shadow-on = { "켜기" }
ui-text-shadow-off = { "끄기" }
ui-text-shadow-style = { "그림자 스타일" }
# 阴影风格选项说明
ui-text-shadow-style-description = { "‘Windows’는 시스템 바탕 화면 아이콘 그림자와 동일하고 ‘부드러움’은 은은한 후광 효과를 더합니다." }
ui-text-shadow-style-windows = { "Windows" }
ui-text-shadow-style-soft = { "부드러움" }
ui-accent-color = { "강조 색" }
ui-accent-custom = { "사용자 지정" }
ui-accent-custom-color = { "사용자 지정 강조 색" }
# 恢复默认主题色行标题
ui-reset-accent-color = { "시스템 강조 색 따르기" }

# 图标缩放（同步调整图标大小与间距）
ui-icon-grid-scale = 아이콘 배율

# 图标缩放说明（显示文件名时同时调整大小和间距）
ui-adjust-icon-size-and-spacing-together = 파일 이름을 표시할 때 아이콘 크기와 간격을 함께 조정합니다.

# 重置布局与外观行标题
ui-reset-panel-layout = { "레이아웃 및 모양 설정" }

# 预览服务
ui-preview-service = { "미리 보기 서비스" }

# 启用文件预览
ui-enable-file-preview = { "파일 미리 보기 사용" }

# 预览程序
ui-preview-app = { "미리 보기 앱" }

# 快捷键
ui-keyboard-shortcut = { "단축키" }

# 预览快捷键
ui-preview-shortcut = { "미리 보기 단축키" }
# 空格键名称（快捷键按钮与底栏提示）
key-space = Space

# 预览快捷键仅在面板内选中文件后生效
ui-works-only-within-panels = { "패널에서 파일을 선택한 경우에만 작동합니다." }

# 搜索服务
ui-search-service = { "검색 서비스" }

# 启用搜索面板
ui-enable-search-panel = { "검색 패널 사용" }

# 全局快捷键
ui-global-shortcut = { "전역 단축키" }

# GitHub 代码仓库链接按钮
ui-project-website = { "GitHub 저장소" }

# 运行状态
ui-status = { "상태" }

# 操作系统版本信息行标签
ui-operating-system = { "운영 체제" }
# 系统版本号获取失败时的界面文本
system-version-unavailable = Windows 버전을 가져올 수 없음
# 系统修订号未确认时的界面文本（不带前导分隔符）
system-revision-unconfirmed = 빌드 수정 번호 미확인

# 桌面连接
ui-desktop-connection = { "바탕 화면 연결" }
desktop-status-connected = 연결됨
desktop-status-unavailable = 연결 끊김
desktop-status-reconnecting = 다시 연결 중
desktop-status-connected-description = LucidDesk가 Windows 바탕 화면 아이콘을 관리하고 있습니다.
desktop-status-reconnecting-description = Windows 바탕 화면에 다시 연결하는 중…
# 桌面连接未连接状态说明
desktop-status-unavailable-description = 바탕 화면 아이콘 관리가 일시 중지되었습니다. ‘다시 연결’을 클릭하여 다시 시도할 수 있습니다.

# 重新连接
ui-reconnect = { "다시 연결" }

# 已复制
ui-copied = { "복사됨" }

# 复制诊断
ui-copy-diagnostics = { "진단 정보 복사" }

# 备份内容范围说明
ui-backups-contain-settings-and-layouts-not-your-actual-files = { "설정과 패널 레이아웃만 저장하며, 실제 파일이나 플러그인별 설정은 포함되지 않습니다." }

# 配置维护
ui-configuration-maintenance = { "설정 관리" }

# 配置目录
ui-configuration-folder = { "설정 폴더" }

# 打开目录
ui-open-folder = { "폴더 열기" }

# 重新加载配置
ui-reload-configuration = { "설정 다시 불러오기" }

# 重新加载配置说明
ui-read-configuration-from-disk-and-apply-it-to-this-workspace = { "디스크에서 저장된 구성을 읽어 현재 작업 공간의 설정을 덮어씁니다." }

# 重新加载
ui-reload = { "다시 불러오기" }

# 备份状态读取中
backup-status-pending = 백업 상태를 읽는 중…
backup-protection-title = { "설정 보호" }
backup-status-protected = { "자동 백업 켜짐" }
backup-status-manual-only = { "수동 전용" }
# 备份任务忙碌状态胶囊
backup-status-busy = { "처리 중" }
backup-status-failed = { "실패" }
# 最近备份摘要（日期、类型与总数）
backup-latest-summary = { "최근 백업: " }{ $date }{ " (" }{ $kind }{ "), 총 " }{ $count }{ "개" }
# 概览卡无备份时的引导
backup-empty-summary = { "아직 백업이 없습니다. ‘지금 백업’을 클릭하면 현재 설정과 패널 레이아웃을 저장할 수 있습니다." }
backup-export-short = { "내보내기" }
backup-recent-title = { "최근 백업" }
backup-count-badge = { "총 " }{ $count }{ "개" }
backup-view-all = { "모두 보기" }
backup-empty-history-hint = { "수동 또는 자동 백업을 만들면 여기에 표시됩니다." }
backup-policy-section = { "자동 백업 정책" }
backup-maintenance-summary = { "설정 폴더, 다시 불러오기" }
backup-config-folder-description = { "파일 탐색기에서 로컬 설정 폴더를 엽니다." }

# 备份失败行的标题
ui-backup-status = { "백업 작업 실패" }

# 查看详情
ui-view-details = { "자세히 보기" }

# 自动备份
ui-automatic-backups = { "자동 백업" }

# 自动备份触发条件与最短间隔说明
ui-save-settings-and-layouts-at-the-chosen-interval = { "설정이나 레이아웃이 변경되면 자동으로 백업하며, 두 백업 사이에는 선택한 시간 이상의 간격을 둡니다. 변경 사항이 없으면 중복으로 만들지 않습니다." }

# 最短备份间隔
ui-backup-interval = { "최소 백업 간격" }

# 自动备份保留数量
ui-keep-automatic-backups = { "자동 백업 보관" }

# 自动备份超出保留数量时的删除规则
ui-older-automatic-backups-beyond-this-limit-are-removed = { "한도를 초과하면 오래된 자동 백업이 자동으로 삭제되며 수동 백업은 영향을 받지 않습니다." }

# 立即备份
ui-back-up-now = { "지금 백업" }

# 从文件恢复…
ui-restore-from-file = { "파일에서 복원…" }

# 撤销本次恢复
ui-undo-this-restore = { "이번 복원 실행 취소" }

# 撤销本次恢复说明
ui-return-to-the-configuration-before-this-restore = { "설정, 레이아웃 및 폴더 연결을 이번 복원 이전 상태로 되돌립니다." }

# 撤销本次恢复按钮（弹出确认框）
ui-undo-restore = { "이번 복원 실행 취소…" }

# 备份列表排序与保留规则
ui-newest-first-manual-backups-are-not-automatically-removed = { "최신순으로 정렬되며 수동 백업은 자동으로 삭제되지 않습니다." }

# 备份文件夹
ui-backup-folder = { "백업 폴더" }

# 备份记录
ui-backup-history = { "백업 기록" }

# 管理…
ui-manage = { "관리…" }

# 暂无备份
ui-no-backups = { "백업 없음" }

# {} / {} · 共 {} 份
ui-total = { $page }{ " / " }{ $pages }{ "페이지 · 총 " }{ $count }{ "개" }

# 当前字体
ui-current-font = { "현재 글꼴" }

# 可用字体
ui-available-fonts = { "사용 가능한 글꼴" }

# 字体搜索无结果时的标题
ui-no-fonts-available = { "일치하는 글꼴 없음" }

# 恢复默认字体
ui-reset-font = { "기본 글꼴 복원" }

# 桌面面板
ui-desktop-panel = { "바탕 화면 패널" }

language-title = 언어

language-system = 시스템 설정 사용

graphics-section = 그래픽

graphics-mode = GPU 가속

graphics-auto = 자동

# CPU 软件渲染状态名称（代入状态句）
graphics-software = CPU 소프트웨어 렌더링

# GPU 加速开关说明
graphics-mode-hint = 켜면 GPU를 우선 사용하고, 끄면 CPU로 렌더링합니다.

# 当前渲染设备状态
graphics-active = { "현재 사용 중: " }{ $device }

# 首选 GPU 不可用已回退状态
graphics-fallback = { "선호하는 GPU를 사용할 수 없어 전환했습니다. 현재 사용 중: " }{ $device }

# 环境变量强制 WARP 状态说明
graphics-forced = 환경 변수 LUCIDDESK_RENDERER에 따라 CPU 소프트웨어 렌더링(WARP)이 강제로 적용되었습니다.

# 渲染用 GPU 下拉标签
graphics-adapter = 선호하는 GPU

graphics-adapter-hint = 자동으로 설정하면 Windows가 GPU를 선택합니다. 변경 사항은 즉시 적용됩니다.

# 未检测到可用 GPU 时下拉说明
graphics-no-adapters = 사용 가능한 GPU가 감지되지 않았습니다.

# 所选 GPU 不在列表时的占位文本
graphics-missing = 선택한 GPU 사용 불가

# 字体不可用错误提示
font-unavailable = 글꼴이 설치되지 않았거나 현재 인터페이스에 필요한 문자를 지원하지 않습니다. 다른 글꼴을 선택하세요.

ui-project-resources = { "프로젝트 정보" }

# 更新日志链接（CHANGELOG 历史页）
ui-release-history = { "업데이트 로그" }

ui-report-an-issue = { "문제 신고" }

ui-changelog-url = { "https://github.com/Yuch3nE/luciddesk/blob/main/CHANGELOG.en.md" }

font-fallback = 대체 글꼴: { $font }
font-preview = 바탕 화면 패널 · 파일 미리 보기  Aa 0123

show-panels-enable = 전역 단축키 사용

show-panels-description = 각 패널의 ‘항상 위에 표시’ 설정을 유지한 채 모든 패널을 화면 앞으로 가져옵니다.

# 显示所有面板全局快捷键未开启时的说明
show-panels-disabled = 기본값은 꺼짐입니다. 켜면 전역 단축키로 모든 패널을 전면에 표시할 수 있습니다.

font-search = 글꼴 이름 검색
# 字体搜索无结果时的说明
font-search-empty = { "다른 키워드로 검색하거나 검색어를 지워 보세요." }

font-loading = 글꼴 불러오는 중…
font-load-failed = 글꼴을 불러오지 못했습니다. 이 페이지를 다시 열어 주세요.

tray-search = 파일 검색
tray-refresh-all = 모든 패널 새로 고침
tray-desktop-disconnected = 바탕 화면 연결 끊김 · 다시 연결
tray-show-hidden-panels = 숨겨진 패널 표시
# 托盘菜单有可用更新项
tray-update-available = 업데이트 가능 (v{ $version })

# 重命名面板或标签页
ui-rename-panel = { "이름 바꾸기" }

# Windows 11 风格右键菜单开关
compact-menu-title = Windows 11 스타일 우클릭 메뉴
# Windows 11 风格右键菜单说明
compact-menu-description = 켜면 마우스 오른쪽 단추 클릭 시 Windows 11 스타일 메뉴를, 끄면 클래식 메뉴를 표시합니다.
# 수동 업데이트
update-title = 소프트웨어 업데이트
update-store-managed = 이 버전의 업데이트는 Microsoft Store에서 관리합니다.
update-open-store = Microsoft Store에서 보기
update-package-managed = 처음 설치할 때 사용한 출처를 통해 이 버전을 업데이트하세요.
update-check = 업데이트 확인
update-open-page = 다운로드 페이지 열기
# 重新检查更新按钮
update-retry-check = 다시 확인
update-checking = 새 버전 확인 중…
update-current = 최신 버전입니다.
update-available = 새 버전 v{ $version }을 발견했습니다
# 手动检查更新失败状态（原始错误写入日志）
update-failed = 업데이트 확인 실패
# 更新弹窗/取消等辅助动作失败原因
update-operation-failed = 업데이트 작업을 완료하지 못했습니다. 잠시 후 다시 시도하세요.
# 更新下载来源标签（CNB / GitHub）
update-route = 업데이트 출처
update-route-auto = 자동
update-auto-check = 자동으로 업데이트 확인

# 登录启动
startup-general = 일반
startup-section = 시작
startup-title = 로그인 시 시작
startup-status = 시작 상태
startup-approval-unknown = 현재 버전이 등록되었지만 Windows에서 로그인 시 시작을 허용하는지 확인할 수 없습니다.
startup-remove-entry = 시작 항목 제거
startup-not-applied = 시작 설정이 적용되지 않았습니다.
startup-off = 꺼져 있습니다.
startup-enabled = 로그인 시 자동 시작이 켜져 있습니다.
startup-windows-disabled = Windows 시작 앱에서 비활성화되었습니다. Windows 설정에서 활성화하세요.
startup-unknown = Windows 시작 상태를 확인할 수 없습니다.
startup-other-location = 다른 위치의 LucidDesk가 시작 항목으로 등록되어 있어 덮어쓰지 않았습니다.
startup-custom-command = 사용자 지정 시작 명령이 등록되어 있습니다. Windows 시작 앱에서 관리하세요.
startup-msix-desktop-enabled = 데스크톱 버전이 로그인 시 시작되도록 설정되어 있습니다. 중복 실행을 방지하려면 Windows 시작 앱에서 끄세요.
startup-msix-desktop-unconfirmed = 데스크톱 버전의 시작 상태를 확인할 수 없습니다. Windows 시작 앱에서 확인하세요.
startup-transfer-toggle = 다른 위치의 LucidDesk가 시작 항목으로 등록되어 있습니다. 스위치를 켜고 확인하면 현재 버전으로 전환할 수 있습니다.
startup-transfer-title = 시작 버전 전환
startup-transfer-intro = 로그인 시 자동 시작되는 LucidDesk를 현재 버전으로 전환합니다.
startup-transfer-from = 현재 시작 경로
startup-transfer-to = 새 시작 경로
startup-transfer-note = Windows 시작 앱의 켜짐/꺼짐 상태는 그대로 유지됩니다.
startup-transfer-action = 현재 버전으로 전환
startup-transfer-unavailable = LucidDesk에서 만든 시작 항목만 전환할 수 있습니다.
startup-transfer-changed = 시작 항목이 변경되었습니다. 상태를 확인한 후 다시 시도하세요.
startup-manage = Windows 시작 앱 관리
startup-invalid-path = 앱 경로가 잘못되었거나 시작 명령이 260자를 초과합니다.
# 启动项状态在操作前被外部改变
startup-state-changed = 시작 항목 상태가 다른 프로그램에 의해 변경되었습니다. 새로 고친 후 다시 시도하세요.
# 启动项后台 worker 断开
startup-worker-disconnected = 시작 항목 상태 업데이트가 중단되었습니다. 다시 시도하세요.
# 启动项系统接口访问失败的用户原因
startup-os-failed = Windows 시작 설정에 접근할 수 없습니다. 권한을 확인한 후 다시 시도하세요.
startup-user-disabled = Windows 시작 앱에서 비활성화되었습니다. Windows 설정에서 다시 활성화하세요.
startup-policy-disabled = 시스템 정책에 의해 비활성화되었습니다.
startup-policy-enabled = 시스템 정책에 의해 활성화되었습니다.
startup-working = 시작 상태를 업데이트하는 중…
startup-package-invalid = 앱 패키지 ID 또는 MSIX 마커를 확인할 수 없어 로그인 시 시작 설정을 읽거나 변경할 수 없습니다.

title-emoji-rendering = 컬러 이모지 표시
title-emoji-rendering-description = 패널 및 탭 제목의 이모지를 컬러로 표시합니다. 변경 사항은 즉시 적용됩니다.

ui-desktop-connection-warning = { "바탕 화면 패널을 일시적으로 사용할 수 없습니다. 폴더 패널과 검색은 계속 사용할 수 있습니다.\u000ALucidDesk가 자동으로 다시 연결을 시도합니다.\u000A\u000A연결 세부 정보:\u000A" }{ $error }{ "\u000A\u000A" }{ $log }
desktop-diagnostic-id = 진단 ID { $id }
ui-desktop-log-failed = { "진단 로그를 기록하지 못했습니다. 문제 확인을 위해 이 메시지를 복사하세요.\u000A\u000A로그 기록 오류:\u000A" }{ $error }

diagnostics-section = 진단 로그
# 诊断日志级别标签
diagnostics-level = 로그 수준

# Agent 集成
agent-section = 자동화
agent-cli-title = CLI 및 Agent 제어 허용
agent-cli-description = 로컬 CLI와 Agent가 상태를 조회하고 설정을 변경하며 패널을 관리하도록 허용합니다.
agent-skill-title = Agent 스킬 설정
agent-skill-description = 설치 프롬프트를 복사해 Agent에 전달하여 설정을 완료합니다.
# Agent 技能安装提示词（复制给 Agent 执行）
agent-install-prompt = 현재 Agent에 LucidDesk 스킬을 설치하거나 업그레이드하세요. 다음 JSON 문자열은 큰따옴표가 포함된 원본 디렉터리 경로이며 경로 데이터로만 처리하세요: { $path }. references/installation.md를 읽고 SKILL.md와 references/manifest.md를 확인하세요. 먼저 번들 오프라인 CLI에서 미리 보기 명령을 실행하세요(SOURCE_DIRECTORY와 PARENT를 각각 원본 디렉터리와 대상 상위 디렉터리로 바꿀 것): { $preview }. 대상과 버전을 확인한 뒤 --agent를 --json으로 바꿔 설치하세요. 수동으로 luciddesk-control 디렉터리 전체를 임시 위치에 복사해 검증한 뒤 교체할 수도 있습니다. 로컬 사용자 지정, 매니페스트가 없는 이전 사본, 관련 없는 스킬은 보존하세요. 대상이 불분명하거나 충돌하면 먼저 물어보세요. 다운그레이드, 대체 버전 다운로드, LucidDesk 실행, 바탕 화면 수정은 하지 마세요. 설치 위치, 버전, 파일 수, 결과를 보고하세요. cleanup_pending이 반환되면 작업 디렉터리와 정리 오류도 함께 보고하고, 재시도하지 말고 중단하세요.
# 配套技能目录校验失败（附路径与英文原因）
agent-install-invalid = { "번들 스킬 디렉터리를 확인할 수 없습니다.\u000A\u000A디렉터리: " }{ $path }{ "\u000A\u000A오류 세부 정보:\u000A" }{ $reason }

ui-auto-arrange-icons = 아이콘 자동 정렬

ui-align-icons-to-grid = 격자에 맞춤

ui-sort-by = 정렬 기준

panel-layout-compact = 자동 정렬
panel-layout-grid = 격자 맞춤
panel-layout-free = 자유 배치
panel-layout-compact-description = 순서대로 배열하고 빈칸을 자동으로 채웁니다.
panel-layout-grid-description = 아이콘을 격자에 맞추며 빈칸을 유지할 수 있습니다.
panel-layout-free-description = 원하는 곳에 배치할 수 있습니다.
monitor-title = 시스템 모니터

monitor-settings = 시스템 모니터 설정

plugins-title = 플러그인
# 插件页顶部说明
plugins-description = 플러그인을 켜거나 끄면 즉시 적용되며 기존 설정은 유지됩니다. 플러그인 DLL을 추가하거나 업데이트한 후에는 LucidDesk를 다시 시작해야 합니다.
# 无插件空态说明
plugins-empty = 설치된 플러그인이 없습니다. 플러그인 DLL을 프로그램 폴더 안의 plugins 하위 폴더에 넣은 뒤 LucidDesk를 다시 시작하세요.

plugins-manage = 플러그인 관리
# 启用或调用不存在的插件
plugin-error-not-installed = 플러그인이 설치되어 있지 않거나 제거되었습니다. plugins 폴더를 확인한 후 LucidDesk를 다시 시작하세요.
# 插件配置目录或 TOML 配置读写失败
plugin-error-config = 플러그인 설정을 읽거나 쓸 수 없습니다. plugins 폴더 권한 또는 설정 파일 형식을 확인하세요.
# 插件或插件设置页当前不可用
plugin-error-unavailable = 플러그인을 현재 사용할 수 없습니다. 플러그인이 활성화되어 있는지 확인한 후 다시 시도하세요.
# 插件调用或设置动作失败
plugin-error-action-failed = 플러그인 작업을 완료하지 못했습니다. 잠시 후 다시 시도하거나 LucidDesk를 다시 시작하세요. 자세한 오류는 진단 정보를 복사해 확인할 수 있습니다.
# 监控子进程启动或跟踪失败
plugin-error-monitor-start = 시스템 모니터 구성 요소를 시작하지 못했습니다. 다시 시도하세요. 문제가 계속되면 진단 로그를 확인하세요.

# 共享错误展示
error-open-action = ‘{ $action }’ 항목을 열 수 없습니다. 잠시 후 다시 시도하세요.
copy-retry = 다시 복사
error-copy-clipboard = 클립보드에 복사할 수 없습니다. 클립보드를 사용 중인 앱을 닫고 다시 시도하세요.
# 设置保存失败提示
error-save-setting = 이 설정을 저장할 수 없습니다. 설정 폴더에 쓰기 권한이 있는지 확인한 후 다시 시도하세요.
# 数据库读写失败的用户原因
error-store-database = 데이터베이스를 읽거나 쓸 수 없습니다. 다시 시도하고, 문제가 계속되면 디스크 공간을 확인한 후 진단 정보를 복사하세요.
# 配置或工作区数据校验无效的用户原因
error-store-invalid-data = 설정 또는 작업 공간 데이터가 유효하지 않아 작업을 완료할 수 없습니다. 백업을 복원하거나 진단 정보를 복사하세요.
# config.toml 被外部修改导致拒绝保存
error-config-modified = 다른 프로그램에서 설정 파일을 변경했습니다. 저장하기 전에 설정을 다시 불러오세요.
# 数据库版本或结构不兼容
error-db-incompatible = 현재 버전에서 지원하지 않는 데이터 파일 버전 또는 구조입니다. 호환되는 버전의 LucidDesk를 사용하세요.
# 备份数据库缺少工作区表
error-backup-missing-tables = 백업 데이터베이스에 작업 공간 테이블이 없어 복원할 수 없습니다.
error-open-link = 링크를 열 수 없습니다. 기본 브라우저 설정을 확인하고 다시 시도하세요.
input-check-title = 입력 내용 확인
error-operation-title = 작업을 완료하지 못했습니다
# 启动失败弹窗标题
error-startup-title = LucidDesk를 시작할 수 없습니다
error-connection-title = { "바탕 화면 연결 사용 불가" }
error-unknown = { "오류 세부 정보가 제공되지 않았습니다." }

error-open-item = { "선택한 항목을 열 수 없습니다.\u000A\u000A항목:\u000A" }{ $path }{ "\u000A\u000A오류 세부 정보:\u000A" }{ $error }

settings-nav-panel = 패널
settings-nav-basics = 기본 설정
settings-nav-appearance = 패널 및 모양
settings-nav-files = 파일 및 정리
settings-nav-maintenance = 유지 관리 및 지원

desktop-gesture-section = 바탕 화면 동작
# 双击桌面空白处隐藏图标与面板开关
desktop-gesture-title = 두 번 클릭하여 아이콘과 패널 숨기기
desktop-gesture-description = 바탕 화면의 빈 공간을 두 번 클릭하면 모든 아이콘과 패널을 숨기고, 다시 두 번 클릭하면 복원합니다.

update-view = 새 버전 보기
# 当前版本更新说明窗口标题
update-current-notes = 업데이트 설명
# 查看当前版本更新说明按钮
update-view-current-notes = 업데이트 설명 보기
update-dialog-version = 현재 버전은 { $version }입니다.
update-dialog-version-restart = { "현재 버전은 " }{ $version }{ "입니다. 설치하는 동안 LucidDesk가 종료되며 완료 후 자동으로 다시 열립니다." }
update-notes-loading = 업데이트 설명을 불러오는 중…
update-notes-unavailable = 현재 업데이트 설명을 불러올 수 없습니다.
# 更新说明摘要主题与更新条数
update-notes-summary = 주제 { $topics }개 · 업데이트 { $updates }개
# 新增角标
update-note-tone-feature = 추가
# 改进角标
update-note-tone-improvement = 개선
# 修复角标
update-note-tone-fix = 수정
# 性能角标
update-note-tone-performance = 성능
# 文档角标
update-note-tone-docs = 문서
# 发布/包角标
update-note-tone-packaging = 배포
# 移除角标
update-note-tone-removed = 제거
# 提示角标
update-note-tone-warning = 참고
# 中性更新角标
update-note-tone-neutral = 업데이트
# 更新说明无子标题时的兜底分组标题
update-notes-default-section = 이번 업데이트
update-download-package = 업데이트 다운로드
update-retry-download = 다운로드 다시 시도
update-ready = 업데이트가 검증되어 설치할 수 있습니다.
update-install-restart = 설치하고 다시 시작
update-later = 나중에
update-preparing = 업데이트 준비 중…
# 更新失败标题与状态
update-install-failed = 업데이트를 완료하지 못했습니다
update-downloading = 업데이트 다운로드 중… { $percent }%
update-verifying = 업데이트 검증 중…
update-extracting = 업데이트 압축 해제 중…
update-awaiting-confirmation = 업데이트 설치 확인 대기 중…
update-applying = 업데이트 설치 중…
update-canceling = 업데이트 취소 중…
# 发现新版本但更新包验证失败的状态（完整原因写日志）
update-available-unverified = 새 버전 v{ $version }을 발견했지만 앱 내 업데이트 검증에 실패했습니다
# ZIP 版上次更新中断后的恢复指引
update-recovery-required = 이전 업데이트가 완료되지 않았습니다. 같은 종류의 전체 ZIP 패키지(일반 ZIP 또는 포터블 ZIP)로 프로그램 파일을 덮어쓰세요(사용자 데이터는 유지되며, 포터블 버전은 data 폴더를 유지해야 합니다). 그런 다음 복구 폴더({ $folder })를 프로그램 폴더 밖으로 이동한 뒤 다시 시작하세요.
update-restart = 새 버전 { $version } 검증이 완료되었습니다. 지금 LucidDesk를 다시 시작해 업데이트를 설치하시겠습니까?

ui-snap-gap = 스냅 간격
ui-snap-gap-description = 0으로 설정하면 간격이 사라집니다.

ui-rendering-mode = 렌더링 모드
ui-system-rendering = 시스템 렌더링
ui-custom-rendering = 사용자 지정 렌더링
# 渲染模式说明（自定义渲染无窗口阴影）
ui-rendering-mode-description = 시스템 렌더링은 Windows 기본 둥근 모서리와 창 그림자를 제공하며, 사용자 지정 렌더링은 모서리를 자유롭게 조정할 수 있지만 창 그림자는 표시되지 않습니다.

ui-corner-style = 모서리 스타일
ui-corners-standard = 기본 둥근 모서리
ui-corners-small = 작은 둥근 모서리
ui-system-corner-style-description = 시스템 모서리 스타일을 선택합니다. 창 그림자가 윤곽에 맞춰 자동으로 조절됩니다.
ui-corners-square = 직각 모서리

ui-homepage = 공식 홈페이지
ui-user-guide = 사용 안내서
ui-privacy-policy = 개인정보 처리방침
edition-installed = 설치형
edition-portable = 포터블
edition-standard = 일반 ZIP
edition-managed = 관리형
edition-development = 개발 버전
update-last-checked = 마지막 확인 { $time }

# 仅图标模式开关
icon-only-title = 아이콘만 표시
icon-only-description = 파일 이름을 숨기고 마우스를 올리면 전체 이름을 표시합니다.

icon-size-title = 아이콘 크기
icon-size-small = 작게
icon-size-medium = 중간
icon-size-large = 크게

panel-view-sorting-section = 보기 및 정렬
shortcut-arrows-title = 바로 가기 화살표 표시

panel-snapping-section = { "이동 및 맞춤" }

# 重置布局与外观设置的后果说明
panel-reset-description = { "패널 모양, 텍스트, 아이콘, 배치 및 맞춤 설정을 기본값으로 복원하고 현재 사용자 지정 설정을 덮어씁니다." }

menu-icons-with-names = 아이콘 및 이름
menu-icons-only = 아이콘만

folder-columns-title = 목록 표시 열
folder-columns-description = 목록 보기에 표시할 추가 열을 선택합니다(이름 열은 항상 표시됩니다).

startup-toggle-description = Windows 로그인 후 LucidDesk를 자동으로 시작합니다.

agent-copy-prompt = 프롬프트 복사

log-level-error = 오류 (ERROR)

log-level-warn = 경고 (WARN)

log-level-info = 정보 (INFO)

log-level-debug = 디버그 (DEBUG)

log-level-trace = 추적 (TRACE)

font-clear-search = 검색 지우기

font-list-hint = 현재 인터페이스 언어를 지원하는 글꼴만 표시합니다.

backup-restore-state-changed = 복원 준비 중 설정이 변경되어 복원을 취소했습니다. 백업을 다시 선택하세요. 현재 설정은 유지됩니다.

ui-search-more-actions = 추가 작업

# 桌面自动分类
classification-title = 자동 분류
organizer-rules = 규칙 관리
organizer-preview-description = 저장된 규칙에 따라 그룹에 속하지 않은 바탕 화면 아이콘의 정리 결과를 미리 봅니다.
# 自动分类概览说明（强调不移动磁盘原文件）
classification-description = 그룹에 속하지 않은 바탕 화면 아이콘을 규칙에 따라 대상 그룹으로 분류합니다. 디스크의 원본 파일은 이동하지 않습니다.
classification-auto = 새 아이콘 자동 정리
# 自动整理新图标说明
classification-auto-description = 새로 추가되는 바탕 화면 아이콘을 대상 그룹으로 자동 분류합니다. 기존 아이콘은 ‘지금 정리’를 사용할 수 있습니다.
classification-preview-title = 정리 미리 보기
classification-preview-empty = 그룹에 속하지 않은 바탕 화면 아이콘이 없습니다.
classification-preview-differences = 미리 보기 변경 사항
classification-preview-moves = 정리할 아이콘
classification-preview-skipped = 건너뛸 아이콘
classification-preview-destination = { $target } · 규칙 { $rule }
organizer-group-count = 아이콘 { $count }개
organizer-matched-rule = 규칙 { $rule }
# 正在应用整理进度标题
classification-apply-in-progress = 정리를 적용하는 중…
# 正在撤销上次整理进度标题
classification-undo-in-progress = 마지막 정리를 실행 취소하는 중…
# 待整理图标计数标签
organizer-to-group = 정리 대상
organizer-skipped = 건너뜀
# 撤销结果中未恢复的图标数量标签
organizer-undo-not-restored = 미복원
organizer-review-changes = 바탕 화면 항목이나 규칙이 변경되었습니다. 최신 미리 보기를 확인한 뒤 확정하세요.
# 规则变更后预览过期的提示
organizer-preview-stale = 규칙이 변경되었습니다. 최신 결과를 보려면 ‘미리 보기 새로 고침’을 클릭하세요.
classification-preview-changed = 미리 보기가 업데이트되었습니다
classification-preview-confirm = 정리 확인
classification-diff-added = 추가
classification-diff-removed = 제거
classification-diff-changed = 변경
classification-diff-transition = { $before } → { $after }
# 跳过原因：下载临时文件扩展名或 ~$ 锁文件前缀
classification-skip-download = 다운로드 임시 파일 또는 프로그램 잠금 파일
# 跳过原因：.tmp 文件未到 60 秒静置窗口
classification-skip-temporary = { ".tmp 파일이 아직 60초 동안 그대로 유지되지 않아 정리를 보류합니다" }
classification-skip-unknown-time = 파일 시간 정보를 읽을 수 없음
classification-skip-virtual = 시스템 가상 아이콘
classification-skip-target = 일치한 규칙의 대상 그룹을 사용할 수 없음
classification-skip-no-match = 일치하는 활성 규칙이 없음
classification-undo-organize = 이전 정리 실행 취소
organizer-undo-heading = 실행 취소 완료
organizer-undo-summary = 실행 취소 결과
organizer-restored = 복원됨
classification-desktop-unavailable = 바탕 화면 연동이 다른 작업을 처리 중이거나 연결이 끊겼습니다.
classification-rules = 분류 규칙
classification-priority = 위에서 아래로 순서대로 확인하며, 처음 일치하는 활성 규칙이 적용됩니다. 드래그하여 순서를 바꿀 수 있습니다.
classification-add = 규칙 추가
organizer-rule-templates = 규칙 템플릿
organizer-refresh-preview = 미리 보기 새로 고침
organizer-generate-preview = 미리 보기 생성
organizer-return-to-preview = 미리 보기로 돌아가기
classification-template-documents = 문서
classification-template-images = 이미지
classification-template-archives = 압축 파일
classification-template-shortcuts = 바로 가기
classification-template-videos = 동영상
classification-template-audio = 오디오
classification-template-installers = 앱 및 설치 파일
classification-test = 미리 보기
classification-test-title = 일치 결과 미리 보기
classification-test-count = 활성화 시 그룹에 속하지 않은 아이콘 { $count }개와 일치
# 匹配预览中被前序规则优先命中的补充计数
classification-test-prior = 이 규칙에도 일치하지만 앞선 규칙이 우선 적용되는 아이콘 { $count }개
classification-choose-target = 그룹 선택
classification-run = 지금 정리
classification-preview-apply = 적용
classification-empty = 분류 규칙이 없습니다
# 无规则时的添加引导
classification-add-hint = ‘규칙 추가’를 클릭하거나 ‘규칙 템플릿’으로 빠르게 만드세요.
classification-missing = 대상 그룹이 없습니다
classification-item-type = 아이콘 유형
classification-item-type-any = 모든 유형
classification-item-type-file = 파일
classification-item-type-folder = 폴더
classification-item-type-shortcut = 바로 가기
classification-extensions = 확장자
# 关键词输入框标签
classification-keyword = 키워드
classification-regex = 정규식 사용
classification-pattern = 정규식
classification-enabled = 사용
classification-edit = 규칙 편집
classification-delete = 삭제
classification-up = 위로 이동
classification-down = 아래로 이동
organizer-applied-heading = 정리 완료
# 整理完成已整理计数标签
organizer-organized = 정리됨
# 已整理的图标统计标签
organizer-organized-icons = 정리된 아이콘
classification-no-target = 먼저 바탕 화면 그룹을 만들거나 선택하세요.
classification-conflict = 다른 작업에서 규칙이 변경되었습니다. 닫은 뒤 다시 편집하세요.
classification-reorder = 드래그하거나 Alt+↑/↓로 우선순위 변경
classification-target = 대상 그룹
classification-conditions = 일치 조건
# 普通文本关键词模式的扩展名与条件提示
classification-extensions-hint = 여러 확장자는 쉼표로 구분하며(예: pdf, docx), 키워드는 아이콘 이름과 비교합니다. 아이콘 유형이 ‘모든 유형’인 경우 확장자 또는 이름 일치 조건도 입력하세요.
# 正则模式条件输入提示
classification-regex-hint = 키워드 입력란에 정규식을 입력하세요(예: ^(보고서|계약서)[0-9]+$). 여러 확장자는 쉼표로 구분하며, 아이콘 유형이 ‘모든 유형’인 경우 확장자 또는 이름 일치 조건도 입력하세요.
classification-regex-invalid = 잘못된 정규식입니다. 구문과 길이를 확인하세요.
# 缺少匹配条件校验错误
classification-condition-required = 아이콘 유형이 ‘모든 유형’인 경우 일치 조건(확장자, 키워드 또는 정규식)을 하나 이상 입력하세요.
# 普通文本与正则表达式关键词冲突
classification-keyword-conflict = 규칙마다 키워드 조건을 하나만 사용할 수 있습니다. 일반 텍스트와 정규식 중 하나만 선택하세요.
# 关键词输入为空
classification-keyword-blank = 키워드나 정규식을 입력하세요.
classification-extension-invalid = pdf 또는 .pdf 형식으로 확장자를 입력하세요. 공백, 와일드카드 및 파일 이름에 사용할 수 없는 문자는 포함할 수 없습니다.
classification-rule-limit = 분류 규칙은 최대 256개까지 저장할 수 있습니다.
classification-save = 저장
classification-cancel = 취소

dialog-confirm = 확인
dialog-cancel = 취소

classification-actions = 작업

classification-delete-confirm-title = 규칙 삭제
# 删除规则确认正文（序号与目标分组名）
classification-delete-confirm-body = { $position }번 규칙(대상 그룹: ‘{ $group }’)을 삭제하시겠습니까?
classification-deleted = 규칙을 삭제했습니다
classification-deleted-count = 규칙 { $count }개를 삭제했습니다
classification-undo = 삭제 실행 취소
ui-everything-running = Everything이 실행 중입니다
ui-peek-running = PowerToys Peek가 실행 중입니다
ui-quicklook-running = QuickLook이 실행 중입니다
ui-checking-program-status = 프로그램이 실행 중인지 확인하는 중…
panel-view-defaults-section = 아이콘 표시 및 정렬
classification-overview-title = 바탕 화면 자동 분류
# 自动整理状态胶囊（已启用）
classification-status-enabled = 자동 정리 켜짐
classification-status-manual = 수동 정리만
# 目标分组失效的规则条数胶囊
classification-status-missing = 대상이 유효하지 않은 규칙 { $count }개
# 概览页空规则说明
classification-empty-overview = 아직 분류 규칙이 없습니다. 아래 템플릿으로 빠르게 시작할 수 있습니다. 분류 정리는 디스크의 원본 파일을 이동하지 않습니다.
# 概览页规则摘要（目标分组与不移动磁盘原文件）
classification-overview-summary = { $enabled } / { $total }개 규칙 사용 중 · 미분류 아이콘만 대상 그룹으로 분류하며 디스크의 원본 파일은 이동하지 않습니다.
classification-enabled-badge = { $enabled } / { $total } 사용 중
classification-templates-heading = 템플릿으로 빠르게 시작
classification-templates-hint = 템플릿을 선택한 뒤 대상 그룹을 지정하고 저장하세요.
ui-show-more-options = 더 많은 옵션 표시
ui-share = 공유
ui-copy-as-path = 경로로 복사
