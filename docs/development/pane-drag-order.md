# 面板层级与菜单交互

面板层级区分三种操作：在桌面面板之间抬升、一次性前置，以及用户设置的永久置顶。它们分别处理，避免点击、菜单关闭或输入框激活意外改变其他窗口的位置。本文说明窗口顺序；内容与合成树的关系见[架构说明](architecture.md)。

## 实现入口

| 入口 | 职责 |
| --- | --- |
| `app/src/pane/window/mod.rs` | `set_layer`、`raise_among_peers`、`raise_once` 和 `borderless_proc` |
| `app/src/pane/window/desktop_owner.rs` | 桌面注册、WinEvent 订阅、图标宿主跟踪和层级恢复 |
| `app/src/pane/search/host.rs`、`search/editor.rs`、`search/mod.rs` | 搜索窗口、原生 EDIT 的定位、层级同步、输入处理及托盘激活 |
| `app/src/pane/hybrid/mod.rs`、`app/src/pane/show_hotkey.rs` | 托盘与全局快捷键入口 |
| `app/src/pane/quick_reveal.rs` | 解除桌面临时隐藏，收集面板及系统监控窗口，按当前顺序临时前置 |

普通分组和文件夹面板共用 `window::prepare` 和 `FirstShow::show`，分别负责窗口准备与首次显示。搜索面板在 `search/host.rs` 中创建独立顶层窗口。两种面板通过 `attach_desktop` 和 `start_desktop` 进入共用的桌面注册与监听流程。Win10 上两种面板都以图标宿主为 Z 顺序参照，显示桌面时跟随宿主恢复层级。Win11 优先将 Shell 设置为顶层面板的 owner，确认 `GW_OWNER` 后才标记为 `SHELL_OWNED`。窗口仍可使用 `HostBackdrop`。搜索 EDIT 始终是由搜索窗口拥有的独立 popup。

## 行为约束

| 操作 | 层级行为 | 保留的状态 |
| --- | --- | --- |
| 点击或拖动未置顶面板 | 在桌面面板之间抬升，不主动越过上方普通应用 | 置顶偏好、窗口尺寸和位置 |
| 点击搜索输入框 | 抬升所属搜索面板，并同步 EDIT | 输入焦点逻辑与所属面板的置顶状态 |
| 托盘搜索入口 | 单独显示搜索窗口，请求前台和输入焦点，仍受桌面层级约束 | 置顶偏好 |
| 托盘或全局快捷键“显示所有面板” | 先恢复临时隐藏，再按当前 Z 顺序从后向前调用 `raise_once` 一次性前置 | 各窗口的置顶偏好及同层面板间的前后顺序。普通面板后续仍可被应用覆盖 |
| 用户切换置顶 | `set_layer` 切换 topmost，并更新相关输入窗口 | 其他面板的独立偏好 |
| 打开或关闭菜单 | 菜单可在置顶面板上方显示，不借此重新抬升下面的面板 | 面板之间原有的操作顺序 |

窗口激活、键盘焦点和 Z 顺序不是同一状态。显式层级操作使用 `SWP_NOACTIVATE`，不能仅凭窗口被抬升就推断它应获得键盘焦点。

## 桌面面板之间的抬升

`DESKTOP_LAYER` 是用于识别未置顶面板的窗口属性，不是 Windows 提供的独立桌面窗口层。`desktop_insert_after` 从当前 Z 顺序寻找与目标窗口属于同一 UI 线程、可见、未关闭且带该属性的同类面板，计算插入位置。属性名不能区分实例，其他进程或 UI 线程的同名窗口不能作为同伴；它们及其拥有的窗口仍属于不可随普通点击越过的应用边界。

- 位置已正确时跳过 `SetWindowPos`，避免重复点击产生无意义重排。
- 没有其他面板时，普通抬升不改变位置；`set_layer` 初始化或切回非置顶时才允许以 `HWND_BOTTOM` 为后备位置。
- 遇到 topmost 前驱时使用 `HWND_TOP` 保持非置顶区间，不能直接插到 topmost HWND 后面而改变层级语义。
- 关闭中的窗口通过 `CLOSING_PANE` 排除，不能继续作为抬升参照。

