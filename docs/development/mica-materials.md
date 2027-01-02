# 背景材质与主题

设置页提供纯色、亚克力、液态玻璃、Mica 和 Mica Alt。材质由自定义 Windows Composition 视觉树实现，配合应用内容交换链；不依赖 XAML 窗口或原生 Mica 控制器。本文说明背景来源、参数与回退，内容绘制和首帧流程见[绘图与绑定](rendering.md)。

## 实现职责

共享材质入口是 [`luciddesk_window::materials`](../../crates/luciddesk-window/src/materials/mod.rs)。下表的 `materials/` 和 `composition/` 相对 `crates/luciddesk-window/src/`，面板代码相对 `app/src/pane/`。

| 模块 | 职责 |
| --- | --- |
| `materials/` 下的 `solid.rs`、`acrylic.rs`、`mica.rs`、`palette.rs` | 纯色量化、亮度与染色配方、强度调节 |
| `materials/glass.rs`、`materials/glass/body.rs` | 玻璃强度曲线、背景与高光效果图、折射和字色采样共用的参数 |
| `materials/glass/frame.rs` | `GlassFrame` 和 `Region` 定义输出尺寸、壁纸坐标映射与分区，供 GPU 绘制和自动字色采样共用 |
| `materials/glass/plate.rs`、`rim.rs`、`preview.rs` | 每个窗口的 `GlassPlate`、边缘高光与九宫格纹理、设置缩略图的离线采样和调色 |
| `materials/glass/shader.rs`、`shader/output.rs`、`glass.hlsl` | D3D11 折射、分区绘制、命令复用与非阻塞呈现 |
| `materials/graph.rs` | Windows 图形效果互操作、混合、遮罩、交叉淡化效果图 |
| `materials/fallback.rs` | 系统效果与节电策略、临时窗口限制、重试顺序和不透明回退色 |
| `materials/brush.rs`、`materials/cache.rs` | 每个窗口的 `MaterialHost`、每个合成器的 `MaterialResources` |
| `materials/transition.rs`、`materials/layer.rs` | `MaterialTransition` 管理背景淡化、取消、遮罩切换和旧资源释放 |
| `composition.rs`、`composition/host.rs` | 合成器、调度队列、图形设备与 HWND 背景策略 |
| `composition/tree.rs`、`composition/tree/motion.rs` | 面板和弹窗共用的 `VisualTree`、交换链挂接、圆角裁剪、透明度与滑入动画 |
| `composition/readback.rs` | BGRA 纹理的非阻塞回读和交换链像素验证 |
| `backdrop/mod.rs`、`backdrop/material.rs`、`backdrop/glass.rs`、`backdrop/power.rs` | `PaneBackdrop` 选择材质、处理预览、等待壁纸首帧、监听系统效果和电源变化 |
| `wallpaper/mod.rs`、`wallpaper/desktop.rs`、`wallpaper/capture.rs`、`wallpaper/sources.rs` | 静态壁纸解码、跨屏映射、播放器识别、动态捕获、帧重试 |
| `runtime/wallpaper.rs`、`runtime/wallpaper/palette.rs` | 合并系统换图通知、协调主屏壁纸主题刷新 |
| `composition.rs`、`theme/tone.rs`、`theme/sampling.rs`、`theme.rs` | 窗口呈现、实际生效的材质、亮度采样、自动字色与局部控件配色 |
| `menu/shadow.rs` | 文件菜单的阴影窗口、材质内缩、滑入时同步阴影位置 |
| `settings/preview.rs`、`settings/components.rs` | 示例背景、预览像素、导航选中和悬停配色 |
| `crates/luciddesk-ui/src/dialogs/host/backdrop.rs` | 消息和更新对话框的独立背景窗口、定位与前景同步 |

[`luciddesk-core`](../../crates/luciddesk-core/src/appearance.rs) 定义用户可保存的材质与强度。主程序和 `luciddesk-ui` 均通过 `luciddesk-window` 使用材质。效果工厂、遮罩和宿主策略随同一套 Windows 合成资源创建和释放，材质模块因此与合成器留在同一个 crate。调整配方时同步验证设置预览、文字对比度和实际窗口。

## 材质与参数

| 材质 | 背景来源 | 可调内容 |
| --- | --- | --- |
| 纯色 | `CompositionColorBrush` | RGB 与背景不透明度 |
| 亚克力 | 系统已模糊的 HostBackdrop | 效果强度 |
| 液态玻璃 | 面板与搜索框使用壁纸折射，设置与菜单使用 `HostBackdrop` | 效果强度、静态和动态壁纸折射、右键菜单外观 |
| Mica | 系统壁纸画刷，加亮度与染色混合 | 效果强度 |
| Mica Alt | 壁纸画刷与另一组主题配方 | 固定预设 |

