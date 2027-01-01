# 设置页公共组件

设置页使用 Rust / Direct2D 与现有合成管线，以导航、卡片和统一操作区组织设置。界面采用 WinUI 风格，但未引入 WinUI/XAML 运行时。首帧显示和合成资源生命周期见[绘图与绑定](rendering.md)，材质规则见[背景材质与主题](mica-materials.md)。

## 实现边界

| 文件 | 职责 |
| --- | --- |
| `app/src/pane/settings/mod.rs` | 共享的 Scene、Action、窗口消息与滑块取值范围和步长 |
| `app/src/pane/settings/host.rs`、`host/` | 创建主设置窗口，分开管理窗口状态、数据快照、场景缓存、消息与输入 |
| `app/src/pane/settings/routes.rs`、`host/commands.rs`、`actions.rs` | 定义稳定页码，分派操作并调用对应业务逻辑 |
| `app/src/pane/settings/gestures.rs`、`lifecycle.rs` | 滑块取值、预览、提交及窗口关闭处理 |
| `app/src/pane/settings/panel_window.rs`、`classification/host.rs` | 单面板设置和独立分类窗口的场景与操作 |
| `app/src/pane/settings/classification/rules.rs` | 分类页与独立窗口共用的规则移动、焦点跟随、重排动画和删除确认校验 |
| `app/src/pane/settings/window_host.rs` | 首帧显示、字体及语言变化、窗口合成与绘制失败重试 |
| `app/src/pane/settings/interaction.rs` | 场景命中、焦点候选过滤、滚动状态和下拉框锚点 |
| `crates/luciddesk-ui/src/input.rs` | 焦点遍历、焦点滚动目标、鼠标离开跟踪、滚动条拖动与手势结束原因 |
| `crates/luciddesk-ui/src/controls/scrollbar.rs`、`dropdown.rs` | 滚动轨道、滑块、下拉列表单选、键盘查找和滚轮累积 |
| `crates/luciddesk-ui/src/native_edit.rs`、`tooltip.rs` | 原生编辑框字体、定位、读取与配色，工具提示窗口和字体管理 |
| `app/src/pane/settings/motions.rs` | 每个窗口的动画定时器、控件身份与动画状态、页面切换 |
| `app/src/pane/settings/lifecycle.rs` | 待保存的全局样式、关闭清理与延迟错误报告 |
| `app/src/pane/settings/layout.rs` | 导航与各页布局，将当前值绑定为组件和 Action |
| `app/src/pane/settings/components.rs` | Tokens、SettingsForm、文字测量、视口与裁剪，复用公共 Palette |
| `crates/luciddesk-ui/src/components.rs`、`components/` | 设置卡片、按钮组与分页、滑杆读数、复选框组、开关组和资源入口网格 |
| `crates/luciddesk-ui/src/dialogs.rs`、`dialogs/host.rs`、`dialogs/host/` | 消息、确认、进度与更新说明对话框的入口、窗口过程和绘制 |
| `app/src/pane/settings/controls.rs` | 控件种类、Scene 控件构造、滑块读数布局与公共选项菜单 |
| `crates/luciddesk-ui/src/control_style.rs`、`controls.rs`、`controls/` | 公共调色板、尺寸、控件几何、像素对齐、交互计算和绘制 |
| `crates/luciddesk-ui/src/controls/motion.rs`、`motion/` | 缓动曲线、控件反馈、导航指示条与分段滑块动画 |
| `app/src/pane/settings/painter.rs`、`painter/layers.rs`、`painter/controls.rs` | 协调每帧资源，分层绘制导航、正文、控件和覆盖层 |
| `app/src/pane/settings/plugin_content.rs` | 根据插件 ID 渲染统一页面描述，原样路由设置动作 |
| `app/src/pane/settings/plugin_page.rs` | 插件整体启停和设置页切换入口 |
| `app/src/pane/settings/preview.rs` | 材质示意预览 |
| `app/src/pane/settings/tests.rs` | 布局、渲染、交互及原生编辑框回归测试 |

`Scene` 保存文本、卡片、控件、预览和视口几何；页面构造组件并绑定 `Action`，窗口事件处理执行操作，再按变化重建场景。公共组件不直接访问存储。新增设置应沿用这条路径，不把持久化放进绘制或命中代码。

## 窗口与交互生命周期

主设置、面板设置和分类窗口各自持有一个 `WindowHost`。窗口定位后通过 `window_host::show` 在最终尺寸绘制首帧，再走系统支持的显示过渡。字号和字体资源随窗口释放。语言或字体变化时，`refresh_typography` 重新创建绘制格式，失败时沿用现有格式并在下次刷新重试。

