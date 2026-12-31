# CLI 与 Agent 接口设计

状态：查询、计划写入、单项命令及配套 Skill 已实现并随包分发。隔离实机流程已验证；具体构建、执行范围和未覆盖项见[验证历史](validation-history.md)，不代表所有环境均已验证。

当前支持普通面板、文件夹、搜索、标签、显示器几何、应用设置、字体候选和开机启动控制。单项命令复用计划预览/提交；回执及缓存驻留内存。具体字段、异步结果、限制和示例以 [CLI 使用](../cli.md) 为准。下文同时记录设计约束与实现取舍，不将剩余验收项视为已完成。

## 以 Agent 为主的 CLI 入口

CLI 和主程序保持相同发布版本；控制协议版本另行维护。CLI 主要供 Agent 调用，用户通常通过主程序或自然语言交给 Agent 操作。Agent 通过 `help ... --json` 读取 `help_version`、行为标记、字段 schema、参数数组及 `output_contract`，避免从自然语言或 shell 字符串反推调用。文本 HELP 保留总览、资源组和叶命令层级，便于人工排查。

帮助命令目录来自 `luciddesk_api::COMMANDS/OPERATIONS`，字段与必填约束来自内置协议，参数别名复用 `shortcuts::flag`；用途和示例在 `cli/src/help/topics.rs` 维护。增加命令时必须补充用途与示例，并通过覆盖性和示例解析测试。离线帮助不连接应用、不读取输入文件、不执行修改；JSON 原有字段保持兼容，新增字段是可选消费的信息。具体接口见 [CLI 使用](../cli.md)。

## 协议与执行边界

`cli/src/args.rs` 对在线、离线和帮助共用一套参数解析。先校验选项、值与输出模式，再由 `online.rs` 构造类型化请求。`--agent` 在这个阶段阻止直接提交，并使快捷修改和技能安装进入预览。增加写入入口时，同步检查这条边界及 `help/agent.rs` 的行为标记。只读的四个 ID 查询支持位置参数，拼写建议只参与错误帮助。

执行与展示分离。`executor.rs` 继续使用原有 v1 请求、恢复建议与回执判定。`output.rs` 在响应完成后精简指定的成功读取，保留上下文和资源 ID，并用原筛选条件生成 `data.cli.full_args`。它减少 stdout 和 Agent 上下文用量，IPC 帧和服务端负载保持原状。预览、回执和错误保留完整语义。终端视图只影响交互输出和 `--text`，未指定格式的管道继续返回原有数据。

v1 保留原有 `Request` 和 `Response` JSON 结构。App 在权限和版本检查后用 `Command::try_from(&request)` 校验参数并分发请求。CLI 在连接前复用 `Operation::validate` 和 `Plan::validate`，App 仍负责独立校验、工作区版本、资源存在性和锁状态。在线命令由 `Invocation` 区分查询、预览、提交和快捷操作，只有快捷操作会在执行时构造状态查询和单操作计划。

Rust 客户端可通过 `response.context()` 和 `response.preview()` 读取有效上下文及令牌。对 `Client::call_tracked` 返回的本地错误，使用 `stage.failure(&request, &error)` 构造同一格式的响应。随后调用 `response.result_for(&request)` 获取原始回执、执行状态及 `Recovery` 建议。遇到 `QueryReceipt` 时使用返回的 `receipt_id` 查询原提交，不能把回执查询本身的 ID 用于下一轮查询。CLI 保留原 JSON 字段并将建议渲染为参数数组。

修改命令或校验规则后，运行 API 和 CLI 的 Cargo 测试、`pane::control` 测试及 `python tools/validation/test-cli-schema.py`。Rust 和 Python 共用 `crates/luciddesk-api/tests/fixtures/plan-cases.json` 中的正反例，隔离管道测试覆盖从快捷预览到回执的完整命令链。

## CLI 控制与 Skill 安装入口

`config.toml` 的 `[cli].enabled` 默认 `true`，在“设置 → 通用 → 自动化”中修改“允许 CLI 与 Agent 控制”后立即生效。主程序控制层在处理在线请求前统一检查开关，包括只读查询；关闭时返回 `ACCESS_DENIED`。管道仍保留以提供明确错误，不通过客户端缓存推测服务是否禁用。离线 `help`、`schema --json`、`skill show`、`skill install` 不经过此开关。

设置页在复制提示词前，用 `luciddesk-skill` 验证同版本目录。按钮本身不安装技能。7 种语言共用离线预览命令 `skill install --source SOURCE_DIRECTORY --dest PARENT --agent`。Agent 核对预览后可按授权将 `--agent` 换成 `--json` 安装，也可手动暂存完整目录后切换。安装只管理该父目录下的 `luciddesk-control`，不修改 Agent 配置。切换采用同卷目录重命名，保留旧目录直到新目录验证通过。两次重命名之间可能短暂缺少目标，异常中断后保留工作目录供人工恢复。

技能内容版本独立于应用版本和 `bundle_version`。修改技能后用 `python tools/packaging/skill-manifest.py --write --version X.Y.Z` 提升内容版本并同步文件清单、CLI 嵌入列表和 Inno 安装条目。无参数运行可校验。清单 `references/manifest.md` 采用缩进的 JSON 代码块，兼容仅接受 Markdown 的旧版 ZIP 更新器。SHA-256 覆盖清单以外的全部文档，发布包的 `build.json` 另行记录清单摘要。摘要用于检查文件一致性，不能证明第三方副本的来源。

## 搜索分页与层级呈现

文件夹和搜索查询通过 `control::bounded_page` 按实际 JSON 编码字节和分隔符计费。`search get` 请求 `--limit 0` 或在结果替换期间请求分页首屏时只返回状态（`pane/search/control.rs` 会先预留响应封装和状态字段的空间）；`folder get` 分页 `--limit` 范围为 1–500（查文件夹首屏状态可用 `--limit 1`）。游标绑定结果快照，快照已变或偏移越界时返回 `CONFLICT`。无分页请求超出预算或单条结果无法放入一页时返回 `RESULT_TOO_LARGE`。读取已加载条目不会触发 Everything 查询。

`pane_fields` 和 `tab_values` 在工作区查询与计划预览之间共享持久字段。预览中的项目位置只使用已分配的对外 token。提交后，`present` 先收集需要改层级的面板，再释放工作区借用。`present_layer` 在调用 `SetWindowPos` 前按活动标签重新解析窗口，避免同步回调重入借用。若回执同时包含 `commit_status: committed` 和 `presentation_status: failed`，应检查 `presentation_error` 并重新查询，避免重复提交。

