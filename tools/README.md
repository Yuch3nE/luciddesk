# 开发工具

以下命令从仓库根目录运行。完整环境要求和验收步骤见[构建指南](../docs/development/build.md)与[验证指南](../docs/development/validation.md)。

## 修改脚本后先跑本地检查

在 Windows 上准备 PowerShell 7、Python、Node.js 和 Cargo。

```powershell
pwsh -NoProfile -File ./tools/validation/check-tools.ps1
```

该命令解析 `tools/` 下的 PowerShell 脚本，运行 Python 单元测试、语言资源检查、Node.js 模拟发布测试、版本检查，以及 CLI 备份等待、空闲状态和模拟转储采集回归。测试会写入临时目录或 `target/`，不会安装应用、操作桌面、读取真实转储或上传附件。

按改动范围追加以下检查。`-Schema` 包含上述本地检查，依赖见 [requirements-ci.txt](validation/requirements-ci.txt)。

```powershell
pwsh -NoProfile -File ./tools/validation/check-tools.ps1 -Schema
python tools/validation/test-control-ci.py --offline
python tools/packaging/skill-manifest.py
```

`validation/test_*.py` 由 unittest 自动发现。`test-*.py` 是独立入口，其中部分会启动应用，运行前先看 `--help`。`validation/support/` 由对应主脚本加载。

## 构建与打包

```powershell
./tools/use-windows-toolchain.ps1
./tools/ensure-inno.ps1
./tools/package.ps1 -Installer -InstallerFormat Exe -Offline
```

- `use-windows-toolchain.ps1` 按 `windows-toolchain.json` 选择工具链。`ensure-inno.ps1` 和 `ensure-wix.ps1` 可下载构建工具，版本和缓存位置统一在 `packaging/installer-tooling.ps1` 中维护。
- `package.ps1` 默认构建标准 ZIP。`-All` 同时生成两种 ZIP 和指定格式的安装包，`-InstallerFormat Both` 需要 Inno Setup 和 WiX。单独生成便携诊断包使用 `-Portable -RenderDiagnostics`。
- `build-plugins.ps1` 可单独构建并部署插件。`package-msix.ps1` 从生产包生成 MSIX。
- `packaging/` 负责暂存说明文档和 Skill、准备安装负载及构建 EXE/MSI。`skill-manifest.py` 默认检查同步状态，`--write` 会更新清单、Rust 文件列表和 Inno 安装条目。

## 单独运行的验收

以下脚本均位于 `validation/`。涉及真实桌面、安装和升级时，请使用可还原的测试环境。

| 入口 | 范围与影响 |
| --- | --- |
| `test-agent-package.ps1 -Directory <目录>` | 先检查运行时依赖，再执行包内 CLI。 |
| `test-installer-languages.ps1` | 用 Inno 编译语言测试样例。实际安装验收另用 `test-installer.ps1`。 |
| `test-package-lifecycle.py` | `portable` 和 `unload` 分别验证便携更新和桌面组件 DLL 卸载，先查看所需输入。 |
| `test-desktop-sync.ps1` | 默认重复运行文件夹监听回归。`-LiveDesktop` 额外运行两项只读桌面探针，每轮每项都须实际通过一个测试。 |
| `test-cli-plan.ps1` | 需要完整 Debug 构建。`-IdleSeconds N` 检查空闲状态，`-RestartRecovery` 检查重启恢复，`-LiveDesktopItems` 操作真实桌面项目。 |
| `test-desktop-toggle.py`、`test-preview-menu.py`、`test-startup-diagnostics.py` | 在交互会话中验证桌面切换、预览菜单或启动诊断。 |
| `test-plugins.ps1`、`test-monitor-process.ps1` | 验证 SDK、DLL 和宿主加载路径，或在交互桌面验证监控子进程退出、内存记录与故障恢复。后者不会强制清空工作集或卸载 DLL。 |

## 生成文件、诊断与发布

- `assets/` 中的 `generate-app-icon.ps1` 和 `generate-fluent-icons.py` 会写入生成资源。检查应用图标用 `verify-app-icon.ps1`。`Refresh-App-Icon.ps1` 随发行包分发，默认目标是同目录的 `luciddesk.exe`。
- `windows-bindings/fetch-metadata.ps1` 准备元数据。校验时运行 `cargo run --manifest-path tools/windows-bindings/Cargo.toml --locked --offline -- --check`。省略 `--check` 会重新生成绑定。
- `render-diagnostics/` 随诊断包分发，保留目录内的相对路径。采集前阅读[渲染跟踪](render-diagnostics/RENDER-TRACE.md)与[崩溃转储](render-diagnostics/CRASH-DUMPS.md)。启用和恢复转储会修改系统配置。
- `release/release-notes.py` 生成双语发布说明。`release/refresh-release.py` 和 `release/cnb-release.mjs` 会修改远端发布内容，执行前核对仓库、标签和附件。
