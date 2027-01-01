# Pane 模块边界

`app/src/pane/` 组合桌面 UI、窗口状态与事件处理。下表中的模块路径均相对于该目录。

| 入口 / 子模块 | 职责 |
| --- | --- |
| `events/mod.rs` | 分发事件；先完成无需长期持有应用状态的交互，再进入面板状态修改 |
| `events/appearance.rs` | 外观预览、选项保存与失败回滚 |
| `events/lifecycle.rs` | 面板创建、搜索启用、关闭与窗口销毁 |
| `events/panel.rs` | 单面板状态、几何及项目移动 |
| `events/shell.rs` | 复制 Shell 操作所需数据，延迟执行文件操作 |
| `events/tab_events.rs` | 标签命令，复用现有 `tabs` 业务实现 |
| `window/mod.rs` | 创建原生窗口，准备和执行首次显示 |
| `window/messages.rs`、`window/messages/` | 按顺序处理共享消息，再分派绘制、尺寸与移动、指针、键盘和延迟通知 |
| `search/host.rs`、`search/host/` | 搜索窗口创建、消息分派、输入通知及结果交互 |
| `search/editor.rs`、`search/geometry.rs` | 原生编辑框、输入法、窗口定位和可见行数 |
| `search/query.rs`、`search/paging.rs`、`search/results.rs` | 异步请求和取消、翻页边界校验、结果选择与滚动 |
| `search/drawing.rs`、`search/drawing/` | 准备搜索画面和画刷，绘制输入栏、状态、结果行和页脚 |
| `window/context_menu.rs`、`search/context_menu.rs` | 捕获目标与选择，区分文件、文件夹空白区和应用内菜单 |
| `shell_menu.rs`、`shell_menu/press.rs` | 串行分派文件菜单，在按下右键时预备请求，在松开或取消时核对和释放 |
| `shell_menu/session.rs`、`shell_menu/session/` | STA 工作线程、单次答复、宿主协议与进程回收 |
| `menu/panel.rs` | 面板、标签页、列和监控菜单的命令与事件 |
| `menu.rs`、`menu/viewport.rs` | 菜单项、键盘导航、命中区域、滚动范围与定位 |
| `menu/popup.rs`、`menu/popup/tracking.rs` | 弹窗层级、消息循环、子菜单切换与关闭 |
| `menu/popup/window.rs`、`menu/popup/window/` | 单个弹窗的窗口消息、输入处理、动画与绘制提交 |
| `render/mod.rs`、`render/redraw.rs` | 协调帧绘制、更新区域和设备资源释放 |
| `render/viewport.rs`、`render/icons.rs` | 缓存网格、可见项目和已上传位图，限制每帧上传数量 |
| `render/chrome.rs`、`render/header.rs`、`render/tabs.rs`、`render/tabview.rs` | 颜色、背景、标题、标签栏和过渡动画 |
| `render/items.rs`、`render/list.rs` | 网格与列表、项目反馈、列布局和滚动条 |
| `render/formats.rs`、`render/ink.rs`、`render/text_layer.rs`、`render/text_layer/gpu.rs` | 字体、自动调色、独立文字层与 GPU 绘制 |
| `render/flyout.rs`、`render/flyout/ink.rs` | 菜单布局测量、背景、文字和图标 |
| `window/input.rs` | 指针、命中、网格、滚动条与拖动预览计算 |
| `window/interaction.rs` | 图标拖动状态、预览释放和目标身份解析；原生捕获及事件分派仍由窗口入口协调 |
| `window/scheduling.rs` | 延迟回调队列、执行和取消 |
| `window/hit_tests.rs` | 窗口层级与命中回归测试 |
| `control/content_layout.rs` | 合并已保存与计划内位置，构造只读布局上下文并分发操作 |
| `control/content_layout/measurement.rs` | 内容计数、文件夹就绪快照、网格尺寸和查询结果 |
| `control/content_layout/fitting.rs` | 单个面板内容适配与工作区边界限制 |
| `control/content_layout/snapping.rs` | 相对面板吸附、对齐及碰撞校验 |
| `control/content_layout/arrangement.rs` | 多列排列、共享窗口去重及工作区容量校验 |
| `control/content_layout/tests.rs` | 布局与无写入回归测试，保留原测试模块路径 |
| `composition/recovery.rs` | 绘制失败时释放窗口资源、有限延迟重试及错误去重 |
| `canvas.rs`、`fonts.rs` | 组合语言、字体偏好和界面开关，交给 `luciddesk_ui::canvas` 与 `font_catalog` |
| `composition.rs`、`native_graphics.rs` | 管理应用图形生命周期与呈现，使用 `luciddesk_window::composition` 的交换链目标和内容层 |
| `frame_clock.rs`、`window/common.rs` | 帧消息编号、面板窗口行为与共享窗口工具的适配 |
| `scrollbar.rs`、`dropdown.rs` | 将面板布局和菜单条目交给 `ScrollTrack` 与 `DropdownModel`，处理窗口和绘制 |
| `assets.rs`、`scaled_icons.rs` | 选择图标尺寸、复用 CPU 缓存，调用 `luciddesk_shell::icons` 解码与缩放 |
| `snap.rs` | 读取吸附间距，转换 Win32 坐标和调整边，调用 `luciddesk_core::snap` |
| `recovery.rs` | 备份任务调度、确认与状态显示，调用 `luciddesk_storage::history` 管理文件 |
| `diagnostics/render.rs` | 显式启用的渲染日志 |
| `settings/` | 主设置与单面板设置、自动分类编辑和预览、插件设置页及窗口生命周期 |
| `tooltip.rs` | 为 `luciddesk_ui::tooltip::Tooltip` 提供应用字体与系统主题回退 |
| `crates/luciddesk-ui/src/native_edit.rs` | 面板重命名、搜索和设置输入框共用的 Win32 编辑辅助 |
| `hybrid/classification.rs`、`hybrid/organize.rs` | 新增图标的自动分类、规则匹配预览、一键整理预览和撤销 |

