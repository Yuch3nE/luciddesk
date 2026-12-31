<!-- release-doc-version: 0.35.0 -->

# 安装与更新

最低系统要求：**Windows 10 1809（Build 17763）x64**，或 Windows 11 x64。安装版会拒绝低于此版本的系统；ZIP 版也遵循相同要求。

推荐从 **[Microsoft Store 安装 LucidDesk](https://apps.microsoft.com/detail/9P8KDKPVHG9J)**。商店负责安装和更新，在「设置 → 关于」中选择「在 Microsoft Store 中查看」可打开商店详情页。安装后从[使用手册](https://luciddesk.bbkingdom365.com/guide/)开始。

如需自选目录或为所有用户安装，请在[官网下载区](https://luciddesk.bbkingdom365.com/#download)选择 EXE 安装版，可从 CNB 或 GitHub 下载。展开同一文件的 **SHA-256** 可复制校验值。使用 Windows Installer 部署时，也可从源码构建 MSI。

## 更新独立安装版

**从 0.29.3 升级**时，旧更新器可能提示「LucidDesk could not be closed safely」。请从系统托盘退出 LucidDesk，运行新版 `-setup.exe` 覆盖安装一次，保留原安装范围和目录，无需卸载。

更新前可在“设置 → 备份与恢复”导出一份配置备份。原始文件需要另行备份。

使用 EXE 安装版时，打开 **设置 → 关于 → 软件更新**。点击 **查看更新说明** 可离线查看已安装版本的说明。要升级，请选择 **检查更新 → 查看新版本 → 下载更新**，校验通过后选择 **安装并重启**。更新沿用原安装目录和范围。所有用户安装可能显示 Windows 提权提示。

默认的 **自动** 会比较 CNB 和 GitHub 的版本及响应速度。需要固定下载来源时，可在 **更新来源** 中选择其中一项。详见[更新来源和校验说明](usage.md#检查更新)。

手动更新时，先从托盘退出 LucidDesk，再运行新版的同格式安装包并沿用原安装范围。MSI 请使用新版 `.msi` 升级。应用内安装流程只识别有对应 Inno Setup 安装记录的 EXE 安装版及两种 ZIP。启动后检查版本、面板和文件夹路径。

普通 ZIP 和便携 ZIP 请使用与当前版本相同的发行格式。更新器在后台启动，准备阶段可以取消。若出现空间不足或同名文件冲突，请参照[普通 ZIP](https://github.com/Yuch3nE/luciddesk/blob/main/docs/package.md#更新)或[便携版](portable.md#更新)处理。

## EXE 安装包

运行 `LucidDesk-<版本>-windows-x64-setup.exe`，按向导选择安装范围和目录。所有用户安装需要管理员权限，默认安装到 Program Files。安装器会创建开始菜单快捷方式。首次安装时默认勾选“创建桌面快捷方式”，可在向导中取消；升级时会沿用上次的选择、安装目录和配置。卸载默认保留配置，取消“保留用户配置”可删除当前账户的默认数据目录。

```powershell
# 静默安装到当前用户
& ".\LucidDesk-<版本>-windows-x64-setup.exe" /CURRENTUSER /VERYSILENT /SUPPRESSMSGBOXES

# 所有用户安装
& ".\LucidDesk-<版本>-windows-x64-setup.exe" /ALLUSERS
```

## MSI 安装包

`LucidDesk-<版本>-windows-x64.msi` 使用 Windows 自带的安装服务，无需安装其他运行时。双击后选择安装目录，安装完成后从开始菜单启动 LucidDesk。

默认安装到 `%LOCALAPPDATA%\Programs\LucidDesk`，仅当前用户可用。配置、布局和备份保存在 `%LOCALAPPDATA%\LucidDesk`。

### 更新与卸载

运行新版 MSI 即可更新，同一安装范围内沿用原目录并保留配置，不允许降级。更新前会请求 LucidDesk 正常退出；应用未退出或 Explorer 中的桌面组件仍被占用时，安装会停止。

从 Windows「设置 → 应用」卸载，移除程序、安装器创建的开始菜单快捷方式及当前账户指向本安装目录的开机启动项。用户自行复制的快捷方式保留。卸载不会删除配置；需要彻底清理时，自行删除 `%LOCALAPPDATA%\LucidDesk`。所有用户安装的其他账户数据及启动项需由对应账户处理。

**切换安装格式**：EXE 与 MSI 不能相互覆盖升级。切换前先卸载原安装版，并保留配置，再安装另一种格式。

便携版请使用便携 ZIP 更新并保留 `data`，不要将 MSI 安装到含有 `portable` 或 `portable.marker` 的目录。

### 静默安装

```powershell
# 当前用户
msiexec.exe /i "LucidDesk-<版本>-windows-x64.msi" /qn /norestart

# 所有用户，需管理员权限；默认安装到 Program Files
msiexec.exe /i "LucidDesk-<版本>-windows-x64.msi" ALLUSERS=1 MSIINSTALLPERUSER="" /qn /norestart

# 自定义目录；禁止安装器自动请求应用退出
msiexec.exe /i "LucidDesk-<版本>-windows-x64.msi" INSTALLFOLDER="D:\Apps\LucidDesk" CLOSEAPP=0
```

更新时使用与原安装相同的用户/所有用户范围。`/L*v "install.log"` 可指定日志；`/fa "安装包路径"` 用于修复，`/x "安装包路径"` 用于卸载。


## CLI 与 Agent Skill

主程序旁附带 `luciddesk-cli.exe` 和完整的 `skills/luciddesk-control` 文件夹。主程序和 CLI 使用同一应用版本，Skill 单独编号。更新时请使用同一发行包中的配套文件。

不使用 Agent 或脚本时，无需配置 CLI。需要连接 Agent 时，在“设置 → 通用 → 自动化”复制 Skill 安装提示词，交给你使用的 Agent；复制不会自动安装或授权整理。安装器不会修改 Agent 的目录或系统 PATH。

在程序目录打开 PowerShell，运行 `.\luciddesk-cli.exe status --json` 可检查连接，`help` 可查看命令。详细用法见随包 [CLI 指南](cli.md) 或[在线 Agent 指南](https://luciddesk.bbkingdom365.com/agent/)。CLI 支持备份、导出与恢复；使用前通过 `capabilities --json` 检查正在运行的程序支持哪些操作。


## EXE 安装内容

EXE 安装包按清单安装主程序、桌面 DLL、`updater.exe`、CLI、Agent Skill、CLI 指南、`protocol.schema.json`、许可证、构建信息和 `installed` 标记。品牌说明、便携版指南、更新日志及图标刷新脚本保留在源码或 ZIP 包中，不再安装到程序目录。升级旧安装时不主动删除用户目录内已有的同名文档。
