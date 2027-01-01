# Crates 导航

这些库按领域和平台依赖边界划分。应用窗口与交互代码位于 `app/`，各库保留独立的 Cargo 包名。

| Crate | 职责 | 入口 |
| --- | --- | --- |
| `luciddesk-api` | CLI 与主程序的协议、计划及本地管道传输 | [lib.rs](luciddesk-api/src/lib.rs) |
| `luciddesk-diagnostics` | 主程序和底层库共用的分级、限流诊断日志 | [lib.rs](luciddesk-diagnostics/src/lib.rs) |
| `luciddesk-plugin-api` | 插件 C ABI、JSON 协议和 Rust SDK，无宿主实现依赖 | [lib.rs](luciddesk-plugin-api/src/lib.rs) |
| `luciddesk-plugin-host` | DLL 发现、校验、生命周期、启停策略及故障诊断，不依赖 UI 或存储 | [lib.rs](luciddesk-plugin-host/src/lib.rs) |
| `luciddesk-core` | 无平台依赖的领域模型、身份、面板、工作区和物理像素吸附 | [lib.rs](luciddesk-core/src/lib.rs) |
| `luciddesk-storage` | SQLite 工作区、TOML 配置、备份历史和恢复校验 | [lib.rs](luciddesk-storage/src/lib.rs) |
| `luciddesk-shell` | Shell 枚举、通知、文件操作、菜单、图标与缩略图 | [lib.rs](luciddesk-shell/src/lib.rs) |
| `luciddesk-explorer` | 过滤控制端、DLL 入口、成员过滤与恢复 | [lib.rs](luciddesk-explorer/src/lib.rs) |
| `luciddesk-skill` | Skill 版本清单、文件哈希与安装目录安全校验 | [lib.rs](luciddesk-skill/src/lib.rs) |
| `luciddesk-menu` | 原生菜单外观与 Shell 消息转发 | [lib.rs](luciddesk-menu/src/lib.rs) |
| `luciddesk-ui` | Direct2D 绘制、字体目录与回退、共享控件与组合布局、通用对话框、样式、动效、图标字体、输入处理、原生编辑框和工具提示 | [lib.rs](luciddesk-ui/src/lib.rs) |
| `luciddesk-window` | 显示器枚举、窗口几何与可见性、帧时钟、合成目标与视觉树、背景材质与玻璃折射、分层窗口位图和裁剪区域 | [lib.rs](luciddesk-window/src/lib.rs) |
| `luciddesk-winapi` | 工作区用到的带类型 Win32、COM、WinRT 绑定 | [lib.rs](luciddesk-winapi/src/lib.rs) |
| `luciddesk-winapi-sys` | 工作区用到的原始 Win32 绑定 | [lib.rs](luciddesk-winapi-sys/src/lib.rs) |

## 内部组织

以下目录树仅列各 crate 代表性文件（非完整清单）：

