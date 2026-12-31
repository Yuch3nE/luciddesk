# 应用图标

`luciddesk.ico` 使用 [正方形布局原稿](../../docs/design/luciddesk-green-square-v19.png)：左侧翡翠绿、右上薄荷绿、右下深松绿。保留曲面、圆角、透明背景和三面板布局。

当前原稿的图案主体为 940 × 940 px 正方形，居中放在 1254 × 1254 px 透明画布中。横向透明间隔为 48 px，右侧上下间隔为 51 px。正方形指三个色块组成的整体轮廓，而不只是外层画布。

## 尺寸与导出

按 [Microsoft 应用图标构建规范](https://learn.microsoft.com/en-us/windows/apps/design/iconography/app-icon-construction)提供多尺寸资源。Win32 窗口与 EXE 使用 ICO；MSIX 打包脚本从同一图标生成清单所需的 PNG 资源。

ICO 包含 16、20、24、30、32、36、40、48、60、64、72、80、96、128、256 px 共 15 个尺寸，覆盖系统托盘、标题栏、任务栏和开始菜单的常见缩放比例。关于页读取 256 px PNG 图层。

导出时以 25% Alpha 阈值测量主体边界，仅用于裁去多余透明留白，不修改原稿；将主体居中放入正方形画布，最长边占 87.5%。此留白比例是本项目的视觉选择，不是微软强制要求。保留原稿主体宽高比例，不拉伸为正方形。

[图标生成脚本](../../tools/assets/generate-app-icon.ps1)对应的导出资源包括 ICO、[README PNG](../../docs/images/app-icon.png)和中英文功能示意 SVG 中嵌入的图标。原稿与导出资源一同纳入版本管理。

## 透明度与缩放

16–64 px 分别缩放三个色块，将轮廓与间隔对齐到整像素，并采用预乘 Alpha 的高质量双三次过滤。小尺寸的留白和色块比例允许按像素取整，避免半像素间隔混合成模糊边缘；72–256 px 保留原有分级缩放。全部 15 个尺寸使用常规（非预乘）Alpha 的 PNG 图层，保留透明背景和抗锯齿边缘。

关于页使用 256 px PNG 帧。

## 程序内使用

`app.rc` 按可执行文件名选择同名 ICO，以资源 ID 1 嵌入各自的 EXE。主程序的窗口、托盘和关于页使用 `luciddesk.ico`。中英文 README 和功能示意图使用同源 PNG。

## 更新器图标

`updater.exe` 和它的窗口使用 `updater.ico`。[蓝紫色双箭头原稿](../../docs/design/luciddesk-updater.png) 的主体为 1008 × 1008 px，居中裁出 1152 × 1152 px 画布后，整体分级缩放为与主程序相同的 15 个尺寸。

在仓库根目录运行 `pwsh -File tools/assets/generate-app-icon.ps1 -Updater` 可单独导出更新器图标。打包时会逐帧校验两个 EXE 的内嵌图标。

## 界面图标

面板、设置、搜索、菜单、规则拖动手柄与消息对话框共用 [LucidDesk Fluent](../../crates/luciddesk-window/assets/fluent-icons.ttf)。字形取自 [Fluent UI System Icons 1.1.347](https://github.com/microsoft/fluentui-system-icons/tree/1.1.347/fonts) 的 Regular 版。[MIT 许可证](../../crates/luciddesk-window/assets/fluent-icons.LICENSE.txt) 也写入字体命名表。

[图标表](../../crates/luciddesk-window/src/control_style/icons.rs) 定义常量、应用码点与上游字形名。客户端和更新器通过 DirectWrite 从内存加载字体。每个图标使用单个 BMP 私用区码点，便于菜单识别和 Segoe 回退。六点拖动手柄有独立的回退符号。窗口控制按钮继续使用系统字体，Shell 菜单仍优先使用系统提供的位图和 SVG。

更新图标表后，从上述版本的 `fonts/` 目录取得原始 TTF 和 JSON，在仓库根目录重新生成字体。脚本校验输入文件的 SHA-256，常规构建直接使用已提交的字体。

```sh
uv run tools/assets/generate-fluent-icons.py FluentSystemIcons-Regular.ttf FluentSystemIcons-Regular.json
```
