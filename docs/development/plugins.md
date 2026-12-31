# 插件开发指南

插件功能仍在开发中：默认发行包不带插件。加载插件后，主程序设置导航显示独立的“插件”分组，包含插件管理和各已启用插件的设置页。

`luciddesk-plugin-api` 和 `luciddesk-plugin-host` 的包版本继承工作区版本（当前 **0.35.0**）；C ABI **1**、JSON 协议 **1** 独立维护，包版本变化不表示协议发生变化。插件自身的包版本独立声明，系统监控插件当前为 **0.1.0**。接口仍处于开发预览阶段；当前默认发行包不附带系统监控插件。较早的试验 DLL 缺少协议版本和能力清单，需要重新构建，不会被静默当作兼容插件使用。C ABI 保持不变；插件设置页通过 `settings-page.v1` 能力接入主程序设置窗口，页面按插件 ID 路由。

## 1. 宿主和插件的职责

| 宿主 | 插件 |
| --- | --- |
| 发现 DLL、校验 ABI/清单、按 ID 路由、结束资源生命周期 | 导出入口、声明身份与能力、实现操作 |
| 面板 HWND、标题栏、DPI、材质、位置、缩放、折叠、层级 | 面板内容、图表、内容交互和后台采集 |
| 设置窗口、独立插件导航组、统一控件、DPI、焦点、滚动和交互 | 设置页描述、选项值、动作处理及配置保存 |
| 当前语言、字体和独立配置目录 | 配置文件的格式、默认值、校验、读写，功能内部状态 |

**能够加载不等于自动拥有 UI。** 通用注册表可以加载任何合法插件并按 ID 调用；`settings-page.v1` 提供通用的插件设置页；`system-monitor.v1` 接入监控面板。新面板功能需要定义能力协议并增加对应宿主适配器。仅声明一个未知能力不会自动创建设置页或面板。当前接口没有通用的任意 HWND 注册、菜单注入或跨插件配置存储服务。

源码入口：

- [ABI、协议类型及公共调用辅助函数](../../crates/luciddesk-plugin-api/src/lib.rs)
- [C/C++ 头文件](../../crates/luciddesk-plugin-api/include/luciddesk_plugin.h)
- [通用运行时](../../crates/luciddesk-plugin-host/src/runtime.rs)及 [Windows 加载边界](../../crates/luciddesk-plugin-host/src/native.rs)
- [主程序偏好与语言桥接](../../app/src/plugins.rs)
- [最小 Rust DLL 示例](../../crates/luciddesk-plugin-api/examples/minimal.rs)
- [监控插件实现](../../plugins/system-monitor/src/lib.rs)
- [监控能力专题](system-monitor.md)

### 分层与状态所有权

```mermaid
flowchart TD
    App[应用桥接：语言、配置路径、启用偏好] --> Host[plugin-host：发现、状态、路由、诊断]
    Adapter[能力适配器：设置入口通知、监控窗口与子进程] --> App
    Host --> SDK[plugin-api：C ABI 与 JSON 协议]
    Plugin[插件：设置页描述、业务配置、采样、绘图] --> SDK
```

- `plugin-api` 不依赖加载器、窗口或工作区；插件只依赖 SDK，不依赖宿主实现。
- `plugin-host::Runtime` 拥有已安装清单、DLL 路径、配置状态和错误，不读取应用偏好、不创建窗口、不记录全局日志。调用方读取 `take_diagnostics`，决定如何呈现或记录错误。
- `app/src/plugins.rs` 持有 UI 线程自己的运行时，从用户数据目录的 `plugins/config.toml` 读取启用策略，再把禁用名单、插件配置根目录及当前语言交给它。运行时不可 `Send` / `Sync`，避免全局函数表与插件线程局部状态属于不同线程。
- 能力适配器负责关闭自身窗口、子进程等宿主资源，再请求禁用插件。通用运行时不依赖 `system-monitor` 的 ID、窗口类型或进程协议。

运行时区分三个状态：`Ready` 允许能力查询和调用，`Disabled` 保留清单并阻止调用，`Faulted` 保留清单和错误并阻止调用。用户的启用偏好与运行状态分别保存：启用偏好为真不代表配置加载成功，`supports` 只返回可用能力。

