# 贡献指南

简体中文 · [English](CONTRIBUTING.en.md)

欢迎参与 LucidDesk 的改进——无论是提交问题反馈、功能建议、界面翻译、文档完善，还是编写代码与提交 Pull Request。开始前建议先检索已有 [Issues](https://github.com/Yuch3nE/luciddesk/issues) 和 [Pull Requests](https://github.com/Yuch3nE/luciddesk/pulls)，避免重复工作。使用疑问可先查阅[使用手册](docs/usage.md)，架构与开发细节见[开发文档导航](docs/development/README.md)。

## 1. 反馈问题与提出建议

### 提交 Bug 反馈
为了让维护者或其他贡献者快速定位并复现问题，请在 Issue 中尽量提供：
- **运行环境**：Windows 版本号（如 `winver` 中的 Build 号）、LucidDesk 版本、安装包类型（安装版、普通 ZIP、便携 ZIP 或 MSIX）。
- **复现步骤**：触发问题的最小操作步骤、预期表现与实际结果，以及是否稳定复现。
- **报错与现场信息**：完整的错误提示及必要截图；涉及界面显示异常时，请补充多显示器排列、系统缩放比例（DPI）、应用主题与窗口材质。
- **关联条件**：涉及搜索、预览或右键菜单时，注明 Everything / 预览工具版本或第三方 Shell 扩展；涉及升级问题时，注明升级前后的版本与安装方式。

可通过 **设置 → 关于 → 复制诊断信息** 一键获取环境信息。若涉及崩溃或数据异常，请尽量提供可复现的最小测试数据与脱敏后的必要日志，**切勿上传完整工作区数据库、包含个人路径的配置文件、未脱敏的内存转储、敏感截图或密钥**（详见[隐私政策](PRIVACY.md)）。

### 提出功能建议
请说明具体使用场景、现有操作流程中的痛点以及期望达到的效果。涉及较大功能改动、架构调整或数据兼容性变化时，建议先通过 Issue 讨论方案范围；小型修复、翻译润色与文档改进可直接提交 PR。

## 2. 参与翻译与文档改进

- **界面多语言翻译**：界面文案采用 Fluent 格式，位于 `app/locales/`（共 7 种语言）。修改译文或新增文案前，请先阅读[本地化指南](docs/development/localization.md)，保持键名、占位符和同一术语在同语言内的一致性。
- **文档改进**：面向用户的说明位于仓库根目录及 `docs/` 根目录；面向开发者的专题文档位于 `docs/development/`。文档修改请核对代码实际行为、命令和本地链接。

## 3. 搭建本地开发环境

开发与构建需要 **Windows x64**、**PowerShell 7（`pwsh`）**、`rustup`、Visual Studio C++ 构建工具以及 Windows SDK。Rust 工具链版本由 `rust-toolchain.toml` 自动固定，Windows 编译工具由仓库脚本选择；完整环境说明见[构建与验证](docs/development/build.md)。

在仓库根目录执行以下命令克隆并构建调试版本：

```powershell
git clone https://github.com/Yuch3nE/luciddesk.git
cd luciddesk
.\tools\use-windows-toolchain.ps1
cargo build -p luciddesk -p luciddesk-explorer --locked
```

构建完成后，请先退出已运行的 LucidDesk，再使用独立的开发数据目录启动调试版，避免覆盖日常桌面布局：

```powershell
$previousDataDirectory = $env:LUCIDDESK_DATA_DIR
try {
    $env:LUCIDDESK_DATA_DIR = Join-Path $PWD 'target\dev-data'
    Start-Process -FilePath '.\target\debug\luciddesk.exe' -WindowStyle Hidden -Wait
} finally {
    $env:LUCIDDESK_DATA_DIR = $previousDataDirectory
}
```

> [!IMPORTANT]
> - 该命令会等待调试实例退出后再恢复当前终端的环境变量。独立数据目录仅隔离配置和数据库，**不会隔离真实桌面（Explorer）或实际文件操作**；重复启动仍可能激活现有实例。
> - `luciddesk.exe` 与 `luciddesk_explorer.dll` 必须来自同一次构建并位于同一目录。
> - 原生桌面集成测试会操作真实的 Windows Explorer 会话，请在可随时恢复状态的环境中运行；测试前注意备份个人桌面布局与文件，测试后恢复环境。

## 4. 代码导航与工程约定

| 修改内容 | 建议先阅读 |
| --- | --- |
| 模块拆分、进程通信与生命周期 | [架构说明](docs/development/architecture.md)、[目录结构](docs/development/structure.md) |
| Win32 句柄、COM 线程与资源释放 | [Rust API 与资源生命周期约定](docs/development/rust-api-review.md) |
| 配置读写、数据库升级与备份恢复 | [配置与工作区存储](docs/development/storage.md) |
| 多语言资源、语言切换与字体 | [本地化指南](docs/development/localization.md) |
| 设置页组件、材质与 Direct2D 渲染 | [设置组件](docs/development/settings-components.md)、[绘图与绑定](docs/development/rendering.md) |

- 请遵循所在模块的代码风格、Clippy 约束及生命周期边界。
- Win32 绑定源码由生成器自动维护（见[构建与验证](docs/development/build.md#生成绑定)），请勿手工修改生成的绑定文件。
- 诊断构建与发布构建请使用各自独立的输出目录，避免混用 EXE、DLL 与调试符号。

## 5. 验证修改

请根据改动范围选择对应检查，纯文档调整无需编译整个工作区。以下是常用检查入口（若依赖已缓存，可加 `--offline`）：

```powershell
cargo check --workspace --all-targets --locked
cargo test -p luciddesk-core -p luciddesk-storage --lib --locked
python tools/validation/check-locales.py
python -m unittest discover -s tools/validation -p "test_*.py"
cargo test -p luciddesk --bin luciddesk i18n::tests --locked
```

| 改动范围 | 验证重点 |
| --- | --- |
| 文档 | 与当前实现一致、命令和路径准确、本地链接与锚点有效 |
| 模型与存储 | 合法与非法输入、状态保持、保存失败回退及兼容边界 |
| 翻译与设置 | 资源键与参数一致、语言切换、长文本溢出、字体回退与多 DPI 布局 |
| 界面与 Explorer | 真实鼠标键盘输入、取消流程、焦点切换、第三方扩展及文件操作结果 |
| 生命周期 | 正常退出、Explorer 重启重连、异常恢复与桌面 DLL 释放 |
| 打包与安装 | 同次构建校验、签名清单、升级、卸载与用户数据保留 |

> [!NOTE]
> - 原生窗口测试需按[验证与兼容边界](docs/development/validation.md)串行或分进程运行；默认忽略的交互测试需显式指定运行。
> - 使用测试名称过滤时，请确认实际命中并执行了目标用例（运行 0 个用例的成功退出不能作为验证依据）。
> - GitHub Actions 的 Build CI 不会覆盖全部真实桌面交互。Build CI 默认仅在推送标签或手动触发（`workflow_dispatch`）时运行，不在 Pull Request 或普通分支推送上自动运行，请勿将“没有 CI 报错”视为验证通过。

提交验证结论时，请如实列出执行的命令、实际结果与未覆盖范围，明确区分环境阻塞、用例失败与未执行项。离屏截图不能代替真实首帧与交互检查，强杀进程也不能代替真实崩溃恢复验证。

## 6. 提交 Pull Request

请保持每个 PR 聚焦单一问题，并在 PR 描述中清晰说明：
1. **问题背景**：用户遇到的具体问题或触发条件。
2. **改动方案**：修改后的行为说明及关键设计取舍。
3. **验证情况**：实际执行的测试命令、结果与已知限制（涉及界面修改请附对比截图）。
4. **关联与兼容**：关联的 Issue 编号，以及对配置文件、数据库或外部接口的兼容性影响。

提交前请检查并遵循以下规范：
- **保持 diff 干净**：不要混入无关代码格式化、临时日志、构建/测试产物、个人数据、证书或私钥；确认所提交代码与资源符合项目 [MIT 许可证](LICENSE)及第三方依赖许可。
- **同步文档与文案**：可见行为变更需同步更新中英文[使用手册](docs/usage.md)，工程约束变更需同步更新对应开发文档（避免把临时排查过程写进长期文档）；新增或修改界面文案需按本地化指南同步全部 7 种语言并校验占位符与布局。
- **版本与更新日志**：PR 一般无需在每次提交时单独递增版本号；如确需记录面向用户的变更，按 [CHANGELOG.md](CHANGELOG.md) 与 [CHANGELOG.en.md](CHANGELOG.en.md) 的现有格式同步补充中英文条目。发布与版本编号规则见[构建与验证](docs/development/build.md#版本编号)。
- **提交规范与协作**：推荐使用 `feat`、`fix`、`docs`、`test`、`build`、`ci` 等 Conventional Commits 提交前缀。面对评审意见时，请补充复现信息、设计说明或代码修改，并同步更新 PR 描述与验证记录；保持理性、聚焦问题与证据。
