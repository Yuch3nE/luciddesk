<div align="center">

<img src="docs/images/app-icon.png" width="96" height="96" alt="LucidDesk" />

# LucidDesk

**桌面有序，专注自在** — 免费开源的原生 Windows 桌面整理工具，支持外部 AI Agent 协助编排。

简体中文 · [English](README.en.md)

[![License: MIT](https://img.shields.io/badge/License-MIT-2EA44F?style=flat-square&labelColor=1F2937)](LICENSE)
[![CI status](https://img.shields.io/github/actions/workflow/status/Yuch3nE/luciddesk/build.yml?style=flat-square&label=CI&labelColor=1F2937)](https://github.com/Yuch3nE/luciddesk/actions/workflows/build.yml)
[![Version: 0.36.1](https://img.shields.io/badge/Version-0.36.1-2563EB?style=flat-square&labelColor=1F2937)](CHANGELOG.md)
[![Windows: 10 / 11](https://img.shields.io/badge/Windows-10%20%2F%2011-0078D4?style=flat-square&labelColor=1F2937)](#系统与兼容性)
[![Arch: x64](https://img.shields.io/badge/Arch-x64-64748B?style=flat-square&labelColor=1F2937)](docs/portable.md)

<p>
  <a href="https://apps.microsoft.com/detail/9p8kdkpvhg9j?referrer=appbadge&amp;mode=full" target="_blank" rel="noopener noreferrer">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://get.microsoft.com/images/zh-cn%20light.svg" />
      <img src="https://get.microsoft.com/images/zh-cn%20dark.svg" width="188" alt="从 Microsoft Store 获取 LucidDesk" />
    </picture>
  </a>
</p>

<p>
  <a href="https://luciddesk.bbkingdom365.com/#download"><strong>官网下载（CNB / GitHub）</strong></a> ·
  <a href="https://github.com/Yuch3nE/luciddesk/releases/latest">GitHub Releases</a> ·
  <a href="https://luciddesk.bbkingdom365.com/">官网</a> ·
  <a href="https://luciddesk.bbkingdom365.com/features/">功能</a> ·
  <a href="https://luciddesk.bbkingdom365.com/gallery/">画廊</a> ·
  <a href="https://luciddesk.bbkingdom365.com/guide/">使用指南</a> ·
  <a href="CHANGELOG.md">更新日志</a>
</p>

<br />

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="screenshot/zh/liquid-glass.webp" />
  <img src="screenshot/zh/liquid-glass-light.webp" width="100%" alt="LucidDesk 液态玻璃桌面实机预览" />
</picture>

<sub>液态玻璃材质实机预览（自动适配 GitHub 深浅主题） · <a href="screenshot/zh/liquid-glass-light.webp">浅色原图</a> · <a href="screenshot/zh/liquid-glass.webp">深色原图</a> · <a href="https://luciddesk.bbkingdom365.com/gallery/">前往官网画廊在线切换 5 种材质 →</a></sub>

</div>

<br />

**LucidDesk** 基于 **Rust · Win32 · Direct2D** 原生构建，将桌面图标收进液态玻璃、亚克力、Mica 等材质的面板，把常用文件夹、Everything 搜索与空格预览留在桌面；也可接入外部 AI Agent，先预览差异、确认后再应用布局。无账号、无广告、无遥测。

> [!NOTE]
> **用桌面面板整理图标，原文件仍留在原处。** 桌面面板和自动分类只保存图标引用，关闭面板不会删除文件。拖入[文件夹面板](docs/usage.md#文件夹面板)的文件会复制到当前目录。删除、重命名、剪切和粘贴会直接操作磁盘上的文件。

## 0.36.1 版本亮点

- **自动分类与一键整理**：在设置里按扩展名、关键词、正则表达式或图标类型创建规则。保存前点击 **预览** 查看匹配数量和最多三个示例，保存后用 **一键整理** 查看整批图标的去向，整理后支持撤销。资源管理器批量刷新后，新图标也能更快匹配规则。
- **桌面图标原位恢复**：关闭 Windows“自动排列图标”后，按显示器布局记录收纳前的桌面位置。重启应用或切换显示器布局后，图标优先回到空闲的原位置；直接拖出面板时优先落在松手位置并避开已有图标。
- **单独设置每个面板**：图标大小、快捷方式箭头、主题与材质支持单面板覆盖，其余选项继续跟随全局设置。开启悬停展开后，指针移入收起的面板即可临时查看内容。拖动全局外观滑块时，后台排序不会再误存预览值。
- **长按拖动标签页**：直接拖动标签可移动整个面板。长按约 0.3 秒，等标签浮起后再拖动排序、移到其他面板，或拖到桌面拆分为独立面板。
- **Windows 11 文件右键菜单**：剪切、复制等常用操作紧靠指针。Windows 10 默认使用经典菜单，Windows 11 默认使用新版菜单。两者都能在 **设置 → 面板布局 → 窗口行为** 中切换，按住 `Shift` 右键单击可直接打开经典菜单。
- **液态玻璃与壁纸主题**：面板边缘可实时折射壁纸。动态壁纸[识别名单](docs/usage.md#动态壁纸折射)涵盖 Wallpaper Engine、Lively、ROG Aura Wallpaper 等 22 款软件。文件名横跨壁纸明暗分界时，文字可分段切换黑白颜色。
- **查看桌面更稳定**：修复了按 `Win + D` 最小化设置窗口时可能崩溃，以及快速切换显示桌面后面板遮挡已还原应用的问题。最小化设置窗口时，字体搜索框也会一同隐藏。
- **独立发行版自动选源**：默认在启动后检查更新，此后每 6 小时检查一次。自动模式同时查询 GitHub 和 CNB，优先选择较新的正式版，版本相同时选择响应更快的来源。也可手动指定来源。

[查看 0.36.1 完整更新日志](CHANGELOG.md#0361--2027-01-02)

<a id="开始使用"></a>

## 快速开始

推荐直接从 **[Microsoft Store 免费安装](https://apps.microsoft.com/detail/9P8KDKPVHG9J)**，由商店自动处理安装与后续更新。

如需自选安装目录、免安装运行或随身携带配置，可在 **[官网下载（CNB / GitHub）](https://luciddesk.bbkingdom365.com/#download)** 或 **[GitHub Releases](https://github.com/Yuch3nE/luciddesk/releases/latest)** 下载独立发行版：

| 发行包 | 适用场景 | 配置保存位置 |
| :--- | :--- | :--- |
| **安装版** (`*-setup.exe`) | 向导自选目录，自动创建开始菜单与卸载入口 | `%LOCALAPPDATA%\LucidDesk` |
| **便携版** (`*-portable.zip`) | 解压即用，配置随程序携带，方便迁移 | 程序同级 `data` 文件夹 |
| **普通 ZIP** (`*-standard.zip`) | 免安装解压即用，程序与用户配置分离存放 | `%LOCALAPPDATA%\LucidDesk` |

1. **启动程序**：商店版从开始菜单打开；独立版运行安装程序，或完整解压 ZIP 后启动 `luciddesk.exe`。
2. **创建面板**：右键点击托盘图标，选择 **新建桌面面板**，把桌面图标拖进面板即可收纳。要浏览已有文件夹，选择 **新建文件夹面板…** 并指定目录。
3. **自由调整**：拖动标题栏移动、拖动边缘缩放；点击标题栏右侧 **…** 或右键空白处调整视图、排序与单面板外观。

> 关闭设置窗口不会退出程序；完全退出请右键托盘图标选择 **退出 LucidDesk**。详见 [使用手册](docs/usage.md) · [安装版](docs/installer.md) · [便携版](docs/portable.md) · [普通 ZIP](docs/package.md)。

<details>
<summary>从 0.29.3 升级？查看一次性手动升级提示</summary>

旧版更新器可能无法安全关闭程序或匹配已改名的普通 ZIP。请先从系统托盘选择 **退出 LucidDesk**，下载同类型新版发行包手动升级一次即可（安装版无需卸载；便携版请保留 `data` 文件夹和无扩展名的 `portable` 标记文件）。

</details>

<a id="功能"></a>

## 核心功能

### 面板收纳与自动分类
- **面板与标签页**：按项目分组收纳图标，自由合并或拆出标签页，支持 **标签页 / 按钮** 样式与 **铺满 / 左对齐**。
- **[自动分类与一键整理](docs/desktop-classification.md)**：支持按扩展名、关键词、正则表达式或图标类型归类新图标。可从七种模板快速创建规则，保存前点 **预览** 查看匹配数量和示例。已有图标先预览再整理，支持撤销上次整理。
- **多视图与排序**：支持 **图标与名称**、**仅图标**（小 / 中 / 大）和 **列表** 视图，支持自动排列、对齐网格、自由摆放及多字段排序。

### 文件夹、搜索与快速预览
- **文件夹面板**：将常用文件夹放到桌面直接浏览子目录，跟随资源管理器的隐藏项与扩展名设置，支持标题栏彩色文件夹图标与自动刷新。
- **Everything 搜索**：支持查询语法、`Ctrl + Enter` 打开文件位置和 `Ctrl + Shift + C` 复制路径。使用支持变化通知的 Everything 1.5 时，搜索结果会自动刷新。使用 1.4.1 或不支持通知的实例时，按 `F5` 刷新。
- **空格快速预览**：选中文件按空格即可调用 **QuickLook** 或 **PowerToys Peek**。

### 原生材质与专注体验
- **五种窗口材质**：液态玻璃、亚克力、Mica、Mica Alt 与自定义纯色均可按面板设置。液态玻璃默认优先折射动态壁纸，未检测到可用的播放窗口时改用 Windows 静态壁纸。
- **动态壁纸兼容性**：目前仅在实机上验证了 Wallpaper Engine 的窗口识别。如果你的壁纸软件不在[名单](docs/usage.md#动态壁纸折射)中，或已列出但折射未生效，欢迎[提交 GitHub Issue](https://github.com/Yuch3nE/luciddesk/issues/new) 申请适配。
- **自适应文字**：支持按壁纸明暗选色，可选 **自动 · 整体** 或 **自动 · 局部**，也可开启 **增强文字对比度**。右键菜单可选 **标准** 或 **沉浸式**。
- **专注与系统集成**：支持双击隐藏图标与面板、锁定面板、始终置顶、自动收起、悬停展开、Windows 11 风格右键菜单、GPU 加速与登录自启管理。

### 备份恢复与纯净体验
- **自动与手动备份**：配置或布局变动时自动留存快照，支持历史恢复、导出副本与 **撤销本次恢复**。
- **原生轻量**：Rust + Win32 + Direct2D 实现，内置 7 种界面语言，无账号、无广告、无后台遥测。

<details>
<summary>查看功能结构示意图以及搜索与空格预览的前置准备</summary>

<br />

![LucidDesk 功能示意：面板标签、文件夹浏览、搜索与 Agent 联动](docs/images/overview.svg)

Everything 搜索与空格预览默认关闭，需单独安装对应工具并满足其各自的系统要求（如新版 [PowerToys](https://learn.microsoft.com/windows/powertoys/install) 需 Windows 10 2004+）：

| 功能 | 准备与启用方式 |
| :--- | :--- |
| **Everything 搜索** | 安装并运行 Everything（1.4+ 且启用 IPC），在 **设置 → Everything 搜索** 开启 |
| **空格快速预览** | 启动 QuickLook 或开启 PowerToys Peek，在 **设置 → 文件预览** 选择并开启 |

</details>

<a id="agent-与命令行"></a>

## Agent 与命令行

不内置大模型、无需 API 密钥——连接你常用的外部 AI Agent，用自然语言描述整理目标，先预览差异再安全执行：

1. 打开 **设置 → 通用 → 自动化**，确认 **允许 CLI 与 Agent 控制** 已开启（默认开启）。
2. 在 **配置 Agent 技能** 中点击 **复制提示词** 并发送给 Agent，按提示安装或更新 `luciddesk-control` 技能目录（复制前会校验配套文件，不会改动桌面）。

也可以在终端直接查看面板，或用 `--agent` 预览一次修改。

```powershell
.\luciddesk-cli.exe status
.\luciddesk-cli.exe pane list
.\luciddesk-cli.exe pane create --title "工作" --agent
```

- **查找命令**：输入 `pane` 查看有哪些子命令，输入 `pane update --help` 查看参数说明和示例。
- **预览修改**：`--agent` 返回精简 JSON，快捷修改仅做预览而不执行。审核完整差异后按 [CLI 使用指南](docs/cli.md#预览一次修改) 提交。脚本可用 `--json` 获取完整结果，配合 `--dry-run` 使快捷修改停留在预览。
- **升级与手动安装**：应用更新后可再次复制提示词升级，或用 `skill install --dest <技能父目录> --agent` 离线预览。旧技能目录无 manifest 清单或含本地修改时，请先对比并备份。详见[安装指南](docs/cli.md#cli-控制开关与-skill-安装)。
- **文档与隐私**：完整命令见 [CLI 指南](docs/cli.md)，技能说明见 [luciddesk-control](skills/luciddesk-control/SKILL.md)。你的 AI Agent 服务商可能会接触到它查询到的文件名和路径，详见 [隐私政策](PRIVACY.md)。

<a id="界面截图"></a>

## 画廊

以下实机截图自动适配 GitHub 浅色 / 深色主题，点击下方链接可查看 **1920 × 1080** 原图；也欢迎访问 **[官网画廊](https://luciddesk.bbkingdom365.com/gallery/)** 在线切换 5 种材质与 5 大场景。

<table>
  <tr>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/zh/pane.webp" />
        <img src="screenshot/zh/pane-light.webp" width="100%" alt="桌面全景（默认亚克力材质）" />
      </picture><br />
      <strong>桌面全景（亚克力）</strong> · <a href="screenshot/zh/pane-light.webp">浅色</a> · <a href="screenshot/zh/pane.webp">深色</a>
    </td>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/zh/folder.webp" />
        <img src="screenshot/zh/folder-light.webp" width="100%" alt="文件夹面板图标与列表视图" />
      </picture><br />
      <strong>文件夹面板</strong> · <a href="screenshot/zh/folder-light.webp">浅色</a> · <a href="screenshot/zh/folder.webp">深色</a>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/zh/search.webp" />
        <img src="screenshot/zh/search-light.webp" width="100%" alt="Everything 搜索面板" />
      </picture><br />
      <strong>Everything 搜索</strong> · <a href="screenshot/zh/search-light.webp">浅色</a> · <a href="screenshot/zh/search.webp">深色</a>
    </td>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/zh/setting.webp" />
        <img src="screenshot/zh/setting-light.webp" width="100%" alt="主题与材质设置" />
      </picture><br />
      <strong>主题与材质设置</strong> · <a href="screenshot/zh/setting-light.webp">浅色</a> · <a href="screenshot/zh/setting.webp">深色</a>
    </td>
  </tr>
</table>

<details>
<summary>展开查看更多材质与设置截图（Mica · Mica Alt · 纯色 · 文件夹设置）</summary>

<br />

<table>
  <tr>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/zh/mica.webp" />
        <img src="screenshot/zh/mica-light.webp" width="100%" alt="Mica 面板材质" />
      </picture><br />
      <strong>Mica</strong> · <a href="screenshot/zh/mica-light.webp">浅色</a> · <a href="screenshot/zh/mica.webp">深色</a>
    </td>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/zh/mica-alt.webp" />
        <img src="screenshot/zh/mica-alt-light.webp" width="100%" alt="Mica Alt 面板材质" />
      </picture><br />
      <strong>Mica Alt</strong> · <a href="screenshot/zh/mica-alt-light.webp">浅色</a> · <a href="screenshot/zh/mica-alt.webp">深色</a>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/zh/solid.webp" />
        <img src="screenshot/zh/solid-light.webp" width="100%" alt="纯色面板材质" />
      </picture><br />
      <strong>纯色</strong> · <a href="screenshot/zh/solid-light.webp">浅色</a> · <a href="screenshot/zh/solid.webp">深色</a>
    </td>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/zh/folder-settings.webp" />
        <img src="screenshot/zh/folder-settings-light.webp" width="100%" alt="文件夹面板设置" />
      </picture><br />
      <strong>文件夹面板设置</strong> · <a href="screenshot/zh/folder-settings-light.webp">浅色</a> · <a href="screenshot/zh/folder-settings.webp">深色</a>
    </td>
  </tr>
</table>

<sub>Mica 与 Mica Alt 需要 Windows 11；实际观感随壁纸和系统设置变化。</sub>

</details>

<a id="升级与备份"></a>

## 升级与备份

> [!TIP]
> 升级前建议先在 **设置 → 备份与恢复** 创建或导出备份。备份仅保存设置与面板布局，**不包含原始文件**；换电脑时请单独迁移面板引用的文件，详见 [数据与备份](docs/usage.md#数据与备份)。

- **Microsoft Store 版**：由商店自动更新，在 **设置 → 关于 → 在 Microsoft Store 中查看** 可直达商店页。
- **独立发行版**可在 **设置 → 关于 → 软件更新** 选择 **检查更新**。发现新版后，点击 **查看新版本 → 下载更新**，等待 SHA-256 校验通过，再点击 **安装并重启**。[查看来源选择和校验说明](docs/usage.md#检查更新)。
- **手动升级**：先退出程序，再按发行包类型覆盖更新——安装版直接运行新版安装包；普通 ZIP 替换程序文件（配置自动保留）；便携版替换程序文件时务必保留 `data` 文件夹与无扩展名的 `portable` 标记文件。

<a id="界面语言"></a>
<a id="系统与兼容性"></a>

## 系统要求与语言

| 环境 | 支持情况 |
| :--- | :--- |
| **Windows 11 x64** | 完整支持（含全部五种材质：液态玻璃、亚克力、Mica、Mica Alt、纯色） |
| **Windows 10 1809+ x64** | 支持（已通过实机验证），可使用液态玻璃、亚克力与纯色材质 |
| **ARM64 / 远程桌面** | 尚未完整验证 |

内置 **7 种界面语言**（简体中文、繁體中文、English、日本語、한국어、Deutsch、Русский），默认跟随 Windows 显示语言，可在 **设置 → 通用 → 语言** 即时切换。

<a id="常见问题"></a>

## 常见问题

<details>
<summary>登录后面板迟迟没有出现？</summary>

LucidDesk 会在后台等待桌面就绪并自动连接（资源管理器重启后也会自动重连），启动或断线后前 30 秒内暂缓错误提示。若程序已在运行但面板未出现，请在 **设置 → 关于** 查看桌面连接状态并复制诊断信息；若托盘图标也未出现，请在任务管理器中确认是否由 Windows 延后自启。

</details>

<details>
<summary>拖入面板或拖回桌面后刷新偏慢？</summary>

桌面面板只更新图标分组，通常即时刷新；向文件夹面板拖入文件涉及真实复制，耗时取决于文件大小与磁盘速度。若桌面面板延迟明显，请在 **设置 → 关于** 检查桌面连接状态，反馈时附上诊断信息并注明拖动方向、面板类型与等待时长。

</details>

<details>
<summary>图标和面板突然不见了？</summary>

点击任务栏托盘图标即可显示所有面板；若开启了 **双击隐藏图标与面板**，再次双击桌面空白处即可恢复。

</details>

<details>
<summary>桌面面板无法连接？</summary>

在 **设置 → 关于** 查看桌面连接状态并点击 **重新连接**，避免与其他桌面整理软件同时运行；仍无法恢复时点击 **复制诊断信息** 附上反馈。

</details>

<details>
<summary>如何反馈问题？</summary>

前往 [GitHub Issues](https://github.com/Yuch3nE/luciddesk/issues) 描述复现步骤、预期结果与实际表现，并附上通过 **设置 → 关于 → 复制诊断信息** 复制的诊断信息（显示类问题建议附截图与系统缩放比例；分享前请移除个人路径与敏感文件名）。

</details>

<a id="文档"></a>
<a id="源码构建"></a>
<a id="参与开发"></a>

## 文档与参与贡献

- **使用文档**：[使用手册](docs/usage.md) · [CLI 指南](docs/cli.md) · [更新日志](CHANGELOG.md) · [隐私政策](PRIVACY.md) · [安装与迁移](docs/installer.md) · [文档总览](docs/README.md)
- **参与开发**：[贡献指南](CONTRIBUTING.md) · [源码构建](docs/development/build.md) · [架构与开发文档](docs/development/README.md) · [官网维护](website/README.md)

欢迎提交 Issue、功能建议、翻译改进或 Pull Request。作者：**Yuchen95**。

<a id="友情链接"></a>
<a id="许可证"></a>

---

<div align="center">

友情链接：[Linux DO](https://linux.do/) · 采用 [MIT License](LICENSE) 开源许可

</div>