Mica 类材质反映壁纸来源，不能当作对窗口后方应用的实时模糊。背景画刷和混合由系统合成，不通过应用采集桌面像素到 CPU。

亚克力、液态玻璃和 Mica 的强度保存为 0–100，50 为默认配方，界面以相对默认值显示。亚克力和 Mica 的强度调节亮度与染色层的 alpha。液态玻璃的强度影响模糊、底色、折射和边缘反光。Mica Alt 不提供同类强度参数。

Win11 文件菜单、面板空白处、标签页和搜索框的右键菜单及其子菜单共享“右键菜单外观”设置。原生经典文件菜单遵循[经典菜单主题设置](../win11-compact-menu-command-routing.md#经典菜单)。

默认的“标准”模式使用应用主题和面板的材质类型，亚克力、Mica 和液态玻璃使用各自的默认强度，纯色菜单使用不透明度为 96% 的主题菜单色。系统监控面板也遵循此规则。读取工作区或恢复备份时，仅 `pane_menu_follows_strength` 的值为 `immersive` 时开启沉浸式，旧布尔值及 `follow` 均按标准模式处理。

沉浸式使用面板主题、原始材质和强度，以及自定义纯色与透明度。打开时复用面板已有的取色结果和文字保护层，局部模式使用触发点，搜索框沿用搜索文字的明暗。整组菜单共用字色和 SVG 主题，绘制菜单时不读取屏幕像素。浮出窗口的玻璃模糊实际背景，跨过面板边缘时与面板的壁纸折射可能不同。

纯色保存 `#RRGGBB` 和 0–1 的背景不透明度，不创建背景采样画刷。拖动 RGB 或不透明度滑块时直接修改当前目标颜色画刷。切到纯色时，上一种材质的画刷及其宿主背景状态在淡出结束后释放。窗口淡入同时作用于内容与材质，背景不透明度只作用于背景。

全局默认值与面板独立覆盖分别持久化；材质实际回退不改写所选值。设置窗口自身的材质效果与被编辑面板的参数分别处理，见[设置组件](settings-components.md)与[存储](storage.md)。

## 液态玻璃

### 背景来源与回退

全局设置中的“动态壁纸折射” (`pane_live_refraction`) 和“静态壁纸折射” (`pane_wallpaper_refraction`) 默认均开启，独立保存。桌面面板和搜索框按 `wallpaper/mod.rs` 的顺序选择背景。

| 动态折射 | 静态折射 | 折射来源 |
| --- | --- | --- |
| 开 | 开 | 优先动态壁纸，未建立捕获流时使用静态壁纸 |
| 开 | 关 | 仅使用动态壁纸 |
| 关 | 开 | 仅使用静态壁纸 |
| 关 | 关 | 不绘制壁纸折射 |

已建立捕获流时，即使还在等待首帧，也不会切换到静态壁纸。没有可用折射画刷时，`backdrop/glass.rs` 使用半透明主题底色和边缘高光。关闭折射后，自动字色仍可单独读取壁纸亮度。

面板和搜索框首次加载液态玻璃时，等折射画面就绪后再提交内容。若折射不可用或等待超过 350 毫秒，则使用主题底色。重新加载壁纸时，解码或捕获期间保留上一帧有效画面。启用动画时，新壁纸就绪后与旧画面交叉淡化。动态壁纸的连续帧复用同一画刷，不会重复触发淡化。

启用系统动画时，液态玻璃与其他材质之间使用 200 毫秒的背景淡化过渡。使用壁纸折射时，玻璃在独立的背景层上淡入或淡出，另一种材质保留在下方。这样即使系统暂时还无法显示已提交的玻璃首帧，面板仍有背景。动画完成或取消时移除临时层，释放旧材质和边缘纹理。中途切回原材质时，按已用时间和缓动曲线估算当前混合比例，按剩余距离缩短返回动画。滑块预览直接应用材质。

### 材质与边缘

`GlassFrame` 统一计算图像尺寸倒数和边缘宽度。`Output` 在调整交换链之前校验帧参数和分区。动态捕获只复制来自同一 D3D11 设备、尺寸匹配的单采样 BGRA8 纹理。复制失败时不递增捕获帧号，交换链忙时由面板安排重试。

`materials/glass/body.rs` 的 `GlassBody` 同时提供着色器常量和字色采样模型。`materials/glass/glass.hlsl` 对整面玻璃使用五点采样和 mip 纹理进行模糊。以下为三个强度位置的基准值，实际底色还受垂直渐变和边缘位置影响。

| 界面强度 | 模糊半径 | 深色底色不透明度 | 浅色底色不透明度 |
| --- | --- | --- | --- |
| −50 | 1.2 DIP | 8% | 10% |
| 0 | 3.0 DIP | 28% | 30% |
| +50 | 4.4 DIP | 52% | 54% |

边缘折射带宽度取圆角半径的 2.1 倍，限制在 14–22 DIP 内，且不超过窗口短边的 36%。从折射带内侧到外缘，`t` 从 0 增至 1。`circleMap(t) = 1 - sqrt(1 - t²)` 控制折射位移，底色权重乘以 `1 - 0.16·t³`。四角叠加五段色散，外沿叠加环境反射和双弧高光。

设置窗口、浮出菜单和消息弹窗共用 `HostBackdrop` 与 1.55 倍饱和度的玻璃效果图。设置窗口和浮出菜单再合成 20 DIP 棱边，消息弹窗由独立背景窗口负责圆角。设置窗口、下拉选择器和消息弹窗共用 `window_glass_veil`，浅色底色不透明度为 204/255，深色为 199/255。设置窗口和下拉选择器的边缘高光固定在默认强度。面板强度滑块仍控制桌面面板和材质预览。

液态玻璃菜单使用 `HostBackdrop`。标准菜单的底色不透明度固定为浅色 204/255、深色 222/255，边缘高光使用默认强度。沉浸式菜单使用面板的 `tint_alpha` 与完整边缘高光强度，不额外限制底色。

液态玻璃面板与设置窗的 D2D 边框权重均为 0.15。Win11 文件右键菜单的外缘阴影使用中心镂空的 NineGrid，避免透过菜单采样到自身阴影。

### 字色与阴影

浅色窗口的正文、辅助文字和禁用文字分别使用 `#1A1A1A`、`#434343` 和 `#6E6E6E`。文件列表和搜索框显示深色字时，辅助文字和提示的基础不透明度分别为 74% 和 68%，液态玻璃下提高到 80% 和 74%。

面板显示背景时，`composition.rs` 先确认实际画刷。`theme/tone.rs` 在 sRGB 空间按面板主题、材质和强度估算合成色，按 BGRA8 通道取整后再计算相对亮度。纯色按颜色和 8 位不透明度混合。亚克力和 Mica 近似采样模糊，Mica 额外采样一圈较远的对角位置，再按亮度层的色域裁剪和着色层的去饱和效果计算。液态玻璃主体与着色器共用模糊半径、饱和度、底色、纵向渐变和顶部高光参数。关闭折射后改用实际的平面着色层。

两种自动模式共用 `theme/sampling.rs` 的选色算法。对每个采样点，以相对亮度 L 计算白字对比度 `1.05 / (L + 0.05)` 和黑字对比度 `(L + 0.05) / 0.05`。普通文字以 4.5:1 为目标，比较时不对比值取整。如果只有一种字色在所有采样点达标，立即选它。两种都达标时保留原色，首次选择对比度更高的字色。

当两种字色都无法覆盖全部采样点时，分别计算低于等对比度值 √21 的平均缺口，再加上第二差采样点低于 3:1 的缺口，选择总缺口更小的字色。单个极端点只计入平均值。总缺口之差落入滞回带时保留上次字色。

- **自动 · 整体（默认）** 用 7 × 5 网格统一选色，滞回带为 ±0.28。字色过渡为 240 毫秒。自动阴影仍按每处文字背后的局部亮度计算。整板字色翻转会同时更新选区、分隔线、滚动条、监控内容和重命名框。只改变局部文字时继续复用内容层。
- **自动 · 局部** 用 7 × 3 网格独立评估每个按钮和文字区域，滞回带为 ±0.24。
- **跟随主题、浅色文字、深色文字** 跳过自适应选色。文字阴影仍遵循自身的自动、开启或关闭设置。

`theme/readability.rs` 对辅助文字先合成字色和背景，再计算实际对比度。以 5 个百分点为步长向上寻找所需的不透明度，保留原样式的下限。普通面板和搜索框只跟踪可见文字，基础不透明度已经足够时，采样值的小幅变化不会触发重绘。GPU 局部更新复用缓存的预乘字形，禁用按钮和装饰图形保持原样。

“增强文字对比度”会暂停自动选色，按统一字色保护整个面板。桌面和搜索面板复用 7 × 5 网格，在每个采样点计算达到 4.5:1 所需的黑色或白色衬底，取能够覆盖全部采样点的最小 8 位不透明度，再计算辅助文字的不透明度。采样开关依据实际字色判断。采样尚未就绪时，使用材质的保守边界求解相同的 4.5:1 目标。液态玻璃另取 24 个靠近边缘的样本，预留倒角高光和轮廓的余量。置顶的亚克力面板和搜索框可能透出其他应用，启用自动选色或增强对比度时，直接按材质边界计算衬底。对比度足够时无需额外衬底。此算法只评估采样位置，细小纹理、折射边缘、动画和实际系统混合可能引起误差。

在“自动 · 局部”模式下，文字区域宽度至少为 24 DIP 且同时跨越真正的高反差深浅边界（暗侧 < 0.18、亮侧 > 0.52）时，沿文字横向检查亮度变化，取中间三排采样的中位数，避免普通彩色光带把单个文件名或时间切分成黑白两截。遇到单一高反差分界时，利用相邻采样块的混合比例估算分界位置，5 到 18 DIP 的位移使用 80 毫秒的平滑滑移，小步移动和大幅跳变直接跟随背景。两侧复用同一个 DirectWrite 布局和相邻的矩形裁剪区域，亮处画黑字，暗处画白字。密集纹理、多次明暗交替或单侧不足 7 DIP 时沿用整行选色。按钮图标保持单色。

面板、搜索和菜单的自动阴影只保护浅色文字。深色文字不加白色阴影，也不在单个标签下叠加独立衬底，避免破坏玻璃通透感或与选中底色混淆；深色文字配暗背景时交由自适应选色切浅色或开启整面板统一的“增强文字对比度”托底。手动开启文字阴影时仍保留减弱的浅色阴影。沉浸式菜单的快捷键按弹出窗口自身材质提高最低不透明度，禁用项保留原样。

纹理检测覆盖透明纯色、清透液态玻璃和低强度亚克力。动态壁纸使用已有缩略纹理的相邻像素估计反差，无法还原降采样时丢失的细节。

`theme/sampling.rs` 根据局部对比度缺口、次高采样值、明暗边界和纹理细节估算浅色文字所需的阴影，以 0.05 为步长量化。无自适应采样时，亚克力和 Mica 的浅色文字自动阴影分别到内部强度 36 和 32 时连续降为零，纯色在不透明度 54% 时降为零。液态玻璃的自动阴影基准随强度从 0.54 经 0.36 降至 0.18。绘制时按字色过渡进度淡出阴影，同一行分色时只在浅色字一侧绘制。半透明字形还会减弱阴影。

面板的静态阴影过渡为 220 毫秒。动态壁纸下，面板用 220 毫秒增强阴影，保持 750 毫秒后用 550 毫秒减弱，并过滤微小波动。搜索框统一选色，按输入区、可见结果行和底部信息分别评估阴影。手动切换衬底和减弱衬底使用 220 毫秒过渡。已开启保护时，壁纸变化需要更强的衬底会立即生效。

半透明纯色、亚克力和 Mica 复用亮度采样，无需创建折射输出。亚克力和 Mica 根据当前配方的亮度范围决定是否采样。如果主题字色在最不利的背景上仍达标，就跳过壁纸读取。Mica 使用静态壁纸，回退到亚克力时遵循亚克力的采样逻辑。系统不透明回退色不需要采样。

### 静态壁纸

`runtime/wallpaper.rs` 在主进程和独立监控进程各监听一次系统广播和 Windows 桌面注册表变更。最后一次通知后等待 250 毫秒，合并连续切换。一般设置变更只核对壁纸、布局和各屏转码记录。明确的换图通知或显示器变化会强制刷新，覆盖原路径替换文件的情况。刷新时一次清除共享折射和亮度缓存，通知普通面板、文件夹面板、搜索框和监控面板重绘，空闲时不轮询。

后台通过 `IDesktopWallpaper` 读取各屏图片。若查询失败，或单屏路径与刚写入的系统设置不一致，等待 400 毫秒后再查一次。注册表路径只用于判断切换进度。图片暂时不存在或被锁定时，等待 250 毫秒后重试一次。新图就绪前保留已显示的画刷。

`wallpaper/desktop.rs` 在后台通过 WIC 解码。非平铺图片按使用该图的显示区域限制解码大小，跨屏模式按虚拟桌面计算。长边上限为 4096 像素，不同图片共享约 3355 万像素的预算。原始尺寸用于布局，亮度网格按 16 × 16 像素分块。只需字色采样时可释放解码图，省去折射纹理。

同一张图片在多台显示器上独立布局时共享纹理，按各自显示区域映射采样坐标和缩放级别。面板跨越两张不同壁纸时回退到底色。静态和动态路径在同一 UI 线程与设备上共享管线。静态纹理最多保留五级 mip，面板移动、缩放、强度或壁纸变化时更新折射输出。

[`build/shaders.rs`](../../build/shaders.rs) 提供共用的构建函数，调用 `D3DCompile` 以三级优化生成 Shader Model 4 顶点和像素着色器。`crates/luciddesk-window/build.rs` 负责 `glass.hlsl`，`app/build.rs` 负责动态文字的 `shadow.hlsl`。Cargo 跟踪各自的源文件，编译错误在构建时报告。运行时直接加载各自嵌入的字节码。

### 动态壁纸

[`wallpaper/sources.rs`](../../app/src/pane/wallpaper/sources.rs) 枚举 Explorer 的 `WorkerW` 和 `Progman`，按可见子窗口所属进程的完整文件名或路径后缀匹配白名单。只有播放器窗口和宿主窗口都完整覆盖面板时才会采样。

下表中 22 款软件的识别规则均有进程名或路径样例测试。实机上仅验证了 Wallpaper Engine（`wallpaper64.exe`）的窗口识别和覆盖判定，其余 21 款尚未实机测试。新增适配或排查识别问题所需的信息见[使用手册](../usage.md#动态壁纸折射)。

| 软件 | 识别条件 |
| --- | --- |
| Wallpaper Engine、元气桌面、UPUPOO、飞火动态壁纸、火萤视频桌面、[360 画报](https://bbs.360.cn/thread-16008209-1-1.html) | 匹配专用进程名，含 Wallpaper Engine 的[网页壁纸](https://help.wallpaperengine.io/zh/general/bits.html) |
| [ROG Aura Wallpaper](https://www.asus.com.cn/support/faq/1046888/)、[雷蛇 Axon 雷幻](https://cn.razerzone.com/software/axon)、QQ 音乐桌面装扮 | 分别匹配 `Aura Wallpaper Service.exe`、`RazerAxon.Player.exe`、`QMDesktopAnimation.exe` |
| [ScreenPlay](https://steamdb.info/depot/672871/)、[Sucrose](https://github.com/Taiizor/Sucrose/wiki/Glossary)、[Wallpaper Alive](https://steamdb.info/app/2003310/config/)、[Wallpaper Play](https://steamdb.info/depot/3413341/)、[AwesomeWallpaper](https://github.com/AlexanderPro/AwesomeWallpaper)、MLWapp | 匹配已知进程名，不匹配独立的菜单、挂件或启动器 |
| [Lively](https://github.com/lively-community/lively/blob/core-separation/src/Lively/Lively.Common/Constants.cs) | 匹配专用进程名，或 `plugins\mpv\mpv.exe`、`plugins\vlc\vlc.exe` |
| [镜星壁纸](https://github.com/Wunseol/mirrorstar-wallpaper)、[AutoWall](https://github.com/SegoCode/AutoWall/blob/HEAD/src/AutoWall.au3) | 镜星匹配 `mirrorstar-wallpaper.exe` 或 `MirrorStar Wallpaper\mpv\mpv.exe`。AutoWall 匹配 `AutoWall\mpv\mpv.exe` 或 `AutoWall\tools\webview.exe` |
| 小鸟壁纸、[人工桌面](https://steamdb.info/depot/1833001/) | 分别匹配 `DynWp\BirdPlayer.exe`、`N0vaDesktop\DPPlayer.exe` |
| [RainWallpaper](https://steamdb.info/depot/979561/)、[DeskScapes](https://www.stardock.com/products/deskscapes/history) | RainWallpaper 目录下的 `videocore.exe`、`webcore.exe`，或 DeskScapes、DeskScapes8 目录下的 `DSHost.exe` |

兼容性取决于软件版本、安装目录和窗口挂载方式。宿主可能包含图标，Windows 也可能显示捕获边框。

`wallpaper/capture.rs` 用 Windows Graphics Capture 捕获宿主窗口，关闭光标采集。每个宿主共享双缓冲帧池，请求最小帧间隔约 33.3 毫秒（约 30 FPS）。回调合并消息，UI 线程读取最新帧并更新共享纹理。完全被遮挡的非置顶面板跳过绘制，已有首帧且所有订阅者都被遮挡时，还可跳过纹理复制与 mip 生成。最后一个订阅移除时关闭捕获会话。

自动字色复用低分辨率 mip，按帧序号去重并非阻塞回读。各采样格 RGB 变化均不超过 `3/255` 时复用原亮度网格。回读间隔从 60 毫秒起，连续 500 毫秒、2 秒、5 秒无变化时分别增至 100、160、250 毫秒，检测到变化后恢复。该间隔只限制亮度回读，折射仍随捕获帧更新。

播放器查找由事件驱动。面板和搜索框共享查找结果，未找到播放器时也会缓存结果。桌面宿主或播放器创建、销毁、显隐、重排、改变父窗口，以及 Explorer 重启或捕获流关闭时，系统会通知面板重新查找。识别出播放器后，应用还监听播放器和宿主的位置、尺寸变化。捕获失败后，普通重绘不会反复尝试同一来源。播放暂停时可继续使用最近一帧。

用离屏回归测试检查边缘折射、色散和实时纹理更新。以下命令不启动桌面捕获。

```text
cargo test -p luciddesk-window --lib --locked --offline -- materials::glass:: --test-threads=1
cargo test -p luciddesk --bin luciddesk --locked --offline -- pane::wallpaper::rendering_tests:: wallpaper_regions_match_full_frames --test-threads=1
```

在交互桌面验证系统接口时可以单独运行以下测试。第一项要求主显示器使用静态壁纸，第二项会为测试窗口启动 Windows Graphics Capture 并检查订阅释放。第三项使用模拟壁纸，在可见测试窗口的中心采样，检查四种材质与液态玻璃之间的双向过渡。

```text
cargo test --locked -p luciddesk --bin luciddesk current_wallpaper_reaches_the_glass_brush -- --ignored --test-threads=1
cargo test --locked -p luciddesk --bin luciddesk last_subscriber_hands_off_once_then_capture_stops -- --ignored --test-threads=1
cargo test --locked -p luciddesk --bin luciddesk glass_crossfade_keeps_the_background_visible_on_screen -- --ignored --test-threads=1
```

### 叠放与置顶透底（候选方案，暂未实现）

桌面面板和搜索框的折射源只包括静态壁纸和动态壁纸播放器。置顶、临时显示所有面板或面板互相覆盖时，仍沿用原来的来源。`Surface` 在创建设置窗口和菜单时指定 `floating_glass`，目前不会根据面板的层级或相交区域动态切换。

可供后续评审的方案有三种。它们尚未进入产品，不能据此推断实际延迟、功耗或截图效果。

- 根据置顶和叠放状态改用 `HostBackdrop`，验证交叉淡化时背景是否连续，以及多面板相叠时的采样结果。
- 将屏幕捕获纹理送入 `glass.hlsl`。需评估重复捕获自身、排除捕获对截图和录屏的影响、跨显卡重建、延迟与功耗。
- 在第一种方案上调整棱边高光、阴影与色散，评估能否缩小两种背景之间的观感差异。

## 模拟系统材质的配方

Mica 与 Mica Alt 保留各自的壁纸亮度/染色配方；亚克力采用 WinUI 2.8 的 `AcrylicBackgroundFillColorDefaultBrush`，不再沿用旧的 `120/255` 浓度：

| 主题 | 亚克力染色 | 染色不透明度 | 亮度不透明度 | 回退颜色 |
| --- | --- | --- | --- | --- |
| 深色 | `#2C2C2C` | 0.15 | 0.96 | `#2C2C2C` |
| 浅色 | `#FCFCFC` | 0 | 0.85 | `#F9F9F9` |

参考 [WinUI 主题资源](https://github.com/microsoft/microsoft-ui-xaml/blob/v2.8.0/dev/Materials/Acrylic/AcrylicBrush_19h1_themeresources.xaml) 与 [亮度参数初始化](https://github.com/microsoft/microsoft-ui-xaml/blob/v2.8.0/dev/dll/XamlControlsResources.cpp)。颜色 alpha 在 Composition 边界量化为 8 位。

亚克力依次使用 HostBackdrop、亮度混合和染色混合。Mica 与 Mica Alt 用模糊壁纸替换第一步的背景源。三者通过 `material_colors` 解析亮度和染色颜色，设置预览和字色估算也读取这套参数。实际材质和设置预览均不叠加噪声纹理。

强度滑块拖动时复用画刷并即时更新颜色。主题、材质和强度重置等离散修改使用 200 ms 缓出过渡。同类效果复用画刷并更新颜色，背景画刷改变时只对背景做交叉淡化。快速切换最多保留一组过渡，完成后换成目标画刷以释放旧背景。首次显示、关闭动画、关闭高级效果或诊断禁用背景时直接应用。桌面面板失焦时继续显示材质。

## 主题、局部控件与预览

“跟随壁纸”的作用范围可选“仅面板”或“整个应用”。前者将应用主题设为跟随系统、面板主题设为跟随壁纸，后者将应用主题设为跟随壁纸、面板主题设为跟随应用。自定义和独立面板也可以单独选择跟随壁纸。

`runtime/wallpaper/palette.rs` 在后台判断主屏的 Windows 静态壁纸或纯色桌面。所有跟随壁纸的窗口共用结果。设置窗口使用应用主题，材质预览使用目标面板的主题。读取失败时跟随系统。换图通知沿用静态壁纸的合并机制，切换期间保留上一次结果，过期任务的返回值不更新界面。

`wallpaper/desktop/tone.rs` 按主屏可见面积加权计算感知亮度。WIC 的缩略图最长边为 128 像素，每批读取 4 行，像素缓冲区最多 2 KiB。仅当未读部分全黑和全白两种极端情况都能得出相同的明确结论时，才会提前结束。接近分界时沿用上次主题。此判断与面板文字的局部取色相互独立。

`wallpaper/desktop/cache.rs` 在进程内最多缓存 4 条结果，不保留路径和图像。缓存键包含卷和文件 ID、创建时间、写入时间、变更时间、屏幕与壁纸布局、桌面底色。取不到可靠的文件信息时跳过缓存。只有采样成功且采样前后文件信息一致时才写入缓存。

面板标题与内容使用连续背景。标签、设置卡片和导航项绘制局部填充，避免额外的不透明整面覆盖遮住材质。导航分别处理选中、悬停及选中后悬停，深浅主题与材质变化时仍需保持文字和指示条对比度。

设置窗口和消息对话框通过 `BackdropKind::window_backdrop` 按材质类型和深浅主题选择背景。纯色使用不透明的主题底色，深色为 `#202020`，浅色为 `#F3F3F3`。液态玻璃使用各自的默认值，消息对话框的合成和文字对比度计算共用同一层固定遮罩。更新程序按材质类型和主题选择背景，不继承面板的强度或自定义纯色。

设置预览用固定示例背景近似展示材质参数。打开的设置窗口共享样本，`settings/preview.rs` 仅缓存弱引用，最后一个持有样本的绘制器释放后即可回收。拖动强度滑块时，面板、搜索框和预览应随之变化，设置窗口背景、导航和对话框应保持稳定。

常规消息和更新对话框在 Windows 11 上用独立背景窗口承载 Windows Composition 视觉树，前景由 Direct2D 和 DirectWrite 绘制。创建背景时检查高级效果和节电状态。Mica、Mica Alt 或液态玻璃创建失败后尝试亚克力。系统策略禁用效果、Windows 10、背景创建或同步失败时，由前景绘制不透明底色。

## 系统策略与回退

### 面板非纯色材质的选择顺序

1. 检查系统高级效果与节电状态。高级效果关闭或节电模式生效时，背景效果路径不可用，使用不透明主题底色。
2. 允许效果时尝试所选画刷。Mica 或 Mica Alt 的壁纸效果失败后，尝试亚克力；Mica 保留请求的强度，Mica Alt 使用默认强度。
3. 亚克力或效果创建仍失败时，尝试不透明颜色画刷。Mica 和 Mica Alt 的深色回退为 `#202020`，浅色分别为 `#F3F3F3` 和 `#E8E8E8`。亚克力深色回退为 `#2C2C2C`，浅色为 `#F9F9F9`。

纯色在上述效果路径之前直接处理，保留用户设置的 RGB 和背景不透明度；不能把“关闭高级效果后所有背景都变成不透明”当作实现规则。颜色画刷或底层合成资源本身创建失败仍可能返回错误，回退不保证所有图形故障都可恢复。

面板缓存系统效果判断，收到高级效果或电源变化通知后重新查询。`composition::Surface` 同时比较材质和效果策略状态，主题变化也会使材质状态失效。策略恢复后可重新应用所选效果，无需覆盖用户配置。桌面玻璃在效果可用但没有折射帧时仍保留半透明底色与高光。只有对话框在玻璃创建失败时重试亚克力。

### HostBackdrop 与 Windows 版本

亚克力按窗口获取 `HostBackdrop`，优先设置公开的 `DWMWA_USE_HOSTBACKDROPBRUSH`。仅在返回 `E_INVALIDARG` 或 `E_NOTIMPL` 时，动态查找兼容入口 `SetWindowCompositionAttribute`，其他错误交给上层回退。壁纸画刷独立创建。最后一份使用宿主背景的画刷释放后，守卫会复位公开属性或撤销兼容 accent。交叉淡化期间保留仍在取样的宿主背景，隐藏材质时取消过渡并释放该状态。

Windows 11 是优先维护平台。Windows 10 设置页隐藏 Mica 和 Mica Alt。读取 Mica 类配置时按能力回退，不因此修改保存值。历史实机反馈不能替代目标 Windows 构建、驱动和系统策略组合的验收。

## 圆角与资源生命周期

`composition::material_resources()` 为同一合成线程上的面板和弹窗提供一份 `MaterialResources`。效果工厂按图类型和是否内置遮罩分别缓存。模糊壁纸源和全白遮罩在首次创建成功后复用，失败时允许下次重试。每个窗口单独持有可变的颜色、玻璃底色和动画，强度预览不会修改其他窗口。

面板和对话框通过 `VisualTree` 管理合成目标和圆角。面板可在背景上方挂接内容交换链和独立的文字层。消息对话框只将独立的背景窗口交给这棵树，前景继续由 UI 库同步。Windows 10 的面板背景效果图内置 `Mask` 输入，纯色仍由 `CompositionMaskBrush` 裁剪，窗口外轮廓另用缓存区域。遮罩失效时切换到根视觉对象的几何裁剪，展开动画改为单独裁剪背景。

`GlassPlate` 持有每个窗口的底色、高光强度和折射源。边缘纹理按端部尺寸、半径、DPI 与高光样式使用弱引用复用。只有浮窗的高光轮廓随明暗主题变化。静态与动态壁纸共用同一线程、同一设备的 D3D11 管线，每个输出独立保存交换链。图像、映射或目标尺寸变化时停止复用旧命令。呈现繁忙时保留上次成功提交的帧序号，由面板调度重试。

`MaterialTransition` 只操作背景视觉对象。交叉淡化成功安装后才替换旧状态，完成回调按切换编号核对目标。创建或安装淡化失败时直接安装目标画刷，两次安装都失败时保留上一段过渡。隐藏或拆除背景时取消订阅并释放旧材质持有的 HWND 策略和边缘纹理。

面板和对话框的界面图标优先使用内嵌的 LucidDesk Fluent 字体。加载失败时，按字形覆盖情况选择 Segoe Fluent Icons 或 Segoe MDL2 Assets。窗口控制按钮和 Shell 提供的菜单图像另行处理，详见[界面图标](../../app/assets/README.md#界面图标)。

窗口和渲染器释放后，`GraphicsLifetime` 先清理面板线程资源，再清理共享材质缓存并关闭合成器，最后退出 OLE/COM。顺序见[架构说明](architecture.md#退出与异常终止)。

## 验证

先准备[构建环境](build.md)。常规测试覆盖配方和强度、宿主策略、缓存隔离、动画失败、遮罩、跨设备纹理拒绝、交换链重试以及面板内容与壁纸切换。

```powershell
cargo test -p luciddesk-window --lib --locked --offline -- materials:: composition::tree:: --test-threads=1
cargo test -p luciddesk --bin luciddesk --locked --offline -- pane::backdrop:: pane::wallpaper:: pane::theme:: pane::menu::shadow:: pane::composition:: pane::native_graphics::shutdown_tests:: --test-threads=1
cargo test -p luciddesk-ui --lib --locked --offline -- dialogs::host:: --test-threads=1
```

以下检查在交互桌面上逐条运行。第一项用红蓝色块验证高光强度、背景和遮罩。第二项检查玻璃与其他材质交叉淡化时的中间帧。第三项检查弹窗的实时背景和前景。第四项用测试窗口检查动态壁纸首帧复制、订阅交接和捕获释放。最后一项要求 Windows 11 和左右采样点颜色不同的壁纸，比较冷启动、启用公开 DWM 属性和亚克力淡出后的像素。

```powershell
cargo test -p luciddesk-window --lib --locked --offline -- glass_strength_changes_the_rim_without_fading_the_body_pixels --ignored --test-threads=1
cargo test -p luciddesk --bin luciddesk --locked --offline -- glass_crossfade_keeps_the_background_visible_on_screen --ignored --test-threads=1
cargo test -p luciddesk-ui --lib --locked --offline -- dialogs::host:: --ignored --test-threads=1
cargo test -p luciddesk --bin luciddesk --locked --offline -- last_subscriber_hands_off_once_then_capture_stops --ignored --test-threads=1
cargo test -p luciddesk --bin luciddesk --locked --offline -- mica_wallpaper_pixels_survive_acrylic_host_release --ignored --nocapture --test-threads=1
```

运行前核对交互环境，确认过滤命令实际执行了目标测试。下表列出其他实机验收项目。

| 场景 | 检查内容 |
| --- | --- |
| 深浅主题与五种材质 | 背景来源、文字对比度、标签与导航选中状态 |
| 动态和静态折射 | 全局设置中两个开关各自可用，切换不改变行高。退出播放器后按静态开关回退 |
| 动态壁纸明暗交替 | 面板字色与局部阴影平稳过渡，搜索框字色不变时可见行阴影仍可更新 |
| 强度和不透明度端点 | 强度配方变化正确；纯色滑块不淡化内容 |
| 关闭高级效果、节电及恢复 | 非纯色回退可读，恢复后重建效果，保存值不变 |
| 调整尺寸、DPI、圆角 | 内容与背景裁剪一致，无边缘漏色 |
| 切换纯色与采样材质 | 旧效果正确释放，内容保持显示 |
| Mica 和 Mica Alt 冷启动及从亚克力切入 | 比较淡出结束后与冷启动的壁纸颜色，并确认窗口仍随位置取样 |
| 设置与菜单首次显示、关闭 | 首帧、淡入和退出资源清理正常 |
| Windows 10 | 选项可见性、兼容入口及 Mica 配置回退 |

离屏截图和模拟策略测试不能代替真实系统设置、驱动及跨显示器验证。报告区分请求的材质、实际回退路径和所用环境，检查边界见[验证指南](validation.md)。
