# 背景材质与主题

设置页提供纯色、亚克力、液态玻璃、Mica 和 Mica Alt。材质由自定义 Windows Composition 视觉树实现，配合应用内容交换链；不依赖 XAML 窗口或原生 Mica 控制器。本文说明背景来源、参数与回退，内容绘制和首帧流程见[绘图与绑定](rendering.md)。

## 实现职责

以下路径相对 `app/src/pane/`。

| 模块 | 职责 |
| --- | --- |
| `acrylic/mod.rs` | 窗口视觉树、内容挂接、圆角与透明度，以及系统策略判断 |
| `acrylic/runtime.rs` | 线程内合成器、效果工厂、壁纸源画刷缓存与调度队列生命周期 |
| `acrylic/material.rs` | 纯色画刷、效果画刷复用和有序回退 |
| `acrylic/effects.rs` | 亮度与染色混合、主题配方、强度调整和效果工厂 |
| `acrylic/transition.rs` | 背景画刷 200ms 交叉淡化、完成后释放旧背景 |
| `acrylic/host.rs` | HostBackdrop 能力探测、兼容入口及释放 |
| `acrylic/tests.rs` | 材质回退回归测试与视觉树断言 |
| `composition.rs` | 内容交换链、材质状态缓存、窗口透明度与圆角裁剪 |
| `theme.rs` | 面板边框、标签及卡片的局部配色 |
| `settings/preview.rs`、`settings/components.rs` | 材质示意预览、导航选中和悬停配色 |

材质类型与参数定义在 `crates/luciddesk-core/src/appearance.rs`。配方以源码为准，修改效果时同步预览和测试，避免另存一套容易漂移的颜色参数。

## 材质与参数

| 材质 | 背景来源 | 可调内容 |
| --- | --- | --- |
| 纯色 | `CompositionColorBrush` | RGB 与背景不透明度 |
| 亚克力 | 系统已模糊的 HostBackdrop | 效果强度 |
| 液态玻璃 | 面板与搜索框使用壁纸折射，设置与菜单使用 `HostBackdrop` | 效果强度、静态和动态壁纸折射、菜单是否跟随强度 |
| Mica | 系统壁纸画刷，加亮度与染色混合 | 效果强度 |
| Mica Alt | 壁纸画刷与另一组主题配方 | 固定预设 |

Mica 类材质反映壁纸来源，不能当作对窗口后方应用的实时模糊。背景画刷和混合由系统合成，不通过应用采集桌面像素到 CPU。

亚克力、液态玻璃和 Mica 的强度保存为 0–100，50 为默认配方，界面以相对默认值显示。亚克力和 Mica 的强度调节亮度与染色层的 alpha。液态玻璃的强度影响模糊、底色、折射和边缘反光。Mica Alt 不提供同类强度参数。

纯色保存 `#RRGGBB` 和 0–1 的背景不透明度，不创建背景采样画刷。拖动 RGB 或不透明度滑块时直接修改当前目标颜色画刷。切到纯色时，上一种材质的画刷及其宿主背景状态在淡出结束后释放。窗口淡入同时作用于内容与材质，背景不透明度只作用于背景。

全局默认值与面板独立覆盖分别持久化；材质实际回退不改写所选值。设置窗口自身的材质效果与被编辑面板的参数分别处理，见[设置组件](settings-components.md)与[存储](storage.md)。

## 液态玻璃

### 背景来源与回退

全局设置中的“动态壁纸折射” (`pane_live_refraction`) 和“静态壁纸折射” (`pane_wallpaper_refraction`) 默认均开启，独立保存。桌面面板和搜索框按 `acrylic/refraction/mod.rs` 的顺序选择背景。

| 动态折射 | 静态折射 | 折射来源 |
| --- | --- | --- |
| 开 | 开 | 优先动态壁纸，未建立捕获流时使用静态壁纸 |
| 开 | 关 | 仅使用动态壁纸 |
| 关 | 开 | 仅使用静态壁纸 |
| 关 | 关 | 不绘制壁纸折射 |

