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

## 规则拖动手柄

`fluent-reorder.ttf` 取自 [Microsoft Fluent UI System Icons 1.1.347](https://github.com/microsoft/fluentui-system-icons/tree/1.1.347)，仅保留 `FluentSystemIcons-Regular.ttf` 中的 `re_order_dots_vertical_20_regular`（U+E9F8）字形。使用 FontTools 裁剪，保留原始字形轮廓并在命名表中附上 [MIT 许可证](fluent-reorder.LICENSE.txt)。
