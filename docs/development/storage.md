# 配置与工作区存储

应用使用 `config.toml`（格式版本 1）和 `workspace.db`。默认目录为 `%LOCALAPPDATA%\LucidDesk`，`LUCIDDESK_DATA_DIR` 可以指定独立目录；便携版使用程序旁的 `data`。数据目录与环境变量规则见[品牌规范](../brand.md)。

## 实现入口与数据路径

| 入口 | 职责 |
| --- | --- |
| `app/src/main.rs` | 数据目录选择 |
| `crates/luciddesk-storage/src/store/mod.rs` | 数据库打开、偏好路由和工作区保存 |
| `crates/luciddesk-storage/src/store/config.rs` | TOML 解析、外部修改检测、字段更新与原子替换 |
| `crates/luciddesk-storage/src/store/schema.rs` | 结构校验与限定升级 |
| `crates/luciddesk-storage/src/store/tabs.rs` | 标签组元数据读写 |
| `crates/luciddesk-storage/src/store/recovery.rs` | 一致快照、导出和恢复校验 |
| `app/src/pane/recovery.rs` | 备份策略、历史记录及后台任务协调 |

路径选择依次检查数据目录环境变量、程序旁的 `portable` 文件、默认用户目录。`config.toml` 与选中的 `workspace.db` 同目录，自动备份存于该数据目录的 `backups` 子目录。开发和测试使用独立目录，避免修改日常工作区。

MSIX 桌面 DLL 的 `LocalState\DesktopComponent` 缓存由独立部署逻辑管理，不应将其当作配置与工作区的数据目录；见 [MSIX 打包与运行](../msix.md)。

## 全局配置

纯色默认值由 `luciddesk_core::Backdrop::solid_default` 统一提供：深色 `#202020`、浅色 `#E9EDF2`、不透明度 0.85。新配置创建时省略 `appearance.solid.color`，在界面首次选择纯色时按当前主题解析并保存实际颜色；显式保存的颜色始终保留，不能将旧默认值误当作未选择状态。恢复默认会按当前主题重新取值，普通主题切换不改写自定义颜色。手动把缺少颜色的配置改为 `material="solid"` 时，存储层仅能根据配置主题确定默认值（`light` 用浅色，`dark/system` 用深色），不查询 Windows 系统主题。

CLI 设置接口显式写入缺省的纯色值时也要保存这个选择；之后相同值的重复写入仍不产生 I/O。相关回归位于 `config_tests::initial_solid_color_is_unselected_and_explicit_colors_are_preserved` 与设置侧的 `solid_defaults_follow_theme_until_a_color_is_saved`。

根级字段 `language` 保存界面语言：`system`、`zh-CN`、`zh-TW`、`en-US`、`ja-JP`、`ko-KR`、`de-DE`、`ru-RU`。旧配置缺少该字段时默认 `system`，无效值报错；通过设置页修改后立即生效；手动编辑配置文件后使用“重新加载配置”或重启应用。

`config.toml` 是下表所列偏好的持久化来源，界面和外部编辑器共用同一文件。字体、备份策略等未映射到 TOML 的偏好仍保存在数据库 `metadata`，不能将所有全局设置都视为 TOML 字段。示例见 [config.example.toml](../config.example.toml)。

