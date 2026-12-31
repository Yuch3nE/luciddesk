# 运行时托盘

托盘为 LucidDesk 提供显示面板、搜索、刷新和设置等常用入口。它与面板共用 UI 线程，通过 Win32 `Shell_NotifyIconW` 注册通知区域图标，使用版本 4 回调。系统可以把图标放入通知区域的折叠菜单，程序不修改用户的任务栏设置。

## 实现入口

| 文件 | 职责 |
| --- | --- |
| `app/src/tray.rs` | 图标注册、隐藏窗口、回调分派、菜单条目与释放 |
| `app/src/pane/hybrid/mod.rs` | 创建 Tray，读取当前外观与搜索设置，执行 Action |
| `app/src/pane/menu.rs` | 共用 Composition 菜单、键盘交互与工作区定位 |
| `app/src/app_icon.rs` | 从程序资源加载图标并管理 HICON 所有权 |

托盘自身不保存工作区或实现刷新逻辑。新增菜单项时，需要同时维护条目 ID、ID 到 Action 的映射、应用侧处理和菜单测试。

## 操作与可见条件

左键或键盘激活执行 `Action::Show`，调用现有的显示面板入口，沿用面板层级设置，不修改置顶偏好。右键菜单按以下顺序组织：

下表按 `app/src/tray.rs` 中 `menu_entries` 的实际构建顺序排列（中文标签对应 `app/locales/zh-CN.ftl` 当前值），行为对应 `app/src/pane/hybrid/mod.rs` 中托盘 `match action` 分支：

| 菜单项 | 显示条件 | 行为 |
| --- | --- | --- |
| `桌面未连接 · 重新连接`（`tray-desktop-disconnected`） | 仅 `desktop_disconnected`（`s.session.is_none()`，桌面会话未连接）时显示 | `Action::ReconnectDesktop`：发送 `Event::RetryDesktop` 重连桌面会话；该项之后紧跟一条分隔线（仅该项显示时存在） |
| `显示所有面板`（`ui-show-panels`） | 始终显示 | `Action::Show`：调用 `quick_reveal::show_all(&state)`。当 `panels_hidden`（`desktop_toggle::hidden()`）为真时标签变为 `恢复显示所有面板`（`tray-show-hidden-panels`）；启用显示面板快捷键时右侧显示快捷键（去掉 ` + ` 中的空格） |
| `搜索文件`（`tray-search`） | 仅搜索设置开启（`search_enabled`，取自 `everything_settings::configured_enabled`）时显示 | `Action::Search`：调用 `search::activate(&state)` 激活搜索 |
| `一键整理`（`classification-run`） | 始终显示 | `Action::Organize`：调用 `settings::show_organize_preview(&state, tray_hwnd)` 打开一键整理预览 |
| `刷新所有面板`（`tray-refresh-all`） | 始终显示 | `Action::Refresh`：执行 `refresh_icons` 刷新桌面图标、遍历 `s.folders` 调用 `source.refresh()` 刷新各文件夹来源、对搜索面板调用 `search::refresh` 刷新搜索，最后 `s.wake.notify()` 唤醒协调器 |
| *分隔线* | 始终存在 | 分隔新建区与上方常用操作 |
| `新建桌面面板`（`ui-new-group-panel`） | 始终显示 | `Action::New`：发送 `Event::New` 交给面板事件处理创建桌面面板 |
| `新建文件夹面板…`（`ui-new-folder-panel`） | 始终显示 | `Action::NewFolder`：发送 `Event::NewFolder` 交给现有文件夹面板流程 |
| *分隔线* | 始终存在 | 分隔设置/更新区与上方新建项 |
| `有可用更新（v…）`（`tray-update-available`） | 仅 `available_update` 有非空可用版本时显示（版本号先去掉首尾空白和前导 `v`/`V`，再由 FTL 的 `v{ $version }` 拼出 `v` 前缀） | `Action::Update`：调用 `settings::show_updates(&state, tray_hwnd)` 打开设置窗口的“关于”页（内部页面 ID 为 `5`，含更新入口） |
| `设置`（`ui-settings`） | 始终显示 | `Action::Settings`：调用 `settings::show_home(&state, Some(tray_hwnd))` 打开设置窗口的“通用”页（`GENERAL_PAGE`） |
| *分隔线* | 始终存在 | 分隔设置区与退出项 |
| `退出 LucidDesk`（`ui-exit-luciddesk`） | 始终显示 | `Action::Exit`：调用 `windows_window::quit()` 请求 UI 消息循环退出，随后执行正常清理 |

分隔线位置严格对应 `menu_entries`：除上述常规分隔线外，桌面未连接项后面紧跟一条条件分隔线；更新项位于 `新建文件夹面板…` 后的分隔线与 `设置` 之间，自身后面不另加分隔线；`设置` 与 `退出 LucidDesk` 之间固定有一条分隔线。当前菜单没有“打开配置目录”项（命令 ID 8 也未映射到 Action）。刷新操作发起已有刷新流程，不承诺菜单关闭前所有后台读取都已完成。搜索项的显示条件取自当前启用设置，不表示 Everything 服务一定可用。

## 回调与延迟执行

Shell 可在同步 Hook IPC 内重入托盘窗口，此时应用状态可能仍被借用。`CALLBACK`（`WM_APP + 80`）分支只校验并记录输入，不访问应用状态，也不直接打开菜单。

