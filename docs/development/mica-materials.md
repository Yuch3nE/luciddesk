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
| 液态玻璃 | 透明底层，可按需叠加静态或动态壁纸折射 | 效果强度、静态和动态壁纸折射 |
| Mica | 系统壁纸画刷，加亮度与染色混合 | 效果强度 |
| Mica Alt | 壁纸画刷与另一组主题配方 | 固定预设 |

Mica 类材质反映壁纸来源，不能当作对窗口后方应用的实时模糊。背景画刷和混合由系统合成，不通过应用采集桌面像素到 CPU。

亚克力、液态玻璃和 Mica 的强度保存为 0–100，50 为默认配方，界面以相对默认值显示。亚克力和 Mica 的强度调节亮度与染色层的 alpha。液态玻璃的强度只调节折射和边缘反光的覆盖率。Mica Alt 不提供同类强度参数。

纯色保存 `#RRGGBB` 和 0–1 的背景不透明度，不创建背景采样画刷。拖动 RGB 或不透明度滑块时直接修改当前目标颜色画刷。切到纯色时，上一种材质的画刷及其宿主背景状态在淡出结束后释放。窗口淡入同时作用于内容与材质，背景不透明度只作用于背景。

全局默认值与面板独立覆盖分别持久化；材质实际回退不改写所选值。设置窗口自身的材质效果与被编辑面板的参数分别处理，见[设置组件](settings-components.md)与[存储](storage.md)。

## 液态玻璃

`acrylic/glass.rs` 使用独立的透明图层，无需 HostBackdrop 或亚克力的亮度和染色混合。深浅主题共用同一玻璃配方，自动文字阴影只绘制在字形周围。面板共用九宫格边缘遮罩，鼠标只改变高光位置。

面板文字为自动且没有开启增强文字对比度时，`render/ink.rs` 记录可见标题、标题栏按钮、标签页、图标标签和列表单元格的位置及上次颜色。每个按钮独立取样，按下时采样区域保持不动，图标和悬停底色共用同一选色结果。图标下的文件名使用 DirectWrite 返回的实际文字矩形，忽略预留给第二行的空白。`refraction/brightness.rs` 把每个区域的 7 × 3 个采样点映射到壁纸坐标，按相对亮度比较黑白字的平均对数对比度。两种字色对比度接近时保留原选择。整行文字和按钮图标用 180 毫秒平滑改变颜色。

文字区域宽度至少为 24 DIP 且同时出现深浅背景时，沿文字横向检查亮度变化，取中间三排采样的中位数。遇到单一分界，利用相邻采样块的混合比例估算分界位置，5 到 18 DIP 的位移使用 32 毫秒的短动画，小步移动和大幅跳变直接跟随背景。两侧复用同一个 DirectWrite 布局和相邻的矩形裁剪区域，亮处画黑字，暗处画白字。密集纹理、多次明暗交替或单侧不足 7 DIP 时沿用整行选色。按钮图标保持单色。

自动阴影会统计局部对比度不足的采样点、强明暗边界及静态图片采样块内的细节，按 0、0.36、0.61、0.92 四档选取目标强度，过渡时间为 100 毫秒。自动阴影将四分之一的采样权重分配给距字形约 2 DIP 的外圈，减少明暗交界处的硬边。手动开启的阴影保留原来的八点采样。中途反向会从当前灰度继续，关闭系统动画时直接切换。无可用样本时沿用主题字色。手动指定字色或开启对比度底色时跳过亮度采样。

半透明纯色面板和低于默认强度的亚克力、Mica 复用亮度采样，不创建折射输出。纯色按 RGB 和透明度混合。亚克力和 Mica 用中心与周边四点近似模糊，按材质的亮度层和染色层估算覆盖率。其他桌面窗口以及系统实际混合可能引起误差。Mica 使用静态壁纸，回退到亚克力时遵循亚克力的采样逻辑。

静态折射开关 `pane_wallpaper_refraction` 默认关闭。静态折射或自动选色需要图片时，桌面面板通过 `acrylic/refraction/wallpaper.rs` 在后台读取 Windows 静态壁纸。WIC 将长边缩至最多 4096 像素，保留原始尺寸计算居中、平铺、适应、填充、拉伸和跨屏布局。不同路径的图片共用约 3355 万像素的解码预算。解码线程按 16 × 16 像素生成亮度图，仅需自动选色时立即释放解码图，不创建折射纹理。

`shader.rs` 在同一 UI 线程内共享 D3D11 着色器和壁纸纹理。静态模式仅在面板移动、缩放或壁纸改变时更新背景交换链。`glass.hlsl` 以圆角矩形距离场估算曲面法线，按不同折射率分别采样 RGB。轮廓处保留基础光程，向内逐渐过渡到零偏移，避免背景线条翻折。小圆角的对角线附近减小位移，贴近轮廓时混入少量周边颜色模拟反射。合成层统一绘制一道随光照方向变化的轮廓高光。中心仅采样一次，静态模式按纹理与屏幕的分辨率比例选择 mip 层，动态模式略微柔化细节。文字、图标与跟随指针的高光仍由独立图层绘制。