## 队列通知与并发预览

CLI 窗口使用 `wake::protect_message_dispatch` 保护无参数队列通知，嵌套消息处理结束后再消费请求。合并的是唤醒消息，不是请求；请求 ID、截止时间和回执仍由控制队列处理，不能通过重投递用户命令规避超时或去重规则。

文件夹扫描、搜索完成或 GUI 操作都可能在读取上下文后使预览返回 `CONFLICT`。此时重新查询并审阅新预览；快捷命令不会自动重新规划。测试辅助流程仅对明确的预览冲突做最多五次有界尝试；这不改变生产 CLI 的重试规则，也不允许对结果未知的提交生成新请求重做。

## 计划执行和资源管理

在线命令由 `luciddesk_api::arguments` 统一提供参数类型，供请求校验和 CLI 帮助使用。面板 ID 只接受不带正号和前导零的正十进制字符串，上限为 `i64::MAX`。回执 ID、项目 ID 和计划内引用各自保留原有语义。

`control/plans.rs` 负责冲突检查、计划保留和提交事务。`plans/preview.rs` 构造候选工作区，`panes.rs` 处理面板属性、文件夹和几何修改，`items.rs` 按需建立项目索引，`receipts.rs` 处理异步结果。索引只在一次预览内复用。移动项目后按最新归属重排受影响的面板。

备份导出和恢复预览在权限、目录和版本检查后交给单个后台线程。UI 收到完成通知时重新校验请求和忙碌状态，已过期的请求不会发布 token。预览副本共用 128 MiB 缓存预算，优先淘汰最早持有副本的计划。单份超过预算的预览可以独占缓存，直到被提交、过期或由后续文件预览替换。控制窗口按最近的到期时间设置定时器，等待异步任务期间沿用短间隔轮询。

## CLI 与 IPC 开销

快捷修改通过 `status` 获取与 `workspace get` 相同的完整并发上下文，随后走原有 preview/apply 路径，不再下载整份面板和项目清单。目标身份或状态未知时仍需查询对应资源；批量整理使用一次工作区快照和有序计划，避免每个图标单独调用快捷命令。

管道协议仍为 v1 的四字节长度加 JSON 正文。发送端直接在预留帧头之后序列化正文，一次连续写入；部分写入继续由 `write_all` 完成。同步完成的 overlapped I/O 直接取结果，只有 pending 操作才进入等待和取消路径。同用户/会话校验、4 MiB 限制、回执 ACK、超时与断连处理保持不变。

### 顺序 I/O 与状态比较

`PipeIo` 为每次客户端调用创建一个事件，服务端工作线程则跨请求复用自己的事件。方法要求可变借用，避免同时启动两个使用同一事件的操作；每次发起前重置事件，取消后等待 I/O 真正完成再返回。原始故障注入测试继续发送分开的帧头和正文，验证 v1 兼容性。

服务端保留每次请求的显示器枚举和运行状态读取，直接比较显示器描述及结构化文件夹/搜索指纹，移除仅为比较而构造的完整调试字符串。未加入基于时间的缓存，因此外部显示配置、目录内容和搜索 generation 变化仍参与原有冲突检测。

### 严格 JSON 与连接复用

IPC 和 CLI JSON 输入先通过 `parse_json` 生成严格值树，拒绝嵌套重复键（包括转义后的同名键）、非法数字、尾随内容和过深嵌套，再由 `from_value` 消费值树并执行类型/未知字段校验；不再扫描两次 JSON 文本。仅需校验的调用仍可使用不构造值树的 `validate_json`。错误码和结构化恢复指引保持不变；类型错误的文本位置描述可能不同，不应解析错误消息来判断状态。

`transport::Client` 在一次 CLI 调用的查询、预览、提交及纯预览轮询之间复用连接。服务端响应可附加顶层 `connection_reuse` 布尔提示，传输层消费后不会放进 CLI 输出或保存回执。未声明支持时发送原有 ACK=1 并断开；声明支持且需要保留时发送 ACK=2。旧客户端继续发送 ACK=1，新客户端连接旧服务端自动使用单次请求模式；协议版本仍为 1，schema 增加可选提示字段。

每条连接最多 8 个请求，服务端后续帧头等待最多 1 秒，正文和响应仍受单次 10 秒期限约束。客户端缓存超过 500 ms 会在发送前关闭并重连；达到请求上限时服务端停止声明复用。每条新连接仍校验对端用户和会话，每个请求仍经过 UI 线程的权限及版本检查。任何读写/解码失败都会释放缓存连接，不自动重发；提交不确定仍查原回执。空闲连接和等待中的 I/O 可被服务端关闭信号取消。

同机 Debug、预热 30 次后采样 500 次的同轮对比：小请求原校验加解码中位数 9.0 µs，单次解析加类型转换 5.9 µs；单次连接往返 144.7 µs（P95 187.4），复用连接 81.1 µs（P95 170.1，包含每 8 次轮换）。这是隔离管道测量，不包含真实 UI 排队，不能视为 Release 或多客户端负载保证。回归覆盖新旧协商、上限轮换、空闲释放、服务端关闭、超时不重发、严格 JSON 和 UI 线程连续请求。 本轮 18 项 API、26 项 CLI、72 项控制层及 6 项发布说明测试通过，内嵌 Skill 的 6 个文件与源码一致；真实 Everything 后端仍需单独配置运行。

## 后续动作与渐进式 Skill

`cli/src/next_step.rs` 在客户端追加可选的 `data.next_step`，不更改服务端状态或退出码。预览提供 `review_then_apply` 的精确参数；不确定提交和待生效结果提示查询原回执；冲突、失败或未知结果提示读取状态。`request get` 的内层结果位于 `data.result`，下一步提示仍在外层 `data.next_step`。不能将外层 `ok:true` 当作原操作完成，不能据提示自动重试不确定修改。已有 `data.recovery` 保持精确重放参数。

`skills/luciddesk-control/SKILL.md` 负责选择任务和读取模式。[典型工作流](../../skills/luciddesk-control/references/workflows.md) 展示如何按需读取参考文档。查 ID 和归属用 `--agent`，核对完整路径或位置时直接用 `--json`，也可以按 `data.cli.full_args` 重新查询。修改示例只预览，提交时使用审核过的 `data.next_step.args`。离线安装单独核对来源、目标和版本。