已建立捕获流时，即使还在等待首帧，也不会切换到静态壁纸。没有可用折射画刷时，`acrylic/glass.rs` 使用半透明主题底色和边缘高光。关闭折射后，自动字色仍可单独读取壁纸亮度。

启用系统动画时，液态玻璃与其他材质之间使用同一套 200 毫秒背景交叉淡化。切入面板或搜索框的液态玻璃时，旧背景保留到首帧就绪。若折射不可用或等待超过 350 毫秒，则淡入主题底色。切出时，旧玻璃的边缘纹理保留到动画完成或被取消。首次绘制和滑块预览直接应用材质。

### 材质与边缘

`acrylic/refraction/glass.hlsl` 对整面玻璃使用五点采样和 mip 纹理进行模糊。以下为三个强度位置的基准值，实际底色还受垂直渐变和边缘位置影响。

| 界面强度 | 模糊半径 | 深色底色不透明度 | 浅色底色不透明度 |
| --- | --- | --- | --- |
| −50 | 1.2 DIP | 8% | 10% |
| 0 | 3.0 DIP | 28% | 30% |
| +50 | 4.4 DIP | 52% | 54% |

边缘折射带宽度取圆角半径的 2.1 倍，限制在 14–22 DIP 内，且不超过窗口短边的 36%。从折射带内侧到外缘，`t` 从 0 增至 1。`circleMap(t) = 1 - sqrt(1 - t²)` 控制折射位移，底色权重乘以 `1 - 0.16·t³`。四角叠加五段色散，外沿叠加环境反射和双弧高光。

设置窗口和浮出菜单使用 `HostBackdrop` 模糊、1.55 倍饱和度、独立底色和 20 DIP 棱边。设置窗口跟随强度滑块，菜单默认使用自身强度，可开启跟随。液态玻璃面板与设置窗的 D2D 边框权重均为 0.15。Win11 文件右键菜单的外缘阴影使用中心镂空的 NineGrid，避免透过菜单采样到自身阴影。

### 字色与阴影

面板显示背景、文字跟随主题、未开启“增强文字对比度”且材质允许采样时，`composition.rs` 和 `render/ink.rs` 按“按壁纸动态变色”的设置处理字色。手动指定字色或开启增强对比度时，设置页保留该选项并将其置灰。

- **整面板（默认）** 用 7 × 5 网格统一选色，滞回带为 ±0.28。字色过渡为 240 毫秒。自动阴影仍按每处文字背后的局部亮度计算。
- **逐项** 用 7 × 3 网格独立评估每个按钮和文字区域，滞回带为 ±0.24。
- **关闭** 跳过自适应字色采样。文字阴影仍遵循自身的自动、开启或关闭设置。

在`逐项`模式下，文字区域宽度至少为 24 DIP 且同时跨越真正的高反差深浅边界（暗侧 < 0.18、亮侧 > 0.52）时，沿文字横向检查亮度变化，取中间三排采样的中位数，避免普通彩色光带把单个文件名或时间切分成黑白两截。遇到单一高反差分界时，利用相邻采样块的混合比例估算分界位置，5 到 18 DIP 的位移使用 80 毫秒的平滑滑移，小步移动和大幅跳变直接跟随背景。两侧复用同一个 DirectWrite 布局和相邻的矩形裁剪区域，亮处画黑字，暗处画白字。密集纹理、多次明暗交替或单侧不足 7 DIP 时沿用整行选色。按钮图标保持单色。

`acrylic/refraction/brightness.rs` 根据局部对比度缺口、次高采样值、明暗边界和纹理细节估算自动阴影，以 0.05 为步长量化。深色文字的自适应浅色光晕乘以 0.60。无自适应采样时，液态玻璃的自动阴影基准随强度从 0.54 经 0.36 降至 0.18，深色文字的光晕系数为 0.62。半透明字形还会减弱阴影。

