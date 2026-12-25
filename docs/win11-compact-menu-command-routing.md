# Windows 11 风格文件菜单命令路由

桌面面板、文件夹面板和搜索结果共用主程序内的自绘菜单。桌面成员过滤仍由 Explorer 组件负责，打开精简菜单无需申请过滤会话或临时恢复桌面图标。

## 从选择到显示

1. [面板项目](../app/src/pane/window/context_menu.rs)和[搜索结果](../app/src/pane/search/mod.rs)保存选中项目的 Shell 身份与菜单锚点。鼠标和键盘共用同一入口。面板空白区域的菜单另行处理。
2. [shell_menu.rs](../app/src/pane/shell_menu.rs) 读取精简菜单设置。关闭时直接进入与“显示更多选项”相同的经典菜单，开启时调用 `show_modern_items_menu`。
3. [session.rs](../app/src/pane/shell_menu/session.rs) 在主程序的独立 STA 上运行 [ModernMenuSession](../crates/luciddesk-shell/src/modern_menu.rs)。Shell 上下文及扩展对象留在创建它们的线程。命令构建完成后将完整菜单模型交给 UI。
4. [menu.rs](../app/src/pane/menu.rs) 的 `show_win11_menu` 一次显示操作栏、命令和“显示更多选项”。显示后不再异步插入扩展项。慢扩展仍会影响首次打开时间。
5. UI 返回选择，菜单 STA 处理相应 Shell 命令。短时间连续右键可复用线程，空闲 5 秒后线程退出。

## 命令与经典菜单

- 重命名由面板编辑器接管，目标使用打开菜单时的选择。桌面改名成功后的身份同步见[图标菜单与重命名](development/pane-item-rename.md)。
- 直接右键和“显示更多选项”都调用 `show_classic_items_menu`。后者会先关闭自绘窗口。两个入口先清除面板线程遗留的等待光标，再复用精简菜单的 STA，避免 Shell 构建命令时改变面板光标。本地回退菜单在命令构建完成后才创建同线程的临时宿主窗口，菜单关闭时释放。剪切、复制和面板内重命名交回 UI 线程处理。[expanded.rs](../crates/luciddesk-shell/src/native_menu/expanded.rs) 对同目录的文件系统选择尝试使用 Explorer 提供的经典菜单服务。跨目录选择或服务不可用时走本地经典菜单。用户取消后不重复弹出。
- 精简菜单构建失败时报告本次错误，保留设置。过滤协议保留旧编号 `6/7/11`，拒绝这些请求。身份更新继续使用 `8/9/10`。

## 验证

使用鼠标和键盘分别检查桌面面板、文件夹面板和搜索结果。覆盖单选、多选、重命名、取消、长菜单滚动、子菜单、桌面点击穿透和经典菜单交接。关闭精简菜单后，对相同的快捷方式和多选项目直接右键，核对两种入口的任务栏命令、扩展分组与取消行为。

[预览回归脚本](../tools/validation/test-preview-menu.py) 需要独立测试实例、两个有测试文件的桌面面板和 Peek。它检查菜单打开时桌面同步保持可用，关闭后仍可预览。参数见 `--help`。