交互状态属于当前窗口。`ToggleMotions` 按开关在页面中的顺序保存动画轨迹，复用前检查位置和操作标识，切页时清理旧轨迹。插入或移除重置按钮不会改变开关顺序。下拉框按所属 HWND 查询展开状态，动画和绘制共用同一帧的结果。需要区分同类控件时，要检查业务标识和位置，不能仅按控件数组的索引匹配。

`ControlAnimator` 根据 `ControlTargets` 计算悬停、按压、展开、勾选、选中和滑杆反馈。调用方按控件身份保存动画状态，用返回的布尔值判断是否还需下一帧。`NavigationMotion` 在内容坐标中计算指示条，滚动只改变绘制位置。快速反向切换时，从当前可见的两条边和拖尾继续过渡。

`InterfaceMotion` 根据导航选中项和标题、当前标签或规则编辑状态识别切页。首次构建只记录当前页。启用动画时，新页面在 135 毫秒内从下方 8 DIP 移到原位，不透明度从 0.55 升到 1。自动分类的规则列表和编辑器共用导航项，编辑器单独标记为 `PageSlot::RuleEditor`。扩展名和关键字的原生输入框通过 `Editor::sync` 同步位移和透明度。切换正则表达式不会重启动画，关闭系统动画后直接显示最终状态。

`SliderControl::fraction_at` 与绘制共用轨道端点，`key_step` 按宿主提供的范围和步长处理键盘输入。`ScrollTrack` 将可视范围、最大偏移与当前偏移转换为滑块位置，可用于横向和纵向轨道。面板、下拉框、搜索、设置与对话框的滑块最小长度分别为 16、18、24、28 和 28 DIP，轨道过短时取轨道长度。`Scrollbar::hit_test` 判断指针是否落在设置页或对话框的操作区，窗口把内容区与导航区的滚动条按固定顺序交给 `ScrollDrag`，拖动期间保持最初的滚动条索引。取消时只释放当前窗口仍持有的鼠标捕获。

主设置的网格、圆角和材质拖动使用单独的预览值，后台排序保存工作区时不会带入中间值。吸附间距的预览保存在 `PendingStyles` 中，拖动只更新设置界面。松开、丢失捕获或关闭窗口时提交最后的值。拖回原值不重复保存，键盘每次调整单独提交。

面板设置的滑块预览只修改实时视图，松开鼠标后才写入面板配置。滚轮、失焦、失去捕获、取消或关闭都会丢弃该次预览，后续的鼠标松开消息不能再提交它。主设置中的自动分类页与独立分类窗口共用规则操作，各自负责原生输入框和窗口通知。窗口关闭时先解除应用状态借用，再释放捕获与窗口资源。

面板设置支持 Tab、Shift+Tab 和上下方向键移动焦点，空格或回车激活控件。滑块用左右方向键步进，Home 和 End 选择端点。Page Up 和 Page Down 翻页，Esc 关闭窗口。

## 设置标题栏

`frame.rs::with_named_titlebar` 预留 40 DIP 高的标题栏。主设置和面板设置的 18 DIP 应用图标与侧栏图标对齐，左边距 20 DIP，标题从 48 DIP 开始。独立分类窗口使用 16 DIP 左边距，标题从 44 DIP 开始。标题采用 13 DIP 文本格式，宽度随窗口调整并避让右侧按钮。三个窗口按钮各占 46 × 40 DIP，采用 12 DIP 系统图标，文字与图标均垂直居中。

`Scene::caption_icon` 独立于内容区的 `app_icon`，不参与页面滚动或内容裁剪；二者复用同一 GPU 位图缓存。拖动区域、缩放边缘和按钮命中仍由自定义窗口框架处理。涉及标题栏高度的内容采样测试应使用相对 `TITLE_HEIGHT` 的坐标。

## 布局与文本测量

设置页测量每个分段选项的文字宽度，`SegmentLayout::fit` 先尝试等宽布局，行内空间不足时按各自文字宽度收紧，整组仍超出卡片内容区时返回 `None`。设置页据此改用下拉框。`SegmentedTrack::paint` 统一绘制轨道、分隔线和选中块，滑动时隐藏选中块经过的分隔线。`Segment::paint` 再绘制各项的标签和焦点框。`SegmentMotion` 同时过渡选中块的位置和宽度，选项数量改变时直接对齐新选项。`SegmentedTrack::snapped_item` 将 3 DIP 内边距统一换算成整数像素，静止选项与滑动中的选中块共用该计算，避免 150% 缩放时两侧相差一个像素。