## 目录约定

`window/`、`control/`、`settings/` 等使用目录内的 `mod.rs` 作为入口。`tabs.rs`、`shell_menu.rs` 等使用同名目录组织子模块。共享画布与缓存的离屏测试位于 `crates/luciddesk-ui/src/canvas/`。本目录的 `canvas/tests.rs` 覆盖应用字体、回退与退出清理，`composition/animation_tests.rs` 覆盖交换链回读、测试像素上传和窗口合成。`pane/mod.rs` 按应用状态、内容配置、窗口交互、渲染资源分组声明模块；独立且没有子模块的小文件保留在顶层。

```text
pane/
├── mod.rs              # 组合入口与共享状态
├── backdrop/mod.rs     # 面板材质宿主、首帧等待与电源通知
├── control/mod.rs      # CLI 控制入口，与计划及布局实现相邻
├── events/mod.rs       # UI 事件分发
├── folder/
│   ├── mod.rs          # 文件夹面板入口
│   └── tests.rs        # 文件夹回归测试
├── hybrid/mod.rs       # 桌面同步与后台调度入口
├── menu/shadow.rs      # 文件菜单阴影窗口和滑入配合
├── render/
│   ├── mod.rs          # 帧协调与资源生命周期
│   ├── viewport.rs     # 网格与图标驻留范围
│   ├── text_layer.rs   # 独立的文字层
│   ├── text_layer/
│   │   └── gpu.rs      # 局部变色与 Direct2D 回退
│   └── tests.rs        # 绘制回归测试
├── search/host.rs      # 搜索窗口与消息分派
├── settings/mod.rs     # 设置组合入口
├── theme/sampling.rs   # 局部背景采样与自动字色
├── wallpaper/mod.rs    # 静态壁纸、动态捕获和帧调度
└── window/
    ├── mod.rs          # 原生窗口入口
    └── messages.rs     # 消息顺序与分派
```