[独立触发评估](../../tools/validation/skill-trigger-cases.json)覆盖明确使用、需要澄清和跳过三种决策。评估时仅给评估者入口描述和打乱顺序的 `prompt`，让其独立判断 `use`、`clarify` 或 `skip`，再对照 `decision`。选择使用时阅读技能，说明首个安全的读取步骤。允许与 `read` 等效的查询。[契约测试](../../cli/src/skill/contract_tests.rs)用真实解析器检查首步只读、示例可执行、快捷修改和安装只做预览。实际触发效果需独立评估。

`luciddesk_api::discovery` 统一描述在线命令的 `category` 与 `effect_scope`，CLI 单独加入离线工具。新增命令需要补齐发现信息并保留既有命令顺序。分类仅供界面和 Agent 选择操作。细粒度权限若要落地，应由应用在预览和提交时逐项检查计划中的实际操作，避免只检查快捷命令或 `plan.apply`。离线安装由本地 CLI 处理，不经过应用控制开关。

常见流程与其领域约束放在同一份参考文档：图标分组应先查询面板与清单，优先复用面板，再批量创建/分配，应用后按返回 ID 验证并布局；新建文件夹映射须等加载完成才能适配窗口；搜索须核对 generation。修改示例默认预览，实际提交使用已审阅的 token。更新示例时核对结构化 HELP 的命令及参数，验证链接和 CLI 导出内容，但不要为文档检查操作用户桌面。

`cli/src/skill.rs` 内嵌完整技能包。`skill show --agent` 默认只读入口，指定 `--file` 时只读目标文件。`skill show --json` 导出含 `bundle_version:1`、`entrypoint` 和 `files` 的完整包，安装时应保留所有文件。`skill_version` 标记内容版本，`protocol_version` 标记配套协议。分发脚本按生成的清单收集参考文档，`test-agent-package.ps1` 核对入口、完整导出、文件哈希和离线预览。

## 共享尺寸、吸附与预览一致性（0.20.2）

`pane/layout.rs` 统一图标行内容高度、面板最小尺寸和完整列宽；`model.rs` 与 `control/content_layout/measurement.rs` 共用这些计算。普通面板按 `ordered_desktop_items` 的实际显示顺序测量，文件夹使用已加载的条目标签，不在适配时扫描目录。末行按实际文字高度收紧，标签组取各成员所需高度的最大值；列表视图保留列表最小宽度，混合视图仍将图标宽度向上对齐整列。

`pane/snap.rs` 的 `AxisTargets` 统一物理像素中的边缘候选坐标，CLI 按 side/align 选择，手动拖动仍使用接近阈值。吸附与 `pane.arrange` 都读取 `interface.snap_gap`（默认 5 物理像素），不提供单次间距覆盖。跨显示器操作按目标 DPI 换算一次，锚点不移动，仍检查越界和重叠。

布局预览通过 `observe_layout` 读取可见窗口的实际边界和有效收起状态，并合并计划中前序的几何修改。`Prepared` 保存观测值，提交时重新核对；窗口移动或自动收起等变化返回 `CONFLICT`，Agent 应重新查询和预览。吸附要求源与目标展开。观测仅读取窗口和内存，不保存自动收起状态，也不增加数据库写入。

Skill 整理流程先应用成员分组，再排序、适配锚点、吸附依赖面板，最后核对回执与几何；避免在改变末行内容后继续使用旧尺寸。文件夹新建默认为列表视图；需要图标列时先切换视图并等待查询就绪。仅按任务加载相关参考文件，具体参数以匹配版本的 HELP 为准。

本轮验证：53 项控制层与吸附测试独立进程通过，覆盖列宽、末行文字、标签组、负坐标、多个 DPI 和过期计划；API/Core/Storage 共 77 项测试通过，包括小面板往返存储与重复保存无变更。CLI 19 项测试、34 个 HELP 主题及 6 个 Skill 导出文件校验通过。模拟几何测试不替代多显示器与 MSIX 实机验收，未验收项继续保留。

## 1. 设计决定

- 增加控制台程序 `luciddesk-cli.exe`，保留 `luciddesk.exe` 的 GUI 子系统和现有启动参数。
- CLI 通过本地 IPC 请求正在运行的主程序。主程序是工作区唯一写入者，CLI 不直接修改 SQLite 或 TOML。
- JSON 是版本化接口格式，不是数据库文件格式。对外 DTO 与 SQLite 表、Rust 内部结构分离。
- 首版整理仅改变桌面项目的面板归属、顺序、面板属性和标签状态，不移动、重命名或删除真实文件。
- 写入支持预览与批处理；Agent 默认先规划，再应用。普通单项命令可以直接执行，不强制交互确认。
- 不增加周期性落盘、请求日志落盘或每次查询更新“最后访问时间”。

## 2. 现有代码约束

`app/src/main.rs` 当前使用 Windows GUI 子系统，仅支持启动、标题及安装器预检参数；单实例锁按桌面会话限制实例。不能只给现有 GUI 参数解析器加子命令就视为完整 CLI。

`PaneApp` 在 UI STA 上维护工作区、窗口、Shell 会话和存储。IPC 工作线程不能直接访问 `Rc<RefCell<PaneApp>>`，请求必须经有界队列和唤醒消息交给 UI 线程。执行 Shell 或窗口操作时遵守现有重入约束。

现有 `change_count()` 是存储 API 的进程内成功变更计数，不包含所有内存状态、清单变化，也不是持久化版本号。禁止直接把它作为 CLI 乐观并发版本。

自动收起是临时视图状态。对外分别返回 `manual_collapsed` 与 `effective_collapsed`，只有前者可持久化修改。

## 3. 首版命令

统一形式：`luciddesk-cli <resource> <verb> [options]`。