发现阶段仅调用入口和 `manifest`，不打开配置。随后应用启停策略，只有启用、声明 `config.v1` 且宿主已提供配置目录的插件才接收 `config_open`。配置错误会尝试 `shutdown`，只将该插件置为 `Faulted`，不会让应用初始化失败，也不会妨碍其他插件。`Runtime::installed()` 和应用层的 `plugins::snapshots()` 提供配置错误和 DLL 路径，`plugins::installed()` 只返回清单。修复配置后可禁用再启用，或重新加载应用配置；清理失败时，必须先成功重试清理，才能再次打开配置。

重新加载配置时，已打开配置的插件先接收 `shutdown`，成功后才再次接收 `config_open`；切换配置根目录也遵循该顺序。清理失败时保留错误状态并阻止新配置打开，重试成功后再恢复；其他插件仍可独立调用。

配置入口和清单由运行时管理，不能通过普通 `request` 替换。业务操作错误原样返回，不自动禁用插件。重复成功的禁用、启用或 `shutdown` 不会重复创建或销毁资源；正常 `shutdown` 后再次调用会按需重新打开配置。运行时不在 `Drop` 中访问 COM，应用必须在图形及 COM 环境结束前显式调用 `shutdown`。

## 2. 发现、身份和版本

首次需要插件时，宿主枚举 **EXE 同级 `plugins` 目录的顶层 `.dll` 文件**，按路径排序后加载。不递归、不搜索工作目录或 PATH。重命名 DLL 不影响身份，身份以清单 `id` 为准。依赖项按 DLL 所在目录和 Windows 系统目录解析。将需要导出插件入口的 DLL 放在此目录；辅助 DLL 也可能被枚举，缺少入口时会记录拒绝加载的诊断。

发现结果在当前进程内固定，添加、移除或更换文件后需要重启。缺少目录是正常状态；文件损坏、位数不符、入口缺失、ABI 不符和无效清单会记录诊断并跳过该文件，不阻止其他插件。仅枚举顶层文件，忽略目录。相同 ID 的第一个有效清单保留，即使其后续配置失败，后面的重复 ID 也不会接管身份；重复文件不注册、释放该次 DLL 加载引用并记录诊断。不要同时部署同一插件的多个版本。

宿主先调用导出入口，再调用 `manifest`：

```json
{"op":"manifest","language":"zh-CN"}
```

响应示例：

```json
{
  "id": "system-monitor",
  "name": "系统监控",
  "version": "0.1.0",
  "protocol_version": 1,
  "capabilities": ["system-monitor.v1", "config.v1", "settings-page.v1"]
}
```

- `id`：1–64 个 ASCII 字符，以小写字母开头，只含小写字母、数字、点和连字符；用于路由，应保持稳定。
- `name`：非空显示名称；可参考请求中的语言返回，发现时的名称只是清单快照。
- `version`：非空插件版本字符串，推荐 SemVer；宿主不以它替代 ABI/协议校验。
- `protocol_version`：必须与宿主支持的 JSON 协议版本相同。
- `capabilities`：能力标识列表，空列表合法；每个标识非空。能力版本属于标识的一部分，例如 `example.echo.v1`。

`manifest` 和导出入口不得启动线程、创建窗口、读取用户配置或建立需要显式关闭的资源。资源应在后续能力操作中创建。

## 3. C ABI

插件与主程序都可以用 Rust 编写，但 DLL 边界不传递 Rust `String`、`Vec`、trait 对象、引用或枚举。通用接口只传递 C 布局字段、函数指针和借用的字节区间。

导出符号必须精确为 `luciddesk_plugin_v1`，使用 `extern "C"`：

```rust
#[unsafe(no_mangle)]
pub extern "C" fn luciddesk_plugin_v1(version: u32) -> *const PluginV1 {
    if version == ABI_VERSION { &API } else { std::ptr::null() }
}
```

`PluginV1` 包含 `abi_version: u32`、`struct_size: u32` 和可为空的 `invoke` 函数指针。发布的插件必须提供非空 `invoke`。表和函数地址必须一直有效。宿主只读固定表头，确认版本和长度后才读取函数指针；较大的兼容表可被接受，较短的表会被拒绝。

```text
invoke(context, request_ptr, request_len, reply, user) -> int32
reply(user, response_ptr, response_len)
```

ABI 不匹配时入口返回空指针。新增不兼容 ABI 时升级 ABI 常量与入口符号；不要改变 v1 已有字段含义或位置。

## 4. 调用、错误和内存

