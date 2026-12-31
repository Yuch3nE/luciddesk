# Windows 文件菜单的请求与命令执行

桌面面板、文件夹面板和搜索结果共用 [`ItemMenu::show`](../app/src/pane/shell_menu.rs)。主程序绘制 Windows 11 风格菜单，独立宿主用 `TrackPopupMenuEx` 显示经典菜单。打开菜单时无需临时选中桌面图标或申请 Explorer 过滤会话。

## 从右键到命令

1. [面板](../app/src/pane/window/context_menu.rs)在收到 `WM_CONTEXTMENU` 时记录窗口、标签页、目录、命中区域和选择。[搜索结果](../app/src/pane/search/context_menu.rs)的右键和行尾按钮共用文件菜单，修改搜索词或选择会使旧请求失效。窗口释放模型借用后再进入菜单循环。`item_kind` 根据设置、Shift 状态和选择决定菜单类型。跨目录多选使用批量命令，Shift 右键直达扩展经典菜单。
2. [按下鼠标右键](../app/src/pane/shell_menu/press.rs)时最多预备一个菜单。松开时，[`Pending::claim`](../app/src/pane/shell_menu/session.rs)核对窗口、选择及顺序、菜单类型、修饰键和重命名权限。达到 2 秒或条件变化时丢弃预备结果。键盘请求直接构建。
3. 普通文档可在本地单线程单元（STA）查询默认处理程序。涉及完整扩展枚举时，[宿主客户端](../app/src/pane/shell_menu/session/host.rs)启动同一程序的 `--shell-menu-host` 入口。[宿主](../app/src/pane/shell_menu/session/host/server.rs)通过标准输入、输出交换[菜单请求与结果](../app/src/pane/shell_menu/session/host/protocol.rs)。[管道读写](../app/src/pane/shell_menu/session/host/pipe.rs)使用 4 字节小端长度前缀和 UTF-8 JSON，每帧正文最多 16 MiB，接收端拒绝空帧。COM 对象和命令绑定始终留在创建它们的 STA。
4. 精简菜单把可显示的数据一次交给[弹窗](../app/src/pane/menu/popup.rs)。松开后 2.5 秒仍未收到结果时，先取消请求，再显示基本操作。宿主客户端等待首个构建结果（`View`、`Prepared` 或 `Finished`）的上限是 15 秒，精简菜单的 2.5 秒等待可提前取消请求。经典菜单准备完成后，宿主客户端另外给面板最多 15 秒确认窗口和最终坐标。两条路径在等待后都复核目标，单次请求最多答复一次。撤销会唤醒工作线程，不能触发弹窗或执行命令。
5. [`invoke_item`](../crates/luciddesk-shell/src/native_menu/commands.rs)在原始 `IContextMenu` 上按偏移量执行命令。两种菜单都通过 `ItemMenuAction` 返回结果。复制、剪切交给长期存活的面板线程，内联重命名须再次核对原选择。用户选择或命令对话框没有构建超时，通信失败也不会重放命令。

## 应用内菜单

- [面板命令](../app/src/pane/menu/panel.rs)统一定义面板、标签页、列和监控菜单的条目与分派。命令依赖的状态在打开期间可能改变，提交时再次核对。文件夹空白区直接进入 Shell 背景菜单。
- [弹窗](../app/src/pane/menu/popup.rs)持有整棵命令树。子菜单通过父级和行号读取子项。[消息循环](../app/src/pane/menu/popup/tracking.rs)负责展开和关闭各级菜单，根窗口保留键盘焦点。
- [输入处理](../app/src/pane/menu/popup/window/input.rs)和[绘制](../app/src/pane/menu/popup/window/paint.rs)使用相同的焦点与可见范围。拖动滚动条时，松开鼠标不会误选下方命令。高亮动画只更新可见行和操作栏。

## 两种菜单如何分配扩展

菜单内容取决于选择项、处理程序和调用场景。例如搜索结果禁用内联重命名，跨目录多选只保留共同支持的批量操作。第三方扩展按[注册方式](../crates/luciddesk-shell/src/modern_menu/registrations.rs)和 Windows 针对当前选择提供的命令分配。

| 当前可用的扩展 | 经典菜单 | Windows 11 风格菜单 |
|---|---|---|
| 同时提供两种 | 优先保留传统入口 | 新版入口 |
| 仅提供传统扩展 | 传统入口 | 不显示 |
| 仅提供新版扩展 | 保留 Shell 返回的新版入口 | 新版入口 |