1. 从版本 4 回调的 `lParam` 高位检查图标 ID，忽略其他图标的消息。
2. 接收 `NIN_SELECT`、`NIN_KEYSELECT` 或 `WM_CONTEXTMENU`，投递内部 `DISPATCH`（`WM_APP + 81`）消息。
3. 只有投递成功且没有待处理事件时才记录事件与锚点；已有事件等待执行期间，后续受支持的回调被合并。
4. `DISPATCH` 取出待处理事件，执行显示操作，或读取当前设置并打开菜单。

这是一个待处理事件槽，不是完整输入队列，也不是只合并同类点击：待处理事件存在时，后来的另一类托盘输入同样不会追加。修改该逻辑时应保持“同步 Shell 回调不进入应用操作或嵌套菜单循环”的边界。

`WM_CLOSE` 不走上述输入合并路径，而是直接请求 `Action::Exit`，保留 Tray 至正常退出流程释放。线程、重入与资源约束见 [Rust API 与资源生命周期约定](rust-api-review.md)。

## 菜单外观、定位与焦点

`show_tray_entries` 始终使用 `FlyoutMaterial::Standard` 和 `popup::Style::Standard`。托盘菜单复用面板的 Composition 浮层、圆角、Fluent 图标及淡入和悬停效果，面板的沉浸式右键菜单选项不影响托盘。每次打开时通过 `workspace.appearance_or_default()` 读取当前全局外观；未设置全局外观时，主题和材质分别回退到第一个继承该项设置的面板（`inherits_theme` / `inherits_backdrop` 为真的第一个面板），仍没有则分别回退到系统主题（`PanelTheme::System`）和 `Acrylic`（`Backdrop::DEFAULT`）。菜单使用材质的默认属性，不照搬面板的自定义强度；纯色与半透明背景也由菜单的默认材质规则处理。

版本 4 回调在 `wParam` 中携带有符号屏幕坐标，负坐标不能按无符号位置使用。键盘菜单锚点为 `(-1, -1)` 时，先查询通知图标矩形，失败后回退到鼠标位置。

打开前将隐藏所属窗口移动到锚点所在屏幕，使菜单按该屏幕 DPI 布局；共用菜单再把位置限制在最近显示器的工作区。方向键导航、Enter/Space 选择、Escape 取消和失焦关闭沿用共用菜单实现。

菜单每次返回后都会投递 `WM_NULL`，但只在未选中命令（`command == 0`）时才发送 `NIM_SETFOCUS` 请求将焦点交还通知区域，避免抢占所选命令需要的窗口前台。取消或未知命令不产生 Action。首帧与动画边界见[绘图与绑定](rendering.md)。

## 注册、重建与释放

注册依次执行 `NIM_ADD` 和 `NIM_SETVERSION`。添加失败返回错误；版本设置失败时先删除刚添加的图标再返回错误。隐藏窗口使用工具窗口和不激活样式，不作为普通应用窗口显示。

`Tray` 持有隐藏窗口和共享拥有的图标，窗口回调也持有图标引用。正常释放时先发送 `NIM_DELETE`，再随对象释放窗口与图标资源。退出操作本身不立即销毁托盘，应用退出顺序由主运行作用域负责。

收到 `TaskbarCreated` 时尝试重新添加图标；这只恢复通知区域入口，不替代 Explorer/Hook 会话恢复。当前重建分支忽略重新注册错误，没有专门的托盘重试定时器，因此不能承诺所有任务栏重建故障都自动恢复。

界面语言变化时通过 `NIM_MODIFY` 更新提示文本，菜单标签在打开时重新读取。退出和 Explorer 恢复的整体边界见[架构说明](architecture.md#退出与异常终止)。

## 验证

菜单条目测试不需要操作真实通知区域：

```powershell
cargo test -p luciddesk --bin luciddesk --locked --offline tray::tests:: -- --test-threads=1
```

交互式 Windows 会话中的托盘测试默认忽略，应单独串行执行：

```powershell
cargo test -p luciddesk --bin luciddesk tray::tests --locked --offline -- --ignored --test-threads=1
```

| 测试 | 覆盖内容 |
| --- | --- |
| `common_actions_follow_search_setting_and_exit_is_separate` | 搜索条件、各操作唯一性及退出分区 |
| `conditional_statuses_appear_only_when_active_with_distinct_icons` | 断开重连、隐藏后恢复和可用更新的标签、图标与命令映射 |
| `tray_registers_handles_keyboard_selection_readds_and_removes` | 注册、键盘回调、错误图标 ID、模拟任务栏重建及释放 |
| `sent_clicks_defer_until_state_is_released_and_coalesce` | 状态被借用期间同步连续点击，延迟执行与合并 |
| `native_close_requests_normal_exit_without_destroying_tray_early` | 原生关闭请求触发正常退出，托盘不提前销毁 |

后三项交互测试使用独立托盘图标，以消息模拟任务栏重建，不会重启 Explorer，也不覆盖真实菜单所有操作的最终效果。

实机检查左键和键盘激活、右键菜单取消、搜索开关变化、刷新、设置入口、语言切换及退出。多显示器场景检查不同 DPI、负坐标与任务栏折叠菜单中的定位和焦点；验证重建行为时区分模拟消息与真正的 Explorer 重启。构建环境与完整验收要求见[构建与验证](build.md)和[验证与兼容边界](validation.md)。
