# 文档导航

第一次使用，从[中文使用手册](usage.md)或 [English manual](usage.en.md)开始。官网[使用指南](https://luciddesk.bbkingdom365.com/guide/)使用发布版本的双语手册。

以下使用文档对应仓库中的 **0.36.1** 版本。官网按最新正式版[导入手册](development/website-deployment.md#更新内容与保护)，内容可能与开发分支不同。找不到选项时，先检查“设置 → 关于”中的版本，并使用与主程序配套的 CLI。

## 安装、更新与迁移

| 你的情况 | 阅读 |
| --- | --- |
| 日常安装、更新或卸载 | [安装版](installer.md) |
| 查看本版更新内容、切换更新来源或核对 SHA-256 | [更新软件](usage.md#检查更新) · [Update LucidDesk](usage.en.md#update-luciddesk) |
| 解压运行，配置保存在用户目录 | [普通 ZIP](package.md) |
| 希望配置随程序一起携带 | [便携版](portable.md) |
| 换电脑或恢复布局 | [备份与恢复](usage.md#数据与备份) |

普通 ZIP 与便携版的数据位置不同。迁移前，在“设置 → 备份与恢复 → 配置维护”中点击“打开文件夹”确认实际位置。**配置备份不包含原始文件**，换电脑时需要单独迁移这些文件。

## 按任务查找

| 想做什么 | 阅读 |
| --- | --- |
| 新建面板、收纳图标 | [桌面面板](usage.md#桌面面板) |
| 按扩展名或名称归类桌面图标 | [自动分类](usage.md#自动分类) · [自动分类专题](desktop-classification.md) |
| 合并、切换和分离标签 | [标签页](usage.md#标签页) |
| 直接浏览常用文件夹 | [文件夹面板](usage.md#文件夹面板) |
| 查找或预览文件 | [Everything 搜索](usage.md#everything-搜索面板) · [文件预览](usage.md#文件预览) |
| 调整主题、材质和字体 | [外观设置](usage.md#外观设置) |
| 使用键盘操作 | [快捷键](usage.md#键盘操作) |
| 备份、导出或恢复配置 | [数据与备份](usage.md#数据与备份) |
| 连接 Agent 或编写脚本 | [CLI 指南](cli.md) · [English quick start](cli.md#english-quick-start) |
| 拖放后刷新延迟、搜索或文件夹加载异常 | [刷新与保存异常](usage.md#刷新与保存异常) |
| 找回面板、排查连接问题 | [常见问题](usage.md#常见问题) |

## 版本与数据

- [中文更新记录](../CHANGELOG.md) · [English changelog](../CHANGELOG.en.md)
- [Microsoft Store 七语言文案](store-listings/0.30.1/)（**0.30.1 商店文案归档快照**）包含各语言的简短介绍、完整介绍、产品功能和搜索关键词。用浏览器打开目录中的 `index.html` 即可预览和复制。
- [隐私说明](../PRIVACY.md) · [Privacy policy](../PRIVACY.en.md)
- [配置示例](config.example.toml)：适合需要手动编辑的用户；先备份，编辑后重新加载或重启。它不是完整布局备份。

## 开发与贡献

普通使用无需编译或阅读实现文档。参与开发请看[贡献指南](../CONTRIBUTING.md)、[构建指南](development/build.md)与[开发文档导航](development/README.md)。[MSIX 打包](msix.md)和[品牌规范](brand.md)面向打包与维护工作。