- 请求、响应均为 UTF-8 JSON，不附带 NUL 终止符，长度以字节计算，上限均为 **8 MiB**。
- 一次调用必须在返回之前同步调用 `reply` **恰好一次**，即使响应只是 `null`。回调不能在后台线程或调用返回后执行。
- 返回 `0` 表示成功，响应是操作定义的 JSON 值。
- 返回 `-1` 表示失败，响应固定为 `{"code":"...","message":"..."}`。其他返回码属于协议错误。
- 请求内存属于宿主，只能在调用期间读取。响应内存属于插件，宿主在同步回调中将其解析为自己的 JSON 值，插件可在回调返回后释放响应缓冲区。谁分配谁释放。
- `user` 是宿主的不透明回调状态，插件只能原样传回，不得解引用或保留。
- 宿主在请求中写入当前 `language`；能力操作可增加 `font`、主题、尺寸或业务参数。请求必须是 JSON 对象，包含非空字符串 `op`；不符合时返回 `BAD_REQUEST`。

SDK 提供 `serve_json`，负责解析、响应和捕获 Rust unwind；`call_json` 在同步回调内直接将响应解析为宿主拥有的 JSON 值，不保留插件的字节缓冲或额外复制整份响应；同时验证回调次数、大小、返回码及 JSON。推荐插件复用这些函数。`serve_json` 产生 `BAD_REQUEST`、`PANIC`、`RESPONSE_TOO_LARGE`；宿主协议异常使用 `INVALID_RESPONSE`。业务错误应使用稳定的机器可读 `code`，例如 `UNSUPPORTED_OPERATION`、`NOT_FOUND`，`message` 用于诊断。

进程内 DLL 具有与宿主相同的权限，ABI 校验不构成沙箱。悬空指针、越界写入、原生访问违例或 `panic=abort` 无法由 `catch_unwind` 隔离。不要加载不可信插件；后台线程不得持有宿主指针。

## 5. 线程与退出

宿主在 UI 线程同步调用插件。插件不要在调用中泵送消息或反向重入宿主；耗时采样放在插件自己的后台线程，用短操作读取快照。宿主提供的 COM 绘制接口受调用线程约束，不能移到后台。

`shutdown` 是通用必需操作，成功返回 `null`，应可重复调用并在没有创建资源时成功。它必须停止并等待工作线程、释放绘图及其他线程相关资源，不能仅发出退出信号就返回。

正常退出时宿主先关闭面板，再在 COM/图形环境结束之前对已使用的插件发送 `shutdown`；只读取过清单且未执行资源操作的插件无需清理。已注册的 DLL 会固定到进程结束，不支持热卸载。固定发生在配置操作之前，`config_open` 或 `shutdown` 失败也不卸载 DLL，以免原生后台代码仍在运行。只有入口、ABI、清单或重复身份拒绝会释放加载引用。进程崩溃或强制结束不保证收到 `shutdown`，必要配置应通过正常设置操作及时保存，不能依赖退出回调。

## 6. 主程序中的插件设置分组

插件在清单中声明 `settings-page.v1`，即可在主程序设置窗口的“插件”分组中贡献一个设置页。分组位于软件自带设置项之后，先列出“插件管理”，再按已安装插件 ID 的稳定顺序列出可用设置页。未安装、禁用或初始化失败的插件不会贡献设置页。管理页仍列出已发现但被禁用或配置失败的插件，可查看状态和切换启停。

插件页面按字符串 ID 路由，不占用内置页面的数字编号。SDK 设置页示例 `example.settings` 与系统监控插件使用同一个通用宿主渲染器，无需为每个新插件增加布局代码。只有面板等业务能力仍需要对应适配器。插件数量较多时，导航组与右侧内容区分别滚动；滚轮、滚动条和键盘焦点均保持各自的可见范围。禁用当前插件或重新加载后其页面不可用时，设置窗口返回插件管理页。

| 操作 | 请求字段 | 成功响应 |
| --- | --- | --- |
| `settings` | 当前 `language` | SDK `Page`，包含 `description` 和 `items` |
| `settings_action` | 当前 `language`、不透明 `action` JSON | `null`；插件自行校验、处理动作并保存配置 |

`Item` 使用 Serde 外部标签格式：

