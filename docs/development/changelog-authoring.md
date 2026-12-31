# 用户更新日志编写与自动渲染规范

本规范面向维护者与接手本仓库的 AI 助手，用于编写根目录的 [CHANGELOG.md](../../CHANGELOG.md) 与 [CHANGELOG.en.md](../../CHANGELOG.en.md)。

LucidDesk 的 **GitHub Release 正文**、**官网更新日志页（`/changelog/` 与 `/changelog/<version>/`）** 和 **桌面客户端更新弹窗** 都从这两份 Markdown 文件读取更新内容，但取用的修订不同。

- GitHub Release 由 `tools/release/release-notes.py` 汇总上一个正式版之后的双语章节。官网以标签为基础，默认允许用 `main` 的当前版本章节修订，详见[官网自动发布](website-deployment.md)。
- 桌面端离线展示编译进当前程序的版本章节。在线查看新版时，按下载线路读取对应 Git 标签中的日志，正文解析预算为 16,000 个字符，标题和换行也占用预算。修改 `main` 或 Release 正文不会改变已安装程序的内嵌说明或旧标签内容。

> 内部架构、接口、构建和测试变更请另行记录在 [开发更新日志](changelog.md)，不要混入面向用户的 `CHANGELOG*.md`。

---

## 1. 版本结构与自动检查

1. **双语版本列表必须完全一致**：`CHANGELOG.md` 与 `CHANGELOG.en.md` 中每一个 `## X.Y.Z · YYYY-MM-DD` 的版本号顺序、数量必须严格一致，官网构建和 `tools/validation/test_release_notes.py` 检查完整版本序列。`tools/release/release-notes.py` 对比本次发布范围内的版本序列，还要求当前版本和上一正式版在两份文件中各有唯一的非空章节。
2. **版本标题格式固定**：
   ```markdown
   ## 0.33.0 · 2026-01-15
   ```
   - 必须以 `## ` 开头，版本号不带 `v` 前缀，使用 ` · `（中间点）分隔版本号与 ISO 日期 `YYYY-MM-DD`。
   - 唯一的历史例外：`0.2.0` 功能基线使用 `## 0.2.0 · 功能基线，未单独发布`（英文 `## 0.2.0 · Feature baseline, not released separately`），属未单独发布的基线记录，不填 ISO 日期；官网将任何不符合日期格式的副标题显示为功能基线，发布脚本只按标题中的版本号提取章节。因此新增版本必须人工核对两种语言的日期。
   - 同时更新两份文件顶部的“当前版本为 **X.Y.Z**”/“Current version is **X.Y.Z**”说明。
3. **按正式版本汇总** 开发中的条目可暂存于文件顶部的“未发布 / Unreleased”下。发版前将未单独发布的中间改动合并到目标正式版本章节。
4. **不要在正文中使用原始 HTML 标签**：官网会转义所有原始 HTML，独立成行的 HTML 注释 `<!-- ... -->` 会被官网和客户端静默忽略。

---

## 2. 内容组织方式（主题卡片 + 时间线）

官网更新页与版本详情页会把每个 `### 主题` 自动渲染为带语义图标与条目计数的独立卡片；桌面客户端更新弹窗也会按主题分节并展示顶部变更统计。

1. **可选版本导语（1 段）**：紧跟在 `## X.Y.Z · YYYY-MM-DD` 下方、第一个 `### ` 之前，用于简明概括大版本核心变化（非必填）。
2. **按用户场景划分 `### 主题`**：
   - 大版本建议拆分为 **3~6 个主题**（如 `### 全新的 Windows 11 文件右键菜单`、`### 文件夹面板`），小维护版本可拆为 **1~3 个主题**。
   - 单个主题建议写 **2～6 条**，每条以 `- ` 顶格起行。官网列表页未筛选时，普通卡片默认显示前 5 条，可展开余下条目。
   - 避免照搬 Git commit hash、内部模块名或重构术语；用用户可感知的界面名称与操作结果描述。
3. **升级注意事项单独成节**：涉及破坏性改动、迁移变化或需要手动升级时，必须单独写在 `### 升级提示`（英文 `### Upgrading` / `### Upgrade notes`）或 `### 从 X.Y.Z 升级到 A.B.C`（英文 `### Upgrading from X.Y.Z to A.B.C`）下。

---

## 3. 官网和桌面端的分类规则

以下规则以官网（`website/src/lib/change-types.ts` 的 `changeType`）分类为准，官网徽章与占比条按以下优先级自动为每条 `- ` 分配类型与颜色：