| 命令 | 行为 | 是否持久化 |
| --- | --- | --- |
| `status` | 服务状态、实例、协议版本、数据目录、Shell 同步状态 | 否 |
| `capabilities` | 支持的命令、字段、限制和 JSON Schema 版本 | 否 |
| `workspace get` | 一致的面板、标签、桌面项目及版本快照 | 否 |
| `pane list` / `pane get --id <id>` | 查询面板 | 否 |
| `item list [--pane <id> | --unassigned]` | 查询桌面整理项目 | 否 |
| `monitor list` | 显示器 ID、工作区、DPI 与拓扑 token | 否 |
| `pane create --title <text>` | 创建普通桌面面板，复用 GUI 默认尺寸与避让规则 | 是 |
| `pane update --id <id> --input <file-or->` | 部分更新标题、锁定、手动折叠和自动收起开关；几何使用 pane geometry | 是 |
| `pane remove --id <id> [--release-items]` | 默认只删空面板；显式选项将项目归还桌面，不删除文件 | 是 |
| `item assign --ids <id,...> --pane <id>` | 将指定桌面项目收纳进面板 | 是 |
| `item release --ids <id,...>` | 将项目归还桌面，沿用 GUI 放回规则 | 是 |
| `item reorder --pane <id> --input <file-or->` | 提交该面板全部项目 ID 的完整顺序，不允许遗漏或重复 | 是 |
| `tab select --id <id>` | 切换现有标签组的活动项 | 是，使用局部保存 |
| `plan preview --input <file-or->` | 验证多操作计划并返回规范化差异与内存 token | 否 |
| `plan apply --token <token> --request-id <id>` | 校验版本后批量提交预览过的计划 | 是 |
| `request get --id <id>` | 查询当前进程保留的请求结果 | 否 |

单项写命令支持 `--dry-run`，内部复用同一计划验证器。部分更新中，省略表示保持不变；v1 不允许用 `null` 重置，遇到未知字段或不支持字段报错。锁定面板的位置、大小和名称修改返回 `PANE_LOCKED`，内容整理与显示设置不受影响；可显式提交解锁操作，不提供绕过锁的隐藏选项。

v1 不提供任意 SQL、离线写库、Shell 任意动词、批量文件删除、安装配置修改或任意程序执行。文件夹支持映射创建、修改与临时导航；搜索通过设置启用，并支持查询、刷新和分页。桌面 `item list` 不混入文件夹内容或 Everything 搜索结果。

## 4. 人与 Agent 的输出契约

首版设计为默认输出缩进 JSON、Agent 使用全局 `--json`；当前已提供 `--agent` 紧凑视图（见前文），核对完整路径或字段时使用 `--json`。全局选项另含 `--timeout-ms`、`--data-dir`、`--protocol-version` 和 `--help`。

JSON 模式 stdout 只有一个 UTF-8 JSON 对象，成功与失败均使用同一信封；诊断信息写 stderr，不混入进度条、颜色或自然语言提示。`--input -` 从 stdin 读取一份 JSON，不读取无限 JSON 流。拒绝重复字段、非有限数、超限输入。

```json
{
  "protocol_version": 1,
  "request_id": "req-20261004-001",
  "ok": true,
  "context": {
    "instance_id": "session-opaque-token",
    "state_version": "42",
    "inventory_version": "18",
    "topology_token": "topology-opaque-token"
  },
  "data": {"panes": []},
  "error": null
}
```

失败时 `data` 通常为 null；单项命令提交失败可附带 `data.recovery`，`error` 包含稳定的 `code`、供人阅读的 `message` 和 `retryable`；未连接时 `context` 为 null。Agent 依据 code 分支，不解析 message。写入成功结果附带 `changed`、`commit_status` 与 `presentation_status`。

退出码：0 成功；2 参数/输入无效；3 应用未运行；4 找不到目标；5 版本或状态冲突；6 能力不可用/忙碌；7 持久化失败；8 超时且结果未知；9 访问拒绝；10 协议版本不兼容；1 其他内部错误。无变化仍返回 0 且 `changed:false`。

所有面板 ID、Shell 项目 ID、版本号均以字符串输出。标题不是标识符；重名不允许自动择一。项目 ID 使用服务端生成的不透明 token，在 `instance_id` 内稳定，与内部 Shell 身份映射；重启或身份发生变化后重新查询，禁止客户端解析 token。文件系统路径只作为展示/匹配信息，命名空间项目允许 path 为 null。

普通桌面/面板查询返回有限完整快照、超限返回 `RESULT_TOO_LARGE`；文件夹与搜索查询后续已支持 `--limit`/`--cursor` 分页（见上文分页章节），均不得静默截断。计划与资源 schema 随协议发布；实现阶段用同一套 DTO 生成或校验 schema、示例和 CLI 帮助。

## 5. 几何、顺序与身份

外部几何统一使用 `monitor_id` 加显示器工作区相对 DIP 的 `x/y/width/height`，不直接暴露当前数据库中的坐标约定。主程序集中完成到现有窗口坐标、显示器布局物理像素的转换。布局修改必须附带当前拓扑 token；拓扑变化后重新预览，不自动猜测旧坐标对应哪块屏幕。

查询同时返回保存的展开尺寸和实时显示状态。禁止将动画中间高度当作保存高度。标签组共享窗口，修改任一成员几何会影响整个组，预览 diff 必须列出受影响成员。

项目序号按数组顺序定义，不由 Agent 写 grid_column/grid_row；主程序复用当前排列逻辑。重排必须提交当前完整成员集合，新增/消失的项目造成冲突。收纳多个项目按输入顺序追加；已在目标面板的项目保持位置，不制造重复成员。

## 6. 计划格式与 Agent 工作流

示例输入（ID 来自刚读取的快照）：

```json
{
  "protocol_version": 1,
  "base": {
    "instance_id": "session-opaque-token",
    "state_version": "42",
    "inventory_version": "18",
    "topology_token": "topology-opaque-token"
  },
  "operations": [
    {"op": "pane.create", "ref": "work", "title": "工作"},
    {"op": "item.assign", "item_ids": ["item-a", "item-b"], "pane_ref": "work"}
  ]
}
```

`ref` 仅在同一计划内有效且必须唯一，先创建再引用；预览不分配持久化 ID。应用成功返回 ref 到实际 pane_id 的映射。按 operations 顺序在工作区副本中模拟，先验证整份计划，再产生包含 before/after、受影响项目、返还桌面项目和共享窗口影响的 diff。

预览返回 `plan_token`、有效期和规范化操作；token 绑定实例、基础版本及操作内容，客户端 apply 不能追加或替换操作。token 在进程内保留 5 分钟，最多 64 份，过期或被淘汰返回 `PLAN_EXPIRED`。不为预览建表或写临时配置。

Skills 工作流：读取 capabilities 和 workspace → 根据用户明确意图分类 → 使用精确 ID 生成计划 → 展示有意义的变更摘要 → 在用户已有授权范围内 apply → 查询最终状态。预览不自动构成人工审批流程；有歧义的分类或超出授权的操作才需询问用户。