| JSON 形态 | 含义 |
| --- | --- |
| `{"Section":"标题"}` | 小节标题 |
| `{"Toggle":{"title":"...","description":"...","selected":true,"action":{...}}}` | 开关 |
| `{"Toggles":{"title":"...","values":[["标签",{...},true]]}}` | 紧凑开关组 |
| `{"Choices":{"title":"...","values":[["标签",{...},true]]}}` | 选项组 |
| `{"Dropdown":{"title":"...","values":[["标签",{...},true]]}}` | 下拉单选，绑定当前值和插件动作 |
| `{"Reorder":{"title":"...","values":[["标签",{...},null]]}}` | 编号排序列表；每项的上移、下移动作为可空值，空值表示到达边界 |
| `{"Button":{"title":"...","label":"按钮","action":{...}}}` | 操作按钮 |

插件只描述页面内容，不创建独立设置 HWND，也不嵌入原生子窗口。宿主统一负责布局、材质、字体、缩放、焦点、滚动和控件交互。`action` 原样发送回贡献该页面的插件，宿主不解释插件内部动作；插件对字段、值和持久化进行校验。成功后宿主重新读取页面，并通过对应业务能力适配器同步运行状态。系统监控由此更新监控子进程，不把业务配置写入主配置或工作区数据库。

`settings` 应从插件当前内存配置和快照生成描述，不在 UI 调用中执行耗时采样或泵送消息。错误显示在当前页面，失败的动作不得覆盖已保存配置。当前协议没有独立对话框或窗口通知端点。

实现入口：[通用插件页面渲染与动作路由](../../app/src/pane/settings/plugin_content.rs)、[设置导航分组](../../app/src/pane/settings/layout.rs)、[监控设置描述与动作](../../plugins/system-monitor/src/settings.rs)、[独立设置页示例](../../crates/luciddesk-plugin-api/examples/settings.rs)。

## 7. `system-monitor.v1` 能力参考

宿主用 ID `system-monitor` 和能力 `system-monitor.v1` 共同选择适配器。

| 操作 | 请求的主要字段 | 成功响应 |
| --- | --- | --- |
| `devices` | 无 | `{"devices":[[["net-id","Ethernet"]],[],[]],"gpu_aliases":{}}`；`devices` 三组依次为网络、磁盘、GPU 设备列表，每组每项为 `[id,name]`，`gpu_aliases` 是旧/别名 GPU ID 到规范 GPU ID 的映射对象 |
| `inventory` | `devices`（与上一行同结构），可选 `gpu_aliases`（字符串键值对象，缺省为空映射） | `null`；更新主进程插件实例中的设备清单与 GPU 别名映射（`gpu::set_aliases`），不启动采样 |
| `client_new` | 无 | 不透明 `u64` 客户端 ID |
| `tick` | `id, visible, options` | 是否需要重绘的布尔值 |
| `client_drop` | `id` | `null` |
| `drawing_new` | `font` | 不透明 `u64` 绘图 ID |
| `paint` | `id, options, font, dark, ink, bounds` | `null` |
| `drawing_drop` | `id` | `null` |
| `shutdown` | 无 | `null` |

`client_new`、`drawing_new` 及后续采样/绘图调用只在监控子进程执行。`client` 和 `drawing` 的 ID 仅在创建它们的进程中有效，不能跨进程使用、当作持久面板 ID 或保存到数据库。`bounds` 为 `[x,y,width,height]`，单位 DIP，内容区由宿主给定。`paint` 的 `context` 是借用的 `ID2D1DeviceContext*`；其他调用传空。宿主拥有 BeginDraw/EndDraw、目标、DPI 和窗口合成，插件只绘制内容，不调用 EndDraw、不保留目标，并配对恢复自己的 clip 状态。

以下 `options` 示例表示已开启监控并显示全部指标。首次读取缺失的配置文件时，监控面板默认关闭。

```json
{"enabled":true,"metrics":["Cpu","Memory","Gpu","Network","Disk"],"compact":false,"paused":false,"interval":1,"network":null,"disk":null,"gpu":null}
```

`interval` 支持 1、2、5 秒。设备字段为设备 ID 或 `null`；`metrics` 可以为空。插件负责配置持久化，宿主适配器负责启停窗口和应用位置。设置动作在插件内部完成，不携带工作区面板 ID，也不由宿主解析或执行。卸下 DLL 后已有监控配置保留，但不创建窗口，也不显示设置入口。

## 8. 编写和构建第一个插件

最小示例是可直接编译的源码，不依赖监控插件或主程序私有模块：

```powershell
cargo build -p luciddesk-plugin-api --example minimal --locked --target-dir target/plugin-dev
```

