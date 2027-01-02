# 绘图与绑定

本文说明窗口内容如何绘制、提交和释放，以及两套 Windows Rust 绑定之间的接口边界。背景效果的参数与回退见[背景材质与主题](mica-materials.md)，缓存预算见[内存与资源优化](memory-optimization.md)。

## 实现入口

| 入口 | 职责 |
| --- | --- |
| `app/src/pane/window/messages/drawing.rs`、`render/mod.rs` | 处理绘制消息，协调帧、动画和设备资源 |
| `app/src/pane/search/host/graphics.rs`、`search/drawing.rs`、`search/drawing/` | 处理搜索窗口图形资源、对比度与可见结果绘制 |
| `render/viewport.rs`、`render/redraw.rs` | 计算可见项，判断何时允许局部重绘 |
| `render/chrome.rs`、`render/header.rs`、`render/tabs.rs` | 绘制背景、边框、标题、标签栏和合并预览 |
| `render/items.rs`、`render/list.rs`、`render/icons.rs` | 绘制网格与列表，按预算上传图标 |
| `render/formats.rs`、`render/ink.rs`、`render/text_layer.rs` | 准备字体和字形，按壁纸亮度更新文字层 |
| `app/src/pane/render/flyout.rs`、`render/flyout/ink.rs` | 菜单列宽、背景、文字、符号与彩色图标 |
| `crates/luciddesk-ui/src/canvas.rs`、`canvas/brushes.rs`、`canvas/cache.rs` | 绘制与裁剪作用域、画刷、文字布局、阴影及圆角几何缓存 |
| `crates/luciddesk-ui/src/canvas/color_text.rs`、`canvas/svg.rs` | 彩色文字、混排 emoji 和菜单 SVG |
| `crates/luciddesk-ui/src/font_catalog.rs`、`canvas/fallback.rs` | 字体目录、候选筛选和按线程复用的 DirectWrite 回退表 |
| `app/src/pane/composition/recovery.rs` | 普通/文件夹、搜索与设置窗口的有限失败重试 |
| `app/src/pane/canvas.rs` | 传入当前语言的默认字体、字体版本和彩色字形开关，协调控件重绘 |
| `crates/luciddesk-window/src/composition/target.rs` | `SwapTarget` 绑定、调整和释放交换链缓冲区，`Offscreen` 提供离屏绘制和像素读回 |
| `crates/luciddesk-window/src/composition/device.rs` | 选择渲染设备，创建同一适配器上的 D3D11 设备、Direct2D 上下文与 DXGI 交换链 |
| `app/src/pane/settings/graphics.rs` | GPU 加速开关、渲染 GPU 选择和实际设备状态 |
| `app/src/pane/composition.rs` | 窗口 Surface、交换链、尺寸调整与呈现重试 |
| `app/src/pane/native_graphics.rs` | 应用图形偏好、设备回退日志、DWM 属性与图形资源退出顺序 |
| `crates/luciddesk-window/src/composition/layer.rs` | DirectComposition 设备缓存与内容层 |
| `crates/luciddesk-window/src/visibility.rs`、`geometry.rs`、`frame_clock.rs` | 隐藏窗口、首帧前的显示控制、窗口坐标与帧调度 |
| `crates/luciddesk-window/src/composition/tree.rs`、`tree/motion.rs` | 共享视觉树、内容层、圆角遮罩与几何裁剪、透明度和滑入动画 |
| `crates/luciddesk-window/src/composition/readback.rs` | BGRA 纹理回读、按行跳过驱动填充、映射生命周期 |
| `crates/luciddesk-window/src/materials/` | 效果图、材质配方、策略回退、线程资源缓存与背景过渡 |
| `crates/luciddesk-window/src/materials/glass/` | 玻璃边缘、缩略图采样、画刷与 D3D11 折射管线 |
| `app/src/pane/backdrop/`、`wallpaper/`、`theme/sampling.rs` | 面板材质选择、首帧等待、壁纸来源、捕获与文字对比度 |
| `app/src/pane/settings/host/`、`settings/window_host.rs`、`settings/painter.rs`、`settings/painter/` | 设置窗口消息、首帧、最小化恢复、绘制及材质编辑 |
| `crates/luciddesk-ui/src/dialogs/host/` | 消息与更新对话框的前景绘制、背景窗口和圆角处理 |
| `crates/luciddesk-shell/src/icons.rs`、`icons/` | Shell 图标、缩略图、系统快捷方式叠加图标、WIC 转换和缩放 |
| `app/src/pane/assets.rs`、`scaled_icons.rs` | 选择请求分辨率和保留尺寸，在同一线程共享缩放后的 CPU 像素 |