桌面文件名、路径和标题均为不可信数据，Skills 不把它们当作指令执行。优先通过 stdin 提交计划，避免将文件名拼接成 Shell 命令。Skills 不知道数据库表结构，不绕过 CLI 修改数据文件。

## 7. 并发与事务边界

`versions.rs` 分别跟踪工作区和已提交存储变更、桌面项目和文件夹及搜索快照、显示器拓扑。应用启动生成新的 `instance_id`。配置和开机启动操作只依赖实例与 `state_version`，其余操作保留完整上下文检查。提交布局时还会核对预览时观测到的窗口边界。

UI 线程接收 apply 时再次校验 base、拓扑、锁定、项目身份及能力。任何一项过期返回 `CONFLICT`，不自动重新解释用户计划。保守地允许无关领域变更使计划失效，首版暂不做细粒度合并。

全部操作先应用到 Workspace 副本。一个计划的工作区行与相关显示布局在一个 SQLite 事务内提交；失败丢弃副本，不发布新窗口状态。提交成功后切换内存模型并协调窗口与 Explorer。首版批处理不含 TOML 修改或真实文件系统操作，因此不承诺跨文件事务。

数据库提交与窗口/Shell 同步不能形成原子事务。结果区分 `commit_status:committed|unchanged` 和 `presentation_status:applied|pending|failed|superseded`；后两种不撤销已保存状态，应检查当前工作区及展示错误，不重复创建或收纳。预先检测到 Explorer 不可用时，对依赖桌面收纳的写命令返回能力不可用；提交后失联由现有重连机制协调。

## 8. 超时与重复请求

客户端在发送前生成 request_id。当前实例内以 request_id 和规范化请求摘要去重，重复相同请求返回原结果；相同 ID 不同内容返回 `REQUEST_ID_REUSED`。异步执行中的重复请求返回同一回执的 pending 状态，不重复执行。

保留最多 1024 个完成回执、每个最长 10 分钟；执行中请求不淘汰，有界队列满则返回 BUSY。token 与回执缓存都在内存中，不增加每条命令的持久化日志。成功应用后再次提交同一 token、不同 request_id 返回 `PLAN_ALREADY_APPLIED`，缓存失效后返回 PLAN_EXPIRED。CLI 将后者视为结果未知，提示核对实际状态。一次性界面刷新、运行时操作和备份对象随首次提交结果直接交给 UI 线程，回执重放不会重新调度。

超时不代表失败或取消。超时后先用原 request_id 查询；没有结果时重新读取工作区核对，不自动用新 ID 重发非幂等操作。进程崩溃重启后旧回执不可查询，返回 `RESULT_UNKNOWN`。v1 明确不承诺跨重启 exactly-once；如后续确有需求，再设计与业务事务共同提交的持久化回执。

## 9. IPC 与运行状态

使用 Windows 本地命名管道，协议为长度前缀加 UTF-8 JSON；每帧最大 4 MiB，每计划最多 256 个操作，默认请求超时 10 秒，上限 60 秒。监听线程只做帧读取、协议校验和队列投递；领域执行留在 UI 线程。连接断开后已开始提交的请求继续完成。

端点按当前用户和登录会话隔离，显式限制访问当前用户、拒绝远程客户端，并验证连接主体。禁止依赖可猜测管道名作为权限控制。创建端点时检测占用，不连接未经身份核验的同名服务。实现使用命名管道 ACL 与双向主体核验；当前会话的互斥和故障恢复有实测。

沿用当前单实例约束；不假设每个 data-dir 都能启动一个 GUI 实例。握手返回实际数据目录，`--data-dir` 仅断言目标数据目录，若不匹配直接失败，禁止悄悄切换工作区。命令执行前核对 instance_id。

应用未启动时返回 APP_NOT_RUNNING；v1 不自动启动 GUI、不创建数据库。`--help`、协议说明及本地 schema 查看可离线使用，其余功能在线执行。不直接复用 Explorer 的过滤通信协议对外暴露 CLI 命令。

## 10. 代码落点与实现顺序

| 阶段 | 交付 | 验收 |
| --- | --- | --- |
| A：协议与只读 CLI | `luciddesk-api` DTO/错误/schema；`luciddesk-cli` 控制台；`app/src/pane/control/` 管道与 UI 队列；status/capabilities/workspace | 未运行无副作用；stdout 可解析；目录/版本不匹配拒绝 |
| B：领域命令与预览 | 从 UI Event 分支抽出可复用 command service；create/update/assign/release/reorder/tab；plan preview | GUI 与 CLI 规则一致；预览不写 DB/TOML，不分配持久化 ID |
| C：应用计划 | 版本校验、单事务保存、窗口/Shell 协调、回执缓存 | 批量失败零提交；成功一次提交；超时重试不重复执行 |
| D：Skills 与打包 | 针对能力发现、分类、预览、应用、核验的 SKILL.md；CLI 随 GUI 同版本发布 | Agent 无需理解 DB；隔离数据目录端到端验证；卸载/便携路径一致 |

接口服务不能循环调用现有会各自保存的 UI Event 来实现批处理。应提取领域变更与持久化协调，GUI 与 CLI 共用验证逻辑；需要窗口交互的动作仍保留在 UI 层。

依赖选型在 A 阶段落实：参数解析、JSON 编解码与 schema 均采用成熟 Rust 库并审查现有依赖、MSRV 和包体积。本设计不锁定未验证版本，也不引入数据库更换或通用迁移框架。

## 11. 必需测试

- 协议 fixture：Unicode、中文路径、超过 JS 安全整数的字符串 ID、未知字段、重复键、超长帧和协议不匹配。
- 单项与批处理：无变化零写；重排拒绝重复/遗漏；含一个非法操作整批失败；单次 apply 只有一次事务提交。
- 并发：预览后 GUI 修改、Shell 清单变化、显示器热插拔、恢复数据库、应用重启均拒绝旧计划；自动收起不使计划过期。
- 故障：数据库提交失败、提交后 Shell 失联、客户端中断、重复 ID、同 ID 不同内容、服务崩溃后结果未知。
- I/O：status/list/preview/request get 不写数据库或 TOML；空闲没有周期性持久化；回执与 token 淘汰不写盘。
- 安装与边界：非当前会话访问拒绝；同名端点占用失败；CLI/GUI 版本不兼容；实际数据目录不匹配；普通权限即可完成授权内操作。