面板的静态阴影过渡为 220 毫秒。动态壁纸下，面板用 220 毫秒增强阴影，保持 750 毫秒后用 550 毫秒减弱，并过滤微小波动。搜索框统一选色，按输入区、可见结果行和底部信息分别评估阴影。面板和搜索框的对比度衬底均使用 220 毫秒过渡。

半透明纯色面板和低于默认强度的亚克力、Mica 复用亮度采样，不创建折射输出。纯色按 RGB 和透明度混合。亚克力和 Mica 用中心与周边四点近似模糊，按材质的亮度层和染色层估算覆盖率。其他桌面窗口以及系统实际混合可能引起误差。Mica 使用静态壁纸，回退到亚克力时遵循亚克力的采样逻辑。

### 静态壁纸

`acrylic/refraction/wallpaper.rs` 在后台通过 WIC 解码。非平铺图片按使用该图的显示区域限制解码大小，跨屏模式按虚拟桌面计算。长边上限为 4096 像素，不同图片共享约 3355 万像素的预算。原始尺寸用于布局，亮度网格按 16 × 16 像素分块。只需字色采样时可释放解码图，省去折射纹理。

同一张图片在多台显示器上独立布局时共享纹理，按各自显示区域映射采样坐标和缩放级别。面板跨越两张不同壁纸时回退到底色。`shader.rs` 缓存编译后的着色器字节码，静态和动态路径在同一 UI 线程与设备上共享管线。静态纹理最多保留五级 mip，面板移动、缩放、强度或壁纸变化时更新折射输出。

### 动态壁纸