```text
luciddesk-core/src/
  lib.rs, identity.rs, geometry.rs, appearance.rs
  item.rs, panel.rs, workspace.rs, tests.rs
  snap.rs, snap/           # 拖动、邻边吸附和缩放对齐

luciddesk-storage/src/
  lib.rs, error.rs
  history.rs, history/     # 备份清单、源文件暂存、去重、快照发布和保留
  store/
    mod.rs                 # 连接、加载与事务保存
    codec.rs               # 外观／偏好的编解码与校验
    desktop_items.rs       # 桌面身份与成员位置读写
    monitor_layout.rs      # 按显示器拓扑保存与读取布局
    config.rs, schema.rs, recovery.rs
    tests.rs, config_tests.rs

luciddesk-shell/src/
  lib.rs, error.rs
  icons.rs, icons/         # Shell 图像、快捷方式叠加图标和 WIC 像素转换
  namespace.rs             # 枚举、名称、文件身份、PIDL
  desktop.rs               # Explorer 桌面查询
  notification.rs          # Shell 变更订阅
  activation.rs            # 打开项目、解码拖放身份
  apartment.rs             # OLE 守卫
  file_command.rs, rename.rs, native_layout.rs
  modern_menu.rs, modern_menu/  # 精简菜单查询、扩展、图标与命令绑定
  native_menu.rs, native_menu/  # 经典菜单与 Shell 选择

luciddesk-explorer/src/
  lib.rs, discovery.rs, notifications.rs
  filter.rs, filter/      # 客户端、IPC、成员过滤与恢复

luciddesk-menu/src/
  lib.rs, theme.rs, frame.rs # 原生菜单外观
  shell.rs                   # IContextMenu 消息转发与子菜单初始化

luciddesk-ui/
  assets/                        # Fluent 图标字体和许可证
  src/lib.rs, src/icon_font.rs
  src/canvas.rs, src/canvas/     # Direct2D 绘制作用域、画刷、文字、SVG 和缓存
  src/font_catalog.rs            # 字体枚举与常规字形筛选
  src/input.rs                   # 焦点循环、鼠标捕获和滚动条拖动
  src/native_edit.rs, src/tooltip.rs  # 原生编辑控件和工具提示
  src/controls.rs                # 声明模块并统一导出控件
  src/controls/
    bounds.rs, state.rs, canvas.rs   # 几何、状态与画布接口
    tone.rs                          # 语义颜色、材质透明度与颜色插值
    motion.rs, motion/               # 控件反馈、分段滑块、导航指示条和缓动曲线
    link_icon.rs                     # 链接图标动效
    dropdown.rs, scrollbar.rs        # 下拉单选、键盘查找和横纵滚动轨道
    button.rs, text_field.rs, …      # 每个控件单独一个文件
    tests.rs, tests/                 # 记录画布与分组控件测试
  src/control_style.rs, src/control_style/  # 样式与图标表
  src/components.rs, src/components/  # 设置卡片、按钮组、滑杆读数和自适应网格
  src/dialogs.rs                  # 消息、确认、进度与更新说明对话框的公共入口
  src/dialogs/host.rs, src/dialogs/host/  # 窗口过程、绘制、材质、滚动和发行说明排版
  src/dialogs/host/render/pixels.rs       # Direct2D 离屏控件像素测试

luciddesk-window/src/
  lib.rs, monitors.rs
  visibility.rs, geometry.rs     # 隐藏窗口、延迟显示、坐标转换与重绘
  frame_clock.rs                 # 合成时钟、帧通知和计时器回退
  composition.rs, composition/   # 共享合成设备、调度队列、遮罩和 HWND 策略
    target.rs, layer.rs          # 交换链目标、离屏读回和 DirectComposition 内容层
    bindings/dcomp.rs            # 工具生成的 DComp 绑定
  materials/                     # 配方、效果图、系统回退、窗口画刷、缓存与背景过渡
  interop.rs, interop/           # 分层窗口位图与裁剪区域
```

## 维护边界

- 连接和 OLE 守卫通过 `luciddesk_storage::WorkspaceStore`、`luciddesk_shell::ShellApartment` 导入。备份、图标和绘制接口分别通过 `history`、`icons` 和 `canvas` 模块导入。
- `store/` 内的配置和恢复模块访问连接私有状态。`history` 通过 `WorkspaceStore` 的公开方法扫描、比对和保存快照，应用负责调度、翻译和重载。
- Shell 内部的身份／PIDL 帮助函数通过明确的 `namespace` 路径复用，不塞回根入口。
- `luciddesk-core` 不依赖 Windows 或数据库；当前 `luciddesk-storage`、`luciddesk-shell`、`luciddesk-ui`、`luciddesk-window` 使用其领域类型。
- 新增通用控件时，在 `luciddesk-ui/src/controls/` 下按控件命名文件，由 `controls.rs` 统一导出。多个控件复用的布局和交互状态计算分别放入 `Bounds` 和 `State`，单个控件独有的规则留在该控件内。控件的动画状态由宿主按控件身份保存，`controls::motion` 按给定时间计算当前帧。
- 主程序和 `luciddesk-ui` 共用 `luciddesk-window` 的[视觉树](luciddesk-window/src/composition/tree.rs)与[材质模块](luciddesk-window/src/materials/mod.rs)。窗口库管理玻璃边缘、预览采样、D3D11 折射与纹理回读。主程序提供壁纸输入、首帧调度和自动字色策略，UI 库同步弹窗前景与独立的背景窗口。窗口库不依赖 UI 库。
- 主程序的设置页和 UI 库的对话框各自实现 `luciddesk_ui::controls::Canvas`。宿主管理窗口生命周期、消息分派和业务状态。原生编辑框由宿主负责销毁，工具提示通过 `Tooltip` 管理原生窗口和字体。
- 原生菜单外观通过 `luciddesk-menu` 显式依赖共享，不跨 crate 用 `#[path]` 引入实现。
- `luciddesk-explorer` 输出 `luciddesk_explorer.dll`；Rust 导入名为 `luciddesk_explorer`，同时包含应用侧客户端与 Explorer 侧实现。
- 小库无需为了目录对称而强行拆分；是否拆分模块取决于职责边界与复用需求，而非文件数量。

构建与验证命令见[开发指南](../docs/development/build.md)，整体目录规则见[目录结构](../docs/development/structure.md)。