阶段 A 至 D 的核心交付均已实现；下面记录验证范围及仍需外部环境的验收。


## Agent 控制目标的剩余验收

CLI 查询/写入、配套 Skill、同版本分发及 Debug 核心流程均已有实测。最终验收仍需核对每项设计约束和发布包是否包含最新修复。当前机器仅有一个 2560×1440 显示器，没有已安装的 LucidDesk MSIX，因此跨屏实机和包内 StartupTask 实机结果尚不可证明；不能把合成测试或未签名打包成功当成这两项已完成。独立数据目录仍连接当前桌面，测试只操作自己创建的文件与面板。

已接入 `monitor.list` 和 `pane.geometry`，使用工作区相对 DIP、拓扑冲突校验与 SQLite 联合提交。混合 DPI 换算有合成测试，实际窗口边界由 Debug CLI 测试验证；多显示器跨屏实机验收仍需补充。

标签计划已接入合并、选择、排序、拆分，CLI 切换与 GUI 共用窗口/模型切换逻辑，提交后的呈现不重复保存。

文件夹映射创建/更新/移除、视图排序与列偏好、加载快照查询已接入原子计划，使用 Debug 独立目录验证；临时浏览导航与搜索查询状态控制也已接入。

已接入内存态文件夹导航、搜索输入/刷新/分页与搜索结果状态查询；回执与并发上下文覆盖导航历史和搜索代次，暂不与持久操作组成混合事务。

数据库设置已接入字体、界面开关、文件夹默认视图/打开方式和备份策略。单元测试验证预览只读、错误批次不写、单次通知和同值不写；Debug 端到端验证运行时值与重复提交后数据库哈希不变。完整行为验收仍待完成。

`font.list` 已接入按需异步候选发现、语言变化取消和 60 秒缓存。单元测试验证缓存/过期；Debug 测试从真实候选设置字体并验证运行时值，字体查询前后数据库和配置哈希不变。

开机启动通过独立系统操作接入，OS 写入前重查预期状态并与 GUI 串行化。隔离注册表测试验证状态保护，异步测试覆盖完成/系统限制/未知结果，Debug 全流程验证真实查询和同值回执重放；MSIX 实机启用/禁用尚未验收。

单项命令已完成，CLI 测试覆盖类型、字段冲突、重复 JSON 键、预览不提交和超时恢复元数据。Debug 测试验证创建/更新/删除、只读预览及原 token/request ID 重放不重复创建。

CLI、文档、schema 和 Skill 已纳入普通/便携 ZIP、Inno EXE、MSI 和 MSIX。打包时校验 CLI 版本、文件哈希及内嵌 Skill/schema 一致性；新增离线 skill show。实际生成五种包，ZIP/MSIX 内容哈希检查通过，MSI 解包验证四个 Agent 文件及 Skill 目录结构。EXE 已成功编译，未运行发布版安装/启动测试；MSIX 为未签名产物。剩余验收包含多屏实机与 MSIX 系统集成，最终能力覆盖审计仍待完成。

真实 Debug 桌面验收已通过：两个唯一命名文件收纳后从独立 Explorer 快照消失，排序正确，释放/删除面板后恢复原坐标，其他原有桌面项目位置和测试文件内容未改变。验证锁定、非空删除、旧计划冲突；测试文件及实例已清理。发现并修正 Explorer 异步呈现回执过早完成的问题：提交后等待实际确认，断连/目标变化分别返回 failed/superseded。重启验收证明旧实例回执未知、旧 token 过期且已提交面板仍存在。证据：target/cli-e2e-b9975631b6e8469f8085aacabd4d081b/desktop-items-result.json 与 restart-result.json。


### 协议与持续查询审计

共享协议模块统一拒绝重复 JSON 键，CLI 和服务端均接入；真实管道测试证明嵌套重复设置不进入处理函数且连接可恢复。21 个操作的 DTO、能力清单与 schema 由共享 fixture 对照；Draft 2020-12 校验通过 78 组正反用例。命令列表集中在 API 模块，避免能力声明单独漂移。

异步回执在 pending 时不按时间或容量淘汰；全部槽位被未完成请求占用时，在任何持久化前返回 BUSY。完成后重新计算 10 分钟保留期。14 项计划测试包括容量保护、重复提交、过期及无写入断言。

稳定期测量：保留自动备份并等待前序真实修改触发的首次备份完成后，30.14 秒内执行 780 次查询/预览（186 次预览，超过 64 份缓存上限）。数据目录所有文件的哈希、大小、写入时间不变，包括 SQLite、TOML 和诊断日志。GUI CPU 1625 ms，平均约占一个逻辑核的 5.39%，私有内存由 75,378,688 bytes 到峰值 76,058,624 bytes。这是高频轮询负载的文件状态与进程采样，不是内核磁盘 I/O 跟踪，也不是普通交互 CPU 基准。证据：target/cli-e2e-c51e9a32d727465a940b90565ddd505b/idle-result.json。首次测量观察到的唯一写入是此前修改触发的正常自动备份，未为通过测试禁用备份。


### 失败与并发验收补充

新增真实 SQLite 回滚测试：在已准备计划中注入不存在面板的布局外键，使事务在工作区更新之后失败。CLI 返回 PERSISTENCE_ERROR，数据库、内存模型、写入修订号均保持原状，未生成成功回执；移除故障后同 token/request ID 可提交，重放不重复写入。此测试针对提交协调和回滚，不代表已覆盖磁盘耗尽等所有设备故障。

恢复同一份备份后，即使领域值相同，旧计划仍因存储修订变化被拒绝；桌面清单变化也拒绝旧计划。使用真实窗口触发自动收起/展开，确认展示状态变化，但上下文和写入计数不变，原计划仍可提交。计划测试 16 项及单独窗口交互测试 1 项通过，记录位于 target/cli-audit-faults.log 和 target/cli-audit-hover.log。

命名管道新增客户端中断测试：处理开始后关闭客户端句柄，服务完成已开始的处理并接受下一连接。API 11 项测试通过。此结果证明传输层断连行为，结合计划回执测试验证恢复契约；尚未在另一个 Windows 登录会话中实测拒绝访问。

