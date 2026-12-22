# Explorer 过滤性能验证

计时默认关闭。需要在交互式 Windows 会话运行包含计时代码的 LucidDesk，且桌面过滤已连接。仅记录次数、累计微秒和最大微秒，不记录文件名或身份。

```powershell
pwsh -File tools/validation/measure-hook-performance.ps1
```

默认请求 120 次桌面重绘，报告写入 `target/hook-performance.json`。每次绘制消息有 2 秒超时。脚本结束或异常时移除计时属性。不要并行运行多个采样脚本，也不要在采样期间升级或退出应用，否则窗口属性可能被清理，结果不完整。

要观察自然空闲时的过滤开销，可用 `-Workload` 指定等待时长，跳过人为触发的重绘。报告中的 `Background` 行记录后台校正的次数与耗时。

```powershell
./tools/validation/measure-hook-performance.ps1 -Workload { Start-Sleep -Seconds 60 }
```

- `Paint`：绘制前过滤，包括必要时的完整写入事务。
- `Request`：显式请求处理；不包含客户端排队时间。
- `Background`：后台校正与更新释放后的校正。
- `Restore`：退出或故障恢复尝试。
- `Snapshot`：清单读取；`Folder`、`Read`、`Names`、`Validate` 为子阶段。
- `Present`：写入后的 Shell 身份核验。已知 PIDL 按字节索引匹配，遇到陌生的 PIDL 时仍用 `ILIsEqual` 核验。
- `Add`、`Remove`、`Position`：Shell 图标添加、移除与位置恢复调用。

计时为嵌套的包含时间，不能将各阶段相加。子阶段在 STA 线程本地累计，最外层完成后才发布窗口属性，避免每个图标都跨入窗口属性 API。零次表示本轮未采到该阶段，不表示该功能没有耗时。正常退出会清理计时属性，恢复阶段的历史值不会持久保存。

## 原生排序回归

在交互式 Windows 会话中运行以下测试。测试在临时文件夹内创建 1,000 个空文件，通过隐藏的 `IExplorerBrowser` 实例验证自动排列，不连接用户桌面。

```powershell
cargo test --locked -p luciddesk-explorer --lib native_sorted_batch_release_and_detach -- --ignored --test-threads=1
```

每轮按名称升序隐藏一半图标，再通过 `IFolderView2` 切到降序。两轮分别解除过滤和直接退出，核对所有图标的坐标顺序、坐标唯一性、排序列及方向。Shell 可能异步完成排序，需等待布局稳定。单看排序列或成员数量无法发现追加到末尾的图标。

## 只读绘制检查对比

在交互式 Windows 会话中运行以下测试。测试读取当前桌面，不修改图标或布局。

```powershell
cargo test --locked -p luciddesk-explorer --lib live_filter_snapshot_reads_without_mutating_desktop -- --ignored --nocapture --test-threads=1
```

桌面保持稳定时，测试交替执行 11 轮完整身份读取和缓存核验，输出项目数与耗时中位数。缓存命中计入 `Validate`，不需要调用 `Names`。此测试在测试进程内调用 Shell 接口，不能替代 Explorer 内的重绘计时。

## 隐藏与恢复实机回归

先构建独立只读 Shell 探针：

```powershell
./tools/use-windows-toolchain.ps1
cargo build -p luciddesk-shell --example desktop_snapshot --locked --offline
./tools/validation/measure-hook-performance.ps1 -OutputPath target/hook-transactions.json -Workload {
    ./tools/validation/test-hook-membership.ps1
}
```

实机回归创建 20 个唯一命名的空文件和一个临时面板，循环 5 次隐藏、Shell 目录刷新和恢复。通过独立 Shell 快照确认可见性，并在清理后核对原有面板状态、原生图标身份与坐标。删除测试文件后同步发送 Shell 删除通知，避免 AddObject 加回的测试条目暂留在视图缓存。仅删除本轮成功创建的文件，不操作用户文件。