全局“面板布局”和单面板“面板布局”共用 `layout::arrangement`。全局用分段按钮选择自动排列、网格对齐或自由摆放。单面板在同组按钮前增加“跟随全局”。整组按钮放不下时改用下拉框。`Event::PanelArrangement` 的 `None` 表示恢复跟随，`Some(mode)` 表示固定，即使当前模式相同也会记录选择。右键菜单仍保留“对齐到网格”和“自动排列图标”两个开关。

`metadata.desktop_panel_layout` 继续使用 `compact`（默认）、`grid`、`free`。新建普通面板通过 `Mode::apply` 继承默认值。更新全局设置时，`events::view_defaults` 只转换跟随全局且模式变化的普通面板。全局和单面板通过 `Mode::set` 复用右键菜单的网格、自由坐标转换逻辑，保存失败时回滚工作区。切换继承状态时若模式相同，图标坐标保持不变。

布局坐标使用 DIP，由绘制和窗口输入路径处理 DPI 换算。

| 参数 | 当前规则 |
| --- | --- |
| 主设置内容左边界 | `Tokens::navigation_width` 根据导航项和分组标题的实测宽度计算，限制在 244–344 DIP |
| 内容宽度 | 窗口宽度减左边界及 24 DIP 右边距，最大 1000 DIP |
| 普通卡片 | 水平内边距 16 DIP、间距 8 DIP、圆角 8 DIP。无说明且未堆叠时最小高度 54 DIP、上下各留 12 DIP，其他情况最小高度 64 DIP、上下各留 14 DIP |
| 操作区 | 标准控件高 32 DIP，宽度按组件计算。下拉框默认宽 232 DIP，可随标签扩宽，最长不超过卡片内宽 |
| 列表与搜索 | `Tokens::ROW_HEIGHT` 为 38 DIP，`Tokens::SEARCH_HEIGHT` 为 36 DIP |
| 快捷键 | 编辑区 232 DIP，间隔 8 DIP，恢复按钮 112 DIP |

`SettingsForm::card_layout` 从卡片内宽扣除操作区和 16 DIP 间距，剩余宽度不足以容纳标签时，将操作区放到文字下方并留出 12 DIP 间距。标签通常要求至少 96 DIP。只有标题、没有说明、附注或活动指示器时，短标题按实测宽度向上取整，最多要求 96 DIP。带操作区的卡片为说明预留一行 18 DIP，无操作区时按可用宽度测量说明高度。

文字测量缓存键包含当前字体、语言默认回退字体、文本、字号、字重和可用宽度。已有 2048 项时，下次插入前清空，关闭设置时释放缓存容量。创建文本格式或布局失败时按字符数估算，因此还需实际检查长文本的显示效果。

单面板设置按导航项和分组标题测量侧栏宽度，底部的恢复按钮不参与测量。按钮文字和 `SettingsForm::panel` 中带操作区的卡片说明按单行显示。文字超宽时，悬停在文字或对应控件上，或用键盘聚焦控件，停留 0.5 秒后文字以每秒 40 DIP 的速度向左滚动一次，停在末尾。移出且失去键盘焦点后文字复位。只裁剪和移动文字，图标、控件及命中区域保持原位。关闭动画时，悬停提示显示全文。键盘聚焦后，用左右方向键分段阅读，按 `Home` 或 `End` 跳到开头或末尾。滑块保留原有的调值按键。

导航宽度随本地化变化，页面布局和命中测试应使用 `Tokens` 计算的同一宽度。新增文本、语言或字体时，同时检查换行、按钮宽度和窄窗口；资源维护见[多语言指南](localization.md)。

## 组件与页面组织

主导航的内置页面由 `layout::pages()` 定义，依次为通用、字体、主题与材质、面板布局、文件夹面板、Everything 搜索、自动分类、文件预览、备份与恢复和关于。存在已安装插件时追加插件管理。语言选项在通用页。页面 ID 不连续，不应把导航数组下标当作页面 ID。

`layout::navigation` 在内置页后追加 `plugin_content::pages()` 提供的插件设置页。插件页集中在“插件”组中，由主程序统一绘制。页面描述、设置动作和业务配置属于插件。导航列表支持独立滚动和键盘焦点定位。

单面板设置复用全局的 `layout::sidebar` 和 `Navigation::section`。左侧“面板”组包含常规、面板布局，“外观”组包含主题与材质、标题与文字。分组标题不参与键盘导航，恢复默认固定在底部。搜索面板跳过布局页，将快捷方式箭头放在常规页，标题与文字页改为文字可读性。过滤导航项时保留页面 ID。标签组共享窗口行为，分隔线和文字跟随活动标签。单独标题的粗细不影响标签栏，因此在标签组内隐藏。