产物为 `target/plugin-dev/debug/examples/minimal.dll`。复制到运行中的 EXE 所在目录的 `plugins` 文件夹，重启主程序。示例声明 `example.echo.v1`，仅演示发现、路由及错误返回，**不会显示 UI**。宿主开发者可调用：

```rust
plugins::request("example.echo", serde_json::json!({"op":"echo","value":"hello"}))?;
```

独立仓库应建立 `crate-type = ["cdylib"]` 的 crate，使用与目标主程序一致的 Windows 架构，依赖 SDK 并参照示例导出入口。ABI 兼容不等于能力协议兼容：增加 UI 功能时先定义能力版本、数据和动作，再实现宿主适配器、插件配置及真实 UI 测试。

本仓库的默认发行与可选监控构建：

```powershell
./tools/ensure-inno.ps1
./tools/package.ps1 -Installer
./tools/package.ps1 -Plugins system-monitor
```

前两条命令准备 Inno Setup 并构建默认安装包。最后一条命令生成含监控 DLL 的 ZIP，若需同时生成安装包，再加 `-Installer`。DLL 位于包内 `plugins` 目录，清单记录其 SHA-256。插件源码统一放在 `plugins/<name>`，通用 SDK 留在 `crates`。新增插件添加 workspace member 和 `[package.metadata.luciddesk] plugin = "插件ID"` 后，可通过 `-Plugins` 选择；构建、打包和安装清单自动使用其 cdylib 产物。旧参数 `-SystemMonitorPlugin` 仍兼容。不要把示例 DLL 放进正式发行包。

## 9. 验证与排障

```powershell
./tools/validation/test-plugins.ps1 -Offline
```

测试从各自**测试 EXE 旁的 `plugins` 子目录**加载 DLL。应用和宿主库的测试程序可能位于不同目录。脚本通过 `cargo test --no-run --message-format=json-render-diagnostics` 查找 `profile.test` 为真的 `luciddesk`、`luciddesk_plugin_host` 构建产物，分别取 `executable` 的父目录，不假定固定的 Cargo 输出布局。

脚本默认使用 `target/plugin-tests`，也可用 `-TargetDirectory` 指定独立目录。脚本部署 `luciddesk_monitor.dll`、`echo-example.dll` 和 `settings-example.dll`，设置 `LUCIDDESK_TEST_MONITOR_PLUGIN`、`LUCIDDESK_TEST_EXAMPLE_PLUGIN` 和 `LUCIDDESK_TEST_SETTINGS_PLUGIN` 后执行真实 DLL 测试。第二轮只临时移走应用测试目录的监控 DLL，设 `LUCIDDESK_TEST_MONITOR_PLUGIN=0`，复测依赖监控插件是否存在的分支。最后恢复该 DLL 和原有环境变量。

手动运行主程序时，`./tools/build-plugins.ps1` 默认部署到 `target/debug/plugins`。如果 EXE 在其他位置，用 `-Destination` 指向该 EXE 旁的 `plugins` 子目录。

至少验证：有效入口；空/短表/版本不符；错误或重复清单；零次/多次回调；非法 JSON；结构化业务错误；有/无 DLL 的启动；重复 shutdown；禁用先于配置加载；配置失败隔离及恢复；关闭失败后禁止重新创建资源；当前语言与借用绘图上下文传递；真实面板绘图与设置动作；多插件页面分组、通用动作路由和禁用后的导航回退；所有资源在退出前释放。统一脚本包括运行时单测、不可跨线程的编译失败测试，以及部署真实示例 DLL 后的路由和重复引用释放测试。接口测试不等同于各 Windows 构建、第三方插件或异常原生代码的兼容性保证。

出现问题先查看 `plugins` 诊断类别，记录 DLL 路径、插件 ID、版本、ABI/协议版本和完整错误。入口缺失通常是导出符号或文件错误；无法加载通常涉及位数或依赖；清单缺少字段则需要按当前 SDK 重新构建。不要通过忽略版本或吞掉错误把不兼容插件强行加载。

CI 正式发行使用 `tools/package.ps1 -All -InstallerFormat Exe -ExeCompression Max -Offline -NoPlugins`。`-NoPlugins` 禁止同时选择插件，并在生成 ZIP 和安装包前检查暂存清单与 DLL。插件测试产物不进入正式发行包。本地仍可显式使用 `-Plugins system-monitor` 构建开发预览包。

## 插件列表与启停