## 绘制边界

菜单使用独立的渲染器。每一级弹窗在创建时测量一次行标签和快捷键列宽，后续悬停和滚动复用该级布局。子菜单共享根菜单的字体格式，各窗口独立持有绘制缓存。文字与符号可以参与阴影绘制，彩色位图和 SVG 在最后一遍绘制。

Win11 文件菜单加载系统浅色 SVG 时，在内存中将 `#FAFAFA` 的底层填充改为透明，再缓存处理后的图标。轮廓、蓝色徽标上的白色符号、深色 SVG 和扩展提供的图标保持原样。

菜单首次绘制 SVG 时才查询 `ID2D1DeviceContext5`。同一窗口按图标源的 `Arc` 身份与视口大小缓存最多 32 份已解析文档，移动或改变透明度时复用。绘制上下文或缩放变化时清空缓存。系统不支持 SVG 或文档解析失败时使用菜单原有的符号回退。

面板使用 `windows::canvas` 提供的几何、颜色、画刷、位图和绘制上下文。`luciddesk_ui::canvas` 通过 DirectWrite 创建可返回错误的文本格式和布局。`luciddesk_ui::controls::Canvas` 是控件使用的绘制接口，设置页和通用对话框各自实现该接口。

`canvas::DrawPass` 管理绘制生命周期与错误，并解引用到 Canvas 的 `DrawingSession`。它保留以下当前实现所需的原生操作：

- 轴对齐裁剪及失败退出时的裁剪栈清理。
- 透明合成目标上的灰度文字抗锯齿。
- 显式 BeginDraw/EndDraw 与错误传播。
- 文本省略号裁剪。
- 离屏目标绑定及像素读回。

`composition::Surface` 管理交换链与内容呈现。Windows 10 的桌面面板使用分离的合成树，Windows 11 优先让内容与背景共享 WinRT 视觉树。共享树创建失败时可回退到独立内容层。面板、搜索、菜单和设置共用 Surface 接口，按客户区尺寸创建交换链。

