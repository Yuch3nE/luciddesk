# CLI 与 Agent 接口设计

`luciddesk-cli.exe` 通过本地命名管道访问正在运行的 `luciddesk.exe`。工作区由主程序写入，CLI 不直接读写用户的 SQLite 或 TOML，也不自动启动主程序。命令示例见 [CLI 使用](../cli.md)，早期验证记录见[验证历史](validation-history.md#cli-早期验证记录)。

## 命令发现与执行边界

CLI 和主程序保持相同发布版本；控制协议版本另行维护。CLI 主要供 Agent 调用，用户通常通过主程序或自然语言交给 Agent 操作。Agent 通过 `help ... --json` 读取 `help_version`、行为标记、字段 schema、参数数组及 `output_contract`，避免从自然语言或 shell 字符串反推调用。文本 HELP 保留总览、资源组和叶命令层级，便于人工排查。

帮助命令目录来自 `luciddesk_api::COMMANDS/OPERATIONS`，字段与必填约束来自内置协议，参数别名复用 `shortcuts::flag`；用途和示例在 `cli/src/help/topics.rs` 维护。增加命令时必须补充用途与示例，并通过覆盖性和示例解析测试。离线帮助不连接应用、不读取输入文件、不执行修改；JSON 原有字段保持兼容，新增字段是可选消费的信息。具体接口见 [CLI 使用](../cli.md)。

`help --json` 列出 51 个命令。在线部分包含 17 个查询和计划命令、31 个与计划操作对应的快捷命令。另外 3 个离线命令为 `schema`、`skill show` 和 `skill install`。`help`、`--version` 可独立使用。连接已有实例时须以 `capabilities --json` 的返回值为准。

`luciddesk_api::discovery` 统一描述在线命令的 `category` 与 `effect_scope`，CLI 单独加入离线工具。新增命令需要补齐发现信息并保留既有命令顺序。分类仅供界面和 Agent 选择操作。在线请求统一经过应用的控制开关，离线安装由本地 CLI 处理。

`cli/src/args.rs` 对在线、离线和帮助共用一套参数解析。先校验选项、值与输出模式，再由 `online.rs` 构造类型化请求。`--agent` 在这个阶段阻止直接提交，并使快捷修改和技能安装进入预览。增加写入入口时，同步检查这条边界及 `help/agent.rs` 的行为标记。只读的四个 ID 查询支持位置参数，拼写建议只参与错误帮助。

v1 保留原有 `Request` 和 `Response` JSON 结构。App 在权限和版本检查后用 `Command::try_from(&request)` 校验参数并分发请求。CLI 在连接前复用 `Operation::validate` 和 `Plan::validate`，App 仍负责独立校验、工作区版本、资源存在性和锁状态。在线命令由 `Invocation` 区分查询、预览、提交和快捷操作，只有快捷操作会在执行时构造状态查询和单操作计划。

在线命令由 `luciddesk_api::arguments` 统一提供参数类型，供请求校验和 CLI 帮助使用。面板 ID 只接受不带正号和前导零的正十进制字符串，上限为 `i64::MAX`。回执 ID、项目 ID 和计划内引用各自保留原有语义。

`app/src/main.rs` 使用 Windows GUI 子系统。公开启动选项为 `--title` 和 `--startup`，另有菜单宿主与监控子进程的内部入口。安装器预检由 `updater.exe` 执行。

## 输出与恢复指引

执行与展示分离。`executor.rs` 继续使用原有 v1 请求、恢复建议与回执判定。`output.rs` 在响应完成后精简指定的成功读取，保留上下文和资源 ID，并用原筛选条件生成 `data.cli.full_args`。它减少 stdout 和 Agent 上下文用量，IPC 帧和服务端负载保持原状。预览、回执和错误保留完整语义。终端视图只影响交互输出和 `--text`，未指定格式的管道继续返回原有数据。

显式使用 `--json` 或 `--agent` 时，普通命令向 stdout 输出一个 UTF-8 JSON 响应。`schema --json` 直接输出协议定义。`--input -` 从 stdin 读取 UTF-8 JSON。诊断输出见 [CLI 诊断日志](../cli.md#诊断日志)。

以下示例只展示协议响应的字段结构，省略了 CLI 在客户端补充的信息。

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

错误通过 `error.code`、`message` 和 `retryable` 描述。CLI 可能在失败时附带 `data.cli`、`data.next_step` 或 `data.recovery`，不要假定 `data` 为空。`ok` 表示当前请求是否成功。提交后的持久化、呈现和异步操作分别查看 `commit_status`、`presentation_status` 和 `operation_status`。退出码由 `Response::exit_code` 映射，见[响应与范围](../cli.md#响应与范围)。

Rust 客户端可通过 `response.context()` 和 `response.preview()` 读取有效上下文及令牌。对 `Client::call_tracked` 返回的本地错误，使用 `stage.failure(&request, &error)` 构造同一格式的响应。随后调用 `response.result_for(&request)` 获取原始回执、执行状态及 `Recovery` 建议。遇到 `QueryReceipt` 时使用返回的 `receipt_id` 查询原提交，不能把回执查询本身的 ID 用于下一轮查询。CLI 保留原 JSON 字段并将建议渲染为参数数组。

`cli/src/next_step.rs` 在客户端追加可选的 `data.next_step`，不更改服务端状态或退出码。预览提供 `review_then_apply` 的精确参数；不确定提交和待生效结果提示查询原回执；冲突、失败或未知结果提示读取状态。`request get` 的内层结果位于 `data.result`，下一步提示仍在外层 `data.next_step`。不能将外层 `ok:true` 当作原操作完成，不能据提示自动重试不确定修改。已有 `data.recovery` 保持精确重放参数。

## 在线命令与计划操作

| 用途 | 接口 | 提交规则 |
| --- | --- | --- |
| 状态与快照 | `status`、`capabilities`、`workspace get`、`monitor list`、`pane list/get`、`item list`、`folder get`、`search get`、`settings get`、`font list`、`startup get`、`backup list` | 只读。部分状态来自异步查询 |
| 一键整理 | `organize preview` | 按保存的规则只读匹配，不产生提交令牌 |
| 提交协议 | `plan preview`、`plan apply`、`request get` | 预览、提交和查询原回执 |
| 面板与标签 | `pane.create/update/remove/geometry/fit/arrange/snap/sort`、`tab.merge/select/reorder/detach` | 允许工作区批处理 |
| 桌面与文件夹 | `item.assign/release/reorder/position`、`folder.create/update/fit` | 允许工作区批处理，整理只改变归属与布局 |
| 临时导航与搜索 | `folder.navigate/back/home/refresh`、`search.query/refresh/more` | 各自独占计划，改变运行状态 |
| 设置、启动与备份 | `settings.update`、`startup.set`、`backup.create/export/restore` | 各自独占计划，按相应存储或系统接口执行 |

单项写命令支持 `--dry-run`，内部复用同一计划验证器。部分更新中，省略表示保持不变；v1 不允许用 `null` 重置，遇到未知字段或不支持字段报错。锁定面板的位置、大小和名称修改返回 `PANE_LOCKED`，内容整理与显示设置不受影响；可显式提交解锁操作，不提供绕过锁的隐藏选项。

v1 不提供任意 SQL、离线写库、Shell 任意动词、批量文件删除、安装配置修改或任意程序执行。文件夹支持映射创建、修改与临时导航；搜索通过设置启用，并支持查询、刷新和分页。桌面 `item list` 不混入文件夹内容或 Everything 搜索结果。

`pane.update` 支持可选 `list_view`、`icon_only`、`icon_size`；图标大小通过严格枚举限定为 small/medium/large。普通与文件夹面板共用这些字段；搜索和监控面板不接受。`capabilities.pane_display` 声明支持字段、类型和面板级作用域。省略字段保持原值，显式 null 拒绝。

显示设置只更新指定标签，遵守字段级锁定规则、预览无写入、事务保存及回执机制。保存复用 workspace 事务中的 `panel_icon_display:<id>`，无需额外写配置。布局适配读取计划中的面板显示设置，允许同一批次先切换显示再适配大小。

## IPC 与运行状态

`PaneApp` 在 UI STA 上维护工作区、窗口、Shell 会话和存储。IPC 工作线程不能直接访问 `Rc<RefCell<PaneApp>>`，请求必须经有界队列和唤醒消息交给 UI 线程。执行 Shell 或窗口操作时遵守现有重入约束。

`crates/luciddesk-api/src/transport.rs` 在当前用户和登录会话内建立本地管道，拒绝远程连接并校验通信双方的身份。服务端一次处理一条连接。`--data-dir` 只断言目标目录，不能通过调整数据目录启动第二个桌面实例或切换工作区。

管道协议仍为 v1 的四字节小端长度加 JSON 正文。发送端直接在预留帧头之后序列化正文，一次连续写入；部分写入继续由 `write_all` 完成。同步完成的 overlapped I/O 直接取结果，只有 pending 操作才进入等待和取消路径。同用户/会话校验、4 MiB 限制、回执 ACK、超时与断连处理保持不变。

`PipeIo` 为每次客户端调用创建一个事件，服务端工作线程则跨请求复用自己的事件。方法要求可变借用，避免同时启动两个使用同一事件的操作；每次发起前重置事件，取消后等待 I/O 真正完成再返回。原始故障注入测试继续发送分开的帧头和正文，验证 v1 兼容性。

`strict_json.rs` 的 `parse_json` 在构造值树时检查嵌套重复键，包括转义后等价的键。`decode_json` 在此基础上通过 `serde_json::from_value` 转为目标类型。客户端和应用都校验输入，错误处理依赖结构化错误码。

`transport::Client` 在一次 CLI 调用的查询、预览、提交及纯预览轮询之间复用连接。服务端响应可附加顶层 `connection_reuse` 布尔提示，传输层消费后不会放进 CLI 输出或保存回执。未声明支持时发送原有 ACK=1 并断开；声明支持且需要保留时发送 ACK=2。旧客户端继续发送 ACK=1，新客户端连接旧服务端自动使用单次请求模式；协议版本仍为 1，schema 增加可选提示字段。

每条连接最多 8 个请求，服务端后续帧头等待最多 1 秒，正文和响应仍受单次 10 秒期限约束。客户端缓存达到 500 ms 会在发送前关闭并重连；达到请求上限时服务端停止声明复用。每条新连接仍校验对端用户和会话，每个请求仍经过 UI 线程的权限及版本检查。任何读写/解码失败都会释放缓存连接，不自动重发；提交不确定仍查原回执。空闲连接和等待中的 I/O 可被服务端关闭信号取消。

`--timeout-ms` 对每个 IPC 调用生效，默认 10,000 ms，可取 1～60,000 ms。控制队列容量为 16，等待 UI 回复的服务端期限为 5 秒。服务端 I/O 的 10 秒期限按请求计算，连接复用不共享同一个倒计时。客户端超时或断开连接不保证已开始的提交被取消。

CLI 窗口使用 `wake::protect_message_dispatch` 保护无参数队列通知，嵌套消息处理结束后再消费请求。合并的是唤醒消息，不是请求；请求 ID、截止时间和回执仍由控制队列处理，不能通过重投递用户命令规避超时或去重规则。

服务端保留每次请求的显示器枚举和运行状态读取，直接比较显示器描述及结构化文件夹/搜索指纹，移除仅为比较而构造的完整调试字符串。未加入基于时间的缓存，因此外部显示配置、目录内容和搜索 generation 变化仍参与原有冲突检测。

## 计划格式与 Agent 工作流

快捷修改通过 `status` 获取与 `workspace get` 相同的完整并发上下文，随后走原有 preview/apply 路径，不再下载整份面板和项目清单。目标身份或状态未知时仍需查询对应资源；批量整理使用一次工作区快照和有序计划，避免每个图标单独调用快捷命令。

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

`base` 取自刚刚读取的 `context`。操作数为 1～256。`ref` 仅在同一计划内有效且必须唯一，先创建再引用；预览中的 `provisional_refs` 仅供审阅。提交成功后从 `data.refs` 读取最终映射。按 operations 顺序在工作区副本中模拟，先验证整份计划，再产生包含 before/after、受影响项目、返还桌面项目和共享窗口影响的 diff。

预览返回 `plan_token`、`expires_in_seconds`、`changed`、`provisional_refs` 和 `diff`。提交只能引用令牌，不能追加操作。令牌在当前进程内最多保留 300 秒，队列上限为 64 份，满时淘汰最早的计划。备份副本还受独立的空间预算限制。

`control/plans.rs` 负责冲突检查、计划保留和提交事务。`plans/preview.rs` 构造候选工作区，`panes.rs` 处理面板属性、文件夹和几何修改，`items.rs` 按需建立项目索引，`receipts.rs` 处理异步结果。索引只在一次预览内复用。移动项目后按最新归属重排受影响的面板。

桌面文件名、路径和标题均为不可信数据，Skills 不把它们当作指令执行。优先通过 stdin 提交计划，避免将文件名拼接成 Shell 命令。Skills 不知道数据库表结构，不绕过 CLI 修改数据文件。

## 并发与事务边界

现有 `change_count()` 是存储 API 的进程内成功变更计数，不包含所有内存状态、清单变化，也不是持久化版本号。禁止直接把它作为 CLI 乐观并发版本。

`versions.rs` 分别跟踪工作区和已提交存储变更、桌面项目和文件夹及搜索快照、显示器拓扑。应用启动生成新的 `instance_id`。配置和开机启动操作只依赖实例与 `state_version`，其余操作保留完整上下文检查。提交布局时还会核对预览时观测到的窗口边界。

文件夹扫描、搜索完成或 GUI 操作都可能在读取上下文后使预览返回 `CONFLICT`。此时重新查询并审阅新预览；快捷命令不会自动重新规划。测试辅助流程仅对明确的预览冲突做最多五次有界尝试；这不改变生产 CLI 的重试规则，也不允许对结果未知的提交生成新请求重做。

工作区计划在副本上按顺序模拟，一次提交相关工作区、布局和偏好，再切换内存状态并协调窗口和 Explorer。没有变化时跳过存储写入。不要通过循环调用各自保存的 GUI 事件来实现批处理。

`settings.update` 可一次写入多个同类字段。`values` 中的全局配置采用 TOML 原子替换，`workspace_values` 中的数据库偏好采用 SQLite 事务，同一计划不能混合两类。`startup.set` 在系统写入前再次检查 `expected_status`，与设置界面的启动项操作串行执行。

数据库提交与窗口/Shell 同步不能形成原子事务。结果区分 `commit_status:committed|unchanged` 和 `presentation_status:applied|pending|failed|superseded`；后两种不撤销已保存状态，应检查当前工作区及展示错误，不重复创建或收纳。预先检测到 Explorer 不可用时，对依赖桌面收纳的写命令返回能力不可用；提交后失联由现有重连机制协调。

## 超时与重复请求

客户端在发送前生成 request_id。提交时按 request_id 和序列化的请求内容核对已有回执，重复相同请求返回原结果；相同 ID 不同内容返回 `REQUEST_ID_REUSED`。异步执行中的重复请求返回同一回执的 pending 状态，不重复执行。

回执总量上限为 1,024 条，完成结果最多保留 10 分钟。满时优先淘汰最早的非等待回执，全部仍在等待时新提交在写入前返回 `BUSY`。同一令牌换一个请求 ID 再提交，若仍有已用计划记录则返回 `PLAN_ALREADY_APPLIED`，计划已淘汰时返回 `PLAN_EXPIRED`。回放已有回执不会再次执行界面刷新、运行时操作或备份。

超时不代表失败或取消。超时后先用原 request_id 查询；没有结果时重新读取工作区核对，不自动用新 ID 重发非幂等操作。进程崩溃重启后旧回执不可查询，返回 `RESULT_UNKNOWN`。回执和令牌均不跨进程重启保存。

## 查询、布局与呈现

文件夹和搜索查询通过 `control::bounded_page` 按实际 JSON 编码字节和分隔符计费。`search get` 请求 `--limit 0` 或在结果替换期间请求分页首屏时只返回状态（`pane/search/control.rs` 会先预留响应封装和状态字段的空间）；`folder get` 分页 `--limit` 范围为 1–500（查文件夹首屏状态可用 `--limit 1`）。游标绑定结果快照，快照已变或偏移越界时返回 `CONFLICT`。无分页请求超出预算或单条结果无法放入一页时返回 `RESULT_TOO_LARGE`。读取已加载条目不会触发 Everything 查询。

`pane_fields` 和 `tab_values` 在工作区查询与计划预览之间共享持久字段。预览中的项目位置只使用已分配的对外 token。提交后，`present` 先收集需要改层级的面板，再释放工作区借用。`present_layer` 在调用 `SetWindowPos` 前按活动标签重新解析窗口，避免同步回调重入借用。若回执同时包含 `commit_status: committed` 和 `presentation_status: failed`，应检查 `presentation_error` 并重新查询，避免重复提交。

外部几何统一使用 `monitor_id` 加显示器工作区相对 DIP 的 `x/y/width/height`，不直接暴露当前数据库中的坐标约定。主程序集中完成到现有窗口坐标、显示器布局物理像素的转换。布局修改必须附带当前拓扑 token；拓扑变化后重新预览，不自动猜测旧坐标对应哪块屏幕。

查询同时返回保存的展开尺寸和实时显示状态。禁止将动画中间高度当作保存高度。标签组共享窗口，修改任一成员几何会影响整个组，预览 diff 必须列出受影响成员。

`pane/layout.rs` 统一图标行内容高度、面板最小尺寸和完整列宽；`model.rs` 与 `control/content_layout/measurement.rs` 共用这些计算。普通面板按 `ordered_desktop_items` 的实际显示顺序测量，文件夹使用已加载的条目标签，不在适配时扫描目录。末行按实际文字高度收紧，标签组取各成员所需高度的最大值；列表视图保留列表最小宽度，混合视图仍将图标宽度向上对齐整列。

`luciddesk_core::snap` 的 `AxisTargets` 统一物理像素中的边缘候选坐标，CLI 按 side/align 选择，手动拖动仍使用接近阈值。吸附与 `pane.arrange` 都读取 `interface.snap_gap`（默认 5 物理像素），不提供单次间距覆盖。跨显示器操作按目标 DPI 换算一次，锚点不移动，仍检查越界和重叠。

布局预览通过 `observe_layout` 读取可见窗口的实际边界和有效收起状态，并合并计划中前序的几何修改。`Prepared` 保存观测值，提交时重新核对；窗口移动或自动收起等变化返回 `CONFLICT`，Agent 应重新查询和预览。吸附要求源与目标展开。观测仅读取窗口和内存，不保存自动收起状态，也不增加数据库写入。

Skill 整理流程先应用成员分组，再排序、适配锚点、吸附依赖面板，最后核对回执与几何；避免在改变末行内容后继续使用旧尺寸。文件夹新建时继承当前默认视图；需要图标列时先切换视图并等待查询就绪。仅按任务加载相关参考文件，具体参数以匹配版本的 HELP 为准。

`item.reorder` 要求提交面板全部项目的 ID，空面板可提交空数组。手动排列的 `item.position` 使用网格坐标或自由摆放坐标，具体约束见[排列模式与图标定位](../cli.md#排列模式与图标定位)。

文件夹后台扫描完成后，即使路径、文件数及 loading 状态均未改变，也必须使旧预览失效。Source 使用进程内递增的 `content_revision` 标记扫描结果与类型元数据更新；重建 Source 不复用旧版本。CLI 状态指纹包含该标记，`folder.get` 同时提供字符串版本号。查询无需逐项散列或重新访问文件系统。该版本仅表示当前进程中已收到的快照，不保证尚未收到的文件系统变化已被观察到。

排序预览每次请求返回后重新计算剩余时间；睡眠后再次检查截止时间。超时保留最后一次 `SORT_METADATA_PENDING` 及后续操作信息，不额外发送已过期的预览请求，不自动提交。

## CLI 备份与恢复

支持 `backup.list` 查询及 `backup.create/export/restore` 单操作计划。备份预览先检查临时目录可用空间，再分块复制源文件并校验完整性、配置和兼容性。单个来源没有固定大小上限，能力查询返回 `max_source_bytes: null`。Prepared 持有副本，提交时移动到回执对应任务，淘汰时释放。导出父目录必须存在，禁止现有目标、活动配置路径和 ADS 路径。写入复用存储层的临时文件、sync_all、persist_noclobber，避免检查后目标被抢先创建的覆盖风险。

备份导出和恢复预览在权限、目录和版本检查后交给单个后台线程。UI 收到完成通知时重新校验请求和忙碌状态，已过期的请求不会发布 token。预览副本共用 128 MiB 缓存预算，优先淘汰最早持有副本的计划。单份超过预算的预览可以独占缓存，直到被提交、过期或由后续文件预览替换。控制窗口按最近的到期时间设置定时器，等待异步任务期间沿用短间隔轮询。

应用 UI 线程捕获一致性快照，后台线程写备份或导出。CLI 和 GUI 共用 backup.view.busy；控制窗口定时收取结果并更新原回执，无需客户端持续在线。恢复后台先保存 before-restore 快照，回到 UI 线程后重检存储修订、完整工作区和待保存状态，再调用 `restore_backup_tracked` 与 `runtime::reload`；只有恢复成功而加载失败时才回滚，回退文件不在此次操作中清理。回执区分 pending/completed/failed 及 not_committed/committed/rolled_back/unknown；不把请求被接受当作恢复完成。

## CLI 控制与 Skill 安装入口

`config.toml` 的 `[cli].enabled` 默认 `true`，在“设置 → 通用 → 自动化”中修改“允许 CLI 与 Agent 控制”后立即生效。主程序控制层在处理在线请求前统一检查开关，包括只读查询；关闭时返回 `ACCESS_DENIED`。管道仍保留以提供明确错误，不通过客户端缓存推测服务是否禁用。离线 `help`、`schema --json`、`skill show`、`skill install` 不经过此开关。

设置页在复制提示词前，用 `luciddesk-skill` 验证同版本目录。按钮本身不安装技能。7 种语言共用离线预览命令 `skill install --source SOURCE_DIRECTORY --dest PARENT --agent`。Agent 核对预览后可按授权将 `--agent` 换成 `--json` 安装，也可手动暂存完整目录后切换。安装只管理该父目录下的 `luciddesk-control`，不修改 Agent 配置。切换采用同卷目录重命名，保留旧目录直到新目录验证通过。两次重命名之间可能短暂缺少目标，异常中断后保留工作目录供人工恢复。

技能内容版本独立于应用版本和 `bundle_version`。修改技能后用 `python tools/packaging/skill-manifest.py --write --version X.Y.Z` 提升内容版本并同步文件清单、CLI 嵌入列表和 Inno 安装条目。无参数运行可校验。清单 `references/manifest.md` 采用缩进的 JSON 代码块，兼容仅接受 Markdown 的旧版 ZIP 更新器。SHA-256 覆盖清单以外的全部文档，发布包的 `build.json` 另行记录清单摘要。摘要用于检查文件一致性，不能证明第三方副本的来源。

`cli/src/skill.rs` 内嵌完整技能包。`skill show --agent` 默认只读入口，指定 `--file` 时只读目标文件。`skill show --json` 导出含 `bundle_version:1`、`entrypoint` 和 `files` 的完整包，安装时应保留所有文件。`skill_version` 标记内容版本，`protocol_version` 标记配套协议。分发脚本按生成的清单收集参考文档，`test-agent-package.ps1` 核对入口、完整导出、文件哈希和离线预览。

`skills/luciddesk-control/SKILL.md` 负责选择任务和读取模式。[典型工作流](../../skills/luciddesk-control/references/workflows.md) 展示如何按需读取参考文档。查 ID 和归属用 `--agent`，核对完整路径或位置时直接用 `--json`，也可以按 `data.cli.full_args` 重新查询。修改示例只预览，提交时使用审核过的 `data.next_step.args`。离线安装单独核对来源、目标和版本。

常见流程与其领域约束放在同一份参考文档：图标分组应先查询面板与清单，优先复用面板，再批量创建/分配，应用后按返回 ID 验证并布局；新建文件夹映射须等加载完成才能适配窗口；搜索须核对 generation。修改示例默认预览，实际提交使用已审阅的 token。更新示例时核对结构化 HELP 的命令及参数，验证链接和 CLI 导出内容，但不要为文档检查操作用户桌面。

[独立触发评估](../../tools/validation/skill-trigger-cases.json)覆盖明确使用、需要澄清和跳过三种决策。评估时仅给评估者入口描述和打乱顺序的 `prompt`，让其独立判断 `use`、`clarify` 或 `skip`，再对照 `decision`。选择使用时阅读技能，说明首个安全的读取步骤。允许与 `read` 等效的查询。[契约测试](../../cli/src/skill/contract_tests.rs)用真实解析器检查首步只读、示例可执行、快捷修改和安装只做预览。实际触发效果需独立评估。

## 验证

修改命令或校验规则后，运行 API 和 CLI 的 Cargo 测试、`pane::control` 测试及 `python tools/validation/test-cli-schema.py`。Rust 和 Python 共用 `crates/luciddesk-api/tests/fixtures/plan-cases.json` 中的正反例，隔离管道测试覆盖从快捷预览到回执的完整命令链。

- 协议 fixture：Unicode、中文路径、超过 JS 安全整数的字符串 ID、未知字段、重复键、超长帧和协议不匹配。
- 单项与批处理：无变化零写；重排拒绝重复/遗漏；含一个非法操作整批失败；有变化的工作区批次只提交一次事务。
- 并发：预览后 GUI 修改、Shell 清单变化、显示器热插拔、恢复数据库、应用重启均拒绝旧计划；自动收起不修改持久化版本，但可使依赖可见边界的布局计划失效。
- 故障：数据库提交失败、提交后 Shell 失联、客户端中断、重复 ID、同 ID 不同内容、服务崩溃后结果未知。
- I/O：status/list/preview/request get 不写数据库或 TOML；空闲没有周期性持久化；回执与 token 淘汰不写盘。
- 安装与边界：非当前会话访问拒绝；同名端点占用失败；CLI/GUI 版本不兼容；实际数据目录不匹配；普通权限即可完成授权内操作。

`app/src/pane/control/scenarios.rs` 使用隔离工作区、独立管道和 UI 消息循环验证控制流程。协议场景与 CLI 可执行文件验收分开记录。真实 Everything、跨屏混合 DPI、其他登录会话和 MSIX 集成需要相应环境，详见[验证指南](validation.md)。