主程序设置中的“插件”组集中列出插件管理和各插件设置页。管理页显示名称、版本和 ID；整体启停开关即时生效。支持 `settings-page.v1` 且可用的插件在该组内显示设置页，也可从管理页直接切换。禁用后能力查询和普通调用均被阻止，但 DLL 保持加载直到进程退出，以便读取清单并再次启用。此开关不是代码安全隔离：发现清单仍需要加载 DLL，只安装可信插件。添加或替换 DLL 后需重启程序。

禁用系统监控插件时，宿主先正常退出监控子进程，再关闭主进程中的插件资源；不修改插件配置中的功能开关。重新启用插件后，按该开关恢复监控窗口。启用策略保存在用户数据目录的 **`plugins/config.toml`**，不写主配置或工作区数据库；未安装插件的记录仍保留。缺失文件或未记录插件默认启用，损坏文件返回错误且不覆盖。保存使用同目录临时文件原子替换，写入失败不改变内存策略。

```toml
[plugins.system-monitor]
enabled = false

[plugins."example.echo"]
enabled = true
```

手动修改后通过软件设置中的重新加载入口应用。各插件的业务配置仍放在 `plugins/<插件ID>/`，不与统一启用策略混写。

## 系统监控的进程隔离

系统监控是进程隔离插件的现有实例：主进程根据插件返回的描述渲染分组设置页，并同步设备清单；采样和监控绘图仍由子进程承载；实际窗口及 `client_new` / `drawing_new` 都运行于独立的 `luciddesk.exe --monitor-child`。原有 C ABI 不变，DLL 在子进程中仍通过标准宿主绘图上下文工作。`inventory` 操作接受三个设备列表（网络、磁盘、GPU）和可选的 GPU 别名映射 `gpu_aliases`（缺省为空映射），同时更新主进程插件实例的设备清单与别名映射，供主进程插件设置页使用，不触发本地采样。实际同步流程为：监控子进程先在子进程插件上调用 `devices` 取回含 `devices` 与 `gpu_aliases` 的清单，通过私有管道回传给主进程；主进程收到后再调用主进程插件的 `inventory` 把 `devices` 和 `gpu_aliases` 一并回传（子进程未运行时回传默认空列表与空映射），详见 `app/src/pane/monitor/process.rs` 的 `publish_devices` 与 `publish_inventory`。

该子进程入口与按行 JSON 管道属于同一构建的私有协议，并非通用的第三方插件 ABI。插件文件继续位于 EXE 同级 `plugins`，默认发行包不带插件，也不需要额外分发 helper EXE。

## 插件拥有配置

需要磁盘配置的插件声明 `config.v1` 能力。主程序初始化或重新加载配置时，在调用功能操作前发送：

```json
{"op":"config_open","directory":"<data-dir>/plugins/<plugin-id>","language":"zh-CN"}
```

目录由宿主按已验证的插件 ID 分配。插件自行决定文件名、格式、默认值、校验和保存时机，宿主不解析或改写配置文件。没有声明此能力的插件不接收该操作。重新加载失败应返回协议错误，不能覆盖原文件。

系统监控使用 `config.toml`，提供 `config_get`、`save_options { options }` 和 `save_window { window }` 操作。主进程的插件实例负责文件读写；监控子进程不接收 `config_open`，只使用宿主发送的运行时快照。首次读取缺失文件使用默认值（监控关闭），修改后才创建文件；没有变化不写入。

插件激活状态由宿主管理，统一保存在用户数据目录的 `plugins/config.toml`。插件自身的功能开关、指标和窗口设置不写入主配置或工作区数据库。当前工作区 `.db` 备份不包含插件配置；备份插件设置请复制对应插件配置目录。DLL 所在的程序目录 `plugins` 与数据目录下的 `plugins` 用途不同。

开发验证应使用独立的 `LUCIDDESK_DATA_DIR`（例如仓库 `target/dev-data`），不要让实验构建改写日常工作区。未发布的实验数据可以在备份后本地清理，不为其增加发行版迁移逻辑。

设置页示例构建：`cargo build -p luciddesk-plugin-api --example settings --locked --target-dir target/plugin-dev`，产物为 `debug/examples/settings.dll`，仅用于开发和通用页面路由验证，不进入正式发行包。统一验证脚本会部署该示例并设置 `LUCIDDESK_TEST_SETTINGS_PLUGIN=1`，覆盖两个独立设置页贡献者。