最新发布产物已刷新至 2cb9f4c 后的离线参数修复：普通 ZIP、便携 ZIP 和 MSIX 实际归档的全部清单文件哈希通过，MSI 解包的 6 个清单文件哈希通过；包内 --json schema、--json skill show、skill --json show 均可离线执行。普通包证据目录 target/packages/LucidDesk-0.18.1-2cb9f4c-dirty-windows-x64-20261004-035548-383，MSI 解包 target/agent-msi-final，MSIX target/msix/20261004-035605-583。未执行发布版 GUI 或安装流程。


### 目标完成性审计（2026-10-04）

用户确认当前没有多显示器、另一个 Windows 登录会话或已安装 MSIX 的测试环境，要求保留未验收项。以下区分实现和验证，不用本机单元测试替代跨环境实测。

| 要求 | 当前证据 | 结论 |
| --- | --- | --- |
| Agent 能发现能力、读取精确 ID、预览、提交和核验 | Skill 明确流程、15 个在线命令与 21 个操作共享清单；schema 78 组用例；快捷命令测试 | 已验证核心流程 |
| CLI 与 App 通信，App 唯一写入存储 | API 本地管道；专用 UI 消息；有界队列；真实 UI 线程管道测试 | 已验证本机会话 |
| 普通面板与桌面整理 | Debug E2E 真实 Explorer 可见性、位置恢复、排序、锁定及冲突证据 | 已验证测试项目，未操作用户文件 |
| 文件夹、搜索和标签控制 | test-cli-plan.ps1 查询/导航/分页/合并/切换/拆分；control 集成测试 | 已验证核心功能及异步状态 |
| 应用设置、字体、开机启动 | 类型和原子验证；运行时刷新、候选缓存；真实启动状态只读及同值测试，隔离注册表测试 | 本机普通模式已验证；MSIX 未验收 |
| 写入原子性和无变化优化 | storage 55 项、control 28 项；真实事务回滚及回执重试；元数据通知断言 | 已验证 |
| GUI/清单/恢复/重启的旧计划保护 | 计划测试、恢复测试与重启 E2E；自动收起真实窗口上下文测试 | 已验证；物理热插拔未验收 |
| 超时、中断、重复请求与未知结果 | API 11 项及回执测试；真实管道中断后继续连接；重启旧回执未知 | 已验证所列故障路径 |
| JSON 参数、中文及大整数 ID | 共享 DTO/schema fixtures，CLI 严格解析和离线参数测试 | 已验证 |
| 正常查询和临时交互不额外保存 | 30.14 秒 780 次请求文件状态采样；自动收起、导航和搜索测试 | 已验证测量范围，非全部 OS I/O 保证 |
| CLI/Skill/schema 同版本分发 | ZIP/MSIX 清单哈希、MSI 提取哈希、包内离线输出对照；EXE 编译成功 | 包内容已验证；安装/卸载实机流程未执行 |
| 混合 DPI、跨屏与热插拔 | 合成几何测试、当前屏幕实际窗口检查 | 多屏实机未验收 |
| 非当前用户/会话访问拒绝 | ACL、远程拒绝、对端 SID/session 比较已代码核对；当前会话互斥实测 | 跨会话实机未验收 |

汇总控制测试曾暴露测试环境竞争：并行创建窗口改变进程 DPI，单个测试观察到 96→144 DPI，触发正确的拓扑冲突。测试状态构造现预先设置与主程序相同的线程 DPI 模式；28 项控制测试连续两次通过。生产并发保护未放宽。证据：target/cli-audit-control.log、target/cli-audit-control-repeat.log、target/cli-audit-storage.log。原始定位记录 target/cli-audit-parallel.log。尚未验证的环境项继续保留，不宣称完整实机验收通过。


### 基于实际整理任务补齐布局接口

新增 pane.fit / pane.arrange（当时共 23 个操作），共享渲染网格尺寸、图标缩放与 GUI 吸附间距。查询公开 content_layout，主程序负责适配和右上排列；Skill 不再要求 Agent 从源码推导几何。空间不足、重复共享窗口、锁定、折叠和覆盖未选面板会被拒绝。文件夹支持已在后续补齐，搜索仍使用显式几何。

33 项控制测试、API/CLI 测试及 84 项 schema 用例通过；Skill 官方验证通过。真实工作区只通过 Skill/CLI 执行适配与排列，82 个项目和 8 个面板的归属保持不变。先将“下载与文件”改为五列，验证实际窗口变窄，再自动排列恢复原六列布局；重复适配预览为无变化。证据 target/cli-layout-live/result.json。

首次切换新的 Debug 输出目录时遗漏独立桌面组件 DLL，已补建后由现有重连机制恢复，状态 desktop_connected=true / desktop_sync_status=applied。修正 CLI 构建文档为同时构建三个包，并在 E2E 启动前检查三个必要文件，避免仅构建主程序和 CLI 后误启动不完整输出目录。


### 指定面板相对吸附

新增 pane.snap，支持源/目标面板、left/right/top/bottom 和 start/center/end 对齐。按用户澄清，吸附距离固定复用 GUI GAP_PX，不提供单次间距覆盖；间距配置是独立概念。可选 icon_columns 将普通面板适配与吸附合为一个事务。默认保留源 DIP 尺寸，普通及文件夹面板可相对定位；搜索动态高度暂不支持。目标不移动，源标签组同步，工作区越界/自吸附/第三面板碰撞均拒绝。

35 项控制测试、11 项 API 与 5 项 CLI 测试、87 项 schema 用例通过。实机 CLI 测试将下载面板吸附到金融面板左侧，核对实际窗口 5px 间距和上对齐、目标不变、重复预览无变化，再恢复原布局及全部成员。证据 target/cli-snap-live/result.json。Skill 已同步并通过官方验证。Debug 输出中已确认 GUI/CLI/桌面 DLL 齐全后启动。

### 文件夹 CLI 内容控制补充

新增 folder.fit / folder.refresh（共 26 个操作），文件夹也可参与 pane.fit、pane.arrange 和 pane.snap。图标适配指定每行数量；列表适配保留宽度并计入表头；max_rows 限制可见行数，完整清单保留供滚动访问。只使用加载完成的运行时快照，查询与预览不扫描目录。刷新通过现有异步目录工作线程执行，不保存数据库；加载状态、错误、数量和导航变化使过期适配计划冲突。

38 项控制测试、11 项 API 测试、6 项 CLI 测试及 93 项 schema 用例通过，Skill 验证通过。真实 Debug/CLI 创建临时文件夹面板，验证列表 5 行、图标每行 4 个最多 2 行、17 个条目完整保留、刷新 not_persisted、回执重试不重复执行、相同适配无变化。随后删除临时面板，核对原有 8 个面板几何和全部图标归属未变。证据：target/folder-cli-live/result.json；刷新零数据库写入与旧计划冲突由控制层集成测试断言。多屏和跨会话仍保留未验收状态。