| 节 | 内容 |
| --- | --- |
| `cli` | 命令行控制开关，默认开启 |
| `updates` | `auto_check` 默认开启。`download_route` 默认为 `auto`，可固定为 `cnb` 或 `github` |
| `desktop` | 双击隐藏和桌面分类规则，默认均关闭 |
| `diagnostics` | 日志级别，默认 `error` |
| `appearance` | 默认主题和材质；每种材质分别保存强度、颜色或不透明度 |
| `graphics` | `mode` 为 `auto`、`hardware` 或 `software`，`adapter` 为 `auto` 或显卡标识。两项默认为 `auto`，见[图形设置](rendering.md#gpu-加速与渲染-gpu) |
| `panel_defaults` | 圆角、图标网格缩放、边框、吸附、文字颜色、自适应模式、底色保护和阴影 |
| `show_panels` | 显示面板快捷键的启用状态与组合键 |
| `search` | Everything 开关 |
| `preview` | 预览开关、提供程序（Peek 或 QuickLook）和快捷键 |

颜色使用 `#RRGGBB`，不透明度使用 0–1，材质强度使用整数 0–100（50 对应界面的默认，界面显示值为该值减 50）。旧配置中的搜索快捷键以及搜索和预览程序路径会被忽略。快捷键支持 Ctrl、Shift、Alt 与空格、字母、数字、F1–F24，保留文件操作和系统组合不能使用。显示面板的全局快捷键额外要求包含 Ctrl 或 Alt 且不支持 F12（见 `app/src/pane/show_hotkey.rs` 的 `valid`），与预览快捷键规则区分。

首次创建使用默认配置，不从旧数据库导入。缺失字段使用默认值。错误类型、非法数值和未知配置版本会报告错误，不覆盖原文件。配置通过同目录临时文件、同步写入和原子替换保存，没有变化时不写入。

实际修改并保存全局配置时，会一并清理废弃的 `search.shortcut`、`search.everything_path`、`preview.peek_path` 和 `preview.quicklook_path`。旧版 `plugins.disabled` 仅在字符串为空或全为空白时清理。因清理而变空的配置节会移除，附在已删除项上的注释移至文件末尾。未知字段和非空插件禁用名单保留。启动、重新加载、导出和恢复备份均不触发清理。

默认 TOML 文档在进程内首次使用时解析一次，后续只读共享；创建配置时复制后再修改。命名设置补丁在预览或提交时各进行一次完整解码校验，保存时不重复校验同一文档；提交仍先校验，再检测外部修改并原子写入。

外部修改后，在“设置 → 备份与恢复”点击“重新加载配置”，或重启程序。没有文件监听和半成品编辑自动应用。运行时重新加载失败会保留当前有效设置。界面保存前检查文件是否被外部改动，有冲突时要求先重新加载。

面板主题和材质各自保存继承标记。重新加载配置时，继承值跟随全局设置，单独选择的值即使与全局相同也会保留。面板位置、标题与文件夹路径不属于全局配置。

应用内部 preference 接口仅将 `config::KEYS` 中的键通过适配层路由到 TOML，文件夹排序键路由到关联表，其余键访问 `metadata`；内部编码字符串不是对外配置格式。内存数据库仅用于测试和临时会话，其偏好保存在内存中。

### 更新偏好

存储键 `auto_check_updates` 和 `update_route` 分别映射到 `[updates].auto_check` 与 `[updates].download_route`。前者只控制后台检查，后者决定检查和下载的来源。旧配置缺少线路字段时使用 `auto`，不接受自定义 URL。上次检查时间和可用版本只保存在运行时。详见[应用更新检查](build.md#应用更新检查)。

## 数据库结构

| 表 | 内容 |
| --- | --- |
| `metadata` | 非 TOML 偏好、标签组、内部状态及备份/恢复配置快照标记 |
| `panels` | 标题、几何、类型、主题、材质、折叠、锁定、置顶、自动收起及外观继承状态 |
| `panel_folder_settings` | 文件夹路径、列表/图标视图、排序列与方向，通过外键关联面板 |
| `panel_folder_view` | 文件夹列宽与显示列，`visible_columns` 为 NULL 或无记录时跟随全局显示列 |
| `desktop_items` | Shell 身份、桌面/面板归属和位置，面板归属有延迟外键约束 |
| `monitor_layouts` | 显示器组合下的物理像素几何，通过外键关联面板 |

SQL 对布尔值、类型、几何、颜色、不透明度和归属字段实施约束。

保存工作区在事务内按主键 upsert，只更新发生变化的记录，并删除已经移除的记录。独立选项保存不会重写布局；重复保存同一工作区不会增加数据变更计数。多显示器快照没有变化时也跳过写入。

### 视图继承

`metadata` 中的 `panel_view_inheritance:<id>` 分别记录视图、图标大小和排列方式的跟随状态。视图包含列表、带文件名的图标和仅图标。自动排列与网格对齐共用排列方式标记。全局排列方式和随之转换的图标位置在同一事务内提交，显示列的跟随状态与列宽、排序独立。

`panel_options:<id>` 沿用版本 2 的稀疏 JSON。可选的 `display` 对象保存快捷方式箭头、标题加粗、标题分隔线、彩色文件夹图标、子文件夹打开方式和文字阴影风格。缺少字段表示继承，显式的 `false` 和与默认值相同的选择均保留。最后一项恢复跟随后省略空对象。旧的 `panel_header_divider:<id>` 和顶层 `text_shadow_style` 不决定新控件的值，避免旧配置升级时改变显示效果。

子文件夹打开方式的全局默认值仍保存在 `folder_entry_mode`。两个设置窗口和文件夹激活路径共用 `EntryMode::current`，按工作区的 `change_count()` 更新缓存。面板显式选择优先，文件和普通桌面面板不受影响。

读取缺少标记的旧工作区时，逐项与该工作区的全局值比较，一次性写入标记，并将与全局一致的显示列掩码置为 NULL。以后按标记加载，避免全局值变化后覆盖恰好与之相同的手动设置。

`load_workspace` 在同一个 SQLite 事务中读取工作区并迁移视图、显示列、标签组共享设置和面板选项。加载失败时这些改动一并回滚。打开数据库时的表结构升级在独立事务中完成。

### 桌面图标原位

Explorer 视图中的原位用像素表示，与面板内的网格坐标和自由摆放坐标分开。主程序将显示器布局、图标大小、间距和 DPI 组合成布局键，按项目的 `persistent_key` 关联坐标。视图原点偏移可能产生负坐标。任一轴为 `LONG_MAX` 表示尚未落位，读写时都跳过。

`metadata` 最多保存 8 套布局。第 0 套沿用 `desktop_origin_layout_v1` 与 `desktop_origin:`，其余使用 `desktop_origin_layout_v2:<slot>` 与 `desktop_origin_v2:<slot>:`。新布局优先用空槽，满时替换最久没有更新坐标的布局。读取和重复确认不改变淘汰顺序。

收到[成员确认](hybrid-desktop.md#成员与坐标恢复)后，事务只合并仍归属面板的有效坐标。若所有项目都已移出，迟到的确认不会挤掉其他布局。显示器切换期间收到的旧布局回执也不会写入新布局。

### 手动网格排列

普通面板用 `metadata.panel_fixed_grid:<id>` 保存模式标记，与工作区在同一事务中保存和删除；位置复用 `desktop_items` 的行、列字段，不增表或扫描目录。没有标记时维持旧版紧凑排列，菜单“自动排列图标”勾选；标记为 1 时取消勾选。关闭自动排列图标时按当前列数将连续顺序转换为网格，开启自动排列图标或显式排序时重新排列；显式排序不改变模式标记；固定模式下清单刷新、删除和跨面板移出跳过顺序归一化。重复保存仍复用差量更新，无内容变化不写入。

自由排列另用 `metadata.panel_free_layout:<id>` 保存模式；图标复用 `desktop_items.x/y` 存储内容区 DIP 坐标，`grid_column/grid_row` 保留网格后备位置。旧表只允许原生桌面坐标，因此首次打开会在事务中升级该约束、复制原数据并重建索引，不重置布局。关闭自动排列图标、对齐开关和坐标在同一保存事务中更新；自由模式显式重排后写入对应 DIP 坐标，移出面板或启用网格/紧凑排列时清除自由坐标。

自由摆放时，`metadata` 中的 `pane_layer:<identity_key>` 记录手动拖动后的叠放顺序。缺少该项时沿用原有顺序。绘制和命中按相反方向遍历同一顺序，列表仍按原有顺序显示。移出面板、重新对齐或删除条目时，在同一事务内清除对应层级。自动填空只使用当前图标矩形，缺少自由坐标时才采用后备网格位置。

绘制、命中、框选、滚动和键盘导航使用当前模式的坐标；列表视图保持连续显示，不覆写网格。CLI 内容适配计算空行和已占用列的范围，防止适配尺寸时覆盖用户布局。

### 面板尺寸的保存与恢复

`RectDip::new` / `Panel::new` 的初始尺寸约束仅用于新建默认面板。适配或手动缩放后的有效尺寸使用 `RectDip::from_bounds` 和 `Panel::set_rect` 保留；数据库加载在构造面板后恢复已保存的矩形，不能再次按初始 260×160 DIP 撑大。显示器布局与原生窗口位置事件也使用同一实际边界语义。

CLI 几何 schema 仅要求宽高为正数，实际最小尺寸由主程序根据图标、标签和视图计算。此变更不修改数据库结构，不增加迁移。`measured_small_panel_bounds_survive_database_roundtrip` 覆盖 112×135 DIP 往返与重复保存不写入；自动收起仍属于临时视图状态。

### 兼容性与限定升级

应用主题保存在 `config.toml` 的 `appearance.theme`，可选 `system`、`light`、`dark` 和 `wallpaper`。面板默认主题保存在 `appearance.panel_theme`，除上述取值外还支持 `app`，表示沿用应用主题。只有 `inherit_theme` 为真的面板才采用面板默认主题。

首次创建工作区和配置文件时，`appearance` 下的 `theme` 和 `accent` 均为 `system`，`panel_theme` 为 `app`，`material` 为 `acrylic`。已有配置保留原值。旧配置或备份缺少 `panel_theme` 或 `material` 时，分别沿用 `app` 和 `mica`。已有数据库补建配置文件时也沿用这两个兼容值。

设置页根据这两个原始值显示主题和壁纸作用范围。选择预设会一起保存这两项。面板显式指定与应用相同的主题时，界面显示对应的统一主题，保留原有的显式选择。其他无法匹配预设的组合显示为「自定义」。展开自定义选项只改变当前窗口的显示状态。

数据库 v1 的 `panels.theme` 仅允许 `system`、`light` 和 `dark`。跟随壁纸的面板将该列存为 `system`，并在同一事务内保存 `metadata.panel_wallpaper_theme:<id>=1`。切换到其他主题或删除面板时清除标记。

打开已有数据库时，`schema::validate_and_upgrade` 将必需表和索引的 SQL 定义与当前结构比较，忽略空白和大小写。它不是通用迁移框架，也不是任意旧结构的兼容承诺。

已知升级包括将 `panel_folder_settings.sort_column` 的 `0..2` 约束扩展到 `0..3`、补齐 `desktop_items` 的自由坐标约束，以及补建缺失的 `monitor_layouts_panel` 索引和 `panel_folder_view` 表。所有必需结构通过校验后，在同一事务中保留既有数据并吸收旧列设置。其他不匹配结构报告错误。

`released_schemas_preserve_workspace_and_upgrade_once` 使用 v0.8.1、v0.19.1 和 v0.20.4 的结构创建 SQLite 数据库，核对升级后保留的工作区数据，以及再次打开时没有重复写入。安装器的旧版兼容规则见[安装版说明](../installer.md)。

标签组另由 `metadata.pane_tabs_v1` 保存并执行成员校验，缺少该键表示独立面板。其读取约束见[普通面板标签页](pane-tabs.md)。配置的 `config_version` 与数据库结构校验是不同机制，不能以修改 TOML 版本号代替数据库升级。

### 工作区保存的提交边界

数据库事务覆盖数据库行，不覆盖整个应用状态。`save_workspace` 在数据库提交前保存关联 TOML；提交失败时尝试恢复之前的配置内容，恢复本身也可能报错。因此不能宣称数据库与 TOML 构成跨文件原子事务。

内存模型、窗口和 Shell 文件操作也不随数据库回滚自动恢复，由调用方协调。成功写入后的变化回调只应排队通知，不应同步重入存储对象。详细接口约束见 [Rust API 与资源生命周期约定](rust-api-review.md)。

## 备份与恢复

导出文件仍为单个 `.db`，方便复制和管理。SQLite Backup API 创建一致快照，`metadata.backup_config` 在备份副本中保存完整 TOML（含注释）。完成全部写入后才发布目标文件；日常工作数据库中不维护该配置副本。

恢复采用同样的结构校验及限定升级规则，不支持任意历史数据库格式。来源以只读方式打开，先执行 `PRAGMA integrity_check`，再在隔离副本中检查配置格式、工作区和外键，最后替换当前数据库与配置文件。配置文件写入失败时尝试从隔离快照回滚数据库，回滚失败也会向调用方报告。跨文件恢复中断时，数据库内的 `pending_config` 记录让下次启动完成配置写入。恢复成功后清除该记录。来源备份始终不修改。

普通 `export_backup` 拒绝覆盖已有目标。显式替换导出和普通导出都先在目标目录生成临时快照，写入配置和标记后执行完整性校验。校验失败或目标旁存在同名 `-wal` 文件时，停止发布并保留原目标。

备份链路不设单文件大小上限。来源统一通过 SQLite Backup API 按每批 128 页复制（`recovery.rs` 的 `copy_database` 循环 `backup.step(128)`）。磁盘可用空间检查（`check_backup_space`）只用于磁盘隔离副本、备份导出临时快照、恢复写入及页大小调整暂存等备份链路径，普通工作区增量保存不做空间预检查。空间检查只估算本次写入，后续写入和同步错误仍须处理。隔离副本超过 8 MiB 时使用私有临时目录，随连接关闭释放。大工作区使用 WAL 时，界面线程通过只读事务固定数据库版本，同时保存 TOML 内容，后台线程完成复制后释放读事务。

预览和恢复先解析内嵌的 `backup_config`，再用其中的全局设置加载工作区、迁移旧版面板覆盖项。这样可以保留与全局设置不同、恰好等于出厂默认值的面板设置。恢复到带配置文件的工作区时必须有有效的 `backup_config`。

### 应用层恢复与导出保护

应用层恢复分两个阶段：确认后，在同一次 `PaneApp` 借用内生成当前快照并记录 `change_count()`，后台写入 `before-restore` 文件；真正应用前再次比较计数，并检查 `hybrid::workspace_save_pending`。若配置变化或工作区仍待保存，取消恢复并解除忙状态，提示重新选择备份，不用旧快照覆盖新改动。这里的计数只覆盖存储 API 的进程内变更，不等同于跨进程锁；外部 TOML 修改仍由 `check_disk()` 检测。

`store.restore_backup_tracked` 返回存储错误及提交状态。确认未提交时，应用层显示“未执行恢复”，不再次恢复磁盘上的旧快照。成功替换数据但 `runtime::reload` 失败时，才尝试恢复前备份并重新加载。不要把“备份无效”与“恢复后重载失败”合并成同一回滚路径。

导出入口按不区分大小写的文件名拒绝 `workspace.db`、`workspace.db-wal`、`workspace.db-shm` 和 `config.toml`，并比较实际数据库/配置路径及可解析的规范路径，避免覆盖工作文件。已有普通备份的覆盖仍需明确确认，并使用临时文件发布。回归用例覆盖损坏输入、准备后配置变化、文件名大小写、配置文件被占用导致写入失败，以及运行时重载失败后的回滚；测试使用临时数据目录。

### 自动快照与任务调度

自动快照和手动导出复用底层快照逻辑。默认启用自动备份、间隔 5 分钟、保留 10 份；当前可选间隔为 5、15、30、60 分钟，保留数量为 10、20、50 份。策略保存在数据库中。

自动任务需要满足变化尚未检查、最后一次变化已过去 10 秒、距离上次尝试达到策略间隔，且没有其他备份任务在执行。后台按恢复流程冻结并校验最近一份备份，逐行比较有序数据和 SQLite 值类型，忽略备份标记。只有校验通过且内容一致时才跳过创建。来源被占用、残留 WAL 或校验失败时，仍会尝试创建新备份。

自动快照和恢复前快照在 `metadata.backup_manifest_history` 中记录发布时的文件名。只有标记与当前文件名一致的对应类别快照才参与清理。手动导出会移除此标记，重命名的副本和缺少标记的旧备份由用户管理。清理为刚生成的快照预留一个名额，避免时钟回拨导致误删。界面恢复在写入前锁定回滚文件，直到窗口重载或回滚结束。只有恢复和重载都成功后才在后台清理，保留本次快照和另外最多 4 份。命令行恢复期间不清理历史。

恢复前另存当前状态，备份任务串行执行，界面仍允许调整策略。备份不包含桌面真实文件、文件夹内容或已安装的外部程序，收纳与布局只保存引用。恢复不会找回已删除的真实文件。

## 修改与验证

新增持久化设置时，先确定它属于 TOML 偏好、面板数据还是内部元数据；同步更新默认值、解析校验、写入映射、备份恢复及示例。修改表结构时明确支持的输入结构，不能仅调整建表 SQL 后假定已有数据库可以打开。

在已准备好的构建环境中运行存储测试：

```powershell
cargo test -p luciddesk-storage --lib --locked --offline -- --test-threads=1
```

重点回归入口：

| 测试 | 检查内容 |
| --- | --- |
| `external_edits_require_reload_preserve_comments_and_reject_invalid_values` | 外部编辑冲突、注释保留和非法值拒绝 |
| `unchanged_workspace_does_not_rewrite_database_or_config` | 无变化保存不重写数据 |
| `size_sort_upgrades_existing_databases_and_survives_reopen` | 限定结构升级及重开 |
| `folder_sort_upgrade_does_not_modify_an_incompatible_database` | 其他结构不兼容时不进行局部升级 |
| `failed_workspace_commit_preserves_configuration` | 数据库提交失败后的配置恢复 |
| `corrupted_backup_config_is_rejected_before_changing_live_state` | 无效备份在修改当前状态前被拒绝 |
| `interrupted_restore_finishes_config_write_on_reopen` | 中断恢复后的配置补写 |

另外在隔离目录检查外部编辑后重新加载、继承与覆盖、导出再恢复、丢失来源文件及自动保留策略。测试结果应区分存储 API 验证与完整 UI 恢复，不将内存数据库测试当作跨文件中断恢复的证明。环境和实机要求见[构建与验证](build.md)及[验证与兼容边界](validation.md)。

## SQLite 恢复后的保存行为

工作区恢复使用 `workspace.db`，备份为 `.db`，全局配置继续使用 `config.toml`。已有兼容数据库直接打开；此前的 `workspace.json` 和 JSON 备份不读取、不转换、不删除。只有 JSON 的数据目录会创建新数据库；要恢复旧布局应使用原 SQLite 数据库或数据库备份。

鼠标触发的自动展开和收起只改变窗口模型。数据库保存手动折叠状态和自动收起开关。关闭自动收起时恢复手动状态，同一窗口的标签共享临时状态和动画。

面板在收起时和展开动画结束前都使用临时窗口高度。保存面板位置、采集显示器布局或计算合并后的窗口尺寸时，保留完整展开高度。这样在一个面板展开的同时移动另一个面板，也不会把标题栏高度或动画中间帧写入布局。

窗口几何与显示器布局通过 `save_workspace_with_layout` 在同一个 SQLite 事务提交。无变化的行使用有条件 UPDATE/UPSERT 跳过；测试通过第二连接的 `PRAGMA data_version` 验证合并保存只提交一次，重复保存不修改数据库文件。SQLite 恢复不保留 JSON v2 的 UUID / revision 格式；后续 CLI 协议需独立设计。


## 数据库写入优化

`monitor_layouts` 保留 `(topology,panel_id)` 联合主键，并增加 `panel_id` 索引，支持删除面板时定位所有显示器组合中的关联布局。兼容数据库缺少此索引时，在完整结构校验通过后补建，后续打开不会重复修改数据库。旧备份在隔离副本中使用同一校验和补建逻辑，不修改来源文件。

保存使用有条件 UPSERT，并缓存面板、图标和布局的写入语句。删除面板依靠外键级联清理文件夹设置和布局，不再每次保存扫描清理不存在的孤立布局；同时按完整键名删除该面板的列表视图、列宽和可见列元数据，避免影响其他面板。

内存数据库和备份副本中的外观配置也采用差异更新，只有取消外观默认值时才删除旧配置。独立显示器布局保存读取当前面板 ID 集合，按集合差异删除、按字段差异更新，避免重复读取整份几何和平方级逐项匹配。未改变数据的保存不会触发变化回调。

SQLite 工作库在创建或完成完整校验与旧结构迁移时，在同一事务里写入 `PRAGMA user_version`。已标记为当前版本的工作库下次打开时跳过完整结构校验。外部备份仍在隔离副本里完整校验后读取或恢复。

文件工作库使用 WAL，并在启用 WAL 时设置 `synchronous=NORMAL`。正常提交由检查点同步到磁盘，系统掉电时可能丢失最近的提交。涉及同时替换 `config.toml` 的恢复使用 `FULL` 同步，确保先持久化数据库里的待恢复配置。导出的备份仍为可单独复制的 `.db` 文件。


### 交互保存与备份变更计数

重置全局面板布局时，`view_defaults::reset_layout` 批量保存快捷方式箭头、标题加粗、标题分隔线等默认值。若跟随全局的面板需要转换排列方式，`save_state` 在同一数据库事务中保存新布局和默认值，失败时还原内存中的工作区。没有面板需要转换时，`save_metadata_preferences` 只更新元数据，拒绝 TOML 和文件夹排序键。显式设置的单面板偏好保持不变。全局面板选项仍独立保存到 TOML，数据库与 TOML 不构成跨文件原子事务。

标签切换通过 `save_active_tab` 只更新 `pane_tabs_v1`，不遍历或写入面板、图标和配置。保存前在同一事务中检查来源仍为当前活动标签、目标仍属于原组；过期请求报错，由调用方回滚内存选择。

`change_count()` 是存储 API 成功变更的进程内计数，不再直接暴露 SQLite 累计写入数。写入前后差值仅在成功提交后计入；回滚以及其后的无变化保存均不使备份重新变脏。数据库恢复成功显式增加计数，保证纯数据库恢复也能被备份调度识别。该计数不是持久化版本号，也不追踪外部进程直接修改数据库。


### 桌面组件连接诊断

桌面尚未就绪（`ConnectError::Stale`）时自动重试，自动探测的告警弹窗有 30 秒静默期（静默只抑制自动弹窗，不抑制 ERROR 诊断记录）。非 `Stale` 的占用、连接失败或同步中断立即安排独立警告，手动重连豁免静默并会根据新结果再次提示。告警已进入 `Showing`/`Shown` 后，在未恢复前即使故障原因变化也只更新记录与诊断 ID，不再自动弹第二个警告窗（`Shown` 状态下只有手动重连失败才再次提示）；仍处于 `Pending` 排队态的旧弹窗回调在恢复或原因变化时失效。同一原因正常写入成功时沿用诊断 ID，不重复写文件；若上次写文件失败，间隔满 5 秒后的下一次故障通知会重新尝试记录并生成新 ID（没有后台定时器自动重试）。原因变化会触发新记录并生成新诊断 ID。首次成员同步确认（`sync_confirmed`）才结束本次故障，并以 INFO 级别写 `desktop.connection.recovered` 恢复摘要（默认 ERROR 级别不落盘）：消息记录本机恢复时间戳、当前 `issue.report.id()`（若经历过写失败重试替换则是替换后的当前 ID）、尝试次数 `attempts`、故障持续毫秒数 `elapsed_ms`（自 `started` 起算）和当前告警状态 `notice`。

`crates/luciddesk-diagnostics` 将主程序日志写入数据目录的 `logs/diagnostic.log`。每个文件上限 256 KiB，保留一份轮转文件 `diagnostic.previous.log`。更新器使用同一目录下的 `updater.log` 及 `updater.previous.log`。可在“设置 → 通用 → 诊断日志”选择 ERROR、WARN、INFO、DEBUG 或 TRACE，立即生效并保存到 `config.toml` 的 `[diagnostics].level`。默认级别为 ERROR。配置值无效时拒绝加载。启动、重载及恢复备份时同步级别。被级别过滤的事件不会触发文件访问。

程序生成的日志字段、错误说明、诊断报告和错误弹窗的复制内容统一使用英文。界面提示和操作按钮使用当前界面语言。写入日志时保留原始文件名、路径、用户数据、外部组件提供的上下文和系统错误码。完整报告附带原始日志，旧版记录可能包含其他语言。提供给他人前请检查个人信息。

诊断 ID 由进程号和序号组成（`pid-序号`），对应 `FailureReport` 所引用记录的 `event_id`。仅当事件被合并（`Coalesced`）时，`Diagnostic ID` 和复制行引用此前已写入文件的首次记录，本次触发时间只在 `Log status` 的 `last seen` 中体现；当事件被文件限流（`RateLimited`）、级别过滤（`Filtered`）或写入失败（`Err`）时，`Diagnostic ID` 取本次内存记录的序号生成 `pid-序号`，该 `event_id` 不会出现在 `diagnostic.log` 文件中，原因见 `Log status`。内存摘要中的 `first_event_id` 指向内存合并项首次观察到的事件序号（摘要主体行是最近一次记录行）。弹窗的复制内容是 `FailureReport::details()` 生成的英文诊断文本，包括 `Diagnostic ID`、日志文件位置（`Log file`）、写入状态（`Log status`）及格式化后的记录行 `Record.line`（经转义与长度截断、系统错误说明英文化替换的 v2 行，不是未加工的原始消息）。另外，写入日志失败后桌面连接提示正文也会用界面语言提示写入失败，复制文本里仍可看到诊断信息。合并、文件限流、级别过滤和写入失败在 `Log status` 中分别标记。文件不可写时，仍可复制诊断。

`luciddesk-log-v2` 使用本机时间和时区偏移，每条事件占一行。

```text
# format=luciddesk-log-v2 written_at="2026-12-31 02:30:36.912 +08:00" time=computer-local report="LucidDesk ...\r\nWindows ..."
[2026-12-31 02:30:36.912 +08:00] level=ERROR component="desktop.hook.attach" message="Desktop filter connection failed (0x80070005)" | source="app\\src\\pane\\runtime\\connection.rs:32:9" | sequence=5 elapsed_ms=426 pid=1234 thread=ThreadId(1) thread_name="main" | version="0.33.0" build="example" | event_id=1234-5
```

文本字段转义后写入。版本、构建和组件各最多截取 128 个 Unicode 字符，报告头正文和单条消息各最多截取 16384 个 Unicode 字符；超限时在截断结果末尾追加 ` [truncated; omitted_bytes=N]`（`N` 为省略部分的字节数，该后缀在长度限制之外追加，因此超限字段字符串总长会略超过 128/16384 字符）。`suppressed`、`rate_limited` 仅在非零时追加。旧文件原有字节保持原样，新记录按当前格式追加；轮转或新进程首次向已有非空日志文件追加写入时，会写入本会话缓存的同一份文件头（`written_at` 和报告正文在进程内首次生成后不再重算，轮转不刷新时间戳或报告内容）。读取工具需要兼容旧记录或多次会话文件头。

渲染支持日志通过诊断库 `TraceFile` 写入，使用相同的 v2 行格式（行内 `sequence` 后已有进程级起点的 `elapsed_ms`），并在行尾 `event_id` 之后再附加一个以本次 `TraceFile` 创建为起点的 `elapsed_ms`（因此一行会有两个同名 `elapsed_ms` 字段，末尾这个相对跟踪启动计时）。`TraceFile` 的 `version`/`build` 只做 128 字符截断，不附 `omitted_bytes` 后缀。它仍由 `LUCIDDESK_RENDER_TRACE` 显式启用，独立于普通日志等级，每次启动覆盖指定文件，最多 4000 条事件（另有一行报告头）；默认不创建、不写入。没有后台刷新。

主程序和库的运行日志统一接入诊断库，渲染支持日志也由诊断库负责写入。测试与桌面快照的控制台输出、构建脚本的 Cargo 指令及 CLI 协议输出各自保留原有通道。QuickLook 通过管道进行进程间通信。

经 `log()`（含 `emit!` 走 `log` 路径）写出的日志在写入失败时，按全局最多每 5 秒一次的频率向 stderr 输出兜底记录；`capture_failure()` 写失败不写 stderr，只把写失败原因记入 `FailureReport`（体现在 `Log status` 的 `File write failed` 中，桌面连接提示正文也会用界面语言提示写入失败）。诊断不修改数据库或 TOML。默认级别下，正常连接、普通查询和 INFO 恢复事件不会创建日志。旧版的 `desktop-component.log` 继续保留。


#### 默认 ERROR 级别的交互测量

2026-10-04 在独立测试进程、临时数据目录运行真实面板和设置窗口，测量 35005 ms、677 次采样、68 次自动收起/展开，并投递鼠标移动与滚轮消息。测量前主动写入一条 ERROR 标记，日志由始至终为 298 字节，文件内容和修改时间均不变。

统一日志格式后复测：35025 ms、684 次采样、69 次自动收起/展开，日志保持 320 字节，文件内容和修改时间均不变。

这是隔离 UI 路径的文件测量，不包含完整 Explorer 会话、真实错误场景或系统级磁盘跟踪。真实 ERROR 仍会写入；同一错误的限流策略也不意味着错误期间完全不写日志。

复现命令：

```powershell
cargo test -p luciddesk --bin luciddesk --locked --offline normal_interactions_do_not_write_diagnostic_log -- --ignored --nocapture --test-threads=1
```

该测试默认忽略，应单独运行，避免其他测试的全局日志状态干扰结果。


## 文件夹与搜索面板的局部保存

- `panel_folder_settings` 保留映射目录、显示模式、排序字段；`panel_folder_view` 使用四个 REAL 列保存列宽比例、一个整数位掩码保存显示列。约束要求列宽均在 0–1 内且总和约为 1，名称列始终显示。外键级联清理随文件夹设置或面板删除。
- 已有列设置 metadata 在已验证的结构升级事务中转换；创建面板时尚无父行的默认值会在工作区保存事务中归入专用表。无效旧值保持原样，沿用 UI 默认值回退，不静默删除。重复的有效设置只比较数值，不因字符串格式差异重复写入。
- 普通、文件夹、搜索面板的移动/缩放结束共用 `save_panel_geometry`，只更新面板矩形与显示器布局，以一个事务提交；无变化不产生行更新，不遍历桌面项目、不读写 TOML。失败回滚数据库及本次内存工作区修改。
- 搜索面板继续使用 `panels.kind=search` 保存外观和布局；搜索词、分页结果、选择、滚动均为临时内存状态，不新增历史或结果表。文件夹导航和枚举结果同样不持久化。

桌面同步和调试菜单诊断写入 `logs/diagnostic.log`。级别、组件、调用位置和消息相同的记录按固定窗口合并：以上一次实际写入文件的时间为起点，30 秒窗口内的重复命中只累加 `suppressed` 计数、不延长窗口；窗口满后下一次写入附带 `suppressed` 并开启新窗口。去重缓存上限为 64 条或 256 KiB。ERROR、WARN 和其余级别共用的第三组各有独立限额，每组每 30 秒最多写入 64 条。下次写入时用 `rate_limited` 报告超限数量。日志目录不可写时退避 5 秒，由后续事件触发重试。首次写入时缓存日志头的系统信息。没有后台定时落盘任务。


### 独立诊断接口

`crates/luciddesk-diagnostics` 为不依赖数据库、GUI 或 Shell crate 的独立日志核心（本机时间转换等平台调用使用 `windows-sys`/`libc`）。主程序在确定数据目录后调用 `initialize`，注入应用版本、构建标识和惰性报告函数。初始化本身不创建日志文件。`app/src/system_info.rs` 提供系统报告，设置页通过 `copy_setting` 辅助函数调用 `windows::checked::copy_text` 将报告复制到剪贴板。指定 `LUCIDDESK_RENDER_TRACE` 后，`app/src/pane/diagnostics/render.rs` 通过 `TraceFile` 记录渲染日志。桌面连接告警状态机、提示与诊断记录归属 `app/src/pane/runtime/connection.rs`，重连调度与退避间隔归属 `app/src/pane/runtime.rs`。

主程序和静态链接的底层库共用同一个进程级日志实例。底层库不得自行初始化或选择文件路径；通过 `luciddesk_diagnostics::emit!(Level::Trace, "shell.menu", "...", ...)` 发出事件，等级过滤发生在格式化参数求值之前。设置中的等级修改即时作用于所有接入模块。未初始化时仅允许 Error 走不抛出 panic 的 stderr 兜底，不自行创建默认目录。不同进程/DLL 不假定共享 Rust 静态变量；Explorer 内当前没有正式运行的直接日志出口，其测试输出不接入应用文件日志。

菜单构建超时使用 Warn，扩展激活失败的细节使用 Debug。菜单和图标诊断遵循设置中的日志等级，不单独写入日志文件。CLI 协议输出保持独立。

### 普通面板排序状态

一次性排序的字段和方向只保存在运行时。排序快照按图标身份保存，工作区提交后的视图刷新按存储变更序号检查失效状态；同一序号直接跳过，不在主循环每次唤醒时重新排序清单。异步结果因面板或内容变化而失效时，同时清除旧排序勾选与快照。

显式排序、完整重排使用 `fixed_grid::visible_columns`，按当前窗口宽度换行；拖放位置编码使用 `fixed_grid::columns`，保留隐藏区域的坐标范围。自由排列切回网格先计算所有坐标的四舍五入目标列，再选取足够的坐标列数并处理占位冲突，不按视口截断。

### 快捷方式更新恢复

`desktop_items` 只保存当前清单。已收纳的 `.lnk` 消失时，桌面会话在内存中保留原路径、面板、网格位置和自由坐标，期限为首次发现消失后的 5 分钟；连续缺失通知不延长期限。重建时只按原路径恢复，不使用旧文件 ID、应用名称或目标程序。恢复后消费记录，主动移回桌面的项目不生成记录，所属面板失效时丢弃。到期由现有桌面维护调度释放；会话重建或程序退出也会丢弃。该缓存不进入 Workspace、数据库或备份，不支持跨重启恢复。数据库不创建快捷方式历史表，也不对开发版遗留表执行迁移或清理。

## 显示开关与备份策略

`pane/interface_flags.rs` 管理显示开关的全局默认值。`Flag::save` 先持久化再更新缓存。`Flag::load` 在键缺失时使用该开关的默认值，例如快捷方式箭头和彩色文件夹图标默认关闭，标题加粗和标题分隔线默认开启。`Flag::resolve` 优先使用面板的显式选择，未指定时读取全局缓存。

备份 `Policy::load` 区分未配置与读取失败/无效配置：仅未配置使用默认值。错误阻止自动备份和清理，设置界面保留已有显示值；不得将失败转换成默认保留数量后执行删除。

插件配置由各插件自行保存到数据目录的 `plugins/<plugin-id>/`。系统监控使用 `plugins/system-monitor/config.toml`，不创建工作区面板记录。主 `config.toml` 只记录插件激活状态；工作区 `.db` 备份不含插件配置，需另行复制该目录。

## 0.22.2 的配置变化

移除 `search.shortcut`，新配置模板不再生成该字段，配置查询和更新接口也不再提供它。旧 TOML 保留该字段时加载会忽略其值，不注册搜索热键，不要求用户手动清理。`show_panels.shortcut` 与预览快捷键继续使用原有配置，不新增数据库表或迁移。