`acrylic/refraction/sources.rs` 枚举 Explorer 的 WorkerW 和 Progman，查找已知播放器的可见子窗口及能覆盖面板的宿主。匹配项包括 Wallpaper Engine 的 wallpaper32/64 和 [Lively 的播放器与插件路径](https://github.com/lively-community/lively/blob/master/src/Lively/Lively.Common/Constants.cs)。兼容性取决于播放器版本。宿主可能包含图标，Windows 也可能显示捕获边框。

`capture.rs` 用 Windows Graphics Capture 捕获宿主窗口，关闭光标采集。每个宿主共享双缓冲帧池，请求最小帧间隔约 33.3 毫秒（约 30 FPS）。回调合并消息，UI 线程读取最新帧并更新共享纹理。完全被遮挡的非置顶面板跳过绘制，已有首帧且所有订阅者都被遮挡时，还可跳过纹理复制与 mip 生成。最后一个订阅移除时关闭捕获会话。

自动字色复用低分辨率 mip，按帧序号去重并非阻塞回读。各采样格 RGB 变化均不超过 `3/255` 时复用原亮度网格。回读间隔从 60 毫秒起，连续 500 毫秒、2 秒、5 秒无变化时分别增至 100、160、250 毫秒，检测到变化后恢复。该间隔只限制亮度回读，折射仍随捕获帧更新。

每两秒检查播放器是否重新出现，捕获失败时至少间隔四秒再试。播放暂停时可继续使用最近一帧。

用离屏回归测试检查边缘折射、色散和实时纹理更新。以下命令不启动桌面捕获。

```text
cargo test --locked -p luciddesk --bin luciddesk pane::acrylic::refraction::shader:: -- --test-threads=1
cargo test --locked -p luciddesk --bin luciddesk wallpaper_regions_match_full_frames -- --test-threads=1
```

在交互桌面验证系统接口时可以单独运行以下测试。第一项要求主显示器使用静态壁纸，第二项会为测试窗口启动 Windows Graphics Capture 并检查订阅释放。第三项使用模拟壁纸，在可见测试窗口的中心采样，检查四种材质与液态玻璃之间的双向过渡。

```text
cargo test --locked -p luciddesk --bin luciddesk current_wallpaper_reaches_the_glass_brush -- --ignored --test-threads=1
cargo test --locked -p luciddesk --bin luciddesk last_subscriber_hands_off_once_then_capture_stops -- --ignored --test-threads=1
cargo test --locked -p luciddesk --bin luciddesk glass_crossfade_keeps_the_background_visible_on_screen -- --ignored --test-threads=1
```

## 模拟系统材质的配方

Mica 与 Mica Alt 保留各自的壁纸亮度/染色配方；亚克力采用 WinUI 2.8 的 `AcrylicBackgroundFillColorDefaultBrush`，不再沿用旧的 `120/255` 浓度：

| 主题 | 亚克力染色 | 染色不透明度 | 亮度不透明度 | 回退颜色 |
| --- | --- | --- | --- | --- |
| 深色 | `#2C2C2C` | 0.15 | 0.96 | `#2C2C2C` |
| 浅色 | `#FCFCFC` | 0 | 0.85 | `#F9F9F9` |

参考 [WinUI 主题资源](https://github.com/microsoft/microsoft-ui-xaml/blob/v2.8.0/dev/Materials/Acrylic/AcrylicBrush_19h1_themeresources.xaml) 与 [亮度参数初始化](https://github.com/microsoft/microsoft-ui-xaml/blob/v2.8.0/dev/dll/XamlControlsResources.cpp)。颜色 alpha 在 Composition 边界量化为 8 位。

亚克力的效果链为 HostBackdrop → 亮度混合 → 染色混合。材质共用效果工厂，Mica 和 Mica Alt 在同一合成线程上共享一份成功创建的壁纸源画刷。各窗口持有自己的效果画刷及亮度、染色参数，染色在效果图内完成。实际材质和设置预览均不叠加噪声纹理。

强度滑块拖动时复用画刷并即时更新颜色。主题、材质和强度重置等离散修改使用 200 ms 缓出过渡。同类效果复用画刷并更新颜色，背景画刷改变时只对背景做交叉淡化。快速切换最多保留一组过渡，完成后换成目标画刷以释放旧背景。首次显示、关闭动画、关闭高级效果或诊断禁用背景时直接应用。桌面面板失焦时继续显示材质。

## 主题、局部控件与预览

面板标题与内容使用连续背景。标签、设置卡片和导航项绘制局部填充，避免额外的不透明整面覆盖遮住材质。导航分别处理选中、悬停及选中后悬停，深浅主题与材质变化时仍需保持文字和指示条对比度。

设置预览用固定示例背景近似展示材质参数。打开的设置窗口共享样本，`settings/preview.rs` 仅缓存弱引用，最后一个持有样本的绘制器释放后即可回收。实机效果还取决于壁纸、DWM 和驱动，主题或强度变更后应同时检查面板、搜索框、菜单和设置窗口。

常规弹窗和更新弹窗使用 DWM 系统背景。Mica 和 Mica Alt 的客户区直接清成透明，Acrylic 保留额外校色。

## 系统策略与回退

### 非纯色材质的选择顺序

1. 检查系统高级效果与节电状态。高级效果关闭或节电模式生效时，背景效果路径不可用，使用不透明主题底色。
2. 允许效果时尝试所选画刷。Mica 或 Mica Alt 的壁纸效果失败后，尝试亚克力；Mica 保留请求的强度，Mica Alt 使用默认强度。
3. 亚克力或效果创建仍失败时，尝试不透明颜色画刷。Mica 和 Mica Alt 的深色回退为 `#202020`，浅色分别为 `#F3F3F3` 和 `#E8E8E8`。亚克力深色回退为 `#2C2C2C`，浅色为 `#F9F9F9`。

纯色在上述效果路径之前直接处理，保留用户设置的 RGB 和背景不透明度；不能把“关闭高级效果后所有背景都变成不透明”当作实现规则。颜色画刷或底层合成资源本身创建失败仍可能返回错误，回退不保证所有图形故障都可恢复。

`composition::Surface` 同时比较材质和效果策略状态，主题变化也会使材质状态失效。策略恢复后可重新应用所选效果，无需覆盖用户配置；参数未变时也不能忽略策略变化。

### HostBackdrop 与 Windows 版本

亚克力按窗口获取 `HostBackdrop`，优先设置公开的 `DWMWA_USE_HOSTBACKDROPBRUSH`。仅在返回 `E_INVALIDARG` 或 `E_NOTIMPL` 时，动态查找兼容入口 `SetWindowCompositionAttribute`，其他错误交给上层回退。壁纸画刷独立创建。最后一份使用宿主背景的画刷释放后，守卫会复位公开属性或撤销兼容 accent。交叉淡化期间保留仍在取样的宿主背景，隐藏材质时取消过渡并释放该状态。

Windows 11 是优先维护平台。Windows 10 设置页隐藏 Mica 和 Mica Alt。读取 Mica 类配置时按能力回退，不因此修改保存值。历史实机反馈不能替代目标 Windows 构建、驱动和系统策略组合的验收。

## 圆角与资源生命周期

内容和背景使用一致的圆角裁剪；Windows 10 另用缓存窗口区域处理外轮廓。尺寸、DPI 和圆角变化必须同步更新内容与材质，不能只调整其中一层。

图标字体优先选择可用且覆盖所需字符的字体；MDL2 回退按字形边界与文字中线对齐。这属于局部内容绘制，与背景来源分别验证。

窗口释放后，清理线程内合成运行时和图形设备缓存，再退出 OLE/COM。HostBackdrop、材质画刷和窗口目标应随对应对象释放，不能依靠进程退出时的 TLS 清理。顺序见[架构说明](architecture.md#退出与异常终止)。

## 验证

先准备[构建环境](build.md)，再按修改范围选择测试。以下命令分别检查配方及系统策略缓存：

```powershell
cargo test -p luciddesk --bin luciddesk material_palettes_and_strength --locked --offline -- --test-threads=1
cargo test -p luciddesk --bin luciddesk system_policy_changes_invalidate_cached_material_and_restore_effects --locked --offline -- --test-threads=1
```

壁纸不可用回退的原生窗口测试单独运行：

```powershell
cargo test -p luciddesk --bin luciddesk missing_wallpaper_uses_acrylic_then_opaque_color_without_hiding_content --locked --offline -- --test-threads=1
```

在 Windows 11 的交互桌面上，可用左右颜色不同的壁纸运行下列像素测试。它会暂时显示测试窗口，比较冷启动、启用公开 DWM 属性和亚克力淡出后的实际画面。

```powershell
cargo test -p luciddesk --bin luciddesk mica_wallpaper_pixels_survive_acrylic_host_release --locked --offline -- --ignored --nocapture --test-threads=1
```

运行前核对测试标记和交互环境，确认过滤命令实际执行了目标测试。自动检查通过后，按下表进行实机验收：

| 场景 | 检查内容 |
| --- | --- |
| 深浅主题与五种材质 | 背景来源、文字对比度、标签与导航选中状态 |
| 动态和静态折射 | 两个开关始终可用，切换不改变行高。退出播放器后按静态开关回退 |
| 动态壁纸明暗交替 | 面板字色与局部阴影平稳过渡，搜索框字色不变时可见行阴影仍可更新 |
| 强度和不透明度端点 | 强度配方变化正确；纯色滑块不淡化内容 |
| 关闭高级效果、节电及恢复 | 非纯色回退可读，恢复后重建效果，保存值不变 |
| 调整尺寸、DPI、圆角 | 内容与背景裁剪一致，无边缘漏色 |
| 切换纯色与采样材质 | 旧效果正确释放，内容保持显示 |
| Mica 和 Mica Alt 冷启动及从亚克力切入 | 比较淡出结束后与冷启动的壁纸颜色，并确认窗口仍随位置取样 |
| 设置与菜单首次显示、关闭 | 首帧、淡入和退出资源清理正常 |
| Windows 10 | 选项可见性、兼容入口及 Mica 配置回退 |

离屏截图和模拟策略测试不能代替真实系统设置、驱动及跨显示器验证。报告区分请求的材质、实际回退路径和所用环境，检查边界见[验证指南](validation.md)。