全局和单面板共用 `layout.rs` 的 `display_toggle`、`layout_choices`、`folder_navigation`、`folder_columns` 和 `text_readability`。全局控件修改默认值，单面板控件通过 `Event::PanelOptions` 修改目标面板。关闭文字阴影、关闭背景或开启自动收起时，只隐藏不适用的控件，保留对应的设置。材质重置链接根据已保存的值显示，拖动预览不改变链接的可见性。

通用页包含界面语言和显示所有面板的快捷键。全局面板布局按图标显示与排列、移动与吸附、面板外形、标签页和窗口行为分组。普通面板的布局页包含视图、排列、快捷方式箭头和标签页设置，排序保留在右键菜单中。文件夹面板的布局页提供子文件夹打开方式、视图、快捷方式箭头、排序字段和方向。边框在单面板的主题与材质页。图标与名称视图使用缩放滑块，仅图标视图使用大小选择，文件夹列表提供显示列选择。

- 下拉框和分段按钮通过 `add_global_choice` 将“跟随全局”放在首位。跟随时，标题旁的 `NeutralPill` 显示当前全局值。选择具体值后隐藏该提示。
- 开关、滑块和复选框组通过 `global_state` 在标题旁显示“跟随全局”。跟随时使用只读的 `NeutralPill`，单独设置后换成可点击的 `ResetPill`。
- `Scene::general_focus` 按控件标识恢复焦点。文件夹列按列标识区分，预设色块按颜色值区分。重置按钮消失后，焦点移到同一行的设置控件。

全局开关或单面板的快捷方式箭头设置变化时，以及工作区保存或 CLI 应用工作区变更后，`shortcut::sync` 检查是否仍有面板需要箭头。首个启用的面板触发后台加载，最后一个停用后释放资源。`shortcut::poll` 仅在等待加载结果或需要重新加载时执行同步。

相关设置用 `SettingsForm::group` 合并外框并生成内缩分隔线，保留各控件的动作和命中区域。`footer_link` 附着于上一张卡片，适合高级选项或恢复默认值；内部导航用箭头、恢复操作用重置图标，不统一画成外部链接。主题与材质页将预览和当前材质可调参数放在同一组；备份页关闭自动备份时隐藏间隔和保留数量，不删除已保存的策略。

### 配色与下拉选择

浅色主题的 `Palette::defaults(false)` 使用窗口底色 `#F2F2F2`、内容底色 `#F7F7F7`、卡片 `#FFFFFF`、主文字 `#1A1A1A` 和次要文字 `#434343`。`Palette::for_theme` 按当前强调色调整主操作和提示色。原生合成时，`painter.rs` 按材质和主题设置卡片及内容底色的不透明度。浅色卡片为 0.56–0.86，深色卡片使用不透明度 0.052–0.068 的白色叠层。离屏绘制使用不透明卡片和内容底色。

`SettingsForm` 提供分组、信息卡、开关、选项组、滑块、按钮、路径、快捷键、下拉选择、列表、分页、品牌卡及预览。导航选中和悬停颜色由 `components::navigation_colors` 按材质与主题确定。

`SettingsForm::dropdown` 接收标题、说明和 `(标签, Action, 当前选中)` 选项列表，自动显示选中项标签（无选中项时回退为首项标签），空选项时禁用。通用页的日志级别使用此组件，简体中文下提供错误（ERROR）、警告（WARN）、信息（INFO）、调试（DEBUG）、跟踪（TRACE）五种本地化选项。弹出菜单在设置窗口回调返回后打开，选中动作经窗口消息统一分派；取消和重复选择当前值不会写入配置。支持鼠标、Enter、空格、F4 和 Alt+下方向键展开，菜单内使用上下方向键选择、Enter 确认、Esc 取消。

`luciddesk_ui::controls::DropdownModel` 管理当前值、焦点、可见区和键盘前缀查找。导航跳过禁用项，滚动和焦点变化保留原选中值。`pane::dropdown` 将菜单条目映射为标签与可选状态，负责窗口定位和绘制。`pane::menu` 管理弹窗生命周期、材质、淡入和关闭消息循环。下拉列表使用 14 DIP 字体、32 DIP 行高和独立的当前值标记。`placement` 以控件宽度为起点按文本扩展，限制在屏幕工作区内。它优先将当前项与控件中心对齐，空间允许时让当前项靠近列表中部。最多显示 15 项，靠近屏幕边缘时可以缩短列表。支持滚轮和细滚动条拖动，长文本省略后使用共享原生 Tooltip 显示全文。

Home/End 定位首尾，PageUp/PageDown 翻页，输入前缀可定位并循环匹配同首字母选项，输入间隔超过 900 毫秒重置搜索。禁用项不参与命中、键盘导航或搜索。Esc、F4、Alt+方向键及重复点击来源控件关闭而不提交；Tab 关闭后继续设置页的焦点导航。弹出窗口销毁也会结束消息循环，避免来源窗口关闭后等待已不存在的菜单。

