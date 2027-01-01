# 构建与验证

本文覆盖本地构建、打包、自动检查与发布。测试覆盖范围以[验证指南](validation.md)为准，安装和真实桌面测试需先确认运行实例与数据目录。

本文命令均从仓库根目录执行，适用于 Windows 上的 PowerShell 7（`pwsh`）。安装器测试涉及 junction 清理，使用 PowerShell 7，避免 Windows PowerShell 5 的相关删除异常。

## 应用内更新校验

默认发布的 EXE 安装版、普通 ZIP 和便携 ZIP 都包含独立的 `updater.exe`。MSI 沿用 Windows Installer 升级流程，MSIX 由安装来源管理更新。应用将更新器复制到临时目录并启动。更新器下载发行包并校验 SHA-256，经用户确认后等待原进程结束，更新原目录并重启。客户端更新不需要 PowerShell。

客户端通过 HTTPS 从 CNB 或 GitHub 查询目标版本和匹配的包型，核对文件名、大小与 `.sha256`。自动模式还会核对同版本的官网清单。完整性校验依赖发布渠道可信，排查冲突时参见[应用更新检查](#应用更新检查)。

发布和刷新附件前，CI 均验证发行包及对应 `.sha256`。使用旧更新机制的版本需先手动安装一个支持此校验方式的版本，此后可在“设置 → 关于”更新。

主程序与更新器分别嵌入 `app/assets/luciddesk.ico` 和 `app/assets/updater.ico`。`tools/package.ps1` 调用 `tools/assets/verify-app-icon.ps1`，按可执行文件名选择对应的源图标，逐帧检查资源后再打包。更换其中一个图标时需保留另一个程序的独立资源。

## 环境

- 主要使用 Windows 11 x64 交互桌面验证，Explorer 正常运行；Windows 10 已由用户完成实机验证，平台边界见[验证与兼容边界](validation.md)。
- Rust MSVC 工具链。`rust-toolchain.toml` 固定本地与 CI 使用 Rust 1.101.0，使用 edition 2024，并安装局部绑定生成器需要的 `rustfmt`。
- Visual Studio C++ 构建工具与 Windows SDK，用于链接 Win32 库。

首次获取依赖时省略 `--offline`。已有锁文件和依赖缓存后，可按以下方式离线构建。

## 构建与启动

```powershell
.\tools\use-windows-toolchain.ps1
cargo build -p luciddesk -p luciddesk-explorer -p luciddesk-cli --locked --offline --target-dir target
$env:LUCIDDESK_DATA_DIR = Join-Path $PWD 'target\dev-data'
& .\target\debug\luciddesk.exe
```

命令显式指定 `--target-dir target`，使启动路径与下方的插件部署路径一致。主程序与 Hook DLL 必须来自同次构建，位于同一目录。当前应用使用视图过滤协议 v1，数据库为 `workspace.db`，全局设置为 `config.toml`。启动参数见下文；数据库结构不兼容时保留原文件并报告错误。

主程序未定义可选 Cargo feature（默认 feature 集为空），桌面过滤使用 `FilterSession`，精简菜单由主程序绘制。发布构建由 `tools/package.ps1` 显式传入 `--no-default-features`；诊断日志级别是运行时配置而非 Cargo feature，监控插件定义的 `test-diagnostics` 仅用于插件验收。`luciddesk-winapi-sys` 另有 `std` feature。

Release 在工作区 `Cargo.toml` 中统一启用 Thin LTO 和 `codegen-units = 1`，本地、安装包与 CI 共用，优化级别仍为默认的 3。此配置减少发布二进制体积，但会增加优化与链接时间；Debug 配置不受影响。PDB 是独立调试符号，不随安装包分发，不能将其大小计入 EXE。

运行验证后移除临时环境变量：

```powershell
Remove-Item Env:LUCIDDESK_DATA_DIR -ErrorAction SilentlyContinue
```

## 可选插件

默认安装包和 ZIP 不附带插件；`cargo build --workspace` 会编译插件 crate，但不会自动部署 DLL。主程序重启后从 EXE 同级 `plugins` 目录加载插件。

```powershell
# 编译监控 DLL 并部署到 target/debug/plugins
./tools/build-plugins.ps1 -Offline
# 显式生成带监控插件的开发包
./tools/package.ps1 -SystemMonitorPlugin -Offline
# 验证真实 DLL 加载与缺失插件行为
./tools/validation/test-plugins.ps1 -Offline
# 交互桌面下验证监控子进程关闭和故障恢复
./tools/validation/test-monitor-process.ps1 -Offline
```

插件无需额外 helper EXE；主程序使用同一构建的私有 `--monitor-child` 入口承载监控。SDK `luciddesk-plugin-api` 和宿主库 `luciddesk-plugin-host` 继承工作区版本。监控 DLL 的 crate 独立编号为 `0.1.0`，C ABI 和 JSON 协议当前均为 1。接口和部署约束见[插件开发指南](plugins.md)。

`tools/package.ps1` 在 `target\production` 构建并取件，显式禁用默认 feature。插件的 `test-diagnostics` 仅用于验收。

`LUCIDDESK_DATA_DIR` 仅影响该环境下启动的程序。无需自定义目录时，在启动前移除该环境变量；若仍有旧变量或 `portable` 标记，则继续按数据路径优先级选择目录，见[存储](storage.md)。

可选标题参数示例（会设置首个面板的标题，包括已有工作区中的首个面板）：

```powershell
& .\target\debug\luciddesk.exe --title '工作'
```

如果正在运行的程序占用了原构建产物，可以先编译到独立目录：

```powershell
cargo build -p luciddesk -p luciddesk-explorer --locked --offline --target-dir target\convergence-check
```

退出旧实例后，再从 `target\convergence-check\debug` 启动新程序。不要同时运行新旧实例以测试桌面 Hook。

## 发布打包

### 普通 ZIP

生成包含同次构建的 EXE、Hook DLL、使用说明、构建信息与校验值的免安装发布包：

```powershell
.\tools\package.ps1 -Offline
```

普通 ZIP 输出到 `target\packages\版本-修订-时间戳`，文件名为 `LucidDesk-<版本>-windows-x64-standard.zip`。配置默认保存在 LocalAppData。输出目录中的 `dirty` 和 `build.json` 的 `uncommittedChanges` 只反映已跟踪文件的改动。GitHub Actions 的 Build CI 工作流执行未被测试覆盖的目标编译、核心与存储、多语言、更新检查、框选规则、拖动图像透明度、WARP 彩色 emoji 与 Canvas 兼容测试，以及工作区文档示例。打包任务成功后上传 EXE 安装包、普通 ZIP、便携 ZIP 及 SHA256 校验文件；需要窗口、焦点或 Explorer 的桌面 UI 测试仍在交互会话运行。

### EXE 与 MSI 安装包

默认使用 Inno Setup 7.1.1（x64 编译器） 生成 EXE。MSI 使用 WiX 5.0.2，构建机需要 .NET SDK 8 或更新版本。准备脚本将工具放到项目的 `target/tooling`。

```powershell
# 默认：EXE
.\tools\ensure-inno.ps1
.\tools\package.ps1 -Installer -Offline

# MSI
.\tools\ensure-wix.ps1
.\tools\package.ps1 -Installer -InstallerFormat Msi -Offline

# 使用同一份程序文件生成 EXE 和 MSI
.\tools\package.ps1 -Installer -InstallerFormat Both -Offline

# 一次构建生成默认发布包：普通 ZIP、便携 ZIP 和 EXE
.\tools\package.ps1 -All -Offline
```

`-InnoCompiler <ISCC.exe>` 可指定已有的 Inno 编译器。未传 `-Installer` 或 `-All` 时仍只生成 ZIP。`-All` 默认生成普通 ZIP、便携 ZIP、EXE 及各自 SHA256。CI 显式使用 `-All -InstallerFormat Exe -NoPlugins`，只准备 Inno Setup，不生成 MSI。本地需要同时生成 MSI 时使用 `-All -InstallerFormat Both` 并先准备 WiX。

EXE 由 `tools/packaging/build-exe.ps1` 编译，MSI 由 `tools/packaging/build-msi.ps1` 编译。两个生产入口均核对传入版本与 `build.json`，并验证完整 Skill 文件、清单哈希及内嵌导出的一致性；安装后的目录固定为 `skills/luciddesk-control/`。独立打包使用同样检查，MSI 隔离测试产品仍可使用 `-TestFixture`。

CI 的 `test_installer_payload.py` 将 EXE 清单与技能源目录比较，新增参考文件时缺项即失败；Windows 上 `test_msi_payload.py` 生成 WiX 清单并验证所有 Skill 文件的安装位置和内容，无需安装到系统。`test_refresh_release.py` 覆盖带/不带 MSI 的附件校验及损坏 MSI 的拒绝。

本地 EXE 默认采用 `lzma2/fast` 固实压缩以缩短打包时间。CI 发布打包使用 `-ExeCompression Max`，只影响安装包压缩，不改变程序的编译参数。本地也可选择 `Normal` 或 `Max`。

CI 按准备脚本版本缓存 Inno 编译器。Build CI 将 Windows 测试与发布打包放在两个独立 runner 上并行执行，分别使用 `target/ci-tests` 和 `target/production` 缓存。需要原生状态隔离的测试仍单独运行。发布任务必须等待 metadata、build 和 package 全部成功，手动替换 Release 仍要求整个源工作流成功。并行打包可能在测试失败时产生供排查的构建附件，但不会因此发布。

两个任务分别准备依赖，首次运行分别建立缓存。比较 CI 耗时时，应对照相同缓存状态下的 Actions 步骤。

默认 CI 不准备 WiX、不生成或安装 MSI，只检查 WiX 文件清单；需要验证真实 MSI 安装时手动运行下方安装器测试命令。MSI 构建在 `target/msi-cache` 中复用 WiX CAB 压缩缓存和安装检查 DLL；DLL 按源码、构建脚本、工具链及测试模式隔离，并校验文件哈希。MSI 仍执行默认校验，不生成未发布的 `.wixpdb`。

产物位于 `target/installers/版本-修订-时间戳`。`installer/LucidDesk.iss` 定义 EXE 安装流程；`installer/LucidDesk.wxs` 定义 MSI 文件、快捷方式和升级规则，`msi-actions.cpp` 检查进程退出及组件占用。安装范围、静默参数和旧版迁移见[安装版说明](../installer.md)。应用与快捷方式使用固定 AppUserModelID `Yuchen95.LucidDesk`；MSI 升级身份由固定 UpgradeCode 管理。

### 应用更新检查

[MSIX 版](../msix.md#更新与卸载)由商店或原安装渠道管理，不向 CNB、GitHub 或官网查询新版本。以下检查与下载流程适用于独立发行版。

客户端通过后台 WinHTTP 检查稳定版，沿用 Windows 代理或显式配置的 `HTTPS_PROXY` HTTP 代理。检查由运行时共享，关闭设置窗口不会终止任务。发布时将根目录 `version.json` 与 Cargo 工作区版本同步，标签构建校验后将它上传为 Release 附件。

- **检查周期**由 `config.toml` 的 `[updates].auto_check` 控制，默认开启。启动约 45 秒后首次检查，正常间隔为 1 小时，自动检查失败后 20 分钟重试。关闭开关会取消当前自动检查，仍可手动检查。每次运行对同一新版只自动提示一次，后台失败不弹窗。
- **线路选择**由 `[updates].download_route` 控制。默认 `auto` 并发请求 CNB 与 GitHub 的版本信息，首个有效响应后最多再等 500 毫秒。优先选择已收到的较新正式版，同版本比较请求耗时。GitHub 的 `version.json` 返回 404 时回退到 Releases API。固定为 `cnb` 或 `github` 后，检查、获取新版说明与下载都只走指定来源。
- **包校验**按安装类型匹配文件和 `.sha256`。自动模式还读取[官网清单](website-deployment.md) `release.json`，同版本的文件名、大小或 SHA-256 冲突时停止更新。官网不可用或版本不同仍须通过来源校验。下载失败或持续低速时允许自动换线重试，沿用已确定的校验值。
- **当前版本说明**来自构建时嵌入的双语更新日志，按 Cargo 版本提取。验证命令为 `cargo test --locked -p luciddesk --bin luciddesk bundled_notes_contain_only_the_installed_release_in_both_languages`。

### ZIP 更新事务与重启

`app/src/updates/install.rs` 在后台准备更新器，准备阶段允许取消。普通和便携 ZIP 由 `app/updater/package.rs` 按已安装的 `build.json` 校验目标路径。`completeFileList` 为真时，除清单自身外，已有同名文件必须属于安装清单。早期清单可能缺少顶层手册，对旧包保留兼容处理。预检完成后和请求原程序退出前，分别在安装卷核对复制 EXE、DLL 所需的额外空间。

`package/transaction.rs` 通过受保护的文件句柄备份和替换，跳过内容相同的非二进制文件。替换失败时逆序回滚。重启阶段单独处理，`restart.rs` 最多等待 30 秒。支持 `signalsReady` 的版本优先使用就绪事件，否则检查新进程的托盘窗口。未确认启动时保留 ZIP 恢复目录，避免自动降级已经迁移的数据。排查步骤见[更新器日志](logging.md)。

### 安装器验证

验证命令（MSI 安装器测试使用随机测试产品名称和 UpgradeCode、快捷方式名称和工作区临时目录，安装与卸载自己的测试注册项）：

```powershell
cargo test -p luciddesk --bin luciddesk updates::tests --locked --offline
.\tools\validation\test-installer.ps1 -SourcePath '<普通 ZIP 解压目录>'
# 在管理员 PowerShell 中验证 Program Files 安装、升级和卸载
.\tools\validation\test-installer.ps1 -AllUsers -SourcePath '<普通 ZIP 解压目录>'
# 可选。测试进程通过 WinHTTP 访问 GitHub 和 CNB，Cargo 仍使用离线依赖。
cargo test -p luciddesk --bin luciddesk --locked --offline -- updates::tests::live_route_latency --ignored --exact --nocapture
```

### 日志系统

常规日志、内存保留、级别过滤、输出故障、panic 记录和复制报告的接入约定见[日志与诊断](logging.md)。

### 便携与诊断包

便携版使用以下命令，产物位于 `target\portable\时间戳`，含 `portable`，配置保存在包旁的 `data` 中：

```powershell
.\tools\package.ps1 -Portable -Offline
# 排查问题时另行生成带诊断脚本的便携包
.\tools\package.ps1 -Portable -RenderDiagnostics -Offline
```

诊断包附带 `Trace-Rendering.cmd`，用于记录默认渲染路径的日志。详见[渲染诊断说明](../../tools/render-diagnostics/RENDER-TRACE.md)和[崩溃转储说明](../../tools/render-diagnostics/CRASH-DUMPS.md)。常规便携包不分发这些脚本。重新构建会覆盖 `target\production` 中的符号文件，请提前保存同次构建的 EXE、DLL 和 PDB。

### MSIX

MSIX 从不带插件的普通生产包生成，不使用便携包作为输入；包身份、签名和缓存行为见[MSIX 打包](../msix.md)。当前 Build CI 不自动生成 MSIX。

## 自动检查

Build CI 在恢复 Cargo 缓存后统一执行 `cargo fetch --locked --target x86_64-pc-windows-msvc`，后续 Rust 检查、测试与生产打包均离线执行。元数据任务单独验证 CLI JSON Schema、发布清单、多语言与测试筛选规则；Schema 验证依赖固定在 `tools/validation/requirements-ci.txt`，安装到临时虚拟环境，不进入应用或安装包。

同一非标签引用的新运行会取消旧工作流；标签构建不会自动取消。任务和关键步骤设置超时，打包任务摘要列出主程序、CLI、更新器和桌面 DLL 的体积，Actions 构建附件保留 14 天。发布仍只生成 EXE、普通 ZIP、便携 ZIP 及校验文件。

先执行与修改相关的检查，再按风险补充 Windows 实机验证。以下命令不包含默认跳过的交互测试：

```powershell
cargo check --workspace --all-targets --locked --offline
cargo test -p luciddesk-core -p luciddesk-storage -p luciddesk-explorer -p luciddesk-shell --lib --locked --offline -- --test-threads=1
cargo test -p luciddesk --bin luciddesk --locked --offline -- --test-threads=1
cargo test -p luciddesk --test canvas_compat --locked --offline
```

UI 测试按单线程执行，降低原生窗口与 COM 消息的相互干扰。部分 Shell 测试需要实际桌面权限；受限会话中的失败应与代码回归区分，并记录具体错误。

搜索层级测试会激活真实窗口，需单独运行。图形退出测试启动三个独立子进程，检查图形资源释放和进程退出。在 Windows 10 上，每个子进程还会用 WARP 模拟面板重绘后打开临时窗口。预热 12 轮后再创建和释放 48 个交换链，检查事件句柄是否持续增加。

```powershell
cargo test -p luciddesk --bin luciddesk --locked --offline -- pane::search::tests::editor_click_raises_search_among_panes_but_tray_activation_stays_on_desktop --ignored --exact --test-threads=1
cargo test -p luciddesk --bin luciddesk --locked --offline -- pane::native_graphics::shutdown_tests::graphics_caches_release_before_apartment_and_process_exit --exact --test-threads=1
```

设置页渲染测试默认不写图片。需要视觉检查时，设置环境变量 `LUCIDDESK_TEST_EXPORT_SNAPSHOTS=1` 后运行 `settings_layout_and_rendering_at_multiple_scales`，图片输出至 `target/settings-*.bmp`；检查后移除该环境变量即可恢复无图片写入的常规测试。

Canvas 集成测试可能连带构建主程序；若可执行文件正被占用，在命令末尾添加 `--target-dir target\convergence-check`。

托盘交互测试默认跳过，需要在实际 Windows 通知区域中单独执行：

```powershell
cargo test -p luciddesk tray::tests --bin luciddesk --locked --offline -- --ignored --test-threads=1
```

## 生成绑定

生成器是独立工具，不是应用构建依赖：

```powershell
./tools/windows-bindings/fetch-metadata.ps1
cargo run --locked --offline --manifest-path tools/windows-bindings/Cargo.toml
cargo run --locked --offline --manifest-path tools/windows-bindings/Cargo.toml -- --check
```

首次运行还需执行 `cargo fetch --locked --manifest-path tools/windows-bindings/Cargo.toml --target x86_64-pc-windows-msvc` 下载独立工具的依赖。获取并校验固定版本的 Windows SDK 元数据后，可离线生成 `crates/luciddesk-winapi*` 和 `crates/luciddesk-window/src/composition/bindings/` 下的源码。`--check` 生成到临时目录并逐字节核对，Windows CI 也运行此检查。修改 API 筛选清单时，同时提交筛选文件、工具锁文件和生成结果。边界说明见[绘图与绑定](rendering.md)。

## 真实桌面验证

自动测试不能代替实际拖入、拖出、排序、重命名、退出恢复及混合 DPI 检查。检查范围见[验证与兼容边界](validation.md)。过滤、排序和退出恢复的实机测试见[成员过滤](hybrid-desktop.md#过滤回归)。

数据目录仅支持 `LUCIDDESK_DATA_DIR` 覆盖、便携标记和默认 `%LOCALAPPDATA%\LucidDesk`；详见[品牌规范](../brand.md)。

## GitHub Release

Build CI 在推送标签或手动启动时运行。普通分支推送和 PR 不触发。手动构建仅上传 Actions 附件，不发布 Release。发布标签支持 `<版本>` 和 `v<版本>`（例如 `0.14.0` 或 `v0.14.0`）。公开仓库 `Yuch3nE/luciddesk` 核对标签与应用 Cargo 版本，完成检查与普通包、便携包及安装包打包，再发布对应 GitHub Release；其他标签会在版本校验阶段报错。同步本地仓库时需要一并同步标签；已触发的运行可在 Actions 页面重新运行。

CI Release 包含 `-setup.exe`、`-standard.zip`、`-portable.zip`、各自的 `.sha256` 和 `version.json`，共七个附件。发布前先验证三份校验文件。重跑时同步更新正文与同名附件。发布权限仅授予独立的 Release 任务。

`tools/release/release-notes.py` 读取已发布的正式版列表，跳过草稿、预发布版和当前或更高版本。正文先说明各文件用途，再列出上一正式版至当前标签的变更和完整差异链接。两份 Changelog 在该范围内的版本列表必须一致，且都要能找到上一正式版。各版本按中文、英文顺序呈现，保留主题分组和升级提示，相对链接指向当前标签。编写和验证步骤见[用户更新日志规范](changelog-authoring.md)。

推送到 `main` 的双语更新记录、发布说明生成器及测试、工作流自身或其 `paths` 列出的 Cargo 清单和锁文件改动会触发 `Sync release notes`，只同步当前应用版本已存在的 Release 正文，支持带或不带 `v` 的标签。这个任务不编译程序，不创建或移动标签，也不替换附件；修改旧版本说明时需同步对应版本的 Release 正文。

已被 WinGet 清单引用的 EXE 不得用以下流程替换，应发布新版本并提交新清单，以保持已提交 SHA256 有效。其他情况下，需要用已验证的 CI 包替换现有 Release 附件时，手动运行 `Refresh release packages`，填写现有版本标签、成功的 Build CI 运行 ID 和完整源码提交 SHA。流程核对构建来源、包内版本与提交、各个包及二进制的校验值，再上传对应附件（当前 CI 为三包六附件；校验器也兼容带 MSI 的四包八附件）并核对 GitHub 返回的摘要；上传成功后清理旧名称的普通 ZIP，在正文注明实际构建提交。它不重新编译，也不移动标签。

也可修改 `.github/release-refresh.json` 中的同名字段并推送到 `main`，触发同一刷新流程；只改流程或其他代码不会触发这条发布请求。


### 同步正式版到 CNB

`.github/workflows/cnb-release.yml` 在符合条件的标签构建成功后运行，也支持手动指定正式版标签。仓库变量 `CNB_REPO` 指定目标仓库，`CNB_TOKEN` 通过 Actions Secret 提供。工作流同步版本标签和正式版附件，验证匿名下载后才同步触发工作流时的 GitHub `main` 分支头。该分支头可能包含标签之后的提交，复现安装包应检出对应标签。

手动补齐历史标签时可启用 `sync_all_tags`。只有标签的版本不会因此生成正式 Release。修改同步逻辑后运行 `node --test tools/validation/test-cnb-release.mjs`。

## WinGet 分发

Windows x64 MSVC 构建通过 `.cargo/config.toml` 的 `target-feature=+crt-static` 静态链接 C 运行库，覆盖主程序、CLI、更新器和 Explorer DLL（包括 bundled SQLite）。Inno Setup 安装前从临时目录执行 `updater.exe --wait-desktop-component`，不能依赖已安装目录中的 DLL 或用户预装的 VC++ Redistributable。

`test-agent-package.ps1` 在执行 CLI 前调用 `test-runtime-dependencies.ps1`，用 MSVC `dumpbin /DEPENDENTS` 检查主程序、CLI、Explorer DLL 的普通及延迟加载导入。非 MSIX 目录还检查 `updater.exe`，有 `plugins/` 时同时检查其中的 DLL；若仍依赖 VCRUNTIME、MSVCP 等可再分发运行库，打包立即失败。EXE、MSI、MSIX 和 ZIP 共用此入口，CI 打包也执行检查。环境中的 `RUSTFLAGS` 覆盖可能使静态链接配置失效，因此以最终 PE 导入检查为准。系统自带的 Windows DLL 不受此限制。

此检查验证直接导入依赖，不替代干净 Windows 的首次安装、升级、卸载和桌面组件运行验收。已发布的 0.20.1 仍使用动态运行库，WinGet 清单必须保留其 VC++ 依赖；源代码修复不会改变旧附件，不得覆盖已发布版本的 EXE。

清单与验收记录位于 [installer/winget](../../installer/winget/README.md)。它引用正式 Release 中的 Inno Setup EXE；本仓库 CI 继续仅发布 EXE 与两种 ZIP，不生成 MSI，也不自动向 WinGet 提交版本。先发布不可变的正式 EXE，再核对版本、下载地址、SHA256、安装范围和静默安装行为，最后提交清单。

仓库中的 0.20.1 清单是该版本的历史提交记录，应用升级到新版本时不能直接改写旧目录或填入尚未构建的哈希。正式包已验证当前用户同版本静默覆盖安装；跨版本升级与卸载由隔离测试包验证，不能替代干净系统或历史正式版本的完整验收。

## 版本编号

应用版本以根目录 `Cargo.toml` 的 `[workspace.package].version` 为唯一构建来源；主程序、CLI 和 `crates/` 下的内部组件通过 `version.workspace = true` 继承。关于页和 Windows 文件版本通过 Cargo 提供的版本环境变量自动读取解析后的版本。Git 中最后一次明确的应用版本提交作为递增基准，标签用于标识发布点；标签落后时不能回退到旧版本。一个发布批次按影响最大的变更递增一次，不按提交数量累计。

项目在 `0.x` 阶段采用以下约定：新增功能递增次版本并将修订号归零；只有兼容修复时递增修订号。破坏兼容性的变更在 `0.x` 阶段递增次版本并明确记录迁移要求；稳定的兼容性承诺从 `1.0.0` 开始。进入 `1.x` 后，破坏兼容的变更递增主版本。参见 [Semantic Versioning 2.0.0](https://semver.org/lang/zh-CN/)。

已有版本记录和 Git 标签不追溯重编号。尚未发布的变更先记录在双语 Changelog 的“未发布 / Unreleased”章节，确定版本后移入对应版本章节。修改根目录工作区版本后，运行 `cargo metadata --format-version 1` 更新 `Cargo.lock`，同步 `version.json`、双语 README 的徽章和亮点、双语 Changelog、`docs/README.md`、双语使用手册的 `manual-version` 和正文版本号，并更新双语隐私说明、CLI 指南和三份分发指南（`installer.md`、`package.md`、`portable.md`）的 `release-doc-version`。开发更新日志按上一个正式发布点汇总，未单独发布的中间构建并入本次记录。打包和构建 CI 使用 Cargo metadata 解析版本，发布说明工作流读取根目录版本。CI 校验内部包继承关系与锁文件版本，发布标签必须为 `<应用版本>` 或 `v<应用版本>`。

`plugins/` 下的插件保留独立包版本，例如系统监控插件；插件 SDK 和宿主库作为内部 crate 继承工作区版本，但其包版本不等于兼容协议版本。插件的 `ABI_VERSION`、`PROTOCOL_VERSION`、CLI 通信协议及其他数据格式版本按各自兼容性规则维护，不随应用版本自动递增。独立工具 workspace 也不受此次统一管理影响。

CI 的语言资源和发布说明检查在 Linux 上与 Windows 构建并行。Cargo 依赖缓存覆盖 `target/ci-tests` 和 `target/production`，缓存按 Rust、Cargo 配置、编译环境变量和 Windows 工具链隔离；不缓存发布包或测试临时目录。CI 的 dev/test 构建使用 `line-tables-only` 调试信息，保留回溯文件名和行号，省去类型和变量信息；本地仍使用完整调试信息，release 配置不变。同一分支的新运行会取消旧构建，标签构建不自动取消。产物上传使用零级压缩，避免再次压缩 ZIP 和 EXE。

Windows 依赖版本在工作区统一管理，API 特性由各 crate 按需声明。应用资源在原生 MSVC 构建中按模板、图标、版本和已记录的工具链输入复用；修改文档仍更新 Git 修订状态，但不重复编译未变化的资源。未记录工具链或指定自定义 RC 时正常重新编译资源。

## CLI 与布局 CI 回归

CI 合并运行 `cargo test -p luciddesk-cli -p luciddesk-api -p luciddesk-core -p luciddesk-storage -p luciddesk-diagnostics --lib --bins --tests --locked --offline -- --test-threads=1`，覆盖 CLI 参数、离线技能与协议，以及通信契约。元数据任务核对 `version.json` 与 Cargo 工作区版本，检查 GUI、CLI、内部 crates 的版本继承关系、锁文件版本和插件的独立版本声明。Windows 构建和打包任务在编译前分别运行 `tools/validation/check-release-version.ps1`，核对 `version.json` 与应用版本。标签构建还会检查标签是否与版本一致。

`python tools/validation/test-control-ci.py` 覆盖布局计划、内容适配、显示器几何、排序、缓存和任务调度，也检查桌面项目清单、快捷方式保留、分类、整理和面板滚动条。帧时钟测试随 `luciddesk-window` 库测试运行。脚本先构建测试程序，按精确名称将适合批量运行的测试合并到一个串行进程。其余测试每项启动独立进程，隔离原生窗口状态。每项保留 60 秒预算，批次按项数累加。实际通过数必须与选中项数一致，忽略、崩溃、失败和零项匹配均不能通过。本地可加 `--offline --target-dir target/cli-layout-build`，CI 沿用 `CARGO_TARGET_DIR` 缓存目录。该检查不启动真实用户的主程序，不替代多显示器和 MSIX 实机验收。

发布包中的 CLI、协议与 Skill 一致性继续由打包脚本调用 `test-agent-package.ps1` 校验。元数据任务运行 `test_installer_payload.py`，检查 EXE 安装清单的必需文件、源路径和安装位置，拒绝通配符、递归收录及额外文档；这是脚本清单检查，不替代实际安装验收。

## Windows 工具链选择

CI 使用滚动更新的 `windows-2025-vs2026` 镜像，MSVC 和 Windows SDK 跟随镜像安装的工具链；本地选择本机可用工具链。Rust 1.101.0、Inno Setup 7.1.1（x64 编译器）、WiX 5.0.2 仍固定版本。`tools/windows-toolchain.json` 仅规定最低 MSVC 14.51.36231 和 SDK 10.0.26100.0；`tools/use-windows-toolchain.ps1` 按数值版本选择最新可用的 x64 MSVC，由 vcvarsall 选择最新 SDK，并显式指定 Cargo 链接器和 C/C++ 工具。缺少工具或版本低于要求时停止，cl/link/lib/rc 的 SHA256 仅用于记录实际构建环境。`build.json` 记录实际 Rust、Cargo、MSVC、SDK、工具版本及 SHA256、CI runner 版本，供定位构建差异；不保证本地与 CI 或不同日期构建的二进制一致。

直接执行 Cargo 构建前，在同一 PowerShell 会话执行 `.\tools\use-windows-toolchain.ps1`；发布打包脚本自动执行该步骤。常规 Visual Studio、SDK 和 runner 镜像更新无需重写哈希配置；若新工具链出现兼容问题，依据日志及 `build.json` 中的实际版本排查。

### CI 编译覆盖与去重

常规测试和发布构建已编译主程序、CLI、协议、存储、诊断及插件目标，因此不再单独对整个工作区执行 `cargo check --all-targets`。保留两组定向检查：

- `luciddesk-shell` 的 `desktop_snapshot` example（供集成测试使用，单独执行 `cargo check -p luciddesk-shell --example desktop_snapshot`）；插件 examples 由真实 DLL 验证构建。
- Explorer、menu、window 的测试目标。这些库的 `cfg(test)` 代码仍需独立检查。应用图形模块的测试目标随主程序检查。

Rust 文档测试只覆盖实际含代码示例的 core、Shell、plugin-host。plugin-host 的 `compile_fail` 测试已由 `test-plugins.ps1` 中的包测试执行，独立文档步骤只运行 core 与 Shell，插件宿主的单元、真实 DLL 和文档测试统一在测试 DLL 部署后执行一次。缺少监控插件的第二轮只重跑内容、面板生命周期与设置测试；不依赖 DLL 的控制器 IPC／生命周期测试仅在第一轮执行。新增 crate、测试目标或文档代码示例时，需同步复核 CI 清单。
