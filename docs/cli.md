<!-- release-doc-version: 0.36.0 -->

# CLI 使用

[English quick start](#english-quick-start)

使用安装目录中的 `luciddesk-cli.exe` 控制正在运行的 LucidDesk。无需安装 Rust，也无需编译。主程序、CLI 和 Skill 应来自同一套发布包；命令不会替你启动主程序。

适用于 LucidDesk 0.36.0。使用前可通过 `capabilities --json` 确认正在运行的程序支持哪些操作。

## 选择用法

| 目标 | 示例 | 行为 |
| --- | --- | --- |
| 在终端查面板 | `pane list`、`pane get 1` | 显示列表或详情。用 `--text` 在管道中也显示终端视图。 |
| 浏览命令 | `pane`、`pane update --help` | 离线查看操作和示例。 |
| 让 Agent 查 ID | `item list --unassigned --agent` | 返回精简 JSON。需要路径或坐标时，执行 `data.cli.full_args`。 |
| 让 Agent 预览 | `pane update --id 1 --title "工作" --agent` | 只预览。检查 `data.diff` 后才使用返回的提交参数。 |
| 在脚本中读取完整数据 | `workspace get --json` | 返回完整 JSON 信封。修改命令用 `--dry-run --json` 预览。 |

每次只选一个输出参数。请把示例里的 `1` 换成实际面板 ID。只读的 `pane get`、`folder get`、`search get`、`request get` 可以直接写 ID，也保留 `--id ID` 写法。两种写法不能同时使用。修改命令仍需使用明确的字段参数或 JSON 输入。

## 先确认连接

普通安装或便携版可在程序安装目录使用 PowerShell：

```powershell
.\luciddesk-cli.exe status --json
.\luciddesk-cli.exe capabilities --json
.\luciddesk-cli.exe pane list --json
```

MSIX 版使用注册的执行别名 `luciddesk-cli.exe`（或打包时指定的名称），例如从任意目录运行 `luciddesk-cli.exe status --json`。普通版的安装器不会把 CLI 加入 PATH，在其他目录运行时可使用完整路径。

无法连接时，先确认主程序已在目标 Windows 用户会话中启动，并检查“设置 → 通用 → 自动化”中的“允许 CLI 与 Agent 控制”开关。Agent 可在创建 CLI 进程时指定无控制台窗口，同时重定向标准输入、输出和错误流。

## 诊断日志

默认不写 CLI 日志文件。`--json` 和 `--agent` 的 stdout 只返回 JSON。普通文本错误写入 stderr，本地参数错误给出帮助命令，在线失败时附带可用的请求 ID、忙碌状态和恢复建议。

排查 IPC 阶段与耗时时，可临时启用诊断：

```powershell
$env:LUCIDDESK_CLI_TRACE = '1'
try {
    .\luciddesk-cli.exe status --json 2> cli-trace.jsonl
} finally {
    Remove-Item Env:LUCIDDESK_CLI_TRACE
}
```

每次 IPC 调用完成后，stderr 输出一条 JSON 日志，含 `event`、`command`、`request_id`、`elapsed_us`、`ok`、`exit_code`、`error_code`。耗时包含连接等待和请求响应；快捷修改可出现 status、preview、apply 多条记录，预览轮询也逐次记录。该时间不能直接当作服务端执行耗时。离线帮助、Schema、Skill 命令不产生 IPC 日志。

诊断日志不记录计划令牌、参数、路径、查询内容或完整响应；请求 ID 会保留用于关联，请勿在自定义 ID 中放入敏感内容。需纯 JSONL 日志时配合 `--json` 使用；普通文本模式的错误说明也写入 stderr。仅环境变量值为 `1` 时启用，日志写入失败不改变操作结果，也不触发重试。

## 预览一次修改

下面以重命名面板为例，把 `1` 换成 `pane list` 返回的面板 ID：

```powershell
$preview = .\luciddesk-cli.exe pane update --id 1 --title "工作" --agent | ConvertFrom-Json
$preview.data.diff_summary # 新版 CLI 的紧凑摘要；旧版可能没有此字段
$preview.data.diff # 完整差异仍保留
```

摘要最多列出 50 项变化。`truncated` 标记是否截断，`additional_sections` 列出仍需查看的几何、文件夹偏好或运行时操作等完整 diff 区段。路径是相对于 `diff.before` / `diff.after` 的 JSON Pointer，数组下标不是项目 ID。`change_count:0` 仍可能有运行时影响。用 `--dry-run --text` 可在终端查看变化前后的字段值和额外区段。摘要被截断时终端回退到完整数据。

检查改动符合预期，且 `ok` 为 `true`、`next_step.action` 为 `review_then_apply` 后，提交这份预览：

```powershell
$applyArgs = [string[]]$preview.data.next_step.args
$result = .\luciddesk-cli.exe @applyArgs | ConvertFrom-Json
$result
```

若结果仍为 `pending`，用 `request get --id` 查询 `$result.request_id`。超时或连接中断也先查询原回执，不要重跑修改命令。**未使用 `--agent` 或 `--dry-run` 的快捷修改命令会直接预览并提交。**

| 想做什么 | 命令入口 |
| --- | --- |
| 查看面板、文件归属 | `pane list`、`pane get`、`item list` |
| 修改显示、排序与布局 | `pane update`、`pane sort`、`pane fit`、`pane snap` |
| 合并或切换标签 | `tab merge`、`tab select` |
| 浏览文件夹、搜索 | `folder get`、`folder navigate`、`search query` |
| 查看一键整理结果 | `organize preview --json` |
| 修改设置、登录自启 | `settings get/update`、`startup get/set` |
| 创建、导出或恢复备份 | `backup list/create/export/restore` |
| 查看某条命令的参数 | `help 资源 命令`，例如 `help backup export` |

## English quick start

Use the CLI shipped with the intended LucidDesk installation. For MSIX, run `luciddesk-cli.exe status --json` through its registered execution alias, or use the alias selected when packaging. For a regular or portable installation, run `.\luciddesk-cli.exe status --json` from the application directory or use its full path. If connection fails, check that the app is running in the intended Windows session and Allow CLI and Agent control is on in Settings > General > Automation.

Use `pane` for command discovery and `pane get 1` to read a panel by ID. Terminal lists are human-readable. Pipes retain the original formatted data unless you specify an output option. Use `--text` to force terminal output, `--json` for the full response, or `--agent` for compact JSON and preview-only shortcuts. For a summary, run `data.cli.full_args` to read omitted details.

Preview a shortcut with `--agent` or `--dry-run --json`. Review `data.diff` and execute the exact `data.next_step.args` once for `review_then_apply`. Do not append `--agent` to that array. It blocks `plan apply`. Shortcuts with only `--json` submit immediately. Keep the original request ID and use `request get ID --json` to check pending or uncertain results.

`data.diff_summary` helps locate preview changes before inspecting the relevant full diff sections. It lists up to 50 changes. Check `truncated` and `additional_sections`, and use `data.diff` when older CLIs omit the summary. Geometry and runtime effects can appear in the full diff even when the summary shows zero changes. Argument errors provide targeted help through `data.next_step.args`.

Check the running app’s capabilities for per-pane icon controls and `backup list/create/export/restore`. Backup exports require a new absolute destination path. Restore replaces settings and layout, validates and freezes the selected backup at preview, and saves a pre-restore copy. It does not restore your original files. Keep `rollback_path` if recovery fails; do not repeatedly submit a restore. See the [online Agent guide](https://luciddesk.bbkingdom365.com/agent/) for general setup; the detailed command reference below is in Chinese.

## 帮助与命令发现

帮助可离线使用，不需要启动主程序：

```powershell
luciddesk-cli help
luciddesk-cli help pane
luciddesk-cli help pane snap
luciddesk-cli pane snap --help
luciddesk-cli folder fit -h
luciddesk-cli help pane snap --json
```

参数错误的 `read_help.args` 优先指向对应命令。拼写错误有唯一的相近命令时只建议查看该命令的帮助，其他情况退回已知资源组或总览。CLI 不会按猜测执行。

总览按桌面操作、扩展功能、协议与离线工具分组。资源组列出子命令，具体命令显示在线/离线模式、读取/预览/执行行为、参数取值和必需字段。示例随命令变化，快捷修改示例默认带 `--dry-run`；示例中的 ID 与路径需要替换为实时查询结果。字段说明来自内置协议；复杂字段用 `--input` 提供。`help ... --json` 返回标准响应信封，`data` 含 `usage`、`commands`，修改命令还包含 `field_flags` 和 `operation_schema`，适合 Agent 读取。在线实际支持范围仍以 `capabilities --json` 为准。

CLI 与主程序使用同一发布版本，控制协议版本独立。`--version` 离线查看版本，`--version --json` 同时返回 `cli_version`、`protocol_version`、`skill_version` 和 `output_options`。同一版本号的不同构建可能支持不同参数。若旧版拒绝组合参数或未列出 `--agent`，请用 `help RESOURCE COMMAND --json` 查可用选项。

面向 Agent，JSON 帮助保留原有字段并提供以下结构化信息，无需解析终端文本：

| 字段 | 用途 |
| --- | --- |
| `help_version`、`cli_version`、`protocol_version` | 帮助格式、CLI 发布版及控制协议版本 |
| `command_args`、`groups`、`command_details` | 叶命令参数；总览返回 `groups` 与全部命令名 `commands`，资源组返回组内 `command_details` |
| `output_contract`、`overview_help_args` | 总览 `help --json` 返回完整输出契约 `output_contract`；资源组与叶命令通过 `overview_help_args` 指向总览，避免重复输出 |
| `requires_app`、`mutates_workspace`、`supports_dry_run` | 是否需要主程序、默认是否改变状态、是否支持只预览；资源组前两项为 null，应继续查询叶命令 |
| `default_effect` | `read`、`preview`、`apply`、`preview_then_apply`、`install_skill` 或 `group` |
| `command_metadata` | 总览按点分命令名提供分类及影响范围，例如 `data.command_metadata["backup.restore"]` |
| `category`、`effect_scope` | 资源组有分类，具体命令同时标明常规执行的影响范围 |
| `fields`、`required_fields` | 字段名、参数别名、取值 schema、必填项与是否只能通过 JSON 输入；创建命令的 `ref` 默认由 CLI 填充 |
| `example_args` | 可直接传给可执行文件的参数数组；与 `examples` 文本对应，仍需替换示例 ID 和路径 |
| `example_details` | 每个示例的 `purpose`、`args` 和可选 `stdin_json`。将后者序列化为无 BOM 的 UTF-8 JSON，再写入并关闭标准输入 |
| `output_fields`、`agent_workflow` | 重要响应字段的 JSON Pointer，以及总览中的发现、预览和验证入口 |
| `schema_args` | 获取完整协议的参数；`operation_schema` 与字段中的引用按该协议解析 |

`category` 将命令分成 `desktop`（桌面、面板、标签和映射文件夹）、`extension`（搜索、设置、字体、备份与开机启动）、`protocol`（发现、快照、计划和回执）及 `offline`（本地工具）。`help --json` 列出当前 CLI 的全部命令。在线任务应以 `capabilities --json` 返回的 `commands` 和 `plan_operations` 为准。新版主程序还会返回仅包含在线操作的 `command_metadata`。旧版缺少该字段时继续使用原有列表。

`effect_scope` 描述未加 `--agent` 或 `--dry-run` 时可能影响的对象。只读查询为 `read`，计划预览为 `preview`，`plan.apply` 为 `plan`，具体影响取决于计划中的每个操作。`desktop` 涉及桌面布局或成员，`runtime` 涉及临时导航和搜索，`settings`、`startup`、`backup`、`restore` 分别涉及应用设置、开机启动、写入备份和还原配置。`skill_install` 只写入指定的 Agent 技能目录，即使 `mutates_workspace` 为假也可能写文件。

分类只用于发现和说明。现有控制开关、执行权限及预览提交规则保持不变。修改后仍需核对回执和最终状态。

帮助只接受命令主题和可选的输出参数，不能同时传入 `--input` 或修改参数。无参数、`--help` 和 `-h` 均显示总览。单独输入资源组相当于使用 `help` 查看该组。参数错误保留 `INVALID_REQUEST` 和原退出码。

## 输出与后续操作

交互终端默认把常用查询显示为表格或摘要。可用 `--text` 强制使用同一视图。未指定输出参数时，在线命令重定向成功结果仍得到格式化的 `data`，可供旧脚本使用。`--json` 输出单行完整响应信封。退出码规则不变。`schema` 始终直接输出原始 JSON Schema。

Agent 可直接使用 `--agent`，在 stdout 读取一份 JSON。离线入口 `help --agent` 返回命令索引和调用流程，`help RESOURCE COMMAND --agent` 提供字段、示例参数数组和必要的标准输入模板。完整约定在 `help --json` 的 `output_contract` 中。脚本应忽略未知字段，避免解析终端提示。

- `capabilities`、`pane list`、`item list` 和 `workspace get` 成功后可返回 `data.cli.view: "summary"`。保留原始上下文、ID、面板名称、类型、锁定状态及图标归属，省略重复的命令说明、路径和坐标等细节。`data.cli.full_args` 是不含可执行文件的完整查询参数数组，保留筛选、超时、协议和工作区断言。它会重新读取实时状态，使用结果前核对上下文。
- 快捷修改与 `skill install` 自动预演，`plan apply --agent` 在本地被拒绝。预览差异、回执、失败和恢复信息不会精简。提交时原样使用审核通过的 `review_then_apply` 参数数组，其中已包含 `--json`。
- `skill show --agent` 默认只读入口，`--file` 可选单个文件。导出完整技能包用 `skill show --json`。

`data.cli.phase` 显示结果来自 `input`（本地输入检查）、`read`（读取）、`preflight`（快捷命令读取上下文）、`preview`（预览）、`apply`（提交尝试）还是 `receipt`（回执查询）。`preflight` 和 `preview` 失败时修改尚未提交。`apply` 超时需要按原 ID 查回执。`receipt` 的原始结果位于 `data.result`。

`data.cli.outcome` 汇总调用结果。通过 `data.cli.result_path` 可以定位原始信封（当前信封用空 JSON Pointer，回执通常用 `/data/result`）。问题会附上 `data.cli.issue.code` 和 `data.cli.issue.path`，后者指向原始错误或状态值。以部分生效的回执为例，外层命令可以返回退出码 0，`outcome` 为 `partial`，详情位于 `issue.path` 指向的展示错误。

| `outcome` | 判断 |
| --- | --- |
| `read` / `preview_ready` | 查询完成或已有可审阅的预览 |
| `pending` | 预览、回执或资源仍在等待，按 `next_step` 有限轮询 |
| `applied` / `unchanged` | 已处理效果或无变化，核对目标资源。搜索、文件夹刷新后的内容仍可能在加载 |
| `partial` / `rolled_back` | 已保存但效果失败，或操作失败并完成回滚。查看原始状态 |
| `failed` / `unavailable` / `superseded` | 失败、资源不可用，或效果已被后续变更覆盖 |
| `unknown` | 当前证据不足，先用原请求查回执或读取目标状态 |

需要后续操作时，CLI 在 `data.next_step` 提供指引（普通查询或已生效结果可能没有此字段）：

| `action` | 含义 |
| --- | --- |
| `wait_for_idle` | 按 `args` 只读轮询至 `until` 满足。重新核对目标，用新 `base` 和 `next_step.operations` 预览。若有 `next_step.apply_request_id`，以 `--apply-request-id` 传给新预览 |
| `review_then_apply` | 预览未执行；核对 diff 后，可使用 `args` 提交 |
| `query_receipt` | 提交结果不确定或仍等待生效；使用 `args` 查询原请求回执 |
| `retry_read` / `poll_resource` | 使用原筛选条件、目录和分页参数重复只读查询。搜索需核对预期查询代次 |
| `verify_state` | 查询目标并核对预期结果。缺少 `args` 时从已审阅的计划确定查询对象 |
| `wait_and_preview` / `retry_preview` | 预览仍在等待元数据或预览调用超时；使用 `args` 和 `stdin_json` 继续原预览 |
| `refresh_and_preview` | 工作区冲突时按 `args` 读取状态，核对目标后再预览 |
| `inspect_state` | 回执未知、展示失败或已被覆盖；先检查当前工作区，不能直接重复修改 |
| `resolve_target` / `inspect_lock` / `inspect_capabilities` | 重新读取资源 ID，检查面板锁定或所需功能及依赖 |
| `read_help` | 参数错误；按 `args` 读取结构化帮助 |
| `restart_folder_listing` | 文件夹快照已变化；按 `args` 从第一页重新读取 |
| `start_folder_listing` | 完整文件列表超过响应上限，按 `args` 改用分页查询 |
| `continue_folder_listing` | 按 `args` 读取同一快照的下一页 |
| `start_matching_app` / `check_access_and_cli_setting` | 需要启动匹配主程序，或检查访问权限和 CLI 开关 |
| `check_cli_and_app_versions` / `check_workspace` | 核对 CLI 与主程序的版本，或确认连接到预期工作区 |
| `inspect_error` | 检查原始错误码及具体条件后决定下一步 |

`args` 是不含可执行文件的参数数组，可直接传给进程调用接口，无需拼接 shell 字符串；在线指引保留数据目录、协议版本和超时设置。没有 `args` 时需要人工或环境处理。`automatic_retry:false` 表示不能仅根据这条指引自动重试原修改；允许执行只读的回执查询。预览的提交参数含新的固定请求 ID，若提交不确定，应保留整组参数，不能再次生成 ID 重复提交。

`ok:true` 和退出码 0 只表示请求成功；仍需检查 `commit_status`、`presentation_status`，系统操作还需检查 `operation_status`。`request get` 的原回执在 `data.result` 内。`next_step` 只是 CLI 的辅助指引，不覆盖原始状态；已有 `data.recovery` 的精确查询与重试参数保持不变。

`request get` 本身失败时，错误码和退出码描述查询失败的原因。原提交结果仍为 `unknown`。保留原提交 ID，核对实际效果，避免重新提交。设置保存成功且 `data.cli_enabled` 为 `false` 时，请在应用设置中核验。旧版可能缺少该字段，需结合已审核的计划和提交状态判断。恢复备份前也应检查 `data.diff.restored_cli_enabled`，为 `false` 时恢复成功会关闭 CLI，可能无法读取最终回执。若恢复结果为 `commit_status:committed` 且 `operation_status:failed`，配置已替换，后续清理失败。保留 `rollback_path` 并核验设置和工作区，避免重复恢复。

`--data-dir <现有目录>` 只核对主程序的数据目录，不切换或创建工作区。`--timeout-ms` 范围 1–60000，默认 10000；服务端查询等待 UI 最多 5 秒，每个请求的 I/O 期限为 10 秒。每条连接最多处理 8 次请求，等待下一帧头的上限为 1 秒。服务端一次只处理一条连接，繁忙时客户端在自己的超时期限内等待。

## 响应与范围

在线命令的 `--json` 响应包含 `protocol_version/request_id/ok/context/data/error`。`schema --json` 直接输出协议定义。退出码：0 成功，2 输入错误，3 应用未运行，4 目标不存在，5 版本冲突/锁定/过期计划/重复请求冲突/数据目录不匹配，6 响应过大/忙碌/桌面组件不可用，7 保存失败，8 超时或结果未知，9 权限拒绝，10 协议不兼容，1 其他错误。

`workspace get` 返回当前应用的面板、桌面项目、标签组快照，不强制重新扫描磁盘。面板明确区分 `manual_collapsed` 与 `effective_collapsed`；没有对应窗口时后者为 null。项目 ID 是当前应用实例内的不透明 token，不要解析或跨重启复用。项目清单不包含文件夹面板内文件或搜索结果。

当前支持计划式写入，`capabilities` 返回 `writes:true`、`plans:true`、`concurrency_tokens:true`。单项写入快捷命令已开放；发行包附带配套 Skill，`skill show --json` 可离线读取。

CLI 只连接本机当前用户会话中的应用。查询不会修改工作区；应用自己的自动备份等后台任务仍可能运行。

需要从源码构建时，参阅[开发构建指南](https://github.com/Yuch3nE/luciddesk/blob/main/docs/development/build.md)。

## 自动分类和一键整理

先运行 `pane list --json` 查找目标桌面面板，再从 `settings get --json` 取得 `data.values` 中的 `desktop.classification`。该值是一个 JSON 字符串，含全局的 `enabled` 和按优先级排列的 `rules`。编辑时保留未涉及的规则和顺序，并将目标面板 ID 写为数字。全局开关只控制新增图标的自动整理。

可通过 `help settings update --json` 读取 `data.classification_input_example`。将完整规则对象序列化为字符串，写入 UTF-8 JSON 文件的 `desktop.classification` 键。用 `settings update --input classification.json --dry-run --json` 预览，再检查 diff 和提交参数。具体匹配规则见 [自动分类](https://github.com/Yuch3nE/luciddesk/blob/main/docs/desktop-classification.md#规则与匹配机制)。

如果 `capabilities --json` 的 `commands` 包含 `organize.preview`，运行 `organize preview --json` 可按已保存的规则查看当前桌面快照的一键整理结果。`groups` 按目标面板列出图标及从 1 开始的规则编号，`skipped` 列出跳过项和机器可读的 `reason`。预览只读，无提交令牌，全局自动整理关闭时也可使用。要查看尚未保存的单条规则的匹配结果，可在“设置 → 自动分类”的规则编辑页点击 **预览**，详见[匹配预览](https://github.com/Yuch3nE/luciddesk/blob/main/docs/desktop-classification.md#匹配预览)。

## 面板显示

先查询 `capabilities --json`，确认 `pane_display` 支持对应字段。

```powershell
luciddesk-cli pane update --id 1 --list-view false --icon-only true --icon-size medium --dry-run --json
```

`--list-view true` 切换为列表；`false` 切换为图标。`--icon-only` 控制是否隐藏文件名，`--icon-size` 接受 `small`、`medium`、`large`。这些设置只影响指定普通面板或文件夹面板，包括未激活的标签。列表视图保留图标偏好，切回图标时生效；省略的字段保持不变。锁定只限制面板的位置、大小和名称，不影响图标显示及整理设置。修改名称须先解锁，或显式传入 `--locked false`。

`--dry-run` 仅预览。当 `data.next_step.action` 为 `review_then_apply` 时，核对差异后按返回的 `data.next_step.args` 提交。`settings get` 在 `workspace_values` 中返回 `panel_defaults.icon_only` 和 `panel_defaults.icon_size`。通过 `settings update --input FILE` 修改时，将字段名直接写在输入对象的顶层。修改会同步到仍跟随该项的面板。单独指定 `icon_size` 只固定图标大小。需要适配大小时，可在同一计划中先更新显示方式，再执行 `pane.fit` 或 `folder.fit`。

面板的 `view_inheritance` 分别记录 `mode`、`icon_size` 和 `arrangement` 是否跟随全局。文件夹显示列的跟随状态见 `folder get` 的 `preferences.inherit_columns`。显式指定与当前全局值相同的值也会固定该项，预览会显示跟随状态的变化。

Agent 可用 `--agent` 或 `--dry-run --json` 检查差异，再执行返回的 `next_step.args`；已有明确授权时无需重复询问用户。快捷命令内部会用轻量 `status` 获取新上下文，无需额外查询完整工作区来为它准备版本。目标不明确时仍应先查询；批量整理优先使用一次工作区快照和有序计划，完成后按目标资源验证，避免逐个图标反复查询和提交。

## 整理计划：查询 → 预览 → 应用

`pane.create` 继承“设置 → 面板布局”中的排列方式，并随全局设置更新。在计划中显式设置 `auto_compact` 或 `align_icons_to_grid` 会固定该面板的排列方式。

所有在线修改都通过 `plan preview` / `plan apply` 执行。离线 Skill 安装另有[预览和安装步骤](#cli-控制开关与-skill-安装)。计划包含协议版本、查询返回的完整 `context` 和有序操作列表。下表列出整理、文件夹和备份常用操作。完整字段以 `help RESOURCE COMMAND --json` 返回的协议为准。

| op | 参数 | 行为 |
| --- | --- | --- |
| `pane.create` | `ref`, `title` | 创建普通面板，继承外观，使用 GUI 默认尺寸及避让位置 |
| `pane.update` | `pane_id`，可选 `title`, `locked`, `auto_hide`, `collapsed`, `always_on_top`, `list_view`, `icon_only`, `icon_size`, `auto_compact`, `align_icons_to_grid` | 至少提供一个修改字段。共享窗口选项作用于标签组，显示和排列设置作用于指定面板 |
| `pane.remove` | `pane_id`，可选 `release_items` | 删除指定内容面板，非空时必须显式释放项目 |
| `pane.fit` / `pane.snap` | `pane_id`。适配需 `icon_columns`，吸附需 `target_pane_id` 和 `side`，可选 `align`、`icon_columns` | 按内容适配，或相对目标面板吸附 |
| `pane.arrange` | `monitor_id`、`columns`、`icon_columns` | 将多组面板向显示器工作区右上排列 |
| `pane.sort` | `pane_id`，可选 `sort_column`、`descending` | 按名称、修改时间、类型或大小进行一次排序 |
| `item.release` | `item_ids` | 将项目归还桌面，不移动或删除真实文件 |
| `item.assign` | `item_ids`，以及二选一的 `pane_id` / `pane_ref` | 收纳项目；保留目标现有顺序，新项目按输入追加 |
| `item.reorder` | `pane_id`、`item_ids` | 提供该面板全部项目 ID 的完整顺序，空面板允许空列表 |
| `item.position` | `pane_id`、`item_id`，提供 `column`/`row` 或 `x`/`y` | 在关闭自动排列的面板内定位项目 |
| `folder.update` | `pane_id`，可选 `path`、`list_view`、`sort_column`、`descending`、`column_widths`、`visible_columns` | 更新文件夹映射、视图或排序偏好 |
| `folder.fit` / `folder.refresh` | `pane_id`。适配可选 `icon_columns`、`max_rows` | 适配已加载内容，或重新扫描当前目录 |
| `backup.create` / `backup.export` / `backup.restore` | 导出、恢复需 `path`，导出还可选 `source` | 各自单独预览与提交。用只读的 `backup list --json` 查看现有备份 |

`pane_ref` 引用同一计划中此前创建的面板。ID 均为字符串；项目 ID 必须取自当前实例的查询结果。锁定源/目标面板仍允许图标分配、释放和排序；修改分组位置、大小或名称前，使用 `pane.update` 显式设置 `locked:false`。不移动或删除真实文件。标题最多 256 个字符，计划包含 1～256 个操作，每个项目列表最多 10000 项，输入及 IPC 消息上限 4 MiB。

PowerShell 7 交互示例用于创建空面板。普通版从安装目录运行。MSIX 版将 `$cli` 设为已注册的执行别名，默认是 `luciddesk-cli.exe`。Agent 自动调用时，请使用配套技能中 `references/cli-launch.md` 的无窗口启动方式。

```powershell
$cli = '.\luciddesk-cli.exe'
$snapshot = & $cli workspace get --json | ConvertFrom-Json
if (-not $snapshot.ok) { throw '查询失败' }
$plan = @{
    protocol_version = 1
    base = $snapshot.context
    operations = @(@{ op = 'pane.create'; ref = 'documents'; title = '文档' })
}
$path = Join-Path $PWD 'plan.json'
[IO.File]::WriteAllText($path, ($plan | ConvertTo-Json -Depth 20), [Text.UTF8Encoding]::new($false))
$preview = & $cli plan preview --input $path --json | ConvertFrom-Json
if (-not $preview.ok) { throw ($preview.error | ConvertTo-Json) }
$preview.data.diff | ConvertTo-Json -Depth 20
$requestId = [guid]::NewGuid().ToString()
& $cli plan apply --token $preview.data.plan_token --request-id $requestId --json
& $cli request get --id $requestId --json
```

添加收纳操作时使用：

```json
{"op":"item.assign","pane_ref":"documents","item_ids":["从 workspace get 获取的项目 ID"]}
```

`--input -` 从标准输入读取 UTF-8 JSON；文件也必须为 UTF-8（不带 BOM）。未知字段和无效组合会被拒绝。

工作区预览不保存数据库。预览返回标题、归属和排序的前后快照、临时面板引用和有效期为 300 秒的 token。最多保留 64 个计划，超过后淘汰最早的计划。预览中的新面板 ID 仅供审阅。备份预览另有临时副本容量限制。

请原样传递完整的 `context`，各版本字段独立变化。工作区、备份和运行时操作会核对实例、工作区、清单和显示器状态。`settings.update` 与 `startup.set` 只核对实例和工作区状态版本，单独的文件夹刷新、搜索完成或显示器变化不会使这两类预览失效。遇到 `CONFLICT` 时重新查询和预览。下一次计划前重新读取当前上下文。

工作区回执的 `operation_count` 表示原计划的操作数。批量计划即使只创建了一个面板，也会提示用 `workspace get` 核验面板、标签和图标归属。验证文件夹偏好等专属字段时还需查询相应资源。

主程序在 UI 线程校验全部操作，以一次存储事务提交候选工作区，成功后替换内存状态并刷新界面。没有变化则不调用保存；失败预览和读取请求均不写库。收纳、释放等桌面项目操作要求桌面组件已连接。`commit_status:committed` 表示保存成功。计划需要同步 Explorer 时，`presentation_status:pending` 表示仍在等待桌面确认。仅执行 `pane.sort` 的计划无需连接 Explorer，面板刷新成功后返回 `presentation_status:applied`。呈现失败时可查看 `presentation_error`，已提交的变更无需再次提交。

## 超时和重试

`--request-id` 接受 1 到 128 个 Unicode 字符。快捷修改命令为状态查询和预览分别分配 ID，用户指定的 ID 留给最终提交。使用 `--dry-run` 时不会提交，审核通过后可直接使用 `data.next_step.args` 中的命令，里面保留了这个 ID。直接运行 `plan preview` 时，`--request-id` 属于预览请求，后续提交使用独立 ID。快捷命令经 `wait_and_preview` 或 `retry_preview` 继续时，保留参数数组中的 `--apply-request-id`。它只为后续提交预留 ID，不会触发提交，也不会改变 IPC 请求。

`error.retryable` 仅提示错误可能是临时的。根据 `data.next_step.action` 决定如何恢复。查询或预览超时可以按提示重试，提交超时要先用原 ID 查询回执。重新执行快捷命令会生成新的预览令牌，无法代替原提交的重试。

客户端在首次写入前再次检查超时。若错误响应中有 `data.dispatch_started:false`，本次调用尚未发出请求。这个标记不说明相同请求 ID 的历史提交结果。原提交重试遇到访问、应用连接、协议版本或数据目录不匹配时，`data.cli.outcome` 为 `unknown`。先核对原回执或在应用中确认实际状态。系统调度可能使实际返回时间超过设定值。

输入文件和编码后的完整请求各有 4 MiB 上限。文件接近上限时，加入请求 ID、目录和协议字段后仍可能超限。此时 CLI 在连接前返回 `INVALID_REQUEST`，应缩小输入后重新预览。预览响应按包含连接复用标记的完整帧检查大小，超限时返回 `RESULT_TOO_LARGE`，不保留该预览。

直接 `plan apply` 和快捷修改命令均返回 `data.recovery`，包括原 token、request ID、数据目录、协议版本，以及 `query_args` / `retry_args` 参数数组。省略 `--request-id` 时，自动生成的 ID 也会保留。非 JSON 错误输出会打印同一份恢复信息。先查询回执；需要重试时，将完整参数数组传给程序，不拼接成 shell 命令字符串，也不要遗漏原来的 `--data-dir`。

```powershell
$lookupArgs = [string[]]$result.data.recovery.query_args
& $cli @lookupArgs
# 确定需要原请求重试时：
$retryArgs = [string[]]$result.data.recovery.retry_args
& $cli @retryArgs
```

需要值的参数若遇到 `--...` 或 `-h` 会报告缺值，避免将 `--dry-run` 等选项当成标题。字面标题、搜索词等若采用这种形式，请通过 JSON `--input` 提供；负数不会被判为缺值，但 `pane.geometry` 等坐标参数要求非负、负数会在参数校验阶段被拒绝；stdin 标记 `-` 可正常作为 `--input` 的值。

应用时建议显式提供唯一 `--request-id` 并保留 token。相同请求 ID 和相同内容重试，返回原结果，不重复写入；同 ID 不同内容返回 `REQUEST_ID_REUSED`。同一 token 使用另一请求 ID 再应用返回 `PLAN_ALREADY_APPLIED`。

完成结果只在当前主程序内存保留最多 10 分钟，回执总量最多 1024 条；未完成异步回执不会被淘汰，全部槽位占用时新提交在写入前返回 BUSY；不为请求回执增加数据库 I/O。超时先 `request get --id ...`，或在保留期限内使用完全相同的应用请求重试。`RESULT_UNKNOWN` 不代表未执行：主程序重启或结果被淘汰后，应检查工作区再决定下一步，不自动生成新 ID 重做。

## 设置查询

`luciddesk-cli settings get --json` 返回 `scope: "application_config"` 与 `values`。
`values` 使用稳定的命名字段（如 `diagnostics.level`、`search.enabled`、`panel_defaults.grid_scale`），保留字符串、布尔和数值类型。返回应用已加载的有效配置，包含缺省值；不读取外部尚未重新加载的编辑，不写入文件。
`values` 为 TOML 全局设置；`workspace_values` 为数据库设置，两组均支持 `settings.update`，同一计划不能混合两组字段。开机启动通过独立的 `startup.get` / `startup.set` 控制。

GPU 加速开关开启时写入 `graphics.mode = "auto"`（默认），关闭时写入 `software`。CLI 也支持 `hardware`，此时开关显示为开启，独立监控窗口也优先使用硬件。`graphics.adapter` 默认为 `auto`，关闭加速会保留已指定的显卡标识。

可先在“设置 → 通用 → 图形”中选择渲染 GPU，再通过 `settings get` 读取设备标识。要恢复自动选择，提交 `{"op":"settings.update","values":{"graphics.mode":"auto","graphics.adapter":"auto"}}`。

## 设置修改

操作格式：`{"op":"settings.update","values":{"diagnostics.level":"debug","panel_defaults.grid_scale":125}}`。
一个计划必须只包含这一个设置操作；多个字段放入同一个 `values`，不能混合面板/项目操作。设置保存使用 TOML 原子替换，工作区保存使用 SQLite 事务，两者不构成跨文件事务。预览会校验全部字段、类型和值，并返回修改前后的有效配置。同值提交不写配置文件。

沿用 `plan preview`、`plan apply`、`request get` 与相同 request ID 重试规则。设置回执 `scope` 为 `settings`。`commit_status:committed` 只确认保存；检查 `presentation_status:applied` 才能确认此次生效处理完成。若为 `failed`，读取 `presentation_error`，配置仍已保存，不应重新执行原提交；修复依赖后可使用新上下文提交同值设置重新尝试生效。快捷键冲突、缺少 Everything 或预览提供程序都会明确报告。界面重绘使用正常消息循环。

`settings get` 的 `runtime` 同时返回当前日志级别、图标缩放、圆角、搜索窗口可见性、预览实际启用状态与快捷键状态。窗口外观更新保留桌面面板和文件夹面板实例及临时收起状态；改变图标缩放会重置网格滚动，和 GUI 操作一致。

## 显示器与面板几何

`monitor list --json` 返回显示器 ID、DPI、物理工作区和工作区 DIP 尺寸。`pane get` 返回持久布局 `geometry`，以及实际窗口像素边界 `window_bounds_px`（无窗口时为 null，标签成员返回共享活动窗口）。临时收起后的实际高度与保存的展开高度不同。

计划操作 `{"op":"pane.geometry","pane_id":"1","monitor_id":"查询返回的ID","x":40,"y":50,"width":480,"height":320}` 使用指定显示器**工作区相对 DIP**。完整矩形必须位于工作区内，最小尺寸与手动调整面板一致，由视图、图标文字和标签组决定（搜索面板仍为 260 × 160 DIP）；拒绝无效显示器、锁定面板及越界矩形。可与普通面板/项目操作组成同一计划。标签组共享窗口，所以几何作用于全部成员；普通、文件夹及搜索面板均支持，搜索保存展开尺寸，实际窗口高度由搜索内容管理。

预览 `diff.geometry` 显示像素取整后的有效几何。提交保存工作区与当前显示器布局到同一个 SQLite 事务；不改变其他显示器拓扑的记录。查询得到的上下文包含拓扑版本，显示器变化会使旧计划冲突。提交后检查 `pane get` 中的布局及实际窗口边界；原生移动失败会返回 `presentation_status:failed`，保存状态仍保留。

## 标签组

普通桌面面板支持以下计划操作，可与面板/项目操作批量提交：

| 操作 | 参数 | 语义 |
| --- | --- | --- |
| `tab.merge` | `pane_id`, `into_pane_id` | 将整个源标签组追加到目标组，沿用目标活动标签、窗口位置、大小和共享选项 |
| `tab.select` | `pane_id` | 激活该标签；锁定面板仍允许切换内容 |
| `tab.reorder` | `pane_id`, `pane_ids` | 指定组内完整顺序，必须每个成员恰好一次 |
| `tab.detach` | `pane_id` | 拆分为独立窗口，保留内容及展开位置，可随后用 `pane.geometry` 移动 |

合并前须解锁源组，目标组可以锁定。锁定组仍可切换和排序，分离标签前须解锁。文件夹和搜索面板不支持标签，与 GUI 一致。

同一计划先执行 `tab.merge` 再执行 `tab.select` 时，新激活的标签沿用目标窗口的位置和展开尺寸。用 `workspace get` 的 `tabs` 验证成员、顺序与活动标签，用 `pane get` 的 `geometry` 和 `window_bounds_px` 核对保存布局与实际窗口。界面处理结果写入幂等回执，`applied` 表示更新已成功处理。

## 文件夹面板

- `folder.create`：`ref`、`title`、绝对目录 `path`。目录必须存在；继承 GUI 的文件夹视图默认值。预览不启动文件夹工作线程，也不写默认设置。
- `folder.update` 接受 `pane_id`，以及至少一个 `path`、`list_view`、`sort_column`、`descending`、`column_widths`、`visible_columns`。排序列和可见列使用 `name`、`type`、`modified`、`size`，名称列必须可见。`column_widths` 按界面顺序 `[name, type, modified, size]` 提供四个正比例，总和为 1。`folder.get` 的 `column_order` 与这个顺序一致。省略的字段保持原值，`null` 无效。v0.28.9 返回的 `column_order` 将中间两列标反，列宽当时已按界面顺序保存。
- `folder get --id ID --json`：返回根目录、当前浏览路径、保存偏好、窗口实际视图偏好、加载状态及当前文件快照。`loading:true` 表示异步加载尚未完成，文件列表可能仍是上一批结果。查询不强制扫描，也不写入数据库。

如果 `capabilities --json` 返回 `folder_pagination`，大目录可用 `folder get --id ID --limit 100 --json` 分页读取。`data.page` 包含 `offset`、`limit`、`total` 和 `next_cursor`。把 `next_cursor` 原样传给同一面板的 `folder get --id ID --cursor CURSOR --json`，直到它为 `null`。`--limit` 取 1–500，是每页条目上限，长路径可能使一页返回更少条目。不传分页参数时沿用原有全量响应。

分页只读取已经加载的快照和文件类型。先检查 `available`、`loading` 和 `error`，加载或不可用时返回空页。文件类型尚未加载时 `kind` 可以为空字符串；分页响应中的 `content_layout.required_height_dip` 为 `null`，需要测量时可用 `pane get`。快照修订变化（例如重扫、排序或类型更新）或应用重启后，旧游标会返回 `CONFLICT`，从第一页重新读取即可。

以上写操作可以与普通面板操作组成同一计划，工作区、排序和列设置在同一个 SQLite 事务保存。文件夹面板的标题和窗口选项使用 `pane.update`，位置大小使用 `pane.geometry`，移除映射使用 `pane.remove`；移除只关闭面板，不删除目录内文件。桌面 `item.assign/release/reorder` 不适用于文件夹内容。

## 临时导航与搜索

以下操作各自作为单独计划，仍经过 preview/apply 和幂等回执，但返回 `scope:runtime`、`commit_status:not_persisted`，不会保存路径、搜索词或结果：

| 操作 | 参数 | 行为 |
| --- | --- | --- |
| `folder.navigate` | `pane_id`, 绝对目录 `path` | 浏览目录，保留映射根目录 |
| `folder.back` | `pane_id` | 返回上一目录，没有历史时不操作 |
| `folder.home` | `pane_id` | 回到映射根目录并清空导航历史 |
| `search.query` | `pane_id`, `query` | 设置输入；空字符串清空结果，同值不重发查询 |
| `search.refresh` | `pane_id` | 刷新当前查询并推进查询代次，一次重新加载至多 400 条。其余结果可通过 `search.more` 继续加载 |
| `search.more` | `pane_id` | 加载下一页；忙碌时报告失败，没有更多时不操作 |

#### 分页读取搜索结果

确认 `capabilities --json` 返回 `search_pagination` 后，将下面的 `ID` 换成 `pane list --json` 返回的搜索面板 ID。

```powershell
.\luciddesk-cli.exe search get --id ID --limit 0 --json
.\luciddesk-cli.exe search get --id ID --limit 100 --json
.\luciddesk-cli.exe search get --id ID --cursor CURSOR --json
```

1. 用 `--limit 0` 检查状态。此时 `entries` 为 `null`。等目标查询的 `busy` 和 `replacing` 都为 `false`、`failed` 为 `false` 后再读第一页。
2. `--limit` 可选 1 到 500。响应还有字节上限，即使返回条数少于请求值，也要以 `data.page.next_cursor` 为准。仅在它非空时执行第三条命令，将 `CURSOR` 换成原值。若返回 `CONFLICT`，丢弃已读分页并重新开始。
3. `page.total` 只统计面板已加载的结果。游标读完后若 `has_more` 仍为 `true`，可用 `search.more` 让面板继续从 Everything 加载，完成后重新获取快照。

若 Windows 路径含无法表示为 Unicode 的字符，条目的 `path` 为 `null`，`path_utf16` 保留原始 UTF-16 码元。

`search get --id ID --json` 返回 `query`、`generation`、`busy`、`failed`、`replacing`、`total`、`loaded_count`、`has_more` 和已加载 `entries`。执行成功只说明输入/分页请求已经处理，不能据此认定异步查询完成。以返回的代次查询，等待 `busy:false`，再检查 `failed`；加载替换期间旧结果仍可能存在。Everything 必须可用，关闭的搜索面板需先通过设置启用。查询最长 32767 UTF-16 单元，不接受 NUL。

应用的并发上下文包含当前文件夹导航历史与搜索代次/加载状态；GUI 操作、后台目录扫描或搜索完成都可能在读取上下文后使预览或应用返回明确的 `CONFLICT`。此时重新查询并检查新预览；快捷命令不会自动重试冲突。提交超时或 `RESULT_UNKNOWN` 则应先核对原请求与实际状态，不能当作冲突直接重新提交。重试必须沿用原 request ID，避免返回/刷新/分页重复执行。`runtime_result` 是操作处理后的即时状态，最新结果仍通过查询取得。

文件夹刷新和导航的 `runtime_result` 返回目录路径、加载状态和内容修订号等元数据。要读取文件列表，可用 `folder get --id ID --limit 100 --json` 分页查询。


### 数据库设置

`workspace_values` 提供下列字段，使用 `settings.update.values` 提交。多个数据库字段在单个 SQLite 事务内保存；预览和同值更新不写入。禁止混合 TOML 字段，以免跨文件保存仅部分成功。

| 字段 | 类型与取值 |
| --- | --- |
| `panel_defaults.icon_only` | 布尔，面板默认是否仅显示图标 |
| `panel_defaults.icon_size` | `small`、`medium` 或 `large`，面板默认图标大小 |
| `font.family` | 字符串；空字符串跟随语言默认字体，否则须为支持当前语言的已安装字体 |
| `interface.title_emoji_color` | 布尔，标题彩色表情 |
| `interface.shortcut_arrows` | 布尔，在快捷方式图标左下角显示箭头，默认关闭 |
| `interface.compact_menu` | 布尔，紧凑菜单 |
| `interface.menu_appearance` | 右键菜单外观，`standard`（默认）或 `immersive`（沉浸式）。旧值 `follow` 按 `standard` 处理。 |
| `interface.menu_follows_strength` | 兼容旧脚本。读取时仅沉浸式返回 `true`。单独写入旧布尔值均切回标准外观。要开启沉浸式，请写入 `interface.menu_appearance=immersive`。 |
| `interface.header_divider` | 布尔，标题分隔线 |
| `interface.tab_left_aligned` | 布尔，全局标签栏左对齐，默认 `false`（铺满）。仅影响对齐方式跟随全局的面板 |
| `interface.tab_style` | `tab` / `button`，全局标签样式，默认 `tab`（Fluent 标签栏），`button` 为按钮式标签。仅影响标签样式跟随全局的面板 |
| `interface.tab_underline_accent` | 布尔，默认 `false`，下划线随标题文字取色。设为 `true` 后所有使用 `tab` 样式的面板都使用主题色下划线 |
| `interface.panel_shadow` | 布尔，系统渲染（圆角与阴影），默认关闭 |
| `interface.system_corners` | `square` / `round` / `small`，系统圆角样式，默认 `round` |
| `interface.snap_gap` | 整数，吸附后的间距 0–64 个物理像素，默认 5，0 表示无间隙 |
| `folder_defaults.list_view` | 布尔，文件夹面板的默认列表视图 |
| `folder_defaults.show_modified`、`folder_defaults.show_type`、`folder_defaults.show_size` | 独立布尔字段，名称列始终显示 |
| `folder_defaults.entry_mode` | `inline` 或 `explorer` |
| `backup.enabled` | 布尔 |
| `backup.interval_minutes` | 5、15、30、60 |
| `backup.keep` | 10、20、50 |

文件夹视图和显示列分别跟随全局默认值。`folder.update` 单独设置 `list_view` 或 `visible_columns` 会固定对应项，调整列宽或排序会保留显示列的跟随状态。字体和界面开关刷新现有窗口，`runtime.font_family` 及界面运行时字段可用于核对。备份策略由现有调度读取，修改策略不代表已经生成备份。


### 字体候选查询

`luciddesk-cli font list --json` 按需在后台枚举支持当前语言的字体。首次返回可能为 `busy:true`，此时不要使用空候选判断没有可用字体；适度轮询并设置超时，直到 `busy:false`，检查 `error` 后读取 `families`。返回 `default_family`、`effective_family`、语言样本文本 `sample` 和查询代次 `generation`。

结果缓存 60 秒，在后续查询发现缓存过期或语言样本改变时重新加载，旧任务会被取消；没有周期性扫描，不保存结果。系统中新安装的字体最长在缓存到期后的下一次查询可见。选择候选后用 `settings.update` 设置 `font.family`，仍须检查保存/生效回执：字体可能在查询之后被卸载。空字符串恢复随语言变化的默认字体。


### 开机启动

`startup get --json` 异步查询 Windows/MSIX 的开机启动状态，等待 `busy:false` 并检查 `error`。结果按需缓存 5 秒。`status` 是稳定值：`off`、`enabled`、`disabled_by_windows`、`unknown`、`other_location`、`disabled_by_user`、`disabled_by_policy`、`enabled_by_policy`。同时返回 `registered`、`effective_enabled` 和 `editable`，不要把已注册误认为系统允许启动。

设置页与 CLI 共享忙碌状态和查询结果，缓存从后台查询完成时开始计时。设置页操作期间也会返回 `busy:true` 和 `editable:false`，此时可能没有 CLI 的 `operation_id`。请继续有界轮询 `startup get`，等操作结束后再使用返回值。

后台任务意外中断后，旧的可编辑状态立即失效。写入中断时，原请求保留 `commit_status:unknown`，后台只重新查询系统状态，不会自动重复写入。复查结果通过 `startup get` 获取。

查询也会返回 `warning`，用于提示自定义启动命令、跨版本冲突或 Windows 启用状态无法确认。普通版的路径已确认、启用状态未知时，返回 `registered:true`、`status:unknown` 和 `editable:false`。状态为 `disabled_by_windows` 时，`registered:true` 和 `effective_enabled:false` 表示启动项仍在，但 Windows 已禁用它。此时 `editable:true` 允许移除注册，重新启用需在 Windows 启动应用中操作。

修改示例：`{"op":"startup.set","enabled":true,"expected_status":"off"}`。必须作为唯一操作预览和提交，并使用刚查询到的 `status`；只允许 off/enabled/disabled_by_windows，系统限制和其他安装位置不能通过此接口绕过。写入前再次核对 OS 状态并串行化 GUI/CLI 操作，同值跳过写入。不读写工作区配置。

应用返回 `scope:system`、`operation_id`（原 request ID）及 `operation_status:pending`，这仅表示后台任务受理。使用 `request get --id ORIGINAL_ID` 有界轮询其 `data.result.data`，直到 completed/failed，再检查 `commit_status`（committed/unchanged/not_committed/unknown）、`startup_status` 和 `error`。Windows 拒绝期望状态时会报告 failed；unknown 表示无法确认最终保存结果，先重新查询系统状态再决定下一步。相同请求重试返回当前回执，不重复执行；异步回执允许从 pending 推进到最终状态。回执仍受进程寿命及 10 分钟保留期约束。主程序退出后应查询实际系统状态，不自动重新提交。


## 单项命令

单项修改命令默认在内存中获取当前上下文、预览，然后只提交一次；加 `--agent` 或 `--dry-run` 只预览并返回令牌和差异。不会自动重试冲突或重新规划。预览后可使用原有 `plan apply` 提交。复杂、多操作整理继续使用显式计划。

| 命令 | 常用参数 |
| --- | --- |
| `pane create` | `--title TEXT`，结果 ID 在 `data.refs.created` |
| `pane update` | `--id ID`，任选 `--title TEXT`、`--locked true/false`、`--auto-hide true/false`、`--collapsed true/false`、`--always-on-top true/false`、`--list-view true/false`、`--icon-only true/false`、`--icon-size SIZE`、`--auto-compact true/false`、`--align-icons-to-grid true/false` |
| `pane remove` | `--id ID`，非空面板需要 `--release-items` |
| `pane geometry` | `--id ID --monitor ID --x N --y N --width N --height N` |
| `pane fit` | `--id ID --icon-columns N` |
| `pane snap` | `--id ID --target ID --side SIDE`，可加 `--align`、`--icon-columns` |
| `pane arrange` | `--input FILE` 提供 `monitor_id`、`columns`、`icon_columns` |
| `pane sort` | `--id ID`，可加 `--sort-column COLUMN`、`--descending true/false` |
| `folder create` | `--title TEXT --path ABSOLUTE_PATH` |
| `folder update` | `--id ID`，可加 `--path PATH`、`--list-view true/false`、`--sort-column COLUMN`、`--descending true/false`。列宽和可见列用 `--input FILE` |
| `folder fit` | `--id ID`，可加 `--max-rows N`。图标视图也可加 `--icon-columns N` |
| `folder refresh` | `--id ID` |
| `folder navigate` | `--id ID --path ABSOLUTE_PATH` |
| `folder back/home` | `--id ID` |
| `search query` | `--id ID --query TEXT` |
| `search refresh/more` | `--id ID` |
| `tab merge` | `--id ID --into ID` |
| `tab select/detach` | `--id ID` |
| `tab reorder` | `--id ID --input FILE`，文件内容为 `{"pane_ids":["1","2"]}` |
| `item assign` | `--ids ID,ID --pane ID` |
| `item release` | `--ids ID,ID` |
| `item reorder` | `--pane ID --input FILE`，文件内容为完整 ID 数组 |
| `item position` | `--pane ID --item-id ITEM`，配合 `--column N --row N` 或 `--x N --y N` |
| `settings update` | `--input FILE`，文件内容直接为字段映射，例如 `{"diagnostics.level":"error"}` |
| `startup set` | `--enabled true/false --expected-status STATUS` |
| `backup create` | 无额外参数 |
| `backup export` | `--path ABSOLUTE_PATH`，可用 `--source ABSOLUTE_PATH` 导出现有备份 |
| `backup restore` | `--path ABSOLUTE_PATH` 指向待恢复的备份 |

所有单项命令支持 `--input FILE|-` 提供操作字段对象，不含 `op`（settings/reorder 的特殊形式见表）。命令行字段与输入对象中重复的字段、重复 JSON 键、未知字段均会拒绝。输入文件为 UTF-8、无 BOM、最大 4 MiB。ID 保持字符串，不使用标题替代。

Agent 用 `--agent` 预览单项修改。核对差异和授权范围后，若 `data.next_step.action` 为 `review_then_apply`，原样执行一次 `data.next_step.args`。旧版 CLI 可用 `--dry-run --json` 预览。开机启动和搜索等异步操作仍需核对最终状态。

单项命令在提交响应的 `data.recovery` 中提供原 `plan_token` 和 `request_id`；发生提交传输错误时该字段仍返回，因此此时错误信封的 data 不为 null。超时先查 `request get --id`，必要时使用原 token/request ID 调用 `plan apply`。不要通过重新运行单项命令来恢复超时：它会产生新预览；回执过期或应用重启后须核对实际状态。CLI 不写临时计划文件或回执日志。


## 获取配套 Skill

用 `skill install --dest PARENT --agent` 离线预览。可加 `--source DIRECTORY` 校验随包目录。旧版先用 `help skill install --json` 确认 `data.supports_dry_run:true`，再用 `--dry-run --json` 预览。核实目标、版本和操作后，按[安装步骤](#cli-控制开关与-skill-安装)执行。若 `ok:true`、`data.verified:true` 且 `data.cleanup_pending:true`，新版本已生效。检查 `data.work_directory` 和 `data.cleanup_error`，保留残留文件，勿重复安装。

`skill show --agent` 只返回入口 `SKILL.md`。用 `help skill show --agent` 查可读路径，按需执行 `skill show --file references/plans-and-recovery.md --agent` 读取 `data.content`。完整导出请用 `skill show --json`，其中 `data.files` 包含所有相对路径和 UTF-8 内容。手动安装时复制完整的 `skills/luciddesk-control/`，保留 `references/` 目录。


### 桌面呈现确认与重启恢复

桌面收纳和释放通过 Explorer 异步完成。`commit_status:committed` 只确认持久状态；`presentation_status:pending` 表示还在等待图标资源或 Explorer 确认。使用原请求 ID 查询 `request get`，直到 `applied`、`failed` 或 `superseded`，不要重复提交。`status.data.desktop_sync_status` 同时提供当前同步状态 applied/pending/deferred/disconnected。菜单打开可能推迟同步；查询本身不触发写入。

若提交后 GUI 或其他操作改变了目标归属，旧回执会标记 `superseded`；断连则标记 `failed`，数据库提交不会回滚。核对当前工作区后再决定后续操作。项目查询数组不承诺视觉顺序；面板内顺序按 `placement.row`、`placement.column` 排序核对。

程序退出时 CLI 返回 APP_NOT_RUNNING。重启后实例 ID 改变，旧计划 token 返回 PLAN_EXPIRED、旧请求回执返回 RESULT_UNKNOWN；持久化面板仍可查询。旧令牌失效不能证明之前的提交失败。CLI 会提示 `inspect_state`，应先核对实际结果，仍不确定时停止。

从源码进行实机验收时，请先退出已有 LucidDesk 实例，确认 Everything 正在运行且 IPC 可用，能搜到仓库的 `app/src` 文件。脚本在独立数据目录中启动 Debug 程序。`-LiveDesktopItems` 会在真实桌面创建、整理和清理唯一命名的测试文件，并通过 Explorer 检查可见性和位置。以下命令从仓库根目录运行。

```powershell
cargo build -p luciddesk -p luciddesk-cli -p luciddesk-explorer --locked --offline --target-dir target/cli-plan-build
cargo build -p luciddesk-shell --example desktop_snapshot --locked --offline --target-dir target/cli-plan-build
./tools/validation/test-cli-plan.ps1 -LiveDesktopItems -RestartRecovery
```

持续查询验证可使用 `tools/validation/test-cli-plan.ps1 -IdleSeconds 30`：先查询保存与备份忙碌状态，并等待整个数据目录连续 12 秒稳定（最多等待 60 秒），再采集基线、比较整个测试数据目录的文件哈希、大小及写入时间，并记录 GUI CPU/内存。保持默认 error 日志，不禁用自动备份。正常自动备份是预期写入，不应误归因于只读查询。准备阶段观察保存在数据目录外的 `.idle-settle.jsonl`；正式测量仍检查所有文件，包括备份文件。


脚本默认检查 `target/cli-plan-build/debug`，缺少主程序、CLI 或 `luciddesk_explorer.dll` 时会在启动前报错。使用其他输出目录时，请通过 `-BuildDirectory` 指定对应的 `debug` 目录。

### 内容适配与右侧吸附排列

`pane get/list` 返回 `content_layout`：支持范围、项目数、图标列数、单元格 DIP、内容所需高度与物理吸附间距。Agent 无需读取源码计算布局。

- `pane fit --id ID --icon-columns 6 --dry-run --json`：按完整图标行适配，尽量保留原位置，必要时向工作区内移动。标签组按各页所需的最大宽度和高度适配。从列表页发起时也会为其他图标页留足宽度。自由摆放时，`content_layout.content_rows` 计入图标之间的空行。
- `pane arrange --input FILE|- --dry-run --json`：输入 `{"monitor_id":"查询所得 ID","columns":[["1","2"],["3"]],"icon_columns":6}`。将示例中的 `"1"`、`"2"` 和 `"3"` 换成实际面板 ID。自动适配后靠右上排列；每列从上到下、列从左到右，保持 GUI 标准物理吸附间距。

两者支持常规 preview/apply、原子保存、版本冲突及回执。icon_columns 范围 1..64，面板列 1..16，总面板最多 256。支持普通桌面面板及已加载的文件夹面板；锁定或手动折叠需先处理，同一标签窗口不可重复选择。空间不足或排列会覆盖未选面板时拒绝，不会偷偷缩放图标、截断内容或覆盖其他窗口。排列不是永久绑定；后续拖动吸附由 panel_defaults.snap 设置控制。


### 相对面板吸附

```powershell
luciddesk-cli pane snap --id 7 --target 4 --side bottom --align start --dry-run --json
```

将 7 号面板放到 4 号面板下方并左对齐。side 支持 left/right/top/bottom；align 默认 start，也支持 center/end。左右吸附时对齐上/中/下，上下吸附时对齐左/中/右。间距沿用 GUI 的吸附间距设置（`interface.snap_gap`，默认 5 个物理像素），不接受单次 gap 参数。间距配置与吸附动作分离。

默认按当前可见窗口换算并保持源面板 DIP 尺寸，可加 --icon-columns N 在同一次事务内适配普通面板内容。目标面板不移动，可处于锁定状态；源面板须解锁，双方须实际展开（自动收起时也需先显示内容）。支持普通及文件夹面板，动态高度的搜索面板不能作为源或目标。同一标签窗口不可互相吸附，源标签组整体移动。超出目标显示器工作区或覆盖第三个面板会拒绝，不自动换边或截断。优先读取可见窗口的物理边界；批量计划中的后续吸附读取之前操作生成的位置。定位与手动拖动共用物理像素目标计算；预览后窗口边界或收起状态改变会返回 CONFLICT，需重新预览。吸附为一次位置调整，不创建联动移动关系。


### 文件夹内容适配与刷新

- `folder fit --id ID --icon-columns 4 --max-rows 5 --dry-run --json`：图标视图每行四个、最多五行可见；省略 max_rows 时适配完整内容。
- `folder fit --id ID --max-rows 8 --dry-run --json`：列表视图保持宽度，按表头及最多八行计算高度；列表视图不接受 icon_columns。
- `folder refresh --id ID --json`：请求重扫当前目录，属于单独的临时操作，不保存导航或偏好。查询 folder get 等待 available=true、loading=false、error=null，并核对 current_path。

文件夹 content_layout 暴露 ready、view、item_count、content_rows、required_height_dip 和当前路径。只使用已加载的快照，不在查询/预览阶段重新扫描目录。pane fit / pane arrange 也支持已加载的文件夹：图标视图使用列数，列表视图保留宽度。max_rows 是可见区域上限，所有文件仍可滚动访问。加载/错误/清单数量或导航变化使旧计划失效；新建或改映射后须等待目录加载再适配。超出工作区会拒绝，不自动隐藏条目。

### 普通面板图标排序

`pane sort --id ID --dry-run --json` 按显示名称自然升序预览，例如“文件2”在“文件10”之前；`--descending true` 为降序。对应操作为 `{"op":"pane.sort","pane_id":"1","descending":false}`（将 `"1"` 换成实际面板 ID），方向默认为升序。同名项使用稳定身份消除歧义。

取消勾选普通面板菜单中的“自动排列图标”即可进入手动网格排列模式，`pane get/list` 与 `content_layout` 返回 `fixed_icon_positions`（为 true 表示自动排列图标已关闭）。此时 item.assign 填空位、item.release 留空位，pane.fit/snap/arrange 保留坐标和空行，并将实际宽度至少保留到最右侧已占用列；请求的 icon_columns 可能因此被提高。主动 pane.sort 和 item.reorder 会重新紧凑排列，不能用它们作为无副作用的刷新。取消“对齐到网格”后为自由排列，`align_icons_to_grid=false`；图标查询的 `placement.position_dip` 返回相对面板内容区的坐标（若为空则按 column/row 推算）。CLI 适配尺寸会包含自由位置的实际内容范围，不移动图标；自由内容的宽度不再向上取整到整列，请求的 icon_columns 仍作为宽度下限。

排序只改变指定普通面板内部顺序，不改变文件、面板位置或其他标签页，也不启用持续自动排序。名称排序不扫描文件元数据；其他字段在预览期间由后台线程读取，提交沿用预览时确定的顺序。锁定面板仍可排序；文件夹使用 folder.update 排序。复用 preview/apply、冲突保护及回执，顺序与布局均已满足时不写数据库。任意自定义顺序继续使用 `item reorder --pane ID --input FILE`，文件为完整当前成员 ID 数组；查询后按 placement.row/column 核对顺序。

## CLI 控制开关与 Skill 安装

“设置 → 通用 → 自动化”提供“允许 CLI 与 Agent 控制”开关，默认开启，保存为 `config.toml` 的 `[cli].enabled`。关闭后立即拒绝所有在线查询、计划预览和提交，返回 `ACCESS_DENIED`（退出码 9）；管道保留以返回明确的禁用提示。已经提交的操作不会因此回滚。重新启用请使用设置界面；通过 `settings update` 关闭控制时，提交响应会标记 `data.cli_enabled:false`。请在设置界面核验，后续在线查询和回执查询均会被拒绝。离线 `help`、`schema`、`skill show`、`skill install` 不受影响。

复制安装提示词时，设置页先检查随包分发的 `skills/luciddesk-control/` 和内容清单，验证失败会显示具体路径。复制本身不会启动 CLI、安装技能或更改桌面。Agent 按自身环境确定已有的技能父目录。

```powershell
& $cli skill install --source $source --dest $skillsParent --agent
```

`$source` 指向随包分发的整个 `luciddesk-control` 目录。省略 `--source` 时使用 CLI 内嵌副本，指定时会先验证它与当前版本一致。`--dest` 是已有的父目录，最终路径为其下的 `luciddesk-control`。命令离线运行，无需开启应用控制。

预览应返回 `ok:true` 和 `data.dry_run:true`。核对目标、版本和 `data.action`。遇到 `unchanged` 即可结束。仅在已授权的 `install` 或 `upgrade` 操作中，将预览选项替换为 `--json` 执行安装，随后检查 `data.verified:true`。已有同名目录须有完整清单且无额外文件，安装器拒绝降级或覆盖定制。无清单的旧副本请先比较并另存，确认后再安装。

安装程序在父目录下的 `.luciddesk-control.install` 暂存并校验，切换失败会尝试恢复旧目录。若进程中断，请先确认没有其他安装任务，检查其中的 `previous` 和当前目标，保留已有文件再决定恢复，避免直接删除工作目录。仍可手动复制完整目录并按 `references/installation.md` 验证。应用升级或卸载不会改动外部 Agent 副本。安装后若未发现技能，请按 Agent 的方式重新加载。

普通面板查询还返回 `auto_compact`，表示是否开启“自动排列图标”（连续排列并消除空位）。

手动排列时，显式调整面板宽度允许小于图标内容宽度，图标位置保持不变；窗口通过横向滚动访问超出内容。`pane.fit` 仍按完整内容范围适配宽度；`pane.sort` 和 `item.reorder` 按当前可见列数重新排列，保持手动/自由模式。滚动位置不写入数据库。

### 排列模式与图标定位

`pane sort` 增加 `--sort-column name|modified|type|size`，默认仍为名称升序。所有字段都使用明确方向；日期最近优先请传 `--descending true`，重复调用不切换方向。元数据后台读取期间协议返回 `SORT_METADATA_PENDING`，CLI 在 `--timeout-ms` 范围内轮询同一预览。超时仍待处理时返回 `pending_preview` 和带 `stdin_json` 的下一步；此时没有提交，不应查询提交回执。文件属性缺失和同值比较使用与 GUI 相同的后备规则。

`pane update` 新增 `--auto-compact true|false` 和 `--align-icons-to-grid true|false`（仅普通面板）。开启自动排列同时开启网格对齐；关闭对齐同时关闭自动排列；重新开启对齐不强制紧凑。显式传入 `auto_compact=true` 与 `align_icons_to_grid=false` 会被拒绝。这两个字段只改变指定面板，标签组其他成员保持原模式。

```powershell
luciddesk-cli pane sort --id 1 --sort-column modified --descending true --dry-run --json
luciddesk-cli pane update --id 1 --auto-compact false --dry-run --json
luciddesk-cli item position --pane 1 --item-id ITEM_A --column 2 --row 3 --dry-run --json
luciddesk-cli pane update --id 1 --align-icons-to-grid false --dry-run --json
luciddesk-cli item position --pane 1 --item-id ITEM_A --x 180.5 --y 90 --dry-run --json
```

上述命令各自仅预览；先提交排列模式变更，再定位，或组合为同一计划。`item.position` 必须指定 `pane_id`、`item_id`，以及与当前模式一致的一组坐标：网格用 `column/row`（0..10000 的整数），自由排列用 `x/y`（内容区相对 DIP，0..1000000）。必须先关闭自动排列；图标须已属于该面板，跨面板先 `item.assign`。网格占用格返回错误，不隐式交换或挤动其他图标；自由排列允许重叠。网格交换可在同一计划中经一个空格中转。

读取 `capabilities.pane_sort_columns`、`pane_arrangement`、`item_position` 确认运行中应用支持扩展；协议版本保持 1，旧请求语义不变。预览、冲突保护、幂等回执及无变化不写库沿用统一计划逻辑。


## 配置备份、导出与恢复

- `backup list --json`：列出备份目录、记录和忙碌状态。
- `backup create --dry-run --json`：预览创建手动备份，保存到应用备份目录。
- `backup export --path C:\Backups\export.db --dry-run --json`：导出当前设置与布局；可用 `--source` 指定已有备份。
- `backup restore --path C:\Backups\saved.db --dry-run --json`：校验并预览恢复所选备份。

备份预览遇到待保存工作区或正在运行的备份任务时，返回 `BUSY`（退出码 6、`retryable:true`），而非参数错误。`data.busy.reason` 为 `workspace_save_pending` 或 `backup_task_running`，`phase` 为 `preview`，`data.operation_submitted:false` 表明没有提交。`next_step.action:wait_for_idle` 提供 `status` 或 `backup list` 的参数数组、250 ms 建议间隔及 `until` 条件。按任务期限等待，空闲后读取新上下文再预览；不要复用旧 token 或无限重试。其他原因的 `BUSY` 不应套用此流程。

这些操作各自使用单独计划。查看预览后提交返回的 `next_step.args`，保留请求 ID，通过 `request get` 等待原结果 `operation_status` 结束。成功创建/导出返回 `path`，恢复返回 `rollback_path`。备份不包含用户文件或插件独立设置。

导出路径必须是绝对路径，父目录必须存在，拒绝覆盖已有文件。恢复和指定源文件的导出会在后台检查临时磁盘空间，分块复制并校验源文件，提交时使用预览副本。`max_source_bytes` 为 `null` 表示没有固定的单文件大小上限。待提交预览共用 128 MiB 缓存预算，超出时先淘汰最早持有副本的计划。单份预览超过预算时可以独占缓存，仍可正常提交。到期后应用会主动释放副本，即使没有新的 CLI 请求。

恢复前先保存当前配置；准备期间发生新修改或存在待保存布局时停止恢复。存储失败不额外用旧快照覆盖当前数据；恢复后加载失败才尝试回滚。`commit_status:rolled_back` 表示恢复失败但已回退，`unknown` 或 `rollback_error` 需要人工检查并保留回退文件，不能自动重新恢复。超时不等于取消，应先查原回执。若备份中关闭了 CLI，恢复后需在界面核验，不能绕过访问限制。