字体及文本布局在展开时创建，绘制复用画刷并仅处理可见项；悬停动画复用缓冲区，空闲时停止动画定时器。设置页下拉选项使用 `Arc` 共享不可变数据，场景及控件复制不再深拷贝整组选项和插件动作。下拉模式不创建完整面板 Renderer、不复制未使用的子菜单树。布局、画刷和 Tooltip 随弹出窗口释放，不引入跨窗口的持久 GPU 缓存。备份策略选择也使用相同组件及展开状态，取消或重复选择不写入策略。

下拉框和按钮的标准高度为 32 DIP，文字为 14 DIP，控件圆角为 4 DIP。`ComboBox::paint_animated` 将文字左对齐，右侧保留箭头。展开时箭头朝上，底色仍随悬停与按压状态变化。键盘焦点使用 2 DIP 外圈和左侧强调色标记。禁用时同时弱化背景、边框与文字。

### 通用页与自启动

通用页在进入页面及收到外部应用切回的 `WM_ACTIVATEAPP` 时查询自启动状态；同一应用内的 `WM_ACTIVATE` 仅更新窗口交互状态。下拉菜单展开与关闭不会触发自启动查询，避免修改日志级别时刷新无关开关。

通用页和 CLI 共用 `startup::Service`。后台任务串行执行系统检查、写入和结果校验，并在完成时发布带时间戳的状态。CLI 控制窗口在任务完成后更新回执并通知设置页重绘。开关显示 `effective_enabled()`，普通版被 Windows 禁用时单独提供移除注册的按钮。切换安装位置只变更启动路径，保留 Windows 原有的启用或禁用状态。

服务统一判断能否启动任务，两端各自轮询自己的结果。通用页的手动和自动刷新共用一种请求，忙碌期间的多次刷新合并为一次，保留手动刷新时的错误提示。写入中断后，服务使旧状态失效，优先沿用已排队的刷新或已确认的路径切换。没有后续任务时，服务只补查一次，不重复写入，也不改写原请求的回执。

用户确认切换安装位置后，直接把任务交给服务。设置窗口只负责接收结果，关闭窗口不取消已提交的任务。接管和普通查询共用同一条判断规则。核对启动命令后，若无法读取 Windows 启用状态，保留已注册标记，显示状态未知并禁止编辑。

动态行增减时按控件类型和操作恢复键盘焦点，原控件消失时清除焦点，并取消已失效的鼠标按压。

### 插件控件与交互约定

插件页面可通过 `Dropdown` 使用相同下拉控件，通过 `Reorder` 提供编号排序列表；每项分别传递上移、下移的可空动作，宿主渲染列表及禁用边界，具体重排与保存仍由插件处理。

控件交互遵循以下规则。

- 禁用控件不能执行操作；选中状态反映当前值。
- 下拉菜单取消或返回未知命令时不产生新值。
- 备份执行期间禁止重复任务，但仍允许调整策略。
- 备份分页在首尾禁用不可用方向，翻页后回到内容顶部。
- 场景变化后检查焦点与按下状态对应的控件索引，并校验开关动画轨迹与当前控件的对应关系。

### 关于页与更新状态

`layout::about_updates` 依次构建品牌区、软件更新、运行状态和项目资源。品牌区使用控制器识别的安装类型。玻璃装饰只在进入页面或指针状态切换时请求动画帧，静止时无需持续重绘。

- `Controller::has_update()` 驱动「关于」入口的提示点。刷新期间保留已有结果，避免提示点闪烁。成功检查后记录本次运行的本地时间。切换来源时丢弃旧任务、可用版本、时间和错误，避免旧结果出现在新线路下。
- `Action::CurrentReleaseNotes` 显示当前安装版本的内嵌日志，所有渠道都保留该入口。`Action::ViewUpdate` 打开可用新版的说明。独立发行版的主按钮根据状态显示检查、重试、查看新版或取消。商店版提供商店入口，其他 MSIX 由原渠道管理。
- 「运行状态」提供桌面连接与诊断操作。「项目资源」中的「更新日志」打开在线历史页面。修改按钮和导航时须同时验证窄窗口、不同语言以及无网络环境下的本版日志。