窗口背景策略在 `crates/luciddesk-window/src/composition/host.rs`。面板和弹窗共用 [`materials/`](../../crates/luciddesk-window/src/materials/mod.rs) 中的配方、画刷和回退规则。[`VisualTree`](../../crates/luciddesk-window/src/composition/tree.rs) 负责窗口合成、圆角与动画。窗口库的 `materials/glass/` 负责高光、预览计算和 GPU 折射。面板收集壁纸、选择来源并处理首帧等待。上图省略了部分子模块。绘制回归测试按 `pane::render::tests::` 筛选，材质测试见[背景材质与主题](mica-materials.md#验证)。

## 所有权约束

- 窗口层只提交事件，不直接写数据库；保存和回滚保留在事件及控制层。
- 菜单、Shell 调用、窗口销毁可能同步处理其他窗口消息。先复制所需 ID、路径或窗口句柄，再释放 `PaneApp` / 模型借用。
- 回调队列先取出任务，再调用或释放捕获对象；任务执行、任务析构都可能再次访问队列。
- 关闭窗口时先从应用状态取出窗口，再释放状态借用，最后销毁原生窗口。
- 不为了消除借用冲突而静默丢弃事件；保留明确的重试、错误和回滚语义。

普通面板和映射文件夹先准备隐藏窗口，并在需要时注册拖放。准备成功后保存工作区，再由 `PreparedView::publish` 显示窗口、登记视图。准备或保存失败时，恢复原工作区并释放本次创建的窗口、拖放注册和文件夹源。搜索面板保留已保存的配置，重试时复用原面板 ID。

同一次重排用 `ShellIdentityIndex` 查询桌面项，跨面板移动的源和目标可以复用该索引。索引只在桌面项身份和清单顺序不变的批次内有效。替换桌面清单前，紧凑布局按现有顺序直接重编号，固定网格和自由布局保留原位置。

图标拖动通过 `ItemDrag` 集中保存按下位置、偏移、身份和预览。结束预览时保留身份，供鼠标释放后重新定位项目；显式取消和 OLE 交接清除身份。`ReleaseCapture` 可能同步触发捕获丢失消息，不能把身份清理合并到所有取消路径。

`GroupModel::apply_options` 统一网格变化后的模型更新，调用方传入原选项及滚动策略。UI 预览和直接设置保留横向位置，加载设置时重置双轴。列表视图保持滚动和悬停状态。持久化、窗口失效通知与失败回滚仍由各入口负责。

后台保存只读取工作区中已提交的全局网格、圆角和材质。视图刷新和切换标签时通过 `PaneApp` 的可见选项合并 `AppearancePreview` 和单面板覆盖值。拖动结束只合并本次调整的字段，保存失败时恢复显示。手势边界见[设置页公共组件](settings-components.md#窗口与交互生命周期)。

搜索通过查询代次和单次请求的取消标记过滤过期结果。同一代次内，主动翻页也可以取代后台检查。续页与已加载结果重叠一行，边界不匹配时先停用旧结果操作，再从头加载。

控制计划的 `PreparedAction` 区分工作区、设置和运行时操作，各自保存提交所需数据。提交失败保留计划供重试；成功后转换为无负载的 `Applied`，仅保留拒绝重复提交所需的公共信息，异步执行数据转交回执。

## CLI 布局边界

内容布局入口只读取一次显示器布局，再覆盖同一计划中尚未提交的位置。各布局算法接收同一个只读 `LayoutContext`，返回 `Operation::Geometry`，不持有数据库对象、不执行保存，也不修改工作区。现有控制计划层继续负责验证、提交和失败处理。

内容测量独立于放置算法；修改图标网格或文件夹就绪判断时从 `measurement.rs` 入手，增加放置方式时增加对应算法并接入入口分发。保持校验与错误顺序，尤其是文件夹快照、标签共享窗口、负坐标和分数 DPI。

## 后续拆分原则

超过 500 行的文件或超过 100 行的函数值得人工检查。拆分时按职责划分，保持消息顺序、帧状态和资源释放顺序可验证。原生消息协调见 `window/messages.rs`，搜索窗口入口见 `search/host.rs`。

## 验证控制层

```powershell
cargo test -p luciddesk --bin luciddesk --locked --offline pane::control:: -- --test-threads=1
python tools/validation/test-control-ci.py --offline
```

第一条命令在同一进程内串行运行控制层默认测试。第二条按脚本定义的前缀筛选多组用例，纯逻辑用例中的一部分合并执行，其余逐项启动独立进程。它不覆盖全部 `pane::control::`，例如 `pane::control::integration_tests::` 不在脚本的 `FILTERS` 中。

涉及窗口层级、焦点或桌面全局状态的测试应按[验证指南](validation.md)中的条件单独运行。明确标为 `ignored` 的项目需另行验证。若遇到依赖执行顺序的失败，记录整组结果，再用完整测试名配合 `--exact` 独立复测。以往的访问冲突和复测范围见[控制层串行测试记录](validation-history.md#控制层串行测试记录)。