仅处理 `WM_MOUSEACTIVATE` 无法覆盖已经激活、又被其他面板遮挡的情况。`borderless_proc` 同时处理客户区点击、非客户区点击及进入移动循环，并调用 `raise_among_peers`；这一入口不依赖模型回调中的可变借用。

标题栏、缩放边缘和内容区保留正常鼠标激活，不再靠禁止标题栏激活绕过 Win+D 问题。`desktop_frame_and_content_preserve_normal_mouse_activation` 验证原生消息路由；真实长拖、内容区键盘交互后连续两次 Win+D 恢复其他应用仍需 Win10 实机验证。

## owner 重排与菜单

桌面图标视图可以在同一个 HWND 不变的情况下从 Progman 移到 WorkerW。`window/desktop_owner.rs` 在每个拥有面板的 UI 线程上共用进程外 WinEvent 监听，监听范围覆盖各进程，因此 Explorer 更换 PID 后也能收到事件。回调筛选窗口对象、已知句柄或桌面类名，再投递任务执行窗口枚举和层级调整。

- 对象事件分两段订阅。`EVENT_OBJECT_CREATE` 到 `EVENT_OBJECT_REORDER` 覆盖创建、销毁、显示、隐藏和重排，另订阅 `EVENT_OBJECT_PARENTCHANGE` 跟踪图标视图迁移。两段都跳过本进程。
- Win10 和 Win11 都订阅前台切换、开始最小化和还原事件。每次按下 Win+D 时，`ShortcutCapture` 开始跟踪最小化窗口，持续最多 1,250 ms。即使前台是普通应用、首次桌面同步还没有执行，也能接收还原通知。跟踪结束后，只有面板仍在等待归位时才接收还原通知。
- Win10 和 Win11 按下 Win+D 时都立即投递同步任务，已有任务在排队时合并请求。上一次按键的最小化记录留给下一次同步，与还原通知合并去重。同一次按键的重复同步不会提前消耗本次记录。
- 跟踪期间每次同步都复用已有的顶层窗口列表，检查哪些窗口可见且已最小化，到期时再检查一次。这样即使漏掉显示和最小化通知，也能在快速连按前的同步中发现中途显示的应用。两次同步之间发生的最小化由 `EVENT_SYSTEM_MINIMIZESTART` 补记。
- 同步时和重试结束时分别用 `DesktopState` 核对前台窗口与已还原的应用。只要有应用已恢复可见，即使焦点仍在桌面或搜索 EDIT 上，面板也应回到应用下方。
- 键盘钩子只检查原生窗口状态和归属。投递的同步任务仅在可能调整层级、宿主变更或处理归位标记时，通过 `validate_desktop_pane` 检查面板。先排除不可见、最小化和置顶的面板，再查询 DWM 隐藏状态。这样可以清除其他虚拟桌面上面板的临时归位标记，同时保留窗口短暂隐藏或最小化期间的标记。
- Win10 连续按 Win+D 时，WorkerW 可能先遮住面板，前台事件也可能缺失。键盘钩子只识别单独的 Win+D，投递任务后继续传递按键。Win10 不主动移交焦点。
- 进入显示桌面时，任务将可见、未置顶且没有 owner 的面板临时交给图标宿主。面板与搜索 EDIT 放行系统对这一组窗口的被动排序。EDIT 仍归搜索面板所有。等待前台切换最多 1,250 ms，通常在前台切换时立即解除临时关系。
- Win10 的 `DesktopHandoff` 单独控制临时窗口归属和搜索布局。无论面板、搜索 EDIT 还是 WorkerW 持有焦点，最小化跟踪都独立进行。临时归属解除后，跟踪期内仍会记录最小化事件。还原通知缺失时，已有的有限重试会核对候选应用是否恢复可见。仍在最小化或被 DWM 隐藏的窗口不触发归位。
- 如果前台从面板拥有的窗口（如搜索 EDIT）切到图标宿主，Win10 可能还会对这组窗口再排序一次。此时保留临时关系最多 250 ms，重复通知不延长等待。前台再次切换或宿主更换时提前解除。面板关闭或改为置顶时也会解除临时关系，原有 owner 和置顶偏好不变。
- 搜索框持有焦点进入 Win+D 时，继续更新查询结果，暂缓按结果调整面板尺寸。临时关系解除后通过一次 `RESTORE_LAYOUT` 应用最新布局，避免在系统移动窗口组时同时改变绘制表面大小。
- 按键后的短时检查复用原计时器。等待期间只查询前台窗口。宿主没有带动面板时，仍会按实际层级修复，并保留后续两次有限重试。最后一个面板关闭时清理计时器和钩子。
- 控件焦点、选中状态、位置、名称等 10 种对象事件（`0x8005` 到 `0x800E`）此前在回调入口即被丢弃，现由订阅范围提前过滤。桌面视图、父窗口、图标宿主和 Shell 句柄存于固定数组，窗口类名直接比较 UTF-16，省去句柄列表和临时类名字符串的堆分配。 [WinEvent 事件定义](https://learn.microsoft.com/en-us/windows/win32/winauto/event-constants)

相关事件合并为一个立即投递的窗口任务，重新解析实际图标宿主，随后以 250 ms、1000 ms 做两次有限重试以覆盖 Explorer 的过渡阶段。新事件会取消尚未执行的延迟重试并立即投递任务，不能排在旧重试后；连续事件合并到已经排队的任务，不推迟其执行时间。接收任务的面板关闭时，将任务转交仍存活的面板。处理完后不再周期唤醒。临时找不到图标视图时保持现有宿主参照，不回退到旧 Progman，等待后续生命周期事件或有限重试。只有 WinEvent 注册失败时降级为 5 秒检查并重试注册。最后一个面板销毁时取消待处理任务和计时器并卸载监听。此功能不依赖诊断日志级别；INFO 模式的只读诊断采样是独立功能，仍按日志指南开启和关闭。

宿主位于面板上方时，通常只在没有可见普通应用阻隔的情况下，将面板放到宿主紧上方；若图标宿主本身处于前台，则夹在宿主和面板之间的窗口已被桌面遮挡，不再阻止恢复，插入位置仍限于宿主紧上方，不越过宿主上方的应用；不激活、不显示隐藏面板、不改变尺寸位置或永久置顶状态。已在正确层级的面板不会重复调用 `SetWindowPos`。最小化或 DWM cloaked 的窗口不作为可见应用边界，DWM 查询失败时保守保留边界。事件送达和排序修复都是异步的，不能保证零延迟；不同系统上的 Explorer 事件覆盖仍需实际 Win+D 验证。

`dynamic_host_switch_preserves_apps_geometry_visibility_and_topmost` 用原生窗口模拟图标视图往返迁移，验证覆盖关系、隐藏和置顶状态、几何、无变化时跳过重排，以及监听随面板销毁清理。`host_repair_does_not_cross_an_intervening_application` 检查提升时的普通应用边界。`winevent_delivery_coalesces_work_and_stops_after_settling` 通过 `NotifyWinEvent` 分别验证重排和父窗口变化的进程外通知可触发同步，并检查事件过滤、合并和重试后的计时器清理。真实 Win+D 的复测步骤见[验证指南](validation.md)。

Win10 的普通面板和搜索面板平时没有原生 owner。除上述 Win+D 短暂联动外，图标宿主切换只更新层级参照。`active_pane_stays_out_of_desktop_popup_chain_across_host_switches` 和 `search_tracks_the_desktop_host_with_its_owned_editor` 覆盖这条路径。Win11 顶层面板使用 Shell owner。显式抬升和菜单定位使用 `SWP_NOOWNERZORDER`，避免带动 owner。

`WM_WINDOWPOSCHANGING` 区分显式操作和系统被动重排。带 `SWP_NOACTIVATE`、但没有 `SWP_NOOWNERZORDER` 的被动请求通常不能改变 Z 顺序。仅当 Win+D 临时 owner 仍与实际 owner 一致时，面板和所属 EDIT 放行系统对这一组窗口的被动重排。其他桌面层重排仍按同类面板位置约束处理。

`set_layer` 切换期间暂时移除层级标记，完成后按窗口偏好设置 `PINNED_LAYER` 或 `DESKTOP_LAYER`，并核对实际的 `WS_EX_TOPMOST`。面板菜单根据 `PINNED_LAYER` 显示勾选。`raise_once` 对置顶窗口明确请求 `HWND_TOPMOST`，对普通窗口暂时绕过桌面层约束完成一次前置，随后恢复原标记。

共享同一 owner 的窗口被成批重排时，每个面板未必都能收到 `WM_WINDOWPOSCHANGED`。桌面同步先核对当前 UI 线程所有受管面板的最新标记和原生置顶状态，再计算普通应用边界。发现不一致时，从后向前取消误置顶，复查真正置顶的面板，重新读取窗口顺序后归位。此过程保留临时前置标记，不改写保存的偏好。普通面板的插入参照跳过误置顶的同伴，放置前再次检查前驱是否已进入置顶区间。未注册桌面监听的窗口仍单独投递修复任务。

菜单自身使用 topmost，以覆盖置顶面板。打开菜单时记录勾选状态，点击后显式设置相反的目标值。若原窗口已经关闭或重建，丢弃旧菜单的命令。取消置顶时同时核对其他已置顶面板，只修复丢失原生置顶标志的窗口，不改动它们的保存值。置顶窗口自身被重排也会触发合并检查。菜单关闭后额外核对面板标志，只有发现不一致才投递层级检查，避免正常关闭菜单时枚举桌面。

未置顶面板也可能在普通窗口之间排得过高。面板收到实际 Z 顺序变化、取消置顶或前台切换时，合并投递一次层级检查。即使桌面宿主未变，也检查面板和宿主之间是否夹着普通应用。需要归位的面板按从后到前的顺序移到应用下方，保留面板间的遮挡关系，不激活窗口，也不增加轮询。

“显示所有面板”通过窗口属性 `LucidDesk.Revealed` 记录临时前置及当时的前台窗口，并清除上一轮 Win+D 遗留的归位标记。原应用仍持有焦点、用户操作面板或重复应用相同层级设置时保留前置。切换应用时，在修复原生置顶标志前判断整组临时前置是否结束。如果新应用已盖住其中一个可见面板，或临时前置的面板误入置顶区间，同批面板一起归位。切换置顶或桌面宿主变化也会清除标记。此标记不写入配置。新建面板和取消置顶时，跳过临时前置的面板来确定初始位置。点击已经排在最前的面板时不再向下查找其他面板。

普通窗口重排只投递一次检查，保留 Explorer 已安排的恢复计时。每次检查按实际窗口顺序建立一份句柄到位置的索引，同时用于检测遍历环、判断应用边界和保持面板间的前后顺序。

面板收到菜单请求时记录活动标签、标签顺序和文件夹路径。延迟打开前和执行命令前都要核对目标，避免旧菜单操作后来切入的内容。置顶、锁定、自动收起和手动收起作用于整个窗口。同一窗口内的标签共享这些设置，排序、重命名、移动、分离和关闭标签则以右键点击的标签为准。关闭标签前还要核对所属分组，防止标签分离后误关独立窗口。

### 应用边界与宿主恢复

桌面宿主恢复的应用边界检查忽略矩形面积为零的辅助窗口，即使它带有 `WS_VISIBLE`；尺寸查询失败时仍保守保留边界。`host_repair_crosses_zero_area_helpers_but_keeps_apps_above` 覆盖辅助窗口夹在宿主与面板之间、真实应用仍位于面板上方的情况。INFO 日志中的 `repair blocked` 记录阻止提升的窗口及矩形，供实机区分真实应用约束与辅助窗口误判。旧日志没有矩形，不能仅凭 `Internet Explorer_Hidden` 类名认定它就是零面积窗口。

屏幕外辅助窗口同样不作为应用边界：矩形查询成功后，用 MonitorFromRect / MONITOR_DEFAULTTONULL 检查与实际显示器的交集，避免 NarratorHelperWindow 的非零矩形（日志中为 -48000,-48000 至 -47976,-47976）阻止恢复。不能简单排除负坐标，负坐标显示器和部分可见窗口仍必须受保护。host_round_trip_crosses_offscreen_helper_without_covering_restored_apps 覆盖连续三次宿主往返、屏幕外辅助窗口、恢复应用覆盖面板、焦点与非置顶状态不变，以及部分屏幕外窗口仍构成边界。

宿主上移恢复、下移归位均沿 GetTopWindow / GetWindow 收集实际 Z 顺序，用已访问句柄集合检测环，不再以 512 个窗口截断；遍历期间不调整层级，检测到环或目标不存在则保持现状。crowded_desktop_recovers_and_lowers_without_crossing_apps 创建 520 个隐藏辅助窗口，验证跨越旧上限的恢复和归位、间隔内真实应用仍阻止提升、焦点与置顶状态不变。此修复仍由既有 WinEvent 和有限重试触发，不增加周期轮询。

宿主实际变化成功后以及显式显示面板后，额外请求内容重绘；宿主未变化的同步不产生重绘请求。回归测试验证失效区域和已有层级约束。此举用于处理窗口关系恢复后没有新帧的问题，仍需 Win10 验证，不能将 HWND 可见、合成透明度为 1 或失效区域存在视为屏幕像素已经恢复的证据。

Win10 显示桌面期间，单纯的图标宿主切换只更新宿主参照并按需向上恢复。已在新宿主上方的面板保持当前位置，避免首次 Win+D 时先下移再抬回。普通应用恢复后，待归位的面板从后向前紧靠宿主排列，保留搜索 EDIT 与所属面板的相对位置。`desktop_return_keeps_peer_order_across_settle_retries` 验证后续重试不会反转面板顺序。Win11 归位到仍位于面板下方的普通应用后方，避开桌面图标窗口组。隐藏、最小化及永久置顶面板不参与归位。普通稳定状态的同步保留显式“显示所有面板”的结果。`returning_host_lowers_pane_below_restored_apps_without_changing_focus` 验证 Win10 式的归位和焦点行为。

Win11 面板或其搜索 EDIT 持有焦点时，Win+D 钩子核实面板仍由当前 Shell 拥有，先标记同一 Shell 拥有的可见、未置顶面板，再请求将焦点交回 Shell 并继续传递快捷键。从普通应用快速连按时，第二次按键也会标记面板，但不会主动转移应用焦点。标记保留到已有的有限重试结束，以覆盖 Explorer 异步调整层级的阶段。Win11 保留原有窗口归属，搜索布局不进入 Win10 的延迟流程。

### 显示所有面板

托盘“显示所有面板”只逐个执行不激活的临时抬高，不调用 `SetForegroundWindow` 激活桌面面板。托盘菜单选中命令时不先调用 `NIM_SETFOCUS` 把焦点交回 Explorer；仅取消菜单时返回托盘焦点。临时显示测试同时断言面板确实超过普通窗口，以及之后普通窗口仍能覆盖面板；显示全部的回归测试检查前台窗口不变。Win10 实机需检查 `show_all no-activate` 和 `reveal-before/after`，并验证随后 Win+D 能恢复其他应用窗口，不能把 `SetWindowPos` 成功当成层级已改变的证明。

Win10 上，前台应用和面板使用不同输入队列时，`SetWindowPos(HWND_TOP)` 可能返回成功但仍让面板排在应用后面。显式“显示所有面板”对 Win10 的普通层面板和 Win11 由 Shell 拥有的普通层面板依次同步请求 `HWND_TOPMOST` 和 `HWND_NOTOPMOST`，两次都保留 `SWP_NOACTIVATE`。第二步失败时去掉 `SWP_NOOWNERZORDER` 再尝试取消置顶。这段操作仅用于显式前置。Win+D 期间仍按桌面宿主的位置恢复顺序。`explicit_reveal_crosses_a_foreign_input_queue_without_activation` 核对两条输入队列的实际窗口顺序、前台窗口和置顶状态。

### 截图退出时的任务栏重排

退出 `Win + Shift + S` 时，任务栏可能短暂降到桌面附近，随后重新置顶。`desktop_boundary` 在寻找需要压住普通面板的应用时排除 `Shell_TrayWnd` 和 `Shell_SecondaryTrayWnd`。该过滤只用于普通面板归位，不改变前台判断和显式置顶。

枚举窗口和执行 `SetWindowPos` 之间，原参照窗口可能已进入置顶区。`place_after` 此时跳过移位，避免把一次下移转换成 `HWND_TOP`。跟随桌面宿主的路径仍由调用方通过 `desktop_anchor` 选择前驱。回归测试 `stale_topmost_boundary_cannot_raise_a_pane_above_normal_apps` 同时检查普通应用的覆盖关系和面板的原生置顶标志。

## 关闭面板与设置窗口

根菜单执行命令时，如果菜单仍在前台，先将激活权交还 owner，再销毁菜单；用户已切到其他窗口时不强行激活。子菜单保留原有返回父菜单的逻辑。

`create_view` 的关闭回调在淡出禁用窗口之前，检查关闭面板是否为前台窗口或前台窗口的根 owner。若设置窗口已显示且未最小化，先将其激活，再开始关闭。原生激活可能同步重入消息处理，因此取出 HWND 后必须释放 `PaneApp` 借用。后台关闭不改变其他应用的焦点，也不恢复已最小化的设置。

全局设置、单面板设置与分类窗口创建时均指定 `WS_EX_APPWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE`。`window_host.rs` 负责首帧显示和后续激活。关闭设置只销毁设置窗口，不退出程序。回归测试 `closing_search_preserves_open_settings_window` 覆盖菜单关闭路径；`closing_search_returns_focus_to_settings` 需要交互桌面，使用 `--ignored --test-threads=1` 单独运行。

## 搜索输入框的跟随规则

托盘的“搜索”入口由 `search::activate` 处理。启用 Everything 搜索后，找不到现有搜索窗口时会尝试创建。`desktop_toggle::show_explicitly` 可以只显示搜索框，随后请求前台并投递 `FOCUS_INPUT`，让 EDIT 获得焦点并全选现有文字。此路径不调用 `quick_reveal::show_all`。

搜索 EDIT 的点击不会经过面板 subclass，因此输入框处理器主动调用所属面板的 `raise_among_peers`。即使输入框已经有焦点，后续点击也需要正确处理重叠面板顺序。

面板移动、尺寸或置顶状态变化时同步输入框。只有状态或相对顺序不一致时才重排，避免输入框和面板互相触发重复更新。输入框的被动位置变化仍受 owner 约束，不能独自越过普通应用或留在已取消置顶的面板上方。

新增浮动输入窗口时，应明确 owner、定位方式、焦点与 topmost 同步规则，不能仅复制搜索窗口的样式标志而忽略其消息处理。

## 验证与边界

在可交互 Windows 会话中分别运行以下测试，环境准备见[构建与验证](build.md)：

```powershell
cargo test -p luciddesk --bin luciddesk desktop_panes_raise_among_peers_without_covering_apps --locked --offline -- --test-threads=1
```

搜索测试会激活真实窗口，默认跳过，需单独执行：

```powershell
cargo test -p luciddesk --bin luciddesk editor_click_raises_search_among_panes_but_tray_activation_stays_on_desktop --locked --offline -- --ignored --test-threads=1
```

第一项覆盖共享 owner、重复点击、点击与拖动、菜单及两级子菜单、普通应用约束和置顶切换；第二项覆盖实际搜索窗口与 EDIT 的点击、托盘激活和 topmost 同步。命令过滤后应确认目标测试确实执行，不能把零测试视为通过。

以下测试在两个普通面板和一个文件夹面板上交替点击置顶、锁定和自动收起，逐次核对菜单勾选、原生层级、工作区和数据库。请在交互桌面中单独运行。

```powershell
cargo test -p luciddesk --bin luciddesk unpinning_from_the_real_menu_only_changes_its_own_window --locked --offline -- --ignored --test-threads=1
```

`foreign_ui_thread_panes_are_not_peers_and_remain_application_boundaries` 在另一个 UI 线程创建带同名属性的窗口，验证单面板判断与跨线程应用边界，不依赖桌面是否已有另一个 LucidDesk 实例。标签分离后的窗口顺序由 `tabs_share_one_window_keep_selection_and_release_only_closed_membership` 覆盖。

这些原生测试需要允许跨进程窗口排序的桌面权限。受限沙箱中，`SetWindowPos` 使用其他进程 HWND 作为插入参照可能返回错误 5（拒绝访问），Shell owner 设置也可能受限。原生调用返回成功也不能替代实际 Z 顺序断言。出现层级断言失败时先核对原生返回值和窗口前驱，再用同一个测试二进制在获准的沙箱外会话中独立复验；不要通过放宽断言或强行前置面板绕过权限失败。

手动验收按以下场景进行：

1. 两个未置顶面板重叠，反复点击和拖动被遮挡的面板，确认只改变面板间顺序。
2. 用普通应用覆盖面板，检查托盘搜索与显示面板操作各自符合预期。
3. 在普通和置顶面板上反复打开菜单及两级子菜单，取消或执行后确认下面的面板没有被意外抬升。
4. 保持搜索输入框聚焦，让其他面板覆盖它后再次点击；切换置顶、移动窗口及跨屏 DPI，确认 EDIT 跟随所属面板。
5. 关闭面板并操作剩余窗口，确认关闭中的 HWND 不再参与层级计算。

Windows 11 x64 是主要验证平台。自动发送消息不能完全覆盖真实鼠标、焦点切换及 Shell 的窗口重排，Windows 10、混合 DPI 和不同 Shell 环境仍需实机验证，见[验证与兼容边界](validation.md)。

### 实机测试与历史试验

桌面子窗口试验已撤回。Win11 探针中，设为 `WS_CHILD` 后 DWM 启用原生背景画刷返回 `0x80070006`。Hyper-V 的 Win10 试验还在 Progman 和 WorkerW 切换期间观察到闪烁。

`real_shell_show_desktop_preserves_pane_pixels` 默认忽略，须在交互桌面单独运行。测试先等待 Explorer 分配有效的桌面 ID，确认已切换到隔离虚拟桌面，随后创建面板和具有独立输入队列的普通应用。真实 Win+D 往返覆盖显式显示、拖动、普通面板焦点和搜索框焦点，并断言普通应用恢复后能盖住面板。独立线程采样两种面板的不透明内容标记，避免远程桌面读屏阻塞面板消息循环。每次切换都检查全部采样，采样间隔受屏幕读取耗时影响。Win11 还检查两种面板的原生亚克力画刷在往返后仍存在，画刷检查不测量实际背景模糊。

快速连按用例 `real_shell_rapid_return_with_pane_and_editor_focus` 同样需要在交互桌面单独运行。普通面板和搜索框分别持有焦点时，首次按键后采样 600 ms，再次按键前检查实际间隔小于 1,250 ms。返回后仍完整观察 1,600 ms，核对应用、面板和桌面的顺序。实机无法保证系统恰好漏发通知，普通面板和搜索框的原生窗口回归用例另行模拟有无还原通知、交接是否超时的四种组合。