窗口的首次显示、最小化还原和置前由 [WindowHost](rendering.md#设置窗口首帧最小化恢复与置前) 统一处理。页面动画只控制页内元素，不能主动解除窗口隐藏或抢回前台焦点。

## 滚动、裁剪与焦点

普通页面固定侧栏和窗口标题栏，内容按共享视口滚动。`Scene::scroll_to` 统一移动内容几何并维护 `viewport`/`scroll_max`，`painter` 中的 `PaintViewport` 按 `viewport` 控制绘制裁剪，`Scene::accepts_pointer` 限制命中范围。关于页图标和材质预览也参与内容滚动，不能单独留在未滚动的位置。

滚动量限制在实际内容范围内；不溢出时不显示滚动条。窗口事件处理支持滚轮、滚动条拖动、PageUp/PageDown，以及键盘导航时将焦点控件滚入可见区域。页面切换重置滚动位置；视口外的控件不能穿过标题栏响应点击。

### 字体页的独立列表

字体页通过 `Action::FontSearch` 标识独立列表布局，仅滚动字体候选行，当前字体、恢复操作和搜索区保持固定。字体选择使用搜索与列表滚动，不使用备份页的分页方式。行尾可用宽度至少为 88 DIP 且候选字体格式创建成功时，候选行尾还会用该字体绘制当前语言的 `font-preview` 精简样文，预览宽度最多为 188 DIP；`settings/painter.rs` 按字体家族缓存最多 128 个预览格式。

候选字体从 DirectWrite 系统字体集合中筛选，保留普通字重（400）、直立、非模拟的轮廓字体，排除符号字体。直接查询字体的字形索引，确保它能独立覆盖当前界面语言的代表字符。字体名优先使用稳定的英文家族名，读取旧设置时也接受本地化别名。原生编辑控件的字体名字段包含终止符，家族名最多占 31 个 UTF-16 码元。

搜索编辑使用原生编辑窗口，需要同步布局、DPI、焦点与页面生命周期。修改此路径时检查 Unicode 输入、清空查询、切换页面和关闭窗口后的资源释放，不能只验证静态 Scene。

## 材质预览与实际窗口

材质预览用带标题栏、内容层和图标的微型面板表示当前材质及强度。`settings/preview.rs` 经 `MaterialTone` 读取亚克力和 Mica 的亮度与染色参数，示例风景由设置页提供。`luciddesk_window::materials::glass` 的 `PreviewPixel` 缓存折射采样和边缘高光，`GlassPreview` 按明暗主题和强度调色。Mica Alt 的底色比 Mica 更深，壁纸色调更明显。

预览使用固定示例背景，是效果示意，不是 DWM 或用户桌面的实时截图。预览渲染通过不能证明实际窗口材质、系统回退或首帧显示正确，这些需要在真实桌面验证。

## 共享控件与原生输入

`luciddesk_ui::controls` 提供按钮、输入框、下拉框、复选框、开关和滚动条等组件。每个控件在 [`controls/`](../../crates/luciddesk-ui/src/controls/) 下单独实现，由 [`controls.rs`](../../crates/luciddesk-ui/src/controls.rs) 统一导出。`Bounds` 负责文字、图标和选中标记的布局，`State` 处理悬停、禁用和焦点样式，`LinkIcon` 复用箭头、外链和重置图标的动效。

搜索窗口和字体搜索共用 `native_edit::create_search_popup`。字体搜索框是独立的弹出窗口。设置窗口最小化时，宿主会在跳过布局前隐藏搜索框。还原时由 `font_search::Editor::sync` 重新定位和显示，保留搜索词。自动分类使用原生子窗口，重命名保留多行编辑。宿主决定输入法策略、文字长度上限和提交时机。`app/src/pane/tooltip.rs` 为共享工具提示提供当前字体和系统主题回退。

[`luciddesk_ui::components`](../../crates/luciddesk-ui/src/components/) 按组件拆分布局。设置页负责测量本地化文字、绑定动作并把结果写入 `Scene`。`SettingsCard` 根据可用宽度决定操作区是否下移，徽标放不下时移到标题下方。`ButtonGroup` 为同组按钮分配相同宽度，整组放不下时由设置页切换为逐项显示。分页器复用双按钮布局。`SliderRow` 为本地化读数预留空间。复选框组、开关组和资源入口共用内部网格，根据最宽标签计算列数，开关组最多两列，资源入口最多三列。

`Tone::rgba` 根据主题和背景材质解析控件颜色，`Tone::blend` 同时插值颜色和透明度。设置页和重命名编辑框共用 `Tone::Surface`。开关直接读取画布的调色板，单个开关与开关组共用 `Toggle::hit_bounds`。

设置页的 `WidgetCanvas` 和消息对话框的 `Frame` 分别实现 `Canvas`，将共享控件的绘制请求交给各自的渲染目标。窗口负责动作分派、焦点和编辑交互。设置和桌面整理复用滚动范围及拖动算法。消息对话框保留原生文本选择和滚动交互，由共用组件绘制滚动条滑块，正文不溢出时隐藏滚动条外观。

客户端和更新器通过 `luciddesk_ui::dialogs` 调用通用对话框。对话框使用 Direct2D 和 DirectWrite，通过 `luciddesk_window` 完成显示器定位、背景合成和位图提交。`crates/luciddesk-ui/src/dialogs/host/render.rs` 使用软件渲染目标，将绘制结果输出到 Win32 设备上下文。标题、正文标签和按钮使用相同的 DirectWrite 布局进行测量和绘制。标题栏应用图标由 WIC 转为位图后交给 Direct2D 绘制。绘制失败时重建一次目标，仍失败则普通消息回退到系统消息框，进度窗口向调用方报告失败。确认框的主操作位于右侧，默认焦点在取消按钮。

勾选标记、排序箭头、材质选中标记和对话框状态图标共用[内置 Fluent 图标字体](../../app/assets/README.md#界面图标)。客户端和对话框通过 `luciddesk_ui::icon_font` 复用进程内的 DirectWrite 字体集合。窗口控制按钮和字体加载失败时的回退使用 Segoe Fluent Icons 或 Segoe MDL2 Assets。

可选择的长文本和发行说明保留原生编辑控件，`crates/luciddesk-ui/src/dialogs/host/material.rs` 负责其位图合成。原生 EDIT 的字体、行高、换行和颜色由 `luciddesk_ui::native_edit` 统一处理，确保选区、光标和输入法使用控件实际的字形度量。窗口裁剪由 `interop::region` 管理。拖拽预览和弹窗圆角共用 `interop::bitmap` 提交分层窗口位图。两者与 Shell 拖拽共用 `windows::checked::DibSection` 管理位图生命周期，只有 Shell 成功接管位图时才转移所有权。

普通菜单支持 Home 和 End，方向键跳过禁用项与分隔线并循环。搜索结果在 Ctrl 导航到未选中行时显示焦点轮廓，焦点离开结果列表时隐藏轮廓，选择集合不变。滑块、搜索双行结果和监控信息卡保留各自的内容布局。RGB 滑块复用绘制器调色板，主题切换时更新颜色。

## 新增或修改设置

1. 在 `layout.rs` 选用现有组件，传入本地化标签、当前值和 Action；共用几何规则放入组件层。
2. 在窗口事件处理中处理 Action，沿用对应功能的校验、保存和错误显示路径。
3. 值或页面结构变化时检查场景刷新、滚动范围、焦点和动画状态；涉及原生编辑框时同步更新其位置与生命期。
4. 增加能验证行为的针对性检查，覆盖窄窗口、长文案、禁用状态和键盘操作；按需扩展渲染测试中的页面集合。

拖动预览与最终保存并非同一步骤，新增滑块应核对鼠标释放和键盘操作的提交路径。窗口或组件布局变化也应检查标题栏拖动、缩放边缘和内容命中是否仍隔离。

## 验证

先按[构建与验证](build.md)准备环境。共享控件和设置页测试涉及 Windows 图形和原生窗口，应串行执行。

- [控件测试](../../crates/luciddesk-ui/src/controls/tests/)用记录画布检查绘制指令、状态优先级和图标与文字的间距。[组合布局测试](../../crates/luciddesk-ui/src/components/tests.rs)检查卡片、按钮组和自适应网格的边界条件。
- [离屏像素测试](../../crates/luciddesk-ui/src/dialogs/host/render/pixels.rs)复用弹窗的 Direct2D 软件渲染目标，在浅色与深色主题下覆盖 100%、125%、150%、175%、200% 缩放。测试比较选中块边距、按钮与输入框焦点、开关滑块和进度条填充。文字检查绘制范围，避免依赖特定系统字体的逐像素快照。
- CI 运行整个 UI 库的常规测试。单独诊断像素差异时，可在 UI 库测试命令的 `--` 后加上 `render::pixels::`。设置页测试继续覆盖应用画布、完整译文与交互。

```powershell
cargo test -p luciddesk-ui --lib --locked --offline -- --test-threads=1
cargo test -p luciddesk --bin luciddesk pane::settings --locked --offline -- --test-threads=1
cargo test -p luciddesk --bin luciddesk --locked --offline -- pane::tests::settings_window_applies_clicks_and_closes_without_exiting --exact --test-threads=1
```

`pane::tests::settings_window_applies_clicks_and_closes_without_exiting` 在独立进程验证设置窗口的点击、主题与材质选择、关闭和重开。模拟点击新窗口前，先调用 `test_support::wait_until_revealed` 等待窗口可见且 DWM 解除遮蔽。首次显示时，`REVEAL_TIMER` 可能在弹窗打开后才激活设置窗口，导致下拉框失去焦点并关闭。

下表列出其余重点用例。

| 测试 | 覆盖内容 |
| --- | --- |
| `settings_layout_and_rendering_at_multiple_scales` | `settings_pages()` 枚举的 12 个页面 ID 和备份维护变体，含插件管理，不含自动分类、深浅主题、100%/150%/200% DPI、800×560 和 940×620 DIP、顶部与底部 |
| `all_languages_layout_and_render_without_control_overflow` | 7 个语言索引、13 个页面 ID 加 4 个备份/主题变体（每语言 17 组），在固定 800 DIP 宽度、100% 缩放下检查文字/控件横向边界与导航宽度/间距 |
| `settings_cards_align_and_long_paths_do_not_overlap_actions` | 卡片操作区、长路径及不同宽度 |
| `setting_cards_scroll_without_moving_navigation_or_hitting_caption` | 滚动、固定导航、可达性和标题栏命中隔离 |
| `pagination_disables_unavailable_directions_and_short_pages_do_not_scroll` | 分页边界和短页无多余滚动 |
| `font_list_scroll_keeps_search_and_current_font_fixed` | 字体候选滚动与固定搜索区 |
| `minimized_settings_defer_layout_until_restore` | 最小化期间跳过布局，隐藏已聚焦的字体搜索框，还原时保留搜索词 |
| `native_font_search_tracks_window_and_handles_clear_and_page_leave` | 原生搜索框的位置、输入法、清空、最小化还原和离页行为，需单独使用 `--ignored` 运行 |
| `rule_page_enter_tracks_native_fields_and_only_restarts_on_navigation` | 自动分类切页时两处原生输入框的位移和透明度，编辑时不重启动画，禁用动画后立即就位 |
| `diagnostics_uses_one_dropdown_with_the_current_level_and_all_five_options` | 日志级别下拉框的当前值、完整选项和空选项禁用 |
| `native_log_level_dropdown_cancels_and_saves_after_the_popup_returns` | 实际窗口中的键盘展开、取消、保存及日志级别即时生效；需单独使用 `--ignored` 运行 |

测试中的页面及语言集合是显式枚举，新增页面或语言不会自动获得这些测试的完整覆盖。尺寸及命中检查另外覆盖 1440 DIP 宽度。

单面板设置的回归在 `panel_window::tests` 中单独执行。800 × 560 DIP 下，常规页检查 `scroll_max` 和 `description_tips`，布局页检查各视图是否需要额外滚动。`panel_long_labels_scroll_only_inside_their_text_bounds` 覆盖七种语言的常规页和文字页，在 100%、150%、200% 缩放下对比滚动前后的离屏渲染结果，检查文字区域外的像素是否保持不变。排查超出边界的文案时，除了当前行，还应检查侧栏底部的恢复按钮、跟随全局的标签与操作区宽度。复测命令见[字体与多语言布局回归](validation.md#字体与多语言布局回归)。

相关回归还覆盖菜单首尾、循环和空列表，以及真实搜索窗口的焦点转移与像素变化。搜索绘制/输入夹具直接创建搜索视图，不依赖本机 Everything 安装路径；设置下拉夹具先等待初次激活和启动项查询，再根据当前控件启用状态导航，避免把启动项异步更新当成弹窗回归。

导出离屏快照时单独运行以下 PowerShell 命令。测试按环境变量是否存在判断，设为 `0` 也会导出。

```powershell
$previousSnapshots = $env:LUCIDDESK_TEST_EXPORT_SNAPSHOTS
try {
    $env:LUCIDDESK_TEST_EXPORT_SNAPSHOTS = '1'
    cargo test -p luciddesk --bin luciddesk settings_layout_and_rendering_at_multiple_scales --locked --offline -- --test-threads=1
} finally {
    $env:LUCIDDESK_TEST_EXPORT_SNAPSHOTS = $previousSnapshots
}
```

导出文件位于仓库 `target/settings-*.bmp`，仅导出该测试 `scale == 1.0`（100% DPI）的图像。设基础文件名为 `<名称>`（含 `-light`/`-dark` 等后缀），800 DIP 顶部为 `<名称>-800.bmp`、底部为 `<名称>-800-bottom.bmp`；940 DIP 顶部无宽度后缀（`<名称>.bmp`）、底部为 `<名称>-940-bottom.bmp`（宽度按整数格式化）。其他 DPI 仍参与测试，不由此命令生成对应快照。

离屏检查之外，还需实际打开设置验证 Tab 导航、滚轮、滑块、下拉取消、快捷键录入、字体搜索和窗口关闭。验收时区分测试断言、人工快照检查与实际桌面结果，详见[验证与兼容边界](validation.md)。
