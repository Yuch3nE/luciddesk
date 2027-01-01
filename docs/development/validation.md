# 验证与兼容边界

本页用于选择检查范围、执行实机验收和记录可复现结果，不是某次构建已经通过验证的声明。先运行与修改相关的检查，再按影响补充集成与实机测试；每次提交记录实际执行项，不将历史测试数量或旧测试结果作为当前结论。环境和完整命令见[构建与验证](build.md)。

## 验证层次

| 层次 | 能确认的内容 | 仍需补充的证据 |
| --- | --- | --- |
| 静态与纯逻辑检查 | 编译、类型、模型约束、序列化和调度状态转换 | 原生 API 在目标环境中的行为 |
| 原生集成测试 | COM、窗口、图形、文件和 IPC 路径 | Explorer 实际交互与第三方扩展表现 |
| 离屏渲染与快照 | 几何、裁剪、像素和布局溢出 | 首帧、动画、输入法及真实合成背景 |
| 实际桌面操作 | 选择、拖放、菜单、层级和可见恢复 | 不同系统、DPI、Shell 扩展组合 |
| 安装包生命周期 | 部署、加载位置、升级、卸载与数据保留 | 不同分发渠道和真实新版本替换 |

应用内的原生 UI 单元测试使用 `pane::test_support::apartment()`，并在窗口、模型和渲染器之前声明其返回的 guard。测试进程保留一个 MTA usage 引用，防止不同测试 STA 之间 COM 完全退出、卸载 `Windows.UI.dll` 后，WinRT 激活工厂缓存仍访问旧虚函数表。每个测试仍运行于 STA，guard 先释放线程图形缓存再退出 OLE；不会改动正式程序。实际最终 COM/进程退出测试继续在独立子进程中使用原始 guard，不受该保活机制遮蔽。

原生 COM、图形、菜单和窗口测试需要合适的 Windows 会话。按说明串行或独立进程执行，避免共享桌面、焦点及 STA 生命周期互相影响。单线程测试只能降低干扰，不能让交互测试适用于无桌面的 CI 会话。

## 按改动选择检查

