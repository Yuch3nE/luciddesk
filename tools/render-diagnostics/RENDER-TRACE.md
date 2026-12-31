# 面板渲染诊断

## 采集渲染日志

1. 将诊断包解压到可写目录。若 LucidDesk 已在运行，先从托盘退出，避免单实例保护拦截诊断进程。
2. 双击与 `luciddesk.exe` 同目录的 `Trace-Rendering.cmd`。脚本仅为本次进程设置 `LUCIDDESK_RENDER_TRACE`，不更改合成树、背景材质或保存的设置。
3. 重现问题，记下操作顺序、显示缩放和面板材质。若遇到闪烁，请注明受影响的区域，例如背景、图标或文字。
4. 从托盘退出，保存同目录的 `render.log`。再次使用脚本会覆盖上一次日志。直接运行 `luciddesk.exe` 即可正常启动。

`luciddesk-diagnostics::TraceFile` 首行写入 `# format=luciddesk-log-v2 ...` 报告头，之后最多记录 4,000 条事件；事件行为 `level=TRACE` 的 v2 键值格式。行内 `sequence` 后的 `elapsed_ms` 是进程级起点的计时，`TraceFile` 又在行尾 `event_id` 之后另附一个相对本次 `TraceFile` 创建起点的 `elapsed_ms`（因此一行有两个同名 `elapsed_ms` 字段，解析时需注意，末尾值才是跟踪计时；`version`/`build` 只做 128 字符截断，不附 `omitted_bytes` 后缀）。日志包含系统和构建信息、窗口消息、合成状态及错误。普通日志级别不影响这份跟踪文件，未指定路径时不写入。日志保存在本地，分享前请检查其中的系统信息和路径。

## Explorer 异常退出

若退出时 Explorer 重启，可直接运行 `Collect-Explorer-Error.cmd`，无需再次复现。它读取最近 7 天内与 `explorer.exe`、`luciddesk.exe` 有关的应用错误事件和已有 WER 文本报告，将结果写入 `explorer-errors.txt`。把脚本放在程序目录内还可记录构建信息和 EXE、DLL 的 SHA256。报告可能包含本机路径和用户名。

采集脚本不会启动、退出、重启应用或上传数据。需要转储文件时，参阅[崩溃转储说明](CRASH-DUMPS.md)。
