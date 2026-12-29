<div align="center">

<img src="docs/images/app-icon.png" width="128" height="128" alt="LucidDesk" />

# LucidDesk

简体中文 · [English](README.en.md)

**把 Windows 桌面整理成顺手的工作区，也能交给 AI Agent 协助打理。**

桌面面板 · 自动分类 · 文件夹面板 · Everything 搜索 · 空格预览 · Agent 联动

[![License: MIT](https://img.shields.io/badge/License-MIT-2EA44F?style=flat-square&labelColor=374151)](LICENSE)
[![CI status](https://img.shields.io/github/actions/workflow/status/Yuch3nE/luciddesk/build.yml?style=flat-square&label=CI&labelColor=374151)](https://github.com/Yuch3nE/luciddesk/actions/workflows/build.yml)
[![Version: 0.32.0](https://img.shields.io/badge/Version-0.32.0-8250DF?style=flat-square&labelColor=374151)](CHANGELOG.md)
[![Windows: 10 / 11](https://img.shields.io/badge/Windows-10%20%2F%2011-0078D4?style=flat-square&labelColor=374151)](#系统与兼容性)
[![Arch: x64](https://img.shields.io/badge/Arch-x64-64748B?style=flat-square&labelColor=374151)](docs/portable.md)

<a href="https://apps.microsoft.com/detail/9p8kdkpvhg9j?referrer=appbadge&amp;mode=full" target="_blank" rel="noopener noreferrer">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://get.microsoft.com/images/zh-cn%20light.svg" />
    <img src="https://get.microsoft.com/images/zh-cn%20dark.svg" width="200" alt="从 Microsoft Store 获取 LucidDesk" />
  </picture>
</a>

**推荐通过商店免费安装** · [其他下载方式](https://github.com/Yuch3nE/luciddesk/releases/latest)

[🌐 官网](https://luciddesk.bbkingdom365.com/) · [✨ 探索功能](https://luciddesk.bbkingdom365.com/features/) · [📖 使用指南](https://luciddesk.bbkingdom365.com/guide/) · [📋 更新记录](CHANGELOG.md)

</div>

LucidDesk 是一款免费、开源的原生 Windows 桌面整理工具。你可以用面板和自动分类规则收纳桌面图标，把常用文件夹直接摆在桌面上浏览，随时搜索并预览文件；也可以配合命令行或外部 AI Agent 安全地打理桌面布局。

![LucidDesk 功能示意：面板标签、文件夹浏览、搜索与 Agent 联动](docs/images/overview.svg)

<sub>功能示意，实际界面见下方截图。</sub>

[开始使用](#开始使用) · [功能](#功能) · [界面截图](#界面截图) · [升级与备份](#升级与备份) · [常见问题](#常见问题)

## 0.32.0 版本亮点

- **全新的 Windows 11 文件右键菜单**。在桌面面板、文件夹面板或搜索结果中右键单击文件，剪切、复制等常用操作就在指针旁。菜单向上展开时，操作栏会移到底部。OneDrive 等应用也有自己的子菜单。
- **像整理浏览器标签一样整理面板**。长按标签，等它浮起后就能左右排序、拖进另一组，或拖到桌面拆成独立面板。松手前可以预览内容，按 `Esc` 随时取消。
- **每个面板都能单独设置**。给工作文件夹换上纯色背景，给常用应用放大图标，其他选项继续跟随全局。开启「悬停展开」后，指针移入收起的面板就能临时查看内容。
- **全新液态玻璃材质**。拖动面板时，静态或动态壁纸会在玻璃边缘弯曲、分色。开启逐项自动选色后，同一个文件名也能在亮处显示黑字、暗处显示白字。
- **主题跟随壁纸**。可以只让面板随壁纸切换深浅，设置和标准菜单仍跟随 Windows。也可以让整个应用一起切换，再选一个喜欢的主题色。
- **GPU 加速默认开启**。Windows 自动选择显卡。多显卡设备也可手动指定渲染 GPU，切换后立即生效。

[查看 0.32.0 完整更新记录](CHANGELOG.md#0320--2026-12-29)

<a id="开始使用"></a>

## 🚀 开始使用

推荐从 **[Microsoft Store 安装 LucidDesk](https://apps.microsoft.com/detail/9P8KDKPVHG9J)**。商店会管理安装和后续更新。

如果需要自选安装目录、免安装运行或随身携带配置，可从 [GitHub Releases](https://github.com/Yuch3nE/luciddesk/releases/latest) 下载以下版本。

| 发布包 | 适合场景 | 配置保存位置 |
| --- | --- | --- |
| 安装版（`*-setup.exe`） | 提供安装向导、桌面与开始菜单快捷方式及卸载入口 | `%LOCALAPPDATA%\LucidDesk` |
| 普通 ZIP（`*-standard.zip`） | 免安装解压即用，程序与配置分开存放 | `%LOCALAPPDATA%\LucidDesk` |
| 便携 ZIP（`*-portable.zip`） | 配置随程序目录携带，方便拷走或整包迁移 | 程序目录中的 `data` |

**从 0.29.3 升级时**，旧更新器可能无法关闭程序。请先从托盘退出，下载对应类型的包手动更新一次。安装版无需卸载，便携版请保留 `data` 文件夹。

1. 商店版从开始菜单启动。使用 GitHub 版本时，运行安装程序，或完整解压 ZIP 后启动 `luciddesk.exe`。
2. 右键任务栏右下角的 LucidDesk 托盘图标，选择 **新建面板**，再把桌面图标拖入面板即可开始收纳。
3. 拖动面板标题栏可移动位置，拖动边缘可调整大小；点击标题栏右侧 **…** 或右键面板空白处，可调整视图、排序与图标排列方式。

如果想在桌面上直接浏览常用文件夹，可在托盘菜单选择 **新建文件夹面板…**。关闭设置窗口不会退出程序；需要完全退出时，请在托盘菜单选择 **退出 LucidDesk**。

更多日常用法见[使用手册](docs/usage.md)；安装、升级与迁移说明见[安装版](docs/installer.md)、[普通 ZIP](docs/package.md) 和[便携版](docs/portable.md)。

<a id="功能"></a>

## ✨ 功能

| 功能 | 说明 |
| --- | --- |
| 桌面面板与标签页 | 按项目收纳图标，将面板合并为标签页或单独拆出。标签可选 **标签页** 或 **按钮** 样式，支持 **铺满** 与 **左对齐** |
| 自动分类与一键整理 | 按扩展名、关键字、正则表达式或图标类型自动归类新图标；内置规则模板，支持独立窗口预览「一键整理」并随时 **撤销上次整理** |
| 图标排列与排序 | 支持 **自动排列图标**、**对齐到网格** 或自由摆放，可按文件名、修改时间、类型或大小排序 |
| 单独设置面板 | 打开 **… → 此面板的设置**，调整布局，切换 **图标与名称**、**仅图标** 或 **列表** 视图。固定图标大小后，排列方式仍可跟随全局。主题和材质也能分别设置 |
| 文件夹面板 | 在桌面直接浏览常用文件夹与子目录，同步资源管理器隐藏项与扩展名设置，支持标题 **彩色文件夹图标** 与自动刷新 |
| 搜索与空格预览 | 用 Everything 搜索本地文件，选中文件后按空格调用 QuickLook 或 PowerToys Peek |
| 液态玻璃与文字 | 静态和动态壁纸折射可分别开关。在 **设置 → 主题与材质 → 面板文字** 中，选择 **按壁纸自动（整面板）** 统一字色，或选 **按壁纸自动（逐项）** 让每个文件名适应所在区域的明暗 |
| 右键菜单外观 | **标准** 使用应用主题和固定强度。喜欢面板的通透效果，可选 **沉浸式**，让菜单沿用面板的背景和字色 |
| 外观与专注 | 自定义主题色、材质、圆角、字体、标题加粗和边缘吸附。面板支持锁定、置顶、自动收起和悬停展开 |
| GPU 加速 | 默认开启。在 **设置 → 通用 → 图形** 中可让 Windows 自动选择显卡、手动指定显卡，或关闭加速改用 CPU 渲染 |
| 文件右键菜单 | 在 Windows 11 菜单中选择打开方式、压缩文件或复制路径。选择 **显示更多选项** 或按住 **Shift** 右键单击文件，可直接打开经典菜单 |
| 双击隐藏桌面 | 在 **设置 → 通用 → 桌面操作** 开启后，双击桌面空白处隐藏所有图标与面板，再次双击恢复 |
| 登录时启动 | 在 **设置 → 通用 → 启动** 中管理。若 Windows 已禁用启动项，可从这里打开 Windows 启动应用重新启用 |
| 备份与恢复 | 支持自动或手动备份设置与面板布局，支持导出副本、从历史记录恢复以及 **撤销本次恢复** |
| Agent 与命令行 | 支持通过内置 CLI 让外部 AI Agent 查看布局、预览整理方案并安全执行，或用脚本自动管理面板与备份 |

> [!NOTE]
> **桌面面板和自动分类只记录图标的显示分组，不会移动磁盘上的原文件。** 把图标拖回桌面即可移出面板，关闭面板也不会删除文件。只有通过文件右键菜单执行删除、重命名、剪切，或向文件夹面板拖入、粘贴文件时，才会作用于真实文件。

### 搜索与预览

这两项功能默认关闭，需要单独安装对应的第三方工具：

| 功能 | 准备与启用方式 |
| --- | --- |
| 文件搜索 | 安装并运行 Everything（1.4 及以上版本并启用 IPC），在 **设置 → Everything 搜索** 中启用 |
| 空格预览 | 启动 QuickLook，或在 PowerToys 中启用 Peek，再到 **设置 → 文件预览** 选择并启用预览程序 |

这些工具不包含在 LucidDesk 发布包内，各自有独立的系统版本要求（例如新版 [PowerToys](https://learn.microsoft.com/windows/powertoys/install) 需要 Windows 10 2004 及以上；即使 LucidDesk 本身支持 1809，Peek 也无法在旧版系统中使用）。

### Agent 与命令行

想让外部 AI Agent 帮忙整理桌面，只需两步：

1. 打开 **设置 → 通用 → 自动化**，确认 **允许 CLI 与 Agent 控制** 已开启（默认开启）。
2. 在 **配置 Agent 技能** 下点击 **复制提示词**，粘贴给你的 Agent 安装或升级技能。复制前会校验配套文件，复制操作本身不会更改桌面。

应用升级后，可再次复制提示词更新 Agent 中的独立副本。也可按[安装指南](docs/cli.md#cli-控制开关与-skill-安装)手动复制完整目录，或用配套 CLI 执行 `skill install --dest <技能父目录> --dry-run --json` 预演。旧副本无清单或有本地修改时，请先比较并备份。

在安装目录运行命令行时，也可以先用只读查询了解当前状态：

```powershell
.\luciddesk-cli.exe status --json
.\luciddesk-cli.exe pane list --json
```

执行修改前推荐先预览方案，确认无误后再应用。例如只预览新建一个面板而不保存：

```powershell
.\luciddesk-cli.exe pane create --title "工作" --dry-run --json
```

- **先预览再修改**：加上 `--dry-run` 会返回变更摘要与详细差异，不会改动桌面；不加 `--dry-run` 则会立即预览并应用。
- **开箱即用**：内置命令行工具和结构化 JSON 输出，无需在 LucidDesk 中配置大模型或 API 密钥。
- **安全与隐私**：详细命令及异常恢复指引见 [CLI 指南](docs/cli.md)，Agent 集成说明见[配套技能](skills/luciddesk-control/SKILL.md)。外部 Agent 可能会把查询到的文件名和路径发送给其模型服务商，详见[隐私政策](PRIVACY.md)。

<a id="界面截图"></a>

## 📸 界面截图

点击「浅色」或「深色」可查看 1920 × 1080 的高清截图。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="screenshot/zh/pane.webp" />
  <img src="screenshot/zh/pane-light.webp" width="100%" alt="桌面上的工具、常用文件夹、搜索框和项目资料面板" />
</picture>

<p align="center"><strong>桌面全景</strong> · <a href="screenshot/zh/pane-light.webp">浅色</a> · <a href="screenshot/zh/pane.webp">深色</a></p>

<table>
  <tr>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/zh/folder.webp" />
        <img src="screenshot/zh/folder-light.webp" width="100%" alt="项目文件夹的图标视图与列表视图" />
      </picture><br />
      <strong>文件夹面板</strong> · <a href="screenshot/zh/folder-light.webp">浅色</a> · <a href="screenshot/zh/folder.webp">深色</a>
    </td>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/zh/search.webp" />
        <img src="screenshot/zh/search-light.webp" width="100%" alt="搜索“设计”时的本地文件和文件夹结果" />
      </picture><br />
      <strong>Everything 搜索</strong> · <a href="screenshot/zh/search-light.webp">浅色</a> · <a href="screenshot/zh/search.webp">深色</a>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/zh/setting.webp" />
        <img src="screenshot/zh/setting-light.webp" width="100%" alt="主题与材质设置中的五种材质、液态玻璃预览和效果强度滑块" />
      </picture><br />
      <strong>主题与材质</strong> · <a href="screenshot/zh/setting-light.webp">浅色</a> · <a href="screenshot/zh/setting.webp">深色</a>
    </td>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/zh/folder-settings.webp" />
        <img src="screenshot/zh/folder-settings-light.webp" width="100%" alt="文件夹导航方式、视图和列表列设置" />
      </picture><br />
      <strong>文件夹面板设置</strong> · <a href="screenshot/zh/folder-settings-light.webp">浅色</a> · <a href="screenshot/zh/folder-settings.webp">深色</a>
    </td>
  </tr>
</table>

### 面板材质对比

桌面全景使用默认的亚克力材质。下图用相同的布局和壁纸展示另外四种材质。你也可以在[官网截图区](https://luciddesk.bbkingdom365.com/#screenshots)切换材质，对比桌面、文件夹和搜索面板。

<table>
  <tr>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/zh/liquid-glass.webp" />
        <img src="screenshot/zh/liquid-glass-light.webp" width="100%" alt="液态玻璃面板边缘折射蓝色壁纸" />
      </picture><br />
      <strong>液态玻璃</strong> · <a href="screenshot/zh/liquid-glass-light.webp">浅色</a> · <a href="screenshot/zh/liquid-glass.webp">深色</a>
    </td>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/zh/solid.webp" />
        <img src="screenshot/zh/solid-light.webp" width="100%" alt="纯色面板使用默认的 85% 不透明度" />
      </picture><br />
      <strong>纯色</strong> · <a href="screenshot/zh/solid-light.webp">浅色</a> · <a href="screenshot/zh/solid.webp">深色</a>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/zh/mica.webp" />
        <img src="screenshot/zh/mica-light.webp" width="100%" alt="Mica 面板带有淡淡的壁纸色调" />
      </picture><br />
      <strong>Mica</strong> · <a href="screenshot/zh/mica-light.webp">浅色</a> · <a href="screenshot/zh/mica.webp">深色</a>
    </td>
    <td width="50%" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="screenshot/zh/mica-alt.webp" />
        <img src="screenshot/zh/mica-alt-light.webp" width="100%" alt="Mica Alt 面板呈现更深的壁纸色调" />
      </picture><br />
      <strong>Mica Alt</strong> · <a href="screenshot/zh/mica-alt-light.webp">浅色</a> · <a href="screenshot/zh/mica-alt.webp">深色</a>
    </td>
  </tr>
</table>

<sub>Mica 和 Mica Alt 需要 Windows 11。示例模拟了壁纸模糊效果，实际显示会随壁纸和系统设置变化。</sub>

<a id="升级与备份"></a>

## 🔄 升级与备份

升级前建议先在 **设置 → 备份与恢复** 创建一份备份。

**商店版**由 Microsoft Store 管理更新。打开 **设置 → 关于 → 在 Microsoft Store 中查看** 可直达商店详情页。

**GitHub 版本**可在 **设置 → 关于** 手动或自动检查更新。点击 **查看更新** 阅读说明，选择 **下载更新**，校验完成后点击 **安装并重启**。如需手动升级，请按当前版本选择对应方式。

- **安装版**：退出程序后运行新版安装程序，沿用原安装范围与目录即可。
- **普通 ZIP**：退出程序后替换程序文件，用户配置目录会自动保留。
- **便携版**：退出程序后替换程序文件，务必保留 `data` 文件夹和 `portable` 标记文件（无扩展名）。

**备份只包含设置与面板布局，不包含原始文件。** 更换电脑时请单独迁移面板中引用的文件，详见[使用手册](docs/usage.md#数据与备份)。

<a id="界面语言"></a>
<a id="系统与兼容性"></a>

## 🖥️ 系统与语言

| 系统环境 | 支持情况 |
| --- | --- |
| Windows 11 x64 | 支持全部五种材质，包括 Mica 和 Mica Alt |
| Windows 10 1809+ x64 | 支持（已由用户实机验证），可使用纯色、亚克力和液态玻璃 |
| ARM64 / 远程桌面 | 尚未完整验证 |

内置简体中文、繁體中文、English、日本語、한국어、Deutsch 和 Русский 共 7 种界面语言。默认跟随 Windows 显示语言（未覆盖的语言自动回退到英文），可在 **设置 → 通用 → 语言** 随时切换并立即生效。

<a id="常见问题"></a>

## 💬 常见问题

<details>
<summary>登录后面板迟迟没有出现？</summary>

LucidDesk 会在后台等待 Windows 桌面准备就绪后自动连接，资源管理器重启后也会自动重连；启动或断线后的前 30 秒内不会立即弹出错误提示。若程序已在运行但面板未出现，请在 **设置 → 关于** 查看桌面连接状态并复制诊断信息。若任务栏托盘图标也未出现，请先在任务管理器中确认程序是否已启动（Windows 可能会延后启动开机自启应用）。

</details>

<details>
<summary>拖入面板或拖回桌面后刷新偏慢？</summary>

桌面面板只调整图标分组，通常应即时刷新；向文件夹面板拖入文件会真实复制文件，耗时取决于文件大小与磁盘速度。如果桌面面板出现明显延迟，请在 **设置 → 关于** 查看桌面连接状态，记录拖动方向、面板类型与等待时长，并附上诊断信息向我们反馈。

</details>

<details>
<summary>图标和面板突然不见了？</summary>

点击任务栏托盘图标即可重新显示所有面板。如果开启了 **双击隐藏桌面**，再次双击桌面空白处即可恢复显示。

</details>

<details>
<summary>桌面面板无法连接？</summary>

请在 **设置 → 关于** 查看桌面连接状态并点击 **重新连接**，同时检查是否正在运行其他桌面整理软件。Windows 资源管理器重启后程序会自动重试；如果仍无法恢复，请点击 **复制诊断信息** 以便反馈排查。

</details>

<details>
<summary>如何反馈问题？</summary>

请前往 [GitHub Issues](https://github.com/Yuch3nE/luciddesk/issues) 描述复现步骤、预期结果与实际表现，并附上 **设置 → 关于 → 复制诊断信息** 的内容。涉及界面显示的问题建议附带截图与系统缩放比例；分享前请先移除个人路径或敏感文件名。

</details>

<a id="文档"></a>

## 📚 更多帮助

[使用手册](docs/usage.md) · [CLI 指南](docs/cli.md) · [更新记录](CHANGELOG.md) · [隐私政策](PRIVACY.md) · [文档导航](docs/README.md)

<a id="源码构建"></a>
<a id="参与开发"></a>

## 🤝 开发与贡献

欢迎提交问题反馈、功能建议、翻译改进或 Pull Request。参与开发前请先阅读[贡献指南](CONTRIBUTING.md)。

项目基于 Rust、Win32 与 Direct2D 构建。编译与打包见[构建指南](docs/development/build.md)，架构与测试见[开发文档](docs/development/README.md)，官网维护见[官网开发说明](website/README.md)。

作者：**Yuchen95**。

<a id="友情链接"></a>

## 🔗 友情链接

[Linux DO](https://linux.do/)

<a id="许可证"></a>

## 📄 许可证

LucidDesk 采用 [MIT License](LICENSE) 开源许可，第三方依赖遵循各自许可证。