读取失败、跨越两张独立壁纸或 GPU 路径不可用时，面板保留透明底层。静态折射只采样壁纸，透明部分仍可看到桌面上的其他内容。设置页中的材质小图只展示基础外观。

### 动态壁纸

`pane_live_refraction` 默认关闭，打开后优先于静态模式。`sources.rs` 枚举 Explorer 的顶层 WorkerW 和 Progman，只接受有已知壁纸播放器可见子窗口且能完整覆盖面板的宿主。匹配项包括 Wallpaper Engine 的 wallpaper32/64、[Lively 的播放器和插件路径](https://github.com/lively-community/lively/blob/master/src/Lively/Lively.Common/Constants.cs)。进程名和窗口层级用于识别，不能保证每个版本都能捕获。桌面层可能包含图标，Windows 也可能显示捕获边框。

`capture.rs` 用 Windows Graphics Capture 采集宿主窗口，关闭光标采集，不创建显示器捕获会话。每个宿主在 UI 线程内共享一个双缓冲帧池。帧到达回调只投递合并的窗口消息。UI 线程取最新 GPU 帧，复制到共享 BGRA 纹理并生成 mipmap。每个面板按屏幕坐标裁取自己的区域，按帧序号和着色器参数去重。自动选色复用同一宿主的第 4 级 mip，通过非阻塞 Map 获取小纹理。只要共享宿主上的任一面板需要变色，就按最短 50 毫秒间隔回读。连续 500 毫秒没有文字、阴影或按钮变化时降到 83 毫秒，连续 2 秒后降到 125 毫秒。下一次发现变化时恢复快速采样。这里限制的是文字亮度回读，折射和色散仍随捕获帧更新。壁纸帧到达时，仅在可见文字或按钮图标需要变色，或采样状态改变时启动内容重绘。过渡期间由面板动画计时器驱动，壁纸暂停后动画仍会完成。面板释放或切换材质时退订，最后一个订阅移除时关闭会话。

捕获不可用时保留透明底层和边缘高光。每两秒检查播放器是否重新出现，捕获失败时至少间隔四秒再试。播放暂停期间可继续使用最近一帧。

用离屏回归测试检查边缘折射、色散和实时纹理更新。以下命令不启动桌面捕获。

```text
cargo test --locked -p luciddesk --bin luciddesk pane::acrylic::refraction::shader:: -- --test-threads=1
cargo test --locked -p luciddesk --bin luciddesk wallpaper_regions_match_full_frames -- --test-threads=1
```

在交互桌面验证系统接口时可以单独运行以下测试。第一项要求主显示器使用静态壁纸，第二项会为测试窗口启动 Windows Graphics Capture 并检查订阅释放。

```text
cargo test --locked -p luciddesk --bin luciddesk current_wallpaper_reaches_the_glass_brush -- --ignored --test-threads=1
cargo test --locked -p luciddesk --bin luciddesk last_subscriber_hands_off_once_then_capture_stops -- --ignored --test-threads=1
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

设置预览复用材质配方，但使用固定示例背景。它展示参数关系，不是用户桌面截图，也不能证明实际 DWM、壁纸采样或驱动上的最终效果。主题或强度变更后，应同时检查面板、菜单和设置窗口。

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

Windows 11 是优先维护平台。Windows 10 设置页只显示纯色和亚克力；读取 Mica 类配置时按能力回退，不因此修改保存值。历史实机反馈不能替代目标 Windows 构建、驱动和系统策略组合的验收。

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
| 深浅主题与四种材质 | 背景来源、文字对比度、标签与导航选中状态 |
| 强度和不透明度端点 | 强度配方变化正确；纯色滑块不淡化内容 |
| 关闭高级效果、节电及恢复 | 非纯色回退可读，恢复后重建效果，保存值不变 |
| 调整尺寸、DPI、圆角 | 内容与背景裁剪一致，无边缘漏色 |
| 切换纯色与采样材质 | 旧效果正确释放，内容保持显示 |
| Mica 和 Mica Alt 冷启动及从亚克力切入 | 比较淡出结束后与冷启动的壁纸颜色，并确认窗口仍随位置取样 |
| 设置与菜单首次显示、关闭 | 首帧、淡入和退出资源清理正常 |
| Windows 10 | 选项可见性、兼容入口及 Mica 配置回退 |

离屏截图和模拟策略测试不能代替真实系统设置、驱动及跨显示器验证。报告区分请求的材质、实际回退路径和所用环境，检查边界见[验证指南](validation.md)。