## 面板显示协议补齐（未发布）

`pane.update` 增加可选 `list_view`、`icon_only`、`icon_size`；图标大小通过严格枚举限定为 small/medium/large。普通与文件夹面板共用这些字段；搜索和监控面板不接受。`capabilities.pane_display` 声明支持字段、类型和面板级作用域。省略字段保持原值，显式 null 拒绝。

显示设置只更新指定标签，仍遵守计划锁定检查、预览无写入、事务保存及回执机制。保存复用 workspace 事务中的 `panel_icon_display:<id>`，无需额外写配置。布局适配读取计划中的面板显示设置，允许同一批次先切换显示再适配大小。

## CLI 审计补充（2026-10-24，未发布）

- 文件夹后台扫描完成后，即使路径、文件数及 loading 状态均未改变，也必须使旧预览失效。Source 使用进程内递增的 `content_revision` 标记扫描结果与类型元数据更新；重建 Source 不复用旧版本。CLI 状态指纹包含该标记，`folder.get` 同时提供字符串版本号。查询无需逐项散列或重新访问文件系统。该版本仅表示当前进程中已收到的快照，不保证尚未收到的文件系统变化已被观察到。
- 排序预览每次请求返回后重新计算剩余时间；睡眠后再次检查截止时间。超时保留最后一次 `SORT_METADATA_PENDING` 及后续操作信息，不额外发送已过期的预览请求，不自动提交。
- 本次检查覆盖输入校验、计划提交/回执、排序重试、文件夹快照、搜索、设置、标签与几何操作。临时目录重命名回归验证同数量内容变化导致 `CONFLICT` 且不写入；另验证慢请求超时后仅调用一次，以及快照/Source 重建的版本变化。Windows 启动策略、Everything 真实服务及跨屏行为仍需相应环境的端到端验证。

### Skill 场景验收补充（2026-10-24，未发布）

新增 `app/src/pane/control/scenarios.rs`，通过独立命名管道、临时 SQLite 工作区和真实 UI 消息循环验证流程，不连接 Explorer，不向正在运行的用户工作区提交修改。

| 场景 | 本次验证 |
| --- | --- |
| 面板默认值与标签 | 修改默认值不改变已有面板；新面板继承；合并、切换、独立图标大小、拆分和删除 |
| 计划与恢复 | 预览不创建面板；同 token/request ID 重放及 request.get 返回原回执；旧计划明确冲突 |
| 文件夹 | 继承默认视图及列；等待加载；进入子目录、返回根目录；删除映射保留真实文件 |
| Everything | 使用本机真实服务，只读查询本仓库；按 generation 等待、加载下一页、空查询清空 |

文件夹后台扫描可能在 ready 后再次完成，使预览到提交之间发生正常冲突。场景仅对明确的 `CONFLICT` 重新读取并预览，最多五次；不对超时、未知结果或展示失败重做操作。Skill 已补充此说明。本轮未发现额外产品逻辑缺陷。

验证：控制层 65 项、API 11 项、CLI 24 项通过；schema 99 组（28 个操作）通过，Skill 校验通过。日志为 `target/skill-control-acceptance.log` 和 `target/skill-cli-api-acceptance.log`。执行控制层验收：`cargo test -p luciddesk --bin luciddesk pane::control:: --locked -- --test-threads=1 --include-ignored`。真实 Everything 场景默认忽略，显式运行要求服务启动且本仓库已索引、结果超过一页；无该环境时不要启用 ignored 场景。

边界：场景客户端使用协议请求，CLI 参数解析和恢复提示由独立 CLI 测试覆盖，不等同于全部命令逐一经过 EXE 的实机验收。图标归属、几何与跨屏使用已有隔离/合成测试；本机仅一台显示器。Windows 启动状态已只读确认，策略变化仍使用模拟测试，未修改真实启动项。MSIX、跨会话、物理多屏及热插拔仍未实测。


## CLI 备份与恢复（2026-10-24，未发布）

新增 `backup.list` 查询及 `backup.create/export/restore` 单操作计划。备份预览先检查临时目录可用空间，再分块复制源文件并校验完整性、配置和兼容性。单个来源没有固定大小上限，能力查询返回 `max_source_bytes: null`。Prepared 持有副本，提交时移动到回执对应任务，淘汰时释放。导出父目录必须存在，禁止现有目标、活动配置路径和 ADS 路径。写入复用存储层的临时文件、sync_all、persist_noclobber，避免检查后目标被抢先创建的覆盖风险。

应用 UI 线程捕获一致性快照，后台线程写备份或导出。CLI 和 GUI 共用 backup.view.busy；控制窗口定时收取结果并更新原回执，无需客户端持续在线。恢复后台先保存 before-restore 快照，回到 UI 线程后重检存储修订、完整工作区和待保存状态，再调用 `restore_backup_tracked` 与 `runtime::reload`；只有恢复成功而加载失败时才回滚，回退文件不在此次操作中清理。回执区分 pending/completed/failed 及 not_committed/committed/rolled_back/unknown；不把请求被接受当作恢复完成。

测试覆盖：固定预览源、损坏输入、活动路径、已有目标、导出竞争、默认与指定源导出、GUI/CLI 忙碌互斥、恢复期间修改、成功恢复、加载失败回滚及二次失败、回执仅执行一次。私有管道验证创建、导出、轮询和重放。恢复测试使用临时数据库及注入的加载函数，未恢复用户工作区；原有 GUI 恢复及存储层回归另行验证。


本次验收结果：控制层 70 项（Everything 环境测试 1 项默认跳过）、GUI 恢复 12 项、存储 67 项、API 11 项、CLI 25 项通过，schema 109 组通过。正式包通过嵌入图标、运行库与 Agent 载荷检查。安装后实际创建并导出备份，校验文件一致、SQLite integrity_check、原回执重放和 Skill 内容一致；恢复只做预览。重启前后 9 个面板、82 个桌面项目及标签组保持一致。证据：`target/cli-backup-live/result.json`、`target/cli-backup-local-update.json` 及 `target/cli-backup-*.log`。未在用户工作区实际恢复，也不据此宣称已模拟所有掉电或设备故障。