Windows 11 风格菜单按应用包清单加载 `IExplorerCommand`。直接在文件关联中注册的 `ExplorerCommandHandler` 由宿主按规范命令名匹配，保留 Shell 提供的状态、图标和调用方式。同一 CLSID 已由应用包处理时跳过重复入口。

经典菜单根据规范命令名查询 `PackagedCom\ClassIndex` 或文件关联注册。只有当前菜单中存在可用的传统命令，且命令文字和注册路径都能对应时，才移除新版入口。比较文字时忽略快捷键标记，平铺命令还可通过文字中独立出现的子菜单名称匹配。路径检查覆盖同目录和相邻父子目录中的扩展 DLL 或关联程序。传统入口被禁用、来源不明或无法匹配时保留新版入口。

经典菜单只检查顶层条目，不主动展开子菜单。普通右键、Shift 右键和“显示更多选项”保留各自的原始命令 ID，使用同一套去重规则。

## Windows 11 风格菜单

- [查询模块](../crates/luciddesk-shell/src/modern_menu/query.rs)分别校验文档、应用和文件夹的命令。普通文件夹优先用 `CMF_DEFAULTONLY | CMF_VERBSONLY` 取得打开和快速访问命令，用 `CMF_NOVERBS` 取得文件操作。存在具名 `ExplorerCommandHandler` 时，改由独立宿主使用 `CMF_VERBSONLY` 查询关联命令，避免默认查询遗漏扩展。
- 关键命令缺失、状态不明确或偏移量不可靠时，宿主回退到完整查询。回退复用本次的 Shell 选择和扩展扫描，菜单项和子菜单仍由各自的处理程序提供。
- [菜单组装](../crates/luciddesk-shell/src/modern_menu/compose.rs)按显示顺序组织快捷按钮和常用命令。所有行共用本次打开的命令表，编号从 1 开始，0 表示取消。禁用按钮和子菜单标题保留编号，查表时不会执行命令。Shell 偏移量只在分配它的处理程序内有效。
- [扩展绑定](../crates/luciddesk-shell/src/modern_menu/extensions.rs)按当前选择创建命令。[注册表](../crates/luciddesk-shell/src/modern_menu/registry.rs)负责只读访问，[图标](../crates/luciddesk-shell/src/modern_menu/icons.rs)负责位图、资源和图像文件的解码。GDI 位图句柄可能发生符号扩展，不能按正负判断有效性。
- 所有 `IExplorerCommand` 共用状态查询。先调用 `GetState`，仅当它返回 `E_FAIL` 时，在同一实例和同一选择上读取 `GetTitle`，成功后再查一次状态并复用标题。忽略失败调用写入的状态位。复查仍失败或返回隐藏时跳过命令，禁用项不绑定执行动作。处理过程不依赖扩展名称或 CLSID。
- [绘制](../app/src/pane/render/flyout.rs)和指针命中共用 `RowMetrics::positioned_rows`。每一级只在创建时测量标签和快捷键列宽，滚动和分数缩放使用同一坐标公式。
- 选择“显示更多选项”会先关闭自绘窗口，再复核窗口和原选择。确认后重新读取 Shift 状态，通过与直接右键相同的经典菜单入口打开新菜单。

## 经典菜单

- 经典文件菜单把应用主题随 `ClassicMenuOptions` 传给宿主。应用选择“跟随壁纸”时，主进程先将其解析为浅色或深色，取色失败时回退到跟随系统。按下右键时预构建的菜单只有在主题也匹配时才能复用。“显示更多选项”、Shift 右键、跨目录多选和搜索结果共用这条路径。文件夹空白处的原生背景菜单通过 `MenuKind::Folder` 传递同一应用主题。宿主仅在“跟随系统”时读取 Windows 应用颜色，高对比度始终优先。菜单及其子菜单关闭后恢复宿主原有配色。
- [同目录项目](../crates/luciddesk-shell/src/native_menu/classic.rs)优先通过 `IShellFolder::GetUIObjectOf` 获取菜单，失败时尝试 `BHID_SFUIObject`。[跨目录多选](../crates/luciddesk-shell/src/native_menu/batch.rs)通过 `SIATTRIBFLAGS_AND` 判断共同支持的剪切、复制与删除。[文件夹空白区域](../crates/luciddesk-shell/src/folder_menu.rs)使用目录的背景菜单和 `INewMenuClient`。
- [原生弹窗](../crates/luciddesk-shell/src/native_menu/popup.rs)用独立隐藏窗口接收菜单消息，使用[共享转发逻辑](../crates/luciddesk-menu/src/shell.rs)优先调用 `IContextMenu3`，不支持时使用 `IContextMenu2`。精简菜单读取延迟加载的子菜单也复用这套处理。只有原面板可以授权当前宿主获得前台。宿主释放菜单站点后销毁窗口，新的面板输入通过 `WM_CANCELMODE` 关闭本次弹窗。
- `QueryContextMenu` 按需带上 `CMF_EXTENDEDVERBS` 和 `CMF_CANRENAME`。按规范命令名过滤已知依赖 Explorer 的固定命令，保留第三方命令 ID 和动态子菜单。菜单遵循系统的左右对齐偏好。构建耗时达到 250 毫秒时跳过本次开场动画，等待松开按钮的时间不计入构建耗时。