| 改动范围 | 重点场景 | 详细入口 |
| --- | --- | --- |
| 模型与存储 | 成员归属、标签约束、无效数据、保存失败、备份恢复 | [存储](storage.md)、[标签](pane-tabs.md) |
| 桌面过滤与调度 | 收纳/释放、迟到结果、改名身份、重连和退出恢复 | [成员过滤](hybrid-desktop.md)、[选择时序](selection-latency.md) |
| Shell 菜单 | 鼠标/键盘打开、取消、命令结果、属性及第三方扩展 | [菜单与重命名](pane-item-rename.md) |
| 图形与窗口 | 深浅主题、DPI、首帧、设备失效重建、材质回退与过渡、缓存隔离和释放 | [绘图](rendering.md)、[材质测试](mica-materials.md#验证)、[面板层级](pane-drag-order.md) |
| 设置与多语言 | Fluent 参数、字体覆盖、热切换状态、长文本与输入 | [设置组件](settings-components.md)、[多语言](localization.md) |
| 托盘 | 延迟分派、菜单、图标重建及正常退出 | [运行时托盘](tray.md) |
| 打包与安装 | 同次构建、标记、快捷方式、更新、卸载及数据 | 下文包验收矩阵 |

交换链像素测试必须在完成绘制后、`end_frame` / `Present` 前调用 `readback`。Flip-model 交换链提交后，0 号缓冲区可能已切换到下一帧，不能把它当作刚刚提交的画面。搜索面板通过 `Drawing::draw_frame` 提供提交前的测试入口，正式绘制仍使用 `paint` 完成绘制和提交。

文档修改通常核对源码、命令和本地链接即可；涉及行为的修改按风险补充测试。测试过滤器必须确认实际命中测试，退出码为零但执行零项不能算行为验证。`--ignored` 只运行被忽略的测试，不能替代默认测试集。

## 桌面窗口层级验证

截图退出场景需要在交互桌面上观察过渡过程。让普通应用遮住多个未置顶面板，另保留一个置顶面板。分别用 `Win + Shift + S` 完成选区和按 `Esc` 取消，检查退出瞬间是否有普通面板盖住应用，再确认置顶面板的勾选与实际层级一致。多屏环境分别在主屏和副屏验证。只检查最终顺序会漏掉短暂抬升。参见[任务栏重排](pane-drag-order.md#截图退出时的任务栏重排)。

Win+D 可见性回归需在 Windows 10 和 Windows 11 分别验证。普通面板与置顶面板同时存在时，反复 Win+D、打开任意应用、返回桌面，并执行托盘“显示所有面板”，再组合桌面双击隐藏与恢复。覆盖桌面图标位于 Progman 和 WorkerW 的情况，以及壁纸切换后再次显示面板。检查面板可见性、置顶设置、位置和普通应用的覆盖关系。`pane::window::desktop_owner` 的常规测试覆盖宿主与层级逻辑，`real_shell_show_desktop_preserves_pane_pixels` 在交互桌面验证真实 Win+D 和原生亚克力画刷是否建立。背景模糊效果需另行观察。

Win10 冷启动场景从托盘退出并重新启动 LucidDesk。保留普通窗口，面板出现后立即点“显示所有面板”，按第一次 Win+D 检查是否闪烁，约 2 秒后再按一次，确认普通窗口恢复并盖住面板。每轮都重新启动应用，并记录 Windows 构建号和 LucidDesk 构建号。

修改桌面事件订阅后，在可交互 Windows 会话中分别运行事件投递回归和真实 Shell 回归。

```powershell
cargo test -p luciddesk --bin luciddesk --locked --offline -- pane::window::desktop_owner::tests::stale_topmost_boundary_cannot_raise_a_pane_above_normal_apps --exact --test-threads=1
cargo test -p luciddesk --bin luciddesk --locked --offline -- pane::window::desktop_owner::tests::winevent_delivery_coalesces_work_and_stops_after_settling --exact --test-threads=1
cargo test -p luciddesk --bin luciddesk --locked --offline -- pane::window::desktop_owner::tests::real_shell_show_desktop_preserves_pane_pixels --exact --ignored --test-threads=1
```

记录首轮异常及同环境对照结果，分别标明冷启动手测和自动回归的平台。事件回归验证投递和合并，CPU 开销和切换耗时需单独测量。已执行的结果见[验证历史](validation-history.md#2026-11-09-wind-冷启动修复与事件订阅优化)。

桌面双击隐藏、逐帧采样和 hook 消融的前置条件、命令及指标解释统一见 [Hook 验证指南](hook-validation.md)。该指南区分手势正确性、窗口可见状态和像素合成完成，避免把淡出时长算作 hook 开销。

## 常用自动检查

依赖和工具链就绪后，可按范围选用以下命令；`--offline` 要求依赖已缓存：

```powershell
cargo check --workspace --all-targets --locked --offline
cargo test -p luciddesk-core -p luciddesk-storage -p luciddesk-explorer -p luciddesk-shell --lib --locked --offline -- --test-threads=1
cargo test -p luciddesk-window -p luciddesk-ui --lib --locked --offline -- --test-threads=1
cargo test -p luciddesk --bin luciddesk --locked --offline -- --test-threads=1
cargo test -p luciddesk --test canvas_compat --locked --offline
cargo test -p luciddesk-shell --doc --locked --offline
python tools/validation/check-locales.py
./tools/validation/test-cli-backup-wait.ps1
./tools/validation/test-cli-idle.ps1
```

这些命令不包含默认忽略的交互测试。图形、托盘和 Shell 探针的专用命令见各专题文档。受限桌面、文件占用或工具链缺失造成的失败应记录具体错误，不直接归类为代码回归，也不能视为通过。

当前 Build CI 的检查是本地验收的子集：包含框选纯逻辑、吸附与备份历史、拖动图像透明度、WIC 缩放、窗口帧调度、共享控件及 WARP 彩色 emoji 与 Canvas 离屏测试；框选窗口消息和其他依赖交互桌面的场景仍需本地验收。CI 不自动生成 MSIX。判断某次 CI 的覆盖范围应核对对应提交的工作流和日志。

### 异步通知与线程退出回归

在可交互 Windows 会话中串行运行以下筛选，确认每条命令实际命中测试：

```powershell
cargo test -p luciddesk --bin luciddesk pane::wake::tests --locked --offline -- --test-threads=1
cargo test -p luciddesk --bin luciddesk disconnected_worker --locked --offline -- --test-threads=1
cargo test -p luciddesk --bin luciddesk worker_exit_after_delivering_page --locked --offline -- --test-threads=1
cargo test -p luciddesk --bin luciddesk worker_disconnect --locked --offline -- --test-threads=1
cargo test -p luciddesk --bin luciddesk disconnected_folder_worker --locked --offline -- --test-threads=1
cargo test -p luciddesk --bin luciddesk interrupted_initial_batch --locked --offline -- --test-threads=1
cargo test -p luciddesk --bin luciddesk controller_retries_commands --locked --offline -- --test-threads=1
```

覆盖嵌套通知合并、后续通知仍可送达、重复安装与窗口销毁、通道断开后唤醒、加载状态结束、已有结果保留，以及跨窗口借用释放后的命令消费。实机验收另覆盖桌面收纳/释放、搜索、文件夹、CLI 回执与监控子进程；使用临时项目和隔离数据，完成后恢复原实例并核对数据。

CLI 提交至呈现确认的脚本耗时包含进程调用与轮询开销，不能等同于鼠标松开至像素更新的耗时。Shell/COM 长时间阻塞也不属于通知保护能取消的范围。历史执行结果见[验证历史](validation-history.md#2026-10-31-异步通知与工作线程退出全面排查)。

### 面板性能优化回归

CI 的 `tools/validation/test-control-ci.py` 按精确名称运行覆盖排列、布局、几何、排序、性能与文字缓存等的筛选测试：适合合并的筛选（`BATCHED_FILTERS`，含文字缓存 `pane::label::cache_tests::` 以及 `pane::control::geometry::tests::`、`pane::control::organize::tests::`、`pane::window::scheduling::tests::`）合并为一个串行批次进程运行，其余测试逐例启动独立进程隔离原生 UI 状态。每项测试预算 60 秒，进程超时按批次项数累加（项数 × 60 秒）。每个筛选前缀必须命中测试，失败、忽略或零用例均不能视为通过；筛选逻辑另有 Python 单元测试。可用 `python tools/validation/test-control-ci.py --offline` 在本地复现，添加 `--release` 使用 Release 测试配置。

以下测试验证优化前后的行为约束，不使用耗时阈值判断通过，也不等同于性能基准或全项目覆盖率证明。

| 测试入口 | 覆盖内容 |
| --- | --- |
| `pane::model::performance_tests` | 滚动及真实图片替换复用缓存；改名、增删、重排、坐标、图标大小、网格缩放和排列模式变化后，热缓存与冷测量一致；字体缓存失效；空面板与越界滚动；稀疏网格八个调整方向、负坐标、100%/125%/150%/200% DPI 下按需行测量与完整行测量一致 |
| `pane::label::cache_tests` | 相同输入复用原生文字布局；文字、字体、字号、缩放、宽度、DPI、行数区分缓存；容量上限、替换和最近使用淘汰 |
| `pane::sorting::tests` | 读取前和读取中取消、正常完成及空集合；快照顺序无关但成员变化可检测；已提交的内容或面板变化立即取消任务并释放结果通道；迟到结果不写入；正常排序与重复点击 |
| `pane::render::tests::horizontal_scroll_bounds_gpu_cache_for_wide_rows` | WARP 下固定网格与自由摆放两种模式的 1000 项宽行横向滚动（固定 1.0 缩放）：GPU 图标缓存上限不超过 6 张（视口加两侧各一列缓冲）、单次绘制上传增量不超过 4（隐藏列不上传），且仅保留当前可见或此前已上传的相邻列图标 |
| `pane::render::tests::scrolling_releases_offscreen_icon_textures` | 纵向滚动后纹理不持续累积，滚回后重新显示 |

先运行定向回归，再串行运行主程序完整默认测试集，以发现共享字体、COM 和图形缓存状态的跨用例影响。

```powershell
cargo test -p luciddesk --locked --offline --bin luciddesk -- 'pane::model::performance_tests::' 'pane::sorting::tests::' 'pane::label::cache_tests::' 'horizontal_scroll_bounds' --test-threads=1
cargo test -p luciddesk --locked --offline --bin luciddesk -- --test-threads=1
```

纹理上传计数只在 `cfg(test)` 中启用。取消测试验证停止后续读取，不能据此推断已经阻塞的系统文件调用会立即返回。混合 DPI 跨屏、真实驱动及网络文件系统阻塞仍需实机验收。

### 字体与多语言布局回归

验证字体切换后的多语言布局时，将以下五项放在同一进程串行执行。`FAMILY` 中的空字符串表示跟随语言自动选字。测试退出时应恢复原始值，直接保存 `fonts::family()` 的返回值会把当前语言解析出的字体固定下来，影响后续语言的文字测量。

```powershell
cargo test -p luciddesk --bin luciddesk --locked --offline -- --test-threads=1 `
  font_switch_updates_live_layout_persists_and_missing_fonts_fall_back `
  folder_and_search_pages_offer_only_applicable_overrides_and_fit_all_locales `
  general_settings_fit_the_minimum_window_in_every_language `
  layout_offers_only_the_controls_that_apply_to_the_current_view `
  panel_long_labels_scroll_only_inside_their_text_bounds
```

如果布局断言失败，去掉第一项字体切换测试，再将失败项逐个放入新进程对照。只有组合运行失败时，优先查找前序用例遗留的全局状态。单独运行也失败时，记录语言、视图、`scroll_max`、`description_tips` 和 `scroll_labels`，检查[单面板布局与文本测量](settings-components.md#布局与文本测量)及最近修改的译文。

## 实机验收流程

1. 记录源码提交、工作区是否有未提交修改、构建配置和目标架构；准备同次构建的 EXE、桌面 DLL 与符号。
2. 使用隔离数据目录或可恢复的测试数据，记录测试前的配置、布局和已安装版本。会注册正式 MSI 产品身份、安装/卸载或终止进程的工具需先确认影响范围。
3. 执行正常路径，再覆盖取消、重复输入、处理中关闭窗口和失败重试；检查最终文件、配置与窗口状态，不能只看消息发送成功。
4. 退出后检查桌面恢复、Explorer 中的模块及 DLL 文件占用，记录等待时间；主进程已结束不等于桌面组件已释放。
5. 清理测试安装、临时签名信任及测试数据，恢复测试前的运行状态，记录任何未恢复项。

界面验收至少区分深浅主题、最小与常用窗口尺寸、100%/150%/200% DPI。混合 DPI、负坐标屏幕和热插拔必须在对应环境验证，单屏缩放不能代替跨屏操作。设置离屏快照的导出及范围见[设置组件](settings-components.md)。

## 安装包验收矩阵

所有包先核对版本、构建来源、EXE/DLL 配对及 SHA256，再验证运行行为。

| 包类型 | 部署与运行 | 更新与清理 |
| --- | --- | --- |
| 普通 ZIP | 无安装或便携标记，确认默认用户数据目录及环境变量覆盖 | 使用 `-standard.zip` 原位更新，验证冲突提示、自建文件保留和中断恢复 |
| 便携版 | `portable` 标记、程序旁 `data`、中文或空格路径、移动目录后运行 | 退出后覆盖真实新版、数据保留、DLL 释放 |
| EXE 安装版 | `installed` 标记、安装范围、开始菜单和可选桌面快捷方式、Inno Setup 安装记录 | 应用内升级、运行中安装预检、卸载时保留或清理当前账户的默认数据 |
| MSI 安装版 | `installed` 标记、安装范围、开始菜单快捷方式、Windows Installer 产品注册 | 同范围 MSI 升级、修复、卸载清理及数据保留，验证不能与 EXE 版互相覆盖 |
| MSIX | `msix` 标记和真实包身份、WindowsApps 内主程序、缓存 DLL 实际加载路径 | 停止及运行中更新、缓存修复、旧组件占用和卸载清理 |

`tools/validation/test-installer.ps1` 使用随机产品名称和 UpgradeCode 验证 MSI 生命周期；`-AllUsers` 需要管理员会话。夹具不检查真实 Explorer 组件，不代表正式产品的完整桌面生命周期通过。

`tools/validation/test-package-lifecycle.py` 支持 `portable`、`unload` 模式，会启动应用并操作桌面组件，运行前应退出现有 LucidDesk。`tools/validation/test-desktop-sync.ps1` 执行文件夹监听重复回归，并可选运行两项只读桌面探针；每项必须实际执行一个测试，启用真实桌面检查前先阅读脚本的影响范围。这些工具不是纯文档检查的默认步骤。

### 便携版跨版本更新

退出正在运行的 LucidDesk，在交互桌面使用两份已校验的便携 ZIP。目标包版本须与当前源码版本相同。测试从临时目录启动旧版，使用当前源码中的更新逻辑验证退出、替换、重启和清理。新旧进程都显式设置 `LUCIDDESK_DATA_DIR`，还需在未设置该变量时单独验证便携标记选址。新版首次启动前，测试会逐字节比对四个必需的 EXE 和 DLL 与解压文件，并检查配置和工作区数据库是否保持原样。下载、用户确认和旧版随包更新器仍需单独验证。

```powershell
$env:LUCIDDESK_TEST_PORTABLE = 'true'
$env:LUCIDDESK_TEST_OLD_ZIP = 'D:\packages\old.zip'
$env:LUCIDDESK_TEST_OLD_VERSION = '0.28.9'
$env:LUCIDDESK_TEST_ZIP = 'D:\packages\current.zip'
cargo test -p luciddesk --bin updater --locked --offline -- lifecycle_tests::real_zip_upgrade_preserves_workspace --ignored --exact --test-threads=1
```

### MSIX 的必要前提

从不带插件的普通生产包生成 MSIX，不使用便携包作为输入。安装测试使用受信任签名、实际部署到 WindowsApps 的包；未签名产物只适合相应打包检查，展开目录注册不能代替 WindowsApps 安装验证。构建、身份与签名方法见 [MSIX 打包与运行](../msix.md)。

模式分流需覆盖：标记与包身份同时满足时从包缓存加载 DLL。只有合法标记、系统明确返回无包身份时，从程序目录加载 DLL。更新入口仍受标记限制，此时不启用独立更新器。检查 Explorer 实际加载的 DLL 路径与内容哈希，不能只以应用窗口成功出现判断部署正确。

### 更新场景

| 场景 | 记录与检查 |
| --- | --- |
| 应用已退出 | 新包安装、首次启动、版本、布局与配置保留 |
| 应用运行中普通更新 | 部署结果和错误码；若因占用拒绝，确认原安装仍可用 |
| 强制关闭后更新 | 旧进程结束、组件释放、新包部署及手动启动结果 |
| 新旧 DLL 内容不同 | 新哈希目录被实际使用，旧副本只在可释放时清理 |
| 同一二进制仅提高包版本 | 只能验证部署流程和相同内容缓存复用，不能证明新 DLL 切换成功 |

PowerShell 侧载更新与 App Installer、Microsoft Store 自动更新分开记录。`-ForceTargetApplicationShutdown` 不负责重新启动 LucidDesk，不能把未自动启动判定为应用恢复失败。一次侧载成功也不能证明商店渠道已经验收。

### 异常与缓存恢复

分别测试正常退出、强制终止主进程和可复现的真实崩溃。强制终止可验证控制端消失后的恢复，但不能证明某条异常路径没有问题；主程序崩溃也不能代替 Explorer 内 DLL 崩溃分析。

缓存检查覆盖缺失、损坏、并发部署和旧文件占用，记录修复后的哈希及实际加载路径。卸载时分别检查包注册、LocalState 组件缓存和应用配置数据，不能把 DLL 缓存清理等同于全部用户数据清理。具体数据归属见[存储](storage.md)。

## 平台与兼容边界

- 最低系统要求为 Windows 10 1809（Build 17763）x64。Windows 11 x64 为主要验证和维护平台，其他 Windows 版本的反馈不能代替本次构建在相应版本上的验收。
- 桌面过滤依赖运行期探测的 Shell 视图接口。系统更新后需分别验证过滤、精简菜单的扩展命令与经典菜单交接。
- ARM64、远程桌面、多显示器热插拔和混合 DPI 需要对应环境，不能由单机启动成功推断完整支持。
- 多语言自动检查覆盖资源与部分布局。译文审校情况按实际记录报告，自动检查无法判断用词是否自然。输入法、改名和系统菜单仍需实机验证。
- 第三方 Shell 扩展可能阻塞或改变菜单行为，应记录扩展、目标文件类型及最终命令结果。
- 图形测试需区分硬件路径与 WARP；软件路径通过不能替代目标驱动上的合成、首帧和动画检查。

## 尚待实机验收

多显示器及混合 DPI、另一 Windows 登录会话、已安装 MSIX 的运行与更新、真实显卡设备丢失后的恢复仍需对应环境。单屏离屏测试、WARP 测试和模拟错误注入均不能替代这些验收。

## 结果记录与诊断

每次验收至少记录以下内容：

| 项目 | 需要的信息 |
| --- | --- |
| 产物 | 源码提交、未提交修改、版本、构建配置、架构、包类型与哈希 |
| 环境 | Windows 构建号、显示器/DPI、渲染路径；相关 Shell 扩展或分发渠道 |
| 执行 | 完整命令、实际命中的测试、退出码、操作步骤和测试数据 |
| 结论 | 预期与实际结果、失败证据、未执行或无法覆盖的场景 |
| 清理 | 测试前后安装、数据、信任和运行状态，未恢复项 |

不要将“未执行”“环境阻塞”和“失败”写为通过。延迟或内存比较应保持数据规模、机器、窗口数量和采样方法一致，报告实际测量，不使用调度常量替代性能数据。

崩溃分析保留同次构建的 EXE、DLL 和 PDB；重新构建可能覆盖 `target/production` 中的符号。日志、转储和临时产物留在本地 `target` 或报告附件中，数据与隐私要求见[贡献指南](../../CONTRIBUTING.md)。

使用诊断包中的 `Trace-Rendering.cmd` 运行同一份配置并复现问题。记录操作顺序、系统版本、DPI 和材质，按[渲染诊断说明](../../tools/render-diagnostics/RENDER-TRACE.md)保存日志。需要采集崩溃信息时见[崩溃转储说明](../../tools/render-diagnostics/CRASH-DUMPS.md)。这些脚本不随常规便携包分发。

## 历史记录

历次构建的检查结果、环境限制和当时的实现说明见[验证历史](validation-history.md)。旧记录不代表当前行为或本次构建已通过；桌面隐藏、逐帧检查及消融方法见[Hook 验证指南](hook-validation.md)。