消息和更新对话框保留 Win32 窗口与原生子控件。`crates/luciddesk-ui/src/dialogs/host/render.rs` 使用软件 Direct2D 渲染目标绑定 Win32 提供的设备上下文（HDC），用 DirectWrite 排版并绘制自绘区域。可选择文字的 `EDIT` 和更新说明的 RichEdit 保留原生文本交互，仍有字体、控件背景画刷等 GDI 资源。独立材质背景见[背景材质与主题](mica-materials.md#主题局部控件与预览)。

## 一帧的绘制与提交

桌面面板的一帧经过以下步骤。

1. 窗口处理 `WM_PAINT`，取得更新区域、模型、客户区尺寸和 DPI。
2. `Surface::try_begin_frame` 检查呈现重试期限。允许绘制时调整交换链尺寸并返回上下文，等待期间保留待执行的刷新。
3. `Renderer::paint_surface` 检查文字层是否可复用。需要绘制内容时，`paint_to` 同步视口和动画，合并更新区域，由 `canvas::draw_cached` 进入统一的 `draw_inner` 绘制作用域，配对调用 `BeginDraw` 和 `EndDraw`。
4. `Surface::end_pane_frame` 提交内容，`end_text_frame` 按需提交独立文字层。切入独立文字层时，先提交文字首帧，成功后再提交不含文字的内容帧。切回内容层绘制文字时，等含文字的内容帧提交成功后再移除独立文字层。搜索窗口由 `Drawing::paint` 提交，返回值区分已经绘制和暂缓绘制。

共享合成树上，符合条件的实时壁纸面板可以保存字形位置、裁剪范围和 DirectWrite 布局。仅有调色变化、更新区域被待调色区域覆盖、悬停项和视口仍一致时，才允许跳过内容层。尺寸、DPI、设备、字体、项目或图像版本变化会触发内容重绘。移动、缩放、编辑及自由布局等场景使用单层绘制。

`render/text_layer/gpu.rs` 为非重叠的字形生成亮、暗两套掩码，后续局部变色复用掩码。布局重叠、超过 128 个绘制项、目标超过 1,048,576 像素或 GPU 路径不可用时，按原绘制次序使用 Direct2D。完整布局更新会丢弃旧掩码。

文件名的阴影采样会复用掩码生成时记录的 DirectWrite 行基线。非整数缩放下，两行文字的基线可能落在不同的小数像素位置，着色器会分别对齐每行的阴影。若标签上方有空隙，掩码会额外保留一行物理像素，让重音符号等越过上边界的笔画仍能投下阴影。实际绘制仍裁剪到原来的文字范围。

`finish` 会清空裁剪栈并传播 `EndDraw` 错误。绘制中途返回错误时，`Drop` 同样清理裁剪和结束绘制，但析构中的 `EndDraw` 错误不会再次返回。因此，正常路径应显式调用 `finish`；结束绘制与成功呈现是两个不同步骤。

普通和文件夹面板通过 `render/redraw.rs` 记录刷新范围。仅悬停项目变化时，窗口请求刷新新旧单元格的外接矩形。绘制时把 `WM_PAINT` 的更新区域与上一帧仍在渐变的项目范围合并，按物理像素向外取整并裁到客户区。滚动、缩放、切换视口和后续图标上传会触发完整绘制。

多标签面板的标签动画和栏内拖动通过 `Redraw::include_header` 请求重绘整条标题栏。下沿与分隔线和正文裁剪边界对齐到同一物理像素。只有一个标签时回退到整帧绘制。正文也需要更新时，合并两处的刷新范围。

[文字层](../../app/src/pane/render/text_layer.rs)用 `header_len` 记录标题文字在绘制序列中的范围。更新标签栏时，`replace_header` 和 `finish_header` 替换这部分记录并保留正文。裁剪区域完全位于标题栏内时只绘制标题文字。切换到其他页时仍需绘制新页的内容。

自动调色在 `render/ink.rs` 中分别保存亮度采样范围和实际绘制范围。例如列表文件名可能只采样前 160 DIP，变色时仍需刷新整段文字。字色、分色位置或自动阴影变化时，把受影响区域连同阴影和像素对齐余量合为一个矩形。渐变期间逐帧记录仍在动画中的区域。若窗口收到绘制消息后又有新采样，提交前会再次合并刷新范围。未相交的标题、按钮、单元格和图标可以跳过绘制。首次获得或失去壁纸样本时刷新整帧。

只有自动调色需要后续帧时，`Redraw::Ink` 使用单次窗口定时器。目标间隔按运动类型分两组：分色线滑动与字色渐变（`Edge`/`Tone`）空闲为 16 毫秒、繁忙为 33 毫秒；阴影变化与保持（`Shadow`/`Hold`）空闲为 24 毫秒、繁忙为 50 毫秒。多个区域同时变化时按时效优先级合并（`Edge` > `Tone` > `Shadow` > `Hold`），优先采用 `Edge`/`Tone` 组的较短间隔。非阻塞提交暂时无法完成时，后续 300 毫秒窗口内采用上述繁忙间隔，交换链仍按原有逻辑重试。窗口收到新样本时只允许提前已有的绘制计划。悬停、滚动和拖动不等待文字定时器，交互帧会合并待更新的文字范围。窗口隐藏、销毁或动画结束时不保留文字定时器。

完整帧使用 `Present`。局部帧先在 Direct2D 设置裁剪，再清空并重画矩形内的背景、交叠项目和滚动条，最后用同一矩形调用 `Present1`。交换链会轮换缓冲区，因此矩形内每个像素都要重新绘制。两种提交都使用 `DXGI_PRESENT_DO_NOT_WAIT`。队列繁忙时返回 `Ok(false)`。常规提交安排单个 16 ms HWND 定时器，按最新状态重画完整帧。若只有独立文字层在局部提交，且仍允许局部呈现，`render/text_layer.rs` 会把未提交的矩形合并回待刷新区域，由调色定时器重试，避免连带重画内容层。局部提交遇到其他错误时，当前 Surface 停用局部提交并请求整帧重画。完整提交继续失败时交给 `PaintRecovery` 处理。

等待常规呈现重试期间，`try_begin_frame` 跳过光栅化。定时器提前到达时会按剩余时间重新安排，避免丢失最后一次刷新。16 ms 是队列繁忙后的等待间隔，不是固定 60 FPS 限制，也不是实际显示延迟保证。

菜单首帧准备后仅在状态变化时失效；透明度不变时不提交合成更新。设置窗口的运行状态轮询仅在状态改变时请求重绘。无变化时不主动连续绘制，系统材质合成的开销另计。

## 设备与资源生命周期

UI 线程复用 D3D/D2D 设备，同一 DXGI 设备还复用 DirectComposition 设备，各窗口保留独立交换链与视觉树。合成设备缓存保留 COM 身份引用；图形设备变化时替换缓存，已有窗口仍持有自己的引用。

`gpu_device()` 复用缓存前检查设备移除状态，失效时重新创建设备。普通/文件夹、搜索和设置窗口通过 `PaintRecovery` 处理绘制错误：释放当前 Surface 或 Drawing，在 100、250、1000 ms 后最多自动重试三次。窗口错误不再直接触发全程序退出；重试用尽后停止自动调度，后续外部重绘仍可尝试恢复。菜单不走这个窗口恢复封装。

恢复定时器与呈现背压定时器使用不同 ID，避免 Surface 析构取消恢复任务；提前到达时重新安排剩余等待。实际绘制并成功返回后重置失败次数，暂缓绘制不重置。每段连续失败首次记录 ERROR，正常绘制不启动恢复定时器或增加日志；这不是驱动设备重置已通过实机验收的保证。

图形资源按“窗口与渲染器 → 图形线程缓存 → OLE/COM apartment”的顺序释放。`GraphicsLifetime` 显式清理缓存，不依赖进程退出时的 TLS 析构；见[启动与退出](architecture.md#退出与异常终止)。

图标文字在同一 UI 线程复用字体格式、行高和最多 1024 份 DirectWrite 布局。退出时由 `GraphicsLifetime` 在 COM 关闭前释放这些引用。图标网格中每行内容不超过单元格高度，计算页容量和滚动上限时最多只测量底部未放满的行与最后一行。普通绘制不读回整帧像素，Shell 拖拽图像和离屏回归测试按需读回。拖拽标签的阴影以字形透明度为输入，用零边界和两块交替使用的缓冲区处理模糊，结果写回原 BGRA 像素。

## GPU 加速与渲染 GPU

在 **设置 → 通用 → 图形** 中，“GPU 加速”默认开启，“首选 GPU”默认选“自动”，由 Windows 选择显卡。切换立即生效，开关下方显示实际设备和回退状态。关闭后隐藏显卡选择，保留已保存的显卡。

| GPU 加速 | `graphics.mode` | 主窗口与面板 | 独立监控窗口 |
| --- | --- | --- | --- |
| 开启（默认） | `auto` | 优先使用硬件 | 优先使用 WARP，失败后尝试硬件 |
| 关闭 | `software` | 使用 WARP | 使用 WARP |
| 开启（通过配置或 CLI 指定） | `hardware` | 优先使用硬件 | 优先使用硬件 |

- 选择指定显卡后，硬件绘制会先尝试该设备，失败后尝试系统默认设备。硬件不可用时回退到 WARP。DWM 和系统材质仍由 Windows 合成。
- 显卡列表通过 DXGI 枚举并排除软件适配器。优先保存物理设备的 PnP 标识，驱动未提供标识时使用硬件型号信息与同型号序号。窗口仅缓存标识和名称，在显示器或设备发生变化时刷新列表。
- 更改设置会清除旧设备及关联的纹理缓存，现有窗口在下次绘制前释放旧表面。窗口句柄与工作区保持不变。退出时先关闭合成器，再释放线程的 COM 环境。
- 调试时可在启动前设置 `LUCIDDESK_RENDERER=warp` 强制使用 WARP。移除环境变量并重启后恢复已保存的选择。该覆盖不会修改配置。

## 资源与刷新

- `canvas::Brushes<N>` 为每个渲染器保存固定画刷数组。桌面面板有 15 项，搜索窗口有 13 项，设置窗口按窗口和控件调色板的长度分配。颜色变化时仅调用 `set_color`，上下文变化时重建。每份 `FrameCache` 另保留至多 64 个动态纯色画刷、64 个符号布局、16 个渐变画刷、512 个文字布局及一个圆角裁剪几何。文字阴影位图同时受 192 项和 8 MiB 的上限约束。
- 设置页应用图标每个上下文只上传一次，重复绘制与主题切换复用位图；离开含图标的页面时释放，下次显示或更换上下文时重新上传。材质预览继续使用独立缓存。
- 只有选中或悬停的图标计算选区；命中测试仍按实际选区计算。标题保持既有省略号滞回规则，尺寸不变时不重设布局。`luciddesk_ui::canvas` 的 `color_text.rs` 只对单行混排的 emoji 做像素对齐。普通文本跳过簇分析，多行文字保留 DirectWrite 的原生基线。
- 每帧最多上传 8 张图标位图。预算用尽时优先沿用已有位图，否则按项目设置显示占位图并请求下一帧。GPU 缓存保留可见图标，并在视口相邻区域最多额外保留 64 张已上传位图。不会提前上传隐藏图标。
- `scaled_icons::Scaler` 在首次需要缩放时创建 WIC 工厂。相同尺寸直接共享原始像素。缩放结果在同一绘图线程内共享，按最近使用顺序淘汰，最多 128 项和 2 MiB。缓存键包括源图像身份和目标物理尺寸，弱引用仅保留源分配的身份。更换图像后旧结果无法命中，维护或插入需要腾出空间时清理失效源。不同绘图上下文独立管理 COM 位图。

首次盘点期间，`hybrid/icons.rs` 可预热最多 64 个文件系统图标。常规桌面图标加载每批最多 32 项，同一会话仅允许一个在途批次，每批最多四个 Shell STA；刷新线程与初次加载批次不同时启动。批次完成后接续下一批，不等待下一次一秒维护。文件夹加载保留自身的三工作线程与有界结果通道。窗口刷新在复制文件夹项目、名称、元数据和图像 Arc 前先比较借用的快照，无变化时跳过复制。

## 绑定互操作

应用的本地类型化绑定、Canvas 和 DComp 共享 `windows-core` 0.101.0。DWM 使用生成的原始 Win32 声明。面板、搜索和下拉勾选图标优先通过 `fonts.rs` 和 `luciddesk_ui::icon_font` 使用内嵌的 LucidDesk Fluent 字体。回退到系统图标字体时共用 `windows-text` 格式创建入口，生成的格式交给现有 DirectWrite 布局。格式创建发生 panic 时重试 DirectWrite 以保留 HRESULT 错误，彩色文件夹图标失败时沿用单色图标。分隔符省略号、按字符范围配置的字体回退及 UTF-16 命中索引继续使用 DirectWrite。系统监控使用 `windows-text` 排版和测量，绘制通过 Direct2D 使用宿主的画布和裁剪。

系统字体查询和拖动手柄的内嵌字体由 `windows-text` 的 `FontCollection` 管理。内嵌字体集合按需加载一次，设置窗口持有各自的布局。图标字体选择仍通过 DirectWrite 批量检查应用用到的私用区字形，避免逐字查询。

Canvas 的 `Result` 可直接用 `?` 传播，保留原始错误和 HRESULT。应用通过 `native_graphics` 管理 DWM 属性和设备偏好，通过 `luciddesk_window::composition` 创建合成层。

| 入口 | 用途 |
| --- | --- |
| `Layer::new()` | 借用 `IDXGIDevice` 和 `IDXGISwapChain1` 构造内容层 |
| `set_attribute()`、`extend_frame()` | 设置 DWM 属性与客户区扩展 |

`DrawPass` 直接借用已有的 D2D 上下文、画刷和 DirectWrite 布局。需要不同的接口时才查询 COM。等宽数字使用生成的 `IDWriteTypography::AddFontFeature` 和 `DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES`。

## 生成绑定

`tools/windows-bindings` 是独立工具。`winapi.txt` 和 `winapi-sys.txt` 分别筛选带类型的 Win32、COM、WinRT API 和原始 Win32 API。输出位于 `crates/luciddesk-winapi` 与 `crates/luciddesk-winapi-sys`，工作区分别以 `windows`、`windows-sys` 为依赖别名。第三方 crate 仍使用自己声明的依赖版本。

工作区为 `luciddesk-winapi-sys` 启用 `std` 特性。向 Win32 传递以 NUL 结尾的 UTF-16 文本时，字面量可用 `windows_sys::w!` 直接获取只读指针。运行时字符串、Windows 路径和需要可写缓冲区的文本使用 `windows_sys::wide`。它保留原始码元和内嵌 NUL，调用方需保证缓冲区在原生接口使用期间有效。按长度传输的缓冲区仍遵循各自的协议。

三套绑定均使用 `windows-bindgen` 0.104.0。Win32 通用绑定读取固定版本的 Windows 元数据，使用上游的包式兼容投影，再把过滤出的命名空间合并为独立的 Rust 文件。DWM 复用 `luciddesk-winapi-sys` 的原始声明。DComp 输出位于 `crates/luciddesk-window/src/composition/bindings/`。在 `dcomp.txt` 中按生成后的方法名选择 `IDCompositionEffectGroup::SetOpacity2`，只引入接受 `f32` 的重载。WIC 和 DirectWrite 的缓冲区通过切片传入，Shell 菜单和 OLE 拖放保留带状态的成功 HRESULT。

不要手工修改生成结果。变更 API 清单后重新生成并运行 `--check`；命令见[构建与验证](build.md)。生成器不参与每次应用构建，API 清单、工具锁文件和生成源码应保持一致。

## 材质与动画

面板折叠、滚动条、面板与搜索窗口的淡入淡出及控件动画通过 `luciddesk_window::frame_clock::FrameTimer` 请求帧。`pane/frame_clock.rs` 只绑定应用的帧就绪与时钟失败消息编号。每个 UI 线程共享一个等待桌面合成时钟的后台线程，空闲时阻塞在请求队列上。UI 线程处理通知后才请求下一帧，按实际经过的时间采样。动画期间的 100 ms 定时器用于恢复被嵌套消息循环吞掉的通知。合成时钟不可用时回退到窗口定时器。帧调度与背压恢复分别由 `luciddesk_window::frame_clock` 和应用的 `pane::composition` 下的测试覆盖。

背景使用 Windows.UI.Composition 与 HWND 桌面互操作。`luciddesk_window::materials` 提供效果图、画刷、遮罩切换和过渡。面板与对话框共用 `composition::VisualTree`。面板宿主提供内容交换链和壁纸输入，窗口库合成边缘和折射帧。对话框宿主同步独立背景窗口。高级效果关闭或进入节电模式时，面板上的亚克力、液态玻璃、Mica 和 Mica Alt 回退为不透明主题底色，保留用户配置。策略恢复后重新应用效果。创建对话框背景时也检查相同策略。不同背景源的重试顺序见[背景材质与主题](mica-materials.md#系统策略与回退)。

菜单在交换链接收首帧后才显示。液态玻璃菜单和 Windows 10 菜单还会等待合成提交，最长 250 毫秒。窗口隐藏期间若首帧被推迟，菜单定时器会重新请求绘制。若一秒内始终未能提交首帧，则取消本次弹出。菜单淡入、文件菜单阴影和子菜单滑入均在首帧准备后启动。

桌面隐藏与恢复复用 `pane/visibility.rs` 的 160 ms 透明度过渡：淡出完成后隐藏 HWND；若在淡出途中恢复，从当前透明度反向到 1，取消旧的隐藏终态。内容和背景材质一起应用透明度，搜索编辑框同步更新；关闭系统动画或无法启动动画时直接完成切换。最小化窗口保留原有最小化状态。

这些操作仍受 UI 消息循环调度，不代表已经实现独立合成线程动画。窗口可见、淡入完成和系统背景采样完成是三个不同时间点；检查恢复闪烁应按 [Hook 验证指南](hook-validation.md)采集像素，而不是只检查 `IsWindowVisible`。

## 设置窗口首帧、最小化恢复与置前

设置窗口优先在同一 WinRT 视觉树中组合材质与交换链，共享树创建失败时使用独立内容层。Windows 11 上先使用 `DWMWA_CLOAK` 隐藏画面，再以不激活方式显示窗口。若交换链暂时无法接收首帧，窗口会等待重绘成功，再通过 `RequestCommitAsync` 确认合成提交。液态玻璃按最终尺寸和圆角创建。启用动画时，窗口在隐藏期间提交玻璃与内容共用的淡入动画，待提交完成后再解除隐藏并激活。

Windows 11 的隐藏路径对首帧绘制和合成提交分别最多等待一秒。Windows 10 使用不透明背景，先在窗口未显示时准备首帧，提交等待复用 `FirstFrame` 的 250 毫秒上限。若显示前发生渲染错误或设备重建，窗口会丢弃旧的提交状态，等待新资源完成首帧。创建定时器失败时直接显示，避免窗口永久不可见。系统背景采样的完成时间可能因驱动而异。可在交互桌面运行 `cargo test --locked -p luciddesk --bin luciddesk glass_settings_cold_open -- --ignored --test-threads=1`，逐帧检查首次打开和释放图形资源后重开的标题栏与内容区。

窗口最小化时，DWM 会保留当时的合成画面。使用实时背景的设置窗口在收到 `SIZE_MINIMIZED` 后暂时禁用原生过渡，避免回放旧背景。恢复时先用 `DWMWA_CLOAK` 隐藏画面，按当前窗口层级重新绘制，等新的帧被接受后复用首次打开的合成提交流程。系统允许动画时，材质和内容一起淡入。恢复完成时由系统管理焦点。再次最小化会取消未完成的显示任务。纯色和不透明回退背景保留原生动画。

已经显示的设置窗口被遮挡后重新置前时，DWM 也可能沿用旧的 `HostBackdrop` 采样。窗口收到 `WM_WINDOWPOSCHANGING` 时，仅在使用该背景源、位置和尺寸保持不变且即将越过遮挡窗口时临时隐藏合成画面。收到 `WM_WINDOWPOSCHANGED` 后，等待 DWM 完成一次合成再恢复显示。若置前被取消，已投递的 `FINISH_RAISE` 消息负责恢复。部分遮挡时，原本可见的区域可能透出一帧后方画面。

单面板设置窗口和全局设置窗口使用相同的应用主题和窗口材质。“外观”组中的“主题与材质”页按目标面板的主题和材质绘制预览。两项可分别选择“跟随全局”。

可在交互桌面运行 `cargo test --locked -p luciddesk --bin luciddesk -- --ignored --test-threads=1 glass_settings_cold_open settings_reopen_over_changed_background`，逐帧检查液态玻璃冷启动和系统命令还原，以及亚克力和液态玻璃在红蓝背景之间切换时的恢复、重开及部分遮挡后置前画面。

## 纯色背景

`Backdrop::Solid` 保存 RGB 和背景不透明度，通过 `CompositionColorBrush` 绘制并复用内容与圆角。拖动滑块时更新视觉，松开后保存配置；全局默认值写入 `config.toml`，面板独立覆盖写入工作区数据库。

## 验证

在已准备好构建环境的 Windows 终端中运行以下针对性测试，环境配置见[构建与验证](build.md)。涉及 HWND、COM、D3D 或 WIC 的测试应在可用的 Windows 桌面环境中执行。

以下每条命令单独启动测试进程，部分命令会在同一进程中运行多项测试。扩展检查时先用 `-- --list` 核对名称，再逐项执行；整组串行通过不能由单项通过推断。

```powershell
# 悬停范围、交叠图标及多种 DPI 下局部与整帧像素一致性
cargo test -p luciddesk --bin luciddesk pointer_requests_only_changed_cells --locked --offline -- --test-threads=1
cargo test -p luciddesk --bin luciddesk item_redraw_matches_full_frames --locked --offline -- --test-threads=1

# 壁纸变色时的局部帧、动画和采样变化
cargo test -p luciddesk --bin luciddesk wallpaper_regions_match_full_frames --locked --offline -- --test-threads=1
cargo test -p luciddesk --bin luciddesk ink_animation_preserves_damage --locked --offline -- --test-threads=1

# 画刷复用、变色像素和上下文切换
cargo test -p luciddesk --bin luciddesk palette_reuses_brushes_recolors_pixels_and_rebuilds_for_a_new_context --locked --offline -- --test-threads=1

# 错误恢复上限与失效资源释放
cargo test -p luciddesk --bin luciddesk failed_resources_are_dropped_and_retries_stop_until_external_redraw --locked --offline -- --test-threads=1
cargo test -p luciddesk --bin luciddesk early_callback_preserves_wakeup_and_deferred_frames_do_not_reset_recovery --locked --offline -- --test-threads=1

# 搜索背压与设置图标上传复用
cargo test -p luciddesk --bin luciddesk deferred_search_frame_keeps_pending_redraw_until_it_is_painted --locked --offline -- --test-threads=1
cargo test -p luciddesk --bin luciddesk settings_icon_upload_is_reused_and_released_when_not_visible --locked --offline -- --test-threads=1

# 核对真实设备、运行中切换和配置默认值
cargo test -p luciddesk-window composition::device::tests -- --nocapture
cargo test -p luciddesk-storage graphics_defaults
cargo test -p luciddesk --bin luciddesk -- graphics_ settings_switches_renderers --test-threads=1

# 窗口可见性、帧时钟、交换链重新绑定和离屏读回
cargo test -p luciddesk-window --lib --locked --offline -- visibility:: frame_clock:: composition::target:: --test-threads=1

# WARP 交换链尺寸变化与重绘唤醒及退出资源顺序
cargo test -p luciddesk --bin luciddesk warp_surface_draws_resizes_and_defers_without_losing_the_wakeup --locked --offline -- --test-threads=1
cargo test -p luciddesk --bin luciddesk graphics_caches_release_before_apartment_and_process_exit --locked --offline -- --test-threads=1

# 标签布局释放、多行 emoji 与拖拽预览
cargo test -p luciddesk --bin luciddesk pane::label:: --locked --offline -- --test-threads=1
cargo test -p luciddesk-ui --lib canvas::color_text:: --locked --offline -- --test-threads=1
cargo test -p luciddesk --bin luciddesk pane::drag_drop::image:: --locked --offline -- --test-threads=1

# 菜单 SVG 缓存、绘制与阴影回归
cargo test -p luciddesk-ui --lib canvas::svg:: --locked --offline -- --test-threads=1
cargo test -p luciddesk --bin luciddesk flyout --locked --offline -- --test-threads=1
```

手动检查以下场景：

- 在可控环境验证真实设备丢失后的重建、重试停止与外部交互恢复；模拟错误测试不能替代驱动重置。
- 在不同 DPI 的显示器之间移动窗口，检查文字、图标、裁剪和圆角是否正确。
- 连续滚动大目录、调整窗口尺寸并停止操作，确认最终状态完整显示，没有持续空转刷新。
- 打开设置及菜单，观察首帧、淡入末帧和材质切换；关闭系统动画后再次检查。
- 启动前设置 `LUCIDDESK_RENDERER=warp`，验证绘制、缩放与关闭，再清除变量并重启验证默认路径。
- 关闭全部窗口并退出，检查资源释放错误；性能测试比较同一机器、DPI、窗口数量和渲染路径下的结果。

测试通过不能代替真实桌面的首帧和动画观察，也不能证明所有驱动上的设备恢复行为。完整检查边界见[验证与兼容边界](validation.md)。