> **桌面端和官网的分类差异**
>
> - 两端都先去掉常见的加粗和行内代码标记，再判断条目前缀。官网在 `website/src/content/changelog.ts` 中用 `plainNote` 提取纯文本，桌面端在 `app/src/updates/dialog.rs` 中用 `classify_item_tone` 去掉 `**` 和反引号。因此 `**Added** …` 和 `**修复** …` 都能命中相应前缀。
> - 桌面端没有独立的“维护”分类。遇到下文第 2 步中的维护类小节时，桌面端继续按第 3 步判断条目。顶部只统计新增、优化、修复、性能、文档、发布和移除，标签来自 `update-note-tone-*`。升级提示排在摘要和导语之后、普通主题之前，不计入桌面端统计。官网统计包含所有主题中的列表项，`已知问题` 和 `Known issues` 也会单独展示。
> - 两端都在移除、小节名、修复和新增规则未命中时才检查性能关键词。桌面端匹配 `内存占用`、`开销`、`GPU 加速`、`memory usage`、`overhead` 或 `gpu acceleration`。官网对开销和内存占用还要求前文有“减少”“降低”或 `Reduce`。例如在普通主题小节中，“调整缓存以节省内存占用”在桌面端归为性能，在官网归为优化。“新增缓存以降低开销”在两端都归为新增。

1. **显式移除优先**：条目以 `移除`、`删除`、`Remove `、`Removed ` 开头（英文前缀不区分大小写） → **移除 / Removed**（玫瑰红）。
2. **标准分类小节名**（若按类型分节而非按主题分节）：
   - `新增功能` / `新功能` / `New features` → **新增 / Added**（翠绿）
   - `问题修复` / `修复` / `Fixes` → **修复 / Fixed**（琥珀）
   - `性能优化` / `性能` / `Performance` → **性能 / Performance**（紫罗兰）
   - `使用说明` / `Documentation` → **文档 / Docs**（青色）
   - `安装与发布` / `发布流程` / `Packaging` / `Release process` → **发布 / Packaging**（靛蓝）
   - `质量保障` / `维护更新` / `Quality checks` / `Maintenance` → **维护 / Maintenance**（灰蓝）
3. **主题式小节按条目前缀自动推断**：
   - 以 `新增`、`增加`、`Add `、`Added `、`Introduce `、`Introduced ` 开头（英文前缀不区分大小写） → **新增 / Added**
   - 以 `修复`、`解决`、`Fix `、`Fixed `、`Resolve `、`Resolved ` 开头（英文前缀不区分大小写） → **修复 / Fixed**
   - 含 `减少…开销/内存占用`、`降低…开销/内存占用`、`GPU 加速`、`Reduce…overhead/memory usage`、`GPU acceleration` → **性能 / Performance**
   - 其余条目默认归类为 → **优化 / Improved**（蓝色）

> **写作提示**：主题式写作时，尽量用明确的动词起句（如“新增 …”“修复 …”“移除 …”“降低 … 内存占用”），英文动词后加空格再写正文。官网按单词边界识别，桌面端按空白分词，`Fixed:` 等带标点的写法可能得到不同结果。

---

## 4. 富文本与 Callout 渲染约定

| Markdown 写法 | 官网更新页效果 | 桌面客户端更新弹窗效果 |
| --- | --- | --- |
| `**关键特性名**` | 加粗高亮（建议只标短名词/模式名，不要整句加粗） | RichEdit 加粗 + 标题色高亮 |
| `` `Esc` `` / `` `F5` `` / `` `Win + Shift + S` `` | 自动识别为按键，渲染为立体 `<kbd>` 键帽 | 主题强调色高亮 |
| `` `data` `` / `` `-standard.zip` `` / CLI 命令 | 渲染为等宽 `<code>` 标签 | 主题强调色高亮 |
| `[说明文案](docs/cli.md)` | 保留纯文本说明（避免站内断链） | 保留纯文本说明（GitHub Release 中由 `release-notes.py` 自动转为指向当前 Tag 的绝对链接） |
| `### 升级提示` / `### 从 … 升级` / `### Upgrading` / `### Upgrade notes` | 自动渲染为**琥珀色 Callout 横幅** | 自动**置顶**并以琥珀色竖条标题高亮 |

---

## 5. 格式示例（虚构内容）

```markdown
## 0.33.0 · 2026-01-20

本次更新重点强化文件夹面板的快捷操作与搜索响应速度，并修复若干多显示器细节问题。

### 文件夹面板

- 新增 **快捷路径栏**，单击任意父级目录即可跳转，按 `Alt + Up` 返回上级。
- 降低大目录初次展开时的内存占用，滚动缩略图更加平滑。
- 修复深色主题下隐藏项目标签对比度偏低的问题。

### 升级提示

- 升级便携版前请先退出程序，并保留原有 `data` 文件夹。
```

英文版（`CHANGELOG.en.md`）保持相同的版本标题、主题拆分与一一对应的条目。

---

## 6. 发版前 AI 自检清单

更新完 `CHANGELOG.md` 和 `CHANGELOG.en.md` 后，按顺序执行以下检查：

1. 核对两份文件的版本号、日期和顶部“当前版本”声明完全一致。
2. 核对没有泄露内部代码路径、未发布中间版本号或裸 HTML 标签。
3. 运行本地验证命令：
   ```powershell
   python -m unittest discover -s tools/validation -p test_release_notes.py
   cargo test -p luciddesk-window --lib --locked notes::tests -- --test-threads=1
   cargo test -p luciddesk --bin luciddesk --locked updates::dialog::tests -- --test-threads=1
   Push-Location website
   try {
       npm ci
       node --test scripts/*.test.mjs
       npm run check
       npm run build
   } finally {
       Pop-Location
   }
   ```