### 原生菜单的主题作用域

- 主程序和独立菜单宿主启动时启用 `AllowDark`。主程序收到 `WM_SETTINGCHANGE` 或 `WM_THEMECHANGED` 时刷新系统主题策略，常驻菜单宿主在处理打开请求时也刷新。这个步骤与单次菜单临时指定的深浅色分开处理。
- [主题管理](../crates/luciddesk-menu/src/theme.rs)在进入菜单时记录进程原有偏好。根弹窗创建时再校正一次，防止扩展在枚举命令时改变偏好。[弹窗钩子](../crates/luciddesk-menu/src/frame.rs)让根菜单和子菜单共用外层作用域。绘制期间若发现扩展改色，临时切回菜单主题，绘制结束后恢复扩展偏好。
- 单次切换仅在进程偏好实际变化时刷新菜单缓存。取消或结束跟踪后，外层作用域恢复原有偏好。系统高对比度优先，缺少必要的系统接口时保留原生行为。

## 预热和回收

- [`MenuHost`](../crates/luciddesk-shell/src/modern_menu/host.rs)为两种菜单管理同一个宿主会话。首次请求可来自预热、经典菜单或精简菜单。切换时复用共享目标的发现结果和已发出的文件夹类工厂请求，每次打开都重新绑定当前选择。
- 读取设置后，[工作线程](../app/src/pane/shell_menu/session/worker.rs)可并行启动宿主。经典模式先用程序自身初始化共享目标，再查询一次不可见的示例菜单。只有示例菜单使用 `CMF_ASYNCVERBSTATE`，这个标志不参与扩展分类。鼠标悬停 60 毫秒且需要经典菜单时，可在没有工作线程的情况下仅预热共享目录。悬停不传文件路径，45 秒内最多触发一次。
- 启动和预热共用 2 秒预算。真实点击可以接手当前宿主，跳过后续预热。当前阶段最多再等 550 毫秒。只有在发送真实请求前才允许放弃失败的预热进程并重新启动。
- Windows 11 上，冷启动时共享目标发现与真实选择的绑定并行。精简菜单只在需要共享子菜单时等待。经典文件夹菜单通过[窗口站点](../crates/luciddesk-shell/src/native_menu/site.rs)在 Shell 查询 `SID_STopLevelBrowser` 时等待，无法绑定站点时改在菜单查询前等待。两条路径共享一次最长 550 毫秒的等待。
- 精简菜单预热时没有查询示例程序，通用扩展可能仍未启动。宿主首次处理可拆分查询的单文件或纯文件夹选择时，[扩展发现模块](../crates/luciddesk-shell/src/modern_menu/packages.rs)在 Shell 查询期间并行请求匹配的进程外类工厂。两类选择各预热一次，每个包只选第一个匹配项，去重后最多 16 个。经典文件夹菜单沿用目录索引，索引缺失时回退到完整扫描。
- 扩展发现线程和至多一个辅助线程从同一队列逐个领取类 ID。一个线程等待慢扩展时，另一个线程可以继续处理剩余任务。每个线程在自己的 STA 上获取并释放类工厂。后台线程不接收所选路径，菜单线程仍按实际选择检查命令状态并执行命令。
- 首次使用前，经典和悬停宿主最多待命 45 秒，精简宿主最多待命 15 秒。使用后空闲 5 秒退出，每个宿主连续处理至多 16 次。出现调用失败或独立对话框时停止复用。已打开的对话框可继续响应，直到窗口关闭或父进程退出。

预热时机参考了 [PecoFence 的 Shell 菜单准备](https://github.com/DayuanJiang/PecoFence/blob/8ea9e075efbdbb734977b3f9168709387526e650/crates/platform/src/shell_menu.rs)和 [DeskBox 的宿主复用](https://github.com/Tianyu199509/DeskBox/blob/b0adc5e4668f7beeb51de2b0c88ae8c3ec97c194/src/DeskBox/Helpers/ShellContextMenuProxy.cs)。这里仅复用进程和 STA，每次正式打开都按当前选择重新查询。
